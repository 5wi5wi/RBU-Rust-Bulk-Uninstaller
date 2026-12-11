use std::collections::BTreeSet;
use std::sync::mpsc::Sender;

use egui::{Align, Layout, Margin, RichText, ScrollArea, Ui};
use rbu_core::{AppEntry, AppSource, CleanupStatus, QueueControl, QueueItemStatus};

use crate::state::view_model::{format_size, installer_label, quiet_label};
use crate::state::wizard::{is_machine_wide, is_selectable, WizardState, WizardStep};
use crate::theme;
use crate::ui::{
    badge, cleanup_status_label, cleanup_status_tone, confidence_tone, danger_button, ghost_button,
    notice, primary_button, secondary_button, section_title, status_label, status_tone, Tone,
};
use crate::worker::GuiCommand;

const STEPS: [(WizardStep, &str); 4] = [
    (WizardStep::Review, "Review"),
    (WizardStep::Options, "Options"),
    (WizardStep::Running, "Progress"),
    (WizardStep::Leftovers, "Leftovers"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepState {
    Complete,
    Current,
    Upcoming,
}

fn step_state(step: WizardStep, candidate: WizardStep) -> StepState {
    if step == WizardStep::Done {
        return StepState::Complete;
    }
    let current = STEPS
        .iter()
        .position(|(value, _)| *value == step)
        .unwrap_or(0);
    let index = STEPS
        .iter()
        .position(|(value, _)| *value == candidate)
        .unwrap_or(0);
    match index.cmp(&current) {
        std::cmp::Ordering::Less => StepState::Complete,
        std::cmp::Ordering::Equal => StepState::Current,
        std::cmp::Ordering::Greater => StepState::Upcoming,
    }
}

pub struct WizardOutput {
    pub restart: bool,
    pub remove_dead: Vec<String>,
}

pub fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    dead: &BTreeSet<String>,
) -> WizardOutput {
    let tokens = *theme::tokens(ui);
    ui.set_max_width(980.0);
    ui.horizontal(|ui| {
        ui.label(theme::semibold("Bulk Uninstall", 16.0));
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "{} app(s) · {}",
                wizard.apps.len(),
                format_size(Some(
                    wizard
                        .apps
                        .iter()
                        .filter_map(|app| app.estimated_size_bytes)
                        .sum()
                ))
            ))
            .size(11.0)
            .color(tokens.text_muted),
        );
    });
    if let Some(error) = &wizard.error {
        ui.add_space(6.0);
        notice(ui, Tone::Danger, error);
    }
    ui.add_space(10.0);
    step_indicator(ui, wizard.step);
    ui.add_space(12.0);

    let mut output = WizardOutput {
        restart: false,
        remove_dead: Vec::new(),
    };
    match wizard.step {
        WizardStep::Review => {
            output.restart = review(ui, wizard, elevated, dead, &mut output.remove_dead)
        }
        WizardStep::Options => output.restart = options(ui, wizard, commands, elevated),
        WizardStep::Running => {
            output.remove_dead = running(ui, wizard, commands, dead).unwrap_or_default()
        }
        WizardStep::Leftovers => leftovers(ui, wizard, commands),
        WizardStep::Done => output.remove_dead = done(ui, wizard, dead).unwrap_or_default(),
    }

    show_consent(ui.ctx(), wizard, commands);
    output
}

fn step_indicator(ui: &mut Ui, step: WizardStep) {
    let tokens = *theme::tokens(ui);
    ui.horizontal(|ui| {
        for (index, (candidate, label)) in STEPS.iter().enumerate() {
            let state = step_state(step, *candidate);
            let (fill, stroke, color) = match state {
                StepState::Complete => (tokens.accent_soft, tokens.accent_text, tokens.accent_text),
                StepState::Current => (tokens.accent, tokens.accent, egui::Color32::WHITE),
                StepState::Upcoming => (tokens.surface, tokens.border, tokens.text_muted),
            };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 10.0, fill);
            ui.painter()
                .circle_stroke(rect.center(), 10.0, egui::Stroke::new(1.0, stroke));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{}", index + 1),
                egui::FontId::new(10.0, egui::FontFamily::Proportional),
                color,
            );
            ui.label(
                RichText::new(*label)
                    .size(12.0)
                    .color(if state == StepState::Upcoming {
                        tokens.text_faint
                    } else {
                        tokens.text
                    }),
            );
            if index + 1 < STEPS.len() {
                let (line, _) = ui.allocate_exact_size(egui::vec2(20.0, 1.0), egui::Sense::hover());
                ui.painter().rect_filled(line, 0.0, tokens.border);
            }
        }
        if step == WizardStep::Done {
            ui.add_space(6.0);
            badge(ui, "Complete", Tone::Success, "Bulk uninstall finished");
        }
    });
}

