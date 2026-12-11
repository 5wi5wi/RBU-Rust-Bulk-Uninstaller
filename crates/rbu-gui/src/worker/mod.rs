pub mod icons;
pub mod runtime;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use egui::Context;
use rbu_core::{
    is_dead_registry_entry, remove_dead_registry_entries, AppEntry, CleanupOptions, CleanupReport,
    ConfidenceLevel, DeadRegistryRemovalResult, DeleteMode, DiscoveryReport, ElevationError,
    JunkCandidate, JunkFailure, ProgramFilesReport, ProgramFilesScanner, QueueControl, QueueEvent,
    QueueEvents, QueueSummary, RealFileSystem, RemoveOutcome, SafetyEngine, StartupError,
    StartupListing, UninstallQueue,
};

use crate::state::restart::{self, RestartState};
use crate::state::settings::{load_state, state_path, PersistedState};
use crate::state::wizard::{is_selectable, leftover_scan_inputs, WizardOptions};
use crate::update::{self, PrepareError, PreparedUpdate, UpdateInfo};
use runtime::GuiRuntime;

pub enum GuiCommand {
    Rescan,
    StartUninstall {
        app_ids: Vec<String>,
        options: WizardOptions,
    },
    QueueControl(QueueControl),
    LoadStartup,
    SetStartup {
        id: String,
        enabled: bool,
    },
    DeleteStartup {
        id: String,
    },
    Cleanup {
        candidate_ids: Vec<String>,
        backup_registry: bool,
    },
    OpenInstallDir {
        app_id: String,
    },
    OpenRegedit {
        app_id: String,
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
        state: PersistedState,
        state_path: std::path::PathBuf,
        warnings: Vec<String>,
        elevated: bool,
    },
    ScanStarted,
    AppsLoaded(DiscoveryReport),
    /// Uninstaller executables that resolved for the last scan, so row actions can
    /// be enabled without touching the filesystem from `App::ui`.
    UninstallerPaths(BTreeMap<String, PathBuf>),
    DeadRegistryReady(BTreeSet<String>),
    DeadRegistryEntriesRemoved(Vec<DeadRegistryRemovalResult>),
    StartupLoading,
    StartupLoaded(StartupListing),
    StartupFailed(String),
    Queue(QueueEvent),
    UninstallFailed(String),
    LeftoverScanning,
    LeftoversReady {
        candidates: Vec<JunkCandidate>,
        failures: Vec<JunkFailure>,
    },
    CleanupStarted,
    CleanupFinished(CleanupReport),
    CleanupFailed(String),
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
        status: rbu_core::CertificateStatus,
    },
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
    UpdateApplied,
}

pub struct FolderDeletion {
    pub path: PathBuf,
    pub outcome: Option<RemoveOutcome>,
    pub error: Option<String>,
}

struct ActiveQueue {
    events: QueueEvents,
    handle: thread::JoinHandle<QueueSummary>,
    apps: Vec<AppEntry>,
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
    candidates: Vec<JunkCandidate>,
    uninstalled: Vec<AppEntry>,
    remaining: Vec<AppEntry>,
}

pub fn spawn(ctx: Context) -> (Sender<GuiCommand>, Receiver<GuiEvent>) {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    thread::spawn(move || run_worker(ctx, command_rx, event_tx));
    (command_tx, event_rx)
}

