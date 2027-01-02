pub mod enrichment;
pub mod icons;
pub mod runtime;
mod storage;

mod startup_cleanup;

use enrichment::EnrichmentHandle;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use egui::Context;
use rbu_core::quarantine::{
    QuarantineApp, QuarantineBatch, QuarantinePlatform, QuarantineStore, StartupBackupRef,
};
use rbu_core::util::{normalize_path_key, paths_overlap, InstallOwnerIndex};
use rbu_core::{
    is_dead_registry_entry, remove_dead_registry_entries, AppEntry, AppSource, CancellationToken,
    CleanupOptions, CleanupReport, ConfidenceLevel, DeadRegistryRemovalResult, DeleteMode,
    DiscoveryReport, ElevationError, FileSystem, FileWriter, ForceDeps, ForceIneligibility,
    ForceOptions, ForceQueue, JunkCandidate, JunkFailure, JunkScanDepth, PortableFolderConfig,
    ProgramFilesReport, ProgramFilesScanner, QueueControl, QueueEvent, QueueEvents, QueueSummary,
    RbulPreset, RealFileSystem, RealFileWriter, RegistryKey, RemoveOutcome, ScanWarningReason,
    SignatureInfo, StartupEntry, StartupError, StartupFailure, StartupListing, StartupManager,
    StartupScope, StartupSource, UninstallQueue,
};

use crate::state::export::ExportFormat;
use crate::state::history::{
    load_history, now_seconds, UninstallHistory, UninstallHistoryEntry, HISTORY_FILE,
};
use crate::state::restart::{self, RestartState};
use crate::state::settings::{load_state, state_path, SearchEngine};
use crate::state::startup::BulkAction;
use crate::state::wizard::{
    is_selectable_with_risky, leftover_scan_inputs, UninstallMode, WizardOptions,
};
use crate::update::{self, PrepareError, PreparedUpdate, UpdateInfo};
use runtime::GuiRuntime;

pub enum GuiCommand {
    FindLeftovers {
        name: String,
        depth: JunkScanDepth,
    },
    RemoveLinkedStartup {
        entry: Box<StartupEntry>,
    },
    RescanLeftovers,
    Rescan {
        include_windows_features: bool,
        include_windows_updates: bool,
        bypass_cache: bool,
        cancel: CancellationToken,
    },
    /// Re-measure one inspected app with the deeper wall-clock budget.
    RemeasureStorage {
        app_id: String,
    },
    /// Lazily discover one opt-in Windows component provider and merge it into
    /// the already-loaded catalog.
    LoadWindowsComponent {
        source: AppSource,
    },
    ReviewForce {
        request: u64,
        apps: Vec<AppEntry>,
    },
    StartUninstall {
        run_id: u64,
        targets: Vec<AppEntry>,
        approved: Option<WizardOptions>,
        review: Option<u64>,
        app_ids: Vec<String>,
        options: WizardOptions,
    },
    /// Resolve the window under the OS cursor on this worker thread.
    ResolveWindowTarget,
    /// Resolve dropped `.lnk` shortcuts / folders to installed app ids.
    ResolveDroppedPaths {
        paths: Vec<PathBuf>,
    },
    /// Resolve one validated CLI path target (`.lnk`/folder/exe) to its owner.
    ResolveStartupTarget {
        path: PathBuf,
    },
    /// Replace the orphan scanner's custom portable folders and rescan.
    UpdatePortableFolders {
        folders: Vec<PortableFolderConfig>,
        cancel: CancellationToken,
    },
    /// Keep the worker's default leftover depth in sync with Settings.
    UpdateJunkScanDepth {
        depth: JunkScanDepth,
    },
    /// Open the native folder picker on this worker thread.
    PickPortableFolder,
    /// Keep the worker's Force eligibility guard in sync with live protection.
    SetProtectedIds {
        ids: Vec<String>,
    },
    /// Show the native save dialog and write a JSON `.rbul` preset.
    SavePreset {
        preset: RbulPreset,
    },
    /// Show the native open dialog, parse/validate, and resolve an `.rbul`
    /// preset or read-only `.bcul` list.
    LoadPreset,
    QueueControl(QueueControl),
    /// Reload the history log and its backup folders off the UI thread.
    LoadHistory,
    /// Preserve and replace a malformed `gui-state.json` after user consent.
    RecoverSettings {
        state: crate::state::settings::PersistedState,
    },
    /// Preserve and replace a malformed history file after user consent.
    RecoverHistory,
    LoadStartup,
    SetStartup {
        reviewed: Box<StartupEntry>,
        enabled: bool,
    },
    SetStartupBatch {
        entries: Vec<StartupEntry>,
        enabled: bool,
    },
    DeleteStartupBatch {
        entries: Vec<StartupEntry>,
    },
    Cleanup {
        choices: BTreeMap<String, rbu_core::junk::CleanupChoice>,
        backup_registry: bool,
        /// The user explicitly unlocked bad-rated leftovers for this run.
        allow_risky: bool,
        /// Opt-in reboot fallback: locked leftovers are registered for deletion
        /// at the next reboot after their normal delete fails again.
        delete_on_reboot: bool,
        /// Store leftovers in a restorable quarantine batch (the default).
        /// False keeps the legacy Recycle Bin disposal.
        quarantine: bool,
    },
    OpenInstallDir {
        app_id: String,
    },
    OpenRegedit {
        app_id: String,
    },
    /// Open Regedit at a key the GUI already holds (a service leftover).
    OpenRegeditKey {
        key: RegistryKey,
    },
    /// Open `services.msc` in the Microsoft Management Console.
    OpenServices,
    /// Disable one scheduled-task leftover through the startup store.
    DisableScheduledTask {
        candidate_id: String,
        task_file: PathBuf,
    },
    /// Import every `.reg` file in one run's backup folder.
    RestoreRegistryBackup {
        directory: PathBuf,
        /// True only after the UI showed and the user confirmed the legacy
        /// unverified warning for this folder.
        allow_legacy_unverified: bool,
    },
    /// Restore one quarantine batch (from `UninstallHistoryEntry::quarantine_dir`).
    RestoreQuarantine {
        directory: PathBuf,
    },
    /// Permanently delete one quarantine batch's payloads and metadata.
    PurgeQuarantine {
        integrity: String,
        directory: PathBuf,
    },
    /// Write the selected apps to `path` in `format`.
    ExportSelection {
        path: PathBuf,
        format: ExportFormat,
        app_ids: Vec<String>,
    },
    /// Check one app's uninstaller signature without rescanning the list.
    VerifySignature {
        app_id: String,
    },
    /// Hash one app's uninstaller executable and hand the hex digest back.
    CopyUninstallerDigest {
        app_id: String,
    },
    RemoveDeadRegistryEntries {
        app_ids: Vec<String>,
        cancel: CancellationToken,
    },
    ScanProgramFilesCleanup,
    DeleteProgramFilesFolders {
        paths: Vec<PathBuf>,
    },
    StartDiskCleanup,
    CreateRestorePoint {
        description: String,
    },
    OpenFolder {
        path: PathBuf,
    },
    /// Open the folder that holds the executable named by a startup command.
    OpenStartupLocation {
        command: String,
    },
    /// Run the app's web search off the UI thread using the chosen engine.
    SearchWeb {
        query: String,
        engine: SearchEngine,
    },
    RestartElevated {
        state: RestartState,
    },
    /// Download and verify the release asset for this copy.
    DownloadAndPrepareUpdate(Box<UpdateInfo>),
    /// Stop an in-flight download and delete its partial file.
    CancelUpdateDownload,
    /// Hand the verified update to the installer or the portable file swap.
    ApplyPreparedUpdate,
    Shutdown,
}

pub enum GuiEvent {
    Ready {
        state_path: std::path::PathBuf,
        warnings: Vec<String>,
        elevated: bool,
        settings_recoverable: bool,
        settings_warning: Option<String>,
    },
    ScanStarted,
    ScanCancelled,
    AppsLoaded(DiscoveryReport),
    WindowsComponentsLoaded {
        source: AppSource,
        report: DiscoveryReport,
    },
    /// Uninstaller executables that resolved for the last scan, so row actions can
    /// be enabled without touching the filesystem from `App::ui`.
    UninstallerPaths(BTreeMap<String, PathBuf>),
    /// Dead app ids mapped to whether their install folder exists (computed here).
    DeadRegistryReady(BTreeMap<String, bool>),
    /// History log plus the worker-enumerated `.reg` backups per entry index.
    HistoryLoaded {
        history: UninstallHistory,
        backups: BTreeMap<usize, crate::state::history::BackupFolder>,
        quarantines: crate::state::history::QuarantineCache,
    },
    SettingsRecovered(Result<PathBuf, String>),
    HistoryRecovered(Result<PathBuf, String>),
    DeadRegistryEntriesRemoved(Vec<DeadRegistryRemovalResult>),
    StartupLoading,
    StartupLoaded(StartupListing),
    StartupFailed(String),
    StartupLinks(Vec<StartupEntry>),
    StartupReview(Option<String>),
    /// One bulk startup mutation finished: the post-batch listing plus every
    /// per-item outcome, so the GUI reports successes and failures together.
    StartupBatchFinished {
        listing: StartupListing,
        action: BulkAction,
        succeeded: usize,
        failures: Vec<StartupMutationFailure>,
    },
    Queue(u64, QueueEvent),
    QueueFinished(u64, QueueSummary, bool),
    ForceReviewed {
        request: u64,
        result: Result<BTreeMap<String, String>, String>,
    },
    UninstallFailed(u64, String),
    /// A Force-mode app was skipped because its pre-uninstall hook failed.
    HookAppFailed {
        app_id: String,
        display_name: String,
        message: String,
    },
    /// Worker hook warning/status to append to the wizard log.
    HookMessage {
        message: String,
    },
    LeftoversReady {
        candidates: Vec<JunkCandidate>,
        failures: Vec<JunkFailure>,
        /// Startup scope of each scheduled-task candidate. Resolved here, from
        /// the same definition files the scanner read, so the review step can
        /// gate "Disable task" before the click instead of failing after it.
        task_scopes: BTreeMap<String, StartupScope>,
    },
    CleanupStarted,
    CleanupFinished(CleanupReport),
    CleanupFailed(String),
    WindowTargetResolved {
        result: Result<ResolvedTarget, String>,
    },
    DroppedTargetsResolved {
        app_ids: Vec<String>,
        unresolved: Vec<String>,
    },
    /// CLI path targeting finished: `Ok(Some(id))` selects/focuses the owner,
    /// `Ok(None)` is an unowned clean notice, `Err` is a rejected path.
    StartupTargetResolved {
        path: String,
        result: Result<Option<String>, String>,
    },
    PortableFolderPicked(Option<PathBuf>),
    /// One manual-review leftover action (disable task, open Regedit/Services).
    ManualActionFinished {
        candidate_id: String,
        result: Result<String, String>,
    },
    /// Result of importing a run's `.reg` backups from the History modal.
    RegistryBackupRestored(Result<String, String>),
    /// Result of restoring one quarantine batch from History.
    QuarantineRestored {
        directory: PathBuf,
        result: Result<rbu_core::quarantine::RestoreReport, String>,
    },
    /// Result of purging one quarantine batch from History.
    QuarantinePurged {
        directory: PathBuf,
        result: Result<rbu_core::quarantine::PurgeReport, String>,
    },
    /// Result of writing the selected apps to a file.
    ExportFinished(Result<String, String>),
    /// Native save dialog result: `Ok(Some(path))` saved, `Ok(None)` cancelled.
    PresetSaveFinished(Result<Option<String>, String>),
    /// Native open dialog + parse/resolve result: `Ok(None)` cancelled.
    PresetLoadFinished(Result<Option<Box<crate::ui::presets_modal::LoadedPreset>>, String>),
    ProgramFilesReady(ProgramFilesReport),
    ProgramFilesFailed(String),
    ProgramFilesDeleted {
        deletions: Vec<FolderDeletion>,
        report: ProgramFilesReport,
    },
    RestorePointFinished(Result<(), String>),
    OperationFailed(String),
    /// One app's Authenticode result, applied in place by the GUI.
    SignatureVerified {
        app_id: String,
        info: SignatureInfo,
    },
    /// A signature check failed before it could produce a status; carries the
    /// app id so the GUI clears that row's verifying spinner.
    SignatureVerificationFailed {
        app_id: String,
        message: String,
    },
    /// A background enrichment generation started after a scan.
    EnrichmentStarted {
        generation: u64,
    },
    /// One background Authenticode result. Stale generations are ignored by the
    /// GUI; the manual `SignatureVerified` flow stays separate.
    EnrichmentSignature {
        app_id: String,
        generation: u64,
        info: SignatureInfo,
    },
    /// A background signature job could not run (diagnostic only; the GUI
    /// leaves the row unchecked without a toast).
    EnrichmentSignatureFailed {
        app_id: String,
        generation: u64,
        message: String,
    },
    /// Batched storage measurements for the current inventory only.
    EnrichmentSizes {
        generation: u64,
        sizes: Vec<(String, rbu_core::model::DiskUsage)>,
    },
    /// One on-demand measurement for an inspected app.
    StorageRemeasured {
        generation: u64,
        app_id: String,
        usage: rbu_core::model::DiskUsage,
    },
    /// Every job of this generation finished (or none was needed).
    EnrichmentFinished {
        generation: u64,
    },
    CopyBrowserLink(String),
    /// Lower-case SHA-256 of one app's uninstaller executable.
    UninstallerDigest {
        app_id: String,
        digest: String,
    },
    ElevationStarted,
    UpdateDownloadProgress {
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    UpdateReady {
        prepared: Box<PreparedUpdate>,
    },
    UpdateFailed(String),
    /// The update helper owns the binaries now; the window must exit.
    UpdateHandedOff,
}

/// One failed item of a bulk startup mutation. `name` falls back to `id`
/// when the entry was already gone before the batch ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupMutationFailure {
    pub id: String,
    pub name: String,
    pub message: String,
}

/// Outcome of resolving the window under the cursor. `app_id` is `None` when
/// the executable is valid but no installed app owns its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub app_id: Option<String>,
    pub exe_path: PathBuf,
    pub title: String,
}

pub struct FolderDeletion {
    pub path: PathBuf,
    pub outcome: Option<RemoveOutcome>,
    pub error: Option<String>,
}

struct ActiveQueue {
    run_id: u64,
    startup_before: Vec<StartupEntry>,
    events: QueueEvents,
    handle: thread::JoinHandle<QueueSummary>,
    force: bool,
    junk_scan_depth: JunkScanDepth,
    force_quarantine_captures: Option<Arc<Mutex<Vec<PathBuf>>>>,
}

/// An update download running on its own thread so it can be cancelled.
struct UpdateJob {
    cancel: Arc<AtomicBool>,
    handle: thread::JoinHandle<()>,
}

impl UpdateJob {
    fn is_running(&self) -> bool {
        !self.handle.is_finished()
    }
}

struct CleanupContext {
    startup: startup_cleanup::Scan,
    removed_name: Option<String>,
    candidates: Vec<JunkCandidate>,
    uninstalled: Vec<AppEntry>,
    remaining: Vec<AppEntry>,
    /// Force runs always require a registry backup, regardless of the per-run
    /// toggle or what a caller sends in `GuiCommand::Cleanup`.
    force_backup: bool,
    junk_scan_depth: JunkScanDepth,
}

fn same_removed_entry(
    current: &AppEntry,
    removed: &AppEntry,
    force: bool,
    fs: &dyn FileSystem,
) -> bool {
    current.same_target(removed)
        && (force || (current.uninstall_string.is_some() && is_dead_registry_entry(current, fs)))
}

fn complete_inventory(report: rbu_core::DiscoveryReport) -> Result<Vec<AppEntry>, String> {
    report.into_owners()
}

fn find_removed_data(
    runtime: &GuiRuntime,
    name: &str,
    depth: JunkScanDepth,
) -> Result<(AppEntry, rbu_core::JunkReport, Vec<AppEntry>), String> {
    let apps = complete_inventory(runtime.discovery.discover())?;
    let live = runtime.startup.list();
    let (app, report) = startup_cleanup::related_data(runtime, name, &apps, &live, depth)?;
    Ok((app, report, apps))
}

pub fn spawn(
    ctx: Context,
    initial_cancel: CancellationToken,
) -> (Sender<GuiCommand>, Receiver<GuiEvent>) {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let errors = event_tx.clone();
    if let Err(error) = thread::Builder::new()
        .name("rbu-engine".into())
        .spawn(move || run_worker(ctx, initial_cancel, command_rx, event_tx))
    {
        let _ = errors.send(GuiEvent::OperationFailed(format!(
            "Could not start the inventory worker: {error}"
        )));
    }
    (command_tx, event_rx)
}

