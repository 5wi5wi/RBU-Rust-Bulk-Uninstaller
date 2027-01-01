//! Row context menu: the per-app actions, the nested `Copy` submenu, and the
//! bulk-aware hide/unhide entries.

use super::rows::RowView;
use super::*;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::filters::AppTag;

/// Label for the bulk-aware hide/unhide item.
fn hide_label(show_hidden: bool, count: usize, lang: UiLanguage) -> String {
    match (show_hidden, count) {
        (true, 1) => i18n::t(lang, TextKey::CommonUnhideApp).to_owned(),
        (true, count) => i18n::fill(
            lang,
            TextKey::TableMenuUnhideSelectedApps,
            &[("count", &count.to_string())],
        ),
        (false, 1) => i18n::t(lang, TextKey::CommonHideApp).to_owned(),
        (false, count) => i18n::fill(
            lang,
            TextKey::TableMenuHideSelectedApps,
            &[("count", &count.to_string())],
        ),
    }
}

fn protect_label(protected: bool, lang: UiLanguage) -> &'static str {
    if protected {
        i18n::t(lang, TextKey::CommonUnprotectApp)
    } else {
        i18n::t(lang, TextKey::CommonProtectApp)
    }
}

/// The Hidden tab is a management view: an app has to be unhidden before it
/// can be uninstalled, so neither the separator nor the `Uninstall` item is
/// painted there.
fn shows_uninstall(show_hidden: bool) -> bool {
    !show_hidden
}