fn run_worker(ctx: Context, commands: Receiver<GuiCommand>, events: Sender<GuiEvent>) {
    let runtime = GuiRuntime::new();
    let state_path = state_path();
    let loaded = load_state(&state_path);
    let mut warnings = runtime.warnings();
    if let Some(warning) = loaded.warning {
        warnings.push(warning);
    }
    emit(
        &ctx,
        &events,
        GuiEvent::Ready {
            state: loaded.state,
            state_path,
            warnings,
            elevated: runtime.elevated,
        },
    );

    // Best-effort cleanup of updater staging left by an earlier run. This thread
    // is already off the UI path, and a locked entry is skipped silently.
    let removed = rbu_win32::cleanup_stale_update_temp();
    if removed > 0 {
        tracing::debug!(removed, "removed stale updater temp entries");
    }

    let mut last_apps: Vec<AppEntry> = Vec::new();
    let mut cleanup_context: Option<CleanupContext> = None;
    let discovery_loaded = true;
    scan(
        &runtime,
        &ctx,
        &events,
        &mut last_apps,
        &mut cleanup_context,
    );
    let _ = discovery_loaded;

    let mut active: Option<ActiveQueue> = None;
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
                        emit(&ctx, &events, GuiEvent::Queue(event));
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

            while let Ok(command) = commands.try_recv() {
                match command {
                    GuiCommand::QueueControl(control) => {
                        let _ = active_queue.events.control.send(control);
                    }
                    GuiCommand::Shutdown => return,
                    _ => emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("Another operation is running".into()),
                    ),
                }
            }

            if !finished {
                thread::sleep(Duration::from_millis(20));
                continue;
            }

            let active_queue = active.take().expect("active queue present");
            let apps = active_queue.apps;
            match active_queue.handle.join() {
                Ok(summary) => {
                    let (uninstalled, remaining) = leftover_scan_inputs(&summary, &apps);
                    if uninstalled.is_empty() {
                        cleanup_context = None;
                    } else {
                        emit(&ctx, &events, GuiEvent::LeftoverScanning);
                        let report = runtime.junk_scanner().scan(&uninstalled, &remaining);
                        cleanup_context = Some(CleanupContext {
                            candidates: report.candidates.clone(),
                            uninstalled,
                            remaining,
                        });
                        emit(
                            &ctx,
                            &events,
                            GuiEvent::LeftoversReady {
                                candidates: report.candidates,
                                failures: report.failures,
                            },
                        );
                    }
                }
                Err(_) => emit(
                    &ctx,
                    &events,
                    GuiEvent::UninstallFailed("Uninstall worker panicked".into()),
                ),
            }
            continue;
        }

        let command = match commands.recv() {
            Ok(command) => command,
            Err(_) => return,
        };
        match command {
            GuiCommand::ScanProgramFilesCleanup => {
                if !discovery_loaded {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::ProgramFilesFailed(
                            "Wait for the application scan to finish before cleaning Program Files"
                                .into(),
                        ),
                    );
                    continue;
                }
                let report =
                    ProgramFilesScanner::new(runtime.fs.clone(), &runtime.paths).scan(&last_apps);
                emit(&ctx, &events, GuiEvent::ProgramFilesReady(report));
            }
            GuiCommand::DeleteProgramFilesFolders { paths } => {
                if !discovery_loaded {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::ProgramFilesFailed(
                            "Wait for the application scan to finish before deleting folders"
                                .into(),
                        ),
                    );
                    continue;
                }
                let deletions = delete_program_files(&runtime, &last_apps, &paths);
                let report =
                    ProgramFilesScanner::new(runtime.fs.clone(), &runtime.paths).scan(&last_apps);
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
                if !path.is_dir() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "{} is no longer available",
                            path.display()
                        )),
                    );
                    continue;
                }
                if let Err(error) = std::process::Command::new("explorer.exe")
                    .arg(&path)
                    .spawn()
                {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not open {}: {error}",
                            path.display()
                        )),
                    );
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
                if !parent.is_dir() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "{} is no longer available",
                            parent.display()
                        )),
                    );
                    continue;
                }
                if let Err(error) = std::process::Command::new("explorer.exe")
                    .arg(parent)
                    .spawn()
                {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not open {}: {error}",
                            parent.display()
                        )),
                    );
                }
            }
            GuiCommand::Rescan => {
                scan(
                    &runtime,
                    &ctx,
                    &events,
                    &mut last_apps,
                    &mut cleanup_context,
                );
            }
            GuiCommand::StartUninstall { app_ids, options } => {
                let apps: Vec<AppEntry> = app_ids
                    .iter()
                    .filter_map(|id| last_apps.iter().find(|app| &app.id == id).cloned())
                    .collect();
                if apps.is_empty() {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::UninstallFailed("No selected apps are available".into()),
                    );
                    continue;
                }
                let (queue, queue_events) = UninstallQueue::new(
                    apps.clone(),
                    options.uninstall_options(),
                    runtime.runner_deps(),
                );
                let handle = thread::spawn(move || queue.run());
                active = Some(ActiveQueue {
                    events: queue_events,
                    handle,
                    apps,
                });
            }
            GuiCommand::QueueControl(_) => emit(
                &ctx,
                &events,
                GuiEvent::OperationFailed("No uninstall queue is running".into()),
            ),
            GuiCommand::LoadStartup => {
                emit(&ctx, &events, GuiEvent::StartupLoading);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::StartupLoaded(runtime.startup.list()),
                );
            }
            GuiCommand::SetStartup { id, enabled } => {
                let result = runtime
                    .startup
                    .find(&id)
                    .ok_or_else(|| StartupError::new(0, "startup entry no longer exists"))
                    .and_then(|entry| runtime.startup.set_enabled(&entry, enabled, false));
                finish_startup_mutation(&runtime, &ctx, &events, result);
            }
            GuiCommand::DeleteStartup { id } => {
                let result = runtime
                    .startup
                    .find(&id)
                    .ok_or_else(|| StartupError::new(0, "startup entry no longer exists"))
                    .and_then(|entry| runtime.startup.delete(&entry, false));
                finish_startup_mutation(&runtime, &ctx, &events, result);
            }
            GuiCommand::Cleanup {
                candidate_ids,
                backup_registry,
            } => {
                let Some(context) = cleanup_context.as_ref() else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::CleanupFailed("No leftover scan is available".into()),
                    );
                    continue;
                };
                let selected: Vec<JunkCandidate> = context
                    .candidates
                    .iter()
                    .filter(|candidate| candidate_ids.contains(&candidate.id))
                    .filter(|candidate| is_selectable(candidate))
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
                let min_confidence = selected
                    .iter()
                    .map(|candidate| candidate.confidence)
                    .min()
                    .unwrap_or(ConfidenceLevel::Good);
                let options = CleanupOptions {
                    min_confidence,
                    allow_questionable: min_confidence <= ConfidenceLevel::Questionable,
                    delete_mode: DeleteMode::RecycleBin,
                    permanent_fallback: false,
                    backup_root: backup_registry.then(|| runtime.backup_root()).flatten(),
                    dry_run: false,
                };
                emit(&ctx, &events, GuiEvent::CleanupStarted);
                let report = runtime.cleanup_engine(options).run(
                    &selected,
                    &context.uninstalled,
                    &context.remaining,
                );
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
                match std::process::Command::new("explorer.exe").arg(path).spawn() {
                    Ok(_) => {}
                    Err(error) => emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed(format!(
                            "Could not open {}: {error}",
                            path.display()
                        )),
                    ),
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
            GuiCommand::VerifySignature { app_id } => {
                let Some(app) = last_apps.iter().find(|app| app.id == app_id) else {
                    emit(
                        &ctx,
                        &events,
                        GuiEvent::OperationFailed("App is no longer available".into()),
                    );
                    continue;
                };
                // The tokenizer owns the path rules; the same resolution the runner
                // uses so the verified file is the one that would actually run.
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
                let status = runtime.signature_verifier.verify(&path);
                emit(
                    &ctx,
                    &events,
                    GuiEvent::SignatureVerified { app_id, status },
                );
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
            GuiCommand::RemoveDeadRegistryEntries { app_ids } => {
                let apps: Vec<AppEntry> = app_ids
                    .iter()
                    .filter_map(|id| last_apps.iter().find(|app| &app.id == id).cloned())
                    .collect();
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
                    scan(
                        &runtime,
                        &ctx,
                        &events,
                        &mut last_apps,
                        &mut cleanup_context,
                    );
                }
            }
            GuiCommand::RestartElevated { state } => {
                let result = std::env::current_exe()
                    .map_err(|error| ElevationError::Failed(error.to_string()))
                    .and_then(|path| {
                        restart::spawn_restart(&path, &state, runtime.elevation.as_ref())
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
                if let Ok(mut slot) = prepared_slot.lock() {
                    *slot = None;
                }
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
                let handle = thread::spawn(move || {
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
                            if let Ok(mut slot) = thread_slot.lock() {
                                *slot = Some(prepared.clone());
                            }
                            emit(
                                &thread_ctx,
                                &thread_events,
                                GuiEvent::UpdateReady {
                                    prepared: Box::new(prepared),
                                },
                            );
                        }
                        // The GUI already shows the cancelled state.
                        Err(PrepareError::Cancelled) => {}
                        Err(PrepareError::Failed(message)) => {
                            emit(&thread_ctx, &thread_events, GuiEvent::UpdateFailed(message));
                        }
                    }
                });
                update_job = Some(UpdateJob { cancel, handle });
            }
            GuiCommand::CancelUpdateDownload => {
                if let Some(job) = &update_job {
                    job.cancel.store(true, Ordering::Relaxed);
                }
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
                    Ok(()) => emit(&ctx, &events, GuiEvent::UpdateApplied),
                    Err(message) => {
                        if let Ok(mut slot) = prepared_slot.lock() {
                            *slot = Some(prepared);
                        }
                        emit(&ctx, &events, GuiEvent::UpdateFailed(message));
                    }
                }
            }
            GuiCommand::Shutdown => return,
        }
    }
}

