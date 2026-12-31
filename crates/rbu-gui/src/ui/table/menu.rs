//! Row context menu: the per-app actions, the nested `Copy` submenu, and the
//! bulk-aware hide/unhide entries.

use super::rows::RowView;
use super::*;
use crate::state::filters::AppTag;

/// Label for the bulk-aware hide/unhide item.
fn hide_label(show_hidden: bool, count: usize) -> String {
    match (show_hidden, count) {
        (true, 1) => "Unhide app".to_owned(),
        (true, count) => format!("Unhide {count} selected apps"),
        (false, 1) => "Hide app".to_owned(),
        (false, count) => format!("Hide {count} selected apps"),
    }
}

fn protect_label(protected: bool) -> &'static str {
    if protected {
        "Unprotect app"
    } else {
        "Protect app"
    }
}

/// The Hidden tab is a management view: an app has to be unhidden before it
/// can be uninstalled, so neither the separator nor the `Uninstall` item is
/// painted there.
fn shows_uninstall(show_hidden: bool) -> bool {
    !show_hidden
}

pub(super) fn show(response: egui::Response, view: &mut RowView<'_>) {
    let mut menu_response = response;
    // Stable per-app id: opening the Inspector changes the table column
    // mask and width, which must not reset this popup's open state.
    menu_response.id = egui::Id::new(("applications-row-context-menu", view.app_id));
    menu_response.context_menu(|ui| {
        if ui.button("Show details").clicked() {
            view.actions.push(RowAction::Focus(view.app_id.to_owned()));
            ui.close();
        }
        ui.separator();
        let open_dir = view.app.install_location.is_some();
        if ui
            .add_enabled(open_dir, egui::Button::new("Open install location"))
            .clicked()
        {
            view.actions
                .push(RowAction::OpenInstallDir(view.app_id.to_owned()));
            ui.close();
        }
        if ui
            .add_enabled(
                view.app.registry_key.is_some(),
                egui::Button::new("Open in Regedit"),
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
            "Verifying signature…"
        } else {
            "Verify signature"
        };
        if ui
            .add_enabled(
                has_uninstaller && !verifying,
                egui::Button::new(verify_label),
            )
            .on_hover_text(if has_uninstaller {
                "Check the Authenticode signature of the uninstaller"
            } else {
                "No local uninstaller executable was found"
            })
            .clicked()
        {
            view.actions
                .push(RowAction::VerifySignature(view.app_id.to_owned()));
            ui.close();
        }
        if ui.button("Search web").clicked() {
            view.actions
                .push(RowAction::SearchWeb(view.app_id.to_owned()));
            ui.close();
        }
        ui.menu_button("Copy", |ui| {
            let location = view
                .app
                .install_location
                .as_ref()
                .map(|path| path.display().to_string());
            let command = view.app.uninstaller_command();
            let registry = registry_path(view.app);
            copy_item(
                ui,
                "Name",
                "Name",
                Some(&view.app.display_name),
                view.actions,
            );
            copy_item(
                ui,
                "Publisher",
                "Publisher",
                view.app.publisher.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                "Version",
                "Version",
                view.app.version.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                "Install location",
                "install location",
                location.as_deref(),
                view.actions,
            );
            copy_item(
                ui,
                "Uninstall command",
                "uninstall command",
                command,
                view.actions,
            );
            // The digest needs a real file, so it is disabled when
            // the tokenizer resolved nothing.
            if ui
                .add_enabled(has_uninstaller, egui::Button::new("Uninstaller SHA-256"))
                .on_hover_text(if has_uninstaller {
                    "Copy the lower-case SHA-256 of the uninstaller executable"
                } else {
                    "No local uninstaller executable was found"
                })
                .clicked()
            {
                view.actions
                    .push(RowAction::CopyUninstallerDigest(view.app_id.to_owned()));
                ui.close();
            }
            copy_item(
                ui,
                "Registry key",
                "registry key",
                registry.as_deref(),
                view.actions,
            );
            copy_item(ui, "App ID", "App ID", Some(&view.app.id), view.actions);
            ui.separator();
            copy_item(
                ui,
                "Copy summary",
                "summary",
                Some(&copy_summary(view.app, location.as_deref())),
                view.actions,
            );
        });
        ui.menu_button("Tag", |ui| {
            let current = view.model.tags_for(view.app_id);
            for tag in AppTag::ALL {
                let active = current.contains(&tag);
                let mut button = egui::Button::new(tag.label()).selected(active);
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
                .add_enabled(!current.is_empty(), egui::Button::new("Clear tag"))
                .clicked()
            {
                view.actions.push(RowAction::SetTags {
                    id: view.app_id.to_owned(),
                    tags: BTreeSet::new(),
                });
                ui.close();
            }
        });
        if ui.button("Edit tags & note").clicked() {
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
                egui::Button::new("Export selected…"),
            )
            .on_hover_text("Write the selected apps as app IDs, CSV, or JSON")
            .on_disabled_hover_text("Select one or more apps first")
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
        let label = hide_label(view.model.show_hidden, count);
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
            .button(protect_label(view.model.is_protected(view.app_id)))
            .on_hover_text(if view.model.is_protected(view.app_id) {
                "Include the app in bulk uninstalls again"
            } else {
                "Exclude the app from bulk uninstalls and uninstall queues"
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
                format!("Remove {selected_dead} dead registry entries…")
            } else {
                "Remove dead registry entry…".to_owned()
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
                .add_enabled(!protected, egui::Button::new("Uninstall"))
                .on_disabled_hover_text("Unprotect the app to uninstall it")
                .clicked()
            {
                view.actions
                    .push(RowAction::Uninstall(view.app_id.to_owned()));
                ui.close();
            }
            let force_block = crate::state::view_model::force_block_reason(view.app, protected);
            let force = ui.add_enabled(
                !protected && force_block.is_none(),
                egui::Button::new("Force Uninstall"),
            );
            let force = if protected {
                force.on_disabled_hover_text("Unprotect the app to uninstall it")
            } else if let Some(reason) = force_block.as_deref() {
                force.on_disabled_hover_text(reason)
            } else {
                force.on_hover_text(
                    "Skip the vendor uninstaller and remove entire reviewed installation folders",
                )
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

fn copy_summary(app: &AppEntry, location: Option<&str>) -> String {
    let command = app.uninstaller_command();
    let or_dash = |value: Option<&str>| {
        value
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("—")
            .to_owned()
    };
    format!(
        "Name: {}\nPublisher: {}\nVersion: {}\nSource: {}\nLocation: {}\nUninstall: {}",
        app.display_name,
        or_dash(app.publisher.as_deref()),
        or_dash(app.version.as_deref()),
        source_label(app.source),
        or_dash(location),
        or_dash(command),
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
            ui.label(theme::semibold("Columns", 12.0).color(tokens.text));
            ui.add_space(4.0);
            let mut next = current;
            let mut changed = false;
            column_toggle(ui, "Publisher", &mut next.publisher, &mut changed);
            column_toggle(ui, "Version", &mut next.version, &mut changed);
            column_toggle(ui, "Install date", &mut next.install_date, &mut changed);
            column_toggle(ui, "Source", &mut next.source, &mut changed);
            column_toggle(ui, "Certificate", &mut next.certificate, &mut changed);
            column_toggle(ui, "Quiet", &mut next.quiet, &mut changed);
            column_toggle(ui, "Boot", &mut next.boot, &mut changed);
            if changed {
                actions.push(RowAction::SetColumnVisibility(next));
            }
            ui.add_space(4.0);
            ui.separator();
            if crate::ui::ghost_button(ui, "Reset columns").clicked() {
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

    #[test]
    fn hide_labels_name_the_action_not_the_view() {
        assert_eq!(hide_label(false, 1), "Hide app");
        assert_eq!(hide_label(true, 1), "Unhide app");
        assert_eq!(hide_label(false, 3), "Hide 3 selected apps");
        assert_eq!(hide_label(true, 3), "Unhide 3 selected apps");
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
