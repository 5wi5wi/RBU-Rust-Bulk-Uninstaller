//! Force-uninstall eligibility and cancellable removal orchestration.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::engine::DiscoveryEngine;
use crate::hooks::{run_hook_cancellable, validate_hook, HookConfig, HookPhase};
use crate::junk::RegistryBackup;
use crate::model::{AppEntry, AppSource, InstallerType};
use crate::paths::SystemPaths;
use crate::ports::{
    DeleteMode, FileRemover, FileSystem, FileWriter, RegistryReader, RegistryWriter,
};
use crate::quarantine::{QuarantinePlatform, QuarantineStore};
use crate::runner::{
    CancelSignal, CancellationToken, ProcessControl, ProcessLauncher, QueueControl, QueueEvent,
    QueueEvents, QueueItemStatus, QueueResult, QueueSummary,
};
use crate::safety::{ConfidenceLevel, FolderPreview, PathRole, SafetyEngine};
use crate::startup::StartupManager;

/// Reason a discovered app cannot be force-uninstalled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceIneligibility {
    Protected,
    WindowsComponent,
    SystemComponent,
    StoreAppX,
    LauncherGame,
    MsiRegistration,
    NoInstallLocation,
    SharedSystemLocation,
}

impl ForceIneligibility {
    pub fn label(self) -> &'static str {
        match self {
            Self::Protected => "protected apps cannot be force-uninstalled",
            Self::WindowsComponent => {
                "Windows features and updates are managed by Windows and cannot be force-uninstalled"
            }
            Self::SystemComponent => "system components are blocked",
            Self::StoreAppX => "Store/AppX apps need the native uninstaller",
            Self::LauncherGame => "game launcher-managed apps need their launcher",
            Self::MsiRegistration => {
                "MSI installs need the native Windows Installer uninstaller"
            }
            Self::NoInstallLocation => "no install location is known",
            Self::SharedSystemLocation => "shared or system install roots cannot be removed",
        }
    }
}

/// Check whether an app is eligible for force (manual) uninstall.
///
/// Pure: never touches the filesystem; only metadata on `app` and the caller's
/// protected-id set decides. Ordering is deliberate so the most specific safety
/// reason wins.
pub fn force_eligibility(app: &AppEntry, is_protected: bool) -> Result<(), ForceIneligibility> {
    if is_protected {
        return Err(ForceIneligibility::Protected);
    }
    if app.source.is_windows_component() {
        return Err(ForceIneligibility::WindowsComponent);
    }
    if app.is_system_component {
        return Err(ForceIneligibility::SystemComponent);
    }
    if app.source == AppSource::AppX || app.installer_type == InstallerType::AppX {
        return Err(ForceIneligibility::StoreAppX);
    }
    if app.source.is_game() {
        return Err(ForceIneligibility::LauncherGame);
    }
    if app.msi_registered
        || app.installer_type == InstallerType::Msi
        || app.source == AppSource::Msi
    {
        return Err(ForceIneligibility::MsiRegistration);
    }
    if app
        .install_location
        .as_ref()
        .is_none_or(|path| path.as_os_str().is_empty() || path.to_string_lossy().trim().is_empty())
    {
        return Err(ForceIneligibility::NoInstallLocation);
    }
    if app
        .install_location
        .as_deref()
        .is_some_and(|path| crate::safety::lexical_path_reason(path).is_some())
    {
        return Err(ForceIneligibility::SharedSystemLocation);
    }
    Ok(())
}

/// Options controlling one Force Uninstall run.
#[derive(Debug, Clone)]
pub struct ForceOptions {
    pub dry_run: bool,
    pub timeout: Duration,
    pub hooks: HookConfig,
    pub backup_root: Option<PathBuf>,
    pub delete_mode: DeleteMode,
    pub auto_kill_locking_processes: bool,
    pub protected_ids: BTreeSet<String>,
}

impl Default for ForceOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            timeout: Duration::from_secs(15 * 60),
            hooks: HookConfig::default(),
            backup_root: None,
            delete_mode: DeleteMode::RecycleBin,
            auto_kill_locking_processes: false,
            protected_ids: BTreeSet::new(),
        }
    }
}

/// Platform ports used by Force removal.
pub struct ForceDeps {
    pub launcher: Arc<dyn ProcessLauncher>,
    pub process_control: Arc<dyn ProcessControl>,
    pub registry: Arc<dyn RegistryReader>,
    pub registry_writer: Arc<dyn RegistryWriter>,
    pub fs: Arc<dyn FileSystem>,
    pub remover: Arc<dyn FileRemover>,
    pub writer: Arc<dyn FileWriter>,
    pub startup: Option<StartupManager>,
    pub paths: SystemPaths,
    /// Quarantine storage and platform capture used before deleting startup
    /// entries. Startup deletion is skipped when either is missing.
    pub quarantine_store: Option<QuarantineStore>,
    pub quarantine_platform: Option<Arc<dyn QuarantinePlatform>>,
    /// Batch directories that gained at least one startup capture, for the
    /// caller to surface in History.
    pub quarantine_captures: Option<Arc<Mutex<Vec<PathBuf>>>>,
}

type BackupRecorder = Arc<dyn Fn(&AppEntry, &std::path::Path) -> Result<(), String> + Send + Sync>;

/// Sequential Force Uninstall state machine. Force never runs a vendor
/// uninstaller; hooks and removal stages are still cooperatively cancellable.
pub struct ForceQueue {
    apps: Vec<AppEntry>,
    installed_apps: Vec<AppEntry>,
    options: ForceOptions,
    deps: ForceDeps,
    recorder: Option<BackupRecorder>,
    discovery: Option<Arc<DiscoveryEngine>>,
    reviewed: HashMap<String, FolderPreview>,
    control_rx: Receiver<QueueControl>,
    event_tx: Sender<QueueEvent>,
}

impl ForceQueue {
    pub fn new(
        apps: Vec<AppEntry>,
        mut installed_apps: Vec<AppEntry>,
        mut options: ForceOptions,
        deps: ForceDeps,
    ) -> (Self, QueueEvents) {
        // Queued targets always count as installed until they are actually
        // removed, even if a caller's inventory snapshot omitted them.
        for app in &apps {
            if !installed_apps.iter().any(|other| other.id == app.id) {
                installed_apps.push(app.clone());
            }
        }
        if options.backup_root.is_none() {
            options.backup_root = deps.paths.local_appdata.as_ref().map(|root| {
                crate::footprint::backups_root_in(root).join(format!(
                    "force-uninstall-{}",
                    time::OffsetDateTime::now_utc().unix_timestamp()
                ))
            });
        }
        let (event_tx, events) = mpsc::channel();
        let (control_tx, control_rx) = mpsc::channel();
        (
            Self {
                apps,
                installed_apps,
                options,
                deps,
                recorder: None,
                discovery: None,
                reviewed: HashMap::new(),
                control_rx,
                event_tx,
            },
            QueueEvents {
                events,
                control: control_tx,
            },
        )
    }

    /// Bind the GUI confirmation to the read-only review and a live owner source.
    pub fn with_review(
        mut self,
        discovery: Arc<DiscoveryEngine>,
        trees: HashMap<String, FolderPreview>,
    ) -> Self {
        self.discovery = Some(discovery);
        self.reviewed = trees;
        self
    }

    /// Persist the export before any process termination or removal.
    pub fn with_backup_recorder(mut self, recorder: BackupRecorder) -> Self {
        self.recorder = Some(recorder);
        self
    }

