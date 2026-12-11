//! Leftovers stage: confidence groups, selection, and the clean action.

use super::*;

pub(super) fn show(ui: &mut Ui, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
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
