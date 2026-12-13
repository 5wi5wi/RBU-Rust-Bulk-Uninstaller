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
    if state.delete_targets.is_empty() {
        return;
    }
    let targets = state.delete_targets.clone();
    let multiple = targets.len() > 1;
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    // Names for the entries that are still listed; a refresh can drop the rest
    // while the dialog is open.
    let names: Vec<String> = targets
        .iter()
        .filter_map(|id| {
            state
                .listing
                .as_ref()
                .and_then(|listing| listing.entries.iter().find(|entry| &entry.id == id))
                .map(|entry| entry.name.clone())
        })
        .collect();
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
            if multiple {
                ui.label(theme::semibold(
                    format!("Delete {} startup entries?", targets.len()),
                    16.0,
                ));
            } else {
                ui.label(theme::semibold("Delete startup entry?", 16.0));
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("This removes the entry from the system.")
                    .size(12.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(6.0);
            match names.len() {
                0 => {
                    ui.label(
                        RichText::new("These entries are no longer in the list.")
                            .size(12.0)
                            .color(tokens.text_muted),
                    );
                }
                1 => {
                    ui.label(theme::semibold(&names[0], 13.0));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&targets[0])
                            .font(egui::FontId::monospace(11.5))
                            .color(tokens.text_muted),
                    );
                }
                _ => {
                    for name in names.iter().take(3) {
                        ui.label(theme::semibold(name, 13.0));
                    }
                    if names.len() > 3 {
                        ui.label(
                            RichText::new(format!("and {} more", names.len() - 3))
                                .size(12.0)
                                .color(tokens.text_muted),
                        );
                    }
                }
            }
            if names.len() < targets.len() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Some of them are no longer in the list.")
                        .size(11.0)
                        .color(tokens.text_faint),
                );
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if multiple {
                    format!("Delete {}", targets.len())
                } else {
                    "Delete".to_owned()
                };
                if danger_button(ui, label).clicked() {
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
        for id in &targets {
            let _ = commands.send(GuiCommand::DeleteStartup { id: id.clone() });
        }
        state.delete_targets.clear();
    } else if modal.should_close() {
        state.delete_targets.clear();
    }
}
