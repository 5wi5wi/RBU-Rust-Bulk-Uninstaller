use std::sync::mpsc::Sender;

use bcu_core::{AppEntry, AppSource, CleanupStatus, QueueControl, QueueItemStatus};
use egui::{RichText, ScrollArea, Ui};

use crate::state::view_model::{format_size, installer_label, quiet_label};
use crate::state::wizard::{is_selectable, WizardState, WizardStep};
use crate::theme;
use crate::ui::{badge, cleanup_status_label, confidence_color, status_color, status_label};
use crate::worker::GuiCommand;

pub fn show(ui: &mut Ui, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    ui.horizontal(|ui| {
        ui.heading("Bulk Uninstall");
        if let Some(error) = &wizard.error {
            ui.colored_label(theme::danger(ui), error);
        }
    });
    ui.add_space(4.0);
    step_indicator(ui, wizard.step);
    ui.separator();

    match wizard.step {
        WizardStep::Review => review(ui, wizard),
        WizardStep::Options => options(ui, wizard, commands),
        WizardStep::Running => running(ui, wizard, commands),
        WizardStep::Leftovers => leftovers(ui, wizard, commands),
        WizardStep::Done => done(ui, wizard),
    }

    show_consent(ui.ctx(), wizard, commands);
}

fn step_indicator(ui: &mut Ui, step: WizardStep) {
    let steps = [
        (WizardStep::Review, "1 Review"),
        (WizardStep::Options, "2 Options"),
        (WizardStep::Running, "3 Progress"),
        (WizardStep::Leftovers, "4 Leftovers"),
        (WizardStep::Done, "Done"),
    ];
    ui.horizontal_wrapped(|ui| {
        for (candidate, label) in steps {
            let selected = candidate == step
                || (step == WizardStep::Done && candidate == WizardStep::Leftovers);
            let _ = ui.selectable_label(selected, label);
        }
    });
}

fn review(ui: &mut Ui, wizard: &mut WizardState) {
    ui.label(format!(
        "{} app(s) selected, {} total known size",
        wizard.apps.len(),
        format_size(Some(
            wizard
                .apps
                .iter()
                .filter_map(|app| app.estimated_size_bytes)
                .sum()
        ))
    ));
    ui.add_space(4.0);
    let mut remove = None;
    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
        for (index, app) in wizard.apps.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("Remove").clicked() {
                    remove = Some(index);
                }
                ui.strong(&app.display_name);
                ui.label(
                    RichText::new(format!(
                        "{} · {} · {}",
                        installer_label(app.installer_type),
                        quiet_label(app.quiet_support),
                        app.source_label()
                    ))
                    .color(theme::muted(ui)),
                );
            });
            for warning in app_warnings(app) {
                ui.colored_label(theme::warning(ui), warning);
            }
            ui.separator();
        }
    });
    if let Some(index) = remove {
        wizard.remove_app(index);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button("Cancel").clicked() {
            wizard.close();
        }
        if ui
            .add_enabled(!wizard.apps.is_empty(), egui::Button::new("Next"))
            .clicked()
        {
            wizard.begin_options();
        }
    });
}

fn options(ui: &mut Ui, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    ui.checkbox(&mut wizard.options.quiet, "Quiet mode")
        .on_hover_text("Use silent uninstall commands when available; otherwise run interactively");
    ui.checkbox(&mut wizard.options.restore_point, "Create restore point")
        .on_hover_text("Restore point creation needs elevation; failure aborts the bulk run");
    ui.checkbox(
        &mut wizard.options.kill_locking,
        "Automatically end locking processes",
    )
    .on_hover_text("When off, each locked app asks for consent before processes are ended");
    ui.checkbox(
        &mut wizard.options.backup_registry,
        "Back up registry leftovers before cleanup",
    )
    .on_hover_text(
        "Registry leftovers always need a .reg backup. If this is off, registry leftovers are kept and only files are cleaned.",
    );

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
        ui.colored_label(
            theme::warning(ui),
            format!(
                "{missing_quiet} app(s) have no quiet command and may show an interactive uninstaller"
            ),
        );
    }
    if !wizard.options.backup_registry {
        ui.colored_label(
            theme::warning(ui),
            "Backup is off: registry leftover keys will not be deleted.",
        );
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Back").clicked() {
            wizard.back_to_review();
        }
        if ui.button("Start uninstall").clicked() {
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
        if ui.button("Cancel").clicked() {
            wizard.close();
        }
    });
}

