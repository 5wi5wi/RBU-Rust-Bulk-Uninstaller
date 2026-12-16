use egui::{Align, Context, Key, Layout, TextEdit};

use crate::theme;
use crate::ui::{ghost_button, modal, primary_button, section_title};

pub struct NoteEditor {
    pub app_id: String,
    pub app_name: String,
    pub text: String,
    pub focus_pending: bool,
}

/// Returns `(app_id, note)` when the user saves.
pub fn show(ctx: &Context, editor: &mut Option<NoteEditor>) -> Option<(String, String)> {
    let edit = editor.as_mut()?;
    let dark = ctx.style_of(ctx.theme()).visuals.dark_mode;
    let tokens = *theme::tokens_for(dark);

    let mut save = None;
    let mut cancel = false;
    let should_close = modal::show(
        ctx,
        egui::Id::new("rbu-note-modal"),
        "Custom note",
        460.0,
        |_| {},
        |ui| {
            ui.label(
                egui::RichText::new(&edit.app_name)
                    .size(12.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(10.0);
            section_title(ui, "Note");
            ui.add_space(4.0);
            let response = ui.add(
                TextEdit::multiline(&mut edit.text)
                    .desired_rows(6)
                    .desired_width(ui.available_width())
                    .hint_text("Notes are stored by stable app id and survive rescans"),
            );
            if edit.focus_pending {
                response.request_focus();
                edit.focus_pending = false;
            }
            if ui.input(|input| input.modifiers.command && input.key_pressed(Key::Enter)) {
                save = Some((edit.app_id.clone(), edit.text.clone()));
            }
            modal::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "Save").clicked() {
                        save = Some((edit.app_id.clone(), edit.text.clone()));
                    }
                    if ghost_button(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        },
    );

    if should_close {
        cancel = true;
    }
    if save.is_some() || cancel {
        *editor = None;
    }
    save
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{
        clipped_text, hairline_rects, is_opaque, paint, rects_with_radius, texts, THEMES,
    };
    use crate::theme;

    #[test]
    fn note_modal_paints_chrome_in_both_themes() {
        for theme in THEMES {
            let mut editor = Some(NoteEditor {
                app_id: "app-1".to_string(),
                app_name: "Example App".to_string(),
                text: "hello".to_string(),
                focus_pending: false,
            });
            let shapes = paint(700.0, 700.0, theme, |ui| {
                let _ = show(ui.ctx(), &mut editor);
            });
            let tokens = theme::tokens_for(theme == ThemeSetting::Dark);
            assert!(editor.is_some(), "painting must not dismiss the editor");
            assert!(
                shapes.iter().any(|shape| matches!(
                    &shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_black_alpha(128)
                )),
                "note modal must paint the dim backdrop"
            );
            let cards = rects_with_radius(&shapes, 8);
            assert_eq!(cards.len(), 1, "expected one radius-8 note card: {cards:?}");
            assert!(
                (cards[0].width() - 492.0).abs() <= 2.0,
                "460px content + 32px padding = 492, got {}",
                cards[0].width()
            );
            let painted = texts(&shapes);
            for expected in ["Custom note", "Example App", "Note", "Save", "Cancel"] {
                assert!(
                    painted.iter().any(|(text, _)| text == expected),
                    "missing {expected:?} in {painted:?}"
                );
            }
            assert!(
                hairline_rects(&shapes)
                    .iter()
                    .any(|(_, fill)| *fill == tokens.divider && is_opaque(*fill)),
                "note footer must sit above an opaque divider hairline"
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "note modal text must not clip"
            );
        }
    }
}