fn delete_program_files(
    runtime: &GuiRuntime,
    remaining: &[AppEntry],
    paths: &[PathBuf],
) -> Vec<FolderDeletion> {
    let engine = SafetyEngine::new(runtime.fs.as_ref(), &runtime.paths, remaining);
    let roots: Vec<&std::path::Path> = [
        runtime.paths.program_files.as_deref(),
        runtime.paths.program_files_x86.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();

    paths
        .iter()
        .map(|path| {
            let failure = |message: String| FolderDeletion {
                path: path.clone(),
                outcome: None,
                error: Some(message),
            };
            if !path.is_dir() {
                return failure("folder no longer exists".into());
            }
            if !roots.iter().any(|root| path.parent() == Some(*root)) {
                return failure("folder is not a direct child of Program Files".into());
            }
            if runtime.fs.is_reparse_point(path) {
                return failure("folder is a reparse point".into());
            }
            if engine.assess_unclaimed(path).hard_blocked {
                return failure("folder failed the safety review".into());
            }
            match runtime.remover.remove(path, DeleteMode::RecycleBin) {
                Ok(outcome) => FolderDeletion {
                    path: path.clone(),
                    outcome: Some(outcome),
                    error: None,
                },
                Err(error) => failure(error.message),
            }
        })
        .collect()
}

fn scan(
    runtime: &GuiRuntime,
    ctx: &Context,
    events: &Sender<GuiEvent>,
    last_apps: &mut Vec<AppEntry>,
    cleanup_context: &mut Option<CleanupContext>,
) {
    emit(ctx, events, GuiEvent::ScanStarted);
    let report = runtime.discovery.discover();
    let dead: BTreeSet<String> = report
        .apps
        .iter()
        .filter(|app| is_dead_registry_entry(app, runtime.fs.as_ref()))
        .map(|app| app.id.clone())
        .collect();
    // Resolve uninstaller executables on this thread: the row actions need the
    // answer but `App::ui` must never stat the filesystem.
    let paths: BTreeMap<String, PathBuf> = report
        .apps
        .iter()
        .filter_map(|app| {
            rbu_core::uninstaller_executable(app, runtime.fs.as_ref())
                .map(|path| (app.id.clone(), path))
        })
        .collect();
    *last_apps = report.apps.clone();
    *cleanup_context = None;
    emit(ctx, events, GuiEvent::AppsLoaded(report));
    emit(ctx, events, GuiEvent::UninstallerPaths(paths));
    emit(ctx, events, GuiEvent::DeadRegistryReady(dead));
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

fn emit(ctx: &Context, events: &Sender<GuiEvent>, event: GuiEvent) {
    if events.send(event).is_ok() {
        ctx.request_repaint();
    }
}
