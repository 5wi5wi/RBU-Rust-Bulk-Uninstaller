//! Confirmation and result dialog for dead uninstall registry keys.

use egui::{Align, Id, Layout, RichText, ScrollArea, Stroke};

use crate::state::dead_registry::DeadRegistryState;
use crate::state::view_model::format_size;
use crate::theme;
use crate::ui::{danger_button, ghost_button, notice, secondary_button, section_title, Tone};
use crate::worker::GuiCommand;

/// Shows the dead-registry dialog. Returns `true` when a restart as admin was requested.
pub fn show(
    ctx: &egui::Context,
    state: &mut DeadRegistryState,
    commands: &std::sync::mpsc::Sender<GuiCommand>,
    elevated: bool,
    can_remove: bool,
) -> bool {
    if !state.open {
        return false;
    }
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(8)
        .inner_margin(16.0);
    let mut restart = false;
    let modal = egui::Modal::new(Id::new("rbu-dead-registry-modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                let title = if state.targets.len() == 1 {
                    "Remove dead registry entry"
                } else {
                    "Remove dead registry entries"
                };
                section_title(ui, title);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.busy {
                        ui.spinner();
                    }
                });
            });

            let total: u64 = state
                .targets
                .iter()
                .filter_map(|target| target.size_bytes)
                .sum();
            let cleared = if total > 0 {
                format!(
                    "Windows reports {} for these entries. Removing the keys clears that footprint.",
                    format_size(Some(total))
                )
            } else {
                "Removing the keys clears these entries from installed-app lists.".into()
            };
            ui.label(
                RichText::new(cleared)
                    .size(12.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(8.0);

            ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    for target in &state.targets {
                        ui.label(
                            RichText::new(&target.display_name)
                                .size(12.5)
                                .color(tokens.text),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(&target.key_path)
                                    .monospace()
                                    .size(11.5)
                                    .color(tokens.text_muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&target.key_path);
                        ui.add_space(6.0);
                    }
                });

            let hklm = state.targets.iter().any(|target| target.requires_elevation);
            if hklm && !elevated {
                ui.add_space(4.0);
                notice(
                    ui,
                    Tone::Warning,
                    "Removing machine-wide HKLM registry entries requires Administrator privileges",
                );
                if secondary_button(ui, "Restart as admin").clicked() {
                    restart = true;
                }
            }

            if state.targets.iter().any(|target| target.install_location_exists) {
                ui.add_space(6.0);
                notice(
                    ui,
                    Tone::Neutral,
                    "An install folder still exists. Only the registry key is removed; files are untouched.",
                );
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "A timestamped .reg backup is written to %LOCALAPPDATA%\\rbu\\backups\\ before the key is deleted.",
                )
                .size(11.5)
                .color(tokens.text_muted),
            );

            if state.busy {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Removing entries and writing backups…")
                        .size(12.0)
                        .color(tokens.text_muted),
                );
            } else if let Some(results) = &state.results {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                let removed = state.removed_count();
                notice(
                    ui,
                    if removed == results.len() {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                    &format!("{removed} of {} entries removed.", results.len()),
                );
                for result in results.iter().filter(|result| result.error.is_some()) {
                    if let Some(error) = &result.error {
                        ui.label(
                            RichText::new(format!("{}: {error}", result.display_name))
                                .size(11.5)
                                .color(tokens.danger),
                        );
                    }
                }
                if let Some(directory) = state.backup_dir() {
                    ui.add_space(6.0);
                    if secondary_button(ui, "Open backup folder").clicked() {
                        commands
                            .send(GuiCommand::OpenFolder { path: directory })
                            .ok();
                    }
                }
            }

            if let Some(error) = &state.error {
                ui.add_space(6.0);
                notice(ui, Tone::Danger, error);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.results.is_some() {
                        if ghost_button(ui, "Close").clicked() {
                            state.close();
                        }
                    } else {
                        let label = if state.targets.len() == 1 {
                            "Remove entry"
                        } else {
                            "Remove entries"
                        };
                        let enabled = (elevated || !hklm)
                            && can_remove
                            && !state.busy
                            && !state.targets.is_empty();
                        if ui
                            .add_enabled_ui(enabled, |ui| danger_button(ui, label))
                            .inner
                            .clicked()
                        {
                            if let Some(ids) = state.begin_remove(elevated) {
                                if commands
                                    .send(GuiCommand::RemoveDeadRegistryEntries { app_ids: ids })
                                    .is_err()
                                {
                                    state.on_failed("The worker is not running.".into());
                                }
                            }
                        }
                        if ui
                            .add_enabled_ui(!state.busy, |ui| ghost_button(ui, "Cancel"))
                            .inner
                            .clicked()
                        {
                            state.close();
                        }
                    }
                });
            });
        });

    if modal.should_close() && !state.busy {
        state.close();
    }
    restart
}
