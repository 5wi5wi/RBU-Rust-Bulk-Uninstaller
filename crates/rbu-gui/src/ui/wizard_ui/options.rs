//! Options stage: uninstall behavior and safety switches.

use crate::i18n::{self, TextKey, UiLanguage};

use super::*;

fn option_row(ui: &mut Ui, value: &mut bool, label: &str, description: &str, tooltip: &str) {
    let tokens = *theme::tokens(ui);
    if fluent_checkbox_row(ui, *value, label, true)
        .on_hover_text(tooltip)
        .clicked()
    {
        *value = !*value;
    }
    ui.horizontal_top(|ui| {
        ui.add_space(16.0 + ui.spacing().item_spacing.x);
        ui.add(
            egui::Label::new(
                RichText::new(description)
                    .size(11.5)
                    .color(tokens.text_muted),
            )
            .wrap(),
        );
    });
}

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    elevated: bool,
    lang: UiLanguage,
) -> bool {
    let force = wizard.is_force();
    let tokens = *theme::tokens(ui);
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        section_title(ui, i18n::t(lang, TextKey::WizardOptionsUninstallBehavior));
        ui.add_space(4.0);
        if force {
            ui.horizontal(|ui| {
                badge(
                    ui,
                    i18n::t(lang, TextKey::WizardOptionsForceMode),
                    Tone::Danger,
                    i18n::t(
                        lang,
                        TextKey::WizardOptionsVendorUninstallersAreSkippedForThisRun,
                    ),
                );
                ui.label(
                    RichText::new(i18n::t(
                        lang,
                        TextKey::WizardOptionsNativeUninstallerSkippedQuietOptionsDoNot,
                    ))
                    .size(12.0)
                    .color(tokens.text_muted),
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(i18n::t(
                    lang,
                    TextKey::WizardOptionsLockingProcessesStayOpenEntireReviewedFolders,
                ))
                .size(11.5)
                .color(tokens.text_muted),
            );
        } else {
            option_row(
                ui,
                &mut wizard.options.quiet,
                i18n::t(lang, TextKey::CommonQuietMode),
                i18n::t(
                    lang,
                    TextKey::WizardOptionsUseASilentCommandWhenAvailableOtherwise,
                ),
                i18n::t(
                    lang,
                    TextKey::WizardOptionsUseSilentUninstallCommandsWhenAvailableOtherwise,
                ),
            );
            ui.add_space(4.0);
            option_row(
                ui,
                &mut wizard.options.kill_locking,
                i18n::t(lang, TextKey::SettingsAutomaticallyEndLockingProcesses),
                i18n::t(lang, TextKey::WizardOptionsTurnThisOffToConfirmBeforeRBU),
                i18n::t(lang, TextKey::WizardOptionsWhenOffEachLockedAppAsksFor),
            );
        }
    });
    ui.add_space(8.0);
    let restart = elevation_notice(ui, wizard, elevated, lang);
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        section_title(ui, i18n::t(lang, TextKey::WizardOptionsSafetyAndCleanup));
        ui.add_space(4.0);
        if force {
            ui.horizontal(|ui| {
                badge(
                    ui,
                    i18n::t(lang, TextKey::WizardOptionsBackupsMandatory),
                    Tone::Warning,
                    i18n::t(
                        lang,
                        TextKey::WizardOptionsForceUninstallAlwaysBacksUpRegistryLeftovers,
                    ),
                );
                ui.label(
                    RichText::new(i18n::t(
                        lang,
                        TextKey::WizardOptionsRegistryLeftoversAreBackedUpAsReg,
                    ))
                    .size(11.5)
                    .color(tokens.text_muted),
                );
            });
        } else {
            option_row(
                ui,
                &mut wizard.options.restore_point,
                i18n::t(lang, TextKey::CommonCreateRestorePoint),
                i18n::t(
                    lang,
                    TextKey::WizardOptionsRequiresAdministratorRightsIfTheRestorePoint,
                ),
                i18n::t(
                    lang,
                    TextKey::WizardOptionsRestorePointCreationNeedsElevationFailureAborts,
                ),
            );
            ui.add_space(4.0);
            option_row(
                ui,
                &mut wizard.options.backup_registry,
                i18n::t(lang, TextKey::SettingsCleanUpRegistryLeftovers),
                i18n::t(lang, TextKey::WizardOptionsRBUBacksUpEachSelectedKeyTo),
                i18n::t(lang, TextKey::WizardOptionsIfABackupFailsRBUStopsThe),
            );
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(i18n::t(lang, TextKey::CommonLeftoverScanDepth))
                .size(12.0)
                .color(tokens.text),
        );
        ui.add_space(2.0);
        let depth = wizard.options.junk_scan_depth;
        if let Some(picked) = crate::ui::segmented_toggle(
            ui,
            depth,
            &[
                (
                    JunkScanDepth::Safe,
                    i18n::t(lang, TextKey::CommonSafe),
                    i18n::t(
                        lang,
                        TextKey::SettingsOnlyExactInstallFoldersAndExactUninstall,
                    ),
                ),
                (
                    JunkScanDepth::Moderate,
                    i18n::t(lang, TextKey::CommonModerate),
                    i18n::t(
                        lang,
                        TextKey::SettingsTheStandardAppDataShortcutTaskAndPublisher,
                    ),
                ),
                (
                    JunkScanDepth::Advanced,
                    i18n::t(lang, TextKey::CommonAdvanced),
                    i18n::t(lang, TextKey::SettingsAlsoCheckCommonFilesShellFoldersAnd),
                ),
            ],
        ) {
            wizard.options.junk_scan_depth = picked;
        }
        ui.label(
            RichText::new(i18n::t(
                lang,
                TextKey::SettingsAdvancedLocationsAreAlwaysListedForReview,
            ))
            .size(11.5)
            .color(tokens.text_muted),
        );
    });

    if !force {
        let missing_quiet = wizard
            .apps
            .iter()
            .filter(|app| {
                app.quiet_uninstall_string
                    .as_deref()
                    .is_none_or(|value| value.trim().is_empty())
                    && !wizard.options.quiet_overrides.contains_key(&app.id)
            })
            .count();
        if missing_quiet > 0 && wizard.options.quiet {
            ui.add_space(8.0);
            notice(
                ui,
                Tone::Warning,
                &match missing_quiet {
                    1 => i18n::t(lang, TextKey::WizardOptionsOneAppHasNoQuietCommandAnd).to_owned(),
                    n => i18n::fill(
                        lang,
                        TextKey::WizardOptionsAppsHaveNoQuietCommandAndMay,
                        &[("n", &n.to_string())],
                    ),
                },
            );
        }
        let overridden = wizard
            .apps
            .iter()
            .filter(|app| wizard.options.quiet_overrides.contains_key(&app.id))
            .count();
        if overridden > 0 && wizard.options.quiet {
            ui.add_space(8.0);
            notice(
                ui,
                Tone::Accent,
                &i18n::fill(
                    lang,
                    TextKey::WizardOptionsAppSRunWithCustomQuietFlags,
                    &[("overridden", &overridden.to_string())],
                ),
            );
        }
    }

    if wizard.options.needs_command_review() {
        use rbu_core::hooks::{resolve_placeholders, validate_hook, HookPhase};
        let fs = rbu_win32::Win32FileSystem;
        let run = wizard.options.uninstall_options();
        let rights = if elevated {
            i18n::t(lang, TextKey::CommonAdministrator)
        } else {
            i18n::t(lang, TextKey::WizardOptionsStandardUser)
        };
        ui.strong(i18n::fill(
            lang,
            TextKey::WizardOptionsCustomCommands,
            &[("rights", rights)],
        ));
        let mut valid = true;
        for app in &wizard.apps {
            ui.label(&app.display_name);
            for (phase, raw) in [
                (HookPhase::Pre, &wizard.options.pre_uninstall_command),
                (HookPhase::Post, &wizard.options.post_uninstall_command),
            ] {
                match validate_hook(Some(raw), &fs) {
                    Ok(Some(spec)) => {
                        ui.monospace(format!(
                            "{}  {}",
                            phase.as_str(),
                            resolve_placeholders(&spec, app, phase).command_line()
                        ));
                    }
                    Ok(None) => {}
                    Err(message) => {
                        valid = false;
                        ui.label(message);
                    }
                }
            }
            if !force {
                match rbu_core::runner::effective_command(app, &run, &fs) {
                    Ok((spec, _)) => {
                        ui.monospace(spec.command_line());
                    }
                    Err(message) if wizard.options.quiet_overrides.contains_key(&app.id) => {
                        valid = false;
                        ui.label(message);
                    }
                    Err(_) => {
                        ui.label(i18n::t(
                            lang,
                            TextKey::WizardOptionsManagedByWindowsOrNoNativeCommand,
                        ));
                    }
                }
            }
        }
        let approved = wizard.approved_commands.as_ref() == Some(&wizard.options);
        if !approved || !valid {
            wizard.approved_commands = None;
        }
        if fluent_checkbox_row(
            ui,
            approved && valid,
            i18n::t(
                lang,
                TextKey::WizardOptionsAllowTheseCustomCommandsForThisRun,
            ),
            valid,
        )
        .clicked()
            && valid
        {
            wizard.approved_commands = (!approved).then(|| wizard.options.clone());
        }
    } else {
        wizard.approved_commands = None;
    }
    restart
}