fn running(ui: &mut Ui, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    let fraction = if wizard.total == 0 {
        0.0
    } else {
        (wizard.finished as f32 / wizard.total as f32).clamp(0.0, 1.0)
    };
    ui.add(egui::ProgressBar::new(fraction).text(format!(
        "{} / {} app(s) finished",
        wizard.finished, wizard.total
    )));
    ui.horizontal(|ui| {
        if ui.button("Abort").clicked() {
            let _ = commands.send(GuiCommand::QueueControl(QueueControl::Abort));
        }
        if ui.button("Skip current").clicked() {
            let _ = commands.send(GuiCommand::QueueControl(QueueControl::SkipCurrent));
        }
    });
    ui.add_space(4.0);
    ScrollArea::vertical()
        .stick_to_bottom(true)
        .max_height(240.0)
        .show(ui, |ui| {
            for line in &wizard.log {
                ui.label(RichText::new(line).monospace().small());
            }
        });

    if !wizard.results.is_empty() {
        ui.add_space(6.0);
        ui.strong("Results");
        egui::Grid::new("wizard-results")
            .striped(true)
            .num_columns(3)
            .show(ui, |ui| {
                for result in &wizard.results {
                    let color = status_color(ui, result.status);
                    badge(
                        ui,
                        status_label(result.status),
                        color,
                        result.message.as_deref().unwrap_or(""),
                    );
                    ui.label(&result.display_name);
                    ui.label(
                        result
                            .message
                            .clone()
                            .unwrap_or_else(|| format!("exit {:?}", result.exit_code)),
                    );
                    ui.end_row();
                }
            });
    }
}

fn leftovers(ui: &mut Ui, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    if wizard.leftover_scanning {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Scanning leftovers for apps that uninstalled successfully…");
        });
        return;
    }

    if wizard.leftovers.is_empty() {
        ui.label("No leftover candidates found.");
        ui.add_space(6.0);
        if ui.button("Close").clicked() {
            wizard.close();
        }
        return;
    }

    if !wizard.options.backup_registry {
        ui.colored_label(
            theme::warning(ui),
            "Backup is off: registry candidates are shown but cannot be cleaned.",
        );
    }
    ui.horizontal(|ui| {
        if ui.button("Select safe").clicked() {
            wizard.select_safe_leftovers();
        }
        if ui.button("Clear").clicked() {
            wizard.clear_leftovers();
        }
        ui.label(format!(
            "{} selected of {} candidates",
            wizard.leftover_selected.len(),
            wizard.leftovers.len()
        ));
    });
    ui.add_space(4.0);

    let mut toggled = None;
    ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for (level, indices) in wizard.groups() {
            let color = confidence_color(ui, level);
            ui.horizontal(|ui| {
                badge(ui, level.label(), color, "Confidence level");
                ui.strong(format!("{} candidate(s)", indices.len()));
            });
            for index in indices {
                let candidate = &wizard.leftovers[index];
                let selectable = is_selectable(candidate);
                let mut selected = wizard.leftover_selected.contains(&candidate.id);
                ui.horizontal(|ui| {
                    let response =
                        ui.add_enabled(selectable, egui::Checkbox::new(&mut selected, ""));
                    if response.changed() {
                        toggled = Some(candidate.id.clone());
                    }
                    ui.label(candidate.kind.label());
                    ui.label(&candidate.display).on_hover_text(
                        candidate
                            .reasons
                            .first()
                            .cloned()
                            .unwrap_or_else(|| candidate.id.clone()),
                    );
                    ui.label(format_size(candidate.size_bytes));
                    if candidate.manual_only {
                        badge(
                            ui,
                            "manual review",
                            theme::warning(ui),
                            "Services and scheduled tasks are not deleted automatically",
                        );
                    }
                    if candidate.kind.is_registry() {
                        badge(
                            ui,
                            "registry",
                            theme::accent(ui),
                            "Registry candidates require a .reg backup",
                        );
                    }
                });
            }
            ui.add_space(2.0);
        }
        if !wizard.leftover_failures.is_empty() {
            ui.separator();
            ui.strong("Scan warnings");
            for failure in &wizard.leftover_failures {
                ui.label(format!("{}: {}", failure.label, failure.message));
            }
        }
    });
    if let Some(id) = toggled {
        wizard.toggle_leftover(&id);
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let candidates = wizard.cleanup_candidates(wizard.options.backup_registry);
        if ui
            .add_enabled(
                !candidates.is_empty() && !wizard.cleanup_pending,
                egui::Button::new(format!("Clean {} candidate(s)", candidates.len())),
            )
            .clicked()
        {
            let ids = candidates
                .into_iter()
                .map(|candidate| candidate.id)
                .collect();
            wizard.cleanup_pending = true;
            let _ = commands.send(GuiCommand::Cleanup {
                candidate_ids: ids,
                backup_registry: wizard.options.backup_registry,
            });
        }
        if wizard.cleanup_pending {
            ui.spinner();
            ui.label("Cleaning selected leftovers…");
        }
        if ui.button("Close").clicked() {
            wizard.close();
        }
    });
}