fn dead_action_label(count: usize) -> String {
    if count == 1 {
        "Remove dead registry entry…".to_string()
    } else {
        format!("Remove {count} dead registry entries…")
    }
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    crate::ui::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

fn review(
    ui: &mut Ui,
    wizard: &mut WizardState,
    elevated: bool,
    dead: &BTreeSet<String>,
    remove_dead: &mut Vec<String>,
) -> bool {
    let tokens = *theme::tokens(ui);
    let restart = elevation_notice(ui, wizard, elevated);
    let mut remove = None;
    card(ui, |ui| {
        section_title(ui, "Selected apps");
        ui.add_space(4.0);
        ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
            for (index, app) in wizard.apps.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(theme::semibold(&app.display_name, 13.0));
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {}",
                                installer_label(app.installer_type),
                                quiet_label(app.quiet_support),
                                app.source_label()
                            ))
                            .size(11.0)
                            .color(tokens.text_muted),
                        );
                        for warning in app_warnings(app) {
                            ui.label(RichText::new(warning).size(11.0).color(tokens.warning));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ghost_button(ui, "Remove").clicked() {
                            remove = Some(index);
                        }
                    });
                });
                if index + 1 < wizard.apps.len() {
                    crate::ui::hairline(ui, tokens.divider);
                }
            }
        });
    });
    if let Some(index) = remove {
        wizard.remove_app(index);
    }
    let dead_ids = wizard.dead_registry_queued_ids(dead);
    if !dead_ids.is_empty() {
        ui.add_space(6.0);
        notice(
            ui,
            Tone::Warning,
            "Some selected apps have no uninstaller executable and cannot run normally.",
        );
        if secondary_button(ui, "Remove dead entries instead…").clicked() {
            remove_dead.extend(dead_ids);
            wizard.close();
        }
    }
    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui
            .add_enabled_ui(!wizard.apps.is_empty(), |ui| primary_button(ui, "Next"))
            .inner
            .clicked()
        {
            wizard.begin_options();
        }
        if ghost_button(ui, "Cancel").clicked() {
            wizard.close();
        }
    });
    restart
}

fn elevation_notice(ui: &mut Ui, wizard: &mut WizardState, elevated: bool) -> bool {
    if elevated || !wizard.options.quiet {
        return false;
    }
    let per_machine = wizard
        .apps
        .iter()
        .filter(|app| is_machine_wide(app))
        .count();
    if per_machine == 0 {
        return false;
    }
    notice(
        ui,
        Tone::Warning,
        &format!(
            "{per_machine} selected app(s) are per-machine installs. Quiet uninstall likely needs administrator rights; msiexec /qn cannot show an elevation prompt."
        ),
    );
    ui.add_space(4.0);
    let mut restart = false;
    ui.horizontal(|ui| {
        if secondary_button(ui, "Restart as admin").clicked() {
            restart = true;
        }
        if secondary_button(ui, "Use interactive mode").clicked() {
            wizard.options.quiet = false;
        }
    });
    ui.add_space(8.0);
    restart
}

fn option_row(ui: &mut Ui, value: &mut bool, label: &str, description: &str, tooltip: &str) {
    let tokens = *theme::tokens(ui);
    ui.checkbox(value, label).on_hover_text(tooltip);
    ui.label(
        RichText::new(description)
            .size(11.0)
            .color(tokens.text_muted),
    );
    ui.add_space(4.0);
}

