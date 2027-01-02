//! Leftovers stage: review groups, selection, manual-review actions, and
//! the clean action.

mod contents;

use super::*;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::wizard::LeftoverGroup;
use rbu_core::JunkFailure;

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

fn search_heading(ui: &mut Ui, wizard: &mut WizardState, lang: UiLanguage) {
    let busy = wizard.is_busy();
    if wizard.finder_searched {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::semibold(
                wizard.finder_name.as_deref().unwrap_or_default(),
                14.0,
            ));
            if !busy && ghost_button(ui, i18n::t(lang, TextKey::WizardLeftoversNewSearch)).clicked()
            {
                let name = wizard.finder_name.take();
                wizard.open_finder();
                wizard.finder_name = name;
            }
        });
    }
}

/// Kept outside the scrolling tree so bulk actions are reachable at any depth.
pub(super) fn toolbar(ui: &mut Ui, wizard: &mut WizardState, lang: UiLanguage) {
    if wizard.finder_name.is_some() {
        search_heading(ui, wizard, lang);
        if !wizard.finder_searched {
            return;
        }
    }
    let tokens = *theme::tokens(ui);
    let groups = wizard.groups();
    let has_risky = wizard.leftovers.iter().any(is_risky);
    let risky_unlocked = wizard.leftover_risky_unlocked;
    let can_select_more = wizard.leftovers.iter().any(|candidate| {
        !candidate.separate_selection()
            && wizard.leftover_is_selectable(candidate)
            && (!wizard.leftover_selected.contains(&candidate.id)
                || wizard.partial.contains_key(&candidate.id))
    });
    ui.horizontal_wrapped(|ui| {
        if wizard.cleanup_pending {
            ui.disable();
        }
        if ui
            .add_enabled_ui(can_select_more && !wizard.cleanup_pending, |ui| {
                secondary_button(ui, i18n::t(lang, TextKey::WizardLeftoversSelectAll))
            })
            .inner
            .on_hover_text(i18n::t(
                lang,
                TextKey::WizardLeftoversIncludesAppDataBackupsAndPublicLaunchers,
            ))
            .on_disabled_hover_text(if wizard.cleanup_pending {
                i18n::t(lang, TextKey::WizardLeftoversCleanupIsInProgress)
            } else if wizard.leftover_selected.is_empty() {
                i18n::t(
                    lang,
                    TextKey::WizardLeftoversNoItemsAreAvailableForSelection,
                )
            } else {
                i18n::t(lang, TextKey::WizardLeftoversAllAvailableItemsAreSelected)
            })
            .clicked()
        {
            wizard.select_all_leftovers();
        }
        if groups.contains_key(&LeftoverGroup::Likely)
            && secondary_button(ui, i18n::t(lang, TextKey::WizardLeftoversSelectLikely))
                .on_hover_text(i18n::t(
                    lang,
                    TextKey::WizardLeftoversSelectOnlyLikelyLeftoversThisClearsAll,
                ))
                .clicked()
        {
            wizard.select_safe_leftovers();
        }
        if ui
            .add_enabled_ui(!wizard.leftover_selected.is_empty(), |ui| {
                ghost_button(ui, i18n::t(lang, TextKey::CommonClear))
            })
            .inner
            .clicked()
        {
            wizard.clear_leftovers();
        }
        if wizard
            .leftovers
            .iter()
            .any(|c| c.contents.as_ref().is_some_and(|t| !t.entries.is_empty()))
        {
            let label = if wizard.trees_open {
                i18n::t(lang, TextKey::WizardLeftoversCollapseAll)
            } else {
                i18n::t(lang, TextKey::WizardLeftoversExpandAll)
            };
            if ghost_button(ui, label).clicked() {
                wizard.set_trees_open(!wizard.trees_open);
            }
        }
        if has_risky {
            let label = if risky_unlocked {
                i18n::t(lang, TextKey::WizardLeftoversLockRiskyItems)
            } else {
                i18n::t(lang, TextKey::WizardLeftoversUnlockRiskyItems)
            };
            if ghost_button(ui, label)
                .on_hover_text(i18n::t(
                    lang,
                    TextKey::WizardLeftoversLockingClearsRiskySelectionsBackupsAndPublic,
                ))
                .clicked()
            {
                wizard.set_leftover_risky_unlocked(!risky_unlocked);
            }
        }
        ui.add_space(6.0);
        let available = wizard
            .leftovers
            .iter()
            .filter(|candidate| wizard.leftover_is_selectable(candidate))
            .count();
        let unavailable = wizard.leftovers.len() - available;
        let (count, total, bytes) = wizard.selection_totals();
        let mut summary = i18n::fill_raw(
            lang,
            TextKey::WizardLeftoversOfSelected,
            &[("count", &count.to_string()), ("total", &total.to_string())],
        );
        if count > 0 && bytes.is_some() {
            summary.push_str(&format!(" · {}", format_size(bytes)));
        }
        if unavailable > 0 {
            summary.push_str(&i18n::fill_raw(
                lang,
                TextKey::WizardLeftoversUnavailable,
                &[("unavailable", &unavailable.to_string())],
            ));
        }
        ui.label(
            RichText::new(i18n::display_text(lang, &summary))
                .size(11.0)
                .color(tokens.text_muted),
        )
        .on_hover_text(i18n::t(
            lang,
            TextKey::WizardLeftoversLogicalFileSizesCanExceedSpaceFreed,
        ));
    });
    if wizard.leftover_risky_unlocked {
        ui.add_space(6.0);
        notice(
            ui,
            Tone::Danger,
            i18n::t(
                lang,
                TextKey::WizardLeftoversRiskyItemsAreUnlockedReviewEachReason,
            ),
        );
    }
    crate::ui::hairline(ui, tokens.divider);
}

/// Returns true while no results list should be shown.
fn finder(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) -> bool {
    let tokens = *theme::tokens(ui);
    if wizard.leftovers.is_empty() {
        search_heading(ui, wizard, lang);
    }
    if !wizard.finder_searched {
        ui.label(i18n::t(
            lang,
            TextKey::WizardLeftoversEnterTheNameOfAnAppYou,
        ));
        ui.label(i18n::t(
            lang,
            TextKey::WizardLeftoversRBUChecksAppDataBackupsLaunchersRegistry,
        ));
        ui.add_space(8.0);
        let depth = wizard.options.junk_scan_depth;
        let name = wizard.finder_name.as_mut().expect("finder open");
        let input = ui.add(
            egui::TextEdit::singleline(name)
                .hint_text(i18n::t(lang, TextKey::WizardLeftoversAppName))
                .desired_width(ui.available_width())
                .char_limit(255),
        );
        if !ui.data_mut(|d| {
            d.get_temp::<bool>(input.id.with("focused"))
                .unwrap_or_default()
        }) {
            input.request_focus();
            ui.data_mut(|d| d.insert_temp(input.id.with("focused"), true));
        }
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let ready = !name.trim().is_empty();
        ui.add_space(8.0);
        action_row(ui, |ui| {
            let find = ui
                .add_enabled_ui(ready, |ui| {
                    primary_button(ui, i18n::t(lang, TextKey::CommonFindLeftovers))
                })
                .inner;
            if ready && (enter || find.clicked()) {
                if commands
                    .send(GuiCommand::FindLeftovers {
                        name: name.trim().to_owned(),
                        depth,
                    })
                    .is_ok()
                {
                    wizard.leftover_scanning = true;
                    wizard.finder_searched = true;
                    wizard.error = None;
                } else {
                    wizard.error =
                        Some(i18n::t(lang, TextKey::WizardLeftoversTheScannerIsUnavailable).into());
                }
            }
            if ghost_button(ui, i18n::t(lang, TextKey::CommonClose)).clicked() {
                wizard.open = false;
            }
        });
        return true;
    }
    if wizard.leftover_scanning {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(i18n::t(
                lang,
                TextKey::WizardLeftoversCheckingFoldersAndRegistrations,
            ));
        });
        return true;
    }
    if wizard.leftovers.is_empty() {
        if wizard.leftover_failures.is_empty() {
            ui.label(i18n::t(
                lang,
                TextKey::WizardLeftoversNoMatchingLeftoversFoundInTheLocations,
            ));
        } else {
            failure_warning(ui, &wizard.leftover_failures, &tokens, lang);
        }
        if secondary_button(ui, i18n::t(lang, TextKey::CommonClose)).clicked() {
            wizard.close();
        }
        return true;
    }
    false
}

