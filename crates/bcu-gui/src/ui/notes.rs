use egui::{Context, TextEdit};

pub struct NoteEditor {
    pub app_id: String,
    pub app_name: String,
    pub text: String,
}

/// Returns `(app_id, note)` when the user saves.
pub fn show(ctx: &Context, editor: &mut Option<NoteEditor>) -> Option<(String, String)> {
    let edit = editor.as_mut()?;
    let mut save = None;
    let mut cancel = false;
    let mut open = true;
    egui::Window::new("Custom note")
        .collapsible(false)
        .resizable(true)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(&edit.app_name);
            ui.add_space(4.0);
            ui.add(
                TextEdit::multiline(&mut edit.text)
                    .desired_rows(4)
                    .desired_width(420.0)
                    .hint_text("Notes are stored by stable app id and survive rescans"),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    save = Some((edit.app_id.clone(), edit.text.clone()));
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if save.is_some() || cancel || !open {
        *editor = None;
    }
    save
}
