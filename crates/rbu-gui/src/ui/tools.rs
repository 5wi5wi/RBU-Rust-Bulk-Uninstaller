//! Tools dropdown and utility dialogs.

use egui::{Align, Button, Checkbox, Id, Layout, RichText, Stroke, TextEdit, Vec2};
use rbu_core::{ConfidenceLevel, ProgramFilesCandidate, ProgramFilesReport, RemoveOutcome};

use crate::state::tools::{is_selectable, ToolsState};
use crate::state::view_model::format_size;
use crate::theme;
use crate::ui::history::HistoryUiState;
use crate::ui::{
    self, badge, confidence_tone, danger_button, ghost_button, notice, secondary_button,
    section_title, Tone,
};
use crate::worker::{FolderDeletion, GuiCommand};

enum MenuAction {
    Cleanup,
    DiskCleanup,
    RestorePoint,
    History,
}

const TRIGGER_HEIGHT: f32 = 28.0;
const MENU_WIDTH: f32 = 248.0;
const ITEM_HEIGHT: f32 = 30.0;

/// Top-bar Tools dropdown. Returns `true` when a restart as admin was requested.
pub fn menu(
    ui: &mut egui::Ui,
    tools: &mut ToolsState,
    history: &mut HistoryUiState,
    commands: &std::sync::mpsc::Sender<GuiCommand>,
    wizard_open: bool,
    can_scan: bool,
    history_ready: bool,
) -> bool {
    let tokens = *theme::tokens(ui);
    let font = egui::FontId::proportional(12.5);
    let text_width = ui
        .painter()
        .layout_no_wrap("Tools".to_owned(), font.clone(), tokens.text)
        .size()
        .x;
    // 10 px left inset, 7.5 px gap before the 8 px chevron, 10 px right inset.
    let trigger_width = 10.0 + text_width + 7.5 + 8.0 + 10.0;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(trigger_width, TRIGGER_HEIGHT),
        egui::Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Tools")
    });

    let popup_id = egui::Popup::default_response_id(&response);
    if response.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
        })
    {
        egui::Popup::toggle_id(ui.ctx(), popup_id);
    }
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let lit = response.hovered() || open;
    if lit {
        let fill = if open {
            tokens.overlay_pressed
        } else {
            tokens.overlay_hover
        };
        ui.painter().rect_filled(rect, 6.0, fill);
        ui.painter().rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Inside,
        );
    }

    let text_color = if lit { tokens.text } else { tokens.text_muted };
    let galley = ui
        .painter()
        .layout_no_wrap("Tools".to_owned(), font, text_color);
    ui.painter().galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );

    let chevron_color = if lit { tokens.text } else { tokens.text_muted };
    let chevron = Stroke::new(1.5, chevron_color);
    let center = egui::pos2(rect.right() - 14.0, rect.center().y);
    let direction = if open { -1.0 } else { 1.0 };
    ui.painter().line_segment(
        [
            center + Vec2::new(-4.0, -2.0 * direction),
            center + Vec2::new(0.0, 2.0 * direction),
        ],
        chevron,
    );
    ui.painter().line_segment(
        [
            center + Vec2::new(0.0, 2.0 * direction),
            center + Vec2::new(4.0, -2.0 * direction),
        ],
        chevron,
    );

    let mut action = None;
    egui::Popup::menu(&response)
        .style(move |style: &mut egui::Style| {
            style.visuals.window_fill = tokens.raised;
            style.visuals.window_stroke = Stroke::new(1.0, tokens.border);
            style.visuals.menu_corner_radius = egui::CornerRadius::same(8);
            style.spacing.menu_margin = egui::Margin::same(5);

            let widgets = &mut style.visuals.widgets;
            widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            widgets.inactive.bg_stroke = Stroke::NONE;
            widgets.inactive.fg_stroke.color = tokens.text;
            widgets.hovered.weak_bg_fill = tokens.overlay_hover;
            widgets.hovered.bg_stroke = Stroke::NONE;
            widgets.active.weak_bg_fill = tokens.overlay_pressed;
            widgets.active.bg_stroke = Stroke::NONE;
            widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
            widgets.noninteractive.fg_stroke.color = tokens.text_faint;
        })
        .show(|ui| {
            ui.set_min_width(MENU_WIDTH);
            let cleanup_enabled = can_scan && !wizard_open;
            let cleanup = ui
                .add_enabled(
                    cleanup_enabled,
                    menu_item("Clean up \"Program Files\" folders…"),
                )
                .on_disabled_hover_text(if wizard_open {
                    "Close the uninstall wizard first"
                } else {
                    "Wait for the app scan to finish"
                });
            if cleanup.clicked() {
                action = Some(MenuAction::Cleanup);
                ui.close();
            }
            if ui.add(menu_item("Start Disk Cleanup")).clicked() {
                action = Some(MenuAction::DiskCleanup);
                ui.close();
            }

            ui.add_space(3.0);
            ui.separator();
            ui.add_space(3.0);

            if ui.add(menu_item("Create a new restore point")).clicked() {
                action = Some(MenuAction::RestorePoint);
                ui.close();
            }
            // The log path is only known once the worker reports Ready, so the
            // entry stays disabled until then: opening an unloaded modal would
            // paint nothing while still suppressing every shortcut.
            if ui
                .add_enabled(history_ready, menu_item("Uninstall history…"))
                .on_disabled_hover_text("The app scan is still starting")
                .clicked()
            {
                action = Some(MenuAction::History);
                ui.close();
            }
        });

    match action {
        // Reading the history log stays available while the wizard is open.
        Some(MenuAction::History) => history.begin(),
        _ if wizard_open => {}
        Some(MenuAction::Cleanup) => {
            tools.program_files.begin();
            commands.send(GuiCommand::ScanProgramFilesCleanup).ok();
        }
        Some(MenuAction::DiskCleanup) => {
            commands.send(GuiCommand::StartDiskCleanup).ok();
        }
        Some(MenuAction::RestorePoint) => tools.restore.begin(),
        None => {}
    }
    false
}