fn options(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
) -> bool {
    card(ui, |ui| {
        section_title(ui, "Uninstall behavior");
        ui.add_space(4.0);
        option_row(
            ui,
            &mut wizard.options.quiet,
            "Quiet mode",
            "Use silent commands when available; otherwise run interactively.",
            "Use silent uninstall commands when available; otherwise run interactively",
        );
        option_row(
            ui,
            &mut wizard.options.kill_locking,
            "Automatically end locking processes",
            "When off, each locked app asks for consent before processes are ended.",
            "When off, each locked app asks for consent before processes are ended",
        );
    });
    ui.add_space(8.0);
    let restart = elevation_notice(ui, wizard, elevated);
    card(ui, |ui| {
        section_title(ui, "Safety");
        ui.add_space(4.0);
        option_row(
            ui,
            &mut wizard.options.restore_point,
            "Create restore point",
            "Needs elevation. If creation fails, the bulk run aborts.",
            "Restore point creation needs elevation; failure aborts the bulk run",
        );
        option_row(
            ui,
            &mut wizard.options.backup_registry,
            "Back up registry leftovers before cleanup",
            "Registry leftovers always need a .reg backup; otherwise they are kept.",
            "Registry leftovers always need a .reg backup. If this is off, registry leftovers are kept and only files are cleaned.",
        );
    });

    let missing_quiet = wizard
        .apps
        .iter()
        .filter(|app| {
            app.quiet_uninstall_string
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        })
        .count();
    if missing_quiet > 0 {
        ui.add_space(8.0);
        notice(
            ui,
            Tone::Warning,
            &format!(
                "{missing_quiet} app(s) have no quiet command and may show an interactive uninstaller."
            ),
        );
    }
    if !wizard.options.backup_registry {
        ui.add_space(8.0);
        notice(
            ui,
            Tone::Warning,
            "Backup is off: registry leftover keys will not be deleted.",
        );
    }

    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if primary_button(ui, "Start uninstall").clicked() {
            let ids = wizard.start();
            if commands
                .send(GuiCommand::StartUninstall {
                    app_ids: ids,
                    options: wizard.options,
                })
                .is_err()
            {
                wizard.error = Some("The engine worker is not running".into());
            }
        }
        if secondary_button(ui, "Back").clicked() {
            wizard.back_to_review();
        }
        if ghost_button(ui, "Cancel").clicked() {
            wizard.close();
        }
    });
    restart
}

fn running(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    dead: &BTreeSet<String>,
) -> Option<Vec<String>> {
    let tokens = *theme::tokens(ui);
    let queue_finished = wizard.queue_finished();
    let mut remove_dead = None;
    let fraction = if wizard.total == 0 {
        0.0
    } else {
        (wizard.finished as f32 / wizard.total as f32).clamp(0.0, 1.0)
    };
    ui.label(theme::semibold(
        format!("Uninstalling {} of {}", wizard.finished, wizard.total),
        13.0,
    ));
    ui.add_space(4.0);
    ui.add(egui::ProgressBar::new(fraction).text(format!(
        "{} / {} app(s) finished",
        wizard.finished, wizard.total
    )));
    ui.add_space(6.0);
    if !queue_finished {
        ui.horizontal(|ui| {
            if danger_button(ui, "Abort")
                .on_hover_text("Stop the queue after the current app")
                .clicked()
            {
                let _ = commands.send(GuiCommand::QueueControl(QueueControl::Abort));
            }
            if secondary_button(ui, "Skip current")
                .on_hover_text("Skip the app that is running now")
                .clicked()
            {
                let _ = commands.send(GuiCommand::QueueControl(QueueControl::SkipCurrent));
            }
        });
    }
    ui.add_space(8.0);

    if queue_finished {
        let failed_count = wizard.failed_results().count();
        let succeeded = wizard.succeeded_count();
        let dead_failed = wizard.dead_registry_failed_ids(dead);
        if failed_count > 0 {
            notice(
                ui,
                Tone::Danger,
                &format!(
                    "{failed_count} uninstall(s) failed. Leftovers were only scanned for apps that uninstalled successfully."
                ),
            );
            ui.add_space(4.0);
            card(ui, |ui| {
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
                        .size(12.0)
                        .color(tokens.danger),
                    );
                }
            });
            ui.add_space(6.0);
        } else if succeeded == 0 {
            notice(
                ui,
                Tone::Warning,
                "No applications were uninstalled; leftovers were not scanned.",
            );
            ui.add_space(6.0);
        }
        let leftovers_ready = !wizard.leftover_scanning && !wizard.leftovers.is_empty();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if leftovers_ready && primary_button(ui, "Review leftovers").clicked() {
                wizard.step = WizardStep::Leftovers;
            }
            if ghost_button(ui, "Close").clicked() {
                wizard.close();
            }
            if !dead_failed.is_empty() {
                let label = dead_action_label(dead_failed.len());
                if secondary_button(ui, label).clicked() {
                    wizard.close();
                    remove_dead = Some(dead_failed);
                }
            }
        });
        ui.add_space(8.0);
    }

    egui::Frame::new()
        .fill(tokens.sunken)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(6)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new("Live log")
                    .size(11.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(2.0);
            ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(220.0)
                .show(ui, |ui| {
                    for line in &wizard.log {
                        ui.label(
                            RichText::new(line)
                                .font(egui::FontId::monospace(11.5))
                                .color(tokens.text),
                        );
                    }
                });
        });

    if !wizard.results.is_empty() {
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "Results");
            ui.add_space(4.0);
            egui::Grid::new("wizard-results")
                .num_columns(3)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for result in &wizard.results {
                        let tooltip = result.message.as_deref().unwrap_or("");
                        badge(
                            ui,
                            status_label(result.status),
                            status_tone(result.status),
                            tooltip,
                        );
                        ui.label(&result.display_name);
                        ui.label(
                            RichText::new(
                                result
                                    .message
                                    .clone()
                                    .unwrap_or_else(|| format!("exit {:?}", result.exit_code)),
                            )
                            .size(11.0)
                            .color(tokens.text_muted),
                        );
                        ui.end_row();
                    }
                });
        });
    }
    remove_dead
}

