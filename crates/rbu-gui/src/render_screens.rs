//! Headless software renderer for the six fixture screens.
//!
//! Each screen runs through the real [`RbuApp::draw`] at a logical 1280×800
//! viewport, tessellates egui's meshes with the chosen pixels-per-point, and
//! rasterizes managed textures (the font atlas and bundled app icon) into an
//! opaque RGBA framebuffer. Callbacks and user textures are skipped.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use egui::epaint::{ClippedShape, Primitive};
use egui::{
    Context, Event, FullOutput, ImageData, Mesh, Modifiers, PointerButton, Pos2, RawInput, Rect,
    Shape, TextureId, TexturesDelta, Vec2,
};

use crate::fixture::{self, Screen};
use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::cli_args::{RenderDpi, RenderTheme};
use crate::state::settings::ThemeSetting;

pub const LOGICAL_WIDTH: f32 = 1280.0;
pub const LOGICAL_HEIGHT: f32 = 800.0;
const SETTLE_FRAMES: usize = 3;
const POST_CLICK_FRAMES: usize = 2;

struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<egui::Color32>,
}

/// Apply egui's per-frame texture updates. Patches that do not fit the texture
/// we have are ignored; a missing full upload is simply replaced.
fn apply_textures(textures: &mut HashMap<TextureId, Texture>, delta: &TexturesDelta) {
    for (id, image) in &delta.set {
        let size = image.image.size();
        let pixels = match &image.image {
            ImageData::Color(color) => color.pixels.clone(),
        };
        match image.pos {
            None => {
                textures.insert(
                    *id,
                    Texture {
                        width: size[0],
                        height: size[1],
                        pixels,
                    },
                );
            }
            Some([x, y]) => {
                let Some(texture) = textures.get_mut(id) else {
                    continue;
                };
                let copy_w = size[0].min(texture.width.saturating_sub(x));
                let copy_h = size[1].min(texture.height.saturating_sub(y));
                for row in 0..copy_h {
                    let dst = (y + row) * texture.width + x;
                    let src = row * size[0];
                    texture.pixels[dst..dst + copy_w].copy_from_slice(&pixels[src..src + copy_w]);
                }
            }
        }
    }
    for id in &delta.free {
        textures.remove(id);
    }
}

struct Framebuffer {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

impl Framebuffer {
    fn new(width: usize, height: usize, clear: [f32; 4]) -> Self {
        Self {
            width,
            height,
            pixels: vec![[clear[0], clear[1], clear[2], 1.0]; width * height],
        }
    }

