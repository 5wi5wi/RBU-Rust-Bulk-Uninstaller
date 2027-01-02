//! Modal and dialog coordination: every overlay is painted after the main
//! workspace so a dialog always owns the frame it opens in.

use crate::i18n::{self, TextKey};

use super::*;

impl RbuApp {
    /// Paints the tool dialogs, notes, the startup confirmation, history, and
    /// the update prompt. Returns nothing: each dialog folds its own result
    /// back into app state.
    pub(super) fn show_overlays(&mut self, ctx: &egui::Context) {
        if !self.onboarding_completed {
            let onboarding = ui::onboarding::show(
                ctx,
                &mut self.onboarding,
                &mut self.wizard_prefs.quiet,
                &mut self.wizard_prefs.restore_point,
                &mut self.show_treemap,
                &mut self.classic_bcu_row_tint,
                self.language,
            );
            if onboarding.dirty || onboarding.completed {
                self.settings_dirty = true;
            }
            if onboarding.completed {
                self.onboarding_completed = true;
            }
            let drop_hover = ctx.input(|input| !input.raw.hovered_files.is_empty());
            ui::target_picker::show(ctx, self.target_drag_active, drop_hover, self.language);
            return;
        }
        let tool_restart = if self.wizard.open {
            false
        } else {
            ui::tools::show(
                ctx,
                &mut self.tools,
                &self.command_tx,
                self.elevated,
                self.apps_loaded && !self.scanning,
                self.language,
            )
        };
        if tool_restart {
            self.restart_elevated();
        }

        let (dead_restart, dead_remove) = ui::dead_registry::show(
            ctx,
            &mut self.dead_registry,
            &self.command_tx,
            self.elevated,
            self.apps_loaded && !self.scanning,
            self.language,
        );
        if dead_restart {
            self.restart_elevated();
        }
        if let Some(ids) = dead_remove {
            self.remove_dead_registry_entries(ids);
        }

        if let Some((app_id, note, tags)) =
            ui::notes::show(ctx, &mut self.note_editor, self.language)
        {
            self.model.set_note(&app_id, note, self.language);
            self.model.set_tags(&app_id, tags, self.language);
            self.settings_dirty = true;
            self.status = Some(StatusMessage {
                text: i18n::t(self.language, TextKey::OverlaysCustomNoteAndTagsSaved).into(),
                error: false,
                at: Instant::now(),
            });
        }
        ui::startup::show_delete_confirm(ctx, &mut self.startup, &self.command_tx, self.language);
        if let Some(history) = self.history.as_mut() {
            ui::history::show(
                ctx,
                &mut self.history_ui,
                history,
                &self.command_tx,
                self.wizard.open,
                self.language,
            );
        }
        ui::export::show(ctx, &mut self.export, &self.command_tx, self.language);
        let preset_apply = {
            let apps = &self.model.apps;
            ui::presets_modal::show(ctx, &mut self.preset_modal, apps, self.language).apply
        };
        if let Some(loaded) = preset_apply {
            self.apply_loaded_preset(loaded);
        }
        ui::update::show(ctx, &mut self.update_ui, &self.command_tx, self.language);
        let previous_context_menu = self.context_menu_enabled;
        let mut requested_context_menu = previous_context_menu;
        let mut requested_quarantine = self.quarantine_leftovers;
        let settings = ui::settings_modal::show(
            ctx,
            &mut self.settings_modal_open,
            &mut self.wizard_prefs,
            &mut self.classic_bcu_row_tint,
            &mut self.search_engine,
            &mut self.custom_portable_folders,
            self.portable_folder_dialog_open,
            &mut self.parallel_non_msi,
            &mut self.pre_uninstall_command,
            &mut self.post_uninstall_command,
            &mut self.flash_taskbar,
            &mut self.completion_chime,
            &mut requested_quarantine,
            &mut requested_context_menu,
            &mut self.run_as_admin_by_default,
            self.elevated,
            self.pending_theme.unwrap_or(self.theme),
            self.pending_language.unwrap_or(self.language),
            self.language,
        );
        if settings.dirty {
            let previous_depth = self.wizard_prefs.junk_scan_depth;
            self.wizard_prefs = settings.preferences;
            self.classic_bcu_row_tint = settings.classic_bcu_row_tint;
            self.search_engine = settings.search_engine;
            self.parallel_non_msi = settings.parallel_non_msi;
            self.pre_uninstall_command = settings.pre_uninstall_command;
            self.post_uninstall_command = settings.post_uninstall_command;
            self.flash_taskbar = settings.flash_taskbar;
            self.completion_chime = settings.completion_chime;
            self.set_quarantine_leftovers(settings.quarantine_leftovers);
            self.run_as_admin_by_default = settings.run_as_admin_by_default;
            if self.wizard_prefs.junk_scan_depth != previous_depth
                && self
                    .command_tx
                    .send(GuiCommand::UpdateJunkScanDepth {
                        depth: self.wizard_prefs.junk_scan_depth,
                    })
                    .is_err()
            {
                self.set_error(i18n::t(
                    self.language,
                    TextKey::ActionsTheEngineWorkerIsNotRunning,
                ));
            }
            if settings.context_menu_enabled != previous_context_menu {
                let result = apply_context_menu_state(
                    &mut self.context_menu_enabled,
                    settings.context_menu_enabled,
                    |enabled| {
                        let exe = std::env::current_exe().map_err(|error| {
                            i18n::fill(
                                self.language,
                                TextKey::OverlaysCouldNotResolveRbuGuiExe,
                                &[("error", &error.to_string())],
                            )
                        })?;
                        rbu_win32::set_context_menu(&exe, enabled)
                    },
                );
                match result {
                    Ok(()) => {
                        self.set_status(if settings.context_menu_enabled {
                            i18n::t(
                                self.language,
                                TextKey::OverlaysExplorerContextMenuEnabledForThisUser,
                            )
                        } else {
                            i18n::t(self.language, TextKey::OverlaysExplorerContextMenuRemoved)
                        });
                    }
                    Err(error) => self.set_error(i18n::fill(
                        self.language,
                        TextKey::OverlaysCouldNotUpdateTheExplorerContextMenu,
                        &[("error", &error.to_string())],
                    )),
                }
            }
            self.settings_dirty = true;
            if settings.theme != self.pending_theme.unwrap_or(self.theme) {
                self.pending_theme = Some(settings.theme);
                ctx.request_repaint();
            }
            if settings.language != self.pending_language.unwrap_or(self.language) {
                self.pending_language = Some(settings.language);
                ctx.request_repaint();
            }
        }
        let busy_operation = self.wizard.open
            || self.history_ui.restoring
            || self.history_ui.quarantine_restoring
            || self.history_ui.purging
            || self.tools.program_files.deleting
            || self.tools.restore.busy
            || self.dead_registry.busy
            || self.startup.busy
            || self.startup.batch_pending;
        if settings.restart_as_admin && !self.elevated && !busy_operation {
            self.settings_modal_open = false;
            self.restart_elevated();
        }
        if settings.folders_changed {
            self.settings_dirty = true;
            self.request_portable_folder_rescan();
        }
        if settings.add_folder && !self.portable_folder_dialog_open {
            if self
                .command_tx
                .send(GuiCommand::PickPortableFolder)
                .is_err()
            {
                self.set_error(i18n::t(
                    self.language,
                    TextKey::ActionsTheEngineWorkerIsNotRunning,
                ));
            } else {
                self.portable_folder_dialog_open = true;
            }
        }
        let other_overlay = !self.onboarding_completed
            || self.wizard.open
            || !self.wizard.consent.is_empty()
            || self.note_editor.is_some()
            || !self.startup.delete_targets.is_empty()
            || self.dead_registry.open
            || self.update_ui.open
            || self.history_ui.open
            || self.export.open
            || self.settings_modal_open
            || self.preset_modal.open
            || self.preset_dialog_open
            || self.tools.modal_open();
        if other_overlay {
            self.selected_popover.close();
        } else {
            let action = ui::selected_popover::show(
                ctx,
                &mut self.selected_popover,
                &self.model,
                &mut self.icons,
                &self.icon_service.requests,
                self.language,
            );
            self.apply_selected_popover_action(action);
        }
        let drop_hover = ctx.input(|input| !input.raw.hovered_files.is_empty());
        ui::target_picker::show(ctx, self.target_drag_active, drop_hover, self.language);
    }
}

/// Commits the context-menu state only after the Win32 update succeeds.
fn apply_context_menu_state(
    current: &mut bool,
    requested: bool,
    apply: impl FnOnce(bool) -> Result<(), String>,
) -> Result<(), String> {
    if requested == *current {
        return Ok(());
    }
    apply(requested)?;
    *current = requested;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::apply_context_menu_state;

    #[test]
    fn context_menu_toggle_commits_only_after_set_succeeds() {
        let mut current = false;
        let mut calls = Vec::new();
        let result = apply_context_menu_state(&mut current, true, |requested| {
            calls.push(requested);
            Err("denied".into())
        });
        assert_eq!(result.unwrap_err(), "denied");
        assert_eq!(calls, vec![true]);
        assert!(!current, "failed toggle must restore the prior state");

        let result = apply_context_menu_state(&mut current, true, |requested| {
            calls.push(requested);
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(calls, vec![true, true]);
        assert!(current, "successful toggle commits the requested state");

        assert!(apply_context_menu_state(&mut current, true, |requested| {
            calls.push(requested);
            Ok(())
        })
        .is_ok());
        assert_eq!(
            calls.len(),
            2,
            "unchanged state must not call set_context_menu"
        );
    }
}
