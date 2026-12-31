//! Shared headless paint helpers for the design-audit tests.
//!
//! Every secondary view is painted through a real `egui::Context` so the tests
//! assert on what actually reached the screen — geometry, hairline opacity, and
//! text clipping — instead of on the code that produced it.

use egui::{Color32, Shape};

use crate::fixture::Screen;
use crate::i18n::UiLanguage;
use crate::state::settings::ThemeSetting;

pub(crate) struct FakeElevation(pub(crate) bool);

impl rbu_core::ElevationService for FakeElevation {
    fn is_elevated(&self) -> bool {
        self.0
    }

    fn relaunch_elevated(
        &self,
        _: &std::path::Path,
        _: &[String],
    ) -> Result<(), rbu_core::ElevationError> {
        unreachable!()
    }

    fn spawn_elevated(
        &self,
        _: &std::path::Path,
        _: &[String],
    ) -> Result<(), rbu_core::ElevationError> {
        unreachable!()
    }
}

/// Paint `build` twice (layout, then paint) at `width` x `height`.
pub(crate) fn paint(
    width: f32,
    height: f32,
    theme: ThemeSetting,
    build: impl FnMut(&mut egui::Ui),
) -> Vec<egui::epaint::ClippedShape> {
    paint_at_scale(width, height, theme, 1.0, build)
}

pub(crate) fn paint_at_scale(
    width: f32,
    height: f32,
    theme: ThemeSetting,
    scale: f32,
    mut build: impl FnMut(&mut egui::Ui),
) -> Vec<egui::epaint::ClippedShape> {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut applied_theme = None;
    let mut applied_dark = None;
    crate::theme::apply(&ctx, theme, &mut applied_theme, &mut applied_dark);
    // A modal fades in over `animation_time`, and a headless pass has no clock, so
    // its content would be painted at partial opacity. Animation-free frames make
    // every painted-colour assertion mean what it says.
    let active = ctx.theme();
    let mut style = (*ctx.style_of(active)).clone();
    style.animation_time = 0.0;
    ctx.set_style_of(active, style);
    let mut output = None;
    for _ in 0..2 {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(scale);
        output = Some(ctx.run_ui(input, &mut build));
    }
    output.expect("two passes paint the view").shapes
}

/// Paint a fixture app screen at `width` x `height`, with the requested
/// language, for three settle frames (layout, paint, and any deferred opens).
pub(crate) fn paint_app(
    width: f32,
    height: f32,
    theme: ThemeSetting,
    screen: Screen,
    language: UiLanguage,
) -> Vec<egui::epaint::ClippedShape> {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let mut app = crate::app::RbuApp::fixture(&ctx, screen, theme, language);
    let active = ctx.theme();
    let mut style = (*ctx.style_of(active)).clone();
    style.animation_time = 0.0;
    ctx.set_style_of(active, style);
    let mut output = None;
    for _ in 0..3 {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(1.0);
        output = Some(ctx.run_ui(input, &mut |ui: &mut egui::Ui| app.draw(ui)));
    }
    output.expect("three frames paint the app").shapes
}

/// Filled rectangles one hairline tall: the structural lines of a view.
pub(crate) fn hairline_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(egui::Rect, Color32)> {
    shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(rect) if rect.rect.height() <= 1.5 && rect.rect.width() > 40.0 => {
                Some((rect.rect, rect.fill))
            }
            _ => None,
        })
        .collect()
}

/// Filled rectangles with an exact corner radius, whatever their size.
pub(crate) fn rects_with_radius(
    shapes: &[egui::epaint::ClippedShape],
    radius: u8,
) -> Vec<egui::Rect> {
    shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(rect) if rect.corner_radius.nw == radius => Some(rect.rect),
            _ => None,
        })
        .collect()
}

/// Painted text runs with their rectangles, so a test can look for a label.
pub(crate) fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                egui::Rect::from_min_size(text.pos, text.galley.size()),
            )),
            _ => None,
        })
        .collect()
}

/// How one painted text run ends up on screen: the colour it was laid out
/// with, the painter's opacity factor, and any override applied at paint time.
///
/// `fallback_color` alone cannot distinguish an enabled label from a disabled
/// one — `egui` fades a disabled scope instead of recolouring it — so a
/// contrast or disabled-state assertion needs the effective pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextRun {
    pub color: Color32,
    pub opacity: f32,
    pub overridden: bool,
}

impl TextRun {
    /// True when the run is painted at full strength with `color`.
    pub(crate) fn is_exactly(self, color: Color32) -> bool {
        !self.overridden && self.opacity >= 0.999 && self.color == color
    }
}

/// Every painted run that reads exactly `label`.
pub(crate) fn text_runs(shapes: &[egui::epaint::ClippedShape], label: &str) -> Vec<TextRun> {
    shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Text(text) if text.galley.text() == label => {
                let laid_out = text
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|section| section.format.color);
                Some(TextRun {
                    color: text
                        .override_text_color
                        .or(laid_out)
                        .unwrap_or(text.fallback_color),
                    opacity: text.opacity_factor,
                    overridden: text.override_text_color.is_some(),
                })
            }
            _ => None,
        })
        .collect()
}

