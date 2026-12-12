//! Row and tab actions: applying menu/toolbar commands to the model.
//!
//! Every entry point here is a state transition, not a paint call.

use super::*;

impl RbuApp {
    pub(super) fn apply_actions(&mut self, ctx: &egui::Context, actions: Vec<RowAction>) {
        for action in actions {
            match action {
                RowAction::ToggleSelection { id, extend } => {
                    if extend {
                        // A Shift+Click on the row is still a row click: it takes the
                        // keyboard back from the search field.
                        ctx.memory_mut(|memory| memory.stop_text_input());
                        self.model.extend_selection_to(&id);
                    } else {
                        self.model.toggle_selection(&id);
                    }
                }
                RowAction::SelectAllFiltered => {
                    self.model.select_all_filtered();
                }
                RowAction::ClearSelection => {
                    self.model.clear_selection();
                }
                RowAction::Focus(id) => {
                    // Clicking a row hands the keyboard back to the table, so the
                    // arrows work right after typing in the search field.
                    ctx.memory_mut(|memory| memory.stop_text_input());
                    self.model.focus(&id);
                }
                RowAction::ClearFocus => {
                    self.model.focused = None;
                }
                RowAction::Sort(key) => {
                    self.model.sort_by(key);
                    self.settings_dirty = true;
                }
                RowAction::VerifySignature(id) => {
                    if self.model.has_uninstaller(&id) && !self.model.is_verifying(&id) {
                        self.model.mark_verifying(&id);
                        let name = self
                            .model
                            .app(&id)
                            .map(|app| app.display_name.clone())
                            .unwrap_or_else(|| id.clone());
                        self.set_status(format!("Verifying the signature of {name}…"));
                        let _ = self
                            .command_tx
                            .send(GuiCommand::VerifySignature { app_id: id });
                    }
                }
                RowAction::CopyUninstallerDigest(id) => {
                    if self.model.has_uninstaller(&id) {
                        self.set_status("Computing the uninstaller SHA-256…");
                        let _ = self
                            .command_tx
                            .send(GuiCommand::CopyUninstallerDigest { app_id: id });
                    }
                }
                RowAction::SearchWeb(id) => {
                    if let Some(app) = self.model.app(&id) {
                        let url = crate::state::view_model::web_search_url(app);
                        // Same browser-launch helper the update modal uses.
                        ctx.open_url(egui::OpenUrl::new_tab(url));
                    }
                }
                RowAction::EditNote(id) => {
                    if let Some(app) = self.model.app(&id) {
                        let note = self.model.note_for(app).unwrap_or("").to_owned();
                        self.note_editor = Some(NoteEditor {
                            app_id: id,
                            app_name: app.display_name.clone(),
                            text: note,
                            focus_pending: true,
                        });
                    }
                }
                RowAction::Uninstall(id) => {
                    self.open_uninstall(Some(&id));
                }
                RowAction::OpenInstallDir(id) => {
                    let _ = self
                        .command_tx
                        .send(GuiCommand::OpenInstallDir { app_id: id });
                }
                RowAction::OpenRegedit(id) => {
                    let _ = self.command_tx.send(GuiCommand::OpenRegedit { app_id: id });
                }
                RowAction::Copy { label, text } => {
                    ctx.copy_text(text);
                    self.set_status(format!("Copied {label} to clipboard"));
                }
                RowAction::HideApps(ids) => self.apply_hide(ids),
                RowAction::UnhideApps(ids) => self.apply_unhide(ids),
                RowAction::RemoveDeadRegistry(id) => {
                    let ids: Vec<String> = if self.model.selected.contains(&id) {
                        self.model
                            .selected
                            .iter()
                            .filter(|selected| self.model.is_dead_registry(selected))
                            .cloned()
                            .collect()
                    } else {
                        vec![id]
                    };
                    self.open_dead_registry_for(ids);
                }
            }
        }
    }

    pub(super) fn apply_hide(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.model.hide_apps(&ids);
        self.settings_dirty = true;
        let count = ids.len();
        self.set_status(if count == 1 {
            "App hidden".to_owned()
        } else {
            format!("{count} apps hidden")
        });
    }

    pub(super) fn apply_unhide(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.model.unhide_apps(&ids);
        self.settings_dirty = true;
        let count = ids.len();
        self.set_status(if count == 1 {
            "App unhidden".to_owned()
        } else {
            format!("{count} apps unhidden")
        });
    }

    /// The Hidden tab and the Applications tab share one model; the view flag flips
    /// which side of `hidden` the table, selection, and treemap see.
    pub(super) fn sync_hidden_view(&mut self) {
        let show_hidden = self.tab == Tab::Hidden;
        if self.model.show_hidden != show_hidden {
            self.model.show_hidden = show_hidden;
            self.model.recompute();
        }
    }

    pub(super) fn open_dead_registry_for(&mut self, ids: Vec<String>) {
        let targets: Vec<DeadRegistryTarget> = ids
            .iter()
            .filter(|id| self.model.is_dead_registry(id))
            .filter_map(|id| self.model.app(id))
            .filter_map(DeadRegistryTarget::from_app)
            .collect();
        self.dead_registry.begin(targets);
    }

    pub(super) fn open_uninstall(&mut self, app_id: Option<&str>) {
        if self.scanning || self.wizard.open {
            return;
        }
        let apps = if let Some(app_id) = app_id {
            if self.model.selected.contains(app_id) {
                self.model.selected_apps()
            } else {
                self.model.select_only(app_id);
                self.model.selected_apps()
            }
        } else {
            self.model.selected_apps()
        };
        self.wizard.open_with_options(apps, self.wizard_options());
    }

    pub(super) fn change_tab(&mut self, tab: Tab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.settings_dirty = true;
        self.sync_hidden_view();
        if tab == Tab::Startup {
            self.startup.loading = true;
            let _ = self.command_tx.send(GuiCommand::LoadStartup);
        }
    }

    pub(super) fn restart_elevated(&mut self) {
        self.flush_persist(true);
        let state = RestartState {
            tab: self.tab,
            search: self.model.search.clone(),
            filters: self.model.filters.clone(),
            sort: self.model.sort.clone(),
            theme: self.theme,
            selected: self.model.selected.iter().cloned().collect(),
            focused: self.model.focused.clone(),
            wizard: self.wizard.open.then(|| WizardResume {
                app_ids: self.wizard.apps.iter().map(|app| app.id.clone()).collect(),
                step: self.wizard.step,
                options: self.wizard.options,
            }),
        };
        if self
            .command_tx
            .send(GuiCommand::RestartElevated { state })
            .is_err()
        {
            self.set_error("The engine worker is not running");
        }
    }
}
