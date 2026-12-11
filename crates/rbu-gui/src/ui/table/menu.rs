//! Row context menu: the per-app actions, the nested `Copy` submenu, and the
//! bulk-aware hide/unhide entries.

use super::rows::RowView;
use super::*;

pub(super) fn show(response: egui::Response, view: &mut RowView<'_>) {
    response.context_menu(|ui| {
        if ui.button("Show details").clicked() {
            view.actions.push(RowAction::Focus(view.app_id.clone()));
            ui.close();
        }
        ui.separator();
        let open_dir = view.app.install_location.is_some();
        if ui
            .add_enabled(open_dir, egui::Button::new("Open install location"))
            .clicked()
        {
            view.actions
                .push(RowAction::OpenInstallDir(view.app_id.clone()));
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
                .push(RowAction::OpenRegedit(view.app_id.clone()));
            ui.close();
        }
        // On-demand Authenticode check for this one row: enabled
        // whenever a local uninstaller resolved at scan time.
        let has_uninstaller = view.model.has_uninstaller(&view.app_id);
        let verifying = view.model.is_verifying(&view.app_id);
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
                .push(RowAction::VerifySignature(view.app_id.clone()));
            ui.close();
        }
        if ui.button("Search web").clicked() {
            view.actions.push(RowAction::SearchWeb(view.app_id.clone()));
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
                    .push(RowAction::CopyUninstallerDigest(view.app_id.clone()));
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
        if ui.button("Edit custom note").clicked() {
            view.actions.push(RowAction::EditNote(view.app_id.clone()));
            ui.close();
        }

        // Hiding is bulk-aware: right-clicking inside a multi-row
        // selection acts on the whole selection.
        let bulk = view.model.selected.contains(&view.app_id) && view.model.selected.len() > 1;
        let targets: Vec<String> = if bulk {
            view.model.selected.iter().cloned().collect()
        } else {
            vec![view.app_id.clone()]
        };
        let count = targets.len();
        if view.model.show_hidden {
            let label = if count > 1 {
                format!("Unhide {count} selected apps")
            } else {
                "Unhide view.app".to_owned()
            };
            if ui.button(label).clicked() {
                view.actions.push(RowAction::UnhideApps(targets));
                ui.close();
            }
        } else {
            let label = if count > 1 {
                format!("Hide {count} selected apps")
            } else {
                "Hide view.app".to_owned()
            };
            if ui.button(label).clicked() {
                view.actions.push(RowAction::HideApps(targets));
                ui.close();
            }
        }

        if view.model.is_dead_registry(&view.app_id) {
            let selected_dead = if view.model.selected.contains(&view.app_id) {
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
                    .push(RowAction::RemoveDeadRegistry(view.app_id.clone()));
                ui.close();
            }
        }
        ui.separator();
        // The Hidden tab is a management view: an view.app has to be
        // unhidden before it can be uninstalled.
        if !view.model.show_hidden && ui.button("Uninstall").clicked() {
            view.actions.push(RowAction::Uninstall(view.app_id.clone()));
            ui.close();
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