    fn into_rgba(self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.width * self.height * 4);
        for pixel in self.pixels {
            for channel in &pixel[..3] {
                rgba.push((channel.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
            rgba.push(255);
        }
        rgba
    }
}

fn lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Bilinear, clamp-to-edge sample of a premultiplied sRGBA texture.
fn sample_texture(texture: &Texture, uv: [f32; 2]) -> [f32; 4] {
    if texture.width == 0 || texture.height == 0 {
        return [0.0; 4];
    }
    if !uv[0].is_finite() || !uv[1].is_finite() {
        return [0.0; 4];
    }
    let x = uv[0] * texture.width as f32 - 0.5;
    let y = uv[1] * texture.height as f32 - 0.5;
    let x_floor = x.floor();
    let y_floor = y.floor();
    let tx = (x - x_floor).clamp(0.0, 1.0);
    let ty = (y - y_floor).clamp(0.0, 1.0);
    // Clamp each of the four addresses independently, like a GPU with
    // CLAMP_TO_EDGE. At uv 0 both addresses collapse onto the first texel, so
    // egui's WHITE_UV (0, 0) stays fully white next to transparent atlas space.
    let max_x = texture.width as i32 - 1;
    let max_y = texture.height as i32 - 1;
    let x0 = (x_floor as i32).clamp(0, max_x) as usize;
    let x1 = (x_floor as i32 + 1).clamp(0, max_x) as usize;
    let y0 = (y_floor as i32).clamp(0, max_y) as usize;
    let y1 = (y_floor as i32 + 1).clamp(0, max_y) as usize;
    let texel =
        |x: usize, y: usize| texture.pixels[y * texture.width + x].to_normalized_gamma_f32();
    let top = lerp(texel(x0, y0), texel(x1, y0), tx);
    let bottom = lerp(texel(x0, y1), texel(x1, y1), tx);
    lerp(top, bottom, ty)
}

fn draw_mesh(
    fb: &mut Framebuffer,
    mesh: &Mesh,
    clip_rect: Rect,
    scale: f32,
    textures: &HashMap<TextureId, Texture>,
) {
    let Some(texture) = textures.get(&mesh.texture_id) else {
        return;
    };
    let clip_x0 = (clip_rect.min.x * scale)
        .floor()
        .clamp(0.0, fb.width as f32) as usize;
    let clip_x1 = (clip_rect.max.x * scale).ceil().clamp(0.0, fb.width as f32) as usize;
    let clip_y0 = (clip_rect.min.y * scale)
        .floor()
        .clamp(0.0, fb.height as f32) as usize;
    let clip_y1 = (clip_rect.max.y * scale)
        .ceil()
        .clamp(0.0, fb.height as f32) as usize;
    if clip_x0 >= clip_x1 || clip_y0 >= clip_y1 {
        return;
    }

    for indices in mesh.indices.as_chunks::<3>().0 {
        let (Some(a), Some(b), Some(c)) = (
            mesh.vertices.get(indices[0] as usize),
            mesh.vertices.get(indices[1] as usize),
            mesh.vertices.get(indices[2] as usize),
        ) else {
            continue;
        };
        let p0 = [a.pos.x * scale, a.pos.y * scale];
        let p1 = [b.pos.x * scale, b.pos.y * scale];
        let p2 = [c.pos.x * scale, c.pos.y * scale];
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        if area.abs() < 1e-6 {
            continue;
        }
        let min_x = (p0[0].min(p1[0]).min(p2[0]).floor() as i64).max(clip_x0 as i64);
        let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as i64).min(clip_x1 as i64);
        let min_y = (p0[1].min(p1[1]).min(p2[1]).floor() as i64).max(clip_y0 as i64);
        let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as i64).min(clip_y1 as i64);
        if min_x >= max_x || min_y >= max_y {
            continue;
        }
        let ca = a.color.to_normalized_gamma_f32();
        let cb = b.color.to_normalized_gamma_f32();
        let cc = c.color.to_normalized_gamma_f32();
        let flat_color = ca == cb && cb == cc;
        // Rectangles and solid fills share one UV; sampling once per triangle
        // avoids four texture reads per pixel for most of the screen.
        let flat_texel =
            (a.uv == b.uv && b.uv == c.uv).then(|| sample_texture(texture, [a.uv.x, a.uv.y]));

        for y in min_y..max_y {
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let px = x as f32 + 0.5;
                let w0 = ((p1[0] - px) * (p2[1] - py) - (p1[1] - py) * (p2[0] - px)) / area;
                let w1 = ((p2[0] - px) * (p0[1] - py) - (p2[1] - py) * (p0[0] - px)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -0.0001 || w1 < -0.0001 || w2 < -0.0001 {
                    continue;
                }
                let color = if flat_color {
                    ca
                } else {
                    [
                        w0 * ca[0] + w1 * cb[0] + w2 * cc[0],
                        w0 * ca[1] + w1 * cb[1] + w2 * cc[1],
                        w0 * ca[2] + w1 * cb[2] + w2 * cc[2],
                        w0 * ca[3] + w1 * cb[3] + w2 * cc[3],
                    ]
                };
                let texel = flat_texel.unwrap_or_else(|| {
                    sample_texture(
                        texture,
                        [
                            w0 * a.uv.x + w1 * b.uv.x + w2 * c.uv.x,
                            w0 * a.uv.y + w1 * b.uv.y + w2 * c.uv.y,
                        ],
                    )
                });
                let src = [
                    color[0] * texel[0],
                    color[1] * texel[1],
                    color[2] * texel[2],
                    color[3] * texel[3],
                ];
                if src[3] <= 0.0 {
                    continue;
                }
                let inverse = 1.0 - src[3];
                let dst = &mut fb.pixels[y as usize * fb.width + x as usize];
                dst[0] = src[0] + dst[0] * inverse;
                dst[1] = src[1] + dst[1] * inverse;
                dst[2] = src[2] + dst[2] * inverse;
            }
        }
    }
}

fn raw_input(dpi: f32, events: Vec<Event>) -> RawInput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(LOGICAL_WIDTH, LOGICAL_HEIGHT),
        )),
        events,
        ..Default::default()
    };
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(dpi);
    input
}