fn leftovers(ui: &mut Ui, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    let tokens = *theme::tokens(ui);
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

    if !wizard.options.backup_registry {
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
                        ui.add(
                            egui::Label::new(
                                RichText::new(&candidate.display)
                                    .size(12.0)
                                    .color(tokens.text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(reason);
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

    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let candidate_ids: Vec<String> = wizard
            .cleanup_candidates(wizard.options.backup_registry)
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
        {
            wizard.cleanup_pending = true;
            let _ = commands.send(GuiCommand::Cleanup {
                candidate_ids,
                backup_registry: wizard.options.backup_registry,
            });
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

fn stat(ui: &mut Ui, label: &str, value: usize, tone: Tone) {
    let tokens = *theme::tokens(ui);
    egui::Frame::new()
        .fill(tokens.sunken)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(6)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(120.0);
            ui.label(
                RichText::new(value.to_string())
                    .font(egui::FontId::new(18.0, theme::semibold_family()))
                    .color(crate::ui::tone_color(ui, tone)),
            );
            ui.label(RichText::new(label).size(11.0).color(tokens.text_muted));
        });
}

fn done(ui: &mut Ui, wizard: &mut WizardState, dead: &BTreeSet<String>) -> Option<Vec<String>> {
    let tokens = *theme::tokens(ui);
    let mut remove_dead = None;
    if let Some(report) = &wizard.cleanup {
        let recycled = report
            .results
            .iter()
            .filter(|result| result.status == CleanupStatus::Recycled)
            .count();
        let cleaned = report
            .results
            .iter()
            .filter(|result| result.status == CleanupStatus::Cleaned)
            .count();
        let failed = report
            .results
            .iter()
            .filter(|result| result.status == CleanupStatus::Failed)
            .count();
        section_title(ui, "Cleanup report");
        ui.add_space(6.0);
        ui.columns(3, |columns| {
            stat(&mut columns[0], "Deleted", cleaned, Tone::Success);
            stat(&mut columns[1], "Recycled", recycled, Tone::Success);
            stat(
                &mut columns[2],
                "Failed",
                failed,
                if failed > 0 {
                    Tone::Danger
                } else {
                    Tone::Neutral
                },
            );
        });
        if let Some(directory) = &report.backup_directory {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Registry backup: {}", directory.display()))
                    .size(11.0)
                    .color(tokens.text_muted),
            );
        }
        if report.aborted {
            ui.add_space(6.0);
            notice(
                ui,
                Tone::Danger,
                "Cleanup aborted before deleting candidates. Check the backup directory and permissions.",
            );
        }
        ui.add_space(8.0);
        if !report.results.is_empty() {
            card(ui, |ui| {
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    egui::Grid::new("cleanup-results")
                        .num_columns(3)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            for result in &report.results {
                                badge(
                                    ui,
                                    cleanup_status_label(result.status),
                                    cleanup_status_tone(result.status),
                                    &result.message,
                                );
                                ui.label(
                                    RichText::new(format!("{:?}", result.kind))
                                        .size(11.0)
                                        .color(tokens.text_muted),
                                );
                                ui.label(&result.display);
                                ui.end_row();
                            }
                        });
                });
            });
        }
    } else {
        let succeeded = wizard
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    QueueItemStatus::Succeeded | QueueItemStatus::RebootRequired
                )
            })
            .count();
        let failed = wizard
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut | QueueItemStatus::Skipped
                )
            })
            .count();
        section_title(ui, "Uninstall summary");
        ui.add_space(6.0);
        ui.columns(2, |columns| {
            stat(&mut columns[0], "Succeeded", succeeded, Tone::Success);
            stat(
                &mut columns[1],
                "Failed",
                failed,
                if failed > 0 {
                    Tone::Danger
                } else {
                    Tone::Neutral
                },
            );
        });
        if wizard.aborted {
            ui.add_space(6.0);
            notice(ui, Tone::Warning, "The queue was aborted.");
        }
        let failures: Vec<_> = wizard
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut | QueueItemStatus::Skipped
                )
            })
            .collect();
        if !failures.is_empty() {
            ui.add_space(8.0);
            card(ui, |ui| {
                for result in failures {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            result.display_name,
                            result.message.as_deref().unwrap_or("failed")
                        ))
                        .size(12.0)
                        .color(tokens.danger),
                    );
                }
            });
        }
    }
    ui.add_space(10.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if primary_button(ui, "Close").clicked() {
            wizard.close();
        }
        let dead_failed = wizard.dead_registry_failed_ids(dead);
        if !dead_failed.is_empty() {
            let label = dead_action_label(dead_failed.len());
            if secondary_button(ui, label).clicked() {
                wizard.close();
                remove_dead = Some(dead_failed);
            }
        }
    });
    remove_dead
}