fn menu_item(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).size(12.5))
        .min_size(Vec2::new(MENU_WIDTH, ITEM_HEIGHT))
        .corner_radius(6)
}

/// Program Files cleanup and restore point dialogs. Returns `true` to restart elevated.
pub fn show(
    ctx: &egui::Context,
    tools: &mut ToolsState,
    commands: &std::sync::mpsc::Sender<GuiCommand>,
    elevated: bool,
    can_scan: bool,
) -> bool {
    let mut restart = false;

    if tools.program_files.open {
        let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
        let frame = egui::Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(8)
            .inner_margin(16.0);
        let state = &mut tools.program_files;
        let modal = egui::Modal::new(Id::new("rbu-program-files-modal"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(640.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        section_title(ui, "Clean up \"Program Files\" folders");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if state.deleting || state.scanning {
                                ui.spinner();
                            }
                        });
                    });
                    ui.label(
                        RichText::new(
                            "Finds direct child folders that no installed app claims. \
                             Empty folders are selected by default; review everything else.",
                        )
                        .size(12.0)
                        .color(tokens.text_muted),
                    );

                    if !elevated {
                        ui.add_space(8.0);
                        notice(
                            ui,
                            Tone::Warning,
                            "Removing folders under Program Files requires Administrator privileges.",
                        );
                        if secondary_button(ui, "Restart as admin").clicked() {
                            restart = true;
                        }
                    }

                    ui.add_space(8.0);
                    if state.scanning {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Scanning Program Files…").size(12.0));
                        });
                    } else if let Some(report) = state.report.clone() {
                        folder_summary(ui, &report, state.selected_size(), tokens);
                        ui.add_space(6.0);
                        if report.candidates.is_empty() {
                            notice(ui, Tone::Success, "No loose Program Files folders found.");
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(340.0)
                                .show(ui, |ui| {
                                    for candidate in &report.candidates {
                                        folder_row(ui, candidate, state, commands, tokens);
                                    }
                                });
                        }
                        if !report.failures.is_empty() {
                            ui.add_space(6.0);
                            for failure in &report.failures {
                                ui.label(
                                    RichText::new(format!("{}: {}", failure.label, failure.message))
                                        .size(11.0)
                                        .color(tokens.warning),
                                );
                            }
                        }
                    }

                    if !state.deletions.is_empty() {
                        ui.add_space(6.0);
                        deletion_summary(ui, &state.deletions, tokens);
                    }
                    if let Some(error) = &state.error {
                        ui.add_space(6.0);
                        notice(ui, Tone::Danger, error);
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        let can_delete =
                            elevated && can_scan && !state.deleting && !state.scanning
                                && !state.selected.is_empty();
                        let count = state.selected.len();
                        ui.add_enabled_ui(can_delete, |ui| {
                            if state.delete_armed {
                                if danger_button(ui, format!("Confirm delete ({count})")).clicked()
                                {
                                    let paths = state.selected_paths();
                                    state.begin_delete();
                                    commands
                                        .send(GuiCommand::DeleteProgramFilesFolders { paths })
                                        .ok();
                                }
                                if ghost_button(ui, "Keep").clicked() {
                                    state.delete_armed = false;
                                }
                            } else if danger_button(ui, format!("Delete selected ({count})"))
                                .clicked()
                            {
                                // Deleting folders is irreversible, so the first
                                // click only arms the action.
                                state.delete_armed = true;
                            }
                        });

                        if ui
                            .add_enabled_ui(can_scan && !state.deleting, |ui| {
                                ghost_button(ui, "Rescan").clicked()
                            })
                            .inner
                        {
                            state.begin_scan();
                            commands.send(GuiCommand::ScanProgramFilesCleanup).ok();
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ghost_button(ui, "Close").clicked() && !state.deleting {
                                state.open = false;
                            }
                        });
                    });
                });
            });

        if modal.should_close() && !tools.program_files.deleting {
            tools.program_files.open = false;
        }
    }

    if tools.restore.open {
        let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
        let frame = egui::Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(8)
            .inner_margin(16.0);
        let state = &mut tools.restore;
        let modal = egui::Modal::new(Id::new("rbu-restore-point-modal"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(460.0);
                section_title(ui, "Create a new restore point");
                ui.label(
                    RichText::new(
                        "Windows may reject new restore points if System Protection is disabled \
                         or one was created in the last 24 hours.",
                    )
                    .size(12.0)
                    .color(tokens.text_muted),
                );
                ui.add_space(8.0);
                ui.label(RichText::new("Description").size(12.0));
                let edit = ui.add(
                    TextEdit::singleline(&mut state.description)
                        .char_limit(crate::state::tools::MAX_RESTORE_DESCRIPTION)
                        .desired_width(f32::INFINITY),
                );
                if state.focus_pending {
                    edit.request_focus();
                    state.focus_pending = false;
                }

                if !elevated {
                    ui.add_space(8.0);
                    notice(
                        ui,
                        Tone::Warning,
                        "Creating a restore point requires Administrator privileges.",
                    );
                    if secondary_button(ui, "Restart as admin").clicked() {
                        restart = true;
                    }
                }

                if state.busy {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Creating restore point…").size(12.0));
                    });
                }

                if let Some(result) = &state.result {
                    ui.add_space(8.0);
                    match result {
                        Ok(message) => notice(ui, Tone::Success, message),
                        Err(message) => notice(ui, Tone::Warning, message),
                    }
                }

                ui.separator();
                ui.horizontal(|ui| {
                    let can_create =
                        elevated && !state.busy && !state.description.trim().is_empty();
                    let mut create = false;
                    ui.add_enabled_ui(can_create, |ui| {
                        create = ui::primary_button(ui, "Create").clicked();
                    });
                    if create {
                        if let Some(description) = state.begin_create() {
                            commands
                                .send(GuiCommand::CreateRestorePoint { description })
                                .ok();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, "Close").clicked() && !state.busy {
                            state.open = false;
                        }
                    });
                });
            });

        if modal.should_close() && !tools.restore.busy {
            tools.restore.open = false;
        }
    }

    restart
}

