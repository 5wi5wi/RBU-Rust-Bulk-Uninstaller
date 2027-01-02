//! Worker messages: draining `GuiEvent`s and icon results into app state.

use crate::i18n::{self, TextKey};

use super::*;
use rbu_core::QueueEvent;

impl RbuApp {
    // The full inventory starts a new snapshot. Lazy component reports share
    // its (provider, message) keys until the next complete inventory arrives.
    fn extend_failures(&mut self, incoming: Vec<ProviderFailure>) {
        for failure in incoming {
            if !self.provider_failures.contains(&failure) {
                self.provider_failures.push(failure);
            }
        }
    }

    pub(super) fn warn_once(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    /// Returns the completion cue once for a non-dry-run finished queue.
    fn completion_decision(&mut self, event: &QueueEvent) -> Option<rbu_win32::NotifyDecision> {
        match event {
            QueueEvent::Started { dry_run, .. } => {
                self.queue_dry_run = *dry_run;
                self.completion_notified = false;
                let hwnd = rbu_win32::current_process_window_handle();
                if hwnd != 0 {
                    self.window_handle = hwnd;
                }
                None
            }
            QueueEvent::Finished { summary } => {
                if self.completion_notified {
                    return None;
                }
                self.completion_notified = true;
                if summary.aborted {
                    // Aborted runs (including manual user aborts) stay silent.
                    return None;
                }
                let decision = rbu_win32::should_notify(
                    self.queue_dry_run,
                    summary.results.len(),
                    summary.failed(),
                    self.flash_taskbar,
                    self.completion_chime,
                );
                (decision.flash || decision.chime).then_some(decision)
            }
            _ => None,
        }
    }

    /// Rebuild the bidirectional link index from the current Startup entries
    /// and the model's latest install-owner index.
    pub(super) fn refresh_startup_links(&mut self) {
        let links = crate::state::startup::StartupLinkIndex::build(
            self.startup.entries(),
            self.model.install_owners(),
            self.language,
        );
        self.model.set_startup_links(links, self.language);
    }

    pub(super) fn drain_events(&mut self, ctx: &egui::Context) {
        if self.fixture {
            return;
        }
        for _ in 0..500 {
            let event = match self.event_rx.try_recv() {
                Ok(event) => event,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.enrichment_active = false;
                    self.enrichment_generation = 0;
                    self.pending_storage.clear();
                    self.windows_features_loading = false;
                    self.windows_updates_loading = false;
                    if self.worker_lost {
                        break;
                    }
                    self.worker_lost = true;
                    self.engine_ready = false;
                    self.exit = ExitChoice::Stay;
                    let message = i18n::t(
                        self.language,
                        TextKey::EventsTheEngineWorkerStoppedRestartRBUBefore,
                    )
                    .to_owned();
                    if self.wizard.open || self.wizard.operation_pending() {
                        self.wizard.worker_failed(message.clone());
                    }
                    GuiEvent::OperationFailed(message)
                }
            };
            match event {
                GuiEvent::Ready {
                    state_path,
                    warnings,
                    elevated,
                    settings_recoverable,
                    settings_warning,
                } => {
                    // The persisted UI state was applied by the constructor, so
                    // edits made before this event arrived survive untouched;
                    // the worker no longer re-sends a copy of the file.
                    // History arrives separately via HistoryLoaded, loaded by
                    // the worker so this thread does no filesystem I/O.
                    self.persist = Some(PersistService::spawn(state_path));
                    for warning in warnings {
                        self.warn_once(warning);
                    }
                    self.elevated = elevated;
                    self.settings_recoverable = settings_recoverable;
                    self.settings_warning = settings_warning;
                    self.settings_recovery_armed = false;
                    self.engine_ready = true;
                    if let Some(restore) = &self.pending_restore {
                        restart::apply_pre_scan(
                            restore,
                            &mut self.tab,
                            &mut self.theme,
                            &mut self.model,
                            self.language,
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
                        self.request_startup_load();
                    }
                }
                GuiEvent::ScanStarted => {
                    self.scanning = true;
                    self.enrichment_active = false;
                    self.enrichment_generation = 0;
                    self.inspector_partial_requested = None;
                    self.pending_storage.clear();
                }
                GuiEvent::ScanCancelled => {
                    self.scanning = false;
                    self.set_status(i18n::t(self.language, TextKey::EventsScanCancelled));
                }
                GuiEvent::AppsLoaded(report) => {
                    let count = report.apps.len();
                    self.apps_loaded = true;
                    self.provider_failures.clear();
                    self.extend_failures(report.failures);
                    self.model.set_apps(report.apps, self.language);
                    if let Some(message) = restart::apply_after_scan(
                        &mut self.model,
                        &mut self.wizard,
                        &mut self.pending_restore,
                        self.language,
                    ) {
                        self.set_error(message);
                    }
                    // A rescan may have changed install owners: relink the
                    // already-loaded startup entries before the prefetch below.
                    self.refresh_startup_links();
                    // Keep still-referenced textures across the rescan; only
                    // specs that no live app or startup entry names anymore are
                    // dropped.
                    self.icons
                        .retain_live(&self.model.apps, self.startup.entries());
                    self.scanning = false;
                    self.windows_features_loading = false;
                    self.windows_updates_loading = false;
                    self.windows_features_loaded = self.model.filters.show_windows_features;
                    self.windows_updates_loaded = self.model.filters.show_windows_updates;
                    self.status = Some(StatusMessage {
                        text: i18n::fill(
                            self.language,
                            TextKey::EventsLoadedApps,
                            &[("count", &count.to_string())],
                        ),
                        error: false,
                        at: Instant::now(),
                    });
                    // Prefetch startup data so the Boot column populates even
                    // when the Startup tab is never opened. Skipped when a load
                    // already started (e.g. Ready while already on Startup).
                    if self.engine_ready && !self.startup.loading {
                        self.request_startup_load();
                    }
                    self.sync_windows_component_filters();
                    if let Some(target) = self.pending_target.take() {
                        if self
                            .command_tx
                            .send(GuiCommand::ResolveStartupTarget { path: target })
                            .is_err()
                        {
                            self.set_error(i18n::t(
                                self.language,
                                TextKey::ActionsTheEngineWorkerIsNotRunning,
                            ));
                        }
                    }
                }
                GuiEvent::StartupTargetResolved { path, result } => match result {
                    Ok(Some(app_id)) => {
                        self.focus_matched_apps(&[app_id]);
                    }
                    Ok(None) => {
                        self.set_status(i18n::fill(
                            self.language,
                            TextKey::EventsNoInstalledAppMatches,
                            &[("path", &path.to_string())],
                        ));
                    }
                    Err(message) => self.set_error(message),
                },
                GuiEvent::WindowsComponentsLoaded { source, report } => {
                    let count = report.apps.len();
                    match source {
                        rbu_core::AppSource::WindowsFeature => {
                            self.windows_features_loading = false;
                            self.windows_features_loaded = true;
                        }
                        rbu_core::AppSource::WindowsUpdate => {
                            self.windows_updates_loading = false;
                            self.windows_updates_loaded = true;
                        }
                        _ => {}
                    }
                    self.extend_failures(report.failures);
                    self.model.set_apps(report.apps, self.language);
                    self.refresh_startup_links();
                    self.icons
                        .retain_live(&self.model.apps, self.startup.entries());
                    let label = match source {
                        rbu_core::AppSource::WindowsFeature => {
                            i18n::t(self.language, TextKey::CommonWindowsFeatures)
                        }
                        rbu_core::AppSource::WindowsUpdate => {
                            i18n::t(self.language, TextKey::CommonWindowsUpdates)
                        }
                        _ => i18n::t(self.language, TextKey::EventsWindowsComponents),
                    };
                    self.set_status(i18n::fill(
                        self.language,
                        TextKey::EventsLoadedTotalApps,
                        &[("label", label), ("count", &count.to_string())],
                    ));
                }
                GuiEvent::DeadRegistryReady(entries) => {
                    self.model.set_dead_registry(entries, self.language);
                }
                GuiEvent::HistoryLoaded {
                    history,
                    backups,
                    quarantines,
                } => {
                    // The first snapshot is the initial load: only it auctions
                    // its warning to the banner, later reloads stay silent.
                    let initial = self.history.is_none();
                    let warning = history.warning().map(str::to_owned);
                    let recoverable = history.recoverable();
                    let previous_warning = self.history_warning.take();
                    self.history = Some(history);
                    if initial {
                        if let Some(warning) = &warning {
                            self.warn_once(warning.clone());
                        }
                    }
                    if recoverable {
                        if let Some(warning) = warning {
                            self.history_warning = Some(warning);
                        }
                    } else if let Some(old) = previous_warning {
                        self.warnings.retain(|existing| existing != &old);
                    }
                    self.history_recovery_armed = false;
                    // A reloaded file starts at generation zero again, so the
                    // filter memo must not trust its old fingerprint.
                    self.history_ui.invalidate_view();
                    if let Some(history) = self.history.as_ref() {
                        self.history_ui.install_cache(history, backups, quarantines);
                    }
                }
                GuiEvent::SettingsRecovered(result) => {
                    self.settings_recovery_armed = false;
                    match result {
                        Ok(path) => {
                            self.settings_recoverable = false;
                            if let Some(warning) = self.settings_warning.take() {
                                self.warnings.retain(|existing| existing != &warning);
                            }
                            self.settings_dirty = false;
                            self.set_status(i18n::fill(
                                self.language,
                                TextKey::ViewsSettingsRecovered,
                                &[("path", &path.display().to_string())],
                            ));
                        }
                        Err(error) => {
                            self.settings_recoverable = false;
                            self.set_error(i18n::fill(
                                self.language,
                                TextKey::ViewsSettingsRecoveryFailed,
                                &[("error", &error)],
                            ));
                        }
                    }
                }
                GuiEvent::HistoryRecovered(result) => {
                    self.history_recovery_armed = false;
                    match result {
                        Ok(path) => {
                            if let Some(warning) = self.history_warning.take() {
                                self.warnings.retain(|existing| existing != &warning);
                            }
                            self.set_status(i18n::fill(
                                self.language,
                                TextKey::ViewsHistoryRecovered,
                                &[("path", &path.display().to_string())],
                            ));
                        }
                        Err(error) => {
                            self.set_error(i18n::fill(
                                self.language,
                                TextKey::ViewsHistoryRecoveryFailed,
                                &[("error", &error)],
                            ));
                        }
                    }
                }
                GuiEvent::UninstallerPaths(paths) => {
                    self.model.set_uninstaller_paths(paths);
                }
                GuiEvent::SignatureVerified { app_id, info } => {
                    let status = info.status;
                    let name = self
                        .model
                        .app(&app_id)
                        .map(|app| app.display_name.clone())
                        .unwrap_or_else(|| app_id.clone());
                    if self
                        .model
                        .set_certificate_status(&app_id, info, self.language)
                    {
                        self.set_status(i18n::fill(
                            self.language,
                            TextKey::EventsText,
                            &[
                                ("name", &name),
                                (
                                    "0",
                                    crate::state::view_model::certificate_label(
                                        status,
                                        self.language,
                                    ),
                                ),
                            ],
                        ));
                    }
                }
                GuiEvent::SignatureVerificationFailed { app_id, message } => {
                    self.model.finish_verifying(&app_id);
                    self.set_error(message);
                }
                GuiEvent::EnrichmentStarted { generation } => {
                    self.enrichment_active = true;
                    self.pending_storage.clear();
                    self.enrichment_generation = generation;
                    self.inspector_partial_requested = None;
                    ctx.request_repaint();
                }
                GuiEvent::EnrichmentSignature {
                    app_id,
                    generation,
                    info,
                } => {
                    if self.enrichment_active
                        && generation == self.enrichment_generation
                        && self
                            .model
                            .apply_background_signature(&app_id, info, self.language)
                    {
                        ctx.request_repaint();
                    }
                }
                // Diagnostic only: no toast spam, and stale generations are ignored.
                GuiEvent::EnrichmentSignatureFailed { .. } => {}
                GuiEvent::EnrichmentSizes { generation, sizes } => {
                    if self.enrichment_active && generation == self.enrichment_generation {
                        self.pending_storage.extend(sizes);
                    }
                }
                GuiEvent::StorageRemeasured {
                    generation,
                    app_id,
                    usage,
                } => {
                    if generation == self.enrichment_generation && generation != 0 {
                        self.pending_storage.push((app_id, usage));
                        ctx.request_repaint();
                    }
                }
                GuiEvent::EnrichmentFinished { generation } => {
                    if generation == self.enrichment_generation {
                        self.enrichment_active = false;
                        ctx.request_repaint();
                    }
                }
                GuiEvent::CopyBrowserLink(url) => {
                    ctx.copy_text(url);
                    self.set_status(i18n::fill(
                        self.language,
                        TextKey::ActionsCopiedToClipboard,
                        &[("label", "URL")],
                    ));
                }
                GuiEvent::UninstallerDigest { digest, .. } => {
                    ctx.copy_text(digest);
                    self.set_status(i18n::t(
                        self.language,
                        TextKey::EventsCopiedTheUninstallerSHA256ToThe,
                    ));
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
                            text: i18n::fill(
                                self.language,
                                TextKey::EventsRemovedDeadRegistryEntries,
                                &[("removed", &removed.to_string())],
                            ),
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
                    self.refresh_startup_links();
                    // A reload can name new executables; keep the textures both
                    // tables still reference and drop the rest.
                    self.icons
                        .retain_live(&self.model.apps, self.startup.entries());
                }
                GuiEvent::StartupLinks(entries) => {
                    self.wizard.linked_startup = entries;
                    self.wizard.confirm_startup = None;
                }
                GuiEvent::StartupReview(name) => {
                    if let Some(name) = name {
                        self.wizard.open_startup_review(name);
                        self.wizard.startup_error = self.startup.error.clone();
                    }
                    self.wizard.cleanup_pending = false;
                    if self.command_tx.send(GuiCommand::RescanLeftovers).is_ok() {
                        self.wizard.request_leftover_rescan();
                    } else {
                        self.wizard.error = Some(
                            i18n::t(
                                self.language,
                                TextKey::EventsTheLeftoverScannerIsUnavailable,
                            )
                            .into(),
                        );
                    }
                }
                GuiEvent::StartupFailed(message) => {
                    self.startup.loading = false;
                    self.startup.busy = false;
                    self.startup.batch_pending = false;
                    self.startup.error = Some(message);
                }
                GuiEvent::StartupBatchFinished {
                    listing,
                    action,
                    succeeded,
                    failures,
                } => {
                    self.startup.apply_batch_finished(listing);
                    self.refresh_startup_links();
                    self.icons
                        .retain_live(&self.model.apps, self.startup.entries());
                    if failures.is_empty() {
                        let succeeded = succeeded.to_string();
                        self.set_status(i18n::fill(
                            self.language,
                            TextKey::EventsText2,
                            &[("0", action.done(self.language)), ("succeeded", &succeeded)],
                        ));
                    } else {
                        let succeeded = succeeded.to_string();
                        let failed = failures.len().to_string();
                        let mut message = i18n::fill(
                            self.language,
                            TextKey::EventsSucceededFailed,
                            &[
                                ("0", action.done(self.language)),
                                ("succeeded", &succeeded),
                                ("1", &failed),
                            ],
                        );
                        for failure in &failures {
                            message.push_str(&format!("\n{}: {}", failure.name, failure.message));
                        }
                        self.startup.error = Some(message.clone());
                        self.set_error(message);
                    }
                }
                GuiEvent::QueueFinished(id, summary, scanning) => {
                    if !self.wizard.queue_running || self.wizard.run_id != id {
                        continue;
                    }
                    let event = rbu_core::QueueEvent::Finished { summary };
                    let notify = self.completion_decision(&event);
                    self.wizard.apply_event(event, self.language);
                    if scanning {
                        self.wizard.on_leftover_scanning(self.language);
                    }
                    if let Some(decision) = notify {
                        rbu_win32::notify_uninstall_complete(
                            self.window_handle,
                            decision.flash,
                            decision.chime,
                        );
                    }
                }
                GuiEvent::Queue(id, event) => {
                    if !self.wizard.queue_running || self.wizard.run_id != id {
                        continue;
                    }
                    let _ = self.completion_decision(&event);
                    self.wizard.apply_event(event, self.language);
                }
                GuiEvent::ForceReviewed { request, result } => {
                    if self.wizard.force_request == Some(request) && self.wizard.is_force() {
                        self.wizard.force_review = Some(result);
                    }
                }
                GuiEvent::UninstallFailed(id, message) => {
                    if self.wizard.queue_running && self.wizard.run_id == id {
                        self.wizard.worker_failed(message);
                    }
                }
                GuiEvent::HookAppFailed {
                    app_id,
                    display_name,
                    message,
                } => {
                    if self.wizard.open {
                        self.wizard.on_pre_hook_failed(
                            app_id,
                            display_name,
                            message,
                            self.language,
                        );
                    } else {
                        tracing::warn!(app_id, message, "pre-uninstall hook failed");
                    }
                }
                GuiEvent::HookMessage { message } => {
                    if self.wizard.open {
                        self.wizard.push_hook_message(message);
                    } else {
                        tracing::info!(message, "uninstall hook message");
                    }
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
                    let _ = self.wizard.begin_cleanup();
                }
                GuiEvent::CleanupFinished(report) => {
                    self.wizard.on_cleanup(report, self.language);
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
                GuiEvent::QuarantineRestored { directory, result } => {
                    self.history_ui
                        .on_quarantine_restored(directory.clone(), result.clone());
                    match result {
                        Ok(report) => {
                            let message = i18n::fill(
                                self.language,
                                TextKey::EventsRestoredFileSRegistryBackupSStartup,
                                &[
                                    ("0", &report.files_restored.to_string()),
                                    ("1", &report.registry_restored.to_string()),
                                    ("2", &report.startup_restored.to_string()),
                                    ("3", &directory.display().to_string()),
                                ],
                            );
                            if report.has_failures() {
                                let conflicts = report
                                    .errors
                                    .iter()
                                    .filter(|error| {
                                        error.reason
                                            == rbu_core::quarantine::RestoreErrorReason::ConflictExists
                                    })
                                    .count();
                                self.set_error(i18n::fill(
                                    self.language,
                                    TextKey::EventsItemSCouldNotBeRestoredConflicts,
                                    &[
                                        ("message", &message),
                                        ("0", &report.errors.len().to_string()),
                                        ("1", &conflicts.to_string()),
                                    ],
                                ));
                            } else {
                                self.set_status(message);
                            }
                            // The manifest's state/restored flags changed on
                            // disk; ask the worker for a fresh cache.
                            let _ = self.command_tx.send(GuiCommand::LoadHistory);
                        }
                        Err(message) => {
                            self.set_error(i18n::error(
                                self.language,
                                TextKey::EventsCouldNotRestoreQuarantineBatch,
                                &message,
                            ));
                        }
                    }
                }
                GuiEvent::QuarantinePurged { directory, result } => {
                    self.history_ui
                        .on_quarantine_purged(directory.clone(), result.clone());
                    match result {
                        Ok(report) => {
                            if report.has_failures() {
                                self.set_error(i18n::fill(
                                    self.language,
                                    TextKey::EventsPurgedFileSItemSCouldNot,
                                    &[
                                        ("0", &report.files_purged.to_string()),
                                        ("1", &report.errors.len().to_string()),
                                    ],
                                ));
                            } else {
                                // The batch manifest is gone: clear the
                                // now-stale pointer so later History reloads
                                // stop offering it.
                                if let Some(history) = self.history.as_mut() {
                                    if let Err(error) = history.clear_quarantine_dir(&directory) {
                                        self.set_error(i18n::error(
                                            self.language,
                                            TextKey::EventsQuarantineBatchPurgedButHistoryCouldNot,
                                            &error,
                                        ));
                                    }
                                }
                                // Drop the selection/cache in the same frame the
                                // pointer disappears instead of after a repaint.
                                if let Some(history) = self.history.as_ref() {
                                    self.history_ui.prune_selection(history);
                                }
                                self.set_status(i18n::count(
                                    self.language,
                                    TextKey::EventsPermanentlyDeletedQuarantinedFileS,
                                    report.files_purged,
                                ));
                                // Entries lost their quarantine pointer and
                                // nested backups are gone: refresh both caches.
                                let _ = self.command_tx.send(GuiCommand::LoadHistory);
                            }
                        }
                        Err(message) => {
                            self.set_error(i18n::fill(
                                self.language,
                                TextKey::EventsCouldNotPurgeQuarantineBatch,
                                &[("message", &message.to_string())],
                            ));
                        }
                    }
                }
                GuiEvent::ExportFinished(result) => {
                    self.export.on_finished(result.clone());
                    match result {
                        Ok(message) => self.set_status(message),
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::PresetSaveFinished(result) => {
                    self.preset_dialog_open = false;
                    match result {
                        Ok(Some(path)) => self.set_status(i18n::fill(
                            self.language,
                            TextKey::EventsPresetSaved,
                            &[("path", &path.to_string())],
                        )),
                        Ok(None) => self
                            .set_status(i18n::t(self.language, TextKey::EventsPresetSaveCancelled)),
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::PresetLoadFinished(result) => {
                    self.preset_dialog_open = false;
                    match result {
                        Ok(Some(loaded)) => {
                            self.preset_modal.open_loaded(*loaded);
                        }
                        Ok(None) => self
                            .set_status(i18n::t(self.language, TextKey::EventsPresetLoadCancelled)),
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::WindowTargetResolved { result } => {
                    self.target_drag_active = false;
                    match result {
                        Ok(target) => {
                            if let Some(app_id) = target.app_id.as_deref() {
                                let ids = [app_id.to_owned()];
                                self.focus_matched_apps(&ids);
                            } else {
                                let title = target.title.trim();
                                let label = if title.is_empty() {
                                    target.exe_path.display().to_string()
                                } else {
                                    format!("{} ({})", title, target.exe_path.display())
                                };
                                self.set_error(i18n::fill(
                                    self.language,
                                    TextKey::EventsNoInstalledAppMatches,
                                    &[("path", &label.to_string())],
                                ));
                            }
                        }
                        Err(message) => self.set_error(message),
                    }
                }
                GuiEvent::DroppedTargetsResolved {
                    app_ids,
                    unresolved,
                } => {
                    if app_ids.is_empty() {
                        if unresolved.is_empty() {
                            self.set_error(i18n::t(
                                self.language,
                                TextKey::EventsNoInstalledAppMatchesTheDroppedItem,
                            ));
                        } else {
                            self.set_error(i18n::fill(
                                self.language,
                                TextKey::EventsNoInstalledAppMatches3,
                                &[("0", &unresolved.join(", "))],
                            ));
                        }
                    } else {
                        self.focus_matched_apps(&app_ids);
                        if !unresolved.is_empty() {
                            self.set_status(i18n::fill(
                                self.language,
                                TextKey::EventsMatchingAppSUnresolved,
                                &[
                                    ("0", &app_ids.len().to_string()),
                                    ("1", &unresolved.join(", ")),
                                ],
                            ));
                        }
                    }
                }
                GuiEvent::PortableFolderPicked(folder) => {
                    self.portable_folder_dialog_open = false;
                    match folder {
                        Some(path) => {
                            let key = rbu_core::util::normalize_path_key(&path);
                            let already = self.custom_portable_folders.iter().any(|existing| {
                                rbu_core::util::normalize_path_key(&existing.path) == key
                            });
                            if already {
                                self.set_status(i18n::t(
                                    self.language,
                                    TextKey::EventsThatPortableFolderIsAlreadyRegistered,
                                ));
                            } else {
                                self.custom_portable_folders
                                    .push(PortableFolderConfig::new(path.clone()));
                                self.settings_dirty = true;
                                if self.request_portable_folder_rescan() {
                                    self.set_status(i18n::fill(
                                        self.language,
                                        TextKey::EventsAddedPortableFolder,
                                        &[("0", &path.display().to_string())],
                                    ));
                                }
                            }
                        }
                        None => self.set_status(i18n::t(
                            self.language,
                            TextKey::EventsFolderSelectionCancelled,
                        )),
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
                    self.tools.restore.on_finished(result, self.language);
                }
                GuiEvent::OperationFailed(message) => {
                    self.portable_folder_dialog_open = false;
                    self.preset_dialog_open = false;
                    self.target_drag_active = false;
                    if self.export.pending {
                        self.export.on_finished(Err(message.clone()));
                    }
                    if self.dead_registry.busy {
                        self.dead_registry.on_failed(message.clone());
                    }
                    // A rejection issued while another operation runs can strand
                    // optimistic busy state set before the command was sent;
                    // clear every transient flag such a rejection may have set.
                    if matches!(
                        self.update_ui.phase,
                        crate::ui::update::UpdatePhase::Downloading { .. }
                            | crate::ui::update::UpdatePhase::Verifying
                    ) {
                        self.update_ui.on_failed(message.clone());
                    }
                    if self.history_ui.restoring
                        || self.history_ui.quarantine_restoring
                        || self.history_ui.purging
                    {
                        self.history_ui.on_operation_failed(message.clone());
                    }
                    self.model.verifying.clear();
                    if self.wizard.cleanup_pending {
                        self.wizard.on_cleanup_failure(message.clone());
                    }
                    if self.tools.program_files.scanning || self.tools.program_files.deleting {
                        self.tools.program_files.on_failed(message.clone());
                    }
                    if self.tools.restore.busy {
                        self.tools
                            .restore
                            .on_finished(Err(message.clone()), self.language);
                    }
                    if self.startup.loading || self.startup.busy || self.startup.batch_pending {
                        self.startup.loading = false;
                        self.startup.busy = false;
                        self.startup.batch_pending = false;
                        self.startup.error = Some(message.clone());
                    }
                    self.scanning = false;
                    self.wizard.leftover_scanning = false;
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
                    if self.update_ui.on_ready(prepared.attestation) {
                        if self.update_ui.phase == crate::ui::update::UpdatePhase::Applying {
                            let _ = self.command_tx.send(GuiCommand::ApplyPreparedUpdate);
                        }
                        tracing::info!(version = %prepared.plan.version, attestation=prepared.attestation.code(), "update prepared");
                    } else {
                        // The user cancelled while the final chunks were verified.
                        // Ask the worker to discard the prepared staging directory.
                        let _ = self.command_tx.send(GuiCommand::CancelUpdateDownload);
                    }
                }
                GuiEvent::UpdateFailed(message) => {
                    self.update_ui.on_failed(message);
                }
                GuiEvent::UpdateHandedOff => {
                    // The updater owns the binaries now; exit before it replaces them.
                    self.flush_persist(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.flush_storage(ctx);
        if self.engine_ready && self.scanning {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn flush_storage(&mut self, ctx: &egui::Context) {
        if self.pending_storage.is_empty() {
            return;
        }
        // Don't let a measurement move a row under a pending click. When
        // size determines the order, apply the scan as a single change.
        let changes_order = self.model.sort.key == crate::state::sort::SortKey::Size
            || self.group_by == crate::state::table_prefs::GroupBy::Size;
        let map_active = ctx.input(|i| {
            i.pointer.any_down()
                || i.pointer
                    .hover_pos()
                    .is_some_and(|pos| self.storage_map_rect.is_some_and(|rect| rect.contains(pos)))
        });
        if map_active
            || changes_order
                && (self.enrichment_active
                    || ctx.input(|i| {
                        i.pointer.any_down()
                            || i.pointer.hover_pos().is_some_and(|pos| {
                                self.storage_table_rect
                                    .is_some_and(|rect| rect.contains(pos))
                            })
                    }))
        {
            return;
        }
        if self
            .model
            .apply_storage(std::mem::take(&mut self.pending_storage), self.language)
        {
            ctx.request_repaint();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;
    use crate::state::sort::SortKey;
    use crate::state::startup::BulkAction;
    use crate::ui::update::UpdatePhase;
    use crate::worker::icons::{IconRequest, IconResult, IconService};
    use crate::worker::StartupMutationFailure;
    use rbu_core::{AppEntry, AppSource, StartupEntry, StartupListing};

    fn test_app(ctx: &egui::Context) -> (RbuApp, std::sync::mpsc::Sender<GuiEvent>) {
        let (app, event_tx, _command_rx) = test_app_with_commands(ctx);
        (app, event_tx)
    }

    fn test_app_with_commands(
        ctx: &egui::Context,
    ) -> (
        RbuApp,
        std::sync::mpsc::Sender<GuiEvent>,
        std::sync::mpsc::Receiver<GuiCommand>,
    ) {
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        let (event_tx, event_rx) = std::sync::mpsc::channel::<GuiEvent>();
        let (requests, _request_rx) = std::sync::mpsc::channel::<IconRequest>();
        let (_result_tx, results) = std::sync::mpsc::channel::<IconResult>();
        let (_update_tx, update_rx) = std::sync::mpsc::channel::<crate::update::CheckResult>();
        let app = RbuApp {
            model: Default::default(),
            theme: ThemeSetting::System,
            pending_theme: None,
            language: Default::default(),
            pending_language: None,
            search_engine: Default::default(),
            tab: Tab::Applications,
            pending_restore: None,
            command_tx,
            event_rx,
            icons: Default::default(),
            icon_service: IconService { requests, results },
            update_rx,
            update: None,
            update_ui: Default::default(),
            app_icon: ctx.load_texture(
                "test-app-icon",
                egui::ColorImage::from_rgba_unmultiplied([1, 1], &[255, 255, 255, 255]),
                egui::TextureOptions::LINEAR,
            ),
            persist: None,
            history: None,
            history_ui: Default::default(),
            settings_dirty: false,
            applied_theme: None,
            applied_dark: None,
            scanning: false,
            scan_cancel: rbu_core::CancellationToken::new(),
            engine_ready: false,
            exit: crate::app::ExitChoice::Stay,
            worker_lost: false,
            elevated: false,
            warnings: Vec::new(),
            settings_recoverable: false,
            settings_recovery_armed: false,
            settings_warning: None,
            history_recovery_armed: false,
            history_warning: None,
            provider_failures: Vec::new(),
            status: None,
            startup: Default::default(),
            wizard: Default::default(),
            tools: Default::default(),
            selected_popover: Default::default(),
            export: Default::default(),
            dead_registry: Default::default(),
            apps_loaded: false,
            note_editor: None,
            quiet_edit: Default::default(),
            search_id: egui::Id::new("rbu-app-search"),
            focus_search: false,
            show_treemap: true,
            treemap_scale: Default::default(),
            treemap_hide_games: false,
            wizard_prefs: Default::default(),
            sidebar_width: crate::state::settings::SIDEBAR_WIDTH_DEFAULT,
            sidebar_collapsed: false,
            inspector_width: crate::state::settings::INSPECTOR_WIDTH_DEFAULT,
            classic_bcu_row_tint: false,
            custom_portable_folders: Vec::new(),
            settings_modal_open: false,
            inspector_last_app: None,
            treemap_height: crate::state::settings::TREEMAP_HEIGHT_DEFAULT,
            treemap_panel_height: 0.0,
            group_by: GroupBy::default(),
            collapsed_groups: BTreeSet::new(),
            column_visibility: ColumnVisibility::default(),
            column_order: ColumnOrder::default(),
            hover_sync: HoverSync::default(),
            flat_rows: crate::state::grouping::FlatRowsCache::default(),
            enrichment_active: false,
            enrichment_generation: 0,
            pending_storage: Vec::new(),
            storage_table_rect: None,
            storage_map_rect: None,
            windows_features_loading: false,
            windows_updates_loading: false,
            windows_features_loaded: false,
            windows_updates_loaded: false,
            treemap: Default::default(),
            scroll_to_focused: None,
            window: None,
            window_dirty_at: None,
            target_drag_active: false,
            portable_folder_dialog_open: false,
            parallel_non_msi: 1,
            pre_uninstall_command: String::new(),
            post_uninstall_command: String::new(),
            flash_taskbar: true,
            completion_chime: false,
            onboarding_completed: true,
            onboarding: Default::default(),
            preset_modal: Default::default(),
            preset_dialog_open: false,
            window_handle: 0,
            queue_dry_run: false,
            completion_notified: false,
            pending_target: None,
            context_menu_enabled: false,
            quarantine_leftovers: true,
            run_as_admin_by_default: false,
            revealed: true,
            started_at: Instant::now(),
            inspector_partial_requested: None,
            fixture: false,
        };
        (app, event_tx, command_rx)
    }

    #[test]
    fn signature_verification_failed_clears_verifying_and_sets_error() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.model.mark_verifying("app-1");
        event_tx
            .send(GuiEvent::SignatureVerificationFailed {
                app_id: "app-1".to_owned(),
                message: "No local uninstaller executable was found for App".to_owned(),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.model.is_verifying("app-1"));
        let status = app.status.as_ref().expect("the failure sets a status");
        assert!(status.error);
        assert_eq!(
            status.text,
            "No local uninstaller executable was found for App"
        );
    }

    #[test]
    fn operation_failed_clears_update_history_and_verifying_busy_state() {
        for phase in [
            UpdatePhase::Downloading {
                downloaded: 1,
                total: 2,
            },
            UpdatePhase::Verifying,
        ] {
            let ctx = egui::Context::default();
            let (mut app, event_tx) = test_app(&ctx);
            app.model.mark_verifying("app-1");
            app.update_ui.phase = phase;
            app.history_ui.restoring = true;
            event_tx
                .send(GuiEvent::OperationFailed(
                    "Another operation is running".to_owned(),
                ))
                .unwrap();
            app.drain_events(&ctx);
            assert!(
                matches!(&app.update_ui.phase, UpdatePhase::Failed(message) if message == "Another operation is running"),
                "a busy update phase must fail, not spin forever"
            );
            assert!(!app.history_ui.restoring);
            assert!(app.model.verifying.is_empty());
            let status = app.status.as_ref().expect("the failure sets a status");
            assert!(status.error);
            assert_eq!(status.text, "Another operation is running");
        }
    }

    #[test]
    fn operation_failed_leaves_settled_update_phases_alone() {
        for phase in [
            UpdatePhase::Idle,
            UpdatePhase::Failed("earlier failure".to_owned()),
        ] {
            let was_idle = matches!(phase, UpdatePhase::Idle);
            let ctx = egui::Context::default();
            let (mut app, event_tx) = test_app(&ctx);
            app.update_ui.phase = phase;
            event_tx
                .send(GuiEvent::OperationFailed(
                    "Another operation is running".to_owned(),
                ))
                .unwrap();
            app.drain_events(&ctx);
            assert_eq!(matches!(app.update_ui.phase, UpdatePhase::Idle), was_idle);
            if let UpdatePhase::Failed(message) = &app.update_ui.phase {
                assert_eq!(message, "earlier failure");
            }
            assert!(app.status.as_ref().expect("error status").error);
        }
    }

    #[test]
    fn operation_failed_clears_other_transient_busy_flags() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.wizard.cleanup_pending = true;
        app.tools.program_files.scanning = true;
        app.tools.restore.busy = true;
        app.startup.loading = true;
        app.startup.busy = true;
        app.startup.batch_pending = true;
        app.scanning = true;
        app.wizard.leftover_scanning = true;
        event_tx
            .send(GuiEvent::OperationFailed(
                "Another operation is running".to_owned(),
            ))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.wizard.cleanup_pending);
        assert!(app.wizard.error.is_some());
        assert!(!app.tools.program_files.scanning);
        assert!(app.tools.program_files.error.is_some());
        assert!(!app.tools.restore.busy);
        assert!(app.tools.restore.result.is_some());
        assert!(!app.startup.loading);
        assert!(!app.startup.busy);
        assert!(!app.startup.batch_pending);
        assert!(app.startup.error.is_some());
        assert!(!app.scanning);
        assert!(!app.wizard.leftover_scanning);
    }

    #[test]
    fn ready_event_preserves_early_user_edits() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        let dir = tempfile::tempdir().unwrap();
        // Edits made on the first frames, before the worker reports Ready.
        app.theme = ThemeSetting::Light;
        app.tab = Tab::Hidden;
        app.model.filters.unsigned_only = true;
        app.model.sort.key = SortKey::Size;
        app.show_treemap = false;
        event_tx
            .send(GuiEvent::Ready {
                state_path: dir.path().join("gui-state.json"),
                warnings: vec!["heads up".to_owned()],
                elevated: true,
                settings_recoverable: false,
                settings_warning: None,
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.engine_ready);
        assert!(app.persist.is_some());
        assert!(app.elevated);
        assert_eq!(app.warnings, vec!["heads up".to_owned()]);
        assert_eq!(app.theme, ThemeSetting::Light);
        assert_eq!(app.tab, Tab::Hidden);
        assert!(app.model.filters.unsigned_only);
        assert_eq!(app.model.sort.key, SortKey::Size);
        assert!(!app.show_treemap);
    }

    #[test]
    fn settings_recovery_consent_cancel_and_backup_flow() {
        use crate::app::views::RecoveryAction;
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(&path, b"{not valid json").unwrap();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let warning = "Could not parse GUI settings".to_owned();
        event_tx
            .send(GuiEvent::Ready {
                state_path: path.clone(),
                warnings: vec![warning.clone()],
                elevated: false,
                settings_recoverable: true,
                settings_warning: Some(warning.clone()),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.settings_recoverable);
        assert_eq!(app.warnings, vec![warning.clone()]);

        // Consent: arming alone sends nothing and Cancel keeps the original.
        app.handle_recovery_action(RecoveryAction::ArmSettings);
        assert!(app.settings_recovery_armed);
        assert!(command_rx.try_recv().is_err());
        app.handle_recovery_action(RecoveryAction::CancelSettings);
        assert!(!app.settings_recovery_armed);
        assert!(command_rx.try_recv().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{not valid json");

        app.handle_recovery_action(RecoveryAction::ArmSettings);
        app.handle_recovery_action(RecoveryAction::ConfirmSettings);
        assert!(!app.settings_recovery_armed);
        let (state, backup) = match command_rx.try_recv().expect("confirmed recovery command") {
            GuiCommand::RecoverSettings { state } => {
                let backup =
                    crate::state::settings::recover_corrupt_state(&path, &state, UiLanguage::En)
                        .expect("recover corrupt settings");
                assert_eq!(std::fs::read(&backup).unwrap(), b"{not valid json");
                (state, backup)
            }
            _ => panic!("expected RecoverSettings"),
        };
        app.settings_dirty = true;
        event_tx
            .send(GuiEvent::SettingsRecovered(Ok(backup.clone())))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.settings_dirty);
        assert!(!app.settings_recoverable);
        assert!(app.settings_warning.is_none());
        assert!(app.warnings.is_empty());
        assert!(app
            .status
            .as_ref()
            .is_some_and(|status| !status.error && status.text.contains("backup")));

        // Saving settings works again after recovery.
        let mut next = state;
        next.quiet = !next.quiet;
        crate::state::settings::save_state(&path, &next, UiLanguage::En)
            .expect("save after recovery");
        assert_eq!(
            crate::state::settings::load_state(&path, UiLanguage::En).state,
            next
        );
    }

    #[test]
    fn history_recovery_consent_cancel_and_reload_flow() {
        use crate::app::views::RecoveryAction;
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        std::fs::write(&path, b"corrupt-history").unwrap();
        let loaded = crate::state::history::load_history(&path, UiLanguage::En);
        let warning = loaded.warning.clone().expect("parse warning");
        let history = UninstallHistory::from_loaded(path.clone(), loaded);
        assert!(history.recoverable());
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        event_tx
            .send(GuiEvent::HistoryLoaded {
                history,
                backups: std::collections::BTreeMap::new(),
                quarantines: crate::state::history::QuarantineCache::default(),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app
            .history
            .as_ref()
            .is_some_and(UninstallHistory::recoverable));
        assert!(app.warnings.contains(&warning));

        app.handle_recovery_action(RecoveryAction::ArmHistory);
        assert!(app.history_recovery_armed);
        app.handle_recovery_action(RecoveryAction::CancelHistory);
        assert!(!app.history_recovery_armed);
        assert!(command_rx.try_recv().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"corrupt-history");

        app.handle_recovery_action(RecoveryAction::ArmHistory);
        app.handle_recovery_action(RecoveryAction::ConfirmHistory);
        assert!(matches!(
            command_rx.try_recv().expect("confirmed recovery command"),
            GuiCommand::RecoverHistory
        ));
        let backup = {
            let mut loaded = UninstallHistory::from_loaded(
                path.clone(),
                crate::state::history::load_history(&path, UiLanguage::En),
            );
            loaded.recover_corrupt().expect("recover corrupt history")
        };
        assert_eq!(std::fs::read(&backup).unwrap(), b"corrupt-history");
        let reloaded = UninstallHistory::from_loaded(
            path.clone(),
            crate::state::history::load_history(&path, UiLanguage::En),
        );
        event_tx
            .send(GuiEvent::HistoryLoaded {
                history: reloaded,
                backups: std::collections::BTreeMap::new(),
                quarantines: crate::state::history::QuarantineCache::default(),
            })
            .unwrap();
        event_tx
            .send(GuiEvent::HistoryRecovered(Ok(backup)))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app
            .history
            .as_ref()
            .is_some_and(UninstallHistory::recoverable));
        assert!(!app.warnings.contains(&warning));
        assert!(app.history_warning.is_none());
        assert!(app
            .status
            .as_ref()
            .is_some_and(|status| !status.error && status.text.contains("backup")));
        assert!(app
            .history
            .as_mut()
            .unwrap()
            .record(vec![UninstallHistoryEntry::default()])
            .is_ok());
    }

    #[test]
    fn registry_backup_restored_error_clears_restoring() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.history_ui.restoring = true;
        event_tx
            .send(GuiEvent::RegistryBackupRestored(Err("boom".to_owned())))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.history_ui.restoring);
        let status = app.status.as_ref().expect("the failure sets a status");
        assert!(status.error);
        assert_eq!(status.text, "boom");
    }

    #[test]
    fn batch_finished_unlocks_and_sets_status() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.startup.loading = true;
        app.startup.busy = true;
        app.startup.batch_pending = true;
        event_tx
            .send(GuiEvent::StartupBatchFinished {
                listing: StartupListing::default(),
                action: BulkAction::Enable,
                succeeded: 2,
                failures: Vec::new(),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.startup.loading);
        assert!(!app.startup.busy);
        assert!(!app.startup.batch_pending);
        assert!(app.startup.error.is_none());
        let status = app.status.as_ref().expect("the batch sets a status");
        assert!(!status.error);
        assert_eq!(status.text, "Enabled 2");
    }

    #[test]
    fn startup_mixed_delete_keeps_failed_name_visible_in_review() {
        let ctx = egui::Context::default();
        let (mut app, tx, _rx) = test_app_with_commands(&ctx);
        tx.send(GuiEvent::StartupBatchFinished {
            listing: StartupListing::default(),
            action: BulkAction::Delete,
            succeeded: 1,
            failures: vec![StartupMutationFailure {
                id: "bad".into(),
                name: "Stale entry".into(),
                message: "Still present".into(),
            }],
        })
        .unwrap();
        tx.send(GuiEvent::StartupReview(Some("Deleted entry".into())))
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.wizard.open);
        assert!(app
            .wizard
            .startup_error
            .as_deref()
            .unwrap()
            .contains("Stale entry"));
    }

    #[test]
    fn batch_with_failures_aggregates_every_failure_and_sets_startup_error() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.startup.busy = true;
        app.startup.batch_pending = true;
        event_tx
            .send(GuiEvent::StartupBatchFinished {
                listing: StartupListing::default(),
                action: BulkAction::Disable,
                succeeded: 1,
                failures: vec![
                    StartupMutationFailure {
                        id: "alpha".to_owned(),
                        name: "Alpha".to_owned(),
                        message: "startup error 5: denied — run elevated for machine-wide entries"
                            .to_owned(),
                    },
                    StartupMutationFailure {
                        id: "beta".to_owned(),
                        name: "Beta".to_owned(),
                        message: "startup error 42: boom".to_owned(),
                    },
                ],
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.startup.busy);
        assert!(!app.startup.batch_pending);
        let error = app
            .startup
            .error
            .as_ref()
            .expect("aggregated startup error");
        assert!(error.contains("Disabled 1 succeeded, 2 failed"), "{error}");
        assert!(error.contains("Alpha: startup error 5: denied"), "{error}");
        assert!(error.contains("Beta: startup error 42: boom"), "{error}");
        let status = app.status.as_ref().expect("the failure sets a status");
        assert!(status.error);
        assert_eq!(&status.text, error);
    }

    #[test]
    fn busy_stays_true_until_completion_event() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.startup.busy = true;
        app.startup.batch_pending = true;
        event_tx
            .send(GuiEvent::StartupLoaded(StartupListing::default()))
            .unwrap();
        app.drain_events(&ctx);
        assert!(
            app.startup.busy && app.startup.batch_pending,
            "a stray listing must not unlock a pending batch"
        );
        assert!(app.startup.listing.is_some());
        event_tx
            .send(GuiEvent::StartupBatchFinished {
                listing: StartupListing::default(),
                action: BulkAction::Enable,
                succeeded: 1,
                failures: Vec::new(),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.startup.busy);
        assert!(!app.startup.batch_pending);
    }

    #[test]
    fn update_failed_moves_busy_phase_to_failed() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.update_ui.phase = UpdatePhase::Verifying;
        event_tx
            .send(GuiEvent::UpdateFailed("verification failed".to_owned()))
            .unwrap();
        app.drain_events(&ctx);
        assert!(
            matches!(&app.update_ui.phase, UpdatePhase::Failed(message) if message == "verification failed")
        );
    }

    #[test]
    fn startup_uninstall_only_reviews_the_linked_app() {
        let ctx = egui::Context::default();
        let (mut app, _tx, commands) = test_app_with_commands(&ctx);
        app.scanning = false;
        app.model.set_apps(
            vec![
                AppEntry::new("one", "First", AppSource::Registry),
                AppEntry::new("two", "Second", AppSource::Registry),
            ],
            UiLanguage::En,
        );
        app.model
            .selected
            .extend(["one".to_owned(), "two".to_owned()]);
        app.apply_startup_actions(
            &ctx,
            vec![crate::ui::startup::StartupAction::UninstallApp {
                app_id: "two".into(),
            }],
        );
        assert!(app.wizard.open);
        assert_eq!(app.wizard.step, crate::state::wizard::WizardStep::Review);
        assert_eq!(app.wizard.apps.len(), 1);
        assert_eq!(app.wizard.apps[0].id, "two");
        assert_eq!(app.model.selected.len(), 2);
        assert!(commands.try_recv().is_err());
    }

    fn startup_entry(name: &str, command: &str, enabled: bool) -> StartupEntry {
        StartupEntry::new(
            name,
            command,
            rbu_core::StartupSource::Run,
            rbu_core::StartupScope::User,
            enabled,
            format!(r"run:user:{name}"),
        )
    }

    #[test]
    fn size_order_changes_once_after_scan_and_pointer_leaves_table() {
        let ctx = egui::Context::default();
        let (mut app, _tx) = test_app(&ctx);
        let mut a = AppEntry::new("a", "A", AppSource::Registry);
        a.estimated_size_bytes = Some(1);
        let mut b = AppEntry::new("b", "B", AppSource::Registry);
        b.estimated_size_bytes = Some(2);
        app.model.sort.key = SortKey::Size;
        app.model.sort.ascending = true;
        app.model.set_apps(vec![a, b], UiLanguage::En);
        app.model.toggle_selection("a", UiLanguage::En);
        app.enrichment_active = true;
        app.pending_storage.push((
            "a".into(),
            rbu_core::model::DiskUsage {
                program: 10,
                ..Default::default()
            },
        ));
        app.flush_storage(&ctx);
        assert_eq!(app.model.filtered_indices, vec![0, 1]);
        app.enrichment_active = false;
        app.storage_table_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(100., 100.),
        ));
        let _ = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::PointerMoved(egui::pos2(10., 10.))],
                ..Default::default()
            },
            |_| app.flush_storage(&ctx),
        );
        assert_eq!(app.model.filtered_indices, vec![0, 1]);
        let _ = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::PointerMoved(egui::pos2(120., 120.))],
                ..Default::default()
            },
            |_| app.flush_storage(&ctx),
        );
        assert_eq!(app.model.filtered_indices, vec![1, 0]);
        assert!(app.model.selected.contains("a"));
        assert!(app.pending_storage.is_empty());
    }

    #[test]
    fn deferred_storage_applies_after_view_switch_or_treemap_close() {
        let ctx = egui::Context::default();
        let (mut app, _tx) = test_app(&ctx);
        let mut a = AppEntry::new("a", "A", AppSource::Registry);
        a.estimated_size_bytes = Some(1);
        app.model.sort.key = SortKey::Size;
        app.model.set_apps(vec![a], UiLanguage::En);
        app.pending_storage.push((
            "a".into(),
            rbu_core::model::DiskUsage {
                program: 10,
                ..Default::default()
            },
        ));
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100., 100.));
        app.storage_table_rect = Some(rect);
        app.storage_map_rect = Some(rect);
        let _ = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::PointerMoved(egui::pos2(10., 10.))],
                ..Default::default()
            },
            |_| app.flush_storage(&ctx),
        );
        assert!(!app.pending_storage.is_empty());
        assert_eq!(
            app.model.app("a").unwrap().footprint_bytes(),
            Some(1),
            "the batch waits while the pointer hovers the table"
        );
        // draw() clears both rects before rendering the next view; a tab
        // switch or a closed treemap therefore lets the held batch apply.
        app.storage_table_rect = None;
        app.storage_map_rect = None;
        let _ = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::PointerMoved(egui::pos2(10., 10.))],
                ..Default::default()
            },
            |_| app.flush_storage(&ctx),
        );
        assert!(app.pending_storage.is_empty());
        assert_eq!(app.model.app("a").unwrap().footprint_bytes(), Some(10));
    }

    #[test]
    fn stale_enrichment_events_are_ignored_and_current_generation_applies() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.certificate_status = rbu_core::CertificateStatus::Unchecked;
        let mut beta = AppEntry::new("beta", "Beta", AppSource::Registry);
        beta.certificate_status = rbu_core::CertificateStatus::Unchecked;
        app.model.set_apps(vec![alpha, beta], UiLanguage::En);
        app.model.mark_verifying("beta");

        event_tx
            .send(GuiEvent::EnrichmentStarted { generation: 4 })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.enrichment_active);
        assert_eq!(app.enrichment_generation, 4);

        // Stale-generation results leave the model untouched.
        event_tx
            .send(GuiEvent::EnrichmentSignature {
                app_id: "alpha".to_owned(),
                generation: 3,
                info: rbu_core::SignatureInfo::from(rbu_core::CertificateStatus::Valid),
            })
            .unwrap();
        event_tx
            .send(GuiEvent::EnrichmentSizes {
                generation: 3,
                sizes: vec![(
                    "alpha".to_owned(),
                    rbu_core::model::DiskUsage {
                        program: 9_999,
                        ..Default::default()
                    },
                )],
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(
            app.model.app("alpha").unwrap().certificate_status,
            rbu_core::CertificateStatus::Unchecked
        );
        assert_eq!(app.model.app("alpha").unwrap().footprint_bytes(), None);
        assert_eq!(app.model.visible_total_bytes(), 0);

        // Matching-generation results apply incrementally.
        event_tx
            .send(GuiEvent::EnrichmentSignature {
                app_id: "alpha".to_owned(),
                generation: 4,
                info: rbu_core::SignatureInfo::from(rbu_core::CertificateStatus::Valid),
            })
            .unwrap();
        event_tx
            .send(GuiEvent::EnrichmentSizes {
                generation: 4,
                sizes: vec![(
                    "alpha".to_owned(),
                    rbu_core::model::DiskUsage {
                        program: 4_096,
                        ..Default::default()
                    },
                )],
            })
            .unwrap();
        event_tx
            .send(GuiEvent::EnrichmentSignatureFailed {
                app_id: "beta".to_owned(),
                generation: 4,
                message: "No local uninstaller executable".to_owned(),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(
            app.model.app("alpha").unwrap().certificate_status,
            rbu_core::CertificateStatus::Valid
        );
        assert_eq!(
            app.model.app("alpha").unwrap().footprint_bytes(),
            Some(4_096)
        );
        assert_eq!(app.model.visible_total_bytes(), 4_096);
        assert!(
            app.model.is_verifying("beta"),
            "diagnostic background failure must not clear the manual spinner"
        );
        assert!(app.status.is_none(), "background diagnostics never toast");

        // Stale completion does not end the active generation; the matching one does.
        event_tx
            .send(GuiEvent::EnrichmentFinished { generation: 3 })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.enrichment_active);
        event_tx
            .send(GuiEvent::EnrichmentFinished { generation: 4 })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.enrichment_active);
    }

    #[test]
    fn enrichment_active_clears_on_rescan_start_and_worker_disconnect() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        event_tx
            .send(GuiEvent::EnrichmentStarted { generation: 1 })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.enrichment_active);

        event_tx.send(GuiEvent::ScanStarted).unwrap();
        app.drain_events(&ctx);
        assert!(
            !app.enrichment_active,
            "a rescan cancels the previous generation's indicator immediately"
        );

        event_tx
            .send(GuiEvent::EnrichmentStarted { generation: 2 })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.enrichment_active);
        drop(event_tx);
        app.drain_events(&ctx);
        assert!(
            !app.enrichment_active,
            "a dead worker must not leave the 100ms repaint loop running"
        );
    }

    #[test]
    fn warnings_deduplicate_within_one_inventory_only() {
        let ctx = egui::Context::default();
        let (mut app, tx) = test_app(&ctx);
        let failure = |name: &str| rbu_core::ProviderFailure {
            provider: name.into(),
            message: "busy".into(),
        };
        let report = |failures| rbu_core::DiscoveryReport {
            apps: vec![],
            failures,
        };
        tx.send(GuiEvent::AppsLoaded(report(vec![
            failure("A"),
            failure("A"),
        ])))
        .unwrap();
        for _ in 0..2 {
            tx.send(GuiEvent::WindowsComponentsLoaded {
                source: AppSource::WindowsFeature,
                report: report(vec![failure("A"), failure("B")]),
            })
            .unwrap();
        }
        app.drain_events(&ctx);
        assert_eq!(app.provider_failures, vec![failure("A"), failure("B")]);
        tx.send(GuiEvent::ScanStarted).unwrap();
        tx.send(GuiEvent::AppsLoaded(report(vec![failure("A")])))
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.provider_failures, vec![failure("A")]);
        app.warn_once("configuration".into());
        app.warn_once("configuration".into());
        assert_eq!(app.warnings, ["configuration"]);
    }

    #[test]
    fn apps_loaded_prefetches_startup_once_and_tab_switch_does_not_double_load() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        app.engine_ready = true;
        app.scanning = true;
        let mut acme = AppEntry::new("app-acme", "Acme", AppSource::Registry);
        acme.install_location = Some(std::path::PathBuf::from(r"C:\Apps\Acme"));
        event_tx
            .send(GuiEvent::AppsLoaded(rbu_core::DiscoveryReport {
                apps: vec![acme],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.startup.loading, "AppsLoaded starts the Boot prefetch");
        assert!(matches!(command_rx.try_recv(), Ok(GuiCommand::LoadStartup)));

        // Switching to Startup while the prefetch is in flight must not send a
        // second LoadStartup command.
        app.change_tab(Tab::Startup);
        app.drain_events(&ctx);
        assert!(command_rx.try_recv().is_err());

        let listing = StartupListing {
            entries: vec![
                startup_entry("Acme", r"C:\Apps\Acme\acme.exe", false),
                startup_entry("Acme Tray", r"C:\Apps\Acme\tray.exe", true),
            ],
            failures: Vec::new(),
        };
        event_tx.send(GuiEvent::StartupLoaded(listing)).unwrap();
        app.drain_events(&ctx);
        assert!(!app.startup.loading);
        assert_eq!(
            app.model.startup_presence("app-acme"),
            crate::state::startup::StartupPresence::Enabled(1)
        );

        // Once the listing is loaded, switching tabs does not reload it either.
        app.change_tab(Tab::Applications);
        app.change_tab(Tab::Startup);
        assert!(command_rx.try_recv().is_err());
    }

    #[test]
    fn rescan_relinks_startup_presence_with_the_new_install_owner_index() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.engine_ready = true;
        let listing = StartupListing {
            entries: vec![startup_entry("NewApp", r"C:\Apps\NewApp\newapp.exe", true)],
            failures: Vec::new(),
        };
        event_tx.send(GuiEvent::StartupLoaded(listing)).unwrap();
        app.drain_events(&ctx);
        assert_eq!(
            app.model.startup_presence("app-new"),
            crate::state::startup::StartupPresence::None
        );

        let mut new_app = AppEntry::new("app-new", "NewApp", AppSource::Registry);
        new_app.install_location = Some(std::path::PathBuf::from(r"C:\Apps\NewApp"));
        event_tx
            .send(GuiEvent::AppsLoaded(rbu_core::DiscoveryReport {
                apps: vec![new_app],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(
            app.model.startup_presence("app-new"),
            crate::state::startup::StartupPresence::Enabled(1),
            "AppsLoaded rebuilds owners and re-links the already-loaded listing"
        );
    }

    #[test]
    fn startup_toggle_and_delete_refresh_app_boot_links() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        let mut acme = AppEntry::new("app-acme", "Acme", AppSource::Registry);
        acme.install_location = Some(std::path::PathBuf::from(r"C:\Apps\Acme"));
        event_tx
            .send(GuiEvent::AppsLoaded(rbu_core::DiscoveryReport {
                apps: vec![acme],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);

        let first = startup_entry("Acme One", r"C:\Apps\Acme\one.exe", true);
        let second = startup_entry("Acme Two", r"C:\Apps\Acme\two.exe", false);
        let listing = StartupListing {
            entries: vec![first.clone(), second.clone()],
            failures: Vec::new(),
        };
        event_tx
            .send(GuiEvent::StartupLoaded(listing.clone()))
            .unwrap();
        app.drain_events(&ctx);
        let links = app
            .model
            .startup_links()
            .app_links("app-acme")
            .expect("both entries resolve to Acme");
        assert_eq!(links.entries.len(), 2);
        assert_eq!(links.pill_label, "On (2)");
        assert_eq!(
            links.presence,
            crate::state::startup::StartupPresence::Enabled(1)
        );
        assert_eq!(
            app.model.startup_links().owner_for_entry(&first.id),
            Some(("app-acme", "Acme"))
        );
        assert_eq!(
            app.model.startup_links().owner_for_entry(&second.id),
            Some(("app-acme", "Acme"))
        );

        let mut toggled = listing.clone();
        toggled.entries[0].enabled = false;
        event_tx
            .send(GuiEvent::StartupBatchFinished {
                listing: toggled,
                action: BulkAction::Disable,
                succeeded: 1,
                failures: Vec::new(),
            })
            .unwrap();
        app.drain_events(&ctx);
        let links = app
            .model
            .startup_links()
            .app_links("app-acme")
            .expect("links survive the toggle");
        assert_eq!(
            links.presence,
            crate::state::startup::StartupPresence::Disabled
        );
        assert_eq!(links.pill_label, "Off (2)");

        event_tx
            .send(GuiEvent::StartupBatchFinished {
                listing: StartupListing {
                    entries: vec![second.clone()],
                    failures: Vec::new(),
                },
                action: BulkAction::Delete,
                succeeded: 1,
                failures: Vec::new(),
            })
            .unwrap();
        app.drain_events(&ctx);
        let links = app
            .model
            .startup_links()
            .app_links("app-acme")
            .expect("one linked row remains");
        assert_eq!(links.entries.len(), 1);
        assert_eq!(links.pill_label, "Off");
        assert!(app
            .model
            .startup_links()
            .owner_for_entry(&first.id)
            .is_none());

        event_tx
            .send(GuiEvent::StartupBatchFinished {
                listing: StartupListing::default(),
                action: BulkAction::Delete,
                succeeded: 1,
                failures: Vec::new(),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(app.model.startup_links().app_links("app-acme").is_none());
        assert_eq!(
            app.model.startup_presence("app-acme"),
            crate::state::startup::StartupPresence::None
        );
        assert!(app.model.startup_links().is_empty());
    }

    #[test]
    fn boot_pill_action_jumps_to_startup_relaxes_filters_and_scrolls() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        let temp = tempfile::tempdir().unwrap();
        let install = temp.path().join("Acme");
        std::fs::create_dir_all(&install).unwrap();
        let main_exe = install.join("main.exe");
        let tray_exe = install.join("tray.exe");
        std::fs::write(&main_exe, b"main").unwrap();
        std::fs::write(&tray_exe, b"tray").unwrap();
        let mut acme = AppEntry::new("app-acme", "Acme", AppSource::Registry);
        acme.install_location = Some(install);
        event_tx
            .send(GuiEvent::AppsLoaded(rbu_core::DiscoveryReport {
                apps: vec![acme],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);
        let first = startup_entry("Acme Main", &main_exe.display().to_string(), true);
        let second = startup_entry("Acme Tray", &tray_exe.display().to_string(), false);
        event_tx
            .send(GuiEvent::StartupLoaded(StartupListing {
                entries: vec![first.clone(), second],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);
        let primary = app
            .model
            .startup_links()
            .app_links("app-acme")
            .and_then(|links| links.primary_entry_id())
            .map(str::to_owned)
            .expect("Boot pill has a primary entry");
        assert_eq!(primary, first.id, "first enabled entry wins the jump");

        app.tab = Tab::Applications;
        app.startup.query = "no-such-startup".to_owned();
        app.startup.filters = crate::state::startup::StartupFilters {
            enabled: Some(false),
            warnings_only: true,
            scope: Some(rbu_core::StartupScope::Machine),
            sources: 1
                << crate::state::startup::startup_source_index(
                    rbu_core::StartupSource::StartupFolder,
                ),
        };
        app.apply_actions(
            &ctx,
            vec![crate::ui::table::RowAction::OpenStartupEntry(
                primary.clone(),
            )],
        );

        assert_eq!(app.tab, Tab::Startup);
        assert!(app.startup.query.is_empty());
        assert_eq!(
            app.startup.filters,
            crate::state::startup::StartupFilters::default()
        );
        assert_eq!(app.startup.focused.as_deref(), Some(primary.as_str()));
        assert_eq!(app.startup.scroll_to.as_deref(), Some(primary.as_str()));
        assert_eq!(app.startup.focused_row(UiLanguage::En), Some(0));
        assert!(app.startup.focused_entry().is_some());
        let status = app.status.as_ref().expect("the jump updates the status");
        assert!(!status.error);
        assert!(status.text.contains("Acme Main"));
        assert!(status.text.contains("cleared filters"));
    }

    #[test]
    fn startup_app_action_jumps_to_apps_relaxes_conflicts_and_scrolls() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        let mut acme = AppEntry::new("app-acme", "Acme", AppSource::Registry);
        acme.install_location = Some(std::path::PathBuf::from(r"C:\Apps\Acme"));
        let other = AppEntry::new("app-other", "Other", AppSource::Msi);
        event_tx
            .send(GuiEvent::AppsLoaded(rbu_core::DiscoveryReport {
                apps: vec![acme, other],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);
        let linked = startup_entry("Acme", r"C:\Apps\Acme\acme.exe", false);
        event_tx
            .send(GuiEvent::StartupLoaded(StartupListing {
                entries: vec![linked],
                failures: Vec::new(),
            }))
            .unwrap();
        app.drain_events(&ctx);

        app.tab = Tab::Startup;
        app.model.search = "no-such-app".to_owned();
        app.model.filters = crate::state::filters::Filters {
            sources: vec![AppSource::Msi],
            drives: vec!['Z'],
            unsigned_only: true,
            show_store: false,
            show_orphaned: false,
            ..crate::state::filters::Filters::default()
        };
        app.model.recompute(UiLanguage::En);
        assert!(app.model.row_index("app-acme").is_none());

        app.apply_startup_actions(
            &ctx,
            vec![crate::ui::startup::StartupAction::GoToApp {
                app_id: "app-acme".to_owned(),
            }],
        );

        assert_eq!(app.tab, Tab::Applications);
        assert_eq!(app.model.focused.as_deref(), Some("app-acme"));
        let request = app
            .scroll_to_focused
            .as_ref()
            .expect("the jump requests a scroll");
        assert_eq!(request.id, "app-acme");
        assert!(request.align.is_some(), "explicit jumps center the row");
        assert!(app.model.search.is_empty());
        assert!(app.model.filters.sources.is_empty());
        assert!(app.model.filters.drives.is_empty());
        assert!(!app.model.filters.unsigned_only);
        assert!(
            !app.model.filters.show_store && !app.model.filters.show_orphaned,
            "filters that did not hide the target stay untouched"
        );
        assert!(app.model.row_index("app-acme").is_some());
        let status = app.status.as_ref().expect("the jump updates the status");
        assert!(!status.error);
        assert!(status.text.contains("Acme"));
        assert!(status.text.contains("cleared filters"));
    }

    #[test]
    fn window_target_selects_focuses_and_never_uninstalls() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let mut acme = AppEntry::new("app-acme", "Acme", AppSource::Registry);
        acme.install_location = Some(std::path::PathBuf::from(r"C:\Apps\Acme"));
        app.model.set_apps(vec![acme], UiLanguage::En);
        app.target_drag_active = true;
        event_tx
            .send(GuiEvent::WindowTargetResolved {
                result: Ok(crate::worker::ResolvedTarget {
                    app_id: Some("app-acme".to_owned()),
                    exe_path: std::path::PathBuf::from(r"C:\Apps\Acme\acme.exe"),
                    title: "Acme".to_owned(),
                }),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.target_drag_active);
        assert_eq!(app.tab, Tab::Applications);
        assert_eq!(app.model.focused.as_deref(), Some("app-acme"));
        assert!(app.model.selected.contains("app-acme"));
        assert!(app.scroll_to_focused.is_some());
        assert!(
            command_rx.try_recv().is_err(),
            "a matched window must never auto-uninstall or send a worker command"
        );
    }

    #[test]
    fn window_target_without_match_sets_a_status_error() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        event_tx
            .send(GuiEvent::WindowTargetResolved {
                result: Ok(crate::worker::ResolvedTarget {
                    app_id: None,
                    exe_path: std::path::PathBuf::from(r"C:\Unknown\app.exe"),
                    title: "Unknown".to_owned(),
                }),
            })
            .unwrap();
        app.drain_events(&ctx);
        let status = app.status.as_ref().expect("no match sets a status");
        assert!(status.error);
        assert!(status.text.contains("No installed app matches"));
        assert!(status.text.contains("Unknown"));
    }

    #[test]
    fn dropped_targets_select_all_matches_and_report_unresolved() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.install_location = Some(std::path::PathBuf::from(r"C:\Portable\Alpha"));
        let mut beta = AppEntry::new("beta", "Beta", AppSource::Registry);
        beta.install_location = Some(std::path::PathBuf::from(r"C:\Portable\Beta"));
        app.model.set_apps(vec![alpha, beta], UiLanguage::En);
        event_tx
            .send(GuiEvent::DroppedTargetsResolved {
                app_ids: vec!["alpha".to_owned(), "beta".to_owned()],
                unresolved: vec![r"C:\Missing\broken.lnk (shortcut has no target)".to_owned()],
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.model.focused.as_deref(), Some("alpha"));
        assert!(app.model.selected.contains("alpha"));
        assert!(app.model.selected.contains("beta"));
        let status = app.status.as_ref().expect("multi-match status");
        assert!(
            status.text.contains("2 matching apps") || status.text.contains("2 matching app(s)")
        );
        assert!(status.text.contains("broken.lnk"));
        assert!(
            command_rx.try_recv().is_err(),
            "dropping paths never auto-uninstalls"
        );
    }

    #[test]
    fn portable_folder_event_dedupes_and_updates_the_worker() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        app.portable_folder_dialog_open = true;
        let folder = std::path::PathBuf::from(r"D:\Portable");
        let config = PortableFolderConfig::new(folder.clone());
        event_tx
            .send(GuiEvent::PortableFolderPicked(Some(folder.clone())))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.portable_folder_dialog_open);
        assert_eq!(app.custom_portable_folders, vec![config.clone()]);
        assert!(app.settings_dirty);
        match command_rx.try_recv() {
            Ok(GuiCommand::UpdatePortableFolders { folders, .. }) => {
                assert_eq!(folders, vec![config]);
            }
            _ => panic!("picking a folder must trigger an orphan rescan update"),
        }

        app.portable_folder_dialog_open = true;
        event_tx
            .send(GuiEvent::PortableFolderPicked(Some(folder)))
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.custom_portable_folders.len(), 1);
        assert!(command_rx.try_recv().is_err());

        app.portable_folder_dialog_open = true;
        app.target_drag_active = true;
        event_tx
            .send(GuiEvent::OperationFailed("busy".to_owned()))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.portable_folder_dialog_open);
        assert!(!app.target_drag_active);
    }

    #[test]
    fn completion_decision_fires_once_for_non_dry_run_and_never_for_dry_run() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, _command_rx) = test_app_with_commands(&ctx);
        app.flash_taskbar = true;
        app.completion_chime = false;

        let started = QueueEvent::Started {
            total: 1,
            dry_run: false,
        };
        assert!(app.completion_decision(&started).is_none());
        let failed_summary = rbu_core::QueueSummary {
            results: vec![rbu_core::QueueResult::new(
                "app",
                "App",
                rbu_core::InstallerType::Unknown,
                rbu_core::QueueItemStatus::Failed,
            )],
            aborted: false,
        };
        let finished = QueueEvent::Finished {
            summary: failed_summary,
        };
        let decision = app
            .completion_decision(&finished)
            .expect("a finished non-dry-run queue should notify");
        assert!(decision.flash);
        assert!(!decision.chime);
        assert!(
            app.completion_decision(&finished).is_none(),
            "the same Finished event must not alert twice"
        );

        let dry_started = QueueEvent::Started {
            total: 1,
            dry_run: true,
        };
        assert!(app.completion_decision(&dry_started).is_none());
        assert!(app.completion_decision(&finished).is_none());
        app.completion_decision(&started);
        assert!(app.completion_decision(&finished).is_some());
        drop(event_tx);
    }

    #[test]
    fn aborted_queue_never_alerts_while_completed_failed_run_still_alerts() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, _command_rx) = test_app_with_commands(&ctx);
        app.flash_taskbar = true;
        app.completion_chime = true;

        let started = QueueEvent::Started {
            total: 1,
            dry_run: false,
        };
        assert!(app.completion_decision(&started).is_none());
        let aborted = QueueEvent::Finished {
            summary: rbu_core::QueueSummary {
                results: vec![rbu_core::QueueResult::new(
                    "app",
                    "App",
                    rbu_core::InstallerType::Unknown,
                    rbu_core::QueueItemStatus::Cancelled,
                )],
                aborted: true,
            },
        };
        assert!(
            app.completion_decision(&aborted).is_none(),
            "a user-aborted queue must neither flash nor chime"
        );

        // The next normal run still alerts, including when some apps failed.
        assert!(app.completion_decision(&started).is_none());
        let finished = QueueEvent::Finished {
            summary: rbu_core::QueueSummary {
                results: vec![rbu_core::QueueResult::new(
                    "app",
                    "App",
                    rbu_core::InstallerType::Unknown,
                    rbu_core::QueueItemStatus::Failed,
                )],
                aborted: false,
            },
        };
        let decision = app
            .completion_decision(&finished)
            .expect("a completed run with partial failures must still alert");
        assert!(decision.flash && decision.chime);
        drop(event_tx);
    }

    #[test]
    fn aborted_force_and_appx_runs_never_flash_or_chime() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, _command_rx) = test_app_with_commands(&ctx);
        app.flash_taskbar = true;
        app.completion_chime = true;

        for (installer_type, name) in [
            (rbu_core::InstallerType::Unknown, "Force App"),
            (rbu_core::InstallerType::AppX, "Store App"),
        ] {
            assert!(app
                .completion_decision(&QueueEvent::Started {
                    total: 1,
                    dry_run: false,
                })
                .is_none());
            let aborted = QueueEvent::Finished {
                summary: rbu_core::QueueSummary {
                    results: vec![rbu_core::QueueResult::new(
                        "app",
                        name,
                        installer_type,
                        rbu_core::QueueItemStatus::Cancelled,
                    )],
                    aborted: true,
                },
            };
            assert!(
                app.completion_decision(&aborted).is_none(),
                "{name} abort must neither flash nor chime"
            );
        }
        drop(event_tx);
    }

    #[test]
    fn loaded_preset_opens_review_modal_and_never_auto_starts_uninstall() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        app.preset_dialog_open = true;
        event_tx
            .send(GuiEvent::PresetLoadFinished(Ok(Some(Box::new(
                crate::ui::presets_modal::LoadedPreset::from_rbul(
                    rbu_core::RbulPreset {
                        version: 1,
                        name: Some("Demo".into()),
                        filters: rbu_core::PresetFilters::default(),
                        apps: vec![rbu_core::PresetApp {
                            id: "app".into(),
                            name: "App".into(),
                            publisher: None,
                            source: None,
                        }],
                    },
                    rbu_core::PresetResolution {
                        explicit: vec![0],
                        matched: Vec::new(),
                        missing: Vec::new(),
                        ambiguous: Vec::new(),
                        selected: vec![0],
                    },
                ),
            )))))
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.preset_dialog_open);
        assert!(app.preset_modal.open);
        assert!(
            !app.wizard.open,
            "loading a preset must never start uninstalling"
        );
        assert!(command_rx.try_recv().is_err());
    }

    #[test]
    fn preset_skips_protected_apps_even_if_previously_selected() {
        let (mut app, _, _) = test_app_with_commands(&egui::Context::default());
        app.model.set_apps(
            vec![
                AppEntry::new("x", "X", AppSource::Registry),
                AppEntry::new("y", "Y", AppSource::Registry),
            ],
            UiLanguage::En,
        );
        app.model
            .set_protected(["x".to_string()].into(), UiLanguage::En);
        app.model.selected.insert("y".into());
        for ids in [vec!["x", "y"], vec!["x"]] {
            let preset = rbu_core::RbulPreset {
                version: 1,
                name: None,
                filters: Default::default(),
                apps: ids
                    .iter()
                    .map(|id| rbu_core::PresetApp {
                        id: id.to_string(),
                        name: id.to_string(),
                        publisher: None,
                        source: None,
                    })
                    .collect(),
            };
            let resolution = rbu_core::resolve_preset(&preset, &app.model.apps);
            app.apply_loaded_preset(crate::ui::presets_modal::LoadedPreset::from_rbul(
                preset, resolution,
            ));
            assert!(!app.model.selected.contains("x"));
            assert_eq!(app.model.selected.len(), ids.len() - 1);
            let (queued, skipped) = app.model.uninstall_candidates();
            assert_eq!(queued.len(), app.model.selected.len());
            assert!(skipped.is_empty());
        }
    }
    #[test]
    fn applying_preset_selects_only_unambiguous_matches_and_warns_about_ambiguity() {
        let ctx = egui::Context::default();
        let (mut app, _event_tx, command_rx) = test_app_with_commands(&ctx);
        app.model.set_apps(
            vec![
                AppEntry::new("a", "Acme Editor", AppSource::Registry),
                AppEntry::new("b", "Acme Editor", AppSource::Registry),
                AppEntry::new("c", "Unique App", AppSource::Registry),
            ],
            UiLanguage::En,
        );
        let reference = |id: &str, name: &str| rbu_core::PresetApp {
            id: id.into(),
            name: name.into(),
            publisher: None,
            source: None,
        };
        let mixed = rbu_core::RbulPreset {
            version: 1,
            name: None,
            filters: rbu_core::PresetFilters::default(),
            apps: vec![
                reference("old", "Acme Editor"),
                reference("c", "Unique App"),
            ],
        };
        let resolution = rbu_core::resolve_preset(&mixed, &app.model.apps);
        app.apply_loaded_preset(crate::ui::presets_modal::LoadedPreset::from_rbul(
            mixed, resolution,
        ));
        assert_eq!(
            app.model.selected,
            std::collections::BTreeSet::from(["c".to_string()])
        );
        assert_eq!(
            app.status.as_ref().expect("apply status").text,
            "Preset applied: 1 matched app(s) selected; 1 ambiguous reference(s) left unselected"
        );
        assert!(!app.wizard.open);
        assert!(command_rx.try_recv().is_err());

        app.model.selected.clear();
        app.status = None;
        let ambiguous_only = rbu_core::RbulPreset {
            version: 1,
            name: None,
            filters: rbu_core::PresetFilters::default(),
            apps: vec![reference("old", "Acme Editor")],
        };
        let resolution = rbu_core::resolve_preset(&ambiguous_only, &app.model.apps);
        app.apply_loaded_preset(crate::ui::presets_modal::LoadedPreset::from_rbul(
            ambiguous_only,
            resolution,
        ));
        assert!(app.model.selected.is_empty());
        assert_eq!(
            app.status.as_ref().expect("blocked apply status").text,
            "Preset not applied: 1 ambiguous reference(s) need an exact installed app id"
        );
        assert!(!app.wizard.open);
        assert!(command_rx.try_recv().is_err());
    }

    #[test]
    fn first_run_onboarding_escape_marks_completed_and_dirty() {
        let ctx = egui::Context::default();
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(
            &ctx,
            crate::state::settings::ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let (mut app, _event_tx, _command_rx) = test_app_with_commands(&ctx);
        app.onboarding_completed = false;
        app.settings_dirty = false;
        for events in [
            Vec::new(),
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 720.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.show_overlays(ui.ctx()),
            );
        }
        assert!(app.onboarding_completed);
        assert!(app.settings_dirty);
    }

    fn run_app_frame(
        ctx: &egui::Context,
        app: &mut RbuApp,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.draw(ui),
        )
    }

    fn context_menu_app(
        ctx: &egui::Context,
    ) -> (
        RbuApp,
        std::sync::mpsc::Sender<GuiEvent>,
        std::sync::mpsc::Receiver<GuiCommand>,
    ) {
        crate::theme::install_fonts(ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let (mut app, event_tx, command_rx) = test_app_with_commands(ctx);
        app.theme = ThemeSetting::Light;
        app.engine_ready = true;
        app.apps_loaded = true;
        app.tab = Tab::Applications;
        app.model.set_apps(
            vec![
                AppEntry::new("alpha", "Alpha", AppSource::Registry),
                AppEntry::new("beta", "Beta", AppSource::Registry),
            ],
            UiLanguage::En,
        );
        (app, event_tx, command_rx)
    }

    fn painted_text_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        let painted = crate::test_support::texts(&output.shapes);
        painted
            .iter()
            .find(|(text, _)| text == label)
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| {
                panic!(
                    "missing painted text {label:?}; got {:?}",
                    painted
                        .iter()
                        .map(|(text, _)| text.as_str())
                        .collect::<Vec<_>>()
                )
            })
    }

    fn click_at(
        ctx: &egui::Context,
        app: &mut RbuApp,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) -> egui::FullOutput {
        let _ = run_app_frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
        let _ = run_app_frame(
            ctx,
            app,
            vec![egui::Event::PointerButton {
                pos,
                button,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run_app_frame(
            ctx,
            app,
            vec![egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        )
    }

    #[test]
    fn first_secondary_click_opens_row_context_menu_without_opening_inspector() {
        let ctx = egui::Context::default();
        let (mut app, _event_tx, _command_rx) = context_menu_app(&ctx);
        app.model.toggle_selection("alpha", UiLanguage::En);
        app.model.toggle_selection("beta", UiLanguage::En);

        let initial = run_app_frame(&ctx, &mut app, Vec::new());
        assert!(app.model.focused.is_none());
        assert!(app.inspector_last_app.is_none());
        let row = painted_text_center(&initial, "Alpha");

        let _ = click_at(&ctx, &mut app, row, egui::PointerButton::Secondary);
        let opened_frame = run_app_frame(&ctx, &mut app, Vec::new());
        let opened = crate::test_support::texts(&opened_frame.shapes);
        assert!(
            opened.iter().any(|(text, _)| text == "Show details"),
            "first right-click must render the context menu: {opened:?}"
        );
        assert!(
            opened.iter().any(|(text, _)| text == "Uninstall"),
            "first right-click menu must include Uninstall: {opened:?}"
        );
        assert!(
            opened.iter().all(|(text, _)| text != "Unknown publisher"),
            "context menu must not paint the Inspector drawer"
        );
        assert!(
            app.model.focused.is_none(),
            "right-click must not focus a row or open the Inspector"
        );
        assert!(app.inspector_last_app.is_none());
        assert_eq!(
            app.model.selected.len(),
            2,
            "right-clicking an already-selected row must keep the multi-selection"
        );

        let next = run_app_frame(&ctx, &mut app, Vec::new());
        let stayed_open = crate::test_support::texts(&next.shapes);
        assert!(
            stayed_open.iter().any(|(text, _)| text == "Show details"),
            "context menu must stay open on the following frame: {stayed_open:?}"
        );
        assert!(
            stayed_open.iter().any(|(text, _)| text == "Uninstall"),
            "context menu items must survive the following frame"
        );
        assert!(
            stayed_open
                .iter()
                .all(|(text, _)| text != "Unknown publisher"),
            "the Inspector must remain closed after the menu settles"
        );
        assert!(app.model.focused.is_none());
        assert!(app.inspector_last_app.is_none());
    }

    #[test]
    fn context_menu_tag_safe_updates_sidebar_without_inspector_and_show_details_opens_it() {
        use crate::state::filters::AppTag;

        let ctx = egui::Context::default();
        let (mut app, _event_tx, _command_rx) = context_menu_app(&ctx);
        let settled = run_app_frame(&ctx, &mut app, Vec::new());
        let initial = crate::test_support::texts(&settled.shapes);
        assert!(
            initial.iter().any(|(text, _)| text == "Safe 0"),
            "sidebar must start with no Safe apps: {initial:?}"
        );
        let row = painted_text_center(&settled, "Alpha");

        let _ = click_at(&ctx, &mut app, row, egui::PointerButton::Secondary);
        let opened = run_app_frame(&ctx, &mut app, Vec::new());
        let tag = painted_text_center(&opened, "Tag");
        let tag_clicked = click_at(&ctx, &mut app, tag, egui::PointerButton::Primary);
        let submenu = run_app_frame(&ctx, &mut app, Vec::new());
        let _ = tag_clicked;
        let submenu_painted = crate::test_support::texts(&submenu.shapes);
        for item in ["Safe", "Bloatware", "Caution", "Clear tag"] {
            assert!(
                submenu_painted.iter().any(|(text, _)| text == item),
                "Tag submenu missing {item:?}: {submenu_painted:?}"
            );
        }
        let safe = painted_text_center(&submenu, "Safe");

        let _ = click_at(&ctx, &mut app, safe, egui::PointerButton::Primary);
        let after_tag = run_app_frame(&ctx, &mut app, Vec::new());
        assert!(
            app.model.tags_for("alpha").contains(&AppTag::Safe),
            "clicking Safe must tag the app"
        );
        assert!(
            app.snapshot()
                .app_tags
                .get("alpha")
                .is_some_and(|tags| tags.contains(&AppTag::Safe)),
            "the tag must be in the persisted snapshot"
        );
        assert!(app.settings_dirty, "adding a tag must request persistence");
        assert!(app.model.focused.is_none());
        assert!(app.inspector_last_app.is_none());
        let tagged = crate::test_support::texts(&after_tag.shapes);
        assert!(
            tagged.iter().any(|(text, _)| text == "Safe 1"),
            "sidebar Safe count must update on the next frame: {tagged:?}"
        );
        assert!(
            tagged.iter().all(|(text, _)| text != "Unknown publisher"),
            "tagging from the context menu must not open the Inspector"
        );

        let row = painted_text_center(&after_tag, "Alpha");
        let _ = click_at(&ctx, &mut app, row, egui::PointerButton::Secondary);
        let reopened = run_app_frame(&ctx, &mut app, Vec::new());
        let show_details = painted_text_center(&reopened, "Show details");
        let _ = click_at(&ctx, &mut app, show_details, egui::PointerButton::Primary);
        let inspector = run_app_frame(&ctx, &mut app, Vec::new());
        assert_eq!(app.model.focused.as_deref(), Some("alpha"));
        assert_eq!(app.inspector_last_app.as_deref(), Some("alpha"));
        let inspector_painted = crate::test_support::texts(&inspector.shapes);
        assert!(
            inspector_painted
                .iter()
                .any(|(text, _)| text == "Unknown publisher"),
            "Show details must paint the Inspector: {inspector_painted:?}"
        );

        let beta = painted_text_center(&inspector, "Beta");
        let _ = click_at(&ctx, &mut app, beta, egui::PointerButton::Secondary);
        let with_inspector = run_app_frame(&ctx, &mut app, Vec::new());
        let with_inspector_texts = crate::test_support::texts(&with_inspector.shapes);
        assert!(
            with_inspector_texts
                .iter()
                .any(|(text, _)| text == "Show details"),
            "right-click must open the menu while the Inspector is already open"
        );
        assert_eq!(
            app.model.focused.as_deref(),
            Some("alpha"),
            "right-click must not replace the open Inspector target"
        );
        let settled_with_inspector = run_app_frame(&ctx, &mut app, Vec::new());
        let settled_texts = crate::test_support::texts(&settled_with_inspector.shapes);
        assert!(
            settled_texts.iter().any(|(text, _)| text == "Show details"),
            "menu must stay open when the Inspector is already open"
        );
        assert!(settled_texts
            .iter()
            .any(|(text, _)| text == "Unknown publisher"));
    }

    #[test]
    fn pinned_active_filter_chips_remove_filters_and_recompute_model_immediately() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let (mut app, _event_tx, _command_rx) = test_app_with_commands(&ctx);
        app.theme = ThemeSetting::Light;
        app.engine_ready = true;
        app.apps_loaded = true;
        app.tab = Tab::Applications;
        app.show_treemap = false;
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.install_location = Some(r"C:\Apps\Alpha".into());
        alpha.certificate_status = rbu_core::CertificateStatus::Unsigned;
        let mut beta = AppEntry::new("beta", "Beta", AppSource::Registry);
        beta.install_location = Some(r"D:\Apps\Beta".into());
        beta.certificate_status = rbu_core::CertificateStatus::Unsigned;
        let mut gamma = AppEntry::new("gamma", "Gamma", AppSource::Registry);
        gamma.install_location = Some(r"C:\Apps\Gamma".into());
        gamma.certificate_status = rbu_core::CertificateStatus::Valid;
        let mut delta = AppEntry::new("delta", "Delta", AppSource::Msi);
        delta.install_location = Some(r"C:\Apps\Delta".into());
        delta.certificate_status = rbu_core::CertificateStatus::Unsigned;
        app.model
            .set_apps(vec![alpha, beta, gamma, delta], UiLanguage::En);
        app.model.filters.sources = vec![AppSource::Registry];
        app.model.filters.drives = vec!['C'];
        app.model.filters.unsigned_only = true;
        app.model.recompute(UiLanguage::En);
        assert_eq!(app.model.visible_count(), 1);
        assert_eq!(app.model.filters.active_count(), 3);

        app.sidebar_collapsed = true;
        let _ = run_app_frame(&ctx, &mut app, Vec::new());
        let output = run_app_frame(&ctx, &mut app, Vec::new());
        let painted = crate::test_support::texts(&output.shapes);
        for expected in [
            "Active filters",
            "Drive: C:\\  ×",
            "Source: Registry  ×",
            "Unsigned  ×",
            "Clear all",
        ] {
            assert!(
                painted.iter().any(|(text, _)| text == expected),
                "pinned app chip {expected:?} missing while sidebar collapsed: {painted:?}"
            );
        }

        let drive_chip = painted_text_center(&output, "Drive: C:\\  ×");
        let _ = click_at(&ctx, &mut app, drive_chip, egui::PointerButton::Primary);
        assert!(app.model.filters.drives.is_empty());
        assert_eq!(
            app.model.visible_count(),
            2,
            "clearing the drive chip must immediately recompute the view model"
        );
        assert!(app.settings_dirty);
        let after_drive = run_app_frame(&ctx, &mut app, Vec::new());
        let after_drive_texts = crate::test_support::texts(&after_drive.shapes);
        assert!(!after_drive_texts
            .iter()
            .any(|(text, _)| text.starts_with("Drive: C:")));
        assert!(after_drive_texts
            .iter()
            .any(|(text, _)| text == "Source: Registry  ×"));

        let unsigned_chip = painted_text_center(&after_drive, "Unsigned  ×");
        let _ = click_at(&ctx, &mut app, unsigned_chip, egui::PointerButton::Primary);
        assert!(!app.model.filters.unsigned_only);
        assert_eq!(app.model.visible_count(), 3);
        let after_unsigned = run_app_frame(&ctx, &mut app, Vec::new());
        let after_unsigned_texts = crate::test_support::texts(&after_unsigned.shapes);
        assert!(!after_unsigned_texts
            .iter()
            .any(|(text, _)| text == "Unsigned  ×"));
        assert!(after_unsigned_texts
            .iter()
            .any(|(text, _)| text == "Clear all"));

        let clear_all = painted_text_center(&after_unsigned, "Clear all");
        let _ = click_at(&ctx, &mut app, clear_all, egui::PointerButton::Primary);
        assert_eq!(app.model.filters, Default::default());
        assert_eq!(
            app.model.visible_count(),
            4,
            "Clear all must immediately restore the unfiltered view model"
        );
        let cleared = run_app_frame(&ctx, &mut app, Vec::new());
        let cleared_texts = crate::test_support::texts(&cleared.shapes);
        assert!(!cleared_texts
            .iter()
            .any(|(text, _)| text == "Active filters"));
    }

    #[test]
    fn component_toggles_lazy_load_only_requested_source_and_preserve_table_filters() {
        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let existing = AppEntry::new("reg:keep", "Existing App", AppSource::Registry);
        app.model.set_apps(vec![existing.clone()], UiLanguage::En);
        app.model.filters.hide_system = true;
        app.model.filters.show_store = true;
        app.apps_loaded = true;
        app.engine_ready = true;

        // Turning on only Windows features asks only for that provider.
        app.model.filters.show_windows_features = true;
        let expected_filters = app.model.filters.clone();
        app.sync_windows_component_filters();
        assert!(app.windows_features_loading);
        assert!(!app.windows_updates_loading);
        match command_rx.try_recv() {
            Ok(GuiCommand::LoadWindowsComponent {
                source: AppSource::WindowsFeature,
            }) => {}
            _ => panic!("toggling Windows features must lazily request that provider"),
        }
        assert_eq!(app.model.apps.len(), 1, "existing table stays loaded");
        assert_eq!(app.model.filters, expected_filters);

        let feature = AppEntry::new("winfeature:NetFx3", "NetFx3", AppSource::WindowsFeature);
        event_tx
            .send(GuiEvent::WindowsComponentsLoaded {
                source: AppSource::WindowsFeature,
                report: rbu_core::DiscoveryReport {
                    apps: vec![existing.clone(), feature.clone()],
                    failures: Vec::new(),
                },
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.windows_features_loading);
        assert!(app.windows_features_loaded);
        assert_eq!(app.model.apps.len(), 2);
        assert!(app.model.app("reg:keep").is_some());
        assert!(app.model.app("winfeature:NetFx3").is_some());
        assert_eq!(app.model.filters, expected_filters);

        // The second toggle requests only Windows updates.
        app.model.filters.show_windows_updates = true;
        let expected_filters = app.model.filters.clone();
        app.sync_windows_component_filters();
        assert!(app.windows_updates_loading);
        match command_rx.try_recv() {
            Ok(GuiCommand::LoadWindowsComponent {
                source: AppSource::WindowsUpdate,
            }) => {}
            _ => panic!("toggling Windows updates must lazily request only that provider"),
        }
        let update = AppEntry::new("winupdate:KB5043076", "KB5043076", AppSource::WindowsUpdate);
        event_tx
            .send(GuiEvent::WindowsComponentsLoaded {
                source: AppSource::WindowsUpdate,
                report: rbu_core::DiscoveryReport {
                    apps: vec![existing, feature, update],
                    failures: Vec::new(),
                },
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.windows_updates_loading);
        assert!(app.windows_updates_loaded);
        assert_eq!(app.model.apps.len(), 3);
        assert_eq!(app.model.filters, expected_filters);
    }

    #[test]
    fn startup_target_event_selects_focuses_and_opens_inspector() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.model.set_apps(
            vec![
                AppEntry::new("alpha", "Alpha", AppSource::Registry),
                AppEntry::new("beta", "Beta", AppSource::Registry),
            ],
            UiLanguage::En,
        );
        event_tx
            .send(GuiEvent::StartupTargetResolved {
                path: r"C:\Apps\Alpha\alpha.exe".to_owned(),
                result: Ok(Some("alpha".to_owned())),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.model.focused.as_deref(), Some("alpha"));
        assert!(app.model.selected.contains("alpha"));
        assert_eq!(
            app.model.focused_app().map(|app| app.id.as_str()),
            Some("alpha")
        );

        event_tx
            .send(GuiEvent::StartupTargetResolved {
                path: r"C:\Other\thing.exe".to_owned(),
                result: Ok(None),
            })
            .unwrap();
        app.drain_events(&ctx);
        let status = app
            .status
            .as_ref()
            .expect("unowned target sets a clean notice");
        assert!(!status.error, "unowned target is a notice, not an error");
        assert!(status.text.contains("No installed app matches"));
    }

    #[test]
    fn storage_remeasure_events_respect_generation_and_scan_reset() {
        let ctx = egui::Context::default();
        let (mut app, event_tx) = test_app(&ctx);
        app.model.set_apps(
            vec![AppEntry::new("alpha", "Alpha", AppSource::Registry)],
            UiLanguage::En,
        );
        event_tx
            .send(GuiEvent::EnrichmentStarted { generation: 2 })
            .unwrap();
        app.drain_events(&ctx);
        event_tx
            .send(GuiEvent::StorageRemeasured {
                generation: 1,
                app_id: "alpha".into(),
                usage: rbu_core::model::DiskUsage {
                    program: 10,
                    ..Default::default()
                },
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.model.app("alpha").unwrap().footprint_bytes(), None);

        event_tx
            .send(GuiEvent::StorageRemeasured {
                generation: 2,
                app_id: "alpha".into(),
                usage: rbu_core::model::DiskUsage {
                    program: 20,
                    ..Default::default()
                },
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.model.app("alpha").unwrap().footprint_bytes(), Some(20));

        event_tx.send(GuiEvent::ScanStarted).unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.enrichment_generation, 0);
        event_tx
            .send(GuiEvent::StorageRemeasured {
                generation: 2,
                app_id: "alpha".into(),
                usage: rbu_core::model::DiskUsage {
                    program: 99,
                    ..Default::default()
                },
            })
            .unwrap();
        app.drain_events(&ctx);
        assert_eq!(app.model.app("alpha").unwrap().footprint_bytes(), Some(20));
    }

    #[test]
    fn inspector_partial_app_requests_deep_remeasure_once() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (mut app, _event_tx, command_rx) = test_app_with_commands(&ctx);
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.disk_usage = Some(rbu_core::model::DiskUsage {
            program: 10,
            partial: true,
            ..Default::default()
        });
        app.model.set_apps(vec![alpha], UiLanguage::En);
        app.model.focus("alpha");
        let _ = run_app_frame(&ctx, &mut app, Vec::new());
        match command_rx.try_recv() {
            Ok(GuiCommand::RemeasureStorage { app_id }) => assert_eq!(app_id, "alpha"),
            Ok(_) => panic!("expected a deep remeasure command"),
            Err(error) => panic!("expected a deep remeasure command: {error:?}"),
        }
        let _ = run_app_frame(&ctx, &mut app, Vec::new());
        assert!(
            command_rx.try_recv().is_err(),
            "one request per inspector focus"
        );
    }

    #[test]
    fn close_button_and_alt_f4_defer_shutdown_until_the_queue_finishes() {
        let ctx = egui::Context::default();
        for native in [true, false] {
            let (mut app, tx, commands) = test_app_with_commands(&ctx);
            app.wizard.open = true;
            app.wizard.queue_running = true;
            app.wizard.run_id = 2;
            if !native {
                app.request_exit();
            }
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert!(!app.handle_exit(ui.ctx(), native));
            });
            assert_eq!(app.exit, ExitChoice::Ask);
            if native {
                assert!(output.viewport_output.values().any(|v| v
                    .commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::CancelClose))));
            }
            assert!(commands.try_recv().is_err());
            app.exit = ExitChoice::Stay;
            assert!(!app.handle_exit(&ctx, false));
            app.abort_and_wait();
            assert!(matches!(
                commands.try_recv(),
                Ok(GuiCommand::QueueControl(rbu_core::QueueControl::Abort))
            ));
            tx.send(GuiEvent::QueueFinished(1, Default::default(), false))
                .unwrap();
            app.drain_events(&ctx);
            assert!(app.wizard.queue_running);
            assert!(!app.handle_exit(&ctx, false));
            tx.send(GuiEvent::QueueFinished(2, Default::default(), false))
                .unwrap();
            app.drain_events(&ctx);
            assert!(app.handle_exit(&ctx, false));
        }
    }

    #[test]
    fn lost_worker_releases_queue_and_all_wizard_modes() {
        let ctx = egui::Context::default();
        for mode in 0..4 {
            let (mut app, tx) = test_app(&ctx);
            match mode {
                0 => app.wizard.open = true,
                1 => {
                    app.wizard.open = true;
                    app.wizard.set_mode(UninstallMode::Force);
                }
                2 => app.wizard.open_startup_review("demo".into()),
                _ => app.wizard.open_finder(),
            }
            app.wizard.queue_running = mode < 2;
            app.wizard.cleanup_pending = mode == 2;
            app.wizard.leftover_scanning = mode == 3;
            app.wizard.apply_event(
                QueueEvent::AppAwaitingKillConsent {
                    request_id: 1,
                    requested_at: Instant::now(),
                    app_id: "demo".into(),
                    display_name: "Demo".into(),
                    processes: vec![],
                    timeout_ms: 5000,
                },
                UiLanguage::En,
            );
            drop(tx);
            app.drain_events(&ctx);
            assert!(!app.operation_pending());
            assert!(app.wizard.error.is_some() && app.wizard.consent.is_empty());
            assert!(app.status.as_ref().unwrap().error);
        }
    }

    #[test]
    fn cancel_scan_aborts_token_and_rescan_uses_a_fresh_one() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.display_name = "Alpha".into();
        app.model.set_apps(vec![alpha.clone()], UiLanguage::En);
        app.apps_loaded = true;
        app.scanning = true;
        let first_token = app.scan_cancel.clone();
        app.cancel_scan();
        assert!(first_token.is_aborted());
        assert_eq!(app.status.as_ref().unwrap().text, "Cancelling scan…");
        event_tx.send(GuiEvent::ScanCancelled).unwrap();
        app.drain_events(&ctx);
        assert!(!app.scanning);
        assert_eq!(app.status.as_ref().unwrap().text, "Scan cancelled");
        assert_eq!(app.model.app("alpha").unwrap().display_name, "Alpha");

        app.request_rescan(false);
        assert!(app.scanning);
        assert!(!app.scan_cancel.is_aborted());
        match command_rx.try_recv() {
            Ok(GuiCommand::Rescan { cancel, .. }) => {
                assert!(!cancel.is_aborted());
            }
            Ok(_) => panic!("expected Rescan"),
            Err(error) => panic!("expected Rescan: {error:?}"),
        }
        app.cancel_scan();
        assert!(app.scan_cancel.is_aborted());
    }

    #[test]
    fn worker_initiated_scans_use_app_token_and_refresh_it() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (mut app, _event_tx, command_rx) = test_app_with_commands(&ctx);
        app.scanning = true;
        assert!(app.request_portable_folder_rescan());
        match command_rx.try_recv() {
            Ok(GuiCommand::UpdatePortableFolders { cancel, .. }) => {
                assert!(!cancel.is_aborted());
                app.cancel_scan();
                assert!(cancel.is_aborted());
                assert!(app.scan_cancel.is_aborted());
            }
            Ok(_) => panic!("expected UpdatePortableFolders"),
            Err(error) => panic!("expected UpdatePortableFolders: {error:?}"),
        }
        app.scanning = true;
        assert!(app.request_portable_folder_rescan());
        match command_rx.try_recv() {
            Ok(GuiCommand::UpdatePortableFolders { cancel, .. }) => {
                assert!(!cancel.is_aborted(), "next scan must get a fresh token");
            }
            Ok(_) => panic!("expected UpdatePortableFolders"),
            Err(error) => panic!("expected UpdatePortableFolders: {error:?}"),
        }
        app.scanning = true;
        app.remove_dead_registry_entries(vec!["dead:alpha".into()]);
        match command_rx.try_recv() {
            Ok(GuiCommand::RemoveDeadRegistryEntries { app_ids, cancel }) => {
                assert_eq!(app_ids, vec!["dead:alpha".to_owned()]);
                assert!(!cancel.is_aborted());
                app.cancel_scan();
                assert!(cancel.is_aborted());
                assert!(app.scan_cancel.is_aborted());
            }
            Ok(_) => panic!("expected RemoveDeadRegistryEntries"),
            Err(error) => panic!("expected RemoveDeadRegistryEntries: {error:?}"),
        }
        app.scanning = true;
        app.remove_dead_registry_entries(vec!["dead:beta".into()]);
        match command_rx.try_recv() {
            Ok(GuiCommand::RemoveDeadRegistryEntries { cancel, .. }) => {
                assert!(!cancel.is_aborted(), "next scan must get a fresh token");
            }
            Ok(_) => panic!("expected RemoveDeadRegistryEntries"),
            Err(error) => panic!("expected RemoveDeadRegistryEntries: {error:?}"),
        }
    }

    #[test]
    fn quarantine_restore_event_updates_modal_notice_and_reloads_history() {
        use crate::state::history::{test_fixture, UninstallHistory, UninstallHistoryEntry};
        use crate::ui::history::QuarantineOutcome;
        use rbu_core::quarantine::{BatchState, RestoreReport};

        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let batch = test_fixture::write_batch(dir.path(), BatchState::Active);
        let mut history =
            UninstallHistory::load_for_test(dir.path().join("uninstall-history.json"));
        history
            .record(vec![UninstallHistoryEntry {
                display_name: "Ghost App".into(),
                timestamp: 1_700_000_000,
                quarantine_dir: Some(batch.clone()),
                ..Default::default()
            }])
            .unwrap();
        app.history = Some(history);
        app.history_ui.open = true;
        app.history_ui.restoring = true;
        app.history_ui.quarantine_restoring = true;
        let report = RestoreReport {
            already_restored: 0,
            files_restored: 1,
            registry_restored: 1,
            ..Default::default()
        };
        event_tx
            .send(GuiEvent::QuarantineRestored {
                directory: batch.clone(),
                result: Ok(report.clone()),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.history_ui.restoring && !app.history_ui.quarantine_restoring);
        assert_eq!(
            app.history_ui.quarantine_outcome,
            Some(QuarantineOutcome::Restored {
                directory: batch,
                result: Ok(report),
            })
        );
        assert!(
            matches!(command_rx.try_recv(), Ok(GuiCommand::LoadHistory)),
            "a restore result must ask the worker to re-inspect the manifest"
        );
        assert!(
            app.status.is_some(),
            "the result is also summarized in the status line"
        );
    }

    #[test]
    fn quarantine_purge_event_clears_pointer_cache_and_selection() {
        use crate::state::history::{
            inspect_quarantine_batch, test_fixture, UninstallHistory, UninstallHistoryEntry,
        };
        use rbu_core::quarantine::{BatchState, PurgeReport};

        let ctx = egui::Context::default();
        let (mut app, event_tx, command_rx) = test_app_with_commands(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let batch = test_fixture::write_batch(dir.path(), BatchState::Active);
        let mut history =
            UninstallHistory::load_for_test(dir.path().join("uninstall-history.json"));
        history
            .record(vec![UninstallHistoryEntry {
                display_name: "Ghost App".into(),
                timestamp: 1_700_000_000,
                quarantine_dir: Some(batch.clone()),
                ..Default::default()
            }])
            .unwrap();
        let summary = inspect_quarantine_batch(&batch, UiLanguage::En).unwrap();
        app.history_ui.install_cache(
            &history,
            std::collections::BTreeMap::new(),
            crate::state::history::QuarantineCache {
                batches: std::collections::BTreeMap::from([(0usize, summary)]),
                unavailable: std::collections::BTreeMap::new(),
            },
        );
        app.history_ui.select(&history, 0);
        app.history = Some(history);
        app.history_ui.open = true;
        app.history_ui.restoring = true;
        app.history_ui.purging = true;
        event_tx
            .send(GuiEvent::QuarantinePurged {
                directory: batch.clone(),
                result: Ok(PurgeReport {
                    already_absent: 0,
                    files_purged: 3,
                    registry_purged: 1,
                    startup_purged: 1,
                    errors: Vec::new(),
                }),
            })
            .unwrap();
        app.drain_events(&ctx);
        assert!(!app.history_ui.restoring && !app.history_ui.purging);
        assert!(app
            .history
            .as_ref()
            .unwrap()
            .entries()
            .iter()
            .all(|entry| entry.quarantine_dir.is_none()));
        assert!(app.history_ui.selected_quarantine().is_none());
        assert_eq!(
            app.history_ui.selected, None,
            "the purged row must not stay selected with a dangling strip"
        );
        assert!(app.history_ui.quarantine_outcome.is_some());
        assert!(
            matches!(command_rx.try_recv(), Ok(GuiCommand::LoadHistory)),
            "the purge result must refresh history and both caches"
        );
    }

    #[test]
    fn quarantine_preference_setter_reaches_wizard_options_and_snapshot() {
        let ctx = egui::Context::default();
        let (mut app, _event_tx) = test_app(&ctx);
        assert!(app.wizard_options().quarantine_leftovers);
        app.set_quarantine_leftovers(false);
        assert!(app.settings_dirty);
        assert!(!app.wizard_options().quarantine_leftovers);
        assert!(!app.snapshot().quarantine_leftovers);
        app.set_quarantine_leftovers(true);
        assert!(app.wizard_options().quarantine_leftovers);
        assert!(app.snapshot().quarantine_leftovers);
    }
}