fn run_worker(
    ctx: Context,
    initial_cancel: CancellationToken,
    commands: Receiver<GuiCommand>,
    events: Sender<GuiEvent>,
) {
    let mut runtime = GuiRuntime::new();
    runtime.set_scan_cancel(initial_cancel.clone());
    let enrichment = EnrichmentHandle::spawn(
        events.clone(),
        ctx.clone(),
        runtime.signature_verifier.clone(),
        runtime.fs.clone(),
    );
    let mut enrichment_generation: u64 = 0;
    let mut force_review = None;
    let state_path = state_path();
    let history_path = state_path.with_file_name(HISTORY_FILE);
    let mut warnings = runtime.warnings();
    warnings.extend(enrichment.warnings.iter().cloned());
    let loaded_state = load_state(&state_path, crate::i18n::UiLanguage::En);
    let settings_recoverable = loaded_state.recoverable;
    let settings_warning = loaded_state.warning;
    let mut protected_ids = loaded_state.state.protected_ids.clone();
    let portable_folders = loaded_state.state.custom_portable_folders.clone();
    runtime.set_junk_scan_depth(loaded_state.state.junk_scan_depth);
    runtime.set_windows_component_filters(
        loaded_state.state.filters.show_windows_features,
        loaded_state.state.filters.show_windows_updates,
    );
    if let Some(warning) = &settings_warning {
        warnings.push(warning.clone());
    }
    // Worker-side defense in depth for Force Uninstall: protected ids known at
    // startup are refused here even if a caller bypasses the GUI selection
    // filter. Live protection edits are already filtered by the GUI before
    // app ids reach the worker.
    // Apply persisted portable folders before the initial scan so custom roots
    // are present from the first AppsLoaded frame.
    runtime.set_portable_folders(&portable_folders);
    emit(
        &ctx,
        &events,
        GuiEvent::Ready {
            state_path: state_path.clone(),
            warnings,
            elevated: runtime.elevated,
            settings_recoverable,
            settings_warning,
        },
    );

    let mut last_apps: Vec<AppEntry> = Vec::new();
    let mut cleanup_context: Option<CleanupContext> = None;
    // Retain the exact snapshots sent to the modal. A new application
    // generation invalidates any outstanding approval.
    let mut folder_review: Option<(u64, ProgramFilesReport)> = None;
    scan(
        &runtime,
        &ctx,
        &events,
        &mut last_apps,
        &mut cleanup_context,
        &enrichment,
        &mut enrichment_generation,
        false,
        &initial_cancel,
    );

    // Initial history snapshot and updater-temp cleanup run after the first
    // scan so the app list and background enrichment are started immediately.
    load_history_snapshot(&ctx, &events, &history_path);
    let mut active: Option<ActiveQueue> = None;
    let mut shutting_down = false;
    let mut update_job: Option<UpdateJob> = None;
    // The verified payload stays here; the GUI only needs it to render progress.
    let prepared_slot: Arc<Mutex<Option<PreparedUpdate>>> = Arc::new(Mutex::new(None));
    loop {
        if let Some(active_queue) = active.as_mut() {
            let mut finished = false;
            loop {
                match active_queue.events.events.try_recv() {
                    Ok(event) => {
                        let is_finished = matches!(event, QueueEvent::Finished { .. });
                        if !is_finished {
                            emit(&ctx, &events, GuiEvent::Queue(active_queue.run_id, event));
                        }
                        if is_finished {
                            finished = true;
                            break;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }

            while !shutting_down {
                let command = match commands.try_recv() {
                    Ok(command) => command,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => GuiCommand::Shutdown,
                };
                match command {
                    GuiCommand::QueueControl(control) => {
                        let _ = active_queue.events.control.send(control);
                    }
                    GuiCommand::Shutdown => {
                        shutting_down = true;
                        let _ = active_queue.events.control.send(QueueControl::Abort);
                    }
                    GuiCommand::LoadHistory => {
                        load_history_snapshot(&ctx, &events, &history_path);
                    }
                    other => emit(
                        &ctx,
                        &events,
                        busy_rejection(other, "Another operation is running"),
                    ),
                }
            }

            if !finished {
                thread::sleep(Duration::from_millis(20));
                continue;
            }

            let active_queue = active.take().expect("active queue present");
            match active_queue.handle.join() {
                Ok(summary) => {
                    if let Some(captures) = active_queue.force_quarantine_captures.as_ref() {
                        let directories = std::mem::take(&mut *captures.lock().unwrap());
                        if !directories.is_empty() {
                            let entries = directories
                                .into_iter()
                                .map(|directory| UninstallHistoryEntry {
                                    timestamp: now_seconds(),
                                    display_name: "Startup cleanup".to_owned(),
                                    publisher: None,
                                    version: None,
                                    source: "Force Uninstall".to_owned(),
                                    reclaimed_bytes: 0,
                                    outcome: crate::state::history::RemovalOutcome::PartialCleanup,
                                    backup_dir: None,
                                    quarantine_dir: Some(directory),
                                    operation_id: crate::state::history::operation_id(),
                                    ..Default::default()
                                })
                                .collect();
                            match append_history_entries(&history_path, entries) {
                                Ok(()) => load_history_snapshot(&ctx, &events, &history_path),
                                Err(message) => emit(
                                    &ctx,
                                    &events,
                                    GuiEvent::OperationFailed(format!(
                                        "Could not save uninstall history: {message}"
                                    )),
                                ),
                            }
                        }
                    }
                    // Every installed app, not just the queued selection: apps
                    // that were never queued are still installed, so their shared
                    // publisher folders, AppData dirs and registry keys must stay
                    // protected by the safety engine's remaining index.
                    let (uninstalled, remaining) = leftover_scan_inputs(&summary, &last_apps);
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::QueueFinished(
                            active_queue.run_id,
                            summary,
                            !uninstalled.is_empty(),
                        ),
                    );
                    if uninstalled.is_empty() || shutting_down {
                        cleanup_context = None;
                    } else {
                        let mut report = runtime
                            .junk_scanner_with_depth(active_queue.junk_scan_depth)
                            .scan(&uninstalled, &remaining);
                        let mut startup = startup_cleanup::Scan::after_uninstall(&uninstalled);
                        startup.refresh(
                            &runtime,
                            &uninstalled,
                            &remaining,
                            &active_queue.startup_before,
                            &mut report,
                            active_queue.junk_scan_depth,
                        );
                        emit(
                            &ctx,
                            &events,
                            GuiEvent::StartupLinks(startup.linked.clone()),
                        );
                        let task_scopes = scheduled_task_scopes(&runtime, &report.candidates);
                        cleanup_context = Some(CleanupContext {
                            startup,
                            removed_name: None,
                            candidates: report.candidates.clone(),
                            uninstalled,
                            remaining,
                            force_backup: active_queue.force,
                            junk_scan_depth: active_queue.junk_scan_depth,
                        });
                        emit(
                            &ctx,
                            &events,
                            GuiEvent::LeftoversReady {
                                candidates: report.candidates,
                                failures: report.failures,
                                task_scopes,
                            },
                        );
                    }
                }
                Err(_) => emit(
                    &ctx,
                    &events,
                    GuiEvent::UninstallFailed(
                        active_queue.run_id,
                        "Uninstall worker panicked".into(),
                    ),
                ),
            }
            if shutting_down {
                discard_prepared_update(&prepared_slot);
                return;
            }
            continue;
        }

        let command = match commands.recv() {
            Ok(command) => command,
            Err(_) => return,
        };
        match command {
            GuiCommand::RescanLeftovers => {
                let result = (|| {
                    let context = cleanup_context
                        .as_mut()
                        .filter(|c| c.removed_name.is_none())
                        .ok_or("No previous uninstall scan is available.")?;
                    context.candidates.clear();
                    let mut remaining = complete_inventory(runtime.discovery.discover())?;
                    remaining.retain(|app| {
                        !context.uninstalled.iter().any(|removed| {
                            same_removed_entry(
                                app,
                                removed,
                                context.force_backup,
                                runtime.fs.as_ref(),
                            )
                        })
                    });
                    let mut report = if context.uninstalled.is_empty() {
                        rbu_core::JunkReport::default()
                    } else {
                        runtime
                            .junk_scanner_with_depth(context.junk_scan_depth)
                            .scan(&context.uninstalled, &remaining)
                    };
                    for current in remaining
                        .iter()
                        .filter(|app| context.uninstalled.iter().any(|old| old.id == app.id))
                    {
                        report.failures.push(JunkFailure::warning(
                            "Files",
                            current.display_name.clone(),
                            ScanWarningReason::Other,
                            "This app is still registered. Its files and keys remain protected.",
                        ));
                    }
                    context.startup.refresh(
                        &runtime,
                        &context.uninstalled,
                        &remaining,
                        &[],
                        &mut report,
                        context.junk_scan_depth,
                    );
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::StartupLinks(context.startup.linked.clone()),
                    );
                    context.remaining = remaining;
                    context.candidates = report.candidates.clone();
                    Ok::<_, String>(report)
                })();
                let report = result.unwrap_or_else(|message| rbu_core::JunkReport {
                    candidates: Vec::new(),
                    failures: vec![JunkFailure::warning(
                        "Scan",
                        "Rescan leftovers",
                        ScanWarningReason::Other,
                        message,
                    )],
                });
                let task_scopes = scheduled_task_scopes(&runtime, &report.candidates);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::LeftoversReady {
                        candidates: report.candidates,
                        failures: report.failures,
                        task_scopes,
                    },
                );
            }
            GuiCommand::FindLeftovers { name, depth } => {
                cleanup_context = None;
                let scan = find_removed_data(&runtime, &name, depth);
                let report = match scan {
                    Ok((app, report, remaining)) => {
                        cleanup_context = Some(CleanupContext {
                            startup: Default::default(),
                            removed_name: Some(name),
                            candidates: report.candidates.clone(),
                            uninstalled: vec![app],
                            remaining,
                            force_backup: false,
                            junk_scan_depth: depth,
                        });
                        report
                    }
                    Err(message) => rbu_core::JunkReport {
                        candidates: Vec::new(),
                        failures: vec![JunkFailure::warning(
                            "Scan",
                            "Find leftovers",
                            ScanWarningReason::Other,
                            message,
                        )],
                    },
                };
                emit(
                    &ctx,
                    &events,
                    GuiEvent::LeftoversReady {
                        candidates: report.candidates,
                        failures: report.failures,
                        task_scopes: Default::default(),
                    },
                );
            }
            GuiCommand::ScanProgramFilesCleanup => {
                folder_review = None;
                let report = match runtime.discovery.discover().into_owners() {
                    Ok(owners) => ProgramFilesScanner::new(runtime.fs.clone(), &runtime.paths)
                        .with_services(runtime.registry.clone())
                        .scan(&owners),
                    Err(message) => {
                        emit(&ctx, &events, GuiEvent::ProgramFilesFailed(message));
                        continue;
                    }
                };
                folder_review = Some((enrichment_generation, report.clone()));
                emit(&ctx, &events, GuiEvent::ProgramFilesReady(report));
            }
            GuiCommand::DeleteProgramFilesFolders { paths } => {
                let Some((_, reviewed)) = folder_review
                    .take()
                    .filter(|(generation, _)| *generation == enrichment_generation)
                else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::ProgramFilesFailed(
                            "Application list changed. Scan folders again.".into(),
                        ),
                    );
                    continue;
                };
                let selected: Vec<_> = reviewed
                    .candidates
                    .into_iter()
                    .filter(|item| {
                        paths.contains(&item.path) && crate::state::tools::is_selectable(item)
                    })
                    .collect();
                if selected.len() != paths.len() || selected.is_empty() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::ProgramFilesFailed(
                            "Selection unavailable. Scan folders again.".into(),
                        ),
                    );
                    continue;
                }
                let owners = match runtime.discovery.discover().into_owners() {
                    Ok(owners) => owners,
                    Err(message) => {
                        emit(&ctx, &events, GuiEvent::ProgramFilesFailed(message));
                        continue;
                    }
                };
                let deletions = delete_program_files(&runtime, &owners, &selected);
                let report = ProgramFilesScanner::new(runtime.fs.clone(), &runtime.paths)
                    .with_services(runtime.registry.clone())
                    .scan(&owners);
                folder_review = Some((enrichment_generation, report.clone()));
                emit(
                    &ctx,
                    &events,
                    GuiEvent::ProgramFilesDeleted { deletions, report },
                );
            }
            GuiCommand::StartDiskCleanup => {
                if let Err(error) = rbu_win32::launch_disk_cleanup() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!("Could not start Disk Cleanup: {error}")),
                    );
                }
            }
            GuiCommand::CreateRestorePoint { description } => {
                let result = runtime
                    .restore_points
                    .create(&description)
                    .map_err(|error| crate::state::tools::restore_point_error(error.code));
                emit(&ctx, &events, GuiEvent::RestorePointFinished(result));
            }
            GuiCommand::OpenFolder { path } => {
                if let Err(error) = open_in_explorer(&path) {
                    emit(&ctx, &events, GuiEvent::OperationFailed(error));
                }
            }
            GuiCommand::OpenStartupLocation { command } => {
                // The same tokenizer the runner uses, so quoted paths, env vars
                // and unquoted paths with spaces all resolve predictably.
                let parsed = rbu_core::parse_command(&command, &RealFileSystem);
                let parent = parsed
                    .program
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty());
                let Some(parent) = parent else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not resolve a file location from {command}"
                        )),
                    );
                    continue;
                };
                if let Err(error) = open_in_explorer(parent) {
                    emit(&ctx, &events, GuiEvent::OperationFailed(error));
                }
            }
            GuiCommand::SearchWeb { query, engine } => match web_search_request(engine, &query) {
                Ok(request) => match request.execute() {
                    Ok(rbu_win32::browser::BrowserAction::Opened) => {}
                    Ok(rbu_win32::browser::BrowserAction::CopyUrl(url)) => {
                        emit(&ctx, &events, GuiEvent::CopyBrowserLink(url))
                    }
                    Err(error) => emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!("Could not open web search: {error}")),
                    ),
                },
                Err(message) => emit(&ctx, &events, GuiEvent::OperationFailed(message.to_owned())),
            },
            GuiCommand::Rescan {
                include_windows_features,
                include_windows_updates,
                bypass_cache,
                cancel,
            } => {
                runtime.set_windows_component_filters(
                    include_windows_features,
                    include_windows_updates,
                );
                runtime.set_scan_cancel(cancel.clone());
                scan(
                    &runtime,
                    &ctx,
                    &events,
                    &mut last_apps,
                    &mut cleanup_context,
                    &enrichment,
                    &mut enrichment_generation,
                    bypass_cache,
                    &cancel,
                );
            }
            GuiCommand::RemeasureStorage { app_id } => {
                enrichment.remeasure_storage(enrichment_generation, &last_apps, &app_id);
            }
            GuiCommand::LoadWindowsComponent { source } => {
                let Some(component_report) = runtime.discover_windows_component(source) else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("Unsupported Windows component source".into()),
                    );
                    continue;
                };
                let failures = component_report.failures;
                let mut apps = std::mem::take(&mut last_apps);
                apps.retain(|app| app.source != source);
                apps.extend(component_report.apps);
                let mut apps = rbu_core::dedupe::dedupe(apps);
                apps.sort_by(|left, right| {
                    rbu_core::util::cmp_ignore_case(&left.display_name, &right.display_name)
                        .then_with(|| left.id.cmp(&right.id))
                });
                last_apps = apps.clone();
                cleanup_context = None;
                emit(
                    &ctx,
                    &events,
                    GuiEvent::WindowsComponentsLoaded {
                        source,
                        report: DiscoveryReport { apps, failures },
                    },
                );
            }
            GuiCommand::ReviewForce { request, apps } => {
                force_review = None;
                let result = runtime
                    .discovery
                    .discover()
                    .into_owners()
                    .and_then(|owners| {
                        let mut trees = std::collections::HashMap::new();
                        let mut details = BTreeMap::new();
                        for app in &apps {
                            let tree = rbu_core::force::review_force(
                                app,
                                &owners,
                                runtime.fs.as_ref(),
                                &runtime.paths,
                                &protected_ids,
                            )
                            .map_err(|why| format!("{} — {why}", app.display_name))?;
                            details.insert(
                                app.id.clone(),
                                format!(
                                    "{} files. {}",
                                    tree.entries.len() as u64 - tree.subfolders,
                                    rbu_core::force::executable_summary(&tree)
                                ),
                            );
                            trees.insert(app.id.clone(), tree);
                        }
                        force_review = Some((request, enrichment_generation, apps, trees));
                        Ok(details)
                    });
                emit(&ctx, &events, GuiEvent::ForceReviewed { request, result });
            }
            GuiCommand::StartUninstall {
                run_id,
                targets,
                approved,
                app_ids,
                options,
                review,
            } => {
                let apps: Vec<AppEntry> = app_ids
                    .iter()
                    .filter_map(|id| last_apps.iter().find(|app| &app.id == id).cloned())
                    .collect();
                if apps.is_empty() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::UninstallFailed(run_id, "No selected apps are available".into()),
                    );
                    continue;
                }
                let live = runtime.discovery.discover();
                if (options.needs_command_review() && approved.as_ref() != Some(&options))
                    || apps.len() != app_ids.len()
                    || apps.len() != targets.len()
                    || live.check_owners().is_err()
                    || apps.iter().zip(&targets).any(|(app, selected)| {
                        let mut matches = live.apps.iter().filter(|row| row.id == app.id);
                        protected_ids.contains(&app.id)
                            || !app.same_target(selected)
                            || !matches.next().is_some_and(|row| app.same_target(row))
                            || matches.next().is_some()
                    })
                {
                    emit(&ctx,&events,GuiEvent::UninstallFailed(run_id,"Selection, protection, inventory or commands changed. Rescan and review before starting.".into()));
                    continue;
                }
                if options.mode == UninstallMode::Force {
                    let Some((_, _, _, trees)) =
                        force_review
                            .take()
                            .filter(|(request, generation, selected, _)| {
                                Some(*request) == review
                                    && *generation == enrichment_generation
                                    && apps.len() == app_ids.len()
                                    && apps.len() == selected.len()
                                    && apps.iter().zip(selected).all(|(a, b)| a.same_target(b))
                            })
                    else {
                        emit(
                            &ctx,
                            &events,
                            GuiEvent::UninstallFailed(
                                run_id,
                                "Selection or inventory changed. Review Force Uninstall again."
                                    .into(),
                            ),
                        );
                        continue;
                    };
                    // Force Uninstall never launches a native uninstaller, but
                    // it runs through its own cancellable queue so Abort and
                    // Terminate Hung stay live during Force hooks and removal.
                    let (eligible, installed_apps, skipped) =
                        force_queue_inputs(&apps, &last_apps, &protected_ids);
                    if eligible.is_empty() {
                        let details = skipped
                            .iter()
                            .take(5)
                            .map(|(name, reason)| {
                                format!(
                                    "{name} ({})",
                                    crate::state::view_model::force_ineligibility_label(
                                        *reason,
                                        crate::i18n::UiLanguage::En,
                                    )
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        emit(
                            &ctx,
                            &events,
                            GuiEvent::UninstallFailed(
                                run_id,
                                format!(
                                    "No selected apps are eligible for Force Uninstall: {details}"
                                ),
                            ),
                        );
                        continue;
                    }
                    if !skipped.is_empty() {
                        tracing::warn!(
                            skipped = skipped.len(),
                            "Force Uninstall skipped ineligible apps on the worker"
                        );
                    }
                    let run_options = options.uninstall_options();
                    let force_options = ForceOptions {
                        dry_run: run_options.dry_run,
                        timeout: run_options.timeout,
                        hooks: hook_config_from(&options),
                        backup_root: runtime.backup_root(),
                        delete_mode: DeleteMode::RecycleBin,
                        auto_kill_locking_processes: false,
                        protected_ids: protected_ids.clone(),
                    };
                    let force_quarantine_captures = Arc::new(Mutex::new(Vec::new()));
                    let force_deps = ForceDeps {
                        launcher: runtime.launcher.clone(),
                        process_control: runtime.process_control.clone(),
                        registry: runtime.registry.clone(),
                        registry_writer: runtime.registry_writer.clone(),
                        fs: runtime.fs.clone(),
                        remover: runtime.remover.clone(),
                        writer: runtime.writer.clone(),
                        startup: Some(runtime.startup.clone()),
                        paths: runtime.paths.clone(),
                        quarantine_store: runtime.quarantine_store.clone(),
                        quarantine_platform: Some(runtime.quarantine_platform.clone()),
                        quarantine_captures: Some(force_quarantine_captures.clone()),
                    };
                    let startup_before = runtime.startup.list().entries;
                    let (queue, queue_events) =
                        ForceQueue::new(eligible, installed_apps, force_options, force_deps);
                    let log_path = history_path.clone();
                    let queue = queue
                        .with_review(runtime.discovery.clone(), trees)
                        .with_backup_recorder(Arc::new(move |app, dir| {
                            let mut history = UninstallHistory::load(log_path.clone());
                            history.record(vec![UninstallHistoryEntry {
                                operation_id: run_id,
                                app_id: app.id.clone(),
                                timestamp: crate::state::history::now_seconds(),
                                display_name: app.display_name.clone(),
                                publisher: app.publisher.clone(),
                                version: app.version.clone(),
                                source: "Force".into(),
                                outcome: crate::state::history::RemovalOutcome::BackupCreated,
                                backup_dir: Some(dir.to_owned()),
                                backups: vec![crate::state::history::BackupRecord {
                                    stage: "Force".into(),
                                    directory: dir.to_owned(),
                                    owners: vec![app.id.clone()],
                                }],
                                ..Default::default()
                            }])
                        }));
                    let handle = match thread::Builder::new()
                        .name("rbu-uninstall".into())
                        .spawn(move || queue.run())
                    {
                        Ok(handle) => handle,
                        Err(error) => {
                            emit(
                                &ctx,
                                &events,
                                GuiEvent::UninstallFailed(
                                    run_id,
                                    format!("Could not start uninstall worker: {error}"),
                                ),
                            );
                            continue;
                        }
                    };
                    active = Some(ActiveQueue {
                        run_id,
                        startup_before,
                        events: queue_events,
                        handle,
                        force: true,
                        junk_scan_depth: options.junk_scan_depth,
                        force_quarantine_captures: Some(force_quarantine_captures),
                    });
                    continue;
                }
                let mut run_options = options.uninstall_options();
                run_options.hooks = hook_config_from(&options);
                let startup_before = runtime.startup.list().entries;
                let (queue, queue_events) =
                    UninstallQueue::new(apps.clone(), run_options, runtime.runner_deps());
                let handle = match thread::Builder::new()
                    .name("rbu-uninstall".into())
                    .spawn(move || queue.run())
                {
                    Ok(handle) => handle,
                    Err(error) => {
                        emit(
                            &ctx,
                            &events,
                            GuiEvent::UninstallFailed(
                                run_id,
                                format!("Could not start uninstall worker: {error}"),
                            ),
                        );
                        continue;
                    }
                };
                active = Some(ActiveQueue {
                    run_id,
                    startup_before,
                    events: queue_events,
                    handle,
                    force: false,
                    junk_scan_depth: options.junk_scan_depth,
                    force_quarantine_captures: None,
                });
            }
            GuiCommand::ResolveWindowTarget => {
                let result = match rbu_win32::window_target_under_cursor() {
                    Ok(target) => Ok(ResolvedTarget {
                        app_id: match_window_app(&last_apps, &target.exe_path),
                        exe_path: target.exe_path,
                        title: target.title,
                    }),
                    Err(error) => Err(window_target_error_message(&error)),
                };
                emit(&ctx, &events, GuiEvent::WindowTargetResolved { result });
            }
            GuiCommand::ResolveDroppedPaths { paths } => {
                let resolve = |shortcut: &Path| {
                    runtime
                        .shortcuts
                        .resolve(shortcut)
                        .map_err(|error| error.to_string())
                };
                let (app_ids, unresolved) = resolve_dropped_paths_with(&last_apps, &paths, resolve);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::DroppedTargetsResolved {
                        app_ids,
                        unresolved,
                    },
                );
            }
            GuiCommand::ResolveStartupTarget { path } => {
                let display = path.display().to_string();
                let result = resolve_cli_target(&last_apps, &path);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::StartupTargetResolved {
                        path: display,
                        result,
                    },
                );
            }
            GuiCommand::UpdatePortableFolders { folders, cancel } => {
                runtime.set_portable_folders(&folders);
                runtime.set_scan_cancel(cancel.clone());
                scan(
                    &runtime,
                    &ctx,
                    &events,
                    &mut last_apps,
                    &mut cleanup_context,
                    &enrichment,
                    &mut enrichment_generation,
                    false,
                    &cancel,
                );
            }
            GuiCommand::UpdateJunkScanDepth { depth } => {
                runtime.set_junk_scan_depth(depth);
            }
            GuiCommand::PickPortableFolder => match rbu_win32::file_dialog::pick_folder() {
                Ok(path) => emit(&ctx, &events, GuiEvent::PortableFolderPicked(path)),
                Err(error) => emit(
                    &ctx,
                    &events,
                    GuiEvent::OperationFailed(format!("Could not open the folder picker: {error}")),
                ),
            },
            GuiCommand::SetProtectedIds { ids } => {
                protected_ids = ids.into_iter().collect();
            }
            GuiCommand::SavePreset { preset } => {
                let result = match rbu_win32::file_dialog::save_rbul_preset_file() {
                    Ok(Some(path)) => serde_json::to_string_pretty(&preset)
                        .map_err(|error| format!("Could not serialize preset: {error}"))
                        .and_then(|json| {
                            RealFileWriter
                                .write(&path, json.as_bytes())
                                .map_err(|error| format!("Could not write preset: {error}"))
                        })
                        .map(|()| Some(path.display().to_string())),
                    Ok(None) => Ok(None),
                    Err(error) => Err(format!("Could not open the preset save dialog: {error}")),
                };
                emit(&ctx, &events, GuiEvent::PresetSaveFinished(result));
            }
            GuiCommand::LoadPreset => {
                let result = match rbu_win32::file_dialog::pick_rbul_preset_file() {
                    Ok(Some(path)) => {
                        load_import_file(&path, &last_apps).map(|loaded| Some(Box::new(loaded)))
                    }
                    Ok(None) => Ok(None),
                    Err(error) => Err(format!("Could not open the preset open dialog: {error}")),
                };
                emit(&ctx, &events, GuiEvent::PresetLoadFinished(result));
            }
            GuiCommand::QueueControl(_) => emit(
                &ctx,
                &events,
                GuiEvent::OperationFailed("No uninstall queue is running".into()),
            ),
            GuiCommand::LoadHistory => {
                load_history_snapshot(&ctx, &events, &history_path);
            }
            GuiCommand::RecoverSettings { state } => {
                let result = crate::state::settings::recover_corrupt_state(
                    &state_path,
                    &state,
                    crate::i18n::UiLanguage::En,
                );
                if result.is_ok() {
                    protected_ids = state.protected_ids.iter().cloned().collect();
                    runtime.set_junk_scan_depth(state.junk_scan_depth);
                    runtime.set_windows_component_filters(
                        state.filters.show_windows_features,
                        state.filters.show_windows_updates,
                    );
                    runtime.set_portable_folders(&state.custom_portable_folders);
                }
                emit(&ctx, &events, GuiEvent::SettingsRecovered(result));
            }
            GuiCommand::RecoverHistory => {
                let mut history = UninstallHistory::from_loaded(
                    history_path.clone(),
                    load_history(&history_path, crate::i18n::UiLanguage::En),
                );
                let result = history.recover_corrupt();
                if result.is_ok() {
                    load_history_snapshot(&ctx, &events, &history_path);
                }
                emit(&ctx, &events, GuiEvent::HistoryRecovered(result));
            }
            GuiCommand::LoadStartup => {
                emit(&ctx, &events, GuiEvent::StartupLoading);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::StartupLoaded(runtime.startup.list()),
                );
            }
            GuiCommand::SetStartup { reviewed, enabled } => {
                let result = runtime
                    .startup
                    .find(&reviewed.id)
                    .filter(|entry| entry == reviewed.as_ref())
                    .ok_or_else(|| {
                        StartupError::new(0, "Startup entry changed. Rescan before toggling it.")
                    })
                    .and_then(|entry| runtime.startup.set_enabled(&entry, enabled, false));
                finish_startup_mutation(&runtime, &ctx, &events, result);
            }
            GuiCommand::SetStartupBatch { entries, enabled } => {
                let ids: Vec<_> = entries.iter().map(|entry| entry.id.clone()).collect();
                let action = if enabled {
                    BulkAction::Enable
                } else {
                    BulkAction::Disable
                };
                finish_startup_batch(
                    &runtime.startup,
                    &ctx,
                    &events,
                    &ids,
                    action,
                    &entries,
                    StartupCleanupContext::default(),
                );
            }
            GuiCommand::DeleteStartupBatch { entries } => {
                let ids: Vec<_> = entries.iter().map(|entry| entry.id.clone()).collect();
                let removed = finish_startup_batch(
                    &runtime.startup,
                    &ctx,
                    &events,
                    &ids,
                    BulkAction::Delete,
                    &entries,
                    StartupCleanupContext {
                        store: runtime.quarantine_store.as_ref(),
                        platform: Some(runtime.quarantine_platform.as_ref()),
                        history_path: Some(&history_path),
                    },
                );
                if removed.iter().any(|entry| {
                    entry.missing_target.is_some()
                        || startup_cleanup::removed_task_folder(entry).is_some()
                }) {
                    let label = if removed.len() == 1 {
                        removed[0].name.clone()
                    } else {
                        format!("{} entries", removed.len())
                    };
                    cleanup_context = Some(CleanupContext {
                        startup: startup_cleanup::Scan::removed(removed),
                        removed_name: None,
                        candidates: vec![],
                        uninstalled: vec![],
                        remaining: vec![],
                        force_backup: false,
                        junk_scan_depth: runtime.junk_scan_depth(),
                    });
                    emit(&ctx, &events, GuiEvent::StartupReview(Some(label)));
                }
            }
            GuiCommand::RemoveLinkedStartup { entry } => {
                let Some(context) = cleanup_context
                    .as_mut()
                    .filter(|c| c.startup.linked.contains(entry.as_ref()))
                else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::CleanupFailed("Startup entry changed. Scan again.".into()),
                    );
                    continue;
                };
                let removed = finish_startup_batch(
                    &runtime.startup,
                    &ctx,
                    &events,
                    std::slice::from_ref(&entry.id),
                    BulkAction::Delete,
                    std::slice::from_ref(entry.as_ref()),
                    StartupCleanupContext {
                        store: runtime.quarantine_store.as_ref(),
                        platform: Some(runtime.quarantine_platform.as_ref()),
                        history_path: Some(&history_path),
                    },
                );
                if removed.is_empty() {
                    let message =
                        "Could not remove this startup entry. Check permissions and scan again.";
                    emit(&ctx, &events, GuiEvent::CleanupFailed(message.into()));
                } else {
                    context.startup.add_removed(removed);
                    emit(&ctx, &events, GuiEvent::StartupReview(None));
                }
            }
            GuiCommand::Cleanup {
                choices,
                backup_registry,
                allow_risky,
                delete_on_reboot,
                quarantine: quarantine_leftovers,
            } => {
                let Some(context) = cleanup_context.as_ref() else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::CleanupFailed("No leftover scan is available".into()),
                    );
                    continue;
                };
                let backup_registry = effective_backup(backup_registry, context.force_backup);
                let selected: Vec<JunkCandidate> = context
                    .candidates
                    .iter()
                    .filter(|candidate| choices.contains_key(&candidate.id))
                    .filter(|candidate| is_selectable_with_risky(candidate, allow_risky))
                    .filter(|candidate| backup_registry || !candidate.kind.is_registry())
                    .cloned()
                    .collect();
                if selected.is_empty() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::CleanupFailed("No leftovers selected".into()),
                    );
                    continue;
                }
                if choices.len() != selected.len() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::CleanupFailed(
                            "Selection changed or unavailable. Scan again.".into(),
                        ),
                    );
                    continue;
                }
                // A name search carries no uninstall proof. Refresh application
                // ownership and compare the reviewed snapshot before recycling.
                let refreshed;
                let remaining = if context.startup.includes(&selected) {
                    match context
                        .startup
                        .recheck(&runtime, &selected, context.junk_scan_depth)
                    {
                        Ok(apps) => {
                            refreshed = apps;
                            &refreshed
                        }
                        Err(message) => {
                            emit(&ctx, &events, GuiEvent::CleanupFailed(message));
                            continue;
                        }
                    }
                } else if let Some(name) = &context.removed_name {
                    match find_removed_data(&runtime, name, context.junk_scan_depth) {
                        Ok((_, report, apps))
                            if selected.iter().all(|c| {
                                c.requires_review
                                    && (c.kind == rbu_core::JunkKind::AppDataDirectory
                                        || c.kind.is_advanced_only()
                                        || c.registration.is_some())
                                    && report.candidates.contains(c)
                            }) =>
                        {
                            refreshed = apps;
                            &refreshed
                        }
                        Ok(_) => {
                            emit(
                                &ctx,
                                &events,
                                GuiEvent::CleanupFailed(
                                    "Leftovers or ownership changed. Search again before cleanup."
                                        .into(),
                                ),
                            );
                            continue;
                        }
                        Err(message) => {
                            emit(&ctx, &events, GuiEvent::CleanupFailed(message));
                            continue;
                        }
                    }
                } else {
                    // For a real cleanup use the live owner set, including any
                    // reinstallation, even if it reused the old registry ID.
                    match runtime.discovery.discover().into_owners() {
                        Ok(mut apps) => {
                            if let Some(live) = apps.iter().find(|app| {
                                context.uninstalled.iter().any(|old| {
                                    old.id == app.id
                                        && !same_removed_entry(app, old, false, runtime.fs.as_ref())
                                })
                            }) {
                                emit(&ctx,&events,GuiEvent::CleanupFailed(format!(
                                    "{} is registered again or has changed. Scan again before cleanup.", live.display_name)));
                                continue;
                            }
                            apps.retain(|app| {
                                !context.uninstalled.iter().any(|old| {
                                    same_removed_entry(app, old, false, runtime.fs.as_ref())
                                })
                            });
                            refreshed = apps;
                            &refreshed
                        }
                        Err(message) => {
                            emit(&ctx, &events, GuiEvent::CleanupFailed(message));
                            continue;
                        }
                    }
                };
                let min_confidence = selected
                    .iter()
                    .map(|candidate| candidate.confidence)
                    .min()
                    .unwrap_or(ConfidenceLevel::Good);
                let options = CleanupOptions {
                    reviewed_user_data: true,
                    include_app_data: false,
                    min_confidence,
                    allow_questionable: min_confidence <= ConfidenceLevel::Questionable,
                    allow_risky: allow_risky
                        && selected
                            .iter()
                            .any(|candidate| candidate.confidence == ConfidenceLevel::Bad),
                    delete_mode: DeleteMode::RecycleBin,
                    permanent_fallback: false,
                    delete_on_reboot: delete_on_reboot
                        && context.removed_name.is_none()
                        && !context.startup.includes(&selected),
                    backup_root: backup_registry.then(|| runtime.backup_root()).flatten(),
                    dry_run: false,
                };
                emit(&ctx, &events, GuiEvent::CleanupStarted);
                let mut sources = context.uninstalled.clone();
                sources.extend(context.startup.sources.iter().cloned());
                let report = runtime
                    .cleanup_engine(options, quarantine_leftovers)
                    .run_reviewed(&context.candidates, &sources, remaining, &choices);
                emit(&ctx, &events, GuiEvent::CleanupFinished(report));
            }
            GuiCommand::OpenInstallDir { app_id } => {
                let Some(app) = last_apps.iter().find(|app| app.id == app_id) else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("App is no longer available".into()),
                    );
                    continue;
                };
                let Some(path) = app.install_location.as_ref() else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("App has no install directory".into()),
                    );
                    continue;
                };
                if let Err(error) = open_in_explorer(path) {
                    emit(&ctx, &events, GuiEvent::OperationFailed(error));
                }
            }
            GuiCommand::OpenRegedit { app_id } => {
                let Some(app) = last_apps.iter().find(|app| app.id == app_id) else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("App is no longer available".into()),
                    );
                    continue;
                };
                let Some(key) = app.registry_key.as_ref() else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("App has no registry key".into()),
                    );
                    continue;
                };
                if let Err(error) = rbu_win32::open_regedit_at(key) {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not open Regedit at {}: {error}",
                            key.path
                        )),
                    );
                }
            }
            // A service leftover has no app row of its own: the review step
            // hands over the key it scanned, not an app id.
            GuiCommand::OpenRegeditKey { key } => {
                if let Err(error) = rbu_win32::open_regedit_at(&key) {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not open Regedit at {}: {error}",
                            key.path
                        )),
                    );
                }
            }
            GuiCommand::OpenServices => {
                if let Err(message) = open_services() {
                    emit(&ctx, &events, GuiEvent::OperationFailed(message));
                }
            }
            GuiCommand::DisableScheduledTask {
                candidate_id,
                task_file,
            } => {
                let result = disable_scheduled_task(&runtime, &task_file);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::ManualActionFinished {
                        candidate_id,
                        result,
                    },
                );
            }
            GuiCommand::RestoreRegistryBackup {
                directory,
                allow_legacy_unverified,
            } => {
                let result = restore_registry_backups(&directory, allow_legacy_unverified);
                emit(&ctx, &events, GuiEvent::RegistryBackupRestored(result));
            }
            GuiCommand::RestoreQuarantine { directory } => {
                let result = rbu_win32::recovery::authorize_restore(&directory).and_then(|_| {
                    restore_quarantine_batch(
                        runtime.quarantine_store.as_ref(),
                        runtime.quarantine_mover.as_ref(),
                        runtime.quarantine_platform.as_ref(),
                        &directory,
                    )
                });
                emit(
                    &ctx,
                    &events,
                    GuiEvent::QuarantineRestored { directory, result },
                );
            }
            GuiCommand::PurgeQuarantine {
                directory,
                integrity,
            } => {
                let result = purge_quarantine_batch(
                    runtime.quarantine_store.as_ref(),
                    runtime.remover.as_ref(),
                    &directory,
                    &integrity,
                );
                emit(
                    &ctx,
                    &events,
                    GuiEvent::QuarantinePurged { directory, result },
                );
            }
            GuiCommand::ExportSelection {
                path,
                format,
                app_ids,
            } => {
                let result = export_selection(&path, format, &app_ids, &last_apps);
                emit(&ctx, &events, GuiEvent::ExportFinished(result));
            }
            GuiCommand::VerifySignature { app_id } => {
                let Some(app) = last_apps.iter().find(|app| app.id == app_id) else {
                    emit(
                        &ctx,
                        &events,
                        signature_failure(app_id, "App is no longer available".into()),
                    );
                    continue;
                };
                // The tokenizer owns the path rules; the same resolution the runner
                // uses so the verified file is the one that would actually run.
                let Some(path) = rbu_core::uninstaller_executable(app, runtime.fs.as_ref()) else {
                    emit(
                        &ctx,
                        &events,
                        signature_failure(
                            app_id,
                            format!(
                                "No local uninstaller executable was found for {}",
                                app.display_name
                            ),
                        ),
                    );
                    continue;
                };
                let info = runtime.signature_verifier.verify_detailed(&path);
                emit(&ctx, &events, GuiEvent::SignatureVerified { app_id, info });
            }
            GuiCommand::CopyUninstallerDigest { app_id } => {
                let Some(app) = last_apps.iter().find(|app| app.id == app_id) else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("App is no longer available".into()),
                    );
                    continue;
                };
                let Some(path) = rbu_core::uninstaller_executable(app, runtime.fs.as_ref()) else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "No local uninstaller executable was found for {}",
                            app.display_name
                        )),
                    );
                    continue;
                };
                match rbu_core::update::sha256_file(&path) {
                    Ok(digest) => emit(
                        &ctx,
                        &events,
                        GuiEvent::UninstallerDigest { app_id, digest },
                    ),
                    Err(error) => emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not read {}: {error}",
                            path.display()
                        )),
                    ),
                }
            }
            GuiCommand::RemoveDeadRegistryEntries { app_ids, cancel } => {
                let apps: Vec<AppEntry> = app_ids
                    .iter()
                    .filter_map(|id| last_apps.iter().find(|app| &app.id == id).cloned())
                    .collect();
                let current = runtime.discovery.discover();
                if let Err(message) = current.check_registry() {
                    emit(&ctx, &events, GuiEvent::OperationFailed(message));
                    continue;
                }
                if apps.len() != app_ids.len()
                    || !apps
                        .iter()
                        .all(|app| current.apps.iter().any(|row| row.same_target(app)))
                {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(
                            "Registration changed. Rescan Applications before removing entries."
                                .into(),
                        ),
                    );
                    continue;
                }
                let Some(backup_root) = runtime.dead_registry_backup_root() else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(
                            "Could not resolve a backup folder for the registry export".into(),
                        ),
                    );
                    continue;
                };
                if apps.is_empty() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("No selected apps are available".into()),
                    );
                    continue;
                }
                let results = remove_dead_registry_entries(
                    &apps,
                    runtime.fs.as_ref(),
                    runtime.registry.as_ref(),
                    runtime.registry_writer.as_ref(),
                    runtime.writer.as_ref(),
                    &backup_root,
                );
                let removed = results.iter().any(|result| result.error.is_none());
                emit(&ctx, &events, GuiEvent::DeadRegistryEntriesRemoved(results));
                if removed {
                    runtime.set_scan_cancel(cancel.clone());
                    scan(
                        &runtime,
                        &ctx,
                        &events,
                        &mut last_apps,
                        &mut cleanup_context,
                        &enrichment,
                        &mut enrichment_generation,
                        false,
                        &cancel,
                    );
                }
            }
            GuiCommand::RestartElevated { state } => {
                let result = std::env::current_exe()
                    .map_err(|error| ElevationError::Failed(error.to_string()))
                    .and_then(|path| {
                        restart::spawn_restart(
                            &path,
                            &state,
                            runtime.elevation.as_ref(),
                            crate::i18n::UiLanguage::En,
                        )
                    });
                match result {
                    Ok(()) => emit(&ctx, &events, GuiEvent::ElevationStarted),
                    Err(ElevationError::Cancelled) => emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("Elevation was cancelled.".into()),
                    ),
                    Err(error) => emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!("Could not restart elevated: {error}")),
                    ),
                }
            }
            GuiCommand::DownloadAndPrepareUpdate(info) => {
                if update_job.as_ref().is_some_and(UpdateJob::is_running) {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::UpdateFailed("An update download is already running.".into()),
                    );
                    continue;
                }
                if let Some(job) = update_job.take() {
                    let _ = job.handle.join();
                }
                discard_prepared_update(&prepared_slot);
                let target = match update::detect_target() {
                    Ok(target) => target,
                    Err(message) => {
                        emit(&ctx, &events, GuiEvent::UpdateFailed(message));
                        continue;
                    }
                };
                let cancel = Arc::new(AtomicBool::new(false));
                let thread_cancel = Arc::clone(&cancel);
                let thread_ctx = ctx.clone();
                let thread_events = events.clone();
                let thread_slot = Arc::clone(&prepared_slot);
                let handle = thread::Builder::new()
                    .name("rbu-download".into())
                    .spawn(move || {
                        let result = update::prepare(
                            &info,
                            &target,
                            &thread_cancel,
                            |downloaded_bytes, total_bytes| {
                                emit(
                                    &thread_ctx,
                                    &thread_events,
                                    GuiEvent::UpdateDownloadProgress {
                                        downloaded_bytes,
                                        total_bytes,
                                    },
                                );
                            },
                        );
                        match result {
                            Ok(prepared) => {
                                if publish_prepared_update(
                                    &thread_slot,
                                    &thread_cancel,
                                    prepared.clone(),
                                ) {
                                    emit(
                                        &thread_ctx,
                                        &thread_events,
                                        GuiEvent::UpdateReady {
                                            prepared: Box::new(prepared),
                                        },
                                    );
                                }
                            }
                            // The GUI already shows the cancelled state.
                            Err(PrepareError::Cancelled) => {}
                            Err(PrepareError::Failed(message)) => {
                                if !thread_cancel.load(Ordering::Acquire) {
                                    emit(
                                        &thread_ctx,
                                        &thread_events,
                                        GuiEvent::UpdateFailed(message),
                                    );
                                }
                            }
                        }
                    });
                match handle {
                    Ok(handle) => update_job = Some(UpdateJob { cancel, handle }),
                    Err(error) => emit(
                        &ctx,
                        &events,
                        GuiEvent::UpdateFailed(format!("Could not start download worker: {error}")),
                    ),
                }
            }
            GuiCommand::CancelUpdateDownload => {
                if let Some(job) = &update_job {
                    job.cancel.store(true, Ordering::Release);
                }
                discard_prepared_update(&prepared_slot);
            }
            GuiCommand::ApplyPreparedUpdate => {
                let prepared = prepared_slot.lock().ok().and_then(|mut slot| slot.take());
                let Some(prepared) = prepared else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::UpdateFailed("No verified update is ready.".into()),
                    );
                    continue;
                };
                match update::apply_update(&prepared, runtime.elevated) {
                    Ok(()) => emit(&ctx, &events, GuiEvent::UpdateHandedOff),
                    Err(message) => emit(&ctx, &events, GuiEvent::UpdateFailed(message)),
                }
            }
            GuiCommand::Shutdown => {
                if let Some(job) = update_job.take() {
                    job.cancel.store(true, Ordering::Release);
                    discard_prepared_update(&prepared_slot);
                    let _ = job.handle.join();
                }
                discard_prepared_update(&prepared_slot);
                return;
            }
        }
    }
}

