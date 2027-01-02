//! Persistence: the debounced window write, history recording, and the
//! settings flush at the end of a frame.

use crate::i18n::{self, TextKey};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LaunchWindowPlan {
    pub(super) position: Option<egui::Pos2>,
    pub(super) maximized: bool,
    pub(super) reveal: bool,
}

pub(super) fn launch_window_plan(
    saved: Option<WindowPlacement>,
    pixels_per_point: f32,
    minimized: bool,
) -> LaunchWindowPlan {
    LaunchWindowPlan {
        position: saved.map(|placement| placement.launch_position(pixels_per_point)),
        maximized: saved.is_some_and(|placement| placement.maximized),
        reveal: !minimized,
    }
}

pub(super) fn reveal_viewport(ctx: &egui::Context, revealed: &mut bool) {
    if !*revealed {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        *revealed = true;
    }
}

impl RbuApp {
    pub(super) fn snapshot(&self) -> PersistedState {
        PersistedState {
            version: crate::state::settings::STATE_VERSION,
            theme: self.pending_theme.unwrap_or(self.theme),
            language: self.pending_language.unwrap_or(self.language),
            search_engine: self.search_engine,
            filters: self.model.filters.clone(),
            sort: self.model.sort.clone(),
            notes: self.model.notes.clone(),
            last_tab: self.tab,
            show_treemap: self.show_treemap,
            treemap_scale: self.treemap_scale,
            treemap_hide_games: self.treemap_hide_games,
            quiet: self.wizard_prefs.quiet,
            kill_locking: self.wizard_prefs.kill_locking,
            create_restore_point: self.wizard_prefs.restore_point,
            backup_registry: self.wizard_prefs.backup_registry,
            hidden_app_ids: self.model.hidden_ids().clone(),
            protected_ids: self.model.protected_ids().clone(),
            quiet_overrides: self.model.quiet_overrides.clone(),
            sidebar_width: self.sidebar_width,
            sidebar_collapsed: self.sidebar_collapsed,
            inspector_width: self.inspector_width,
            classic_bcu_row_tint: self.classic_bcu_row_tint,
            custom_portable_folders: self.custom_portable_folders.clone(),
            junk_scan_depth: self.wizard_prefs.junk_scan_depth,
            treemap_height: self.treemap_height,
            group_by: self.group_by,
            collapsed_groups: self.collapsed_groups.clone(),
            column_visibility: self.column_visibility,
            column_order: self.column_order,
            window: self.window,
            parallel_non_msi: self.parallel_non_msi,
            pre_uninstall_command: self.pre_uninstall_command.clone(),
            post_uninstall_command: self.post_uninstall_command.clone(),
            flash_taskbar: self.flash_taskbar,
            completion_chime: self.completion_chime,
            onboarding_completed: self.onboarding_completed,
            app_tags: self.model.app_tags_map().clone(),
            context_menu_enabled: self.context_menu_enabled,
            quarantine_leftovers: self.quarantine_leftovers,
            run_as_admin_by_default: self.run_as_admin_by_default,
        }
    }