fn frame(
    ctx: &Context,
    app: &mut crate::app::RbuApp,
    dpi: f32,
    events: Vec<Event>,
    textures: &mut HashMap<TextureId, Texture>,
) -> FullOutput {
    let output = ctx.run_ui(raw_input(dpi, events), &mut |ui: &mut egui::Ui| {
        app.draw(ui);
    });
    apply_textures(textures, &output.textures_delta);
    output
}

/// Egui groups some laid-out content into nested `Shape::Vec`s, so text lookup
/// walks the shape tree instead of only the top level.
fn visit_texts(shape: &Shape, visit: &mut impl FnMut(&str, Rect)) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                visit_texts(shape, visit);
            }
        }
        Shape::Text(text) => {
            visit(
                text.galley.text(),
                Rect::from_min_size(text.pos, text.galley.size()),
            );
        }
        _ => {}
    }
}

fn shapes_contain_text(shapes: &[ClippedShape], expected: &str) -> bool {
    shapes.iter().any(|clipped| {
        let mut found = false;
        visit_texts(&clipped.shape, &mut |text, _| {
            found |= text.contains(expected)
        });
        found
    })
}

/// The clickable localized `Details (n)` header of the leftover scan-warning card.
fn details_header_center(shapes: &[ClippedShape], language: UiLanguage) -> Option<Pos2> {
    let template = i18n::t(language, TextKey::WizardLeftoversDetails);
    let heading = template.split('(').next().unwrap_or(template).trim();
    let mut center = None;
    for clipped in shapes {
        visit_texts(&clipped.shape, &mut |text, rect| {
            if center.is_none()
                && text.starts_with(heading)
                && (text.contains('(') || text.contains(')'))
            {
                center = Some(rect.center());
            }
        });
    }
    center
}

fn click_events(pos: Pos2) -> [Vec<Event>; 3] {
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    [
        vec![Event::PointerMoved(pos)],
        vec![press(true)],
        vec![press(false)],
    ]
}

/// Render one fixture screen to PNG bytes at the requested palette, scale, and language.
pub fn render_png(
    screen: Screen,
    theme: ThemeSetting,
    dpi: RenderDpi,
    language: UiLanguage,
) -> Result<Vec<u8>, String> {
    let scale = dpi.pixels_per_point();
    let ctx = Context::default();
    // Install every script face before the fixture paints.
    crate::theme::install_fonts(&ctx);
    let mut app = crate::app::RbuApp::fixture(&ctx, screen, theme, language);
    let active = ctx.theme();
    let mut style = (*ctx.style_of(active)).clone();
    style.animation_time = 0.0;
    ctx.set_style_of(active, style);

    let mut textures = HashMap::new();
    let mut output: Option<FullOutput> = None;
    for _ in 0..SETTLE_FRAMES {
        output = Some(frame(&ctx, &mut app, scale, Vec::new(), &mut textures));
    }
    if screen == Screen::WizardLeftovers {
        let Some(header) = output
            .as_ref()
            .and_then(|output| details_header_center(&output.shapes, language))
        else {
            return Err("wizard-leftovers: scan-warning details header was not painted".to_owned());
        };
        for events in click_events(header) {
            output = Some(frame(&ctx, &mut app, scale, events, &mut textures));
        }
        for _ in 0..POST_CLICK_FRAMES {
            output = Some(frame(&ctx, &mut app, scale, Vec::new(), &mut textures));
        }
        let warning_headline = i18n::fill(
            language,
            TextKey::WizardLeftoversText3,
            &[
                ("0", fixture::LEFTOVER_WARNING_LABEL),
                ("scope", "Machine"),
                (
                    "reason",
                    i18n::t(language, TextKey::ScanWarningRequiresAdministrator),
                ),
            ],
        );
        if !output
            .as_ref()
            .is_some_and(|output| shapes_contain_text(&output.shapes, &warning_headline))
        {
            return Err("wizard-leftovers: scan-warning details did not expand".to_owned());
        }
    }

    let output = output.ok_or_else(|| "egui produced no frame".to_owned())?;
    let width = (LOGICAL_WIDTH * scale).round() as usize;
    let height = (LOGICAL_HEIGHT * scale).round() as usize;
    let clear = crate::theme::clear_color(matches!(theme, ThemeSetting::Dark));
    let mut fb = Framebuffer::new(width, height, clear);
    let primitives = ctx.tessellate(output.shapes, scale);
    for primitive in &primitives {
        if let Primitive::Mesh(mesh) = &primitive.primitive {
            draw_mesh(&mut fb, mesh, primitive.clip_rect, scale, &textures);
        }
    }
    rbu_win32::png::encode_png_rgba(width as u32, height as u32, &fb.into_rgba())
}