fn publish_prepared_update(
    slot: &Mutex<Option<PreparedUpdate>>,
    cancel: &AtomicBool,
    prepared: PreparedUpdate,
) -> bool {
    let Ok(mut guard) = slot.lock() else {
        let _ = std::fs::remove_dir_all(&prepared.temp_dir);
        return false;
    };
    if cancel.load(Ordering::Acquire) {
        let _ = std::fs::remove_dir_all(&prepared.temp_dir);
        return false;
    }
    if let Some(previous) = guard.replace(prepared) {
        let _ = std::fs::remove_dir_all(&previous.temp_dir);
    }
    true
}

fn discard_prepared_update(slot: &Mutex<Option<PreparedUpdate>>) {
    let prepared = slot.lock().ok().and_then(|mut slot| slot.take());
    if let Some(prepared) = prepared {
        let _ = std::fs::remove_dir_all(&prepared.temp_dir);
    }
}

fn delete_program_files(
    runtime: &GuiRuntime,
    remaining: &[AppEntry],
    targets: &[rbu_core::ProgramFilesCandidate],
) -> Vec<FolderDeletion> {
    // The scanner owns the direct-child, reparse-point and unclaimed checks, so
    // the GUI and the CLI cannot drift apart about what may be deleted.
    ProgramFilesScanner::new(runtime.fs.clone(), &runtime.paths)
        .with_services(runtime.registry.clone())
        .delete_reviewed(
            targets,
            ConfidenceLevel::Questionable,
            remaining,
            runtime.remover.as_ref(),
            DeleteMode::RecycleBin,
        )
        .into_iter()
        .map(|deletion| FolderDeletion {
            path: deletion.path,
            outcome: deletion.outcome,
            error: deletion.error,
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn scan(
    runtime: &GuiRuntime,
    ctx: &Context,
    events: &Sender<GuiEvent>,
    last_apps: &mut Vec<AppEntry>,
    cleanup_context: &mut Option<CleanupContext>,
    enrichment: &EnrichmentHandle,
    enrichment_generation: &mut u64,
    bypass_cache: bool,
    cancel: &CancellationToken,
) {
    enrichment.cancel();
    emit(ctx, events, GuiEvent::ScanStarted);
    let report = runtime.discovery.discover();
    if cancel.is_aborted() || report.is_cancelled() {
        emit(ctx, events, GuiEvent::ScanCancelled);
        return;
    }
    *last_apps = report.apps.clone();
    *cleanup_context = None;
    emit(ctx, events, GuiEvent::AppsLoaded(report));
    // Kick off background signature/size work before any post-scan filesystem
    // checks so it starts immediately with the rendered list.
    if bypass_cache {
        begin_enrichment_with_options(
            ctx,
            events,
            enrichment,
            enrichment_generation,
            last_apps,
            true,
        );
    } else {
        begin_enrichment(ctx, events, enrichment, enrichment_generation, last_apps);
    }
    let dead: BTreeMap<String, bool> = last_apps
        .iter()
        .filter(|app| is_dead_registry_entry(app, runtime.fs.as_ref()))
        .map(|app| {
            let install_exists = app
                .install_location
                .as_ref()
                .and_then(|path| {
                    rbu_core::safety::checked_local_path(runtime.fs.as_ref(), path).ok()
                })
                .is_some_and(|path| runtime.fs.is_dir(&path));
            (app.id.clone(), install_exists)
        })
        .collect();
    // Resolve uninstaller executables on this thread: the row actions need the
    // answer but `App::ui` must never stat the filesystem.
    let paths: BTreeMap<String, PathBuf> = last_apps
        .iter()
        .filter_map(|app| {
            rbu_core::uninstaller_executable(app, runtime.fs.as_ref())
                .map(|path| (app.id.clone(), path))
        })
        .collect();
    emit(ctx, events, GuiEvent::UninstallerPaths(paths));
    emit(ctx, events, GuiEvent::DeadRegistryReady(dead));
}

/// Start one background enrichment generation for the scanned apps. Runs on the
/// engine worker but only snapshots/sends jobs, so the command loop resumes
/// immediately while the bounded OS-thread pool does the blocking work.
fn begin_enrichment(
    ctx: &Context,
    events: &Sender<GuiEvent>,
    enrichment: &EnrichmentHandle,
    generation: &mut u64,
    apps: &[AppEntry],
) {
    begin_enrichment_with_options(ctx, events, enrichment, generation, apps, false);
}

fn begin_enrichment_with_options(
    ctx: &Context,
    events: &Sender<GuiEvent>,
    enrichment: &EnrichmentHandle,
    generation: &mut u64,
    apps: &[AppEntry],
    bypass_cache: bool,
) {
    *generation = generation.wrapping_add(1).max(1);
    let current = *generation;
    emit(
        ctx,
        events,
        GuiEvent::EnrichmentStarted {
            generation: current,
        },
    );
    enrichment.schedule_scan_with_options(current, apps, bypass_cache);
}

/// Backup folders enumeration for the History modal, done on this thread so
/// painting never walks the filesystem. Only entries that still have usable
/// `.reg` files are cached, keyed by entry index in the loaded log.
fn history_backup_cache(
    entries: &[UninstallHistoryEntry],
) -> BTreeMap<usize, crate::state::history::BackupFolder> {
    history_backup_cache_with(entries, |directory| {
        crate::state::history::inspect_backup_folder(directory, crate::i18n::UiLanguage::En)
    })
}

fn history_backup_cache_with(
    entries: &[UninstallHistoryEntry],
    mut inspect: impl FnMut(&Path) -> Option<crate::state::history::BackupFolder>,
) -> BTreeMap<usize, crate::state::history::BackupFolder> {
    let mut snapshot = BTreeMap::new();
    let mut lookup = |path: &Path| {
        snapshot
            .entry(path.to_owned())
            .or_insert_with(|| inspect(path))
            .clone()
    };
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let mut folders = entry.backups.iter().filter_map(|record| {
                let mut folder = lookup(&record.directory)?;
                folder.scope = format!(
                    "{} · {} installation(s) · {}",
                    record.stage,
                    record.owners.len(),
                    record.owners.join(", ")
                );
                Some(folder)
            });
            let folder = match folders.next() {
                Some(mut first) => {
                    first.others = folders.collect();
                    first
                }
                None => lookup(entry.backup_dir.as_deref()?)?,
            };
            Some((index, folder))
        })
        .collect()
}

fn load_history_snapshot(ctx: &Context, events: &Sender<GuiEvent>, history_path: &Path) {
    let history = UninstallHistory::from_loaded(
        history_path.to_path_buf(),
        load_history(history_path, crate::i18n::UiLanguage::En),
    );
    let backups = history_backup_cache(history.entries());
    let quarantines =
        crate::state::history::quarantine_cache(history.entries(), crate::i18n::UiLanguage::En);
    emit(
        ctx,
        events,
        GuiEvent::HistoryLoaded {
            history,
            backups,
            quarantines,
        },
    );
}

fn append_history_entries(
    history_path: &Path,
    entries: Vec<UninstallHistoryEntry>,
) -> Result<(), String> {
    let mut history = UninstallHistory::from_loaded(
        history_path.to_path_buf(),
        load_history(history_path, crate::i18n::UiLanguage::En),
    );
    history.record(entries)
}

/// Runs one bulk startup mutation against a single listing snapshot and a
/// single post-batch listing. Ids are deduplicated case-insensitively
/// (first-seen order wins) and resolved against the initial snapshot, so a
/// batch of any size costs exactly two `list()` calls instead of one
/// `find()` (which re-lists) per id. Failures are collected per item and
/// never stop the remaining items.
fn run_startup_batch(
    manager: &StartupManager,
    ids: &[String],
    action: BulkAction,
    reviewed: &[StartupEntry],
    capture_batch: Option<&mut QuarantineBatch>,
    capture_platform: Option<&dyn QuarantinePlatform>,
) -> (StartupListing, usize, Vec<StartupMutationFailure>) {
    let mut capture_batch = capture_batch;
    let mut unique: Vec<String> = Vec::new();
    for id in ids {
        if !unique.iter().any(|seen| seen.eq_ignore_ascii_case(id)) {
            unique.push(id.clone());
        }
    }
    let initial = manager.list();
    let mut succeeded = 0;
    let mut deleted: Vec<(StartupEntry, Option<StartupBackupRef>)> = Vec::new();
    let mut failures = Vec::new();
    for id in &unique {
        let Some(entry) = initial
            .entries
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
        else {
            failures.push(StartupMutationFailure {
                id: id.clone(),
                name: id.clone(),
                message: StartupError::new(0, "startup entry no longer exists").to_string(),
            });
            continue;
        };
        let mut captured = None;
        let result = match action {
            BulkAction::Enable | BulkAction::Disable
                if entry.source == rbu_core::StartupSource::ScheduledTask
                    && !reviewed.contains(entry) =>
            {
                Err(StartupError::new(
                    0,
                    "Task changed. Rescan before enabling or disabling it.",
                ))
            }
            BulkAction::Enable => manager.set_enabled(entry, true, false),
            BulkAction::Disable => manager.set_enabled(entry, false, false),
            BulkAction::Delete if !reviewed.contains(entry) => {
                let field = match reviewed.iter().find(|old| old.same_registration(entry)) {
                    Some(old) if old.command != entry.command => "command",
                    Some(old) if old.enabled != entry.enabled => "enabled state",
                    Some(old) if old.launch_path != entry.launch_path => "launcher path",
                    Some(old) if old.missing_target != entry.missing_target => {
                        "target availability"
                    }
                    _ => "registration",
                };
                Err(StartupError::new(
                    0,
                    format!("Startup {field} changed. Rescan and review before removing it."),
                ))
            }
            BulkAction::Delete => match (capture_batch.as_deref_mut(), capture_platform) {
                (Some(batch), Some(platform)) => match batch.capture_startup(platform, entry) {
                    Ok(backup) => match manager.delete(entry, false) {
                        Ok(()) => {
                            captured = Some(backup);
                            Ok(())
                        }
                        Err(error) => {
                            if let Err(discard) = batch.discard_startup_capture(&backup) {
                                Err(StartupError::new(
                                    error.code,
                                    format!(
                                        "{error}; recovery capture could not be discarded: {discard}"
                                    ),
                                ))
                            } else {
                                Err(error)
                            }
                        }
                    },
                    Err(error) => Err(StartupError::new(
                        0,
                        format!("not removed; recovery capture failed: {error}"),
                    )),
                },
                _ => Err(StartupError::new(
                    0,
                    "not removed; quarantine capture is not configured",
                )),
            },
        };
        match result {
            Ok(()) if action == BulkAction::Delete => deleted.push((entry.clone(), captured)),
            Ok(()) => succeeded += 1,
            Err(mut error) => {
                if error.is_access_denied() {
                    error
                        .message
                        .push_str(" — run elevated for machine-wide entries");
                }
                failures.push(StartupMutationFailure {
                    id: id.clone(),
                    name: entry.name.clone(),
                    message: error.to_string(),
                });
            }
        }
    }
    let listing = manager.list();
    for (entry, backup) in deleted {
        let problem = if listing
            .entries
            .iter()
            .any(|live| entry.same_registration(live))
        {
            Some("Windows still lists this startup entry. Its files were left alone.")
        } else if listing
            .failures
            .iter()
            .any(|failure| failure.source == entry.source)
        {
            Some("Could not verify removal. Rescan Startup before trying again.")
        } else {
            None
        };
        if let Some(message) = problem {
            let mut message = message.to_string();
            if let (Some(backup), Some(batch)) = (backup.as_ref(), capture_batch.as_deref_mut()) {
                if let Err(discard) = batch.discard_startup_capture(backup) {
                    message.push_str(&format!(
                        " The recovery capture could not be discarded: {discard}."
                    ));
                }
            }
            failures.push(StartupMutationFailure {
                id: entry.id.clone(),
                name: entry.name.clone(),
                message,
            });
        } else {
            succeeded += 1;
        }
    }
    (listing, succeeded, failures)
}

#[derive(Clone, Copy, Default)]
struct StartupCleanupContext<'a> {
    store: Option<&'a QuarantineStore>,
    platform: Option<&'a dyn QuarantinePlatform>,
    history_path: Option<&'a Path>,
}