fn folder_summary(
    ui: &mut egui::Ui,
    report: &ProgramFilesReport,
    selected_size: u64,
    tokens: &theme::Tokens,
) {
    let empty = report
        .candidates
        .iter()
        .filter(|candidate| candidate.empty)
        .count();
    let loose = report.candidates.len().saturating_sub(empty);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{empty} empty · {loose} unclaimed"))
                .size(12.0)
                .color(tokens.text_muted),
        );
        ui.separator();
        ui.label(
            RichText::new(format!("{} selected", format_size(Some(selected_size))))
                .size(12.0)
                .color(tokens.text_muted),
        );
    });
}

fn folder_row(
    ui: &mut egui::Ui,
    candidate: &ProgramFilesCandidate,
    state: &mut crate::state::tools::ProgramFilesState,
    commands: &std::sync::mpsc::Sender<GuiCommand>,
    tokens: &theme::Tokens,
) {
    let name = candidate
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| candidate.path.display().to_string());
    let mut checked = state.selected.contains(&candidate.path);
    let selectable = is_selectable(candidate) && !state.scanning && !state.deleting;

    ui.push_id(&candidate.path, |ui| {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(selectable, Checkbox::new(&mut checked, &name))
                .on_hover_text(candidate.path.display().to_string())
                .changed()
            {
                state.toggle(&candidate.path);
            }
            let tone = if candidate.empty {
                Tone::Success
            } else {
                confidence_tone(candidate.confidence)
            };
            badge(
                ui,
                if candidate.empty {
                    "Empty folder"
                } else {
                    "Unclaimed leftover"
                },
                tone,
                if candidate.empty {
                    "The folder is empty and can be removed safely"
                } else {
                    "No installed application claims this folder"
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format_size(Some(candidate.size_bytes)))
                        .monospace()
                        .size(11.5)
                        .color(tokens.text_muted),
                );
                if ghost_button(ui, "Open folder").clicked() {
                    commands
                        .send(GuiCommand::OpenFolder {
                            path: candidate.path.clone(),
                        })
                        .ok();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            let reason = if candidate.reasons.is_empty() {
                "no installed app claims this folder".to_string()
            } else {
                candidate.reasons.join(" · ")
            };
            ui.label(RichText::new(reason).size(11.0).color(tokens.text_faint));
        });
        if candidate.confidence == ConfidenceLevel::Bad {
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.label(
                    RichText::new("Contains binaries outside an app install; not selectable.")
                        .size(11.0)
                        .color(tokens.warning),
                );
            });
        }
    });
}