fn startup_rows(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    lang: UiLanguage,
) {
    if wizard.linked_startup.is_empty() {
        return;
    }
    card(ui, |ui| {
        section_title(ui, i18n::t(lang, TextKey::CommonStartupEntries));
        ui.label(i18n::t(
            lang,
            TextKey::WizardLeftoversTheseEntriesStillPointToAMissing,
        ));
        for entry in &wizard.linked_startup {
            let confirming = wizard.confirm_startup.as_ref() == Some(&entry.id);
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::semibold(&entry.name, 13.0));
                ui.label(entry.source.label());
                if entry.scope == rbu_core::StartupScope::Machine && !elevated {
                    ui.label(i18n::t(lang, TextKey::WizardLeftoversAdministratorRequired));
                } else if !confirming
                    && ghost_button(ui, i18n::t(lang, TextKey::WizardLeftoversRemoveEntry))
                        .clicked()
                {
                    wizard.confirm_startup = Some(entry.id.clone());
                }
            });
            ui.add(egui::Label::new(&entry.command).truncate())
                .on_hover_text(&entry.command);
            if confirming {
                if entry.source == rbu_core::StartupSource::StartupFolder {
                    let file = rbu_win32::startup::startup_file(entry);
                    ui.label(i18n::fill(
                        lang,
                        TextKey::WizardLeftoversPermanentlyDeleteThisStartupFileOrShortcut,
                        &[("0", &(file.display()).to_string())],
                    ));
                } else {
                    ui.label(i18n::t(
                        lang,
                        TextKey::WizardLeftoversPermanentlyRemoveThisStartupRegistration,
                    ));
                }
                ui.label(i18n::t(
                    lang,
                    TextKey::WizardLeftoversRBUSavesACopyInLOCALAPPDATABu,
                ));
                ui.horizontal(|ui| {
                    if secondary_button(ui, i18n::t(lang, TextKey::CommonCancel)).clicked() {
                        wizard.confirm_startup = None;
                    }
                    if danger_button(ui, i18n::t(lang, TextKey::WizardLeftoversRemoveAndScan))
                        .clicked()
                    {
                        let command = GuiCommand::RemoveLinkedStartup {
                            entry: Box::new(entry.clone()),
                        };
                        if commands.send(command).is_ok() {
                            wizard.cleanup_pending = true;
                        } else {
                            wizard.error = Some(
                                i18n::t(
                                    lang,
                                    TextKey::WizardLeftoversTheStartupManagerIsUnavailable,
                                )
                                .into(),
                            );
                            wizard.confirm_startup = None;
                        }
                    }
                });
            }
        }
    });
    ui.add_space(8.0);
}

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    lang: UiLanguage,
) {
    let tokens = *theme::tokens(ui);
    if wizard.finder_name.is_some() && finder(ui, wizard, commands, lang) {
        return;
    }
    let force = wizard.is_force();
    // Force runs always back up registry leftovers, regardless of the native
    // per-run toggle (which is hidden in Force mode).
    let backup_registry = wizard.registry_cleanup_enabled();
    if force {
        notice(
            ui,
            Tone::Danger,
            i18n::t(
                lang,
                TextKey::WizardLeftoversForceUninstallRunTheVendorUninstallerWas,
            ),
        );
        ui.add_space(8.0);
    }
    if let Some(message) = &wizard.startup_error {
        notice(ui, Tone::Warning, message);
        ui.add_space(6.0);
    }
    if wizard.leftover_scanning {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(if wizard.startup_review.is_some() {
                        i18n::t(
                            lang,
                            TextKey::WizardLeftoversCheckingLaunchersAppDataAndRegistrations,
                        )
                    } else {
                        i18n::t(
                            lang,
                            TextKey::WizardLeftoversCheckingFilesFoldersShortcutsAndRegistryEntries,
                        )
                    })
                    .size(12.0)
                    .color(tokens.text_muted),
                );
            });
        });
        return;
    }

    if wizard.startup_review.is_some() && !wizard.leftovers.is_empty() {
        ui.label(i18n::t(
            lang,
            TextKey::WizardLeftoversReviewTheSelectedItemsBeforeCleanup,
        ));
        ui.add_space(6.0);
    }
    if wizard.cleanup_pending && wizard.confirm_startup.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(i18n::t(lang, TextKey::WizardLeftoversRemovingStartupEntry));
        });
        return;
    }
    ui.add_enabled_ui(!wizard.cleanup_pending, |ui| {
        startup_rows(ui, wizard, commands, elevated, lang)
    });
    if wizard.cleanup_pending && wizard.confirm_startup.is_some() {
        return;
    }
    let failed_count = wizard.failed_results().count();
    if failed_count > 0 {
        notice(
            ui,
            Tone::Warning,
            &i18n::fill(
                lang,
                TextKey::WizardLeftoversUninstallSFailedLeftoversOnlyCoverApps,
                &[("failed_count", &failed_count.to_string())],
            ),
        );
        for result in wizard.failed_results() {
            let exit = result
                .exit_code
                .map(|code| i18n::fill(lang, TextKey::CommonExit, &[("code", &code.to_string())]))
                .unwrap_or_else(|| i18n::t(lang, TextKey::CommonNoExitCode).into());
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
        if succeeded == 0 && wizard.startup_review.is_none() {
            notice(
                ui,
                Tone::Warning,
                i18n::t(
                    lang,
                    TextKey::WizardLeftoversNoAppsUninstalledSuccessfullySoLeftoversWere,
                ),
            );
        } else if !wizard.leftover_failures.is_empty() {
            failure_warning(ui, &wizard.leftover_failures, &tokens, lang);
        } else if wizard.startup_review.is_some() {
            ui.label(i18n::t(
                lang,
                TextKey::WizardLeftoversNoMatchingLeftoversFoundInTheLocations,
            ));
        } else if !wizard.linked_startup.is_empty() {
            ui.label(i18n::t(lang, TextKey::WizardLeftoversNoOtherLeftoversFound));
        } else if wizard.has_failures() {
            notice(
                ui,
                Tone::Warning,
                i18n::t(
                    lang,
                    TextKey::WizardLeftoversNoLeftoverCandidatesFoundForTheApps,
                ),
            );
        } else {
            notice(
                ui,
                Tone::Success,
                i18n::t(
                    lang,
                    TextKey::WizardLeftoversNoMatchingFilesFoldersOrRegistryEntries,
                ),
            );
        }
        ui.add_space(8.0);
        action_row(ui, |ui| {
            if succeeded > 0 || wizard.startup_review.is_some() {
                rescan_button(ui, wizard, commands, lang);
            }
            if primary_button(ui, i18n::t(lang, TextKey::CommonClose)).clicked() {
                wizard.close();
            }
        });
        return;
    }

    if elevated && wizard.options.quarantine_leftovers {
        notice(
            ui,
            Tone::Warning,
            i18n::t(
                lang,
                TextKey::WizardLeftoversElevatedCleanupUsesAdministratorRecovery,
            ),
        );
        ui.add_space(8.0);
    }

    let registry_count = wizard
        .leftovers
        .iter()
        .filter(|c| c.kind.is_registry())
        .count();
    let folders = wizard
        .leftovers
        .iter()
        .filter(|c| {
            matches!(
                c.kind,
                rbu_core::JunkKind::InstallDirectory
                    | rbu_core::JunkKind::PublisherDirectory
                    | rbu_core::JunkKind::AppDataDirectory
                    | rbu_core::JunkKind::CommonFilesDirectory
                    | rbu_core::JunkKind::StartMenuFolder
                    | rbu_core::JunkKind::DesktopFolder
                    | rbu_core::JunkKind::QuickLaunchFolder
                    | rbu_core::JunkKind::SendToFolder
                    | rbu_core::JunkKind::GameDataDirectory
            )
        })
        .count();
    let other = wizard.leftovers.len() - folders - registry_count;
    if wizard.finder_name.is_none() {
        ui.label(
            RichText::new(i18n::fill(
                lang,
                TextKey::WizardLeftoversTopLevelFoldersRegistryEntriesOtherItems,
                &[
                    ("folders", &folders.to_string()),
                    ("registry_count", &registry_count.to_string()),
                    ("other", &other.to_string()),
                ],
            ))
            .strong(),
        );
    }
    if folders > 0 {
        if let Some(summary) = folder_summary(&wizard.leftovers, lang) {
            ui.label(theme::semibold(summary, 12.5));
        }
        let guidance = if wizard.finder_name.is_some() {
            i18n::t(
                lang,
                TextKey::WizardLeftoversNameMatchesCanBelongToOtherApps,
            )
        } else {
            i18n::t(
                lang,
                TextKey::WizardLeftoversSelectingAFolderIncludesEverythingInsideIt,
            )
        };
        ui.label(RichText::new(guidance).size(12.0).color(tokens.text_muted));
    }
    ui.add_space(6.0);
    if backup_registry && registry_count > 0 {
        ui.label(i18n::t(
            lang,
            TextKey::WizardLeftoversRBUSavesARegBackupBeforeRemoving,
        ));
    }
    if !backup_registry && registry_count > 0 {
        notice(
            ui,
            Tone::Warning,
            i18n::t(
                lang,
                TextKey::WizardLeftoversRegistryCleanupIsOffRBUWillKeep,
            ),
        );
        ui.add_space(8.0);
    }
    let groups = wizard.groups();
    let can_schedule = can_schedule_reboot(wizard, elevated);
    let reboot_response = ui
        .add_enabled_ui(can_schedule, |ui| {
            ui.horizontal(|ui| {
                let checkbox = fluent_checkbox(
                    ui,
                    can_schedule && wizard.leftover_delete_on_reboot,
                    false,
                    i18n::t(
                        lang,
                        TextKey::WizardLeftoversScheduleLockedItemsForDeletionOnReboot,
                    ),
                );
                ui.label(
                    RichText::new(i18n::t(
                        lang,
                        TextKey::WizardLeftoversScheduleLockedItemsForDeletionOnReboot,
                    ))
                    .size(11.0)
                    .color(if can_schedule {
                        tokens.text
                    } else {
                        tokens.text_faint
                    }),
                );
                checkbox
            })
            .inner
        })
        .inner;
    let reboot_response = if can_schedule {
        reboot_response.on_hover_text(i18n::t(
            lang,
            TextKey::WizardLeftoversIfASelectedLeftoverIsLockedBy,
        ))
    } else if elevated {
        let message = if wizard.finder_name.is_some() || wizard.startup_review.is_some() {
            i18n::t(
                lang,
                TextKey::WizardLeftoversOnlyAvailableDuringLeftoverReviewAfterAn,
            )
        } else {
            i18n::t(
                lang,
                TextKey::WizardLeftoversOnlyAvailableForCompleteSelectionsAfterUninstall,
            )
        };
        reboot_response.on_disabled_hover_text(message)
    } else {
        reboot_response.on_disabled_hover_text(i18n::t(
            lang,
            TextKey::WizardLeftoversRequiresAdministratorPrivileges,
        ))
    };
    if reboot_response.clicked() {
        wizard.leftover_delete_on_reboot = !wizard.leftover_delete_on_reboot;
    }
    ui.add_space(6.0);

    let mut toggled = None;
    let mut entry_toggle = None;
    let mut pending: Vec<(String, ManualRequest)> = Vec::new();
    for (group, indices) in groups {
        card(ui, |ui| {
            let (label, tone) = match group {
                LeftoverGroup::Likely => (
                    i18n::t(lang, TextKey::WizardLeftoversLikelyLeftovers),
                    Tone::Accent,
                ),
                LeftoverGroup::Registrations => (
                    i18n::t(lang, TextKey::WizardLeftoversWindowsRegistrations),
                    Tone::Accent,
                ),
                LeftoverGroup::AppData => (
                    i18n::t(lang, TextKey::WizardLeftoversReviewAppData),
                    Tone::Accent,
                ),
                LeftoverGroup::Backups => (
                    i18n::t(lang, TextKey::WizardLeftoversBackupsSelectSeparately),
                    Tone::Neutral,
                ),
                LeftoverGroup::Public => (
                    i18n::t(
                        lang,
                        TextKey::WizardLeftoversPublicLaunchersSelectSeparately,
                    ),
                    Tone::Neutral,
                ),
                LeftoverGroup::Uncertain => (
                    i18n::t(lang, TextKey::WizardLeftoversCheckFirst),
                    Tone::Warning,
                ),
                LeftoverGroup::Risky if wizard.leftover_risky_unlocked => (
                    i18n::t(lang, TextKey::WizardLeftoversExtraReviewUnlocked),
                    Tone::Danger,
                ),
                LeftoverGroup::Risky => (
                    i18n::t(lang, TextKey::WizardLeftoversExtraReviewLocked),
                    Tone::Danger,
                ),
                LeftoverGroup::Manual => (
                    i18n::t(lang, TextKey::WizardLeftoversManualReview),
                    Tone::Warning,
                ),
                LeftoverGroup::RegistryOff => (
                    i18n::t(lang, TextKey::WizardLeftoversRegistryCleanupOff),
                    Tone::Neutral,
                ),
                LeftoverGroup::Blocked => {
                    (i18n::t(lang, TextKey::WizardLeftoversBlocked), Tone::Danger)
                }
            };
            ui.horizontal(|ui| {
                badge(ui, label, tone, label);
                ui.label(theme::semibold(item_count(indices.len(), lang), 12.0));
            });
            ui.add_space(4.0);
            for (row, index) in indices.into_iter().enumerate() {
                if row > 0 {
                    crate::ui::hairline(ui, tokens.divider);
                }
                let candidate = &wizard.leftovers[index];
                let selectable =
                    wizard.leftover_is_selectable(candidate) && !wizard.cleanup_pending;
                let selected = wizard.leftover_selected.contains(&candidate.id);
                let location = location_text(candidate);
                let reasons = candidate
                    .reasons
                    .iter()
                    .map(|r| localize_fixture_reason(lang, r.trim_end_matches('.')))
                    .collect::<Vec<_>>()
                    .join(". ");
                let reasons = if reasons.is_empty() {
                    reasons
                } else {
                    i18n::fill(
                        lang,
                        TextKey::WizardLeftoversText,
                        &[("reasons", &reasons.to_string())],
                    )
                };
                ui.horizontal(|ui| {
                    let response = ui
                        .add_enabled_ui(selectable, |ui| {
                            fluent_checkbox(
                                ui,
                                selected,
                                wizard.partial.contains_key(&candidate.id),
                                &location,
                            )
                        })
                        .inner;
                    let response = if selectable {
                        response
                    } else if candidate.hard_blocked {
                        response.on_disabled_hover_text(&reasons)
                    } else if !backup_registry && candidate.kind.is_registry() {
                        response.on_disabled_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversRegistryCleanupWasTurnedOffInOptions,
                        ))
                    } else if is_risky(candidate) {
                        response.on_disabled_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversRiskyItemLockedUseUnlockRiskyItems,
                        ))
                    } else {
                        response.on_disabled_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversThisCandidateIsHandledByItsManual,
                        ))
                    };
                    if response.clicked() {
                        toggled = Some(candidate.id.clone());
                    }
                    ui.add(egui::Label::new(theme::semibold(&location, 12.5)).wrap())
                        .on_hover_text(format!("{location}\n{reasons}"));
                });
                ui.horizontal_top(|ui| {
                    ui.add_space(16.0 + ui.spacing().item_spacing.x);
                    ui.vertical(|ui| {
                        if !candidate.match_reason.trim().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(localize_fixture_reason(
                                        lang,
                                        candidate.match_reason.trim(),
                                    ))
                                    .size(11.5)
                                    .color(tokens.text_muted),
                                )
                                .wrap(),
                            );
                        }
                        if candidate.hard_blocked
                            && candidate.contents.is_none()
                            && candidate.file_count.is_none()
                            && matches!(
                                candidate.kind,
                                rbu_core::JunkKind::InstallDirectory
                                    | rbu_core::JunkKind::AppDataDirectory
                                    | rbu_core::JunkKind::PublisherDirectory
                                    | rbu_core::JunkKind::CommonFilesDirectory
                                    | rbu_core::JunkKind::StartMenuFolder
                                    | rbu_core::JunkKind::DesktopFolder
                                    | rbu_core::JunkKind::QuickLaunchFolder
                                    | rbu_core::JunkKind::SendToFolder
                                    | rbu_core::JunkKind::GameDataDirectory
                            )
                        {
                            if let Some(path) = &candidate.path {
                                if ghost_button(ui, i18n::t(lang, TextKey::CommonOpenFolder))
                                    .clicked()
                                {
                                    let _ = commands
                                        .send(GuiCommand::OpenFolder { path: path.clone() });
                                }
                            }
                        }
                        if let Some(i) = show_details(ui, candidate, &reasons, wizard, lang) {
                            entry_toggle = Some((candidate.id.clone(), i));
                        }
                    });
                });
                // Services and scheduled tasks are never deleted
                // automatically: the row carries the repair action instead.
                if candidate.manual_only {
                    manual_action_row(ui, wizard, candidate, elevated, &tokens, &mut pending, lang);
                }
            }
        });
        ui.add_space(6.0);
    }
    if !wizard.leftover_failures.is_empty() {
        ui.add_space(2.0);
        failure_warning(ui, &wizard.leftover_failures, &tokens, lang);
    }
    if let Some((id, index)) = entry_toggle {
        wizard.toggle_entry(&id, index);
    }
    if let Some(id) = toggled {
        wizard.toggle_leftover(&id);
    }
    for (candidate_id, request) in pending {
        apply_manual_request(wizard, commands, &candidate_id, request, lang);
    }

    let has_cleanable = wizard
        .leftovers
        .iter()
        .any(|candidate| !candidate.hard_blocked && !candidate.manual_only);
    if !has_cleanable {
        let all_hard_blocked = wizard
            .leftovers
            .iter()
            .all(|candidate| candidate.hard_blocked);
        notice(
            ui,
            Tone::Neutral,
            if all_hard_blocked {
                i18n::t(
                    lang,
                    TextKey::WizardLeftoversAllRemainingCandidatesAreBlockedRBUCannot,
                )
            } else {
                i18n::t(
                    lang,
                    TextKey::WizardLeftoversOnlyBlockedOrManualReviewCandidatesRemain,
                )
            },
        );
    }
}