fn finish_startup_batch(
    manager: &StartupManager,
    ctx: &Context,
    events: &Sender<GuiEvent>,
    ids: &[String],
    action: BulkAction,
    reviewed: &[StartupEntry],
    cleanup: StartupCleanupContext<'_>,
) -> Vec<StartupEntry> {
    let mut batch = None;
    if action == BulkAction::Delete {
        if let (Some(store), Some(_)) = (cleanup.store, cleanup.platform) {
            match store.create_active_batch(vec![QuarantineApp {
                id: "startup-cleanup".to_owned(),
                name: "Startup cleanup".to_owned(),
            }]) {
                Ok(created) => batch = Some(created),
                Err(error) => {
                    let message =
                        format!("not removed; could not create a quarantine batch: {error}");
                    let failures = ids
                        .iter()
                        .map(|id| StartupMutationFailure {
                            id: id.clone(),
                            name: id.clone(),
                            message: message.clone(),
                        })
                        .collect();
                    emit(
                        ctx,
                        events,
                        GuiEvent::StartupBatchFinished {
                            listing: manager.list(),
                            action,
                            succeeded: 0,
                            failures,
                        },
                    );
                    return Vec::new();
                }
            }
        }
    }
    let (listing, succeeded, failures) = run_startup_batch(
        manager,
        ids,
        action,
        reviewed,
        batch.as_mut(),
        cleanup.platform,
    );
    let removed: Vec<StartupEntry> = reviewed
        .iter()
        .filter(|entry| {
            action == BulkAction::Delete
                && ids.contains(&entry.id)
                && !failures
                    .iter()
                    .any(|failure| failure.id.eq_ignore_ascii_case(&entry.id))
                && !listing
                    .entries
                    .iter()
                    .any(|live| entry.same_registration(live))
        })
        .cloned()
        .collect();

    if let Some(batch) = batch {
        if !removed.is_empty() && !batch.manifest().startup_backups.is_empty() {
            let directory = batch.dir().to_path_buf();
            if let Some(history_path) = cleanup.history_path {
                let entry = UninstallHistoryEntry {
                    timestamp: now_seconds(),
                    display_name: "Startup cleanup".to_owned(),
                    publisher: None,
                    version: None,
                    source: "Startup".to_owned(),
                    reclaimed_bytes: 0,
                    outcome: crate::state::history::RemovalOutcome::PartialCleanup,
                    backup_dir: None,
                    quarantine_dir: Some(directory.clone()),
                    operation_id: crate::state::history::operation_id(),
                    ..Default::default()
                };
                match append_history_entries(history_path, vec![entry]) {
                    Ok(()) => load_history_snapshot(ctx, events, history_path),
                    Err(message) => emit(
                        ctx,
                        events,
                        GuiEvent::OperationFailed(format!(
                            "Could not save uninstall history: {message}"
                        )),
                    ),
                }
            }
        } else if let Err(error) = batch.discard_if_empty() {
            emit(
                ctx,
                events,
                GuiEvent::OperationFailed(format!(
                    "Could not remove the empty startup quarantine batch: {error}"
                )),
            );
        }
    }
    emit(
        ctx,
        events,
        GuiEvent::StartupBatchFinished {
            listing,
            action,
            succeeded,
            failures,
        },
    );
    removed
}