fn show_consent(ctx: &egui::Context, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    let Some(prompt) = wizard.consent.clone() else {
        return;
    };
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let mut action = None;
    egui::Modal::new(egui::Id::new("rbu-consent-modal"))
        .backdrop_color(egui::Color32::from_black_alpha(140))
        .frame(
            egui::Frame::new()
                .fill(tokens.surface)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(8)
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(theme::semibold("Processes are locking files", 16.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "The uninstaller for {} is waiting for {} process(es).",
                    prompt.app_id,
                    prompt.processes.len()
                ))
                .size(12.0)
                .color(tokens.text_muted),
            );
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(tokens.sunken)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(6)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                        for process in &prompt.processes {
                            ui.label(
                                RichText::new(format!("{} (pid {})", process.name, process.pid))
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text),
                            );
                        }
                    });
                });
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Consent times out in about {} seconds.",
                    prompt.timeout_ms / 1000
                ))
                .size(11.0)
                .color(tokens.text_muted),
            );
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "End processes and continue").clicked() {
                    action = Some(QueueControl::AllowKill {
                        app_id: prompt.app_id.clone(),
                    });
                }
                if secondary_button(ui, "Skip app").clicked() {
                    action = Some(QueueControl::SkipApp {
                        app_id: prompt.app_id.clone(),
                    });
                }
                if secondary_button(ui, "Skip current").clicked() {
                    action = Some(QueueControl::SkipCurrent);
                }
                if ghost_button(ui, "Abort").clicked() {
                    action = Some(QueueControl::Abort);
                }
            });
        });
    if let Some(control) = action {
        let _ = commands.send(GuiCommand::QueueControl(control));
        wizard.consent = None;
    }
}

fn app_warnings(app: &AppEntry) -> Vec<String> {
    let mut warnings = Vec::new();
    if app.source == AppSource::Steam {
        warnings.push("Steam apps must be uninstalled through Steam.".into());
    }
    if app.source != AppSource::AppX
        && app
            .uninstall_string
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        && app
            .quiet_uninstall_string
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        warnings.push("No uninstall command; this app will fail.".into());
    }
    if app.is_system_component {
        warnings.push("System component selected.".into());
    }
    if app.quiet_support == rbu_core::QuietSupport::Unsupported {
        warnings.push("Installer is known to be interactive.".into());
    }
    warnings
}

trait AppSourceLabel {
    fn source_label(&self) -> &'static str;
}

impl AppSourceLabel for AppEntry {
    fn source_label(&self) -> &'static str {
        crate::state::sort::source_label(self.source)
    }
}

#[cfg(test)]
mod tests {
    use super::{step_state, StepState};
    use crate::state::wizard::WizardStep;
    use rbu_core::{AppEntry, AppSource};

