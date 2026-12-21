//! Modal and dialog coordination: every overlay is painted after the main
//! workspace so a dialog always owns the frame it opens in.

use super::*;

impl RbuApp {
    /// Paints the tool dialogs, notes, the startup confirmation, history, and
    /// the update prompt. Returns nothing: each dialog folds its own result
    /// back into app state.
    pub(super) fn show_overlays(&mut self, ctx: &egui::Context) {
        let tool_restart = if self.wizard.open {
            false
        } else {
            ui::tools::show(
                ctx,
                &mut self.tools,
                &self.command_tx,
                self.elevated,
                self.apps_loaded && !self.scanning,
            )
        };
        if tool_restart {
            self.restart_elevated();
        }

        let dead_restart = ui::dead_registry::show(
            ctx,
            &mut self.dead_registry,
            &self.command_tx,
            self.elevated,
            self.apps_loaded && !self.scanning,
        );
        if dead_restart {
            self.restart_elevated();
        }

        if let Some((app_id, note)) = ui::notes::show(ctx, &mut self.note_editor) {
            self.model.set_note(&app_id, note);
            self.settings_dirty = true;
            self.status = Some(StatusMessage {
                text: "Custom note saved".into(),
                error: false,
                at: Instant::now(),
            });
        }
        ui::startup::show_delete_confirm(ctx, &mut self.startup, &self.command_tx);
        if let Some(history) = self.history.as_mut() {
            ui::history::show(
                ctx,
                &mut self.history_ui,
                history,
                &self.command_tx,
                self.wizard.open,
            );
        }
        ui::export::show(ctx, &mut self.export, &self.command_tx);
        ui::update::show(ctx, &mut self.update_ui, &self.command_tx);
        let settings = ui::settings_modal::show(
            ctx,
            &mut self.settings_modal_open,
            &mut self.wizard_prefs,
            &mut self.classic_bcu_row_tint,
            &mut self.custom_portable_folders,
            self.portable_folder_dialog_open,
        );
        if settings.dirty {
            self.wizard_prefs = settings.preferences;
            self.classic_bcu_row_tint = settings.classic_bcu_row_tint;
            self.settings_dirty = true;
        }
        if settings.folders_changed {
            self.settings_dirty = true;
            if self
                .command_tx
                .send(GuiCommand::UpdatePortableFolders {
                    folders: self.custom_portable_folders.clone(),
                })
                .is_err()
            {
                self.set_error("The engine worker is not running.");
            }
        }
        if settings.add_folder && !self.portable_folder_dialog_open {
            if self
                .command_tx
                .send(GuiCommand::PickPortableFolder)
                .is_err()
            {
                self.set_error("The engine worker is not running.");
            } else {
                self.portable_folder_dialog_open = true;
            }
        }
        let drop_hover = ctx.input(|input| !input.raw.hovered_files.is_empty());
        ui::target_picker::show(ctx, self.target_drag_active, drop_hover);
    }
}