fn deletion_summary(ui: &mut egui::Ui, deletions: &[FolderDeletion], tokens: &theme::Tokens) {
    let failed: Vec<&FolderDeletion> = deletions.iter().filter(|d| d.error.is_some()).collect();
    let removed = deletions.len().saturating_sub(failed.len());
    if failed.is_empty() {
        notice(
            ui,
            Tone::Success,
            &format!("Moved {removed} folder(s) to the Recycle Bin."),
        );
    } else {
        notice(
            ui,
            Tone::Warning,
            &format!(
                "Removed {removed} folder(s); {} could not be removed.",
                failed.len()
            ),
        );
        for deletion in failed {
            let reason = deletion.error.as_deref().unwrap_or("unknown error");
            ui.label(
                RichText::new(format!("{}: {reason}", deletion.path.display()))
                    .size(11.0)
                    .color(tokens.warning),
            );
        }
    }
    if let Some(outcome) = deletions
        .iter()
        .find_map(|deletion| deletion.outcome.as_ref())
    {
        let label = match outcome {
            RemoveOutcome::Recycled => "Moved to the Recycle Bin",
            RemoveOutcome::PermanentlyDeleted => "Deleted permanently",
        };
        ui.label(RichText::new(label).size(11.0).color(tokens.text_faint));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2};

    #[test]
    fn trigger_opens_menu_on_pointer_click() {
        let ctx = egui::Context::default();
        let mut tools = ToolsState::default();
        let (commands, _events) = std::sync::mpsc::channel();
        let pos = Pos2::new(30.0, 20.0);

        let mut frame = |events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(400.0, 300.0),
                )),
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                menu(
                    ui,
                    &mut tools,
                    &mut HistoryUiState::default(),
                    &commands,
                    false,
                    true,
                    true,
                );
            });
        };

        frame(vec![Event::PointerMoved(pos)]);
        frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);

        assert!(
            egui::Popup::is_any_open(&ctx),
            "Tools menu should open after a click on the trigger"
        );
    }
}
