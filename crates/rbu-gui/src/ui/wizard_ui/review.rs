//! Review stage: the selected apps, their warnings, and the remove action.

use crate::i18n::{self, TextKey, UiLanguage};

use super::*;

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    elevated: bool,
    dead: &BTreeSet<String>,
    remove_dead: &mut Vec<String>,
    mut icons: Option<IconResources<'_>>,
    lang: UiLanguage,
) -> bool {
    let tokens = *theme::tokens(ui);
    let restart = elevation_notice(ui, wizard, elevated, lang);
    if wizard.is_force() {
        notice(
            ui,
            Tone::Danger,
            i18n::t(
                lang,
                TextKey::WizardReviewForceUninstallSkipsTheVendorUninstallerEntire,
            ),
        );
        ui.add_space(4.0);
        match &wizard.force_review {
            None => {
                ui.label(i18n::t(
                    lang,
                    TextKey::WizardReviewCheckingFolderContentsAndInstalledApps,
                ));
            }
            Some(Err(message)) => {
                notice(ui, Tone::Danger, message);
            }
            Some(Ok(_)) => {
                force_confirmation_checkbox(ui, &mut wizard.force_confirmed, lang);
            }
        }
        if wizard.force_review.is_some()
            && secondary_button(ui, i18n::t(lang, TextKey::WizardReviewCheckFoldersAgain)).clicked()
        {
            wizard.clear_force_review();
        }
        ui.add_space(6.0);
    }
    let dead_ids = wizard.dead_registry_queued_ids(dead);
    if !dead_ids.is_empty() {
        ui.add_space(6.0);
        notice(
            ui,
            Tone::Warning,
            i18n::t(
                lang,
                TextKey::WizardReviewSomeSelectedAppsHaveNoUninstallerExecutable,
            ),
        );
        if secondary_button(
            ui,
            i18n::t(lang, TextKey::WizardReviewRemoveDeadEntriesInstead),
        )
        .clicked()
        {
            remove_dead.extend(dead_ids);
            wizard.close();
        }
    }
    if !wizard.protected_skipped.is_empty() {
        ui.add_space(6.0);
        let names = wizard
            .protected_skipped
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = wizard.protected_skipped.len().saturating_sub(3);
        let suffix = if more > 0 {
            i18n::fill(
                lang,
                TextKey::WizardReviewAndMore,
                &[("more", &more.to_string())],
            )
        } else {
            String::new()
        };
        notice(
            ui,
            Tone::Neutral,
            &i18n::fill(
                lang,
                TextKey::WizardReviewSkippedProtectedAppSUnprotectAnApp,
                &[
                    ("0", &wizard.protected_skipped.len().to_string()),
                    ("names", &names),
                    ("suffix", &suffix),
                ],
            ),
        );
    }
    if !wizard.force_skipped.is_empty() {
        ui.add_space(6.0);
        let names = wizard
            .force_skipped
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = wizard.force_skipped.len().saturating_sub(3);
        let suffix = if more > 0 {
            i18n::fill(
                lang,
                TextKey::WizardReviewAndMore,
                &[("more", &more.to_string())],
            )
        } else {
            String::new()
        };
        notice(
            ui,
            Tone::Warning,
            &i18n::fill(
                lang,
                TextKey::WizardReviewSkippedAppSThatForceUninstallCannot,
                &[
                    ("0", &wizard.force_skipped.len().to_string()),
                    ("names", &names),
                    ("suffix", &suffix),
                ],
            ),
        );
    }
    let mut remove = None;
    card(ui, |ui| {
        section_title(
            ui,
            if wizard.apps.len() == 1 {
                i18n::t(lang, TextKey::WizardReviewSelectedApp)
            } else {
                i18n::t(lang, TextKey::WizardReviewSelectedApps)
            },
        );
        ui.add_space(4.0);
        if wizard.apps.is_empty() {
            ui.label(i18n::t(
                lang,
                TextKey::WizardReviewNoAppsLeftInThisListCancel,
            ));
        }
        for (index, app) in wizard.apps.iter().enumerate() {
            ui.push_id(&app.id, |ui| {
                ui.horizontal_top(|ui| {
                    let spacing = ui.spacing().item_spacing.x;
                    let detail_width =
                        (ui.available_width() - 32.0 - 135.0 - 2.0 * spacing).max(96.0);
                    if let Some((cache, requests)) = icons.as_mut() {
                        crate::ui::app_icon(ui, app, 32.0, cache, requests);
                    } else {
                        crate::ui::initial_tile(ui, &app.display_name, 32.0, false);
                    }
                    ui.allocate_ui_with_layout(
                        egui::vec2(detail_width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(detail_width);
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.add(
                                egui::Label::new(theme::semibold(
                                    &app.display_name,
                                    theme::TYPE_SECTION,
                                ))
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(details(app, lang))
                                        .size(11.5)
                                        .color(tokens.text_muted),
                                )
                                .wrap(),
                            );
                            if let Some(candidate) = &app.local_uninstaller {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(i18n::fill(lang, TextKey::WizardReviewLocalUninstaller, &[("0", &(candidate.path.display()).to_string()), ("1", &(candidate.match_reason).to_string())]))
                                        .size(11.0)
                                        .color(tokens.accent_text),
                                    )
                                    .wrap(),
                                );
                            } else if !app.local_uninstaller_candidates.is_empty() {
                                let heading = if app.local_uninstaller_candidates.len() > 1 {
                                    i18n::t(lang, TextKey::InspectorMultipleLocalUninstallersFoundReviewBeforeRunning)
                                } else {
                                    i18n::t(lang, TextKey::InspectorLocalUninstallerCandidateReviewBeforeRunning)
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(heading).size(11.0).color(tokens.warning),
                                    )
                                    .wrap(),
                                );
                                for candidate in &app.local_uninstaller_candidates {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(i18n::fill(lang, TextKey::TreemapText, &[("name", &(candidate.path.display()).to_string()), ("0", &(candidate.match_reason).to_string())]))
                                            .size(11.0)
                                            .color(tokens.text_muted),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                            if !wizard.is_force() {
                                for warning in app_warnings(app, lang) {
                                    ui.label(
                                        RichText::new(warning).size(11.0).color(tokens.warning),
                                    );
                                }
                            }
                            if wizard.is_force() {
                                if let Some(Ok(details)) = &wizard.force_review {
                                    if let Some(summary) = details.get(&app.id) {
                                        ui.label(summary);
                                    }
                                }
                                if let Some(location) = &app.install_location {
                                    ui.label(
                                        RichText::new(i18n::fill(lang, TextKey::WizardReviewEntireFolder, &[("0", &(location.display()).to_string())]))
                                        .size(11.0)
                                        .color(tokens.text_muted),
                                    );
                                }
                            }
                            if !wizard.is_force()
                                && wizard.options.quiet_overrides.contains_key(&app.id)
                            {
                                ui.label(
                                    RichText::new(i18n::t(lang, TextKey::CommonCustomQuietFlags))
                                        .size(11.0)
                                        .color(tokens.accent_text),
                                );
                            }
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ghost_button(ui, i18n::t(lang, TextKey::WizardReviewRemoveFromList))
                            .on_hover_text(i18n::t(lang, TextKey::WizardReviewExcludeThisAppFromThisRunIt))
                            .clicked()
                        {
                            remove = Some(index);
                        }
                    });
                });
            });
            if index + 1 < wizard.apps.len() {
                crate::ui::hairline(ui, tokens.divider);
            }
        }
    });
    if !wizard.is_force() {
        ui.add_space(4.0);
        let message = if wizard.options.backup_registry {
            i18n::t(
                lang,
                TextKey::WizardReviewAfterUninstallReviewLeftoverFilesFoldersAnd,
            )
        } else {
            i18n::t(
                lang,
                TextKey::WizardReviewAfterUninstallReviewLeftoverFilesAndFolders,
            )
        };
        ui.label(RichText::new(message).size(12.0).color(tokens.text_muted));
    }
    if let Some(index) = remove {
        wizard.remove_app(index);
    }
    restart
}