fn finish_startup_mutation(
    runtime: &GuiRuntime,
    ctx: &Context,
    events: &Sender<GuiEvent>,
    result: Result<(), StartupError>,
) {
    match result {
        Ok(()) => emit(ctx, events, GuiEvent::StartupLoaded(runtime.startup.list())),
        Err(mut error) => {
            if error.is_access_denied() {
                error
                    .message
                    .push_str(" — run elevated for machine-wide entries");
            }
            emit(ctx, events, GuiEvent::StartupFailed(error.to_string()));
        }
    }
}

/// The typed failure for a signature check that never produced a status, so
/// the GUI can clear the verifying spinner for exactly this app.
fn signature_failure(app_id: String, message: String) -> GuiEvent {
    GuiEvent::SignatureVerificationFailed { app_id, message }
}

/// The event for a command refused while an uninstall queue is active. Each
/// command that optimistically set GUI busy state gets its typed failure back,
/// so no spinner is stranded; everything else stays a generic failure.
fn busy_rejection(command: GuiCommand, message: &str) -> GuiEvent {
    match command {
        GuiCommand::StartUninstall { run_id, .. } => {
            GuiEvent::UninstallFailed(run_id, message.to_owned())
        }
        GuiCommand::ReviewForce { request, .. } => GuiEvent::ForceReviewed {
            request,
            result: Err(message.to_owned()),
        },
        GuiCommand::RemoveLinkedStartup { .. } => GuiEvent::CleanupFailed(message.to_owned()),
        GuiCommand::VerifySignature { app_id } => signature_failure(app_id, message.to_owned()),
        GuiCommand::ResolveWindowTarget => GuiEvent::WindowTargetResolved {
            result: Err(message.to_owned()),
        },
        GuiCommand::ResolveDroppedPaths { paths } => GuiEvent::DroppedTargetsResolved {
            app_ids: Vec::new(),
            unresolved: paths
                .iter()
                .map(|path| format!("{} ({message})", path.display()))
                .collect(),
        },
        GuiCommand::ResolveStartupTarget { path } => GuiEvent::StartupTargetResolved {
            path: path.display().to_string(),
            result: Err(message.to_owned()),
        },
        GuiCommand::RestoreRegistryBackup { .. } => {
            GuiEvent::RegistryBackupRestored(Err(message.to_owned()))
        }
        GuiCommand::RestoreQuarantine { directory } => GuiEvent::QuarantineRestored {
            directory,
            result: Err(message.to_owned()),
        },
        GuiCommand::PurgeQuarantine { directory, .. } => GuiEvent::QuarantinePurged {
            directory,
            result: Err(message.to_owned()),
        },
        GuiCommand::RecoverSettings { .. } => GuiEvent::SettingsRecovered(Err(message.to_owned())),
        GuiCommand::RecoverHistory => GuiEvent::HistoryRecovered(Err(message.to_owned())),
        GuiCommand::DownloadAndPrepareUpdate(_)
        | GuiCommand::CancelUpdateDownload
        | GuiCommand::ApplyPreparedUpdate => GuiEvent::UpdateFailed(message.to_owned()),
        _ => GuiEvent::OperationFailed(message.to_owned()),
    }
}

fn emit(ctx: &Context, events: &Sender<GuiEvent>, event: GuiEvent) {
    if events.send(event).is_ok() {
        ctx.request_repaint();
    }
}

fn load_import_file(
    path: &std::path::Path,
    apps: &[AppEntry],
) -> Result<crate::ui::presets_modal::LoadedPreset, String> {
    let is_bcul = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bcul"));
    if is_bcul {
        let bytes = rbu_core::read_file_bounded(path, rbu_core::MAX_BCUL_BYTES, ".bcul list")?;
        let result = rbu_core::import_bcul(&bytes, apps)?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(ToOwned::to_owned);
        Ok(crate::ui::presets_modal::LoadedPreset::from_bcul(
            result, apps, name,
        ))
    } else {
        let bytes = rbu_core::read_file_bounded(path, rbu_core::MAX_PRESET_BYTES, "preset")?;
        let text =
            String::from_utf8(bytes).map_err(|error| format!("Could not read preset: {error}"))?;
        let preset = rbu_core::parse_preset_json(&text)?;
        let resolution = rbu_core::resolve_preset(&preset, apps);
        Ok(crate::ui::presets_modal::LoadedPreset::from_rbul_with_apps(
            preset, resolution, apps,
        ))
    }
}

fn hook_config_from(options: &WizardOptions) -> rbu_core::HookConfig {
    let clean = |value: &str| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    };
    rbu_core::HookConfig {
        pre_uninstall: clean(&options.pre_uninstall_command),
        post_uninstall: clean(&options.post_uninstall_command),
    }
}

/// Worker-side Force eligibility filter. Pure and shared with unit tests.
fn force_preflight(
    apps: &[AppEntry],
    protected_ids: &BTreeSet<String>,
) -> (Vec<AppEntry>, Vec<(String, ForceIneligibility)>) {
    let mut eligible = Vec::new();
    let mut skipped = Vec::new();
    for app in apps {
        match rbu_core::force_eligibility(app, protected_ids.contains(&app.id)) {
            Ok(()) => eligible.push(app.clone()),
            Err(reason) => skipped.push((app.display_name.clone(), reason)),
        }
    }
    (eligible, skipped)
}

/// Production Force queue inputs: eligible selected targets stay separate from
/// the full installed inventory used by overlap checks.
fn force_queue_inputs(
    selected: &[AppEntry],
    installed: &[AppEntry],
    protected_ids: &BTreeSet<String>,
) -> (
    Vec<AppEntry>,
    Vec<AppEntry>,
    Vec<(String, ForceIneligibility)>,
) {
    let (eligible, skipped) = force_preflight(selected, protected_ids);
    (eligible, installed.to_vec(), skipped)
}

/// Every installed app that was not force-uninstalled stays in the junk
/// scanner's safety index, including ineligible apps from the same selection.
#[cfg(test)]
fn force_remaining_apps(all_apps: &[AppEntry], eligible: &[AppEntry]) -> Vec<AppEntry> {
    let eligible_ids: BTreeSet<&str> = eligible.iter().map(|app| app.id.as_str()).collect();
    all_apps
        .iter()
        .filter(|app| !eligible_ids.contains(app.id.as_str()))
        .cloned()
        .collect()
}

fn effective_backup(requested: bool, force_mode: bool) -> bool {
    requested || force_mode
}

/// Most specific installed app that owns `exe_path`, if any.
fn match_window_app(apps: &[AppEntry], exe_path: &Path) -> Option<String> {
    let owners = InstallOwnerIndex::build(apps.iter().map(|app| {
        (
            app.id.clone(),
            app.display_name.clone(),
            app.install_location.clone(),
        )
    }));
    owners.owner_of(exe_path).map(|(id, _)| id.to_owned())
}

fn window_target_error_message(error: &rbu_win32::WindowTargetError) -> String {
    use rbu_win32::WindowTargetError::*;
    match error {
        NoWindow => "No window is under the cursor".into(),
        OwnProcess => "That window belongs to RBU".into(),
        AccessDenied => "Cannot inspect that window (elevated or protected process)".into(),
        QueryPathFailed(code) => {
            format!("Could not read the target window's executable path (error {code})")
        }
        Win32(code) => format!("Could not inspect the target window (error {code})"),
    }
}

/// Resolve dropped paths purely (no execution): `.lnk` files go through the
/// injected resolver, then every resulting path is matched against install
/// locations with `paths_overlap` so folders, executables, and multi-app roots
/// all resolve. Unresolved entries keep the original path for the status line.
fn resolve_dropped_paths_with<F>(
    apps: &[AppEntry],
    paths: &[PathBuf],
    mut resolve_lnk: F,
) -> (Vec<String>, Vec<String>)
where
    F: FnMut(&Path) -> Result<PathBuf, String>,
{
    let app_keys: Vec<(String, String)> = apps
        .iter()
        .filter_map(|app| {
            app.install_location
                .as_deref()
                .map(|location| (app.id.clone(), normalize_path_key(location)))
        })
        .collect();
    let mut app_ids: Vec<String> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    for original in paths {
        let target = if original
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            match resolve_lnk(original) {
                Ok(path) => path,
                Err(error) => {
                    unresolved.push(format!("{} ({error})", original.display()));
                    continue;
                }
            }
        } else {
            original.clone()
        };
        let target_key = normalize_path_key(&target);
        if is_broad_drop_root(&target_key) {
            unresolved.push(format!(
                "{} (broad system or drive root refused)",
                original.display()
            ));
            continue;
        }
        let mut matched = false;
        for (id, key) in &app_keys {
            if paths_overlap(key, &target_key) {
                matched = true;
                if !app_ids.iter().any(|existing| existing == id) {
                    app_ids.push(id.clone());
                }
            }
        }
        if !matched {
            unresolved.push(original.display().to_string());
        }
    }
    (app_ids, unresolved)
}

/// Resolve a CLI target: lexical safety, safe `.lnk` parsing, reparse/missing
/// refusal, then unique install-owner lookup.
fn resolve_cli_target(apps: &[AppEntry], path: &Path) -> Result<Option<String>, String> {
    let validate_lexical = |candidate: &Path| -> Result<(), String> {
        let text = candidate
            .to_str()
            .ok_or_else(|| "target path is not valid Unicode".to_owned())?;
        if candidate.as_os_str().is_empty() {
            return Err("target path is empty".into());
        }
        if !candidate.is_absolute() {
            return Err("target path must be absolute".into());
        }
        if text.contains('"') || text.chars().any(char::is_control) {
            return Err("target path contains quotes or control characters".into());
        }
        if candidate
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err("target path must not contain '..'".into());
        }
        if rbu_core::util::is_non_disk_path(candidate) {
            return Err("UNC or device paths are refused".into());
        }
        Ok(())
    };
    validate_lexical(path)?;
    let target = if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
    {
        let resolved =
            rbu_win32::resolve_shortcut_target(path).map_err(|error| error.to_string())?;
        validate_lexical(&resolved)?;
        resolved
    } else {
        path.to_path_buf()
    };
    let mut current = Some(target.as_path());
    while let Some(candidate) = current {
        if candidate.as_os_str().is_empty() {
            break;
        }
        match std::fs::symlink_metadata(candidate) {
            Ok(metadata) => {
                if is_reparse_metadata(&metadata) {
                    return Err("target path contains a reparse point".into());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("could not inspect target: {error}")),
        }
        current = candidate.parent();
    }
    let metadata = std::fs::symlink_metadata(&target)
        .map_err(|_| format!("target {} no longer exists", target.display()))?;
    if is_reparse_metadata(&metadata) {
        return Err("target is a symlink or reparse point".into());
    }
    let owners = InstallOwnerIndex::build(apps.iter().map(|app| {
        (
            app.id.clone(),
            app.display_name.clone(),
            app.install_location.clone(),
        )
    }));
    Ok(owners.unique_owner_of(&target).map(|(id, _)| id.to_owned()))
}

fn is_reparse_metadata(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// A dropped drive root or shared Windows folder is a container, not an app:
/// matching its children would silently select unrelated applications.
fn is_broad_drop_root(normalized_key: &str) -> bool {
    let bytes = normalized_key.as_bytes();
    let drive_root =
        bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    drive_root
        || matches!(
            normalized_key,
            r"c:\program files" | r"c:\program files (x86)" | r"c:\windows" | r"c:\programdata"
        )
}

/// Resolve `explorer.exe` from `%SystemRoot%` rather than `PATH`.
///
/// `PATH` can contain user-writable directories, so an `explorer.exe` dropped
/// there would run instead of the shell. The system directory is admin-only.
fn explorer_program() -> Result<PathBuf, String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| "SystemRoot is not set".to_owned())?;
    explorer_in(&root).ok_or_else(|| format!("{} is missing", root.join("explorer.exe").display()))
}

/// The resolved `explorer.exe` inside `system_root`, when it exists.
fn explorer_in(system_root: &Path) -> Option<PathBuf> {
    let program = system_root.join("explorer.exe");
    program.is_file().then_some(program)
}

/// Refuse to open a target that is no longer a directory.
fn validate_open_target(target: &Path) -> Result<(), String> {
    if rbu_core::safety::checked_local_path(&rbu_win32::Win32FileSystem, target).is_ok()
        && target.is_dir()
    {
        Ok(())
    } else {
        Err(format!("{} is no longer available", target.display()))
    }
}

/// Open `target` in Explorer, returning the user-facing failure message so every
/// caller reports it the same way.
fn open_in_explorer(target: &Path) -> Result<(), String> {
    validate_open_target(target)?;
    let explorer = explorer_program()?;
    std::process::Command::new(explorer)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open {}: {error}", target.display()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WebSearchRequest {
    DefaultBrowser(String),
    Url(String),
}

impl WebSearchRequest {
    fn execute(&self) -> Result<rbu_win32::browser::BrowserAction, rbu_win32::Win32Error> {
        match self {
            Self::DefaultBrowser(query) => rbu_win32::browser::open_default_browser_search(query),
            Self::Url(url) => rbu_win32::browser::open_url_in_default_browser(url),
        }
    }
}

fn web_search_request(engine: SearchEngine, query: &str) -> Result<WebSearchRequest, &'static str> {
    let query = rbu_win32::browser::sanitize_search_query(query);
    if query.is_empty() {
        return Err("Search query is empty");
    }
    match engine {
        SearchEngine::BrowserDefault => Ok(WebSearchRequest::DefaultBrowser(query)),
        _ => crate::state::view_model::web_search_url(engine, &query)
            .map(WebSearchRequest::Url)
            .ok_or("No URL for the selected search engine"),
    }
}

/// `%SystemRoot%\System32\Tasks`, the folder the scanner reports tasks from.
fn scheduled_tasks_root(runtime: &GuiRuntime) -> Option<PathBuf> {
    runtime
        .paths
        .windows_dir
        .as_ref()
        .map(|root| root.join(r"System32\Tasks"))
}

/// Task XML is tiny metadata; cap the read so a corrupt path cannot balloon it.
const SCHEDULED_TASK_XML_LIMIT: usize = 256 * 1024;

/// Read a scheduled-task XML as text. Task Scheduler stores UTF-16 LE, which
/// `read_to_string` rejects as invalid UTF-8, so decode the raw bytes instead.
/// Empty bytes are unreadable, reported as `None` so callers can skip or
/// refuse rather than classify an empty definition.
fn read_scheduled_task_xml(fs: &dyn FileSystem, path: &Path) -> std::io::Result<Option<String>> {
    let bytes = fs.read_prefix(path, SCHEDULED_TASK_XML_LIMIT)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    Ok(Some(rbu_core::util::decode_text(&bytes)))
}

/// Scope of every scheduled-task candidate, read from its definition file.
///
/// `rbu-win32` owns the principal rules; this only supplies the file contents.
/// A definition that cannot be read is left out, which the review step treats
/// as "unknown" and gates conservatively (elevation required).
fn scheduled_task_scopes(
    runtime: &GuiRuntime,
    candidates: &[JunkCandidate],
) -> BTreeMap<String, StartupScope> {
    let mut scopes = BTreeMap::new();
    for candidate in candidates {
        if candidate.kind != rbu_core::JunkKind::ScheduledTask {
            continue;
        }
        let Some(path) = candidate.path.as_ref() else {
            continue;
        };
        let Ok(Some(xml)) = read_scheduled_task_xml(runtime.fs.as_ref(), path) else {
            continue;
        };
        scopes.insert(candidate.id.clone(), rbu_win32::scheduled_task_scope(&xml));
    }
    scopes
}

