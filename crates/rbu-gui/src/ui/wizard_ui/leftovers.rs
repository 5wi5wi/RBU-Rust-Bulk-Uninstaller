//! Leftovers stage: confidence groups, selection, manual-review actions, and
//! the clean action.

use super::*;

/// What a manual-review row asked for this frame.
///
/// Collected instead of sent inline because the row loop only holds `&wizard`;
/// mutating the wizard and the command channel happens once, after the scroll
/// area, exactly like the checkbox toggles below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManualRequest {
    DisableTask,
    OpenRegedit,
    OpenServices,
}

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
) {
    let tokens = *theme::tokens(ui);
    let force = wizard.is_force();
    // Force runs always back up registry leftovers, regardless of the native
    // per-run toggle (which is hidden in Force mode).
    let backup_registry = force || wizard.options.backup_registry;
    if force {
        notice(
            ui,
            Tone::Danger,
            "Force Uninstall run: the vendor uninstaller was skipped. Only detected leftover files, registry keys, and shortcuts are shown. Registry backups are mandatory.",
        );
        ui.add_space(8.0);
    }
    if wizard.leftover_scanning {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Scanning leftovers for apps that uninstalled successfully…")
                        .size(12.0)
                        .color(tokens.text_muted),
                );
            });
        });
        return;
    }

    let failed_count = wizard.failed_results().count();
    if failed_count > 0 {
        notice(
            ui,
            Tone::Warning,
            &format!(
                "{failed_count} uninstall(s) failed; leftovers only cover apps that uninstalled successfully."
            ),
        );
        for result in wizard.failed_results() {
            let exit = result
                .exit_code
                .map(|code| format!("exit {code}"))
                .unwrap_or_else(|| "no exit code".into());
            ui.label(
                RichText::new(format!(
                    "{} — {} — {}",
                    result.display_name,
                    exit,
                    result.message.as_deref().unwrap_or("failed")
                ))
                .size(11.0)
                .color(tokens.danger),
            );
        }
        ui.add_space(8.0);
    }

    if wizard.leftovers.is_empty() {
        let succeeded = wizard.succeeded_count();
        if succeeded == 0 {
            notice(
                ui,
                Tone::Warning,
                "No apps uninstalled successfully, so leftovers were not scanned.",
            );
        } else if wizard.has_failures() {
            notice(
                ui,
                Tone::Warning,
                "No leftover candidates found for the apps that uninstalled successfully, but some uninstalls failed.",
            );
        } else {
            notice(ui, Tone::Success, "No leftover candidates found.");
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, "Close").clicked() {
                wizard.close();
            }
        });
        return;
    }

    if !backup_registry {
        notice(
            ui,
            Tone::Warning,
            "Backup is off: registry candidates are shown but cannot be cleaned.",
        );
        ui.add_space(8.0);
    }
    ui.horizontal(|ui| {
        if secondary_button(ui, "Select safe").clicked() {
            wizard.select_safe_leftovers();
        }
        if ghost_button(ui, "Clear").clicked() {
            wizard.clear_leftovers();
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{} selected of {} candidates",
                wizard.leftover_selected.len(),
                wizard.leftovers.len()
            ))
            .size(11.0)
            .color(tokens.text_muted),
        );
    });
    ui.add_space(6.0);

    let mut toggled = None;
    let mut pending: Vec<(String, ManualRequest)> = Vec::new();
    ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for (level, indices) in wizard.groups() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    badge(
                        ui,
                        level.label(),
                        confidence_tone(level),
                        "Confidence level",
                    );
                    ui.label(theme::semibold(
                        format!("{} candidate(s)", indices.len()),
                        12.0,
                    ));
                });
                ui.add_space(4.0);
                for index in indices {
                    let candidate = &wizard.leftovers[index];
                    let selectable = is_selectable(candidate);
                    let mut selected = wizard.leftover_selected.contains(&candidate.id);
                    ui.horizontal(|ui| {
                        let response =
                            ui.add_enabled(selectable, egui::Checkbox::new(&mut selected, ""));
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Checkbox,
                                selectable,
                                selected,
                                "Select leftover candidate",
                            )
                        });
                        if response.changed() {
                            toggled = Some(candidate.id.clone());
                        }
                        ui.label(
                            RichText::new(candidate.kind.label())
                                .size(11.0)
                                .color(tokens.text_muted),
                        );
                        let reason = candidate
                            .reasons
                            .first()
                            .cloned()
                            .unwrap_or_else(|| candidate.id.clone());
                        // The path is what gets truncated, so it leads the tooltip.
                        let tooltip = format!("{}\n{reason}", candidate.display);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&candidate.display)
                                    .size(12.0)
                                    .color(tokens.text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(tooltip);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format_size(candidate.size_bytes))
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text_muted),
                            );
                            if candidate.manual_only {
                                badge(
                                    ui,
                                    "manual review",
                                    Tone::Warning,
                                    "Services and scheduled tasks are not deleted automatically",
                                );
                            }
                            if candidate.kind.is_registry() {
                                badge(
                                    ui,
                                    "registry",
                                    Tone::Accent,
                                    "Registry candidates require a .reg backup",
                                );
                            }
                        });
                    });
                    // Services and scheduled tasks are never deleted
                    // automatically: the row carries the repair action instead.
                    if candidate.manual_only {
                        manual_action_row(ui, wizard, candidate, elevated, &tokens, &mut pending);
                    }
                }
            });
            ui.add_space(6.0);
        }
        if !wizard.leftover_failures.is_empty() {
            ui.add_space(2.0);
            notice(
                ui,
                Tone::Warning,
                "Some leftover locations could not be scanned.",
            );
            for failure in &wizard.leftover_failures {
                ui.label(
                    RichText::new(format!("{}: {}", failure.label, failure.message))
                        .size(11.0)
                        .color(tokens.warning),
                );
            }
        }
    });
    if let Some(id) = toggled {
        wizard.toggle_leftover(&id);
    }
    for (candidate_id, request) in pending {
        apply_manual_request(wizard, commands, &candidate_id, request);
    }

    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let candidate_ids: Vec<String> = wizard
            .cleanup_candidates(backup_registry)
            .into_iter()
            .map(|candidate| candidate.id.clone())
            .collect();
        let count = candidate_ids.len();
        if ui
            .add_enabled_ui(!candidate_ids.is_empty() && !wizard.cleanup_pending, |ui| {
                primary_button(ui, format!("Clean {count} candidate(s)"))
            })
            .inner
            .clicked()
            && wizard.begin_cleanup()
            && commands
                .send(GuiCommand::Cleanup {
                    candidate_ids,
                    backup_registry,
                    schedule_reboot_delete: false,
                })
                .is_err()
        {
            wizard.on_cleanup_failure("The engine worker is not running".into());
        }
        if wizard.cleanup_pending {
            ui.spinner();
            ui.label(
                RichText::new("Cleaning selected leftovers…")
                    .size(11.0)
                    .color(tokens.text_muted),
            );
        }
        if ghost_button(ui, "Close").clicked() {
            wizard.close();
        }
    });
}