/// Colour a label was painted with, if it was painted at all.
pub(crate) fn text_color(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<Color32> {
    shapes.iter().find_map(|clipped| match &clipped.shape {
        Shape::Text(text) if text.galley.text() == label => Some(text.fallback_color),
        _ => None,
    })
}

/// Text runs a clip box cuts short, as `"label" (overflow px)` entries.
///
/// A truncated table cell is expected; a modal footer cut mid-word is not.
pub(crate) fn clipped_text(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    clipped_text_except_editable(shapes, &[])
}

/// Like [`clipped_text`], but lets named single-line fields scroll horizontally.
///
/// egui paints an editable single-line field's full galley inside the field's
/// own clip rect and scrolls it to the cursor on focus. That overflow is
/// intentional; every other label, notice, and button must still fit.
pub(crate) fn clipped_text_except_editable(
    shapes: &[egui::epaint::ClippedShape],
    editable: &[&str],
) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|clipped| {
            let Shape::Text(text) = &clipped.shape else {
                return None;
            };
            if is_scrolling_editable(text, editable) {
                return None;
            }
            let rect = text_shape_rect(text);
            let overflow = if rect.right() > clipped.clip_rect.right() + 0.5 {
                Some(("ends", rect.right() - clipped.clip_rect.right()))
            } else if rect.left() < clipped.clip_rect.left() - 0.5 {
                Some(("starts", clipped.clip_rect.left() - rect.left()))
            } else {
                None
            };
            overflow.map(|(edge, px)| {
                format!("{:?} {edge} {px:.1}px past its clip", text.galley.text())
            })
        })
        .collect()
}

/// Text runs painted past `right` with no clip to stop them: a real overflow.
pub(crate) fn text_past(shapes: &[egui::epaint::ClippedShape], right: f32) -> Vec<(String, f32)> {
    text_past_except_editable(shapes, right, &[])
}

/// Like [`text_past`], but lets named single-line fields scroll horizontally.
pub(crate) fn text_past_except_editable(
    shapes: &[egui::epaint::ClippedShape],
    right: f32,
    editable: &[&str],
) -> Vec<(String, f32)> {
    shapes
        .iter()
        .filter_map(|clipped| {
            let Shape::Text(text) = &clipped.shape else {
                return None;
            };
            if is_scrolling_editable(text, editable) {
                return None;
            }
            let rect = text_shape_rect(text);
            (rect.right() > right + 0.5 && clipped.clip_rect.right() > right + 0.5)
                .then(|| (text.galley.text().to_owned(), rect.right()))
        })
        .collect()
}

/// The painted rectangle of a text shape. A galley aligned to `RIGHT` or
/// `Center` anchors its glyphs left of `pos`, so `pos` is not always left-top.
fn text_shape_rect(text: &egui::epaint::TextShape) -> egui::Rect {
    let size = text.galley.size();
    let min = match text.galley.job.halign {
        egui::Align::LEFT => text.pos,
        egui::Align::Center => egui::pos2(text.pos.x - size.x / 2.0, text.pos.y),
        egui::Align::RIGHT => egui::pos2(text.pos.x - size.x, text.pos.y),
    };
    egui::Rect::from_min_size(min, size)
}

fn is_scrolling_editable(text: &egui::epaint::TextShape, editable: &[&str]) -> bool {
    editable.contains(&text.galley.text()) && text.galley.job.wrap.max_width.is_infinite()
}

/// Both theme settings, so every audited view is checked twice.
pub(crate) const THEMES: [ThemeSetting; 2] = [ThemeSetting::Light, ThemeSetting::Dark];

/// A colour is opaque when its alpha is 255 — the rule for structural hairlines.
pub(crate) fn is_opaque(color: Color32) -> bool {
    color.a() == 255
}

/// WCAG 2.x contrast ratio between two opaque colours (ignores alpha).
pub(crate) fn contrast_ratio(first: Color32, second: Color32) -> f32 {
    fn luminance(color: Color32) -> f32 {
        fn channel(value: u8) -> f32 {
            let value = f32::from(value) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }
    let first = luminance(first);
    let second = luminance(second);
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

/// Run each probe in its own test process when comparing working sets.
pub(crate) fn measure_frames(mut paint: impl FnMut() -> usize) {
    for _ in 0..2 {
        assert!(paint() > 0);
    }
    let mut samples = [0u128; 12];
    for sample in &mut samples {
        let start = std::time::Instant::now();
        std::hint::black_box(paint());
        *sample = start.elapsed().as_micros();
    }
    samples.sort_unstable();
    println!("5000 entries, median_us={}", (samples[5] + samples[6]) / 2);
}