pub(super) fn show(response: egui::Response, view: &mut RowView<'_>, lang: UiLanguage) {
    let mut menu_response = response;
    // Stable per-app id: opening the Inspector changes the table column
    // mask and width, which must not reset this popup's open state.
    menu_response.id = egui::Id::new(("applications-row-context-menu", view.app_id));
    menu_response.context_menu(|ui| {
        if ui
            .button(i18n::t(lang, TextKey::TableMenuShowDetails))
            .clicked()
        {
            view.actions.push(RowAction::Focus(view.app_id.to_owned()));
            ui.close();
        }
        ui.separator();
        let open_dir = view.app.install_location.is_some();
        if ui
            .add_enabled(
                open_dir,
                egui::Button::new(i18n::t(lang, TextKey::TableMenuOpenInstallLocation)),
            )
            .clicked()
        {
            view.actions
                .push(RowAction::OpenInstallDir(view.app_id.to_owned()));
            ui.close();
        }
        if ui
            .add_enabled(
                view.app.registry_key.is_some(),
                egui::Button::new(i18n::t(lang, TextKey::CommonOpenInRegedit)),
            )
            .clicked()
        {
            view.actions
                .push(RowAction::OpenRegedit(view.app_id.to_owned()));
            ui.close();
        }
        // On-demand Authenticode check for this one row: enabled
        // whenever a local uninstaller resolved at scan time.
        let has_uninstaller = view.model.has_uninstaller(view.app_id);
        let verifying = view.model.is_verifying(view.app_id);
        let verify_label = if verifying {
            i18n::t(lang, TextKey::TableMenuVerifyingSignature)
        } else {
            i18n::t(lang, TextKey::CommonVerifySignature)
        };
        if ui
            .add_enabled(
                has_uninstaller && !verifying,
                egui::Button::new(verify_label),
            )
            .on_hover_text(if has_uninstaller {
                i18n::t(
                    lang,
                    TextKey::InspectorCheckTheAuthenticodeSignatureOfTheUninstaller,
                )
            } else {
                i18n::t(lang, TextKey::InspectorNoLocalUninstallerExecutableWasFound)
            })
            .clicked()
        {
            view.actions
                .push(RowAction::VerifySignature(view.app_id.to_owned()));
            ui.close();
        }
        if ui.button(i18n::t(lang, TextKey::CommonSearchWeb)).clicked() {
            view.actions
                .push(RowAction::SearchWeb(view.app_id.to_owned()));
            ui.close();
        }
        ui.menu_button(i18n::t(lang, TextKey::CommonCopy), |ui| {
            let location = view
                .app
                .install_location
                .as_ref()
                .map(|path| path.display().to_string());
            let command = view.app.uninstaller_command();
            let registry = registry_path(view.app);
            copy_item(
                ui,
                i18n::t(lang, TextKey::CommonName),
                i18n::t(lang, TextKey::CommonName),
                Some(&view.app.display_name),
                view.actions,
            );
            copy_item(
                ui,
                i18n::t(lang, TextKey::CommonPublisher),
                i18n::t(lang, TextKey::CommonPublisher),
                view.app.publisher.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                i18n::t(lang, TextKey::CommonVersion),
                i18n::t(lang, TextKey::CommonVersion),
                view.app.version.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                i18n::t(lang, TextKey::TableMenuInstallLocation),
                i18n::t(lang, TextKey::TableMenuInstallLocation2),
                location.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                i18n::t(lang, TextKey::TableMenuUninstallCommand),
                i18n::t(lang, TextKey::CommonUninstallCommand),
                command,
                view.actions,
            );
            // The digest needs a real file, so it is disabled when
            // the tokenizer resolved nothing.
            if ui
                .add_enabled(
                    has_uninstaller,
                    egui::Button::new(i18n::t(lang, TextKey::TableMenuUninstallerSHA256)),
                )
                .on_hover_text(if has_uninstaller {
                    i18n::t(lang, TextKey::TableMenuCopyTheLowerCaseSHA256Of)
                } else {
                    i18n::t(lang, TextKey::InspectorNoLocalUninstallerExecutableWasFound)
                })
                .clicked()
            {
                view.actions
                    .push(RowAction::CopyUninstallerDigest(view.app_id.to_owned()));
                ui.close();
            }
            copy_item(
                ui,
                i18n::t(lang, TextKey::CommonRegistryKey),
                i18n::t(lang, TextKey::TableMenuRegistryKey),
                registry.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                i18n::t(lang, TextKey::TableMenuAppID),
                i18n::t(lang, TextKey::TableMenuAppID),
                Some(&view.app.id),
                view.actions,
            );
            ui.separator();
            copy_item(
                ui,
                i18n::t(lang, TextKey::TableMenuCopySummary),
                "summary",
                Some(&copy_summary(view.app, location.as_deref(), lang)),
                view.actions,
            );
        });
        ui.menu_button(i18n::t(lang, TextKey::TableMenuTag), |ui| {
            let current = view.model.tags_for(view.app_id);
            for tag in AppTag::ALL {
                let active = current.contains(&tag);
                let mut button = egui::Button::new(tag.label(lang)).selected(active);
                if active {
                    button = button.right_text("✓");
                }
                if ui.add(button).clicked() {
                    let mut next = current.clone();
                    if active {
                        next.remove(&tag);
                    } else {
                        next.insert(tag);
                    }
                    view.actions.push(RowAction::SetTags {
                        id: view.app_id.to_owned(),
                        tags: next,
                    });
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .add_enabled(
                    !current.is_empty(),
                    egui::Button::new(i18n::t(lang, TextKey::TableMenuClearTag)),
                )
                .clicked()
            {
                view.actions.push(RowAction::SetTags {
                    id: view.app_id.to_owned(),
                    tags: BTreeSet::new(),
                });
                ui.close();
            }
        });
        if ui
            .button(i18n::t(lang, TextKey::CommonEditTagsNote))
            .clicked()
        {
            view.actions
                .push(RowAction::EditNote(view.app_id.to_owned()));
            ui.close();
        }
        ui.separator();
        // Exporting always acts on the selection, the same target the
        // selection bar and the Tools ▾ entry use.
        if ui
            .add_enabled(
                !view.model.selected.is_empty(),
                egui::Button::new(i18n::t(lang, TextKey::CommonExportSelected)),
            )
            .on_hover_text(i18n::t(
                lang,
                TextKey::TableMenuWriteTheSelectedAppsAsAppIDs,
            ))
            .on_disabled_hover_text(i18n::t(lang, TextKey::TableMenuSelectOneOrMoreAppsFirst))
            .clicked()
        {
            view.actions.push(RowAction::ExportSelected);
            ui.close();
        }

        // Hiding is bulk-aware: right-clicking inside a multi-row
        // selection acts on the whole selection.
        let bulk = view.model.selected.contains(view.app_id) && view.model.selected.len() > 1;
        let targets: Vec<String> = if bulk {
            view.model.selected.iter().cloned().collect()
        } else {
            vec![view.app_id.to_owned()]
        };
        let count = targets.len();
        let label = hide_label(view.model.show_hidden, count, lang);
        if ui.button(label).clicked() {
            let action = if view.model.show_hidden {
                RowAction::UnhideApps(targets)
            } else {
                RowAction::HideApps(targets)
            };
            view.actions.push(action);
            ui.close();
        }

        if ui
            .button(protect_label(view.model.is_protected(view.app_id), lang))
            .on_hover_text(if view.model.is_protected(view.app_id) {
                i18n::t(lang, TextKey::TableMenuIncludeTheAppInBulkUninstallsAgain)
            } else {
                i18n::t(lang, TextKey::TableMenuExcludeTheAppFromBulkUninstallsAnd)
            })
            .clicked()
        {
            view.actions
                .push(RowAction::ToggleProtect(view.app_id.to_owned()));
            ui.close();
        }

        if view.model.is_dead_registry(view.app_id) {
            let selected_dead = if view.model.selected.contains(view.app_id) {
                view.model
                    .selected
                    .iter()
                    .filter(|id| view.model.is_dead_registry(id))
                    .count()
            } else {
                0
            };
            let label = if selected_dead > 1 {
                i18n::fill(
                    lang,
                    TextKey::TableMenuRemoveDeadRegistryEntries,
                    &[("selected_dead", &selected_dead.to_string())],
                )
            } else {
                i18n::t(lang, TextKey::TableMenuRemoveDeadRegistryEntry).to_owned()
            };
            if ui
                .add_enabled(view.can_remove, egui::Button::new(label))
                .clicked()
            {
                view.actions
                    .push(RowAction::RemoveDeadRegistry(view.app_id.to_owned()));
                ui.close();
            }
        }
        if shows_uninstall(view.model.show_hidden) {
            ui.separator();
            // Protected apps are refused by the queue, so the item explains the
            // block instead of silently doing nothing.
            let protected = view.model.is_protected(view.app_id);
            if ui
                .add_enabled(
                    !protected,
                    egui::Button::new(i18n::t(lang, TextKey::CommonUninstall)),
                )
                .on_disabled_hover_text(i18n::t(
                    lang,
                    TextKey::InspectorUnprotectTheAppToUninstallIt,
                ))
                .clicked()
            {
                view.actions
                    .push(RowAction::Uninstall(view.app_id.to_owned()));
                ui.close();
            }
            let force_block =
                crate::state::view_model::force_block_reason(view.app, protected, lang);
            let force = ui.add_enabled(
                !protected && force_block.is_none(),
                egui::Button::new(i18n::t(lang, TextKey::CommonForceUninstall)),
            );
            let force = if protected {
                force.on_disabled_hover_text(i18n::t(
                    lang,
                    TextKey::InspectorUnprotectTheAppToUninstallIt,
                ))
            } else if let Some(reason) = force_block.as_deref() {
                force.on_disabled_hover_text(reason)
            } else {
                force.on_hover_text(i18n::t(
                    lang,
                    TextKey::InspectorSkipTheVendorUninstallerAndRemoveEntire,
                ))
            };
            if force.clicked() {
                view.actions
                    .push(RowAction::ForceUninstall(view.app_id.to_owned()));
                ui.close();
            }
        }
    });
}

fn copy_item(
    ui: &mut egui::Ui,
    label: &str,
    noun: &str,
    value: Option<&str>,
    actions: &mut Vec<RowAction>,
) {
    let value = value.filter(|value| !value.trim().is_empty());
    if ui
        .add_enabled(value.is_some(), egui::Button::new(label))
        .clicked()
    {
        if let Some(value) = value {
            actions.push(RowAction::Copy {
                label: noun.to_owned(),
                text: value.to_owned(),
            });
        }
        ui.close();
    }
}

fn copy_summary(app: &AppEntry, location: Option<&str>, lang: UiLanguage) -> String {
    let command = app.uninstaller_command();
    let or_dash = |value: Option<&str>| {
        value
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("—")
            .to_owned()
    };
    i18n::fill(
        lang,
        TextKey::TableMenuNamePublisherVersionSourceLocationUninstall,
        &[
            ("0", &(app.display_name).to_string()),
            ("1", &(or_dash(app.publisher.as_deref())).to_string()),
            ("2", &(or_dash(app.version.as_deref())).to_string()),
            ("3", (source_label_raw(app.source, lang))),
            ("4", &(or_dash(location)).to_string()),
            ("5", &(or_dash(command)).to_string()),
        ],
    )
}

fn column_toggle(ui: &mut Ui, label: &str, value: &mut bool, changed: &mut bool) {
    if crate::ui::fluent_checkbox_row(ui, *value, label, true).clicked() {
        *value = !*value;
        *changed = true;
    }
}

/// Header right-click popover: per-column visibility checkboxes plus a reset.
/// The popup stays open across toggles so several columns can be flipped in one
/// visit; clicks outside or Escape dismiss it. The caller has already opened
/// the popup id when the secondary click landed anywhere on the header band.
pub(super) fn column_chooser(
    _ui: &mut Ui,
    header: &egui::Response,
    current: ColumnVisibility,
    current_order: crate::state::table_prefs::ColumnOrder,
    actions: &mut Vec<RowAction>,
    lang: UiLanguage,
) {
    let popup_id = egui::Id::new("apps-column-chooser");
    egui::Popup::from_response(header)
        .id(popup_id)
        .open_memory(None)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(4.0)
        .show(|ui| {
            ui.set_min_width(190.0);
            let tokens = *theme::tokens(ui);
            ui.label(
                theme::semibold(i18n::t(lang, TextKey::TableMenuColumns), 12.0).color(tokens.text),
            );
            ui.add_space(4.0);
            let mut next = current;
            let mut changed = false;
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonPublisher),
                &mut next.publisher,
                &mut changed,
            );
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonVersion),
                &mut next.version,
                &mut changed,
            );
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonInstallDate),
                &mut next.install_date,
                &mut changed,
            );
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonSource),
                &mut next.source,
                &mut changed,
            );
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonCertificate),
                &mut next.certificate,
                &mut changed,
            );
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonQuiet),
                &mut next.quiet,
                &mut changed,
            );
            column_toggle(
                ui,
                i18n::t(lang, TextKey::CommonBoot),
                &mut next.boot,
                &mut changed,
            );
            if changed {
                actions.push(RowAction::SetColumnVisibility(next));
            }
            ui.add_space(4.0);
            ui.separator();
            if crate::ui::ghost_button(ui, i18n::t(lang, TextKey::TableMenuResetColumns)).clicked()
            {
                if next != ColumnVisibility::default() {
                    actions.push(RowAction::SetColumnVisibility(ColumnVisibility::default()));
                }
                if current_order != crate::state::table_prefs::ColumnOrder::default() {
                    actions.push(RowAction::SetColumnOrder(
                        crate::state::table_prefs::ColumnOrder::default(),
                    ));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;

    #[test]
    fn hide_labels_name_the_action_not_the_view() {
        assert_eq!(hide_label(false, 1, UiLanguage::En), "Hide app");
        assert_eq!(hide_label(true, 1, UiLanguage::En), "Unhide app");
        assert_eq!(hide_label(false, 3, UiLanguage::En), "Hide 3 selected apps");
        assert_eq!(
            hide_label(true, 3, UiLanguage::En),
            "Unhide 3 selected apps"
        );
    }

    #[test]
    fn hidden_tab_has_no_uninstall_tail_and_no_dangling_separator() {
        assert!(shows_uninstall(false));
        assert!(
            !shows_uninstall(true),
            "the Hidden tab must not paint the separator or the Uninstall item"
        );
    }
}