/// Whether disabling a task must wait for elevation.
///
/// Only a proven user-scoped task can be disabled unelevated; a machine-wide
/// task and an unknown-scope task (`None`) are both blocked conservatively.
fn disable_task_blocked(scope: Option<rbu_core::StartupScope>, elevated: bool) -> bool {
    scope != Some(rbu_core::StartupScope::User) && !elevated
}

/// Second line of a manual-review row: the status of the last action and the
/// repair actions themselves.
///
/// The actions sit under the row rather than inside it: a service's two
/// buttons plus a 34px row would squeeze the path to nothing, and DESIGN.md
/// wants the leftover text readable before the buttons are.
fn manual_action_row(
    ui: &mut Ui,
    wizard: &WizardState,
    candidate: &rbu_core::JunkCandidate,
    elevated: bool,
    tokens: &theme::Tokens,
    pending: &mut Vec<(String, ManualRequest)>,
) {
    let action = wizard.manual_action(&candidate.id);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        status_text(ui, &action, tokens);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match candidate.kind {
                rbu_core::JunkKind::ScheduledTask => {
                    // Only a proven user task needs no administrator rights;
                    // machine-wide and unknown-scope tasks stay gated until
                    // elevated. The worker repeats the machine-wide guard.
                    let scope = wizard.task_scope(&candidate.id);
                    let blocked = disable_task_blocked(scope, elevated);
                    let busy = action.is_busy();
                    let enabled = !busy && !blocked;
                    // The label stays constant; the status line names the
                    // progress, so the row never reads as two different actions.
                    let response = ui
                        .add_enabled_ui(enabled, |ui| secondary_button(ui, "Disable task"))
                        .inner;
                    let response = if scope.is_none() {
                        if enabled {
                            response.on_hover_text("The task's scope could not be determined")
                        } else {
                            response
                                .on_disabled_hover_text("The task's scope could not be determined")
                        }
                    } else if blocked {
                        response.on_disabled_hover_text(
                            "Restart RBU as administrator to disable a machine-wide task",
                        )
                    } else {
                        response.on_hover_text("Disable this task without deleting it")
                    };
                    if response.clicked() {
                        pending.push((candidate.id.clone(), ManualRequest::DisableTask));
                    }
                }
                rbu_core::JunkKind::Service => {
                    if ghost_button(ui, "Open Services")
                        .on_hover_text("Open the Windows Services console")
                        .clicked()
                    {
                        pending.push((candidate.id.clone(), ManualRequest::OpenServices));
                    }
                    let has_key = candidate.registry_key.is_some();
                    let response = ui
                        .add_enabled_ui(has_key, |ui| secondary_button(ui, "Open in Regedit"))
                        .inner;
                    let response = if has_key {
                        response.on_hover_text("Jump to this service's registry key")
                    } else {
                        response.on_disabled_hover_text("This candidate has no registry key")
                    };
                    if response.clicked() {
                        pending.push((candidate.id.clone(), ManualRequest::OpenRegedit));
                    }
                }
                _ => {}
            }
        });
    });
    ui.add_space(4.0);
}

