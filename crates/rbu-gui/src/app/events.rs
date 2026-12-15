//! Worker messages: draining `GuiEvent`s and icon results into app state.

use super::*;

impl RbuApp {
    pub(super) fn drain_events(&mut self, ctx: &egui::Context) {
        for _ in 0..500 {
            let event = match self.event_rx.try_recv() {
                Ok(event) => event,
                Err(_) => break,
            };
            match event {
                GuiEvent::Ready {
                    state,
                    state_path,
                    warnings,
                    elevated,
                } => {
                    // The worker loads the same file the window already read, so a
                    // preference the user changed before this event arrived is
                    // newer than the file and must not be reverted. Read it before
                    // the owned fields below are moved out.
                    if !self.wizard_prefs_edited {
                        self.wizard_prefs = WizardPreferences::from_persisted(&state);
                    }
                    self.model.filters = state.filters;
                    self.model.sort = state.sort;
                    self.model.load_notes(state.notes);
                    self.theme = state.theme;
                    self.tab = state.last_tab;
                    self.show_treemap = state.show_treemap;
                    self.treemap_scale = state.treemap_scale;
                    self.treemap_hide_games = state.treemap_hide_games;
                    self.model.show_hidden = self.tab == Tab::Hidden;
                    self.model.set_hidden(state.hidden_app_ids);
                    self.model.set_protected(state.protected_ids);
                    self.model.set_quiet_overrides(state.quiet_overrides);
                    // History arrives separately via HistoryLoaded, loaded by
                    // the worker so this thread does no filesystem I/O.
                    self.persist = Some(PersistService::spawn(state_path));
                    self.warnings.extend(warnings);
                    self.elevated = elevated;
                    self.engine_ready = true;
                    if let Some(restore) = &self.pending_restore {
                        restart::apply_pre_scan(
                            restore,
                            &mut self.tab,
                            &mut self.theme,
                            &mut self.model,
                        );
                        // Push the overlaid theme into the context now; the frame's
                        // regular apply call is a no-op once these are set.
                        theme::apply(
                            ctx,
                            self.theme,
                            &mut self.applied_theme,
                            &mut self.applied_dark,
                        );
                    }
                    if self.tab == Tab::Startup {
                        self.startup.loading = true;
                        let _ = self.command_tx.send(GuiCommand::LoadStartup);
                    }
                }
                GuiEvent::ScanStarted => {
                    self.scanning = true;
                }
                GuiEvent::AppsLoaded(report) => {
                    let count = report.apps.len();
                    self.apps_loaded = true;
                    self.provider_failures = report.failures;
                    self.model.set_apps(report.apps);
                    restart::apply_after_scan(
                        &mut self.model,
                        &mut self.wizard,
                        &mut self.pending_restore,
                    );
                    // Keep still-referenced textures across the rescan; only
                    // specs that no live app or startup entry names anymore are
                    // dropped.
                    self.icons
                        .retain_live(&self.model.apps, self.startup.entries());
                    self.scanning = false;
                    self.status = Some(StatusMessage {
                        text: format!("Loaded {count} apps"),
                        error: false,
                        at: Instant::now(),
                    });
                }
                GuiEvent::DeadRegistryReady(entries) => {
                    self.model.set_dead_registry(entries);
                }
                GuiEvent::HistoryLoaded { history, backups } => {
                    // The first snapshot is the initial load: only it auctions
                    // its warning to the banner, later reloads stay silent.
                    let initial = self.history.is_none();
                    let warning = history.warning().map(str::to_owned);
                    self.history = Some(history);
                    if initial {
                        if let Some(warning) = warning {
                            self.warnings.push(warning);
                        }
                    }
                    // A reloaded file starts at generation zero again, so the
                    // filter memo must not trust its old fingerprint.
                    self.history_ui.invalidate_view();
                    self.history_ui.install_backups(backups);
                }
                GuiEvent::UninstallerPaths(paths) => {
                    self.model.set_uninstaller_paths(paths);
                }
                GuiEvent::SignatureVerified { app_id, status } => {
                    let name = self
                        .model
                        .app(&app_id)
                        .map(|app| app.display_name.clone())
                        .unwrap_or_else(|| app_id.clone());
                    if self.model.set_certificate_status(&app_id, status) {
                        self.set_status(format!(
                            "{name}: {}",
                            crate::state::view_model::certificate_label(status)
                        ));
                    }
                }
                GuiEvent::UninstallerDigest { digest, .. } => {
                    ctx.copy_text(digest);
                    self.set_status("Copied the uninstaller SHA-256 to the clipboard");
                }
                GuiEvent::DeadRegistryEntriesRemoved(results) => {
                    let removed = results
                        .iter()
                        .filter(|result| result.error.is_none())
                        .count();
                    self.record_dead_registry_history(&results);
                    self.dead_registry.on_removed(results);
                    if removed > 0 {
                        self.status = Some(StatusMessage {
                            text: format!("Removed {removed} dead registry entries"),
                            error: false,
                            at: Instant::now(),
                        });
                    }
                }
                GuiEvent::StartupLoading => {
                    self.startup.loading = true;
                }
                GuiEvent::StartupLoaded(listing) => {
                    self.startup.set_listing(listing);
                    // A reload can name new executables; keep the textures both
                    // tables still reference and drop the rest.
                    self.icons
                        .retain_live(&self.model.apps, self.startup.entries());
                }
                GuiEvent::StartupFailed(message) => {
                    self.startup.loading = false;
                    self.startup.busy = false;
                    self.startup.error = Some(message);
                }
                GuiEvent::Queue(event) => {
                    if self.wizard.open {
                        self.wizard.apply_event(event);
                    }
                }
                GuiEvent::UninstallFailed(message) => {
                    self.wizard.on_leftover_failure(message);
                }
                GuiEvent::LeftoverScanning => {
                    self.wizard.on_leftover_scanning();
                }
                GuiEvent::LeftoversReady {
                    candidates,
                    failures,
                    task_scopes,
                } => {
                    self.wizard.on_leftovers(candidates, failures);
                    self.wizard.set_task_scopes(task_scopes);
                }
                GuiEvent::CleanupStarted => {
                    self.wizard.cleanup_pending = true;
                }
                GuiEvent::CleanupFinished(report) => {
                    self.wizard.on_cleanup(report);
                }
                GuiEvent::CleanupFailed(message) => {
                    self.wizard.on_cleanup_failure(message);
                }
                GuiEvent::ManualActionFinished {
                    candidate_id,
                    result,
                } => {
                    self.wizard
                        .finish_manual_action(&candidate_id, result.clone());
                    match result {
                        Ok(message) => self.set_status(message),
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::RegistryBackupRestored(result) => {
                    self.history_ui.on_restored(result.clone());
                    match result {
                        Ok(message) => self.set_status(message),
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::ExportFinished(result) => {
                    self.export.on_finished(result.clone());
                    match result {
                        Ok(message) => self.set_status(message),
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::ProgramFilesReady(report) => {
                    self.tools.program_files.on_ready(report);
                }
                GuiEvent::ProgramFilesFailed(message) => {
                    self.tools.program_files.on_failed(message);
                }
                GuiEvent::ProgramFilesDeleted { deletions, report } => {
                    self.tools.program_files.on_deleted(deletions, report);
                }
                GuiEvent::RestorePointFinished(result) => {
                    self.tools.restore.on_finished(result);
                }
                GuiEvent::OperationFailed(message) => {
                    if self.dead_registry.busy {
                        self.dead_registry.on_failed(message.clone());
                    }
                    self.set_error(message);
                }
                GuiEvent::ElevationStarted => {
                    self.flush_persist(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                GuiEvent::UpdateDownloadProgress {
                    downloaded_bytes,
                    total_bytes,
                } => {
                    self.update_ui.on_progress(downloaded_bytes, total_bytes);
                }
                GuiEvent::UpdateReady { prepared } => {
                    // A cancelled download can still finish its last chunk; never
                    // apply an update the user backed out of.
                    if self.update_ui.on_ready() {
                        let _ = self.command_tx.send(GuiCommand::ApplyPreparedUpdate);
                        tracing::info!(version = %prepared.plan.version, "update verified");
                    }
                }
                GuiEvent::UpdateFailed(message) => {
                    self.update_ui.on_failed(message);
                }
                GuiEvent::UpdateApplied => {
                    // The updater owns the binaries now; exit before it replaces them.
                    self.flush_persist(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if self.engine_ready && self.scanning {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn drain_icon_results(&mut self, ctx: &egui::Context) {
        for _ in 0..200 {
            let Ok(result) = self.icon_service.results.try_recv() else {
                break;
            };
            self.icons.handle_result(ctx, result);
        }
    }
}