    pub fn run(self) -> QueueSummary {
        let Self {
            apps,
            installed_apps,
            options,
            deps,
            control_rx,
            event_tx,
            recorder,
            discovery,
            reviewed,
        } = self;
        let shared = Arc::new(ForceShared {
            recorder,
            discovery,
            reviewed: Mutex::new(reviewed),
            events: Mutex::new(event_tx),
            controls: Mutex::new(control_rx),
            cancellation: CancellationToken::new(),
            skip_current: AtomicBool::new(false),
            skipped: Mutex::new(HashSet::new()),
            active_tokens: Mutex::new(HashMap::new()),
            terminate_requests: Mutex::new(HashSet::new()),
            results: Mutex::new((0..apps.len()).map(|_| None).collect()),
            options,
            deps,
        });
        shared.emit(QueueEvent::Started {
            total: apps.len(),
            dry_run: shared.options.dry_run,
        });

        if shared.options.dry_run {
            for (index, app) in apps.iter().enumerate() {
                let mut result =
                    if let Some(reason) = force_preflight_block(app, &installed_apps, &shared) {
                        result_for(app, QueueItemStatus::Skipped, 0, Some(reason))
                    } else {
                        result_for(app, QueueItemStatus::DryRun, 0, None)
                    };
                if result.status == QueueItemStatus::DryRun {
                    result.message = Some(format!(
                        "Force Uninstall would remove {}",
                        app.install_location
                            .as_deref()
                            .map_or_else(|| "app".to_string(), |path| path.display().to_string())
                    ));
                }
                shared.store_result(index, result.clone());
                shared.emit(QueueEvent::AppFinished { result });
            }
            return shared.finish(&apps, false);
        }

        for index in 0..apps.len() {
            shared.poll_controls();
            if shared.aborted() {
                break;
            }
            let app = &apps[index];
            if shared.take_skip_current() || shared.is_skipped(&app.id) {
                let result = result_for(app, QueueItemStatus::Skipped, 0, Some("skipped".into()));
                finish_force_result(&shared, index, result);
                continue;
            }
            run_force_one(&shared, index, &apps, &installed_apps);
        }
        let aborted = shared.aborted();
        shared.finish(&apps, aborted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ForceCheck {
    Continue,
    Aborted,
    Terminated,
    Skipped,
}

enum ForceStageOutcome {
    Removed { messages: Vec<String> },
    Aborted,
    Terminated,
    Skipped,
    Failed(String),
}

fn check_force(shared: &ForceShared, token: &CancellationToken, app_id: &str) -> ForceCheck {
    shared.poll_controls();
    match token.signal() {
        CancelSignal::Aborted => ForceCheck::Aborted,
        CancelSignal::Terminated => ForceCheck::Terminated,
        CancelSignal::None => {
            if shared.take_skip_current() || shared.is_skipped(app_id) {
                ForceCheck::Skipped
            } else {
                ForceCheck::Continue
            }
        }
    }
}

fn stage_stop(check: ForceCheck) -> Option<ForceStageOutcome> {
    match check {
        ForceCheck::Continue => None,
        ForceCheck::Aborted => Some(ForceStageOutcome::Aborted),
        ForceCheck::Terminated => Some(ForceStageOutcome::Terminated),
        ForceCheck::Skipped => Some(ForceStageOutcome::Skipped),
    }
}

fn run_force_one(
    shared: &Arc<ForceShared>,
    index: usize,
    apps: &[AppEntry],
    installed_apps: &[AppEntry],
) {
    let app = &apps[index];
    let token = shared.register_token(&app.id);
    let result = force_one_result(shared, app, installed_apps, &token);
    shared.unregister_token(&app.id);
    finish_force_result(shared, index, result);
}

fn force_one_result(
    shared: &Arc<ForceShared>,
    app: &AppEntry,
    installed_apps: &[AppEntry],
    token: &CancellationToken,
) -> QueueResult {
    if let Some(reason) = force_preflight_block(app, installed_apps, shared) {
        return result_for(app, QueueItemStatus::Skipped, 0, Some(reason));
    }

    shared.emit(QueueEvent::AppStarted {
        app_id: app.id.clone(),
        display_name: app.display_name.clone(),
        attempt: 1,
        command: format!(
            "Force Uninstall: {}",
            app.install_location
                .as_deref()
                .map_or_else(|| app.id.clone(), |path| path.display().to_string())
        ),
    });

    if let Err(message) = run_force_pre_hook(shared, app, token) {
        if shared.aborted() {
            return result_for(
                app,
                QueueItemStatus::Cancelled,
                1,
                Some("queue aborted".into()),
            );
        }
        return result_for(app, QueueItemStatus::Failed, 1, Some(message));
    }

    match force_remove_stages(shared, app, installed_apps, token) {
        ForceStageOutcome::Removed { mut messages } => {
            run_force_post_hook(shared, app, token, &mut messages);
            result_for(
                app,
                QueueItemStatus::Succeeded,
                1,
                Some(if messages.is_empty() {
                    "Force Uninstall completed".into()
                } else {
                    messages.join("; ")
                }),
            )
        }
        ForceStageOutcome::Aborted => result_for(
            app,
            QueueItemStatus::Cancelled,
            1,
            Some("queue aborted".into()),
        ),
        ForceStageOutcome::Terminated => result_for(
            app,
            QueueItemStatus::Failed,
            1,
            Some("Terminated by user".into()),
        ),
        ForceStageOutcome::Skipped => {
            result_for(app, QueueItemStatus::Skipped, 1, Some("skipped".into()))
        }
        ForceStageOutcome::Failed(message) => {
            result_for(app, QueueItemStatus::Failed, 1, Some(message))
        }
    }
}

fn run_force_pre_hook(
    shared: &ForceShared,
    app: &AppEntry,
    token: &CancellationToken,
) -> Result<(), String> {
    let Some(raw) = shared.options.hooks.command_for(HookPhase::Pre) else {
        return Ok(());
    };
    let spec = validate_hook(Some(raw), shared.deps.fs.as_ref())
        .map_err(|error| format!("pre-uninstall hook invalid: {error}"))?
        .ok_or_else(|| "pre-uninstall hook is empty".to_string())?;
    match run_hook_cancellable(
        shared.deps.launcher.as_ref(),
        &spec,
        app,
        HookPhase::Pre,
        shared.options.timeout,
        token,
        &|| shared.poll_controls(),
    ) {
        Ok(outcome) if outcome.succeeded() => Ok(()),
        Ok(outcome) => Err(format!(
            "pre-uninstall hook failed: {}",
            outcome.message.unwrap_or_else(|| "non-zero exit".into())
        )),
        Err(error) => Err(format!("pre-uninstall hook failed: {error}")),
    }
}

fn run_force_post_hook(
    shared: &ForceShared,
    app: &AppEntry,
    token: &CancellationToken,
    messages: &mut Vec<String>,
) {
    let Some(raw) = shared.options.hooks.command_for(HookPhase::Post) else {
        return;
    };
    shared.poll_controls();
    if shared.aborted() {
        messages.push("post-uninstall hook skipped: queue aborted".into());
        return;
    }
    let result = validate_hook(Some(raw), shared.deps.fs.as_ref()).and_then(|spec| {
        let spec = spec.ok_or_else(|| "post-uninstall hook is empty".to_string())?;
        run_hook_cancellable(
            shared.deps.launcher.as_ref(),
            &spec,
            app,
            HookPhase::Post,
            shared.options.timeout,
            token,
            &|| shared.poll_controls(),
        )
        .map_err(|error| format!("post-uninstall hook failed: {error}"))
    });
    match result {
        Ok(outcome) if outcome.succeeded() => {}
        Ok(outcome) => messages.push(format!(
            "post-uninstall hook warning: {}",
            outcome.message.unwrap_or_else(|| "non-zero exit".into())
        )),
        Err(message) => messages.push(format!("post-uninstall hook warning: {message}")),
    }
}

fn force_remove_stages(
    shared: &ForceShared,
    app: &AppEntry,
    installed_apps: &[AppEntry],
    token: &CancellationToken,
) -> ForceStageOutcome {
    if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
        return stop;
    }
    // Re-run the read-only assessment after the pre-hook and immediately
    // before any registry backup or removal, so mid-queue state changes win.
    if let Some(reason) = force_preflight_block(app, installed_apps, shared) {
        return ForceStageOutcome::Failed(reason);
    }
    let Some(location) = app.install_location.as_deref() else {
        return ForceStageOutcome::Failed("no install location is known".into());
    };
    let mut messages = Vec::new();

    let mut registry_keys = Vec::new();
    if let Some(key) = app.registry_key.as_ref() {
        match shared.deps.registry.key_exists(key) {
            Ok(true) => {
                let remaining: Vec<AppEntry> = installed_apps
                    .iter()
                    .filter(|other| other.id != app.id)
                    .cloned()
                    .collect();
                let safety =
                    SafetyEngine::new(shared.deps.fs.as_ref(), &shared.deps.paths, &remaining);
                let assessment =
                    safety.assess_registry(app, key, crate::safety::RegistryRole::UninstallKey);
                if assessment.hard_blocked {
                    return ForceStageOutcome::Failed(format!(
                        "safety blocked registry key {}: {}",
                        key.path,
                        assessment.reasons.join("; ")
                    ));
                }
                registry_keys.push(key.clone());
            }
            Ok(false) => {}
            Err(error) => {
                return ForceStageOutcome::Failed(format!(
                    "could not inspect registry key: {error}"
                ))
            }
        }
    }
    if !registry_keys.is_empty() {
        let Some(root) = shared.options.backup_root.as_ref() else {
            return ForceStageOutcome::Failed(
                "no backup directory available, refusing registry deletion".into(),
            );
        };
        let app_root = root.join(crate::util::stable_path_id("force", &[&app.id]));
        match RegistryBackup::build(
            shared.deps.registry.as_ref(),
            shared.deps.writer.as_ref(),
            &app_root,
            &registry_keys,
        ) {
            Ok(backup) => {
                if let Some(record) = &shared.recorder {
                    if let Err(error) = record(app, &backup.directory) {
                        return ForceStageOutcome::Failed(format!(
                            "Backup at {}. History write failed, nothing removed. {error}",
                            backup.directory.display()
                        ));
                    }
                }
                messages.push(format!("registry backup: {}", backup.directory.display()));
            }
            Err(error) => {
                return ForceStageOutcome::Failed(format!(
                    "registry backup failed, nothing deleted: {error}"
                ))
            }
        }
    }
    if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
        return stop;
    }

    if shared.options.auto_kill_locking_processes {
        let processes = match shared.deps.process_control.find_locking(location) {
            Ok(processes) => processes,
            Err(error) => {
                return ForceStageOutcome::Failed(format!(
                    "could not inspect locking processes: {error}"
                ))
            }
        };
        if !processes.is_empty() {
            for process in &processes {
                if let Err(error) = process.check_termination() {
                    return ForceStageOutcome::Failed(error.to_string());
                }
            }
            shared.emit(QueueEvent::AppKillingProcesses {
                app_id: app.id.clone(),
                processes: processes.clone(),
            });
            for process in processes {
                if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
                    return stop;
                }
                if let Err(error) = shared
                    .deps
                    .process_control
                    .terminate_locking(location, &process)
                {
                    return ForceStageOutcome::Failed(format!(
                        "could not terminate {} ({}): {error}",
                        process.name, process.pid
                    ));
                }
                messages.push(format!("terminated {} ({})", process.name, process.pid));
            }
        }
    }
    if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
        return stop;
    }

    if let Some(reason) = force_preflight_block(app, installed_apps, shared) {
        return ForceStageOutcome::Failed(reason);
    }
    if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
        return stop;
    }
    if shared.deps.fs.exists(location) {
        match shared
            .deps
            .remover
            .remove(location, shared.options.delete_mode)
        {
            Ok(_) => messages.push(format!("removed {}", location.display())),
            Err(error) => {
                return ForceStageOutcome::Failed(format!(
                    "could not remove {}: {error}",
                    location.display()
                ))
            }
        }
    }
    if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
        return stop;
    }

    for key in &registry_keys {
        if app.originals.is_some() || shared.discovery.is_some() {
            if let Err(message) =
                crate::providers::registry::verify_registration(app, shared.deps.registry.as_ref())
            {
                return ForceStageOutcome::Failed(message);
            }
        }
        match shared.deps.registry_writer.delete_tree(key) {
            Ok(()) => messages.push(format!("deleted registry key {}", key.path)),
            Err(error) => {
                return ForceStageOutcome::Failed(format!(
                    "could not delete registry key {}: {error}",
                    key.path
                ))
            }
        }
        if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
            return stop;
        }
    }

    if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
        return stop;
    }
    if let Some(manager) = shared.deps.startup.as_ref() {
        let owned: Vec<_> = manager
            .list()
            .entries
            .into_iter()
            .filter(|entry| {
                startup_command_targets_install_dir(
                    &entry.command,
                    location,
                    shared.deps.fs.as_ref(),
                )
            })
            .collect();
        if !owned.is_empty() {
            let (Some(store), Some(platform)) = (
                shared.deps.quarantine_store.as_ref(),
                shared.deps.quarantine_platform.as_ref(),
            ) else {
                messages
                    .push("startup cleanup skipped: quarantine capture is not configured".into());
                return ForceStageOutcome::Removed { messages };
            };
            let mut batch = match store.create_active_batch(vec![
                crate::quarantine::QuarantineApp::from_source(&app.id, &app.display_name),
            ]) {
                Ok(batch) => batch,
                Err(error) => {
                    messages.push(format!(
                        "startup cleanup skipped: could not create a quarantine batch: {error}"
                    ));
                    return ForceStageOutcome::Removed { messages };
                }
            };
            let mut captured = false;
            for entry in owned {
                if let Some(stop) = stage_stop(check_force(shared, token, &app.id)) {
                    return stop;
                }
                let backup = match batch.capture_startup(platform.as_ref(), &entry) {
                    Ok(backup) => backup,
                    Err(error) => {
                        messages.push(format!(
                            "startup cleanup skipped for {}: could not capture a recovery copy: {error}",
                            entry.name
                        ));
                        continue;
                    }
                };
                match manager.delete(&entry, false) {
                    Ok(()) => {
                        captured = true;
                        messages.push(format!("removed startup entry {}", entry.name));
                    }
                    Err(error) => {
                        if let Err(discard) = batch.discard_startup_capture(&backup) {
                            messages.push(format!(
                                "startup cleanup warning for {}: recovery copy kept because it could not be discarded: {discard}",
                                entry.name
                            ));
                        }
                        messages.push(format!(
                            "startup cleanup warning for {}: {}",
                            entry.name, error
                        ));
                    }
                }
            }
            if captured {
                if let Some(captures) = &shared.deps.quarantine_captures {
                    captures.lock().unwrap().push(batch.dir().to_path_buf());
                }
            } else if let Err(error) = batch.discard_if_empty() {
                messages.push(format!(
                    "startup cleanup warning: empty quarantine batch could not be removed: {error}"
                ));
            }
        }
    }
    ForceStageOutcome::Removed { messages }
}