pub(super) fn actions(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    let force = wizard.is_force();
    let start = ui
        .add_enabled_ui(wizard.can_execute(), |ui| {
            primary_button(ui, i18n::t(lang, TextKey::WizardOptionsStartUninstall))
        })
        .inner;
    let start = if force && !wizard.force_confirmed {
        start.on_disabled_hover_text(i18n::t(
            lang,
            TextKey::WizardOptionsConfirmForceUninstallOnTheReviewStep,
        ))
    } else {
        start
    };
    if deliberate_click(ui, &start) {
        let ids = wizard.start(lang);
        if !ids.is_empty()
            && commands
                .send(GuiCommand::StartUninstall {
                    run_id: wizard.run_id,
                    app_ids: ids,
                    targets: wizard.apps.clone(),
                    approved: wizard.approved_commands.take(),
                    review: wizard.force_request,
                    options: wizard.options.clone(),
                })
                .is_err()
        {
            wizard
                .worker_failed(i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).into());
        }
    }
    if secondary_button(ui, i18n::t(lang, TextKey::CommonBack)).clicked() {
        wizard.back_to_review();
    }
    if ghost_button(ui, i18n::t(lang, TextKey::CommonCancel)).clicked() {
        wizard.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{paint, texts, THEMES};

    #[test]
    fn leftover_depth_options_render_in_both_themes() {
        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            let shapes = paint(1280.0, 800.0, theme_setting, |ui| {
                let _ = show(ui, &mut wizard, false, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            for expected in ["Leftover scan depth", "Safe", "Moderate", "Advanced"] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "{theme_setting:?}: missing {expected:?}"
                );
            }
        }
    }

    #[test]
    fn clicking_advanced_depth_updates_wizard_options() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut wizard = WizardState::default();
        let mut full = None;
        for _ in 0..4 {
            full = Some(ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    let _ = show(ui, &mut wizard, false, UiLanguage::En);
                },
            ));
        }
        let full = full.expect("warm-up frames");
        let pos = texts(&full.shapes)
            .into_iter()
            .find(|(text, _)| text == "Advanced")
            .map(|(_, rect)| rect.center())
            .expect("Advanced option paints");
        let click = |pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![click(true)],
            vec![click(false)],
            vec![],
        ] {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = show(ui, &mut wizard, false, UiLanguage::En);
                },
            );
        }
        assert_eq!(wizard.options.junk_scan_depth, JunkScanDepth::Advanced);
    }
}