    #[test]
    fn step_states_track_current_progress() {
        assert_eq!(
            step_state(WizardStep::Review, WizardStep::Review),
            StepState::Current
        );
        assert_eq!(
            step_state(WizardStep::Options, WizardStep::Review),
            StepState::Complete
        );
        assert_eq!(
            step_state(WizardStep::Options, WizardStep::Running),
            StepState::Upcoming
        );
        assert_eq!(
            step_state(WizardStep::Leftovers, WizardStep::Running),
            StepState::Complete
        );
        assert_eq!(
            step_state(WizardStep::Leftovers, WizardStep::Leftovers),
            StepState::Current
        );
    }

    #[test]
    fn done_marks_every_step_complete() {
        for (step, _) in super::STEPS {
            assert_eq!(
                step_state(WizardStep::Done, step),
                StepState::Complete,
                "done state should complete {step:?}"
            );
        }
    }

    fn sample_apps() -> Vec<AppEntry> {
        let mut alpha = AppEntry::new("alpha", "Alpha Suite", AppSource::Registry);
        alpha.publisher = Some("Alpha Corp".into());
        alpha.version = Some("1.2.3".into());
        alpha.install_location = Some(std::path::PathBuf::from(r"C:\Program Files\Alpha"));
        alpha.uninstall_string = Some(r#""C:\Program Files\Alpha\unins000.exe" /S"#.into());
        alpha.estimated_size_bytes = Some(48_000_000);
        let mut beta = AppEntry::new("beta", "Beta Tools", AppSource::Msi);
        beta.install_location = Some(std::path::PathBuf::from(r"C:\Program Files\Beta"));
        beta.uninstall_string = Some(r"msiexec.exe /X{GUID}".into());
        vec![alpha, beta]
    }

    /// Painted audit of the wizard: no text escapes the 980px content column, the
    /// step indicator and cards paint, and every structural hairline is opaque in
    /// both themes.
    #[test]
    fn wizard_review_and_options_paint_inside_the_content_column() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{
            hairline_rects, is_opaque, paint, text_color, text_past, THEMES,
        };
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        for theme_setting in THEMES {
            for options in [false, true] {
                let mut wizard = WizardState::default();
                wizard.open(sample_apps());
                if options {
                    wizard.begin_options();
                }
                let (commands, _rx) = mpsc::channel();
                let dead = BTreeSet::new();
                let shapes = paint(1100.0, 900.0, theme_setting, |ui| {
                    super::show(ui, &mut wizard, &commands, true, &dead);
                });

                assert!(
                    text_color(&shapes, "Bulk Uninstall").is_some(),
                    "{theme_setting:?}: the wizard header is missing"
                );
                for label in ["Review", "Options", "Progress", "Leftovers"] {
                    assert!(
                        text_color(&shapes, label).is_some(),
                        "{theme_setting:?}: step {label} is missing"
                    );
                }
                // The footer primary belongs to the current step.
                let primary = if options { "Start uninstall" } else { "Next" };
                assert!(
                    text_color(&shapes, primary).is_some(),
                    "{theme_setting:?}: {primary} is missing from the footer"
                );
                assert!(
                    text_past(&shapes, 1100.0).is_empty(),
                    "{theme_setting:?}: text escaped the wizard column"
                );
                for (rect, color) in hairline_rects(&shapes) {
                    assert!(
                        is_opaque(color),
                        "{theme_setting:?}: translucent hairline {color:?} at {rect:?}"
                    );
                }
            }
        }
    }

    /// The consent modal is part of the wizard and uses the shared modal chrome at
    /// the documented scrim alpha.
    #[test]
    fn consent_modal_paints_over_the_wizard() {
        use crate::state::wizard::{ConsentPrompt, WizardState};
        use crate::test_support::{paint, text_color, THEMES};
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            wizard.open(sample_apps());
            wizard.consent = Some(ConsentPrompt {
                app_id: "alpha".into(),
                processes: vec![rbu_core::runner::LockingProcess {
                    name: "alpha.exe".into(),
                    pid: 4242,
                }],
                timeout_ms: 30_000,
            });
            let (commands, _rx) = mpsc::channel();
            let dead = BTreeSet::new();
            let shapes = paint(1100.0, 900.0, theme_setting, |ui| {
                super::show(ui, &mut wizard, &commands, true, &dead);
            });
            assert!(
                text_color(&shapes, "Processes are locking files").is_some(),
                "{theme_setting:?}: the consent modal did not paint"
            );
            assert!(
                text_color(&shapes, "End processes and continue").is_some(),
                "{theme_setting:?}: the destructive consent action is missing"
            );
        }
    }
}