fn done(ui: &mut Ui, wizard: &mut WizardState) {
    if let Some(report) = &wizard.cleanup {
        ui.strong("Cleanup report");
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
        ui.label(format!(
            "{cleaned} deleted, {recycled} recycled, {failed} failed"
        ));
        if let Some(directory) = &report.backup_directory {
            ui.label(format!("Registry backup: {}", directory.display()));
        }
        if report.aborted {
            ui.colored_label(
                theme::danger(ui),
                "Cleanup aborted before deleting candidates. Check the backup directory and permissions.",
            );
        }
        ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
            egui::Grid::new("cleanup-results")
                .striped(true)
                .num_columns(3)
                .show(ui, |ui| {
                    for result in &report.results {
                        let color = match result.status {
                            CleanupStatus::Cleaned | CleanupStatus::Recycled => theme::success(ui),
                            CleanupStatus::Failed => theme::danger(ui),
                            _ => theme::muted(ui),
                        };
                        badge(
                            ui,
                            cleanup_status_label(result.status),
                            color,
                            &result.message,
                        );
                        ui.label(format!("{:?}", result.kind));
                        ui.label(&result.display);
                        ui.end_row();
                    }
                });
        });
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
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut
                )
            })
            .count();
        ui.strong(format!(
            "Uninstall summary: {succeeded} succeeded, {failed} failed"
        ));
        if wizard.aborted {
            ui.colored_label(theme::warning(ui), "The queue was aborted.");
        }
        for result in &wizard.results {
            if matches!(
                result.status,
                QueueItemStatus::Failed | QueueItemStatus::TimedOut
            ) {
                ui.label(format!(
                    "{}: {}",
                    result.display_name,
                    result.message.as_deref().unwrap_or("failed")
                ));
            }
        }
    }
    ui.add_space(8.0);
    if ui.button("Close").clicked() {
        wizard.close();
    }
}

fn show_consent(ctx: &egui::Context, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    let Some(prompt) = wizard.consent.clone() else {
        return;
    };
    let mut action = None;
    egui::Window::new("Processes are locking files")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!(
                "The uninstaller for {} is waiting for {} process(es).",
                prompt.app_id,
                prompt.processes.len()
            ));
            for process in &prompt.processes {
                ui.label(format!("{} (pid {})", process.name, process.pid));
            }
            ui.label(format!(
                "Consent times out in about {} seconds.",
                prompt.timeout_ms / 1000
            ));
            ui.horizontal(|ui| {
                if ui.button("End processes and continue").clicked() {
                    action = Some(QueueControl::AllowKill {
                        app_id: prompt.app_id.clone(),
                    });
                }
                if ui.button("Skip app").clicked() {
                    action = Some(QueueControl::SkipApp {
                        app_id: prompt.app_id.clone(),
                    });
                }
                if ui.button("Skip current").clicked() {
                    action = Some(QueueControl::SkipCurrent);
                }
                if ui.button("Abort").clicked() {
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
    if app.quiet_support == bcu_core::QuietSupport::Unsupported {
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