pub(super) fn rescan_button(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    if !wizard.cleanup_pending
        && !wizard.leftover_scanning
        && ghost_button(ui, i18n::t(lang, TextKey::WizardLeftoversScanAgain))
            .on_hover_text(i18n::t(
                lang,
                TextKey::WizardLeftoversRefreshLeftoversAndClearSelectionsTheUninstaller,
            ))
            .clicked()
    {
        let command = match wizard.finder_name.clone() {
            Some(name) => GuiCommand::FindLeftovers {
                name,
                depth: wizard.options.junk_scan_depth,
            },
            None => GuiCommand::RescanLeftovers,
        };
        if commands.send(command).is_ok() {
            wizard.request_leftover_rescan();
        } else {
            wizard.error =
                Some(i18n::t(lang, TextKey::WizardLeftoversTheScannerIsUnavailable).into());
        }
    }
}

fn can_schedule_reboot(wizard: &WizardState, elevated: bool) -> bool {
    elevated
        && wizard.partial.is_empty()
        && wizard.finder_name.is_none()
        && wizard.startup_review.is_none()
}

pub(super) fn actions(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    lang: UiLanguage,
) {
    let tokens = *theme::tokens(ui);
    let backup_registry = wizard.registry_cleanup_enabled();
    ui.add_space(8.0);
    action_row(ui, |ui| {
        let candidate_ids: Vec<String> = wizard
            .cleanup_candidates(backup_registry)
            .into_iter()
            .map(|candidate| candidate.id.clone())
            .collect();
        let (count, total, bytes) = wizard.selection_totals();
        let clean = ui
            .add_enabled_ui(!candidate_ids.is_empty() && !wizard.cleanup_pending, |ui| {
                primary_button(
                    ui,
                    i18n::fill(
                        lang,
                        TextKey::WizardLeftoversClean,
                        &[("0", &item_count_raw(count, lang))],
                    ),
                )
            })
            .inner;
        if deliberate_click(ui, &clean)
            && wizard.begin_cleanup()
            && commands
                .send(GuiCommand::Cleanup {
                    choices: candidate_ids
                        .into_iter()
                        .map(|id| {
                            let choice = wizard.partial.get(&id).cloned().map_or(
                                rbu_core::junk::CleanupChoice::Whole,
                                rbu_core::junk::CleanupChoice::Only,
                            );
                            (id, choice)
                        })
                        .collect(),
                    backup_registry,
                    allow_risky: wizard.leftover_risky_unlocked,
                    delete_on_reboot: can_schedule_reboot(wizard, elevated)
                        && wizard.leftover_delete_on_reboot,
                    quarantine: wizard.options.quarantine_leftovers,
                })
                .is_err()
        {
            wizard.on_cleanup_failure(
                i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).into(),
            );
        }
        if wizard.cleanup_pending {
            ui.spinner();
            ui.label(
                RichText::new(i18n::t(
                    lang,
                    TextKey::WizardLeftoversCleaningSelectedLeftovers,
                ))
                .size(11.0)
                .color(tokens.text_muted),
            );
        }
        rescan_button(ui, wizard, commands, lang);
        if ui
            .add_enabled_ui(!wizard.cleanup_pending, |ui| {
                ghost_button(ui, i18n::t(lang, TextKey::CommonClose))
            })
            .inner
            .clicked()
        {
            wizard.close();
        }
        if !wizard.partial.is_empty() {
            let mut summary = i18n::fill_raw(
                lang,
                TextKey::WizardLeftoversKept,
                &[("0", &(total - count).to_string())],
            );
            if bytes.is_some() {
                summary.push_str(&i18n::fill_raw(
                    lang,
                    TextKey::WizardLeftoversLogicalSizeSelected,
                    &[("0", &(format_size(bytes)).to_string())],
                ));
            }
            let summary = i18n::display_text(lang, &summary);
            ui.add(
                egui::Label::new(RichText::new(&summary).size(11.5).color(tokens.text_muted))
                    .truncate(),
            )
            .on_hover_text(summary);
        }
    });
}