    /// Tracks the live window rectangle so the next launch restores it. Minimized
    /// frames report ~-32000 on Windows, so they never reach the saved rect.
    pub(super) fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, inner, maximized, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.inner_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        // Windows can create the window on a display with a different DPI than the saved one.
        if ctx.cumulative_frame_nr() == 0 {
            let plan = launch_window_plan(self.window, ctx.pixels_per_point(), minimized);
            if let Some(position) = plan.position {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
            }
            if plan.maximized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
            if plan.reveal {
                reveal_viewport(ctx, &mut self.revealed);
            }
            if self.window.is_some() {
                ctx.request_repaint();
                return;
            }
        }
        if minimized {
            return;
        }
        let mut placement = self.window.unwrap_or_default();
        if !maximized {
            if let (Some(outer), Some(inner)) = (outer, inner) {
                placement.native_scale = ctx.native_pixels_per_point();
                placement.x = outer.min.x;
                placement.y = outer.min.y;
                placement.width = inner.width();
                placement.height = inner.height();
            }
        }
        placement.maximized = maximized;
        if Some(placement) != self.window {
            self.window = Some(placement);
            self.window_dirty_at = Some(Instant::now());
            // An idle window draws no further frames, so the debounced save needs a nudge.
            ctx.request_repaint_after(WINDOW_SAVE_DEBOUNCE);
        }
        if self
            .window_dirty_at
            .is_some_and(|at| at.elapsed() >= WINDOW_SAVE_DEBOUNCE)
        {
            self.window_dirty_at = None;
            self.settings_dirty = true;
        }
    }

    /// Append the finished wizard run to the history log, once.
    pub(super) fn record_wizard_history(&mut self) {
        if self.history.is_none() {
            return;
        }
        let entries = self.wizard.pending_history(self.language);
        if entries.is_empty() {
            return;
        }
        if let Some(history) = self.history.as_mut() {
            match history.record(entries) {
                Ok(()) => {
                    self.wizard.mark_history_recorded();
                    let _ = self.command_tx.send(GuiCommand::LoadHistory);
                }
                Err(error) => {
                    self.set_error(i18n::fill(
                        self.language,
                        TextKey::PersistCouldNotSaveUninstallHistory,
                        &[("error", &error.to_string())],
                    ));
                }
            }
        }
    }

    /// Dead registry keys remove no files, so their entries reclaim zero bytes.
    /// Each key is exported to a `.reg` file first, so the entry remembers that
    /// folder and the History modal can restore it.
    pub(super) fn record_dead_registry_history(
        &mut self,
        results: &[rbu_core::DeadRegistryRemovalResult],
    ) {
        let timestamp = now_seconds();
        let operation_id = crate::state::history::operation_id();
        let entries: Vec<UninstallHistoryEntry> = results
            .iter()
            .filter(|result| result.error.is_none())
            .map(|result| {
                let app = self.model.app(&result.app_id);
                UninstallHistoryEntry {
                    operation_id,
                    app_id: result.app_id.clone(),
                    backups: result
                        .backup_path
                        .as_deref()
                        .and_then(|file| file.parent())
                        .map(|dir| crate::state::history::BackupRecord {
                            stage: i18n::t(self.language, TextKey::PersistDeadRegistry).into(),
                            directory: dir.to_owned(),
                            owners: results
                                .iter()
                                .filter(|r| {
                                    r.backup_path.as_deref().and_then(|p| p.parent()) == Some(dir)
                                })
                                .map(|r| r.app_id.clone())
                                .collect(),
                        })
                        .into_iter()
                        .collect(),
                    timestamp,
                    display_name: result.display_name.clone(),
                    publisher: app.and_then(|app| app.publisher.clone()),
                    version: app.and_then(|app| app.version.clone()),
                    source: app.map_or_else(
                        || source_label(rbu_core::AppSource::Registry, self.language).to_owned(),
                        |app| source_label(app.source, self.language).to_owned(),
                    ),
                    reclaimed_bytes: 0,
                    outcome: RemovalOutcome::DeadEntryRemoved,
                    backup_dir: result
                        .backup_path
                        .as_deref()
                        .and_then(|path| path.parent())
                        .map(std::path::Path::to_path_buf),
                    quarantine_dir: None,
                }
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        if let Some(history) = self.history.as_mut() {
            match history.record(entries) {
                Ok(()) => {
                    let _ = self.command_tx.send(GuiCommand::LoadHistory);
                }
                Err(error) => {
                    self.set_error(i18n::fill(
                        self.language,
                        TextKey::PersistCouldNotSaveUninstallHistory,
                        &[("error", &error.to_string())],
                    ));
                }
            }
        }
    }

    pub(super) fn flush_persist(&mut self, closing: bool) {
        if self.fixture {
            return;
        }
        if let Some(error) = self
            .persist
            .as_ref()
            .and_then(|persist| persist.poll_error())
        {
            self.set_error(i18n::fill(
                self.language,
                TextKey::PersistCouldNotSaveSettings,
                &[("error", &error.to_string())],
            ));
        }
        let mut save_error = None;
        if self.settings_dirty {
            if let Some(persist) = &self.persist {
                let state = self.snapshot();
                if closing {
                    // A closing window gets no further frame, so the background
                    // writer may never run: write through synchronously.
                    save_error = persist.save_now(&state).err();
                } else {
                    persist.save(state);
                }
                self.settings_dirty = false;
            }
        }
        if let Some(error) = save_error {
            self.set_error(i18n::fill(
                self.language,
                TextKey::PersistCouldNotSaveSettings,
                &[("error", &error.to_string())],
            ));
        }
        if let Some(status) = &self.status {
            if status.at.elapsed() > Duration::from_secs(12) {
                self.status = None;
            }
        }
    }
}

const WINDOW_SAVE_DEBOUNCE: Duration = Duration::from_millis(600);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::wizard::WizardState;
    use rbu_core::{AppEntry, AppSource};

    /// The four rows the Settings menu and the wizard can flip, all away from
    /// their built-in defaults.
    fn toggled() -> WizardPreferences {
        WizardPreferences {
            quiet: false,
            kill_locking: true,
            restore_point: false,
            backup_registry: false,
            junk_scan_depth: rbu_core::JunkScanDepth::Advanced,
        }
    }

    #[test]
    fn all_four_wizard_options_survive_a_save_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let toggled = toggled();

        // What the frame-end snapshot hands the writer after all four flips.
        let saved = PersistedState {
            quiet: toggled.quiet,
            kill_locking: toggled.kill_locking,
            create_restore_point: toggled.restore_point,
            backup_registry: toggled.backup_registry,
            junk_scan_depth: toggled.junk_scan_depth,
            ..PersistedState::default()
        };
        let service = PersistService::spawn_with_elevation(
            path.clone(),
            std::sync::Arc::new(crate::test_support::FakeElevation(true)),
        );
        service.save(saved.clone());
        // The window-closing path writes synchronously after the queued save.
        service.save_now(&saved).unwrap();

        // A fresh launch reads the file back...
        let loaded = crate::state::settings::load_state_with_elevation(
            &path,
            &crate::test_support::FakeElevation(true),
            UiLanguage::En,
        );
        assert!(loaded.warning.is_none());
        let restored = WizardPreferences::from_persisted(&loaded.state);
        assert_eq!(restored, toggled);

        // ...and seeds the next wizard session with all four choices.
        let mut wizard = WizardState::default();
        wizard.open_with_options(
            vec![AppEntry::new("a", "a", AppSource::Registry)],
            restored.options(),
        );
        assert_eq!(wizard.options, toggled.options());
        assert!(!wizard.options.quiet);
        assert!(wizard.options.kill_locking);
        assert!(!wizard.options.restore_point);
        assert!(!wizard.options.backup_registry);
    }

    #[test]
    fn synchronous_flush_wins_over_queued_saves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let service = PersistService::spawn_with_elevation(
            path.clone(),
            std::sync::Arc::new(crate::test_support::FakeElevation(true)),
        );
        let stale = PersistedState::default();
        let newest = PersistedState {
            quiet: false,
            kill_locking: true,
            create_restore_point: false,
            backup_registry: false,
            ..PersistedState::default()
        };
        // An older async save is still queued when the window closes; the final
        // synchronous write must not be overwritten by it afterwards.
        service.save(stale);
        service.save_now(&newest).unwrap();
        assert_eq!(
            crate::state::settings::load_state_with_elevation(
                &path,
                &crate::test_support::FakeElevation(true),
                UiLanguage::En
            )
            .state,
            newest
        );
    }

    #[test]
    fn first_frame_reveal_is_idempotent_and_uses_visible_command() {
        let ctx = egui::Context::default();
        let mut revealed = false;
        let output = ctx.run_ui(egui::RawInput::default(), |_| {
            reveal_viewport(&ctx, &mut revealed)
        });
        assert!(revealed);
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Visible(true))));
        let output = ctx.run_ui(egui::RawInput::default(), |_| {
            reveal_viewport(&ctx, &mut revealed)
        });
        assert!(
            !output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Visible(true))),
            "an already revealed window must not be toggled again"
        );
    }

    #[test]
    fn frame_zero_plan_restores_position_maximized_and_mixed_dpi_layout() {
        let saved = WindowPlacement {
            x: -1200.0,
            y: 80.0,
            width: 1000.0,
            height: 680.0,
            maximized: true,
            native_scale: Some(1.0),
        };
        for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
            let plan = launch_window_plan(Some(saved), pixels_per_point, false);
            assert!(plan.reveal);
            assert!(plan.maximized);
            assert_eq!(plan.position, Some(saved.launch_position(pixels_per_point)));
            let position = plan.position.unwrap();
            assert_eq!((position.x * pixels_per_point).round() as i32, -1200);
            assert_eq!((position.y * pixels_per_point).round() as i32, 80);
        }

        let minimized = launch_window_plan(Some(saved), 1.5, true);
        assert!(!minimized.reveal, "never force-visible a minimized window");
        assert!(minimized.maximized);
        assert!(minimized.position.is_some());

        let unsaved = launch_window_plan(None, 1.5, false);
        assert_eq!(unsaved.position, None);
        assert!(!unsaved.maximized);
        assert!(unsaved.reveal, "an unsaved first launch still reveals");
    }
}
