use egui::{Align, Context, Frame, Key, Layout, Margin, TextEdit};

use crate::theme;
use crate::ui::{ghost_button, primary_button, section_title};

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
    let tokens = theme::tokens_for(dark);
    let frame = Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(Margin::same(16));

    let mut save = None;
    let mut cancel = false;
    let modal = egui::Modal::new(egui::Id::new("rbu-note-modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(theme::semibold("Custom note", 16.0));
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
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save_button = primary_button(ui, "Save");
                if ui.add(save_button).clicked() {
                    save = Some((edit.app_id.clone(), edit.text.clone()));
                }
                let cancel_button = ghost_button(ui, "Cancel");
                if ui.add(cancel_button).clicked() {
                    cancel = true;
                }
            });
        });

    if modal.should_close() {
        cancel = true;
    }
    if save.is_some() || cancel {
        *editor = None;
    }
    save
}