/// Disable a scheduled task the leftover scan flagged for manual review.
///
/// The existing `rbu-win32` disable flow runs through the startup store; this
/// adds the two guards the review step needs: the task has to resolve to a
/// path inside the task tree, and a machine-wide task cannot be changed from an
/// unelevated process, so the attempt is refused before COM touches anything.
fn disable_scheduled_task(runtime: &GuiRuntime, task_file: &Path) -> Result<String, String> {
    let Some(tasks_root) = scheduled_tasks_root(runtime) else {
        return Err("Could not resolve the scheduled task folder.".to_owned());
    };
    let Some(location) = rbu_win32::scheduled_task_location(&tasks_root, task_file) else {
        return Err(format!(
            "{} is not a scheduled task definition.",
            task_file.display()
        ));
    };
    let xml = read_scheduled_task_xml(runtime.fs.as_ref(), task_file)
        .map_err(|error| format!("Could not read the task definition: {error}"))?
        .ok_or_else(|| "Could not read the task definition: file is empty".to_owned())?;
    let scope = rbu_win32::scheduled_task_scope(&xml);
    if scope == StartupScope::Machine && !runtime.elevated {
        return Err(
            "This task is machine-wide; restart RBU as administrator to disable it.".to_owned(),
        );
    }
    let name = location.rsplit('\\').next().unwrap_or(&location).to_owned();
    let entry = StartupEntry::new(
        name,
        "",
        StartupSource::ScheduledTask,
        scope,
        true,
        location.clone(),
    );
    runtime
        .startup
        .set_enabled(&entry, false, false)
        .map(|()| format!("Task disabled: {location}"))
        .map_err(|error| format!("Could not disable {location}: {}", error.message))
}

/// Import the `.reg` files one run wrote before deleting registry leftovers.
///
/// Verified v2 manifests are re-verified before any `reg.exe` spawn; legacy
/// unhashed folders are only reachable after the UI's explicit unverified
/// confirmation, and still get reparse/traversal refusal.
fn restore_registry_backups(
    directory: &Path,
    allow_legacy_unverified: bool,
) -> Result<String, String> {
    use rbu_core::junk::{inspect_backup_contents, legacy_backup_files};
    let total;
    let report = match inspect_backup_contents(directory)? {
        Some(verified) => {
            total = verified.files.len();
            rbu_win32::import_verified_backup(&verified)
        }
        None => {
            if !allow_legacy_unverified {
                return Err(
                    "Refusing to restore an unverified legacy backup without explicit confirmation."
                        .to_owned(),
                );
            }
            let (_root, files) = legacy_backup_files(directory)?;
            total = files.len();
            rbu_win32::import_registry_backups(&files)
        }
    };
    match report.failures.first() {
        None => Ok(format!(
            "Restored {} registry backup(s) from {}.",
            report.imported,
            directory.display()
        )),
        Some(failure) => Err(format!(
            "Restored {} of {} backup(s). {} not imported. {} failed: {}",
            report.imported,
            total,
            total.saturating_sub(report.imported),
            failure.path.display(),
            failure.message
        )),
    }
}

/// Accept only a real batch directory directly under the pinned quarantine
/// root. History entries are user-editable data, so a path is never trusted.
fn quarantine_batch_dir(
    store: Option<&rbu_core::quarantine::QuarantineStore>,
    directory: &Path,
) -> Result<PathBuf, String> {
    let Some(store) = store else {
        return Err("quarantine root is not available".into());
    };
    let Some(name) = directory.file_name().and_then(|name| name.to_str()) else {
        return Err("invalid quarantine batch directory".into());
    };
    rbu_core::quarantine::validate_batch_id(name).map_err(|error| error.to_string())?;
    let Some(parent) = directory.parent() else {
        return Err("invalid quarantine batch directory".into());
    };
    if normalize_path_key(parent) != normalize_path_key(store.root()) {
        return Err(format!(
            "refusing a batch outside the quarantine root: {}",
            directory.display()
        ));
    }
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.is_dir() => Ok(directory.to_path_buf()),
        Ok(_) => Err(format!(
            "quarantine batch is not a directory: {}",
            directory.display()
        )),
        Err(error) => Err(format!(
            "quarantine batch not found at {}: {error}",
            directory.display()
        )),
    }
}

fn restore_quarantine_batch(
    store: Option<&rbu_core::quarantine::QuarantineStore>,
    mover: &dyn rbu_core::quarantine::QuarantineMover,
    platform: &dyn rbu_core::quarantine::QuarantinePlatform,
    directory: &Path,
) -> Result<rbu_core::quarantine::RestoreReport, String> {
    let directory = quarantine_batch_dir(store, directory)?;
    rbu_core::quarantine::restore_quarantine_batch(&directory, mover, platform)
        .map_err(|error| error.to_string())
}

fn purge_quarantine_batch(
    store: Option<&rbu_core::quarantine::QuarantineStore>,
    remover: &dyn rbu_core::ports::FileRemover,
    directory: &Path,
    integrity: &str,
) -> Result<rbu_core::quarantine::PurgeReport, String> {
    let directory = quarantine_batch_dir(store, directory)?;
    let (report, _, metadata_error) =
        rbu_core::quarantine::purge_with_metadata(&directory, remover, integrity)
            .map_err(|error| error.to_string())?;
    if let Some(error) = metadata_error {
        return Err(format!(
            "payloads were purged but the batch metadata could not be removed: {error}"
        ));
    }
    Ok(report)
}

/// Write the selected apps in the format the export dialog picked.
///
/// The encoders live in `rbu_core::export`, so the bytes are the ones
/// `rbu export` writes, and the id list is the input `rbu uninstall <file>`
/// parses.
fn export_selection(
    path: &Path,
    format: ExportFormat,
    app_ids: &[String],
    apps: &[AppEntry],
) -> Result<String, String> {
    let selected: Vec<AppEntry> = app_ids
        .iter()
        .filter_map(|id| apps.iter().find(|app| &app.id == id).cloned())
        .collect();
    if selected.is_empty() {
        return Err("None of the selected apps are still available.".to_owned());
    }
    let bytes = match format {
        ExportFormat::AppIds => {
            let ids: Vec<String> = selected.iter().map(|app| app.id.clone()).collect();
            rbu_core::app_id_list(&ids).into_bytes()
        }
        ExportFormat::Csv => rbu_core::csv_bytes(&selected),
        ExportFormat::Json => rbu_core::json_bytes(&selected)
            .map_err(|error| format!("Could not encode JSON: {error}"))?,
    };
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        RealFileWriter
            .create_dir_all(parent)
            .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }
    RealFileWriter
        .write(path, &bytes)
        .map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    Ok(format!(
        "Exported {} app(s) to {}",
        selected.len(),
        path.display()
    ))
}

/// Open Services in the Microsoft Management Console.
fn open_services() -> Result<(), String> {
    let program = rbu_win32::system32_executable("mmc.exe")
        .map_err(|error| format!("Could not find mmc.exe: {error}"))?;
    std::process::Command::new(program)
        .arg("services.msc")
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open Services: {error}"))
}