fn details(app: &AppEntry, lang: UiLanguage) -> String {
    let mut parts = Vec::new();
    for field in [app.publisher.as_deref(), app.version.as_deref()]
        .into_iter()
        .flatten()
    {
        let text = field.trim();
        if !text.is_empty()
            && !text.eq_ignore_ascii_case("unknown")
            && !app.display_name.eq_ignore_ascii_case(text)
        {
            parts.push(text);
        }
    }
    parts.push(app.source_label(lang));
    for label in [
        installer_label(app.installer_type, lang),
        quiet_label(app.quiet_support, lang),
    ] {
        if label != "Unknown" && !parts.contains(&label) {
            parts.push(label);
        }
    }
    parts.join(" · ")
}

pub(super) fn actions(ui: &mut Ui, wizard: &mut WizardState, lang: UiLanguage) {
    let next = ui
        .add_enabled_ui(wizard.can_start(), |ui| {
            primary_button(ui, i18n::t(lang, TextKey::CommonNext))
        })
        .inner;
    let next = if wizard.is_force() && !wizard.force_confirmed {
        next.on_disabled_hover_text(i18n::t(
            lang,
            TextKey::WizardReviewConfirmThatYouUnderstandForceUninstallSkips,
        ))
    } else {
        next
    };
    if next.clicked() {
        record_advance(ui, &next);
        wizard.begin_options();
    }
    if ghost_button(ui, i18n::t(lang, TextKey::CommonCancel)).clicked() {
        wizard.close();
    }
}

