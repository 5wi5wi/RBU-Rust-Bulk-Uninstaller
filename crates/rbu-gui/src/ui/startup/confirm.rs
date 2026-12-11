//! Startup delete confirmation and its row-menu copy actions.

use super::*;

pub(super) fn copy_item(
    ui: &mut Ui,
    label: &str,
    noun: &str,
    value: Option<&str>,
    actions: &mut Vec<StartupAction>,
) {
    let value = value.filter(|value| !value.trim().is_empty());
    if ui
        .add_enabled(value.is_some(), egui::Button::new(label))
        .clicked()
    {
        if let Some(value) = value {
            actions.push(StartupAction::Copy {
                label: noun.to_owned(),
                text: value.to_owned(),
            });
        }
        ui.close();
    }
}

pub fn show_delete_confirm(
    ctx: &Context,
    state: &mut StartupUiState,
    commands: &Sender<GuiCommand>,
) {
    let Some(id) = state.delete_target.clone() else {
        return;
    };
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let name = state
        .listing
        .as_ref()
        .and_then(|listing| listing.entries.iter().find(|entry| entry.id == id))
        .map(|entry| entry.name.clone());
    let mut confirm = false;
    let modal = egui::Modal::new(egui::Id::new("rbu-startup-delete-modal"))
        .backdrop_color(egui::Color32::from_black_alpha(120))
        .frame(
            egui::Frame::new()
                .fill(tokens.surface)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(8)
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(theme::semibold("Delete startup entry?", 16.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new("This removes the entry from the system.")
                    .size(12.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(6.0);
            match &name {
                Some(name) => {
                    ui.label(theme::semibold(name, 13.0));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&id)
                            .font(egui::FontId::monospace(11.5))
                            .color(tokens.text_muted),
                    );
                }
                None => {
                    // The listing refreshed while the dialog was open.
                    ui.label(
                        RichText::new("This entry is no longer in the list.")
                            .size(12.0)
                            .color(tokens.text_muted),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&id)
                            .font(egui::FontId::monospace(11.5))
                            .color(tokens.text_faint),
                    );
                }
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "Delete").clicked() {
                    confirm = true;
                }
                if ghost_button(ui, "Cancel").clicked() {
                    ui.close();
                }
            });
        });
    if confirm {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::DeleteStartup { id });
        state.delete_target = None;
    } else if modal.should_close() {
        state.delete_target = None;
    }
}