fn location_text(candidate: &rbu_core::JunkCandidate) -> String {
    if let Some(path) = &candidate.path {
        return path.display().to_string();
    }
    if let Some(key) = &candidate.registry_key {
        let hive = match key.hive {
            rbu_core::RegistryHive::Hklm => "HKLM",
            rbu_core::RegistryHive::Hkcu => "HKCU",
        };
        let view = match key.view {
            rbu_core::RegistryView::Native32 => "32-bit",
            rbu_core::RegistryView::Native64 => "64-bit",
        };
        return format!(r"{hive}\{}  ({view})", key.path);
    }
    candidate.display.clone()
}

fn counted(lang: UiLanguage, n: u64, noun: i18n::NounKind) -> String {
    i18n::fill(
        lang,
        TextKey::WizardLeftoversText2,
        &[
            ("n", &n.to_string()),
            ("noun", i18n::noun(lang, n as usize, noun)),
            ("0", ""),
        ],
    )
}

fn counted_raw(lang: UiLanguage, n: u64, noun: i18n::NounKind) -> String {
    i18n::fill_raw(
        lang,
        TextKey::WizardLeftoversText2,
        &[
            ("n", &n.to_string()),
            ("noun", i18n::noun(lang, n as usize, noun)),
            ("0", ""),
        ],
    )
}

fn folder_summary(items: &[rbu_core::JunkCandidate], lang: UiLanguage) -> Option<String> {
    use rbu_core::util::normalize_path_key;
    let mut roots = BTreeSet::new();
    let (mut files, mut folders, mut bytes) = (0u64, 0u64, 0u64);
    for c in items {
        if c.contents.is_some() {
            roots.insert(normalize_path_key(c.path.as_ref()?));
        }
    }
    for c in items {
        let Some(tree) = &c.contents else { continue };
        let path = c.path.as_ref()?;
        if path
            .ancestors()
            .skip(1)
            .any(|p| roots.contains(&normalize_path_key(p)))
        {
            continue;
        }
        folders += 1 + tree.subfolders;
        files += c.file_count?;
        bytes = bytes.saturating_add(c.size_bytes?);
    }
    (folders > 0).then(|| {
        i18n::fill(
            lang,
            TextKey::WizardLeftoversInScannedFoldersLogicalSize,
            &[
                (
                    "0",
                    &counted_raw(lang, files + folders, i18n::NounKind::Item),
                ),
                ("1", &counted_raw(lang, folders, i18n::NounKind::Folder)),
                ("2", &counted_raw(lang, files, i18n::NounKind::File)),
                ("3", &(format_size(Some(bytes))).to_string()),
            ],
        )
    })
}

fn warning_summary(failures: &[JunkFailure], lang: UiLanguage) -> &'static str {
    if !failures.is_empty() && failures.iter().all(JunkFailure::requires_administrator) {
        i18n::t(
            lang,
            TextKey::WizardLeftoversSomeMachineWideLocationsRequireAdministratorPrivileges,
        )
    } else {
        i18n::t(
            lang,
            TextKey::WizardLeftoversSomeLeftoverLocationsCouldNotBeScanned,
        )
    }
}

fn scan_warning_reason_label(
    reason: rbu_core::ScanWarningReason,
    lang: UiLanguage,
) -> &'static str {
    use rbu_core::ScanWarningReason::*;
    i18n::t(
        lang,
        match reason {
            RequiresAdministrator => TextKey::ScanWarningRequiresAdministrator,
            AccessDenied => TextKey::ScanWarningAccessDenied,
            IoError => TextKey::ScanWarningIoError,
            Timeout => TextKey::ScanWarningTimeout,
            ReparsePoint => TextKey::ScanWarningRedirectedFolderSkipped,
            Changed => TextKey::ScanWarningChangedDuringScan,
            Other => TextKey::ScanWarningScanFailed,
        },
    )
}

fn localize_fixture_reason(lang: UiLanguage, reason: &str) -> String {
    match reason.trim_end_matches('.') {
        "Folder name matches the removed application" => i18n::t(
            lang,
            TextKey::WizardLeftoversReasonFolderNameMatchesRemovedApplication,
        )
        .to_owned(),
        "Inside a protected shared registration; review manually before removing" => i18n::t(
            lang,
            TextKey::WizardLeftoversReasonProtectedSharedRegistration,
        )
        .to_owned(),
        _ => reason.to_owned(),
    }
}

fn warning_headline(failure: &JunkFailure, lang: UiLanguage) -> String {
    let reason = failure
        .reason
        .map(|reason| scan_warning_reason_label(reason, lang))
        .unwrap_or(i18n::t(lang, TextKey::WizardLeftoversScanFailed));
    match failure.scope.as_deref() {
        Some(scope) => i18n::fill(
            lang,
            TextKey::WizardLeftoversText3,
            &[("0", &failure.label), ("scope", scope), ("reason", reason)],
        ),
        None => i18n::fill(
            lang,
            TextKey::WizardLeftoversText4,
            &[("0", &failure.label), ("reason", reason)],
        ),
    }
}

fn failure_warning(
    ui: &mut Ui,
    failures: &[JunkFailure],
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    if failures.is_empty() {
        return;
    }
    notice(ui, Tone::Warning, warning_summary(failures, lang));
    egui::CollapsingHeader::new(
        RichText::new(i18n::fill(
            lang,
            TextKey::WizardLeftoversDetails,
            &[("0", &(failures.len()).to_string())],
        ))
        .size(11.5)
        .color(tokens.text),
    )
    .id_salt("leftover-scan-warning-details")
    .default_open(false)
    .show_background(false)
    .show(ui, |ui| {
        for failure in failures {
            ui.add(
                egui::Label::new(
                    RichText::new(warning_headline(failure, lang))
                        .size(11.5)
                        .color(tokens.warning),
                )
                .wrap(),
            );
            let reason = failure
                .reason
                .map(|reason| scan_warning_reason_label(reason, lang))
                .unwrap_or("");
            if !failure.message.is_empty() && !failure.message.eq_ignore_ascii_case(reason) {
                ui.add(
                    egui::Label::new(
                        RichText::new(&failure.message)
                            .size(11.0)
                            .color(tokens.text_muted),
                    )
                    .wrap(),
                );
            }
        }
    });
}

fn show_details(
    ui: &mut Ui,
    candidate: &rbu_core::JunkCandidate,
    reasons: &str,
    wizard: &WizardState,
    lang: UiLanguage,
) -> Option<usize> {
    let tokens = *theme::tokens(ui);
    if candidate.registration.is_some() {
        ui.add(egui::Label::new(RichText::new(reasons).size(12.0).color(tokens.text_muted)).wrap());
        return None;
    }
    let mut details = super::junk_kind_label(candidate.kind, lang).to_owned();
    if let Some(tree) = &candidate.contents {
        if !tree.entries.is_empty() {
            if !reasons.is_empty() {
                ui.label(RichText::new(reasons).color(tokens.text_muted).size(11.5));
            }
            return contents::show(ui, candidate, tree, wizard, lang);
        }
        details.push_str(&format!(
            " · {}",
            counted_raw(lang, 1 + tree.subfolders, i18n::NounKind::Folder)
        ));
    }
    if let Some(n) = candidate.file_count {
        details.push_str(&format!(
            " · {}",
            counted_raw(lang, n, i18n::NounKind::File)
        ));
    }
    if candidate.size_bytes.is_some() {
        details.push_str(&format!(" · {}", format_size(candidate.size_bytes)));
    } else if candidate.path.is_some() && !candidate.manual_only {
        details.push_str(i18n::raw_t(lang, TextKey::WizardLeftoversSizeNotMeasured));
    }
    ui.label(
        RichText::new(i18n::display_text(lang, &details))
            .size(11.5)
            .color(tokens.text_muted),
    );
    if !reasons.is_empty() {
        ui.add(egui::Label::new(RichText::new(reasons).size(12.0).color(tokens.text)).wrap());
    }
    None
}

fn item_count(n: usize, lang: UiLanguage) -> String {
    i18n::fill(
        lang,
        TextKey::WizardLeftoversItem,
        &[("n", &n.to_string()), ("0", if n == 1 { "" } else { "s" })],
    )
}