fn force_confirmation_checkbox(
    ui: &mut Ui,
    confirmed: &mut bool,
    lang: UiLanguage,
) -> egui::Response {
    let before = *confirmed;
    let response = fluent_checkbox_row(
        ui,
        *confirmed,
        i18n::t(lang, TextKey::WizardReviewIAgreeToRemoveTheEntireFolders),
        true,
    );
    if response.clicked() {
        *confirmed = !*confirmed;
    }
    // egui treats Enter as a primary click for focused widgets. Force Review
    // reserves its checkbox for an explicit pointer click or Space, so undo
    // any Enter-driven toggle before it can satisfy `can_start`.
    if response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        *confirmed = before;
    }
    response.on_hover_text(i18n::t(
        lang,
        TextKey::WizardReviewRequiredBeforeAForceUninstallRunCan,
    ))
}

fn app_warnings(app: &AppEntry, lang: UiLanguage) -> Vec<String> {
    let mut warnings = Vec::new();
    if app.source == AppSource::Steam {
        warnings.push(
            i18n::t(
                lang,
                TextKey::WizardReviewSteamAppsMustBeUninstalledThroughSteam,
            )
            .into(),
        );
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
        warnings.push(i18n::t(lang, TextKey::WizardReviewNoUninstallCommandThisAppWillFail).into());
    }
    if app.is_system_component {
        warnings.push(i18n::t(lang, TextKey::WizardReviewSystemComponentSelected).into());
    }
    if app.quiet_support == rbu_core::QuietSupport::Unsupported {
        warnings.push(i18n::t(lang, TextKey::WizardReviewInstallerIsKnownToBeInteractive).into());
    }
    if app
        .uninstaller_command()
        .is_some_and(rbu_core::util::is_launcher_protocol)
    {
        warnings.push(
            i18n::t(
                lang,
                TextKey::WizardReviewUninstallHandsOffToAnExternalLauncher,
            )
            .into(),
        );
    }
    warnings
}

trait AppSourceLabel {
    fn source_label(&self, lang: UiLanguage) -> &'static str;
}

impl AppSourceLabel for AppEntry {
    fn source_label(&self, lang: UiLanguage) -> &'static str {
        crate::state::sort::source_label(self.source, lang)
    }
}

#[cfg(test)]
mod tests {
    use super::force_confirmation_checkbox;
    use crate::i18n::UiLanguage;
    use egui::{Context, Event, Key, Modifiers, RawInput};

    fn key_event(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn enter_never_confirms_force_checkbox_while_space_does() {
        let ctx = Context::default();
        let mut confirmed = false;
        let _ = ctx.run_ui(RawInput::default(), |ui| {
            let response = force_confirmation_checkbox(ui, &mut confirmed, UiLanguage::En);
            response.request_focus();
        });
        let _ = ctx.run_ui(
            RawInput {
                events: vec![key_event(Key::Enter)],
                ..Default::default()
            },
            |ui| {
                let _ = force_confirmation_checkbox(ui, &mut confirmed, UiLanguage::En);
            },
        );
        assert!(
            !confirmed,
            "Enter must not confirm the Force Review checkbox"
        );
        let _ = ctx.run_ui(
            RawInput {
                events: vec![key_event(Key::Space)],
                ..Default::default()
            },
            |ui| {
                let _ = force_confirmation_checkbox(ui, &mut confirmed, UiLanguage::En);
            },
        );
        assert!(confirmed, "Space toggles the focused Force Review checkbox");
    }
}