#[cfg(test)]
mod tests {
    use crate::i18n::UiLanguage;
    #[test]
    fn rescan_distinguishes_a_dead_key_from_a_reinstalled_or_pending_app() {
        use rbu_core::{
            AppEntry, AppSource, RealFileSystem, RegistryHive, RegistryKey, RegistryView,
        };
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("uninstall.exe");
        let mut old = AppEntry::new("id", "Example", AppSource::Registry);
        old.registry_key = Some(RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Example",
        ));
        old.uninstall_string = Some(format!("\"{}\"", file.display()));
        let mut current = old.clone();
        assert!(super::same_removed_entry(
            &current,
            &old,
            false,
            &RealFileSystem
        ));
        current.version = Some("2".into());
        assert!(!super::same_removed_entry(
            &current,
            &old,
            false,
            &RealFileSystem
        ));
        std::fs::write(&file, b"pending").unwrap();
        assert!(!super::same_removed_entry(
            &old,
            &old,
            false,
            &RealFileSystem
        ));
        assert!(super::same_removed_entry(&old, &old, true, &RealFileSystem));
    }

    #[test]
    fn name_search_rejects_partial_inventory() {
        let mut report = rbu_core::DiscoveryReport {
            apps: vec![rbu_core::AppEntry::new(
                "a",
                "Example",
                rbu_core::AppSource::Registry,
            )],
            failures: vec![],
        };
        assert!(super::complete_inventory(report.clone()).is_ok());
        report.failures.push(rbu_core::ProviderFailure {
            provider: "registry".into(),
            message: "unavailable".into(),
        });
        assert!(super::complete_inventory(report).is_err());
    }

    use super::*;
    use rbu_core::{StartupManager, StartupStore};

    struct StartupCapturePlatform;

    impl QuarantinePlatform for StartupCapturePlatform {
        fn import_startup_registry(
            &self,
            _file: &rbu_core::junk::VerifiedBackupFile,
            _backup: &rbu_core::quarantine::StartupBackupRef,
        ) -> Result<(), rbu_core::quarantine::PlatformRestoreError> {
            Err(rbu_core::quarantine::PlatformRestoreError::platform(
                "unused",
            ))
        }

        fn restore_startup_folder(
            &self,
            _file: &rbu_core::junk::VerifiedBackupFile,
            _original_path: &Path,
        ) -> Result<(), rbu_core::quarantine::PlatformRestoreError> {
            Err(rbu_core::quarantine::PlatformRestoreError::platform(
                "unused",
            ))
        }

        fn restore_startup_task(
            &self,
            _file: &rbu_core::junk::VerifiedBackupFile,
            _location: &str,
        ) -> Result<(), rbu_core::quarantine::PlatformRestoreError> {
            Err(rbu_core::quarantine::PlatformRestoreError::platform(
                "unused",
            ))
        }

        fn import_registry_backup(
            &self,
            _verified: &rbu_core::junk::VerifiedBackup,
        ) -> Result<(), String> {
            Err("unused".into())
        }

        fn capture_startup(
            &self,
            entry: &StartupEntry,
            dest_dir: &Path,
        ) -> Result<rbu_core::quarantine::StartupCapture, String> {
            let payload = b"captured-startup";
            let meta = format!("Name: {}\n", entry.name);
            std::fs::write(dest_dir.join("entry.reg"), payload).map_err(|e| e.to_string())?;
            std::fs::write(dest_dir.join("entry.txt"), meta.as_bytes())
                .map_err(|e| e.to_string())?;
            use rbu_core::quarantine::CapturedStartupFile;
            Ok(rbu_core::quarantine::StartupCapture {
                files: vec![
                    CapturedStartupFile {
                        file: "entry.reg".into(),
                        bytes: payload.len() as u64,
                        sha256: rbu_core::update::sha256_bytes(payload),
                    },
                    CapturedStartupFile {
                        file: "entry.txt".into(),
                        bytes: meta.len() as u64,
                        sha256: rbu_core::update::sha256_bytes(meta.as_bytes()),
                    },
                ],
                original_path: None,
                registry_view: Some(64),
            })
        }
    }

    struct FailingCapturePlatform;

    impl QuarantinePlatform for FailingCapturePlatform {
        fn import_startup_registry(
            &self,
            _file: &rbu_core::junk::VerifiedBackupFile,
            _backup: &rbu_core::quarantine::StartupBackupRef,
        ) -> Result<(), rbu_core::quarantine::PlatformRestoreError> {
            Err(rbu_core::quarantine::PlatformRestoreError::platform(
                "unused",
            ))
        }

        fn restore_startup_folder(
            &self,
            _file: &rbu_core::junk::VerifiedBackupFile,
            _original_path: &Path,
        ) -> Result<(), rbu_core::quarantine::PlatformRestoreError> {
            Err(rbu_core::quarantine::PlatformRestoreError::platform(
                "unused",
            ))
        }

        fn restore_startup_task(
            &self,
            _file: &rbu_core::junk::VerifiedBackupFile,
            _location: &str,
        ) -> Result<(), rbu_core::quarantine::PlatformRestoreError> {
            Err(rbu_core::quarantine::PlatformRestoreError::platform(
                "unused",
            ))
        }

        fn import_registry_backup(
            &self,
            _verified: &rbu_core::junk::VerifiedBackup,
        ) -> Result<(), String> {
            Err("unused".into())
        }

        fn capture_startup(
            &self,
            _entry: &StartupEntry,
            _dest_dir: &Path,
        ) -> Result<rbu_core::quarantine::StartupCapture, String> {
            Err("injected capture failure".into())
        }
    }

    fn startup_quarantine() -> (tempfile::TempDir, QuarantineStore) {
        let temp = tempfile::tempdir().unwrap();
        let store = QuarantineStore::new(temp.path().join("quarantine"));
        (temp, store)
    }

    #[test]
    fn explorer_is_resolved_from_the_system_root_only() {
        let root = tempfile::tempdir().unwrap();
        assert!(
            explorer_in(root.path()).is_none(),
            "an empty root must not resolve an explorer"
        );

        let program = root.path().join("explorer.exe");
        std::fs::write(&program, b"MZ").unwrap();
        assert_eq!(explorer_in(root.path()), Some(program));
    }

    #[test]
    fn explorer_never_falls_back_to_path() {
        // Only `%SystemRoot%` is consulted: a real explorer.exe on PATH is not
        // evidence that a given system root contains one.
        let root = tempfile::tempdir().unwrap();
        assert!(explorer_in(root.path()).is_none());
    }

    #[test]
    fn open_target_guard_rejects_files_and_missing_directories() {
        let dir = tempfile::tempdir().unwrap();
        assert!(validate_open_target(dir.path()).is_ok());

        let file = dir.path().join("not-a-dir.exe");
        std::fs::write(&file, b"MZ").unwrap();
        let error = validate_open_target(&file).expect_err("a file must be refused");
        assert!(error.contains("no longer available"), "{error}");

        let missing = dir.path().join("gone");
        let error = validate_open_target(&missing).expect_err("a missing dir must be refused");
        assert!(error.contains("no longer available"), "{error}");
    }

    #[test]
    fn utf16le_bom_task_xml_decodes_to_machine_scope() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("machine-task.xml");
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task><Principals><Principal id="Author"><UserId>S-1-5-18</UserId></Principal></Principals></Task>"#;
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(&path, &bytes).unwrap();

        // Task Scheduler's UTF-16 LE must not go through `read_to_string`.
        assert!(RealFileSystem.read_to_string(&path).is_err());

        let decoded = read_scheduled_task_xml(&RealFileSystem, &path)
            .unwrap()
            .expect("a non-empty task definition must decode");
        assert_eq!(
            rbu_win32::scheduled_task_scope(&decoded),
            StartupScope::Machine
        );

        let empty = dir.path().join("empty-task.xml");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(
            read_scheduled_task_xml(&RealFileSystem, &empty).unwrap(),
            None
        );
    }

    #[test]
    fn history_inspects_one_shared_directory_once_per_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.reg");
        std::fs::write(&file, b"x").unwrap();
        let entries = vec![
            UninstallHistoryEntry {
                backup_dir: Some(dir.path().to_owned()),
                ..Default::default()
            };
            100
        ];
        let mut calls = 0;
        let mut inspect = |path: &Path| {
            calls += 1;
            crate::state::history::inspect_backup_folder(path, UiLanguage::En)
        };
        assert_eq!(history_backup_cache_with(&entries, &mut inspect).len(), 100);
        std::fs::remove_file(file).unwrap();
        assert!(history_backup_cache_with(&entries, &mut inspect).is_empty());
        assert_eq!(calls, 2);
        assert!(restore_registry_backups(dir.path(), false).is_err());
    }

    #[test]
    fn history_backup_cache_indexes_only_reg_backups() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("backups");
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("b.reg"), b"x").unwrap();
        std::fs::write(backup.join("a.REG"), b"x").unwrap();
        std::fs::write(backup.join("notes.txt"), b"x").unwrap();
        let entries = vec![
            UninstallHistoryEntry {
                display_name: "Ghost".into(),
                backup_dir: Some(backup.clone()),
                ..UninstallHistoryEntry::default()
            },
            UninstallHistoryEntry {
                display_name: "NoBackup".into(),
                ..UninstallHistoryEntry::default()
            },
            UninstallHistoryEntry {
                display_name: "Gone".into(),
                backup_dir: Some(dir.path().join("missing")),
                ..UninstallHistoryEntry::default()
            },
        ];
        let cache = history_backup_cache(&entries);
        assert_eq!(cache.len(), 1);
        let folder = &cache[&0];
        assert_eq!(
            folder.directory,
            rbu_core::FileSystem::canonicalize(&rbu_core::RealFileSystem, &backup).unwrap()
        );
        assert_eq!(
            folder.health,
            rbu_core::junk::BackupHealth::LegacyUnverified
        );
        assert_eq!(
            folder
                .files
                .iter()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            vec!["a.REG".to_string(), "b.reg".to_string()]
        );
    }

    #[test]
    fn busy_rejection_maps_each_command_to_its_typed_failure() {
        match busy_rejection(
            GuiCommand::VerifySignature {
                app_id: "app-1".to_owned(),
            },
            "busy",
        ) {
            GuiEvent::SignatureVerificationFailed { app_id, message } => {
                assert_eq!(app_id, "app-1");
                assert_eq!(message, "busy");
            }
            _ => panic!("a refused signature check must fail typed, with its app id"),
        }
        match busy_rejection(
            GuiCommand::RestoreRegistryBackup {
                directory: PathBuf::from("backup"),
                allow_legacy_unverified: false,
            },
            "busy",
        ) {
            GuiEvent::RegistryBackupRestored(Err(message)) => assert_eq!(message, "busy"),
            _ => panic!("a refused registry restore must report through the restore result"),
        }
        match busy_rejection(
            GuiCommand::RestoreQuarantine {
                directory: PathBuf::from("batch"),
            },
            "busy",
        ) {
            GuiEvent::QuarantineRestored {
                directory,
                result: Err(message),
            } => {
                assert_eq!(directory, PathBuf::from("batch"));
                assert_eq!(message, "busy");
            }
            _ => panic!("a refused quarantine restore must report through its result"),
        }
        match busy_rejection(
            GuiCommand::PurgeQuarantine {
                integrity: String::new(),
                directory: PathBuf::from("batch"),
            },
            "busy",
        ) {
            GuiEvent::QuarantinePurged {
                directory,
                result: Err(message),
            } => {
                assert_eq!(directory, PathBuf::from("batch"));
                assert_eq!(message, "busy");
            }
            _ => panic!("a refused quarantine purge must report through its result"),
        }
        let update_commands = [
            GuiCommand::DownloadAndPrepareUpdate(Box::new(UpdateInfo {
                latest: crate::update::Version::parse("9.9.9").unwrap(),
                html_url: String::new(),
                notes: String::new(),
                assets: Vec::new(),
            })),
            GuiCommand::CancelUpdateDownload,
            GuiCommand::ApplyPreparedUpdate,
        ];
        for command in update_commands {
            match busy_rejection(command, "busy") {
                GuiEvent::UpdateFailed(message) => assert_eq!(message, "busy"),
                _ => panic!("a refused update command must fail the update"),
            }
        }
        match busy_rejection(
            GuiCommand::Rescan {
                include_windows_features: false,
                include_windows_updates: false,
                bypass_cache: false,
                cancel: rbu_core::CancellationToken::new(),
            },
            "busy",
        ) {
            GuiEvent::OperationFailed(message) => assert_eq!(message, "busy"),
            _ => panic!("any other refused command stays a generic failure"),
        }
        for command in [
            GuiCommand::SetStartupBatch {
                entries: vec![fake_entry("a", false)],
                enabled: true,
            },
            GuiCommand::DeleteStartupBatch {
                entries: vec![fake_entry("a", true)],
            },
        ] {
            match busy_rejection(command, "busy") {
                GuiEvent::OperationFailed(message) => assert_eq!(message, "busy"),
                _ => panic!("a refused startup batch stays a generic failure"),
            }
        }
    }

    #[derive(Default)]
    struct FakeStartupStore {
        entries: Mutex<Vec<StartupEntry>>,
        list_calls: std::sync::atomic::AtomicUsize,
        errors: Mutex<BTreeMap<String, StartupError>>,
        toggles: Mutex<Vec<(String, bool)>>,
        deletes: Mutex<Vec<String>>,
        no_effect: bool,
        partial_after_delete: bool,
    }

    impl StartupStore for FakeStartupStore {
        fn entries(&self) -> StartupListing {
            self.list_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            StartupListing {
                entries: self.entries.lock().unwrap().clone(),
                failures: if self.partial_after_delete && !self.deletes.lock().unwrap().is_empty() {
                    vec![rbu_core::StartupFailure::new(
                        StartupSource::Run,
                        "read failed",
                    )]
                } else {
                    vec![]
                },
            }
        }

        fn set_enabled(&self, entry: &StartupEntry, enabled: bool) -> Result<(), StartupError> {
            if let Some(error) = self.errors.lock().unwrap().get(&entry.id).cloned() {
                return Err(error);
            }
            self.toggles
                .lock()
                .unwrap()
                .push((entry.id.clone(), enabled));
            for stored in self.entries.lock().unwrap().iter_mut() {
                if stored.id == entry.id {
                    stored.enabled = enabled;
                }
            }
            Ok(())
        }

        fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
            if let Some(error) = self.errors.lock().unwrap().get(&entry.id).cloned() {
                return Err(error);
            }
            self.deletes.lock().unwrap().push(entry.id.clone());
            if self.no_effect {
                return Ok(());
            }
            self.entries
                .lock()
                .unwrap()
                .retain(|stored| stored.id != entry.id);
            Ok(())
        }
    }

    #[test]
    fn startup_does_not_claim_success_on_no_effect_or_incomplete_readback() {
        for no_effect in [true, false] {
            let entry = fake_entry("Stale", true);
            let (_temp, qstore) = startup_quarantine();
            let platform = StartupCapturePlatform;
            let manager = StartupManager::new(Arc::new(FakeStartupStore {
                entries: Mutex::new(vec![entry.clone()]),
                no_effect,
                partial_after_delete: !no_effect,
                ..Default::default()
            }));
            let (tx, rx) = std::sync::mpsc::channel();
            let removed = super::finish_startup_batch(
                &manager,
                &egui::Context::default(),
                &tx,
                std::slice::from_ref(&entry.id),
                BulkAction::Delete,
                std::slice::from_ref(&entry),
                StartupCleanupContext {
                    store: Some(&qstore),
                    platform: Some(&platform),
                    history_path: None,
                },
            );
            assert!(removed.is_empty());
            let GuiEvent::StartupBatchFinished {
                succeeded,
                failures,
                ..
            } = rx.recv().unwrap()
            else {
                panic!()
            };
            assert_eq!(succeeded, 0);
            assert_eq!(failures.len(), 1);
            assert_eq!(failures[0].name, "Stale");
        }
    }

    #[test]
    fn startup_scan_only_receives_successful_deletes() {
        let good = fake_entry("Good", true);
        let denied = fake_entry("Denied", true);
        let ids = vec![good.id.clone(), denied.id.clone()];
        let reviewed = vec![good.clone(), denied.clone()];
        let (store, manager) = fake_manager(reviewed.clone());
        store
            .errors
            .lock()
            .unwrap()
            .insert(denied.id, StartupError::new(5, "denied"));
        let (tx, _rx) = std::sync::mpsc::channel();
        let ctx = egui::Context::default();
        let (_temp, qstore) = startup_quarantine();
        let platform = StartupCapturePlatform;
        let removed = super::finish_startup_batch(
            &manager,
            &ctx,
            &tx,
            &ids,
            BulkAction::Delete,
            &reviewed,
            StartupCleanupContext {
                store: Some(&qstore),
                platform: Some(&platform),
                history_path: None,
            },
        );
        assert_eq!(removed, vec![good]);
        assert!(super::finish_startup_batch(
            &manager,
            &ctx,
            &tx,
            &ids,
            BulkAction::Delete,
            &reviewed,
            StartupCleanupContext {
                store: Some(&qstore),
                platform: Some(&platform),
                history_path: None,
            }
        )
        .is_empty());
        assert!(super::finish_startup_batch(
            &manager,
            &ctx,
            &tx,
            &ids,
            BulkAction::Disable,
            &reviewed,
            StartupCleanupContext::default()
        )
        .is_empty());
    }

    #[test]
    fn startup_delete_rejects_replaced_commands_and_restored_files() {
        let current = fake_entry("Example", true);
        let (_store, manager) = fake_manager(vec![current.clone()]);
        for restored in [false, true] {
            let mut old = current.clone();
            if restored {
                old.missing_target = Some(r"C:\Demo.exe".into());
            } else {
                old.command = "previous.exe".to_owned();
            }
            let (listing, succeeded, failures) = run_startup_batch(
                &manager,
                std::slice::from_ref(&current.id),
                BulkAction::Delete,
                &[old],
                None,
                None,
            );
            assert_eq!(listing.entries.len(), 1);
            assert_eq!(succeeded, 0);
            assert_eq!(failures.len(), 1);
        }
    }

    fn fake_entry(name: &str, enabled: bool) -> StartupEntry {
        StartupEntry::new(
            name,
            format!("{name}.exe"),
            StartupSource::Run,
            StartupScope::User,
            enabled,
            format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\{name}"),
        )
    }

    fn fake_manager(entries: Vec<StartupEntry>) -> (Arc<FakeStartupStore>, StartupManager) {
        let store = Arc::new(FakeStartupStore {
            entries: Mutex::new(entries),
            ..Default::default()
        });
        let manager = StartupManager::new(store.clone());
        (store, manager)
    }

    fn list_calls(store: &FakeStartupStore) -> usize {
        store.list_calls.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn v05_batch_rejects_task_changed_since_ui_review() {
        let mut reviewed = StartupEntry::new(
            "Task",
            "app.exe",
            StartupSource::ScheduledTask,
            StartupScope::User,
            true,
            r"\Task",
        );
        reviewed.task_xml_sha256 = Some("old".into());
        let mut current = reviewed.clone();
        current.task_xml_sha256 = Some("changed".into());
        let (store, manager) = fake_manager(vec![current.clone()]);
        let ids = [current.id.clone()];
        let (_, count, errors) =
            run_startup_batch(&manager, &ids, BulkAction::Disable, &[reviewed], None, None);
        assert_eq!((count, errors.len()), (0, 1));
        assert!(store.toggles.lock().unwrap().is_empty());
        let (_, count, errors) =
            run_startup_batch(&manager, &ids, BulkAction::Disable, &[current], None, None);
        assert_eq!((count, errors.len()), (1, 0));
    }

    #[test]
    fn batch_lists_exactly_twice_for_a_multi_id_batch() {
        let entries = vec![
            fake_entry("Alpha", true),
            fake_entry("Beta", true),
            fake_entry("Gamma", true),
        ];
        let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        let (store, manager) = fake_manager(entries);
        let (listing, succeeded, failures) =
            run_startup_batch(&manager, &ids, BulkAction::Disable, &[], None, None);
        assert_eq!(list_calls(&store), 2);
        assert_eq!(succeeded, 3);
        assert!(failures.is_empty(), "{failures:?}");
        assert!(listing.entries.iter().all(|entry| !entry.enabled));
    }

    #[test]
    fn batch_continues_after_failures_and_aggregates_them() {
        let entries = vec![
            fake_entry("Alpha", true),
            fake_entry("Beta", true),
            fake_entry("Gamma", true),
            fake_entry("Delta", true),
        ];
        let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        let (store, manager) = fake_manager(entries);
        store
            .errors
            .lock()
            .unwrap()
            .insert(ids[1].clone(), StartupError::new(5, "denied"));
        store
            .errors
            .lock()
            .unwrap()
            .insert(ids[2].clone(), StartupError::new(42, "boom"));
        let (_listing, succeeded, failures) =
            run_startup_batch(&manager, &ids, BulkAction::Disable, &[], None, None);
        assert_eq!(list_calls(&store), 2);
        assert_eq!(succeeded, 2);
        assert_eq!(failures.len(), 2);
        assert_eq!(failures[0].name, "Beta");
        assert!(
            failures[0]
                .message
                .contains("run elevated for machine-wide entries"),
            "{}",
            failures[0].message
        );
        assert_eq!(failures[1].name, "Gamma");
        assert!(
            failures[1].message.contains("startup error 42: boom"),
            "{}",
            failures[1].message
        );
        assert!(!failures[1].message.contains("run elevated"));
        let toggles = store.toggles.lock().unwrap().clone();
        assert_eq!(
            toggles,
            vec![(ids[0].clone(), false), (ids[3].clone(), false)]
        );
    }

    #[test]
    fn batch_missing_id_fails_without_extra_list_calls() {
        let entries = vec![fake_entry("Alpha", true)];
        let mut ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        ids.push("run:gone".to_owned());
        let (store, manager) = fake_manager(entries);
        let (_listing, succeeded, failures) =
            run_startup_batch(&manager, &ids, BulkAction::Disable, &[], None, None);
        assert_eq!(list_calls(&store), 2);
        assert_eq!(succeeded, 1);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].id, "run:gone");
        assert_eq!(failures[0].name, "run:gone");
        assert!(
            failures[0]
                .message
                .contains("startup entry no longer exists"),
            "{}",
            failures[0].message
        );
    }

    #[test]
    fn batch_dedupes_ids_case_insensitively() {
        let entries = vec![fake_entry("Alpha", true), fake_entry("Beta", true)];
        let mut ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        ids.push(ids[0].to_uppercase());
        ids.push(ids[1].to_uppercase());
        // Reorder so the uppercase duplicates follow their lowercase first-seen ids.
        let (store, manager) = fake_manager(entries);
        let (_listing, succeeded, failures) =
            run_startup_batch(&manager, &ids, BulkAction::Disable, &[], None, None);
        assert_eq!(succeeded, 2);
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(store.toggles.lock().unwrap().len(), 2);
    }

    #[test]
    fn batch_delete_removes_every_target() {
        let entries = vec![
            fake_entry("Alpha", true),
            fake_entry("Beta", true),
            fake_entry("Gamma", true),
        ];
        let ids: Vec<String> = entries
            .iter()
            .take(2)
            .map(|entry| entry.id.clone())
            .collect();
        let kept = entries[2].clone();
        let (store, manager) = fake_manager(entries.clone());
        let (_temp, qstore) = startup_quarantine();
        let platform = StartupCapturePlatform;
        let mut batch = qstore.create_batch(Vec::new()).unwrap();
        let (listing, succeeded, failures) = run_startup_batch(
            &manager,
            &ids,
            BulkAction::Delete,
            &entries,
            Some(&mut batch),
            Some(&platform),
        );
        assert_eq!(list_calls(&store), 2);
        assert_eq!(succeeded, 2);
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(listing.entries, vec![kept]);
        assert_eq!(*store.deletes.lock().unwrap(), ids);
        assert_eq!(batch.manifest().startup_backups.len(), 2);
    }

    #[test]
    fn startup_delete_does_not_run_when_recovery_capture_fails() {
        let entry = fake_entry("CaptureMe", true);
        let (store, manager) = fake_manager(vec![entry.clone()]);
        let (_temp, qstore) = startup_quarantine();
        let mut batch = qstore.create_batch(Vec::new()).unwrap();
        let (listing, succeeded, failures) = run_startup_batch(
            &manager,
            std::slice::from_ref(&entry.id),
            BulkAction::Delete,
            std::slice::from_ref(&entry),
            Some(&mut batch),
            Some(&FailingCapturePlatform),
        );
        assert_eq!(succeeded, 0);
        assert_eq!(failures.len(), 1);
        assert!(failures[0].message.contains("recovery capture failed"));
        assert_eq!(listing.entries.len(), 1);
        assert!(store.deletes.lock().unwrap().is_empty());
        assert!(batch.manifest().startup_backups.is_empty());
        let startup_root = batch.dir().join("startup");
        assert!(startup_root
            .read_dir()
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(true));
    }

    #[test]
    fn signature_failure_carries_the_app_id() {
        // Both pre-check failures in the VerifySignature handler (app gone, no
        // local uninstaller executable) report through this constructor, so the
        // GUI clears the spinner for the app the user actually clicked.
        match signature_failure(
            "app-9".to_owned(),
            "No local uninstaller executable was found for App".to_owned(),
        ) {
            GuiEvent::SignatureVerificationFailed { app_id, message } => {
                assert_eq!(app_id, "app-9");
                assert!(message.contains("No local uninstaller"), "{message}");
            }
            _ => panic!("expected a typed signature failure carrying the app id"),
        }
    }

    fn force_test_app(
        id: &str,
        source: rbu_core::AppSource,
        installer_type: rbu_core::InstallerType,
        location: Option<&str>,
    ) -> AppEntry {
        let mut app = AppEntry::new(id, id, source);
        app.installer_type = installer_type;
        app.install_location = location.map(PathBuf::from);
        app
    }

    #[test]
    fn force_preflight_keeps_the_safety_floor() {
        let apps = vec![
            force_test_app(
                "eligible",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Apps\Eligible"),
            ),
            force_test_app(
                "protected",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Apps\Protected"),
            ),
            force_test_app(
                "store",
                rbu_core::AppSource::AppX,
                rbu_core::InstallerType::AppX,
                Some(r"C:\Apps\Store"),
            ),
            force_test_app(
                "game",
                rbu_core::AppSource::Steam,
                rbu_core::InstallerType::Steam,
                Some(r"C:\Games\Game"),
            ),
            force_test_app(
                "msi",
                rbu_core::AppSource::Msi,
                rbu_core::InstallerType::Msi,
                Some(r"C:\Apps\Msi"),
            ),
            force_test_app(
                "noloc",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                None,
            ),
        ];
        let mut protected = BTreeSet::new();
        protected.insert("protected".to_owned());
        let (eligible, skipped) = force_preflight(&apps, &protected);
        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0].id, "eligible");
        let reasons: BTreeMap<&str, ForceIneligibility> = skipped
            .iter()
            .map(|(name, reason)| (name.as_str(), *reason))
            .collect();
        assert_eq!(reasons["protected"], ForceIneligibility::Protected);
        assert_eq!(reasons["store"], ForceIneligibility::StoreAppX);
        assert_eq!(reasons["game"], ForceIneligibility::LauncherGame);
        assert_eq!(reasons["msi"], ForceIneligibility::MsiRegistration);
        assert_eq!(reasons["noloc"], ForceIneligibility::NoInstallLocation);
    }

    #[test]
    fn window_target_matches_longest_install_owner() {
        let apps = vec![
            force_test_app(
                "host",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Apps"),
            ),
            force_test_app(
                "nested",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Apps\Nested"),
            ),
        ];
        assert_eq!(
            match_window_app(&apps, Path::new(r"c:\apps\nested\bin\app.exe")),
            Some("nested".to_owned())
        );
        assert_eq!(
            match_window_app(&apps, Path::new(r"C:\Apps\Other\app.exe")),
            Some("host".to_owned())
        );
        assert_eq!(
            match_window_app(&apps, Path::new(r"D:\Elsewhere\app.exe")),
            None
        );
    }

    #[test]
    fn dropped_lnk_and_folder_never_execute_and_report_unresolved() {
        let apps = vec![
            force_test_app(
                "alpha",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Portable\Alpha"),
            ),
            force_test_app(
                "beta",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Portable\Beta"),
            ),
        ];
        let paths = vec![
            PathBuf::from(r"C:\Users\me\Desktop\Alpha.lnk"),
            PathBuf::from(r"C:\Portable"),
            PathBuf::from(r"C:\Users\me\Desktop\Broken.lnk"),
            PathBuf::from(r"C:\Unrelated"),
        ];
        let (ids, unresolved) = resolve_dropped_paths_with(&apps, &paths, |shortcut| {
            if shortcut.file_name().is_some_and(|name| name == "Alpha.lnk") {
                Ok(PathBuf::from(r"C:\Portable\Alpha\Alpha.exe"))
            } else {
                Err("shortcut has no target".into())
            }
        });
        assert_eq!(ids, vec!["alpha".to_owned(), "beta".to_owned()]);
        assert_eq!(unresolved.len(), 2);
        assert!(unresolved
            .iter()
            .any(|entry| entry.contains("Broken.lnk") && entry.contains("no target")));
        assert!(unresolved
            .iter()
            .any(|entry| entry.contains(r"C:\Unrelated")));
    }

    #[test]
    fn access_denied_maps_to_the_uipi_status_message() {
        assert_eq!(
            window_target_error_message(&rbu_win32::WindowTargetError::AccessDenied),
            "Cannot inspect that window (elevated or protected process)"
        );
    }

    #[test]
    fn force_remaining_index_keeps_every_other_installed_app() {
        let eligible = force_test_app(
            "eligible",
            rbu_core::AppSource::Registry,
            rbu_core::InstallerType::Unknown,
            Some(r"C:\Apps\Eligible"),
        );
        let unrelated = force_test_app(
            "unrelated",
            rbu_core::AppSource::Registry,
            rbu_core::InstallerType::Unknown,
            Some(r"C:\Apps\Unrelated"),
        );
        let skipped_msi = force_test_app(
            "skipped-msi",
            rbu_core::AppSource::Msi,
            rbu_core::InstallerType::Msi,
            Some(r"C:\Apps\Msi"),
        );
        let remaining = force_remaining_apps(
            &[eligible.clone(), unrelated.clone(), skipped_msi.clone()],
            &[eligible],
        );
        let ids: Vec<&str> = remaining.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, vec!["unrelated", "skipped-msi"]);
    }

    struct ForceTestFs;

    impl rbu_core::ports::FileSystem for ForceTestFs {
        fn read_dir(&self, _path: &Path) -> std::io::Result<Vec<rbu_core::ports::DirEntryInfo>> {
            Ok(Vec::new())
        }

        fn read_to_string(&self, _path: &Path) -> std::io::Result<String> {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "not found",
            ))
        }

        fn read_prefix(&self, _path: &Path, _limit: usize) -> std::io::Result<Vec<u8>> {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "not found",
            ))
        }

        fn exists(&self, _path: &Path) -> bool {
            false
        }

        fn is_dir(&self, _path: &Path) -> bool {
            false
        }

        fn file_size(&self, _path: &Path) -> Option<u64> {
            None
        }
    }

    struct ForceTestLauncher;

    impl rbu_core::ProcessLauncher for ForceTestLauncher {
        fn launch(
            &self,
            _command: &rbu_core::CommandSpec,
        ) -> Result<Box<dyn rbu_core::RunningProcess>, rbu_core::RunnerError> {
            Err(rbu_core::RunnerError::Message("unexpected launch".into()))
        }
    }

    struct ForceTestControl;

    impl rbu_core::ProcessControl for ForceTestControl {
        fn find_locking(
            &self,
            _path: &Path,
        ) -> Result<Vec<rbu_core::LockingProcess>, rbu_core::RunnerError> {
            Ok(Vec::new())
        }

        fn terminate(
            &self,
            _process: &rbu_core::LockingProcess,
        ) -> Result<(), rbu_core::RunnerError> {
            Ok(())
        }
    }

    struct ForceTestRegistry;

    impl rbu_core::ports::RegistryReader for ForceTestRegistry {
        fn subkeys(
            &self,
            _key: &rbu_core::RegistryKey,
        ) -> Result<Vec<String>, rbu_core::ports::RegistryError> {
            Err(rbu_core::ports::RegistryError::new(2, "key not found"))
        }

        fn values(
            &self,
            _key: &rbu_core::RegistryKey,
        ) -> Result<Vec<rbu_core::ports::RegistryValue>, rbu_core::ports::RegistryError> {
            Ok(Vec::new())
        }
    }

    struct ForceTestRegistryWriter {
        deleted: Arc<Mutex<Vec<rbu_core::RegistryKey>>>,
    }

    impl rbu_core::ports::RegistryWriter for ForceTestRegistryWriter {
        fn delete_tree(
            &self,
            key: &rbu_core::RegistryKey,
        ) -> Result<(), rbu_core::ports::RegistryError> {
            self.deleted.lock().unwrap().push(key.clone());
            Ok(())
        }
    }

    struct ForceTestRemover {
        calls: Arc<Mutex<Vec<PathBuf>>>,
    }

    impl rbu_core::ports::FileRemover for ForceTestRemover {
        fn remove(
            &self,
            path: &Path,
            _mode: rbu_core::DeleteMode,
        ) -> Result<rbu_core::RemoveOutcome, rbu_core::ports::RemoveError> {
            self.calls.lock().unwrap().push(path.to_path_buf());
            Ok(rbu_core::RemoveOutcome::Recycled)
        }
    }

    struct ForceTestWriter;

    impl rbu_core::ports::FileWriter for ForceTestWriter {
        fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
            Ok(())
        }

        fn write(&self, _path: &Path, _bytes: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn gui_force_queue_blocks_parent_with_unselected_child_in_inventory() {
        let parent = force_test_app(
            "parent",
            rbu_core::AppSource::Registry,
            rbu_core::InstallerType::Unknown,
            Some(r"X:\Apps\Acme"),
        );
        let child = force_test_app(
            "child",
            rbu_core::AppSource::Registry,
            rbu_core::InstallerType::Unknown,
            Some(r"X:\Apps\Acme\Child"),
        );
        let all_apps = vec![parent.clone(), child];
        let selected = vec![parent];
        let protected = BTreeSet::new();
        let (eligible, inventory, skipped) = force_queue_inputs(&selected, &all_apps, &protected);

        assert_eq!(
            eligible
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            vec!["parent"]
        );
        assert_eq!(
            inventory
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            vec!["parent", "child"]
        );
        assert!(skipped.is_empty());

        let removed = Arc::new(Mutex::new(Vec::new()));
        let deleted = Arc::new(Mutex::new(Vec::new()));
        let deps = ForceDeps {
            launcher: Arc::new(ForceTestLauncher),
            process_control: Arc::new(ForceTestControl),
            registry: Arc::new(ForceTestRegistry),
            registry_writer: Arc::new(ForceTestRegistryWriter {
                deleted: deleted.clone(),
            }),
            fs: Arc::new(ForceTestFs),
            remover: Arc::new(ForceTestRemover {
                calls: removed.clone(),
            }),
            writer: Arc::new(ForceTestWriter),
            startup: None,
            paths: rbu_core::SystemPaths::for_test(Path::new(r"X:\RBU")),
            quarantine_store: None,
            quarantine_platform: None,
            quarantine_captures: None,
        };
        let options = ForceOptions {
            dry_run: false,
            hooks: rbu_core::HookConfig::default(),
            backup_root: Some(PathBuf::from(r"X:\RBU\backups")),
            ..ForceOptions::default()
        };
        let (queue, _events) = ForceQueue::new(eligible, inventory, options, deps);
        let summary = queue.run();
        let result = &summary.results[0];

        assert_eq!(
            result.status,
            rbu_core::QueueItemStatus::Skipped,
            "{:?}",
            result.message
        );
        assert!(
            result
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("path overlaps still-installed application child"),
            "{:?}",
            result.message
        );
        assert!(removed.lock().unwrap().is_empty());
        assert!(deleted.lock().unwrap().is_empty());
    }

    #[test]
    fn force_cleanup_always_enables_registry_backup() {
        assert!(!effective_backup(false, false));
        assert!(effective_backup(true, false));
        assert!(effective_backup(false, true));
        assert!(effective_backup(true, true));
    }

    #[test]
    fn dropped_broad_roots_are_refused_and_sibling_names_do_not_match() {
        let apps = vec![
            force_test_app(
                "app",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\App"),
            ),
            force_test_app(
                "programfiles-app",
                rbu_core::AppSource::Registry,
                rbu_core::InstallerType::Unknown,
                Some(r"C:\Program Files\Demo"),
            ),
        ];
        let broad = [
            r"C:\",
            r"C:\Program Files",
            r"C:\Program Files (x86)",
            r"C:\Windows",
        ]
        .map(PathBuf::from);
        let (ids, unresolved) = resolve_dropped_paths_with(&apps, &broad, |_| {
            Err("no shortcut resolution expected".into())
        });
        assert!(ids.is_empty(), "broad roots must select nothing: {ids:?}");
        assert_eq!(unresolved.len(), broad.len());
        assert!(unresolved
            .iter()
            .all(|entry| entry.contains("broad system or drive root refused")));

        let (ids, _) = resolve_dropped_paths_with(&apps, &[PathBuf::from(r"C:\App2")], |_| {
            Err("unexpected".into())
        });
        assert!(ids.is_empty(), "C:\\App2 must not overlap C:\\App: {ids:?}");
        let (ids, _) =
            resolve_dropped_paths_with(&apps, &[PathBuf::from(r"C:\App\bin\app.exe")], |_| {
                Err("unexpected".into())
            });
        assert_eq!(ids, vec!["app".to_owned()]);
    }

    #[test]
    fn hook_config_trims_blank_commands_and_keeps_real_ones() {
        let mut options = WizardOptions::default();
        assert!(hook_config_from(&options).is_empty());
        options.pre_uninstall_command = "  powershell.exe -File pre.ps1  ".into();
        options.post_uninstall_command = "   ".into();
        let config = hook_config_from(&options);
        assert_eq!(
            config.pre_uninstall.as_deref(),
            Some("powershell.exe -File pre.ps1")
        );
        assert_eq!(config.post_uninstall, None);
        options.post_uninstall_command = "powershell.exe -File post.ps1".into();
        assert_eq!(
            hook_config_from(&options).post_uninstall.as_deref(),
            Some("powershell.exe -File post.ps1")
        );
    }

    #[test]
    fn web_search_request_uses_native_default_or_explicit_encoded_url() {
        assert_eq!(
            web_search_request(SearchEngine::BrowserDefault, "  Alpha\nBeta  "),
            Ok(WebSearchRequest::DefaultBrowser("AlphaBeta".into()))
        );
        assert_eq!(
            web_search_request(SearchEngine::Google, "Alpha & Beta"),
            Ok(WebSearchRequest::Url(
                "https://www.google.com/search?q=Alpha%20%26%20Beta".into()
            ))
        );
        assert_eq!(
            web_search_request(SearchEngine::DuckDuckGo, "Alpha & Beta"),
            Ok(WebSearchRequest::Url(
                "https://duckduckgo.com/?q=Alpha%20%26%20Beta".into()
            ))
        );
        assert_eq!(
            web_search_request(SearchEngine::Brave, "Alpha"),
            Ok(WebSearchRequest::Url(
                "https://search.brave.com/search?q=Alpha".into()
            ))
        );
        assert_eq!(
            web_search_request(SearchEngine::Bing, "Alpha"),
            Ok(WebSearchRequest::Url(
                "https://www.bing.com/search?q=Alpha".into()
            ))
        );
        assert_eq!(
            web_search_request(SearchEngine::Google, " \n "),
            Err("Search query is empty")
        );
    }

    #[test]
    fn import_file_detects_bcul_and_reports_safe_diagnostics() {
        let dir = tempfile::tempdir().unwrap();
        let apps = vec![AppEntry::new(
            "app-1",
            "App One",
            rbu_core::AppSource::Registry,
        )];
        let bcul = dir.path().join("apps.bcul");
        std::fs::write(
            &bcul,
            "\u{feff}<UninstallList><Filters>\
             <Filter><Name>keep</Name><ComparisonTargetId>DisplayName</ComparisonTargetId><ComparisonMethod>Contains</ComparisonMethod><FilterText>App One</FilterText></Filter>\
             <Filter><Name>missing</Name><ComparisonTargetId>DisplayName</ComparisonTargetId><ComparisonMethod>Equals</ComparisonMethod><FilterText>Gone</FilterText></Filter>\
             <Filter><Name>danger</Name><ComparisonTargetId>UninstallString</ComparisonTargetId><ComparisonMethod>Contains</ComparisonMethod><FilterText>calc.exe</FilterText></Filter>\
             </Filters><UninstallString>calc.exe</UninstallString></UninstallList>",
        )
        .unwrap();
        let loaded = load_import_file(&bcul, &apps).unwrap();
        assert!(loaded.is_bcul);
        assert_eq!(loaded.resolution.selected, vec![0]);
        assert_eq!(loaded.resolution.missing, vec!["missing".to_string()]);
        assert!(loaded.ignored_rules.iter().any(|rule| rule
            .reason
            .contains("UninstallString target skipped for safety")));

        let rbul = dir.path().join("apps.rbul");
        std::fs::write(
            &rbul,
            r#"{"version":1,"apps":[{"id":"app-1","name":"App One"}]}"#,
        )
        .unwrap();
        let loaded = load_import_file(&rbul, &apps).unwrap();
        assert!(!loaded.is_bcul);
        assert_eq!(loaded.resolution.selected, vec![0]);
    }

    #[test]
    fn cli_target_resolves_unique_owner_and_rejects_unsafe_paths() {
        use rbu_core::AppSource;
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("VendorApp");
        std::fs::create_dir_all(&install).unwrap();
        let exe = install.join("app.exe");
        std::fs::write(&exe, b"exe").unwrap();
        let mut app = AppEntry::new("vendor-app", "Vendor App", AppSource::Registry);
        app.install_location = Some(install.clone());
        let apps = vec![app];

        assert_eq!(
            resolve_cli_target(&apps, &exe).unwrap(),
            Some("vendor-app".to_owned())
        );
        assert_eq!(
            resolve_cli_target(&apps, &install).unwrap(),
            Some("vendor-app".to_owned())
        );
        let unowned = dir.path().join("Other");
        std::fs::create_dir_all(&unowned).unwrap();
        assert_eq!(resolve_cli_target(&apps, &unowned).unwrap(), None);

        assert!(resolve_cli_target(&apps, &dir.path().join("missing.exe")).is_err());
        assert!(resolve_cli_target(&apps, &dir.path().join("..").join("escape.exe")).is_err());
        assert!(
            resolve_cli_target(&apps, std::path::Path::new(r"\\server\share\app.exe")).is_err()
        );
        for raw in [r"//server/share/app.exe", r"//?/C:/app.exe"] {
            let error = resolve_cli_target(&apps, std::path::Path::new(raw)).unwrap_err();
            assert!(error.contains("UNC or device"), "{raw}: {error}");
        }
        assert!(resolve_cli_target(&apps, std::path::Path::new("relative\\app.exe")).is_err());
        let control = dir.path().join("bad\nname.exe");
        assert!(resolve_cli_target(&apps, &control).is_err());

        #[cfg(windows)]
        {
            let link = dir.path().join("link.exe");
            if std::os::windows::fs::symlink_file(&exe, &link).is_ok() {
                assert!(
                    resolve_cli_target(&apps, &link).is_err(),
                    "a reparse-point target must be refused"
                );
            }
        }
    }

    #[test]
    fn legacy_unverified_backup_restore_requires_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.reg"),
            b"Windows Registry Editor Version 5.00\r\n",
        )
        .unwrap();
        let error = restore_registry_backups(dir.path(), false).unwrap_err();
        assert!(error.to_lowercase().contains("unverified"), "{error}");
    }

    #[test]
    fn quarantine_restore_and_purge_use_the_core_engine_with_a_root_guard() {
        use rbu_core::junk::{VerifiedBackup, VerifiedBackupFile};
        use rbu_core::ports::{DeleteMode, FileRemover, RemoveError, RemoveOutcome};
        use rbu_core::quarantine::{
            PlatformRestoreError, QuarantineApp, QuarantineFsError, QuarantineMover,
            QuarantinePlatform, QuarantineStore, StartupCapture,
        };
        use rbu_core::startup::StartupEntry;

        struct RenameMover;
        impl QuarantineMover for RenameMover {
            fn move_no_replace(
                &self,
                source: &Path,
                destination: &Path,
            ) -> Result<rbu_core::quarantine::MoveOutcome, QuarantineFsError> {
                std::fs::rename(source, destination)
                    .map_err(|error| QuarantineFsError::Other(error.to_string()))?;
                Ok(rbu_core::quarantine::MoveOutcome::Moved { identity: None })
            }
        }
        struct TestPlatform;
        impl QuarantinePlatform for TestPlatform {
            fn import_startup_registry(
                &self,
                _file: &VerifiedBackupFile,
                _backup: &rbu_core::quarantine::StartupBackupRef,
            ) -> Result<(), PlatformRestoreError> {
                Err(PlatformRestoreError::platform("unused"))
            }
            fn restore_startup_folder(
                &self,
                _file: &VerifiedBackupFile,
                _original_path: &Path,
            ) -> Result<(), PlatformRestoreError> {
                Err(PlatformRestoreError::platform("unused"))
            }
            fn restore_startup_task(
                &self,
                _file: &VerifiedBackupFile,
                _location: &str,
            ) -> Result<(), PlatformRestoreError> {
                Err(PlatformRestoreError::platform("unused"))
            }
            fn import_registry_backup(&self, _verified: &VerifiedBackup) -> Result<(), String> {
                Ok(())
            }
            fn capture_startup(
                &self,
                _entry: &StartupEntry,
                _dest_dir: &Path,
            ) -> Result<StartupCapture, String> {
                Err("unused".into())
            }
        }
        struct DeleteRemover;
        impl FileRemover for DeleteRemover {
            fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
                if path.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                }
                .map_err(|error| RemoveError::new(0, error.to_string()))?;
                Ok(match mode {
                    DeleteMode::RecycleBin => RemoveOutcome::Recycled,
                    DeleteMode::Permanent => RemoveOutcome::PermanentlyDeleted,
                })
            }
        }

        let temp = tempfile::tempdir().unwrap();
        let store = QuarantineStore::new(temp.path().join("quarantine"));
        let data = temp.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let source = data.join("payload.bin");
        std::fs::write(&source, b"payload").unwrap();
        let mut batch = store
            .create_batch(vec![QuarantineApp {
                id: "app-1".into(),
                name: "Demo".into(),
            }])
            .unwrap();
        batch.quarantine_file(&RenameMover, &source).unwrap();
        let batch_dir = batch.dir().to_path_buf();
        assert!(!source.exists());

        let report =
            super::restore_quarantine_batch(Some(&store), &RenameMover, &TestPlatform, &batch_dir)
                .unwrap();
        assert_eq!(report.files_restored, 1);
        assert!(report.errors.is_empty());
        assert_eq!(std::fs::read(&source).unwrap(), b"payload");

        let source2 = data.join("payload2.bin");
        std::fs::write(&source2, b"payload").unwrap();
        let mut batch2 = store
            .create_batch(vec![QuarantineApp {
                id: "app-2".into(),
                name: "Demo".into(),
            }])
            .unwrap();
        batch2.quarantine_file(&RenameMover, &source2).unwrap();
        let batch2_dir = batch2.dir().to_path_buf();
        let report = super::purge_quarantine_batch(
            Some(&store),
            &DeleteRemover,
            &batch2_dir,
            &batch2.manifest().integrity,
        )
        .unwrap();
        assert_eq!(report.files_purged, 1);
        assert!(report.errors.is_empty());
        assert!(!batch2_dir.join("manifest.json").exists());
        assert!(store
            .open_batch(batch2_dir.file_name().unwrap().to_str().unwrap())
            .is_err());

        // A batch path outside the pinned root is refused before any core call.
        let outside = temp
            .path()
            .join("elsewhere")
            .join(batch_dir.file_name().unwrap());
        std::fs::create_dir_all(&outside).unwrap();
        assert!(super::purge_quarantine_batch(Some(&store), &DeleteRemover, &outside, "").is_err());
        assert!(
            super::restore_quarantine_batch(None, &RenameMover, &TestPlatform, &batch_dir).is_err()
        );
    }
}
