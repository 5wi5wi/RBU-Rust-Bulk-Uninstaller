//! Progress stage: fraction, progress bar, log, and per-app results.

use crate::i18n::{self, TextKey, UiLanguage};

use super::*;

const LOG_COPY_CONFIRMATION: std::time::Duration = std::time::Duration::from_millis(1500);

/// Detail line for one result: the installer message when present, otherwise
/// the exit code. A launch that never produced a process has neither, and the
/// cell stays empty instead of printing `None`.
fn result_detail(result: &QueueResult, lang: UiLanguage) -> String {
    if let Some(message) = result
        .message
        .as_deref()
        .filter(|message| !message.is_empty())
    {
        return message.to_owned();
    }
    match result.exit_code {
        Some(code) => i18n::fill(lang, TextKey::CommonExit, &[("code", &code.to_string())]),
        None => String::new(),
    }
}

fn active_row(
    ui: &mut Ui,
    wizard: &WizardState,
    app_id: &str,
    started: std::time::Instant,
    lang: UiLanguage,
) -> bool {
    let tokens = *theme::tokens(ui);
    let confirm_id = egui::Id::new(("confirm-end", app_id, started));
    let can_stop = wizard.can_terminate_app(app_id);
    let confirming = can_stop && ui.data(|d| d.get_temp::<bool>(confirm_id).unwrap_or(false));
    let name = wizard.app_display_name(app_id);
    let msi = wizard.apps.iter().any(|a| {
        a.id == app_id
            && (a.installer_type == rbu_core::InstallerType::Msi || a.source == AppSource::Msi)
    });
    let seconds = started.elapsed().as_secs();
    ui.horizontal(|ui| {
        ui.spinner();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if can_stop && !confirming {
                let response =
                    secondary_button(ui, i18n::t(lang, TextKey::WizardRunningEndProcess))
                        .on_hover_text(i18n::t(
                            lang,
                            TextKey::WizardRunningUseOnlyIfTheUninstallerIsStuck,
                        ));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        i18n::fill(
                            lang,
                            TextKey::WizardRunningEndProcessFor,
                            &[("name", &name.to_string())],
                        ),
                    )
                });
                if response.clicked() {
                    ui.data_mut(|d| d.insert_temp(confirm_id, true));
                }
            }
            let time = i18n::fill(
                lang,
                TextKey::WizardRunningElapsed,
                &[
                    ("0", &(seconds / 60).to_string()),
                    ("seconds", &format!("{:02}", seconds % 60)),
                ],
            );
            ui.label(
                RichText::new(time)
                    .monospace()
                    .size(11.5)
                    .color(tokens.text_muted),
            );
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(theme::semibold(&name, 13.0)).truncate())
                    .on_hover_text(name);
            });
        });
    });
    if confirming {
        ui.label(i18n::t(
            lang,
            TextKey::WizardRunningStoppingTheUninstallerCanLeaveAPartial,
        ));
        if msi {
            ui.label(i18n::t(
                lang,
                TextKey::WizardRunningWindowsInstallerMayContinueInTheBackground,
            ));
        }
        return ui
            .horizontal(|ui| {
                if secondary_button(ui, i18n::t(lang, TextKey::WizardRunningKeepWaiting)).clicked()
                {
                    ui.data_mut(|d| d.remove::<bool>(confirm_id));
                }
                danger_button(ui, i18n::t(lang, TextKey::WizardRunningStopUninstaller)).clicked()
            })
            .inner;
    }
    if wizard.stop_pending(app_id) {
        ui.label(i18n::t(
            lang,
            TextKey::WizardRunningStopRequestedWaitingForTheUninstallerTo,
        ));
    } else if msi {
        ui.label(
            RichText::new(i18n::t(
                lang,
                TextKey::WizardRunningWaitingForWindowsInstallerToFinishThis,
            ))
            .size(12.0)
            .color(tokens.text_muted),
        );
    }
    false
}

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    dead: &BTreeSet<String>,
    lang: UiLanguage,
) -> Option<Vec<String>> {
    let tokens = *theme::tokens(ui);
    let queue_finished = wizard.queue_finished();
    let mut remove_dead = None;
    if wizard.total > 1 {
        let fraction = (wizard.finished as f32 / wizard.total as f32).clamp(0.0, 1.0);
        ui.add(egui::ProgressBar::new(fraction).text(i18n::fill(
            lang,
            TextKey::WizardRunningOfAppsFinished,
            &[
                ("0", &(wizard.finished).to_string()),
                ("1", &(wizard.total).to_string()),
            ],
        )));
        ui.add_space(6.0);
    } else if !queue_finished
        && wizard.active_running_apps.is_empty()
        && wizard.retrying_apps.is_empty()
    {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(if wizard.finished == 0 {
                i18n::t(lang, TextKey::WizardRunningPreparingUninstall)
            } else {
                i18n::t(lang, TextKey::WizardRunningFinishingUninstall)
            });
        });
    }
    let single_native = wizard.total == 1
        && wizard
            .active_running_apps
            .keys()
            .any(|id| wizard.can_terminate_app(id) || wizard.stop_pending(id));
    if !queue_finished && !single_native {
        ui.horizontal(|ui| {
            if wizard.confirm_abort {
                ui.label(i18n::t(
                    lang,
                    TextKey::WizardRunningStoppingCanLeavePartialInstallations,
                ));
                if secondary_button(ui, i18n::t(lang, TextKey::WizardRunningKeepRunning)).clicked()
                {
                    wizard.confirm_abort = false;
                }
                if danger_button(ui, i18n::t(lang, TextKey::WizardRunningConfirmAbort)).clicked() {
                    wizard.confirm_abort = false;
                    let _ = commands.send(GuiCommand::QueueControl(QueueControl::Abort));
                }
            } else if danger_button(ui, i18n::t(lang, TextKey::WizardRunningAbort))
                .on_hover_text(i18n::t(
                    lang,
                    TextKey::WizardRunningStopTheCurrentOperationAndCancelRemaining,
                ))
                .clicked()
            {
                wizard.confirm_abort = true;
            }
            // Send a targeted SkipApp when one app is running so parallel
            // queues can never skip an unrelated worker.
            if !wizard.is_force()
                && wizard.total > 1
                && wizard.options.parallel_non_msi <= 1
                && wizard.active_running_apps.len() == 1
                && secondary_button(ui, i18n::t(lang, TextKey::WizardRunningSkipCurrent))
                    .on_hover_text(i18n::t(
                        lang,
                        TextKey::WizardRunningInterruptThisUninstallerAndContinueWithThe,
                    ))
                    .clicked()
            {
                if let Some((app_id, _)) = wizard.active_running_apps.iter().next() {
                    let _ = commands.send(GuiCommand::QueueControl(QueueControl::SkipApp {
                        app_id: app_id.clone(),
                    }));
                }
            }
        });
    }
    if wizard.queue_running {
        let mut retry_target: Option<String> = None;
        let mut terminate_target: Option<String> = None;
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(tokens.surface)
            .stroke(egui::Stroke::new(1.0, tokens.border))
            .corner_radius(theme::RADIUS_CONTROL)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for (app_id, started) in &wizard.active_running_apps {
                    if active_row(ui, wizard, app_id, *started, lang) {
                        terminate_target = Some(app_id.clone());
                    }
                }
                for app_id in &wizard.retrying_apps {
                    let name = wizard.app_display_name(app_id);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(i18n::fill(
                                lang,
                                TextKey::WizardRunningRetryWait,
                                &[("name", &name.to_string())],
                            ))
                            .size(12.0)
                            .color(tokens.text),
                        );
                        if wizard.can_retry_app(app_id) {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let response =
                                    secondary_button(ui, i18n::t(lang, TextKey::CommonRetry))
                                        .on_hover_text(i18n::t(
                                        lang,
                                        TextKey::WizardRunningWakeTheAutomaticRetryWaitImmediately,
                                    ));
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        ui.is_enabled(),
                                        i18n::fill(
                                            lang,
                                            TextKey::WizardRunningRetry,
                                            &[("name", &name.to_string())],
                                        ),
                                    )
                                });
                                if response.clicked() {
                                    retry_target = Some(app_id.clone());
                                }
                            });
                        }
                    });
                }
                for result in wizard
                    .results
                    .iter()
                    .filter(|result| wizard.can_retry_app(&result.app_id))
                {
                    let app_id = &result.app_id;
                    let name = &result.display_name;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(i18n::fill(
                                lang,
                                TextKey::WizardRunningFailed,
                                &[("name", &name.to_string())],
                            ))
                            .size(12.0)
                            .color(tokens.danger),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let response =
                                secondary_button(ui, i18n::t(lang, TextKey::CommonRetry))
                                    .on_hover_text(i18n::t(
                                        lang,
                                        TextKey::WizardRunningReEnqueueThisFailedAppBoundedManual,
                                    ));
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    ui.is_enabled(),
                                    i18n::fill(
                                        lang,
                                        TextKey::WizardRunningRetry,
                                        &[("name", &name.to_string())],
                                    ),
                                )
                            });
                            if response.clicked() {
                                retry_target = Some(app_id.clone());
                            }
                        });
                    });
                }
            });
        if let Some(app_id) = retry_target {
            wizard.note_retry_requested(&app_id);
            let _ = commands.send(GuiCommand::QueueControl(QueueControl::Retry { app_id }));
        }
        if let Some(app_id) = terminate_target {
            wizard.note_terminate_requested(&app_id);
            let _ = commands.send(GuiCommand::QueueControl(QueueControl::TerminateHung {
                app_id,
            }));
        }
    }
    ui.add_space(8.0);

    if queue_finished {
        let failed_count = wizard.failed_results().count();
        let skipped_count = wizard.skipped_results().count();
        let succeeded = wizard.succeeded_count();
        let dead_failed = wizard.dead_registry_failed_ids(dead);
        if failed_count > 0 {
            notice(
                ui,
                Tone::Danger,
                &i18n::fill(
                    lang,
                    TextKey::WizardRunningUninstallSFailedLeftoversWereOnlyScanned,
                    &[("failed_count", &failed_count.to_string())],
                ),
            );
            ui.add_space(4.0);
            card(ui, |ui| {
                for result in wizard.failed_results() {
                    // Compose raw pieces, then compensate the whole banner once:
                    // a pre-compensated exit fragment would be reversed twice.
                    let exit = result
                        .exit_code
                        .map(|code| {
                            i18n::fill_raw(
                                lang,
                                TextKey::CommonExit,
                                &[("code", &code.to_string())],
                            )
                        })
                        .unwrap_or_else(|| i18n::raw_t(lang, TextKey::CommonNoExitCode).to_owned());
                    let banner = format!(
                        "{} — {} — {}",
                        i18n::isolate(lang, &result.display_name),
                        exit,
                        i18n::isolate(lang, result.message.as_deref().unwrap_or("failed"))
                    );
                    ui.label(
                        RichText::new(i18n::display_text(lang, &banner))
                            .size(12.0)
                            .color(tokens.danger),
                    );
                }
            });
            ui.add_space(6.0);
        }
        if skipped_count > 0 {
            let message = if succeeded == 0 && failed_count == 0 {
                i18n::fill(
                    lang,
                    TextKey::WizardRunningUninstallSWereSkippedNoApplicationsWere,
                    &[("skipped_count", &skipped_count.to_string())],
                )
            } else {
                i18n::fill(
                    lang,
                    TextKey::WizardRunningUninstallSWereSkipped,
                    &[("skipped_count", &skipped_count.to_string())],
                )
            };
            notice(ui, Tone::Warning, &message);
            ui.add_space(4.0);
            card(ui, |ui| {
                for result in wizard.skipped_results() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::fill(
                                lang,
                                TextKey::TreemapText,
                                &[
                                    ("name", &(result.display_name).to_string()),
                                    ("0", (result.message.as_deref().unwrap_or("skipped"))),
                                ],
                            ))
                            .size(12.0)
                            .color(tokens.text_muted),
                        )
                        .truncate(),
                    )
                    .on_hover_text(i18n::fill(
                        lang,
                        TextKey::TreemapText,
                        &[
                            ("name", &(result.display_name).to_string()),
                            ("0", (result.message.as_deref().unwrap_or("skipped"))),
                        ],
                    ));
                }
            });
            ui.add_space(6.0);
        }
        if failed_count == 0 && skipped_count == 0 && succeeded == 0 {
            notice(
                ui,
                Tone::Warning,
                i18n::t(
                    lang,
                    TextKey::WizardRunningNoApplicationsWereUninstalledLeftoversWereNot,
                ),
            );
            ui.add_space(6.0);
        }
        let leftovers_ready = !wizard.leftover_scanning
            && (!wizard.leftovers.is_empty() || !wizard.leftover_failures.is_empty());
        action_row(ui, |ui| {
            if leftovers_ready {
                let review =
                    primary_button(ui, i18n::t(lang, TextKey::WizardRunningReviewLeftovers));
                if review.clicked() {
                    record_advance(ui, &review);
                    wizard.step = WizardStep::Leftovers;
                }
            }
            // Footer order is primary, secondary, ghost from the right edge in.
            if !dead_failed.is_empty() {
                let label = dead_action_label(dead_failed.len(), lang);
                if secondary_button(ui, label).clicked() {
                    wizard.close();
                    remove_dead = Some(dead_failed);
                }
            }
            if ghost_button(ui, i18n::t(lang, TextKey::CommonClose)).clicked() {
                wizard.close();
            }
        });
        ui.add_space(8.0);
    }

    egui::Frame::new()
        .fill(tokens.sunken)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(i18n::t(lang, TextKey::WizardRunningLiveLog))
                        .size(11.0)
                        .color(tokens.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let copy = ui
                        .add_enabled_ui(!wizard.log.visible().is_empty(), |ui| {
                            ghost_button(ui, i18n::t(lang, TextKey::WizardRunningCopyLog))
                        })
                        .inner;
                    if copy
                        .on_hover_text(i18n::t(
                            lang,
                            TextKey::WizardRunningCopyTheFullUninstallLogToThe,
                        ))
                        .clicked()
                    {
                        ui.ctx().copy_text(wizard.log.export());
                        wizard.log_copied_at = Some(std::time::Instant::now());
                    }
                    if let Some(copied_at) = wizard.log_copied_at {
                        let elapsed = copied_at.elapsed();
                        if elapsed < LOG_COPY_CONFIRMATION {
                            ui.label(
                                RichText::new(i18n::t(lang, TextKey::WizardRunningCopied))
                                    .size(11.0)
                                    .color(tokens.success),
                            );
                            ui.ctx()
                                .request_repaint_after(LOG_COPY_CONFIRMATION - elapsed);
                        } else {
                            wizard.log_copied_at = None;
                        }
                    }
                });
            });
            ui.add_space(2.0);
            let lines = wizard.log.visible();
            if wizard.log.has_archive() {
                ui.small(i18n::fill(
                    lang,
                    TextKey::WizardRunningLatestMessagesCopyLogIncludesEarlierMessages,
                    &[("0", &(lines.len()).to_string())],
                ));
            }
            ScrollArea::vertical()
                .id_salt(("live-log", wizard.run_id))
                .stick_to_bottom(true)
                .max_height(220.0)
                .show_rows(ui, 16.0, lines.len(), |ui, range| {
                    for index in range {
                        let line = &lines[index];
                        let first = line.lines().next().unwrap_or_default();
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 16.0),
                            egui::Sense::hover(),
                        );
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            first.to_owned(),
                            egui::FontId::monospace(11.5),
                            tokens.text,
                        );
                        job.wrap =
                            egui::text::TextWrapping::truncate_at_width(rect.width().max(1.0));
                        let painter = ui.painter().with_clip_rect(rect);
                        let galley = painter.layout_job(job);
                        if galley.elided || first.len() != line.len() {
                            response.on_hover_text(line);
                        }
                        painter.galley(rect.left_top(), galley, tokens.text);
                    }
                });
        });

    if !wizard.results.is_empty() {
        ui.add_space(8.0);
        results_card(ui, wizard, lang);
    }
    remove_dead
}

