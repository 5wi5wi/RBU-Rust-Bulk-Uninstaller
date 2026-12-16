//! Shared modal chrome: surface frame, black scrim, viewport-clamped width,
//! 16px semibold title row, and a pinned footer above an opaque hairline.

use egui::{Align, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Stroke, Ui};

use crate::theme;
use crate::ui::hairline;

/// Smallest content width a modal keeps on wide-enough viewports. Below this
/// the viewport budget (`width - 96`) wins instead, so a narrow window never
/// overflows just to honour the floor.
const MIN_MODAL_WIDTH: f32 = 280.0;
/// Breathing room taken off the viewport width before clamping (48px/side).
const VIEWPORT_MARGIN: f32 = 96.0;

/// Clamp `desired_width` so the modal plus its scrim margins fit the viewport.
fn clamped_width(ctx: &Context, desired_width: f32) -> f32 {
    let available = (ctx.content_rect().width() - VIEWPORT_MARGIN).max(0.0);
    let floor = MIN_MODAL_WIDTH.min(available);
    desired_width.clamp(floor, available)
}

/// Show a modal with the shared chrome. `header_extra` paints right-aligned in
/// the title row (e.g. a spinner); `body` paints below the title. Returns
/// `true` when egui asks to close (Esc / backdrop), leaving the caller's own
/// busy guards to decide whether closing is actually allowed this frame.
pub fn show(
    ctx: &Context,
    id: Id,
    title: &str,
    desired_width: f32,
    header_extra: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui),
) -> bool {
    let tokens = *theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(16));
    let width = clamped_width(ctx, desired_width);

    let modal = egui::Modal::new(id)
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(128))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(theme::semibold(title, 16.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    header_extra(ui);
                });
            });
            body(ui);
        });

    modal.should_close()
}

/// Pinned footer: opaque `tokens.divider` hairline, then `buttons`.
/// Never `ui.separator()` — that stroke is translucent in both themes.
pub fn footer(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    let tokens = *theme::tokens(ui);
    ui.add_space(10.0);
    hairline(ui, tokens.divider);
    ui.add_space(8.0);
    buttons(ui);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{
        clipped_text, hairline_rects, is_opaque, paint, rects_with_radius, texts, THEMES,
    };

    fn paint_modal(
        theme_setting: ThemeSetting,
        viewport_width: f32,
    ) -> Vec<egui::epaint::ClippedShape> {
        paint(viewport_width, 700.0, theme_setting, |ui| {
            let _ = show(
                ui.ctx(),
                Id::new("rbu-test-modal"),
                "Modal title",
                640.0,
                |ui| {
                    ui.spinner();
                },
                |ui| {
                    ui.label("Body copy");
                    footer(ui, |ui| {
                        ui.label("Footer action");
                    });
                },
            );
        })
    }

    fn has_backdrop(shapes: &[egui::epaint::ClippedShape]) -> bool {
        shapes.iter().any(|clipped| {
            matches!(
                &clipped.shape,
                egui::Shape::Rect(rect)
                    if rect.fill == Color32::from_black_alpha(128)
            )
        })
    }

    /// Scrim, 16px title, opaque divider footer hairline, and body/footer
    /// content all paint in both themes.
    #[test]
    fn modal_chrome_paints_in_both_themes() {
        for theme_setting in THEMES {
            let dark = theme_setting == ThemeSetting::Dark;
            let tokens = theme::tokens_for(dark);
            let shapes = paint_modal(theme_setting, 900.0);

            assert!(
                has_backdrop(&shapes),
                "{theme_setting:?}: no black-alpha-128 backdrop"
            );

            let cards = rects_with_radius(&shapes, 8);
            assert!(
                cards.iter().any(|rect| (rect.width() - 672.0).abs() <= 2.0),
                "{theme_setting:?}: no 640px radius-8 modal card, got {cards:?}"
            );

            let title = texts(&shapes)
                .into_iter()
                .find(|(text, _)| text == "Modal title")
                .expect("modal title painted");
            assert!(
                title.1.height() > 16.0,
                "{theme_setting:?}: the title is not 16px, {:.1}px tall",
                title.1.height()
            );

            for label in ["Body copy", "Footer action"] {
                assert!(
                    texts(&shapes).iter().any(|(text, _)| text == label),
                    "{theme_setting:?}: {label:?} is not painted"
                );
            }

            let hairlines = hairline_rects(&shapes);
            assert!(
                hairlines
                    .iter()
                    .any(|(_, color)| *color == tokens.divider && is_opaque(*color)),
                "{theme_setting:?}: no opaque tokens.divider footer hairline, got {hairlines:?}"
            );

            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: clipped text in the modal: {:?}",
                clipped_text(&shapes)
            );
        }
    }

    /// On a 500px viewport the 640px desired width clamps to the 404px budget
    /// (card = 404 + 32 frame margin), instead of overflowing.
    #[test]
    fn modal_width_clamps_to_a_narrow_viewport() {
        for theme_setting in THEMES {
            let shapes = paint_modal(theme_setting, 500.0);
            let cards = rects_with_radius(&shapes, 8);
            assert!(
                cards.iter().any(|rect| (rect.width() - 436.0).abs() <= 2.0),
                "{theme_setting:?}: no viewport-clamped modal card, got {cards:?}"
            );
            assert!(
                cards.iter().all(|rect| rect.width() <= 500.0),
                "{theme_setting:?}: modal card overflows the viewport: {cards:?}"
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: clipped text at narrow width: {:?}",
                clipped_text(&shapes)
            );
        }
    }
}