/// One-line result of the row's last action; the full text stays in a tooltip.
fn status_text(ui: &mut Ui, action: &crate::state::wizard::ManualAction, tokens: &theme::Tokens) {
    use crate::state::wizard::ManualAction;
    let (text, color) = match action {
        ManualAction::Idle => return,
        ManualAction::Busy => ("Disabling…", tokens.text_muted),
        ManualAction::Done(message) => (message.as_str(), tokens.success),
        ManualAction::Failed(message) => (message.as_str(), tokens.danger),
    };
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(color)).truncate())
        .on_hover_text(text);
}

/// Sends the collected manual-review request.
///
/// Only the scheduled-task disable tracks a pending state: opening Regedit or
/// Services is a navigation with no result to wait for.
fn apply_manual_request(
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    candidate_id: &str,
    request: ManualRequest,
) {
    match request {
        ManualRequest::DisableTask => {
            if !wizard.begin_manual_action(candidate_id) {
                return;
            }
            let task_file = wizard
                .leftovers
                .iter()
                .find(|candidate| candidate.id == candidate_id)
                .and_then(|candidate| candidate.path.clone());
            let Some(task_file) = task_file else {
                wizard.finish_manual_action(
                    candidate_id,
                    Err("The task definition file is unavailable.".to_owned()),
                );
                return;
            };
            if commands
                .send(GuiCommand::DisableScheduledTask {
                    candidate_id: candidate_id.to_owned(),
                    task_file,
                })
                .is_err()
            {
                wizard.finish_manual_action(
                    candidate_id,
                    Err("The engine worker is not running".to_owned()),
                );
            }
        }
        ManualRequest::OpenRegedit => {
            let key = wizard
                .leftovers
                .iter()
                .find(|candidate| candidate.id == candidate_id)
                .and_then(|candidate| candidate.registry_key.clone());
            match key {
                Some(key) => {
                    let _ = commands.send(GuiCommand::OpenRegeditKey { key });
                }
                None => {
                    wizard.error = Some("This candidate has no registry key".to_owned());
                }
            }
        }
        ManualRequest::OpenServices => {
            if commands.send(GuiCommand::OpenServices).is_err() {
                wizard.error = Some("The engine worker is not running".to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::disable_task_blocked;
    use rbu_core::StartupScope;

    #[test]
    fn disable_task_gate_blocks_non_user_scopes_when_unelevated() {
        assert!(disable_task_blocked(None, false));
        assert!(disable_task_blocked(Some(StartupScope::Machine), false));
        assert!(!disable_task_blocked(Some(StartupScope::User), false));
        assert!(!disable_task_blocked(None, true));
        assert!(!disable_task_blocked(Some(StartupScope::Machine), true));
        assert!(!disable_task_blocked(Some(StartupScope::User), true));
    }
}