fn results_card(ui: &mut Ui, wizard: &WizardState, lang: UiLanguage) {
    let tokens = *theme::tokens(ui);
    card(ui, |ui| {
        section_title(ui, i18n::t(lang, TextKey::WizardRunningResults));
        ui.add_space(4.0);
        let spacing = 12.0;
        let column_width = ((ui.available_width() - spacing * 2.0) / 3.0).max(1.0);
        egui::Grid::new("wizard-results")
            .num_columns(3)
            .spacing([spacing, 4.0])
            .max_col_width(column_width)
            .show(ui, |ui| {
                for result in &wizard.results {
                    // A result without a message still needs a tooltip: an
                    // empty string pops an empty tooltip frame.
                    let tooltip = result
                        .message
                        .as_deref()
                        .filter(|message| !message.is_empty())
                        .unwrap_or_else(|| status_label(result.status, lang));
                    badge(
                        ui,
                        status_label(result.status, lang),
                        status_tone(result.status),
                        tooltip,
                    );
                    ui.add(egui::Label::new(&result.display_name).truncate())
                        .on_hover_text(&result.display_name);
                    let detail = result_detail(result, lang);
                    let label = ui.add(
                        egui::Label::new(
                            RichText::new(&detail).size(11.0).color(tokens.text_muted),
                        )
                        .truncate(),
                    );
                    if !detail.is_empty() {
                        label.on_hover_text(detail);
                    }
                    ui.end_row();
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;

    #[test]
    fn single_msi_shows_elapsed_time_without_implying_a_hang() {
        use crate::test_support::{texts, THEMES};
        use rbu_core::QueueEvent;

        for theme in THEMES {
            let mut wizard = WizardState::default();
            wizard.open(vec![AppEntry::new("demo", "Example Agent", AppSource::Msi)]);
            wizard.begin_options();
            wizard.start(UiLanguage::En);
            wizard.apply_event(
                QueueEvent::Started {
                    total: 1,
                    dry_run: false,
                },
                UiLanguage::En,
            );
            wizard.apply_event(
                QueueEvent::AppStarted {
                    app_id: "demo".into(),
                    display_name: "Example Agent".into(),
                    attempt: 1,
                    command: "msiexec.exe /x {EXAMPLE} /qn".into(),
                },
                UiLanguage::En,
            );
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::apply(&ctx, theme, &mut None, &mut None);
            let mut draw = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700., 540.),
                    )),
                    events,
                    ..Default::default()
                };
                let frame = ctx.run_ui(input, |ui| {
                    let _ = show(ui, &mut wizard, &tx, &BTreeSet::new(), UiLanguage::En);
                });
                texts(&frame.shapes)
            };
            draw(vec![]);
            let labels = draw(vec![]);
            for expected in [
                "Example Agent",
                "End process",
                " elapsed",
                "Waiting for Windows Installer",
            ] {
                assert!(
                    labels.iter().any(|(text, _)| text.contains(expected)),
                    "{expected}"
                );
            }
            assert!(!labels
                .iter()
                .any(|(text, _)| text.contains("Terminate Hung")
                    || text.contains("0 of 1")
                    || text == "Skip current"
                    || text == "Abort"));
            for button in [
                "End process",
                "Keep waiting",
                "End process",
                "Stop uninstaller",
            ] {
                let pos = draw(vec![])
                    .into_iter()
                    .find(|(text, _)| text == button)
                    .unwrap_or_else(|| panic!("Missing {button}"))
                    .1
                    .center();
                let click = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                draw(vec![egui::Event::PointerMoved(pos), click(true)]);
                draw(vec![click(false)]);
                if button != "Stop uninstaller" {
                    assert!(rx.try_recv().is_err());
                }
            }
            assert!(
                matches!(rx.try_recv(), Ok(GuiCommand::QueueControl(QueueControl::TerminateHung { app_id })) if app_id == "demo")
            );
            assert!(rx.try_recv().is_err());
            let pending = draw(vec![]);
            assert!(pending
                .iter()
                .any(|(text, _)| text.contains("Stop requested")));
            assert!(!pending
                .iter()
                .any(|(text, _)| text == "Abort" || text == "End process"));
        }
    }

    fn result(exit_code: Option<i32>, message: Option<&str>) -> QueueResult {
        QueueResult {
            app_id: "demo".into(),
            display_name: "Demo".into(),
            installer_type: rbu_core::InstallerType::Unknown,
            status: QueueItemStatus::Failed,
            exit_code,
            attempts: 1,
            message: message.map(str::to_owned),
        }
    }

    #[test]
    fn result_detail_prints_a_plain_exit_code() {
        assert_eq!(
            result_detail(&result(Some(3), None), UiLanguage::En),
            "exit 3"
        );
        assert_eq!(
            result_detail(&result(Some(0), None), UiLanguage::En),
            "exit 0"
        );
    }

    #[test]
    fn result_detail_omits_a_missing_exit_code() {
        assert_eq!(result_detail(&result(None, None), UiLanguage::En), "");
        assert_eq!(
            result_detail(&result(Some(3), Some("blocked by policy")), UiLanguage::En),
            "blocked by policy"
        );
    }

    #[test]
    fn group_abort_requires_a_second_click_and_can_be_cancelled() {
        let mut wizard = WizardState::default();
        wizard.open(vec![
            AppEntry::new("one", "One", AppSource::Registry),
            AppEntry::new("two", "Two", AppSource::Registry),
        ]);
        wizard.start(UiLanguage::En);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut draw = |events| {
            let frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(740., 540.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = show(ui, &mut wizard, &tx, &BTreeSet::new(), UiLanguage::En);
                },
            );
            crate::test_support::texts(&frame.shapes)
        };
        draw(vec![]);
        for button in ["Abort", "Keep running", "Abort", "Confirm abort"] {
            let pos = draw(vec![])
                .into_iter()
                .find(|(t, _)| t == button)
                .unwrap_or_else(|| panic!("missing {button}"))
                .1
                .center();
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), click(true)]);
            draw(vec![click(false)]);
            if button != "Confirm abort" {
                assert!(rx.try_recv().is_err());
            }
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(GuiCommand::QueueControl(QueueControl::Abort))
        ));
    }

    fn completed_wizard(result: QueueResult) -> WizardState {
        let mut wizard = WizardState::default();
        wizard.open(vec![AppEntry::new(
            result.app_id.clone(),
            result.display_name.clone(),
            AppSource::Registry,
        )]);
        wizard.begin_options();
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            rbu_core::QueueEvent::Started {
                total: 1,
                dry_run: false,
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            rbu_core::QueueEvent::AppFinished {
                result: result.clone(),
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            rbu_core::QueueEvent::Finished {
                summary: rbu_core::QueueSummary {
                    results: vec![result],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard
    }

    #[test]
    fn results_card_never_widens_past_the_wizard_column() {
        use crate::state::settings::ThemeSetting;
        use crate::test_support::{paint, text_past, texts, THEMES};
        use crate::ui::wizard_ui::WIZARD_MAX_WIDTH;
        use rbu_core::{InstallerType, QueueItemStatus, QueueResult};
        let long_path = format!(
            r"uninstaller not found: C:\{}Uninstall App.exe",
            r"very-long-folder-name\".repeat(12)
        );
        assert!(long_path.len() > 260);
        for theme in THEMES {
            for (width, height) in [(1280.0, 800.0), (960.0, 600.0)] {
                let result = QueueResult {
                    app_id: "demo".into(),
                    display_name: "Example Agent".into(),
                    installer_type: InstallerType::Unknown,
                    status: QueueItemStatus::Failed,
                    exit_code: None,
                    attempts: 1,
                    message: Some(long_path.clone()),
                };
                let mut wizard = completed_wizard(result);
                let (commands, _rx) = std::sync::mpsc::channel();
                let shapes = paint(width, height, theme, |ui| {
                    ui.set_min_size(ui.available_size());
                    crate::ui::wizard_ui::show(
                        ui,
                        &mut wizard,
                        &commands,
                        false,
                        &BTreeSet::new(),
                        UiLanguage::En,
                    );
                });
                let labels = texts(&shapes);
                let results = labels
                    .iter()
                    .find(|(text, _)| text == "Results")
                    .expect("results heading paints")
                    .1;
                let tokens = theme::tokens_for(theme == ThemeSetting::Dark);
                let card = shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect)
                            if rect.fill == tokens.surface
                                && rect.stroke.color == tokens.border
                                && rect.rect.contains(results.center()) =>
                        {
                            Some(rect.rect)
                        }
                        _ => None,
                    })
                    .min_by(|left, right| left.width().total_cmp(&right.width()))
                    .expect("results card paints");
                let column_width = width.min(WIZARD_MAX_WIDTH);
                assert!(
                    card.width() <= column_width + 0.5,
                    "{theme:?} {width}x{height}: results card escaped the {column_width}px column: {card:?}"
                );
                let column_left = (width - column_width) * 0.5;
                let column_right = column_left + column_width;
                assert!(
                    text_past(&shapes, column_right).is_empty(),
                    "{theme:?} {width}x{height}: text escaped the wizard column {:?}",
                    text_past(&shapes, column_right)
                );
            }
        }
    }

    #[test]
    fn skipped_results_render_as_a_neutral_notice_not_a_failure() {
        use crate::test_support::{paint, texts, THEMES};
        use rbu_core::{InstallerType, QueueItemStatus, QueueResult};
        let mut skipped = QueueResult::new(
            "demo",
            "Example Agent",
            InstallerType::Unknown,
            QueueItemStatus::Skipped,
        );
        skipped.message = Some("Already removed by earlier uninstall in this queue".into());
        for theme in THEMES {
            let mut wizard = completed_wizard(skipped.clone());
            let (commands, _rx) = std::sync::mpsc::channel();
            let labels = texts(&paint(960.0, 600.0, theme, |ui| {
                ui.set_min_size(ui.available_size());
                crate::ui::wizard_ui::show(
                    ui,
                    &mut wizard,
                    &commands,
                    false,
                    &BTreeSet::new(),
                    UiLanguage::En,
                );
            }));
            assert!(
                labels.iter().any(|(text, _)| text.contains("were skipped")),
                "{theme:?}: skipped summary is missing"
            );
            assert!(labels.iter().any(|(text, _)| {
                text.contains("Already removed by earlier uninstall in this queue")
            }));
            assert!(!labels
                .iter()
                .any(|(text, _)| text.contains("uninstall(s) failed")));
            assert!(!labels.iter().any(|(text, _)| text.contains("no exit code")));
        }
    }

    #[test]
    #[ignore = "manual 5000-row frame measurement"]
    fn frame_probe_log_5000() {
        let mut wizard = WizardState::default();
        wizard.open(vec![AppEntry::new("one", "One", AppSource::Registry)]);
        wizard.start(UiLanguage::En);
        wizard.log.clear();
        for i in 0..5000 {
            wizard.log.push(format!("Completed operation {i}"));
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (tx, _rx) = std::sync::mpsc::channel();
        crate::test_support::measure_frames(|| {
            let frame = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(740., 540.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = show(ui, &mut wizard, &tx, &BTreeSet::new(), UiLanguage::En);
                },
            );
            frame.shapes.len()
        });
        assert_eq!(wizard.log.export().lines().count(), 5000);
    }
}