fn theme_stem(theme: ThemeSetting) -> &'static str {
    match theme {
        ThemeSetting::Light => "light",
        ThemeSetting::Dark | ThemeSetting::System => "dark",
    }
}

/// Render every screen for the requested palette(s) and language into `dir`, in
/// [`Screen::ALL`] order, writing `{screen}-{theme}.png`. Neither the DPI nor
/// the language is part of the file name: use a separate directory per language.
/// Each written path is returned in write order.
pub fn render_screens_to_dir(
    dir: &Path,
    theme: RenderTheme,
    dpi: RenderDpi,
    language: UiLanguage,
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    let mut written = Vec::new();
    for screen in Screen::ALL {
        for palette in theme.themes() {
            let png = render_png(screen, *palette, dpi, language)?;
            let path = dir.join(format!(
                "{}-{}.png",
                screen.file_stem(),
                theme_stem(*palette)
            ));
            fs::write(&path, png)
                .map_err(|error| format!("could not write {}: {error}", path.display()))?;
            written.push(path);
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::ColorImage;

    #[test]
    fn bilinear_sampling_clamps_at_the_atlas_origin() {
        let texture = Texture {
            width: 2,
            height: 2,
            // Premultiplied white at (0,0), transparent elsewhere.
            pixels: vec![
                egui::Color32::WHITE,
                egui::Color32::TRANSPARENT,
                egui::Color32::TRANSPARENT,
                egui::Color32::TRANSPARENT,
            ],
        };
        assert_eq!(sample_texture(&texture, [0.0, 0.0]), [1.0, 1.0, 1.0, 1.0]);
        let edge = sample_texture(&texture, [1.0, 1.0]);
        assert_eq!(edge, [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn texture_updates_replace_and_patch_whole_images() {
        let mut textures = HashMap::new();
        let whole = ColorImage::filled([2, 2], egui::Color32::RED);
        apply_textures(
            &mut textures,
            &TexturesDelta {
                set: vec![(
                    TextureId::Managed(0),
                    egui::epaint::ImageDelta::full(whole, egui::TextureOptions::NEAREST),
                )],
                free: Vec::new(),
            },
        );
        let blue = ColorImage::filled([1, 1], egui::Color32::BLUE);
        apply_textures(
            &mut textures,
            &TexturesDelta {
                set: vec![(
                    TextureId::Managed(0),
                    egui::epaint::ImageDelta::partial([1, 1], blue, egui::TextureOptions::NEAREST),
                )],
                free: Vec::new(),
            },
        );
        let texture = textures.get(&TextureId::Managed(0)).expect("texture");
        assert_eq!(texture.pixels[0], egui::Color32::RED);
        assert_eq!(texture.pixels[3], egui::Color32::BLUE);
        apply_textures(
            &mut textures,
            &TexturesDelta {
                set: Vec::new(),
                free: vec![TextureId::Managed(0)],
            },
        );
        assert!(textures.is_empty());
    }

    #[test]
    fn render_png_uses_the_requested_language() {
        let english = render_png(
            Screen::Settings,
            ThemeSetting::Dark,
            RenderDpi::One,
            UiLanguage::En,
        )
        .expect("English render");
        let hindi = render_png(
            Screen::Settings,
            ThemeSetting::Dark,
            RenderDpi::One,
            UiLanguage::Hi,
        )
        .expect("Hindi render");
        assert!(hindi.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(hindi.len() > 1_000, "Hindi render is suspiciously small");
        assert_ne!(
            english, hindi,
            "the chosen UI language must change rendered pixels"
        );
    }
}