fn force_preflight_block(
    app: &AppEntry,
    installed: &[AppEntry],
    shared: &ForceShared,
) -> Option<String> {
    let current;
    let owners = if let Some(discovery) = &shared.discovery {
        current = match discovery.discover().into_owners() {
            Ok(apps) => apps,
            Err(error) => return Some(error),
        };
        current.as_slice()
    } else {
        installed
    };
    let tree = match review_force(
        app,
        owners,
        shared.deps.fs.as_ref(),
        &shared.deps.paths,
        &shared.options.protected_ids,
    ) {
        Ok(tree) => tree,
        Err(error) => return Some(error),
    };
    let mut reviewed = lock(&shared.reviewed);
    match reviewed.get(&app.id) {
        Some(previous) if previous == &tree => None,
        None if shared.discovery.is_none() => {
            // Non-interactive clients still pin the first assessment across hooks.
            reviewed.insert(app.id.clone(), tree);
            None
        }
        _ => Some(
            "Folder contents changed or were not reviewed. Review Force Uninstall again.".into(),
        ),
    }
}

/// Read-only review. Both preview and execution require one identical current owner.
pub fn review_force(
    app: &AppEntry,
    installed: &[AppEntry],
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    protected_ids: &BTreeSet<String>,
) -> Result<FolderPreview, String> {
    force_eligibility(app, protected_ids.contains(&app.id))
        .map_err(|reason| format!("Force Uninstall blocked: {}", reason.label()))?;
    let location = app
        .install_location
        .as_deref()
        .ok_or("Missing install location")?;
    let mut matches = installed.iter().filter(|row| row.id == app.id);
    if !matches.next().is_some_and(|row| row.same_target(app)) || matches.next().is_some() {
        return Err("Application registration changed. Rescan Applications.".into());
    }
    let remaining: Vec<_> = installed
        .iter()
        .filter(|row| row.id != app.id)
        .cloned()
        .collect();
    let safety = SafetyEngine::new(fs, paths, &remaining);
    let mut tree = FolderPreview::default();
    let assessment =
        safety.assess_with_preview(app, location, &PathRole::InstallDirectory, Some(&mut tree));
    if let Some(reason) = crate::junk::personal_data_finding(&tree) {
        return Err(format!(
            "Force Uninstall blocked: safety confidence {} below good. {reason} {}",
            assessment.level.label(),
            executable_summary(&tree)
        ));
    }
    if assessment.hard_blocked {
        let executables = executable_summary(&tree);
        return Err(format!(
            "safety blocked: {} {executables}",
            assessment.reasons.join("; ")
        ));
    }
    if assessment.level < ConfidenceLevel::Good {
        return Err(format!(
            "safety confidence {} below good: {}",
            assessment.level.label(),
            assessment.reasons.join("; ")
        ));
    }
    if !fs.is_dir(location) {
        return Err("Force Uninstall blocked: install location is not a directory".into());
    }
    Ok(tree)
}