fn item_count_raw(n: usize, lang: UiLanguage) -> String {
    i18n::fill_raw(
        lang,
        TextKey::WizardLeftoversItem,
        &[("n", &n.to_string()), ("0", if n == 1 { "" } else { "s" })],
    )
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
    lang: UiLanguage,
) {
    let action = wizard.manual_action(&candidate.id);
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        status_text(ui, &action, tokens, lang);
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
                        .add_enabled_ui(enabled, |ui| {
                            secondary_button(ui, i18n::t(lang, TextKey::WizardLeftoversDisableTask))
                        })
                        .inner;
                    let response = if scope.is_none() {
                        if enabled {
                            response.on_hover_text(i18n::t(
                                lang,
                                TextKey::WizardLeftoversTheTaskSScopeCouldNotBe,
                            ))
                        } else {
                            response.on_disabled_hover_text(i18n::t(
                                lang,
                                TextKey::WizardLeftoversTheTaskSScopeCouldNotBe,
                            ))
                        }
                    } else if blocked {
                        response.on_disabled_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversRestartRBUAsAdministratorToDisableA,
                        ))
                    } else {
                        response.on_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversDisableThisTaskWithoutDeletingIt,
                        ))
                    };
                    if response.clicked() {
                        pending.push((candidate.id.clone(), ManualRequest::DisableTask));
                    }
                }
                rbu_core::JunkKind::Service => {
                    if ghost_button(ui, i18n::t(lang, TextKey::WizardLeftoversOpenServices))
                        .on_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversOpenTheWindowsServicesConsole,
                        ))
                        .clicked()
                    {
                        pending.push((candidate.id.clone(), ManualRequest::OpenServices));
                    }
                    let has_key = candidate.registry_key.is_some();
                    let response = ui
                        .add_enabled_ui(has_key, |ui| {
                            secondary_button(ui, i18n::t(lang, TextKey::CommonOpenInRegedit))
                        })
                        .inner;
                    let response = if has_key {
                        response.on_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversJumpToThisServiceSRegistryKey,
                        ))
                    } else {
                        response.on_disabled_hover_text(i18n::t(
                            lang,
                            TextKey::WizardLeftoversThisCandidateHasNoRegistryKey,
                        ))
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
fn status_text(
    ui: &mut Ui,
    action: &crate::state::wizard::ManualAction,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    use crate::state::wizard::ManualAction;
    let (text, color) = match action {
        ManualAction::Idle => return,
        ManualAction::Busy => (
            i18n::t(lang, TextKey::WizardLeftoversDisabling),
            tokens.text_muted,
        ),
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
    lang: UiLanguage,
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
                    Err(i18n::t(
                        lang,
                        TextKey::WizardLeftoversTheTaskDefinitionFileIsUnavailable,
                    )
                    .to_owned()),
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
                    Err(i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).to_owned()),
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
                    wizard.error = Some(
                        i18n::t(lang, TextKey::WizardLeftoversThisCandidateHasNoRegistryKey)
                            .to_owned(),
                    );
                }
            }
        }
        ManualRequest::OpenServices => {
            if commands.send(GuiCommand::OpenServices).is_err() {
                wizard.error =
                    Some(i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{disable_task_blocked, show, warning_headline, warning_summary};
    use crate::i18n::UiLanguage;
    use crate::state::settings::ThemeSetting;
    use crate::state::wizard::{sample_candidate, WizardState};
    use crate::test_support::{clipped_text, paint, texts, THEMES};
    use crate::worker::GuiCommand;
    use egui::{Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
    use rbu_core::{ConfidenceLevel, JunkKind, StartupScope};
    use std::sync::mpsc;

    const VIEW: Vec2 = Vec2::new(1100.0, 900.0);

    fn context() -> Context {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        let _ = crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        let active = ctx.theme();
        let mut style = (*ctx.style_of(active)).clone();
        style.animation_time = 0.0;
        ctx.set_style_of(active, style);
        ctx
    }

    fn frame(
        ctx: &Context,
        wizard: &mut WizardState,
        commands: &mpsc::Sender<GuiCommand>,
        events: Vec<Event>,
    ) -> FullOutput {
        frame_with_elevation(ctx, wizard, commands, events, false)
    }

    fn frame_with_elevation(
        ctx: &Context,
        wizard: &mut WizardState,
        commands: &mpsc::Sender<GuiCommand>,
        events: Vec<Event>,
        elevated: bool,
    ) -> FullOutput {
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, VIEW)),
                events,
                ..Default::default()
            },
            |ui| {
                if !wizard.leftover_scanning && !wizard.leftovers.is_empty() {
                    super::toolbar(ui, wizard, UiLanguage::En);
                }
                show(ui, wizard, commands, elevated, UiLanguage::En);
                super::actions(ui, wizard, commands, elevated, UiLanguage::En);
            },
        )
    }

    fn render(
        ctx: &Context,
        wizard: &mut WizardState,
        commands: &mpsc::Sender<GuiCommand>,
    ) -> FullOutput {
        let _ = frame(ctx, wizard, commands, Vec::new());
        frame(ctx, wizard, commands, Vec::new())
    }

    fn render_with_elevation(
        ctx: &Context,
        wizard: &mut WizardState,
        commands: &mpsc::Sender<GuiCommand>,
        elevated: bool,
    ) -> FullOutput {
        let _ = frame_with_elevation(ctx, wizard, commands, Vec::new(), elevated);
        frame_with_elevation(ctx, wizard, commands, Vec::new(), elevated)
    }

    fn pointer_button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(
        ctx: &Context,
        wizard: &mut WizardState,
        commands: &mpsc::Sender<GuiCommand>,
        pos: Pos2,
    ) -> FullOutput {
        click_with_elevation(ctx, wizard, commands, pos, false)
    }

    fn click_with_elevation(
        ctx: &Context,
        wizard: &mut WizardState,
        commands: &mpsc::Sender<GuiCommand>,
        pos: Pos2,
        elevated: bool,
    ) -> FullOutput {
        let _ = frame_with_elevation(
            ctx,
            wizard,
            commands,
            vec![Event::PointerMoved(pos)],
            elevated,
        );
        let _ = frame_with_elevation(
            ctx,
            wizard,
            commands,
            vec![pointer_button(pos, true)],
            elevated,
        );
        frame_with_elevation(
            ctx,
            wizard,
            commands,
            vec![pointer_button(pos, false)],
            elevated,
        )
    }

    fn text_center(shapes: &[egui::epaint::ClippedShape], label: &str) -> Pos2 {
        texts(shapes)
            .into_iter()
            .find(|(text, _)| text == label)
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| panic!("missing painted text {label:?}"))
    }

    fn checkbox_center(shapes: &[egui::epaint::ClippedShape], display: &str) -> Pos2 {
        let label_rect = texts(shapes)
            .into_iter()
            .find(|(text, _)| text == display)
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| panic!("missing candidate row {display:?}"));
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.width() - 16.0).abs() < 0.01
                        && (rect.rect.height() - 16.0).abs() < 0.01 =>
                {
                    Some(rect.rect.center())
                }
                _ => None,
            })
            .min_by(|a, b| {
                (a.y - label_rect.center().y)
                    .abs()
                    .total_cmp(&(b.y - label_rect.center().y).abs())
            })
            .expect("candidate checkbox")
    }

    fn path_candidate(
        id: &str,
        display: &str,
        confidence: ConfidenceLevel,
        hard_blocked: bool,
    ) -> rbu_core::JunkCandidate {
        let mut candidate = sample_candidate(
            id,
            JunkKind::InstallDirectory,
            confidence,
            false,
            UiLanguage::En,
        );
        candidate.display = display.into();
        candidate.hard_blocked = hard_blocked;
        candidate.selected_by_default = confidence != ConfidenceLevel::Bad;
        candidate.reasons = vec![if hard_blocked {
            "registry key is inside protected subtree software\\microsoft".into()
        } else {
            "Found 1 DLL. Another copy may still need these files.".into()
        }];
        candidate
    }

    fn leftover_wizard(candidates: Vec<rbu_core::JunkCandidate>) -> WizardState {
        let mut wizard = WizardState::default();
        wizard.on_leftovers(candidates, Vec::new());
        wizard
    }

    #[test]
    fn disable_task_gate_blocks_non_user_scopes_when_unelevated() {
        assert!(disable_task_blocked(None, false));
        assert!(disable_task_blocked(Some(StartupScope::Machine), false));
        assert!(!disable_task_blocked(Some(StartupScope::User), false));
        assert!(!disable_task_blocked(None, true));
        assert!(!disable_task_blocked(Some(StartupScope::Machine), true));
        assert!(!disable_task_blocked(Some(StartupScope::User), true));
    }

    #[test]
    fn leftover_scan_warnings_collapse_and_expand_with_scoped_details() {
        use rbu_core::{JunkFailure, ScanWarningReason};
        let machine_failures = vec![
            JunkFailure::warning(
                "Machine",
                "Task Scheduler",
                ScanWarningReason::RequiresAdministrator,
                "Access is denied.",
            ),
            JunkFailure::warning(
                "Machine",
                "HKLM Run",
                ScanWarningReason::AccessDenied,
                "Access is denied.",
            ),
        ];
        assert_eq!(
            warning_summary(&machine_failures, UiLanguage::En),
            "Some machine-wide locations require administrator privileges to scan"
        );
        assert_eq!(
            warning_summary(
                &[JunkFailure::warning(
                    "Files",
                    "C:\\Example",
                    ScanWarningReason::IoError,
                    "disk error",
                )],
                UiLanguage::En
            ),
            "Some leftover locations could not be scanned."
        );

        let mut wizard = WizardState::default();
        wizard.on_leftovers(
            vec![sample_candidate(
                "kept",
                JunkKind::InstallDirectory,
                ConfidenceLevel::Good,
                false,
                UiLanguage::En,
            )],
            machine_failures,
        );
        let ctx = context();
        let (commands, _received) = mpsc::channel();
        let collapsed = render(&ctx, &mut wizard, &commands);
        let labels = texts(&collapsed.shapes);
        assert!(labels.iter().any(|(text, _)| {
            text == "Some machine-wide locations require administrator privileges to scan"
        }));
        assert!(labels.iter().any(|(text, _)| text == "Details (2)"));
        assert!(!labels
            .iter()
            .any(|(text, _)| text == "Task Scheduler (Machine) — requires administrator"));

        let details = text_center(&collapsed.shapes, "Details (2)");
        let _ = click(&ctx, &mut wizard, &commands, details);
        let expanded = render(&ctx, &mut wizard, &commands);
        let labels = texts(&expanded.shapes);
        assert!(labels
            .iter()
            .any(|(text, _)| text == "Task Scheduler (Machine) — requires administrator"));
        assert!(labels
            .iter()
            .any(|(text, _)| text == "HKLM Run (Machine) — access denied"));
        assert!(labels.iter().any(|(text, _)| text == "Access is denied."));

        let unscoped = rbu_core::JunkFailure {
            label: "Registry".into(),
            message: "Access is denied.".into(),
            scope: None,
            reason: Some(ScanWarningReason::AccessDenied),
        };
        assert_eq!(
            warning_headline(&unscoped, UiLanguage::En),
            "Registry — access denied"
        );
    }

    #[test]
    fn finder_only_requests_a_search_and_direct_review_needs_no_unlock() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let mut wizard = WizardState::default();
        wizard.open_finder();
        wizard.finder_name = Some("Editor".into());
        let output = render(&ctx, &mut wizard, &commands);
        let button = text_center(&output.shapes, "Find leftovers");
        let _ = click(&ctx, &mut wizard, &commands, button);
        assert!(matches!(
            received.try_recv(),
            Ok(GuiCommand::FindLeftovers { name, .. }) if name == "Editor"
        ));
        let mut c = sample_candidate(
            "local",
            JunkKind::AppDataDirectory,
            ConfidenceLevel::Questionable,
            false,
            UiLanguage::En,
        );
        c.path = Some(r"C:\Local\Editor".into());
        c.requires_review = true;
        c.reasons = vec!["Includes 18 DLLs.".into()];
        wizard.on_leftovers(vec![c], vec![]);
        wizard.select_safe_leftovers();
        assert!(wizard.leftover_selected.is_empty());
        let output = render(&ctx, &mut wizard, &commands);
        assert!(!texts(&output.shapes)
            .iter()
            .any(|(s, _)| s.contains("Unlock risky")));
        let checkbox = checkbox_center(&output.shapes, r"C:\Local\Editor");
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert_eq!(wizard.cleanup_candidates(true).len(), 1);
        assert!(!wizard.leftover_risky_unlocked);
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn same_named_data_folders_show_separate_paths_and_totals_without_selecting() {
        use rbu_core::safety::{FolderPreview, PreviewEntry};
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let local = r"C:\Users\Example\AppData\Local\editor";
        let roaming = r"C:\Users\Example\AppData\Roaming\Editor";
        let mut items = Vec::new();
        for (path, level, files, subfolders, bytes) in [
            (roaming, ConfidenceLevel::Good, 8, 10, 39739),
            (local, ConfidenceLevel::Bad, 106, 18, 84058988),
        ] {
            let mut c = sample_candidate(
                path,
                JunkKind::AppDataDirectory,
                level,
                false,
                UiLanguage::En,
            );
            c.requires_review = true;
            c.display = "Editor".into();
            c.path = Some(path.into());
            c.size_bytes = Some(bytes);
            c.file_count = Some(files);
            c.reasons = vec!["Folder name matches the app.".into()];
            if path == local {
                c.reasons
                    .push("Found 18 DLLs outside the install folder.".into());
            }
            c.contents = Some(
                FolderPreview {
                    subfolders,
                    entries: vec![PreviewEntry {
                        modified: None,
                        depth: 0,
                        name: "example.txt".into(),
                        bytes: Some(16),
                    }],
                }
                .into(),
            );
            items.push(c);
        }
        let mut nested = items[0].clone();
        nested.path = Some(std::path::Path::new(roaming).join("nested"));
        items.push(nested);
        assert!(super::folder_summary(&items, UiLanguage::En)
            .unwrap()
            .contains("144 items"));
        items.pop();
        let mut wizard = leftover_wizard(items);
        wizard.select_safe_leftovers();
        assert!(wizard.leftover_selected.is_empty());
        let output = render(&ctx, &mut wizard, &commands);
        let painted = texts(&output.shapes);
        for label in [
            local,
            roaming,
            "144 items",
            "30 folders",
            "114 files",
            "80.2 MB",
            "18 DLLs",
            "38.8 KB",
            "Extra review",
            "Review app data",
        ] {
            assert!(
                painted.iter().any(|(s, _)| s.contains(label)),
                "missing {label}"
            );
        }
        assert!(texts(&output.shapes)
            .iter()
            .any(|(s, _)| s.contains("example.txt")));
        assert!(wizard.leftover_selected.is_empty());
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn browsing_folder_rows_keeps_sizes_aligned_and_selection_unchanged() {
        use rbu_core::safety::{FolderPreview, PreviewEntry};
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let mut c = path_candidate("app", "App", ConfidenceLevel::Good, false);
        c.file_count = Some(2);
        c.size_bytes = Some(1041);
        c.contents = Some(
            FolderPreview {
                subfolders: 1,
                entries: vec![
                    PreviewEntry {
                        modified: None,
                        depth: 0,
                        name: "plugins".into(),
                        bytes: None,
                    },
                    PreviewEntry {
                        modified: None,
                        depth: 1,
                        name: "example.dll".into(),
                        bytes: Some(1024),
                    },
                    PreviewEntry {
                        modified: None,
                        depth: 0,
                        name: "long_name".repeat(40),
                        bytes: Some(17),
                    },
                ],
            }
            .into(),
        );
        let mut wizard = leftover_wizard(vec![c]);
        wizard.leftover_selected.clear();
        let output = render(&ctx, &mut wizard, &commands);
        let painted = texts(&output.shapes);
        assert!(painted.iter().any(|(s, _)| s == "example.dll"));
        let folder = text_center(&output.shapes, "plugins");
        let right = |name: &str| painted.iter().find(|(s, _)| s == name).unwrap().1.right();
        assert!((right("1.0 KB") - right("17 B")).abs() < 1.);
        click(
            &ctx,
            &mut wizard,
            &commands,
            egui::pos2(right("1.0 KB") - 8., folder.y),
        );
        for (key, expected) in [
            (None, false),
            (Some(egui::Key::ArrowLeft), false),
            (Some(egui::Key::ArrowRight), true),
            (Some(egui::Key::ArrowLeft), false),
            (Some(egui::Key::Space), true),
        ] {
            let events = key
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into_iter()
                .collect();
            frame(&ctx, &mut wizard, &commands, events);
            let output = render(&ctx, &mut wizard, &commands);
            assert_eq!(
                texts(&output.shapes)
                    .iter()
                    .any(|(s, _)| s == "example.dll"),
                expected,
                "after {key:?}"
            );
            assert!(wizard.leftover_selected.is_empty());
            assert!(received.try_recv().is_err());
        }
    }

    #[test]
    fn nested_checkboxes_control_the_clean_command_independently_of_expansion() {
        use rbu_core::{
            junk::Mark,
            safety::{FolderPreview, PreviewEntry},
        };
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let mut c = path_candidate("app", "App", ConfidenceLevel::Good, false);
        c.path = Some(r"C:\Example\App".into());
        c.file_count = Some(3);
        c.size_bytes = Some(60);
        c.contents = Some(
            FolderPreview {
                subfolders: 1,
                entries: [
                    (0, "profile", None),
                    (1, "keep.txt", Some(10)),
                    (1, "cache.db", Some(20)),
                    (0, "old.txt", Some(30)),
                ]
                .into_iter()
                .map(|(depth, name, bytes)| PreviewEntry {
                    depth,
                    name: name.into(),
                    bytes,
                    modified: None,
                })
                .collect(),
            }
            .into(),
        );
        let mut w = leftover_wizard(vec![c.clone()]);
        w.clear_leftovers();
        let press = |w: &mut WizardState, name: &str, check: bool| {
            let output = render(&ctx, w, &commands);
            let pos = if check {
                checkbox_center(&output.shapes, name)
            } else {
                text_center(&output.shapes, name)
            };
            click(&ctx, w, &commands, pos);
        };
        press(&mut w, "profile", true);
        assert_eq!(w.selection_totals(), (3, 5, Some(30)));
        press(&mut w, "Select all", false);
        assert_eq!(w.selection_totals(), (5, 5, Some(60)));
        press(&mut w, "keep.txt", true);
        assert_eq!(w.selection_totals(), (2, 5, Some(50)));
        assert_eq!(w.partial["app"].mark(0), Mark::Mixed);
        press(&mut w, "Collapse all", false);
        assert!(!texts(&render(&ctx, &mut w, &commands).shapes)
            .iter()
            .any(|(s, _)| s == "keep.txt"));
        press(&mut w, "Expand all", false);
        press(&mut w, "profile", false);
        press(&mut w, "old.txt", true);
        assert_eq!(w.selection_totals(), (1, 5, Some(20)));
        // Even a previously enabled reboot fallback must respect exclusions.
        w.leftover_delete_on_reboot = true;
        let output = render_with_elevation(&ctx, &mut w, &commands, true);
        let clean = text_center(&output.shapes, "Clean 1 item");
        let _ = click_with_elevation(&ctx, &mut w, &commands, clean, true);
        let GuiCommand::Cleanup {
            choices,
            delete_on_reboot: false,
            ..
        } = received.try_recv().unwrap()
        else {
            panic!("expected cleanup")
        };
        assert_eq!(choices.len(), 1);
        let rbu_core::junk::CleanupChoice::Only(partial) = &choices["app"] else {
            panic!("must not clean the entire folder")
        };
        assert_eq!(partial.mark(1), Mark::None);
        assert_eq!(partial.mark(2), Mark::All);
        assert_eq!(partial.mark(3), Mark::None);
        press(&mut w, "Clear", false);
        assert_eq!(w.selection_totals(), (1, 5, Some(20)));
        w.open_finder();
        w.finder_searched = true;
        w.on_leftovers(vec![c], vec![]);
        let _ = text_center(&render(&ctx, &mut w, &commands).shapes, "keep.txt");
        assert!(w.partial.is_empty());
    }

    #[test]
    fn rescan_reuses_the_uninstall_and_resets_previous_selections() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let c = path_candidate("app", "App", ConfidenceLevel::Good, false);
        let mut w = leftover_wizard(vec![c.clone()]);
        w.select_all_leftovers();
        w.set_trees_open(false);
        let out = render(&ctx, &mut w, &commands);
        click(
            &ctx,
            &mut w,
            &commands,
            text_center(&out.shapes, "Scan again"),
        );
        assert!(matches!(
            received.try_recv(),
            Ok(GuiCommand::RescanLeftovers)
        ));
        assert!(w.leftover_scanning && w.leftover_selected.is_empty());
        w.on_leftovers(vec![c], vec![]);
        assert!(w.trees_open && w.leftover_selected.is_empty());
        assert!(!w.leftover_scanning);
    }

    #[test]
    fn scrolling_either_review_keeps_the_toolbar_and_cleanup_actions_in_view() {
        use rbu_core::safety::{FolderPreview, PreviewEntry};
        for finder in [false, true] {
            let ctx = context();
            let (commands, rx) = mpsc::channel();
            let mut candidate = path_candidate("app", "Example", ConfidenceLevel::Good, false);
            candidate.file_count = Some(150);
            candidate.contents = Some(
                FolderPreview {
                    subfolders: 0,
                    entries: (0..150)
                        .map(|i| PreviewEntry {
                            depth: 0,
                            name: format!("session-{i}.log"),
                            bytes: Some(12),
                            modified: None,
                        })
                        .collect(),
                }
                .into(),
            );
            let mut w = WizardState::default();
            if finder {
                w.open_finder();
                w.finder_name = Some("Example".into());
                w.finder_searched = true;
            }
            w.on_leftovers(vec![candidate], vec![]);
            w.select_all_leftovers();
            let mut draw = |events| {
                ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 620.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        super::super::show(
                            ui,
                            &mut w,
                            &commands,
                            true,
                            &Default::default(),
                            UiLanguage::En,
                        );
                    },
                )
            };
            draw(vec![]);
            let before = draw(vec![]);
            let first = text_center(&before.shapes, "session-0.log");
            let mut after = draw(vec![]);
            for _ in 0..8 {
                after = draw(vec![
                    Event::PointerMoved(first),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -150.),
                        phase: egui::TouchPhase::Move,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            let labels = texts(&after.shapes);
            assert!(!labels.iter().any(|(s, _)| s == "session-0.log"));
            assert!(labels.iter().any(|(s, _)| s.starts_with("session-")));
            for button in ["Select all", "Clear", "Collapse all", "Clean 151 items"] {
                let top = text_center(&before.shapes, button);
                let scrolled = text_center(&after.shapes, button);
                assert!(
                    (top.y - scrolled.y).abs() < 1. && (0.0..620.0).contains(&scrolled.y),
                    "{button}: {top:?} -> {scrolled:?}"
                );
            }
            let clear = text_center(&after.shapes, "Clear");
            draw(vec![
                Event::PointerMoved(clear),
                pointer_button(clear, true),
            ]);
            draw(vec![pointer_button(clear, false)]);
            assert!(w.leftover_selected.is_empty());
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn large_previews_paint_only_visible_files() {
        use rbu_core::safety::{FolderPreview, PreviewEntry};
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let mut c = path_candidate("app", "App", ConfidenceLevel::Good, false);
        c.file_count = Some(10_000);
        c.contents = Some(
            FolderPreview {
                subfolders: 0,
                entries: (0..10_000)
                    .map(|i| PreviewEntry {
                        modified: None,
                        depth: 0,
                        name: format!("file-{i}.dll"),
                        bytes: Some(3),
                    })
                    .collect(),
            }
            .into(),
        );
        let mut wizard = leftover_wizard(vec![c]);
        let output = render(&ctx, &mut wizard, &commands);
        let painted = texts(&output.shapes);
        let files = painted
            .iter()
            .filter(|(s, _)| s.starts_with("file-"))
            .count();
        assert!((1..40).contains(&files), "painted {files} file rows");
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn select_all_and_clear_work_in_the_finder_without_starting_cleanup() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let mut wizard = WizardState::default();
        wizard.open_finder();
        wizard.finder_name = Some("Editor".into());
        wizard.finder_searched = true;
        let mut local = sample_candidate(
            "local",
            JunkKind::AppDataDirectory,
            ConfidenceLevel::Questionable,
            false,
            UiLanguage::En,
        );
        local.requires_review = true;
        local.path = Some(r"C:\Local\Editor".into());
        let mut roaming = local.clone();
        roaming.id = "roaming".into();
        roaming.confidence = ConfidenceLevel::Good;
        roaming.path = Some(r"C:\Roaming\Editor".into());
        wizard.on_leftovers(vec![local, roaming], vec![]);
        assert!(wizard.leftover_selected.is_empty());
        for (button, count) in [("Select all", 2), ("Clear", 0), ("Select all", 2)] {
            let output = render(&ctx, &mut wizard, &commands);
            let pos = text_center(&output.shapes, button);
            let _ = click(&ctx, &mut wizard, &commands, pos);
            assert_eq!(wizard.cleanup_candidates(true).len(), count);
            assert!(!wizard.cleanup_pending);
            assert!(received.try_recv().is_err());
        }
        let output = render(&ctx, &mut wizard, &commands);
        let _ = text_center(&output.shapes, "Clean 2 items");
        let checkbox = checkbox_center(&output.shapes, r"C:\Local\Editor");
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert_eq!(wizard.cleanup_candidates(true).len(), 1);
        assert!(wizard.leftover_selected.contains("roaming"));
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn select_all_respects_locks_blocks_manual_items_and_registry_options() {
        let mut wizard = leftover_wizard(vec![
            path_candidate("ok", "Example", ConfidenceLevel::Good, false),
            path_candidate("risky", "Driver", ConfidenceLevel::Bad, false),
            path_candidate("blocked", "System", ConfidenceLevel::Bad, true),
            sample_candidate(
                "manual",
                JunkKind::Service,
                ConfidenceLevel::Good,
                true,
                UiLanguage::En,
            ),
            sample_candidate(
                "reg",
                JunkKind::AppRegistryKey,
                ConfidenceLevel::Good,
                false,
                UiLanguage::En,
            ),
        ]);
        wizard.options.backup_registry = false;
        wizard.select_all_leftovers();
        assert_eq!(wizard.leftover_selected, ["ok".to_owned()].into());
        assert!(!wizard.leftover_risky_unlocked);
        let ctx = context();
        let (commands, _received) = mpsc::channel();
        let output = render(&ctx, &mut wizard, &commands);
        let _ = text_center(&output.shapes, "1 of 1 selected · 4 unavailable");
        wizard.set_leftover_risky_unlocked(true);
        wizard.select_all_leftovers();
        let output = render(&ctx, &mut wizard, &commands);
        let _ = text_center(&output.shapes, "2 of 2 selected · 3 unavailable");
        assert_eq!(
            wizard.leftover_selected,
            ["ok".to_owned(), "risky".to_owned()].into()
        );
        wizard.set_leftover_risky_unlocked(false);
        assert_eq!(wizard.leftover_selected, ["ok".to_owned()].into());
        wizard.options.backup_registry = true;
        wizard.select_all_leftovers();
        assert_eq!(
            wizard.leftover_selected,
            ["ok".to_owned(), "reg".to_owned()].into()
        );
    }

    #[test]
    fn select_likely_excludes_uncertain_matches_even_when_unlocked() {
        let mut wizard = leftover_wizard(vec![
            path_candidate("uncertain", "Check", ConfidenceLevel::Questionable, false),
            path_candidate("likely", "Likely", ConfidenceLevel::Good, false),
        ]);
        assert!(!wizard.leftover_selected.contains("uncertain"));
        wizard.set_leftover_risky_unlocked(true);
        wizard.select_safe_leftovers();
        assert!(wizard.leftover_selected.contains("likely"));
        assert!(!wizard.leftover_selected.contains("uncertain"));
    }

    #[test]
    fn clicking_a_candidate_checkbox_selects_it_and_enables_clean() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let display = r"C:\Program Files\Good";
        let mut wizard = leftover_wizard(vec![path_candidate(
            "junk:good",
            display,
            ConfidenceLevel::Good,
            false,
        )]);
        wizard.clear_leftovers();

        let output = render(&ctx, &mut wizard, &commands);
        assert!(wizard.leftover_selected.is_empty());
        let checkbox = checkbox_center(&output.shapes, display);
        let _ = click(&ctx, &mut wizard, &commands, checkbox);

        assert!(wizard.leftover_selected.contains("junk:good"));
        let output = render(&ctx, &mut wizard, &commands);
        let clean_label = "Clean 1 item";
        let _ = text_center(&output.shapes, clean_label);

        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert!(wizard.leftover_selected.is_empty());
        let output = render(&ctx, &mut wizard, &commands);
        assert!(texts(&output.shapes)
            .iter()
            .any(|(text, _)| text == "Clean 0 items"));
        let checkbox = checkbox_center(&output.shapes, display);
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert!(wizard.leftover_selected.contains("junk:good"));
        let output = render(&ctx, &mut wizard, &commands);
        let clean = text_center(&output.shapes, clean_label);
        let _ = click(&ctx, &mut wizard, &commands, clean);

        match received
            .try_recv()
            .expect("Clean must send a cleanup command")
        {
            GuiCommand::Cleanup {
                choices,
                allow_risky,
                ..
            } => {
                assert_eq!(choices.into_keys().collect::<Vec<_>>(), vec!["junk:good"]);
                assert!(!allow_risky);
            }
            _ => panic!("unexpected command"),
        }
    }

    #[test]
    fn risky_backup_has_a_working_unlock_but_stays_out_of_bulk_selection() {
        let ctx = context();
        let (commands, _rx) = mpsc::channel();
        let display = r"C:\Local\.Example.backups";
        let mut item = path_candidate("backup", display, ConfidenceLevel::Bad, false);
        item.kind = rbu_core::JunkKind::AppDataDirectory;
        item.path = Some(display.into());
        item.requires_review = true;
        let mut wizard = leftover_wizard(vec![item]);
        let output = render(&ctx, &mut wizard, &commands);
        let unlock = text_center(&output.shapes, "Unlock risky items");
        let _ = click(&ctx, &mut wizard, &commands, unlock);
        assert!(wizard.leftover_risky_unlocked);
        wizard.select_all_leftovers();
        assert!(wizard.leftover_selected.is_empty());
        let output = render(&ctx, &mut wizard, &commands);
        let checkbox = checkbox_center(&output.shapes, display);
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert!(wizard.leftover_selected.contains("backup"));
    }

    #[test]
    fn bad_non_system_candidates_unlock_and_select_after_confirmation() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let display = r"C:\Program Files\Risky";
        let mut wizard = leftover_wizard(vec![path_candidate(
            "junk:risky",
            display,
            ConfidenceLevel::Bad,
            false,
        )]);

        let output = render(&ctx, &mut wizard, &commands);
        let checkbox = checkbox_center(&output.shapes, display);
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert!(
            wizard.leftover_selected.is_empty(),
            "a locked risky item must not be selectable"
        );

        let output = render(&ctx, &mut wizard, &commands);
        let unlock = text_center(&output.shapes, "Unlock risky items");
        let _ = click(&ctx, &mut wizard, &commands, unlock);
        assert!(wizard.leftover_risky_unlocked);
        let output = render(&ctx, &mut wizard, &commands);
        assert!(
            texts(&output.shapes)
                .iter()
                .any(|(text, _)| text.contains("Risky items are unlocked")),
            "unlocking must paint the danger confirmation note"
        );
        assert!(texts(&output.shapes)
            .iter()
            .any(|(text, _)| text == "Lock risky items"));

        let checkbox = checkbox_center(&output.shapes, display);
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert!(wizard.leftover_selected.contains("junk:risky"));
        let output = render(&ctx, &mut wizard, &commands);
        let clean_label = "Clean 1 item";
        let clean = text_center(&output.shapes, clean_label);
        let _ = click(&ctx, &mut wizard, &commands, clean);

        match received
            .try_recv()
            .expect("unlocked risky item must be cleanable")
        {
            GuiCommand::Cleanup {
                choices,
                allow_risky,
                ..
            } => {
                assert_eq!(choices.into_keys().collect::<Vec<_>>(), vec!["junk:risky"]);
                assert!(allow_risky);
            }
            _ => panic!("unexpected command"),
        }
    }

    #[test]
    fn hard_blocked_system_candidate_stays_unselectable_with_visible_reason() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let display = r"C:\Windows\System32";
        let mut wizard = leftover_wizard(vec![path_candidate(
            "junk:blocked",
            display,
            ConfidenceLevel::Bad,
            true,
        )]);

        let output = render(&ctx, &mut wizard, &commands);
        assert!(
            texts(&output.shapes)
                .iter()
                .any(|(text, _)| text.contains("inside protected subtree")),
            "hard-blocked row must paint its inline reason"
        );
        assert!(
            texts(&output.shapes)
                .iter()
                .any(|(text, _)| text.contains("All remaining candidates are blocked")),
            "the footer must explain why Clean is disabled"
        );
        let checkbox = checkbox_center(&output.shapes, display);
        let _ = click(&ctx, &mut wizard, &commands, checkbox);
        assert!(wizard.leftover_selected.is_empty());
        assert!(wizard.cleanup_candidates(true).is_empty());
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn unlocking_risky_items_never_enables_hard_blocked_candidates() {
        let ctx = context();
        let (commands, _received) = mpsc::channel();
        let risky_display = r"C:\Program Files\Risky";
        let blocked_display = r"C:\Windows\System32";
        let mut wizard = leftover_wizard(vec![
            path_candidate("junk:risky", risky_display, ConfidenceLevel::Bad, false),
            path_candidate("junk:blocked", blocked_display, ConfidenceLevel::Bad, true),
        ]);

        let output = render(&ctx, &mut wizard, &commands);
        let unlock = text_center(&output.shapes, "Unlock risky items");
        let _ = click(&ctx, &mut wizard, &commands, unlock);
        assert!(wizard.leftover_risky_unlocked);

        let output = render(&ctx, &mut wizard, &commands);
        let blocked = checkbox_center(&output.shapes, blocked_display);
        let _ = click(&ctx, &mut wizard, &commands, blocked);
        assert!(
            !wizard.leftover_selected.contains("junk:blocked"),
            "a hard-blocked item must stay unselectable after unlocking risky items"
        );
        let risky = checkbox_center(&output.shapes, risky_display);
        let _ = click(&ctx, &mut wizard, &commands, risky);
        assert!(wizard.leftover_selected.contains("junk:risky"));
    }

    #[test]
    fn elevated_delete_on_reboot_checkbox_toggles_and_requests_fallback() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let display = r"C:\Program Files\Good";
        let mut wizard = leftover_wizard(vec![path_candidate(
            "junk:good",
            display,
            ConfidenceLevel::Good,
            false,
        )]);
        let label = "Schedule locked items for deletion on reboot";

        let output = render_with_elevation(&ctx, &mut wizard, &commands, true);
        let reboot_checkbox = checkbox_center(&output.shapes, label);
        assert!(!wizard.leftover_delete_on_reboot);
        let _ = click_with_elevation(&ctx, &mut wizard, &commands, reboot_checkbox, true);
        assert!(wizard.leftover_delete_on_reboot);

        let output = render_with_elevation(&ctx, &mut wizard, &commands, true);
        let clean = text_center(&output.shapes, "Clean 1 item");
        let _ = click_with_elevation(&ctx, &mut wizard, &commands, clean, true);

        match received
            .try_recv()
            .expect("Clean must send a cleanup command")
        {
            GuiCommand::Cleanup {
                delete_on_reboot, ..
            } => assert!(delete_on_reboot),
            _ => panic!("unexpected command"),
        }
    }

    #[test]
    fn elevated_leftover_review_explains_administrator_recovery_store_before_cleaning() {
        let ctx = context();
        let (commands, _received) = mpsc::channel();
        let mut wizard = leftover_wizard(vec![path_candidate(
            "junk:good",
            r"C:\Program Files\Good",
            ConfidenceLevel::Good,
            false,
        )]);
        let painted = |output: &FullOutput| {
            texts(&output.shapes)
                .into_iter()
                .map(|(text, _)| text)
                .collect::<Vec<_>>()
                .join("\n")
        };

        let elevated = render_with_elevation(&ctx, &mut wizard, &commands, true);
        let text = painted(&elevated);
        assert!(
            text.contains("Running as administrator")
                && text.contains("%ProgramData%\\RBU-Recovery-v1\\<SID>")
                && text.contains("same Windows account"),
            "elevated leftover review must explain recovery mode: {text}"
        );

        let unelevated = render_with_elevation(&ctx, &mut wizard, &commands, false);
        assert!(
            !painted(&unelevated).contains("administrator-only recovery store"),
            "the elevated notice must not appear in a normal session"
        );
    }

    #[test]
    fn unelevated_delete_on_reboot_checkbox_is_disabled_and_stays_off() {
        let ctx = context();
        let (commands, received) = mpsc::channel();
        let display = r"C:\Program Files\Good";
        let mut wizard = leftover_wizard(vec![path_candidate(
            "junk:good",
            display,
            ConfidenceLevel::Good,
            false,
        )]);
        let label = "Schedule locked items for deletion on reboot";

        let output = render_with_elevation(&ctx, &mut wizard, &commands, false);
        let reboot_checkbox = checkbox_center(&output.shapes, label);
        let _ = click_with_elevation(&ctx, &mut wizard, &commands, reboot_checkbox, false);
        assert!(
            !wizard.leftover_delete_on_reboot,
            "a non-elevated run must never enable the reboot fallback"
        );

        let output = render_with_elevation(&ctx, &mut wizard, &commands, false);
        let clean = text_center(&output.shapes, "Clean 1 item");
        let _ = click_with_elevation(&ctx, &mut wizard, &commands, clean, false);

        match received
            .try_recv()
            .expect("Clean must send a cleanup command")
        {
            GuiCommand::Cleanup {
                delete_on_reboot, ..
            } => assert!(!delete_on_reboot),
            _ => panic!("unexpected command"),
        }
    }

    #[test]
    fn match_reason_is_visible_in_both_themes_and_narrow_layouts() {
        let reason = "Exact install directory of Contoso Studio 2026; reviewed before deleting.";
        for theme_setting in THEMES {
            for (width, height) in [(1280.0, 800.0), (960.0, 600.0)] {
                let mut candidate = path_candidate(
                    "junk:reason",
                    r"C:\Program Files\Contoso Studio 2026",
                    ConfidenceLevel::Good,
                    false,
                );
                candidate.match_reason = reason.into();
                let mut wizard = leftover_wizard(vec![candidate]);
                let (commands, _received) = mpsc::channel();
                let shapes = paint(width, height, theme_setting, |ui| {
                    show(ui, &mut wizard, &commands, false, UiLanguage::En);
                });
                let labels = texts(&shapes);
                assert!(
                    labels.iter().any(|(text, _)| text == reason),
                    "{theme_setting:?} at {width}x{height}: match_reason was not painted"
                );
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme_setting:?} at {width}x{height}: {:?}",
                    clipped_text(&shapes)
                );
            }
        }
    }

    /// The Clean command carries the run's quarantine preference; off keeps
    /// the legacy Recycle Bin disposal.
    #[test]
    fn clean_command_carries_the_quarantine_preference() {
        for quarantine_leftovers in [false, true] {
            let ctx = context();
            let (commands, received) = mpsc::channel();
            let c = path_candidate("app", "App", ConfidenceLevel::Good, false);
            let mut w = leftover_wizard(vec![c]);
            w.select_all_leftovers();
            w.options.quarantine_leftovers = quarantine_leftovers;
            let out = render(&ctx, &mut w, &commands);
            let clean = text_center(&out.shapes, "Clean 1 item");
            let _ = click(&ctx, &mut w, &commands, clean);
            let GuiCommand::Cleanup { quarantine, .. } = received.try_recv().unwrap() else {
                panic!("expected a cleanup command")
            };
            assert_eq!(quarantine, quarantine_leftovers);
        }
    }
}