pub fn executable_summary(tree: &FolderPreview) -> String {
    let mut files = tree
        .entries
        .iter()
        .filter(|e| {
            e.bytes.is_some()
                && Path::new(&e.name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        })
        .map(|e| e.name.as_str());
    let names = files.by_ref().take(6).collect::<Vec<_>>().join(", ");
    let more = files.count();
    match (names.is_empty(), more) {
        (true, _) => "No executables found.".to_string(),
        (_, 0) => format!("Executables: {names}"),
        _ => format!("Executables: {names} (+{more})"),
    }
}

/// Only a startup command whose executable target (argv[0]) is strictly inside
/// the removed install directory belongs to that app. Arguments never count.
fn startup_command_targets_install_dir(
    command: &str,
    install_dir: &Path,
    fs: &dyn FileSystem,
) -> bool {
    let program = crate::command::parse_command(command, fs).program;
    if program.as_os_str().is_empty() {
        return false;
    }
    let exe_text = canonical_startup_path(&program.to_string_lossy().replace('/', "\\"));
    if !is_absolute_startup_program(&exe_text) {
        return false;
    }
    let exe_key = crate::util::normalize_path_key(Path::new(&exe_text));
    let dir_key = crate::util::normalize_path_key(install_dir);
    if dir_key.is_empty() || exe_key == dir_key {
        return false;
    }
    crate::util::path_is_within(&exe_key, &dir_key)
}

fn canonical_startup_path(text: &str) -> String {
    if text.len() > 8
        && (text.starts_with(r"\\?\") || text.starts_with(r"\\.\"))
        && text.as_bytes()[4..8].eq_ignore_ascii_case(b"unc\\")
    {
        return format!(r"\\?\UNC\{}", &text[8..]);
    }
    text.to_owned()
}

fn is_absolute_startup_program(program: &str) -> bool {
    let trimmed = program.trim_matches('"').trim();
    if crate::util::extract_drive_letter(trimmed).is_some() {
        return true;
    }
    if let Some(rest) = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\\.\"))
    {
        if rest
            .as_bytes()
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"UNC\\"))
        {
            return true;
        }
        return crate::util::extract_drive_letter(rest).is_some();
    }
    trimmed.starts_with(r"\\")
}

fn finish_force_result(shared: &ForceShared, index: usize, result: QueueResult) {
    shared.store_result(index, result.clone());
    shared.emit(QueueEvent::AppFinished { result });
}

fn result_for(
    app: &AppEntry,
    status: QueueItemStatus,
    attempts: u32,
    message: Option<String>,
) -> QueueResult {
    let mut result = QueueResult::new(
        app.id.clone(),
        app.display_name.clone(),
        app.installer_type,
        status,
    );
    result.attempts = attempts;
    result.message = message;
    result
}

struct ForceShared {
    recorder: Option<BackupRecorder>,
    discovery: Option<Arc<DiscoveryEngine>>,
    reviewed: Mutex<HashMap<String, FolderPreview>>,
    events: Mutex<Sender<QueueEvent>>,
    controls: Mutex<Receiver<QueueControl>>,
    cancellation: CancellationToken,
    skip_current: AtomicBool,
    skipped: Mutex<HashSet<String>>,
    active_tokens: Mutex<HashMap<String, CancellationToken>>,
    terminate_requests: Mutex<HashSet<String>>,
    results: Mutex<Vec<Option<QueueResult>>>,
    options: ForceOptions,
    deps: ForceDeps,
}

impl ForceShared {
    fn emit(&self, event: QueueEvent) {
        let sender = lock(&self.events);
        let _ = sender.send(event);
    }

    fn aborted(&self) -> bool {
        self.cancellation.is_aborted()
    }

    fn take_skip_current(&self) -> bool {
        self.skip_current.swap(false, Ordering::SeqCst)
    }

    fn is_skipped(&self, app_id: &str) -> bool {
        lock(&self.skipped).contains(app_id)
    }

    fn poll_controls(&self) {
        let controls = lock(&self.controls);
        loop {
            match controls.try_recv() {
                Ok(QueueControl::Abort) => self.cancellation.abort(),
                Ok(QueueControl::SkipCurrent) => {
                    self.skip_current.store(true, Ordering::SeqCst);
                }
                Ok(QueueControl::SkipApp { app_id }) => {
                    lock(&self.skipped).insert(app_id);
                }
                Ok(QueueControl::TerminateHung { app_id }) => {
                    let active = lock(&self.active_tokens);
                    if let Some(token) = active.get(&app_id) {
                        token.request_terminate();
                    } else {
                        lock(&self.terminate_requests).insert(app_id);
                    }
                }
                Ok(
                    QueueControl::AllowKill { .. }
                    | QueueControl::DenyKill { .. }
                    | QueueControl::Retry { .. },
                ) => {}
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
    }

    fn register_token(&self, app_id: &str) -> CancellationToken {
        lock(&self.terminate_requests).remove(app_id);
        let token = self.cancellation.fork();
        lock(&self.active_tokens).insert(app_id.to_owned(), token.clone());
        token
    }

    fn unregister_token(&self, app_id: &str) {
        lock(&self.active_tokens).remove(app_id);
        lock(&self.terminate_requests).remove(app_id);
    }

    fn store_result(&self, index: usize, result: QueueResult) {
        if let Some(slot) = lock(&self.results).get_mut(index) {
            *slot = Some(result);
        }
    }

    fn finish(&self, apps: &[AppEntry], aborted: bool) -> QueueSummary {
        let mut stored = lock(&self.results);
        for (index, slot) in stored.iter_mut().enumerate() {
            if slot.is_none() {
                let app = &apps[index];
                *slot = Some(QueueResult {
                    app_id: app.id.clone(),
                    display_name: app.display_name.clone(),
                    installer_type: app.installer_type,
                    status: if aborted {
                        QueueItemStatus::Cancelled
                    } else {
                        QueueItemStatus::Skipped
                    },
                    exit_code: None,
                    attempts: 0,
                    message: Some(if aborted {
                        "queue aborted".into()
                    } else {
                        "not run".into()
                    }),
                });
            }
        }
        let results: Vec<QueueResult> = stored.drain(..).flatten().collect();
        drop(stored);
        let summary = QueueSummary { results, aborted };
        self.emit(QueueEvent::Finished {
            summary: summary.clone(),
        });
        summary
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    use crate::command::CommandSpec;
    use crate::model::Architecture;
    use crate::ports::{RegistryError, RegistryKey, RegistryValue, RemoveError, RemoveOutcome};
    use crate::quarantine::{
        CapturedStartupFile, PlatformRestoreError, QuarantinePlatform, StartupCapture,
    };
    use crate::runner::{LockingProcess, ProcessOutcome, RunnerError, RunningProcess};
    use crate::startup::{
        StartupEntry, StartupError, StartupListing, StartupScope, StartupSource, StartupStore,
    };
    use crate::test_support::InMemoryFileSystem;

    fn app(source: AppSource, installer: InstallerType, location: Option<&str>) -> AppEntry {
        let mut app = AppEntry::new("test:1", "Test App", source);
        app.installer_type = installer;
        app.install_location = location.map(std::path::PathBuf::from);
        app
    }

    #[test]
    fn eligible_sources_with_install_location() {
        for source in [
            AppSource::Registry,
            AppSource::Orphaned,
            AppSource::Winget,
            AppSource::Scoop,
            AppSource::Chocolatey,
        ] {
            let entry = app(source, InstallerType::Unknown, Some(r"C:\apps\test"));
            assert_eq!(force_eligibility(&entry, false), Ok(()), "{source:?}");
        }
        for installer in [
            InstallerType::Portable,
            InstallerType::Nsis,
            InstallerType::InnoSetup,
            InstallerType::InstallShield,
            InstallerType::Squirrel,
            InstallerType::Burn,
            InstallerType::Unknown,
        ] {
            let entry = app(AppSource::Registry, installer, Some(r"C:\apps\test"));
            assert_eq!(force_eligibility(&entry, false), Ok(()), "{installer:?}");
        }
    }

    #[test]
    fn hard_blocks_take_priority_in_contract_order() {
        let cases = [
            (
                AppSource::AppX,
                InstallerType::AppX,
                ForceIneligibility::StoreAppX,
            ),
            (
                AppSource::Steam,
                InstallerType::Steam,
                ForceIneligibility::LauncherGame,
            ),
            (
                AppSource::Epic,
                InstallerType::Unknown,
                ForceIneligibility::LauncherGame,
            ),
            (
                AppSource::Gog,
                InstallerType::Unknown,
                ForceIneligibility::LauncherGame,
            ),
            (
                AppSource::Ea,
                InstallerType::Unknown,
                ForceIneligibility::LauncherGame,
            ),
            (
                AppSource::Ubisoft,
                InstallerType::Unknown,
                ForceIneligibility::LauncherGame,
            ),
            (
                AppSource::Msi,
                InstallerType::Unknown,
                ForceIneligibility::MsiRegistration,
            ),
            (
                AppSource::Registry,
                InstallerType::Msi,
                ForceIneligibility::MsiRegistration,
            ),
        ];
        for (source, installer, expected) in cases {
            let entry = app(source, installer, Some(r"C:\apps\test"));
            assert_eq!(
                force_eligibility(&entry, false),
                Err(expected),
                "{source:?}"
            );
        }
    }

    #[test]
    fn windows_features_and_updates_are_never_force_eligible() {
        for source in [AppSource::WindowsFeature, AppSource::WindowsUpdate] {
            let mut entry = app(source, InstallerType::Unknown, Some(r"C:\apps\test"));
            entry.is_system_component = true;
            assert_eq!(
                force_eligibility(&entry, false),
                Err(ForceIneligibility::WindowsComponent),
                "{source:?}"
            );
        }
    }

    #[test]
    fn shared_and_system_roots_are_refused_but_their_app_subfolders_remain_eligible() {
        for root in [
            r"C:\",
            r"D:\",
            r"C:\Program Files",
            r"C:\Program Files (x86)",
            r"C:\Windows",
            r"C:\ProgramData",
            r"C:\Program Files\Common Files",
        ] {
            let entry = app(AppSource::Registry, InstallerType::Unknown, Some(root));
            assert_eq!(
                force_eligibility(&entry, false),
                Err(ForceIneligibility::SharedSystemLocation),
                "{root}"
            );
        }
        for location in [
            r"C:\Program Files\Alpha",
            r"C:\Program Files (x86)\Beta",
            r"C:\ProgramData\Gamma",
        ] {
            let entry = app(AppSource::Registry, InstallerType::Unknown, Some(location));
            assert_eq!(
                force_eligibility(&entry, false),
                Ok(()),
                "app subfolder {location} must stay eligible"
            );
        }
    }

    #[test]
    fn store_appx_blocked_by_installer_type_without_appx_source() {
        let entry = app(
            AppSource::Registry,
            InstallerType::AppX,
            Some(r"C:\apps\test"),
        );
        assert_eq!(
            force_eligibility(&entry, false),
            Err(ForceIneligibility::StoreAppX)
        );
    }

    #[test]
    fn msi_source_blocked_even_when_installer_type_is_not_normalized() {
        let entry = app(
            AppSource::Msi,
            InstallerType::Unknown,
            Some(r"C:\apps\test"),
        );
        assert_eq!(
            force_eligibility(&entry, false),
            Err(ForceIneligibility::MsiRegistration)
        );
    }

    #[test]
    fn missing_and_empty_location_block() {
        assert_eq!(
            force_eligibility(
                &app(AppSource::Registry, InstallerType::Portable, None),
                false
            ),
            Err(ForceIneligibility::NoInstallLocation)
        );
        assert_eq!(
            force_eligibility(
                &app(AppSource::Registry, InstallerType::Portable, Some("")),
                false
            ),
            Err(ForceIneligibility::NoInstallLocation)
        );
    }

    #[test]
    fn protected_and_system_component_win_over_every_other_reason() {
        let mut entry = app(AppSource::AppX, InstallerType::Msi, None);
        entry.is_system_component = true;
        assert_eq!(
            force_eligibility(&entry, true),
            Err(ForceIneligibility::Protected)
        );
        assert_eq!(
            force_eligibility(&entry, false),
            Err(ForceIneligibility::SystemComponent)
        );

        let mut game = app(AppSource::Steam, InstallerType::AppX, None);
        game.is_system_component = true;
        assert_eq!(
            force_eligibility(&game, false),
            Err(ForceIneligibility::SystemComponent)
        );
        assert_eq!(
            force_eligibility(&game, true),
            Err(ForceIneligibility::Protected)
        );
        game.is_system_component = false;
        assert_eq!(
            force_eligibility(&game, false),
            Err(ForceIneligibility::StoreAppX)
        );
    }

    #[test]
    fn path_existence_is_not_checked() {
        let entry = app(
            AppSource::Orphaned,
            InstallerType::Portable,
            Some(r"C:\does\not\exist"),
        );
        assert_eq!(entry.architecture, Architecture::Neutral);
        assert_eq!(force_eligibility(&entry, false), Ok(()));
    }

    struct UnexpectedLauncher;

    impl ProcessLauncher for UnexpectedLauncher {
        fn launch(&self, _command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
            Err(RunnerError::Message("unexpected launch".into()))
        }
    }

    struct ExitingLauncher {
        on_launch: Option<Box<dyn Fn() + Send + Sync>>,
    }

    struct ExitingProcess;

    impl RunningProcess for ExitingProcess {
        fn id(&self) -> u32 {
            1
        }

        fn wait(&mut self, _timeout: Duration) -> Result<ProcessOutcome, RunnerError> {
            Ok(ProcessOutcome::Exited(0))
        }

        fn terminate(&mut self) -> Result<(), RunnerError> {
            Ok(())
        }
    }

    impl ProcessLauncher for ExitingLauncher {
        fn launch(&self, _command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
            if let Some(on_launch) = &self.on_launch {
                on_launch();
            }
            Ok(Box::new(ExitingProcess))
        }
    }

    struct NoProcessControl;

    impl ProcessControl for NoProcessControl {
        fn find_locking(&self, _path: &Path) -> Result<Vec<LockingProcess>, RunnerError> {
            Ok(Vec::new())
        }

        fn terminate(&self, _process: &LockingProcess) -> Result<(), RunnerError> {
            Ok(())
        }
    }

    struct NoRegistry;

    impl RegistryReader for NoRegistry {
        fn subkeys(&self, _key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
            Err(RegistryError::new(2, "key not found"))
        }

        fn values(&self, _key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
            Ok(Vec::new())
        }
    }

    #[derive(Default)]
    struct RecordingWriter {
        deleted: Mutex<Vec<RegistryKey>>,
    }

    impl RegistryWriter for RecordingWriter {
        fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
            self.deleted.lock().unwrap().push(key.clone());
            Ok(())
        }
    }

    #[derive(Default)]
    struct RecordingRemover {
        calls: Mutex<Vec<PathBuf>>,
    }

    impl FileRemover for RecordingRemover {
        fn remove(&self, path: &Path, _mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
            self.calls.lock().unwrap().push(path.to_path_buf());
            Ok(RemoveOutcome::Recycled)
        }
    }

    struct NoopWriter;

    impl FileWriter for NoopWriter {
        fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
            Ok(())
        }

        fn write(&self, _path: &Path, _bytes: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct MemoryStartupStore {
        entries: Arc<Mutex<Vec<StartupEntry>>>,
        deletes: Arc<Mutex<Vec<String>>>,
    }

    impl MemoryStartupStore {
        fn with_entries(entries: Vec<StartupEntry>) -> Self {
            Self {
                entries: Arc::new(Mutex::new(entries)),
                deletes: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn deleted(&self) -> Vec<String> {
            self.deletes.lock().unwrap().clone()
        }
    }

    impl StartupStore for MemoryStartupStore {
        fn entries(&self) -> StartupListing {
            StartupListing {
                entries: self.entries.lock().unwrap().clone(),
                failures: Vec::new(),
            }
        }

        fn set_enabled(&self, _entry: &StartupEntry, _enabled: bool) -> Result<(), StartupError> {
            Ok(())
        }

        fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
            self.deletes.lock().unwrap().push(entry.name.clone());
            Ok(())
        }
    }

    fn hermetic_deps(
        root: &Path,
        fs: Arc<dyn FileSystem>,
        launcher: Arc<dyn ProcessLauncher>,
        remover: Arc<RecordingRemover>,
        registry_writer: Arc<RecordingWriter>,
        startup: Option<StartupManager>,
    ) -> ForceDeps {
        ForceDeps {
            launcher,
            process_control: Arc::new(NoProcessControl),
            registry: Arc::new(NoRegistry),
            registry_writer,
            fs,
            remover,
            writer: Arc::new(NoopWriter),
            startup,
            paths: SystemPaths::for_test(root),
            quarantine_store: None,
            quarantine_platform: None,
            quarantine_captures: None,
        }
    }

    fn hermetic_options(dry_run: bool) -> ForceOptions {
        ForceOptions {
            dry_run,
            backup_root: Some(PathBuf::from(r"X:\RBU\backups")),
            timeout: Duration::from_secs(30),
            ..ForceOptions::default()
        }
    }

    struct CapturePlatform;

    impl QuarantinePlatform for CapturePlatform {
        fn import_startup_registry(
            &self,
            _file: &crate::junk::VerifiedBackupFile,
            _backup: &crate::quarantine::StartupBackupRef,
        ) -> Result<(), PlatformRestoreError> {
            Err(PlatformRestoreError::platform("unused"))
        }

        fn restore_startup_folder(
            &self,
            _file: &crate::junk::VerifiedBackupFile,
            _original_path: &Path,
        ) -> Result<(), PlatformRestoreError> {
            Err(PlatformRestoreError::platform("unused"))
        }

        fn restore_startup_task(
            &self,
            _file: &crate::junk::VerifiedBackupFile,
            _location: &str,
        ) -> Result<(), PlatformRestoreError> {
            Err(PlatformRestoreError::platform("unused"))
        }

        fn import_registry_backup(
            &self,
            _verified: &crate::junk::VerifiedBackup,
        ) -> Result<(), String> {
            Err("unused".into())
        }

        fn capture_startup(
            &self,
            entry: &StartupEntry,
            dest_dir: &Path,
        ) -> Result<StartupCapture, String> {
            let payload = b"captured-startup";
            let meta = format!("Name: {}\n", entry.name);
            std::fs::write(dest_dir.join("entry.reg"), payload).map_err(|e| e.to_string())?;
            std::fs::write(dest_dir.join("entry.txt"), meta.as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(StartupCapture {
                files: vec![
                    CapturedStartupFile {
                        file: "entry.reg".into(),
                        bytes: payload.len() as u64,
                        sha256: crate::update::sha256_bytes(payload),
                    },
                    CapturedStartupFile {
                        file: "entry.txt".into(),
                        bytes: meta.len() as u64,
                        sha256: crate::update::sha256_bytes(meta.as_bytes()),
                    },
                ],
                original_path: None,
                registry_view: Some(64),
            })
        }
    }

    fn target_app(id: &str, name: &str, location: &str) -> AppEntry {
        let mut app = AppEntry::new(id, name, AppSource::Registry);
        app.install_location = Some(PathBuf::from(location));
        app
    }

    #[test]
    fn startup_matching_uses_only_normalized_argv0_inside_install_dir() {
        let fs = InMemoryFileSystem::new();
        let dir = Path::new(r"D:\Apps\Acme");
        for command in [
            r"D:\Apps\Acme\app.exe",
            r#""D:\Apps\Acme\sub\app.exe" --flag"#,
            r"d:/apps/acme/sub/app.exe --flag",
            r"\\?\D:\Apps\Acme\app.exe",
            r"D:\APPS\ACME\APP.EXE",
        ] {
            assert!(
                startup_command_targets_install_dir(command, dir, &fs),
                "{command}"
            );
        }
        assert!(startup_command_targets_install_dir(
            r"D:/Apps/Acme/sub/app.exe",
            Path::new(r"D:\Apps\Acme\"),
            &fs
        ));
        assert!(startup_command_targets_install_dir(
            r"D:\Apps\Acme\app.exe",
            Path::new(r"\\?\d:\apps\acme"),
            &fs
        ));
        assert!(startup_command_targets_install_dir(
            r"//?/D:/Apps/Acme/app.exe",
            dir,
            &fs
        ));
        assert!(startup_command_targets_install_dir(
            r"//server/share/Acme/sub/app.exe --flag",
            Path::new(r"\\server\share\Acme"),
            &fs
        ));
        assert!(startup_command_targets_install_dir(
            r"\\?\unc\server\share\Acme\app.exe",
            Path::new(r"\\server\share\Acme"),
            &fs
        ));
        for command in [
            r"D:\Apps\AcmeTools\tray.exe",
            r"C:\Windows\System32\cmd.exe /c D:\Apps\Acme\foo.bat",
            r"notepad.exe D:\Apps\Acme\readme.txt",
            r"D:\Apps\Acme",
            r"D:Acme\app.exe",
            r"Acme\app.exe",
        ] {
            assert!(
                !startup_command_targets_install_dir(command, dir, &fs),
                "{command}"
            );
        }
    }

    #[test]
    fn force_cleanup_deletes_only_startup_entries_inside_the_install_dir() {
        let root = Path::new(r"X:\RBU");
        let fs: Arc<dyn FileSystem> = Arc::new(
            InMemoryFileSystem::new()
                .with_file(r"X:\Apps\Acme\app.exe", b"MZ".to_vec())
                .with_file(r"X:\Apps\AcmeTools\tray.exe", b"MZ".to_vec()),
        );
        let store = MemoryStartupStore::with_entries(vec![
            StartupEntry::new(
                "Owned",
                r#""X:\Apps\Acme\app.exe" --minimized"#,
                StartupSource::Run,
                StartupScope::User,
                true,
                "Run",
            ),
            StartupEntry::new(
                "Sibling",
                r"X:\Apps\AcmeTools\tray.exe",
                StartupSource::Run,
                StartupScope::User,
                true,
                "Run",
            ),
            StartupEntry::new(
                "Argument",
                r"notepad.exe X:\Apps\Acme\readme.txt",
                StartupSource::Run,
                StartupScope::User,
                true,
                "Run",
            ),
            StartupEntry::new(
                "Child",
                r#""X:\Apps\Acme\sub\app.exe" --flag"#,
                StartupSource::Run,
                StartupScope::User,
                true,
                "Run",
            ),
        ]);
        let entry = target_app("registry:0123456789abcdef", "Acme", r"X:\Apps\Acme");
        let remover = Arc::new(RecordingRemover::default());
        let registry_writer = Arc::new(RecordingWriter::default());
        let temp = tempfile::tempdir().unwrap();
        let captures = Arc::new(Mutex::new(Vec::new()));
        let mut deps = hermetic_deps(
            root,
            fs,
            Arc::new(UnexpectedLauncher),
            remover.clone(),
            registry_writer.clone(),
            Some(StartupManager::new(Arc::new(store.clone()))),
        );
        deps.quarantine_store = Some(QuarantineStore::new(temp.path().join("quarantine")));
        deps.quarantine_platform = Some(Arc::new(CapturePlatform));
        deps.quarantine_captures = Some(captures.clone());
        let (queue, _events) = ForceQueue::new(
            vec![entry.clone()],
            vec![entry],
            hermetic_options(false),
            deps,
        );
        let summary = queue.run();

        assert_eq!(
            summary.results[0].status,
            QueueItemStatus::Succeeded,
            "{:?}",
            summary.results[0].message
        );
        assert_eq!(
            store.deleted(),
            vec!["Child".to_owned(), "Owned".to_owned()]
        );
        assert_eq!(remover.calls.lock().unwrap().len(), 1);
        assert!(registry_writer.deleted.lock().unwrap().is_empty());
        let directories = captures.lock().unwrap().clone();
        assert_eq!(directories.len(), 1);
        let batch = QuarantineStore::new(temp.path().join("quarantine"))
            .open_batch(directories[0].file_name().unwrap().to_str().unwrap())
            .unwrap();
        assert_eq!(batch.manifest().startup_backups.len(), 2);
    }

    #[test]
    fn dry_run_and_execution_block_unselected_child_overlap_with_same_reason() {
        let root = Path::new(r"X:\RBU");
        let fs: Arc<dyn FileSystem> = Arc::new(
            InMemoryFileSystem::new()
                .with_file(r"X:\Apps\Acme\app.exe", b"MZ".to_vec())
                .with_file(r"X:\Apps\Acme\Child\child.exe", b"MZ".to_vec()),
        );
        let parent = target_app("parent", "Acme", r"X:\Apps\Acme");
        let child = target_app("child", "Acme Child", r"X:\Apps\Acme\Child");
        let inventory = vec![parent.clone(), child];
        let mut messages = Vec::new();

        for dry_run in [true, false] {
            let remover = Arc::new(RecordingRemover::default());
            let registry_writer = Arc::new(RecordingWriter::default());
            let deps = hermetic_deps(
                root,
                fs.clone(),
                Arc::new(UnexpectedLauncher),
                remover.clone(),
                registry_writer.clone(),
                None,
            );
            let (queue, _events) = ForceQueue::new(
                vec![parent.clone()],
                inventory.clone(),
                hermetic_options(dry_run),
                deps,
            );
            let summary = queue.run();
            let result = &summary.results[0];

            assert_eq!(
                result.status,
                QueueItemStatus::Skipped,
                "dry_run={dry_run}: {:?}",
                result.message
            );
            assert!(remover.calls.lock().unwrap().is_empty());
            assert!(registry_writer.deleted.lock().unwrap().is_empty());
            messages.push(result.message.clone().unwrap_or_default());
        }

        assert_eq!(messages[0], messages[1]);
        assert!(
            messages[0].contains("path overlaps still-installed application Acme Child"),
            "{}",
            messages[0]
        );
    }

    #[test]
    fn dry_run_and_execution_block_low_confidence_directory_with_same_reason() {
        let root = Path::new(r"X:\RBU");
        let fs: Arc<dyn FileSystem> = Arc::new(
            InMemoryFileSystem::new()
                .with_file(r"X:\Apps\Acme\app.exe", b"MZ".to_vec())
                .with_file(r"X:\Apps\Acme\notes.pdf", b"pdf".to_vec()),
        );
        let entry = target_app("acme", "Acme", r"X:\Apps\Acme");
        let inventory = vec![entry.clone()];
        let mut messages = Vec::new();

        for dry_run in [true, false] {
            let remover = Arc::new(RecordingRemover::default());
            let registry_writer = Arc::new(RecordingWriter::default());
            let deps = hermetic_deps(
                root,
                fs.clone(),
                Arc::new(UnexpectedLauncher),
                remover.clone(),
                registry_writer.clone(),
                None,
            );
            let (queue, _events) = ForceQueue::new(
                vec![entry.clone()],
                inventory.clone(),
                hermetic_options(dry_run),
                deps,
            );
            let summary = queue.run();
            let result = &summary.results[0];

            assert_eq!(
                result.status,
                QueueItemStatus::Skipped,
                "dry_run={dry_run}: {:?}",
                result.message
            );
            assert!(remover.calls.lock().unwrap().is_empty());
            assert!(registry_writer.deleted.lock().unwrap().is_empty());
            messages.push(result.message.clone().unwrap_or_default());
        }

        assert_eq!(messages[0], messages[1]);
        assert!(
            messages[0].contains("safety confidence questionable below good"),
            "{}",
            messages[0]
        );
    }

    #[test]
    fn execution_rechecks_assessment_after_pre_hook_before_removal() {
        let root = Path::new(r"X:\RBU");
        let fs = InMemoryFileSystem::new().with_file(r"X:\Apps\Acme\app.exe", b"MZ".to_vec());
        let fs_for_hook = fs.clone();
        let launches = Arc::new(AtomicUsize::new(0));
        let launches_for_hook = launches.clone();
        let launcher = Arc::new(ExitingLauncher {
            on_launch: Some(Box::new(move || {
                launches_for_hook.fetch_add(1, Ordering::SeqCst);
                let _ = fs_for_hook
                    .clone()
                    .with_file(r"X:\Apps\Acme\notes.pdf", b"pdf".to_vec());
            })),
        });
        let entry = target_app("acme", "Acme", r"X:\Apps\Acme");
        let remover = Arc::new(RecordingRemover::default());
        let registry_writer = Arc::new(RecordingWriter::default());
        let deps = hermetic_deps(
            root,
            Arc::new(fs),
            launcher,
            remover.clone(),
            registry_writer.clone(),
            None,
        );
        let mut options = hermetic_options(false);
        options.hooks = HookConfig {
            pre_uninstall: Some("hook.exe".into()),
            post_uninstall: Some("post.exe".into()),
        };
        let (queue, _events) = ForceQueue::new(vec![entry.clone()], vec![entry], options, deps);
        let summary = queue.run();

        assert_eq!(launches.load(Ordering::SeqCst), 1);
        assert_eq!(
            summary.results[0].status,
            QueueItemStatus::Failed,
            "{:?}",
            summary.results[0].message
        );
        assert!(
            summary.results[0]
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("safety confidence questionable below good"),
            "{:?}",
            summary.results[0].message
        );
        assert!(remover.calls.lock().unwrap().is_empty());
        assert!(registry_writer.deleted.lock().unwrap().is_empty());
    }

    #[test]
    fn astra_force_media() {
        let root = Path::new("X:/RBU");
        for file in ["clip.mp4", "work.pdf", "backup.zip", "a/b/c/d/e/data.sav"] {
            let path = Path::new("X:/Portable/AcmeSuite");
            let fs = Arc::new(
                InMemoryFileSystem::new()
                    .with_file(path.join("editor.exe"), b"MZ".to_vec())
                    .with_file(path.join(file), vec![0]),
            );
            let mut app = target_app("suite", "AcmeSuite", "X:/Portable/AcmeSuite");
            app.source = AppSource::Orphaned;
            app.is_orphaned = true;
            let remover = Arc::new(RecordingRemover::default());
            let deps = hermetic_deps(
                root,
                fs,
                Arc::new(UnexpectedLauncher),
                remover.clone(),
                Arc::new(RecordingWriter::default()),
                None,
            );
            let (queue, _) =
                ForceQueue::new(vec![app.clone()], vec![app], hermetic_options(false), deps);
            let result = queue.run();
            let calls = remover.calls.lock().unwrap();
            assert!(calls.is_empty(), "{} {:?}", file, result);
        }
    }

    struct CurrentApps(Vec<AppEntry>);
    impl crate::ports::AppProvider for CurrentApps {
        fn name(&self) -> &'static str {
            "test"
        }
        fn discover(&self) -> Result<Vec<AppEntry>, crate::error::ProviderError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn reviewed_force_needs_unchanged_files_and_fresh_ownership() {
        let path = Path::new("X:/Portable/AcmeSuite");
        let target = target_app("suite", "AcmeSuite", "X:/Portable/AcmeSuite");
        let files = || InMemoryFileSystem::new().with_file(path.join("editor.exe"), b"MZ");
        let deps = |fs, remover| {
            hermetic_deps(
                Path::new("X:/RBU"),
                Arc::new(fs),
                Arc::new(UnexpectedLauncher),
                remover,
                Arc::new(RecordingWriter::default()),
                None,
            )
        };
        let inventory = vec![target.clone()];
        let trees = review_force(
            &target,
            &inventory,
            &files(),
            &deps(files(), Arc::new(RecordingRemover::default())).paths,
            &BTreeSet::new(),
        )
        .unwrap();
        let mut reinstalled = target.clone();
        reinstalled.version = Some("2".into());
        let mut shared = inventory.clone();
        shared.push(target_app("other", "Viewer", "X:/Portable/AcmeSuite"));
        for (fs, apps, allowed) in [
            (
                files().with_file(path.join("later.bin"), b"1"),
                inventory.clone(),
                false,
            ),
            (
                files()
                    .with_file(path.join("Editor/a.exe"), b"1")
                    .with_file(path.join("Viewer/b.exe"), b"2"),
                inventory.clone(),
                false,
            ),
            (files(), shared, false),
            (files(), vec![reinstalled], false),
            (files(), vec![], false),
            (files(), inventory.clone(), true),
        ] {
            let discovery = Arc::new(DiscoveryEngine::new(
                vec![Box::new(CurrentApps(apps))],
                None,
                None,
                Default::default(),
            ));
            let remover = Arc::new(RecordingRemover::default());
            let (queue, _) = ForceQueue::new(
                inventory.clone(),
                inventory.clone(),
                hermetic_options(false),
                deps(fs, remover.clone()),
            );
            let result = queue
                .with_review(
                    discovery,
                    HashMap::from([(target.id.clone(), trees.clone())]),
                )
                .run();
            assert_eq!(
                remover.calls.lock().unwrap().len(),
                usize::from(allowed),
                "{result:?}"
            );
        }
    }
}
