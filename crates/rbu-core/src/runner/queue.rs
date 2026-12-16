//! Sequential and parallel uninstall queue with a structured event stream.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::command::{parse_command, quiet_override_tokens, CommandSpec};
use crate::model::{AppEntry, AppSource, InstallerType};
use crate::ports::{FileSystem, RestorePointService};
use crate::runner::events::{
    QueueControl, QueueEvent, QueueEvents, QueueItemStatus, QueueResult, QueueSummary,
};
use crate::runner::process::{
    AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, ProcessOutcome, RunnerError,
    Sleeper,
};

const POLL_INTERVAL: Duration = Duration::from_millis(250);
const CONSENT_POLL: Duration = Duration::from_millis(50);

/// Options controlling a bulk uninstall run.
#[derive(Debug, Clone)]
pub struct UninstallOptions {
    pub dry_run: bool,
    pub quiet: bool,
    pub create_restore_point: bool,
    pub parallel_non_msi: usize,
    pub timeout: Duration,
    pub max_retries: u32,
    pub retry_delay: Duration,
    pub auto_kill_locking_processes: bool,
    pub consent_timeout: Duration,
    /// Per-app extra silent arguments, keyed by stable app id. In quiet mode
    /// they are tokenized and appended to the resolved uninstaller; an empty or
    /// malformed entry is ignored so a stale override never fails a run.
    pub quiet_overrides: BTreeMap<String, String>,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            quiet: true,
            create_restore_point: true,
            parallel_non_msi: 1,
            timeout: Duration::from_secs(15 * 60),
            max_retries: 2,
            retry_delay: Duration::from_secs(2),
            auto_kill_locking_processes: false,
            consent_timeout: Duration::from_secs(60),
            quiet_overrides: BTreeMap::new(),
        }
    }
}

/// Services the queue needs from the platform.
pub struct RunnerDeps {
    pub launcher: Arc<dyn ProcessLauncher>,
    pub restore_points: Arc<dyn RestorePointService>,
    pub process_control: Arc<dyn ProcessControl>,
    pub appx_remover: Arc<dyn AppxRemover>,
    pub fs: Arc<dyn FileSystem>,
    pub sleeper: Arc<dyn Sleeper>,
    /// Whether the current RBU process is elevated.
    pub elevated: bool,
}

/// Bulk uninstall state machine.
pub struct UninstallQueue {
    apps: Vec<AppEntry>,
    options: UninstallOptions,
    deps: RunnerDeps,
    control_rx: Receiver<QueueControl>,
    event_tx: Sender<QueueEvent>,
}

impl UninstallQueue {
    /// Create a queue and the channels used by a CLI or GUI.
    pub fn new(
        apps: Vec<AppEntry>,
        options: UninstallOptions,
        deps: RunnerDeps,
    ) -> (Self, QueueEvents) {
        let (event_tx, events) = mpsc::channel();
        let (control_tx, control_rx) = mpsc::channel();
        (
            Self {
                apps,
                options,
                deps,
                control_rx,
                event_tx,
            },
            QueueEvents {
                events,
                control: control_tx,
            },
        )
    }

    /// Run the queue to completion and return the final summary.
    pub fn run(self) -> QueueSummary {
        let Self {
            apps,
            options,
            deps,
            control_rx,
            event_tx,
        } = self;

        let shared = Arc::new(Shared {
            events: Mutex::new(event_tx),
            controls: Mutex::new(control_rx),
            abort: AtomicBool::new(false),
            skip_current: AtomicBool::new(false),
            skipped: Mutex::new(HashSet::new()),
            consents: Mutex::new(HashSet::new()),
            results: Mutex::new((0..apps.len()).map(|_| None).collect()),
            options: options.clone(),
            deps,
        });

        shared.emit(QueueEvent::Started {
            total: apps.len(),
            dry_run: options.dry_run,
        });

        if options.dry_run {
            for (index, app) in apps.iter().enumerate() {
                let result = dry_run_result(app, &shared);
                shared.store_result(index, result.clone());
                shared.emit(QueueEvent::AppFinished { result });
            }
            return shared.finish(&apps, false);
        }

        let executable = apps.iter().any(has_executable_work);
        if options.create_restore_point && executable {
            shared.emit(QueueEvent::RestorePointCreating);
            let description = format!("rbu: uninstall {} application(s)", apps.len());
            match shared.deps.restore_points.create(&description) {
                Ok(()) => shared.emit(QueueEvent::RestorePointCreated),
                Err(error) => {
                    shared.emit(QueueEvent::RestorePointFailed {
                        message: error.to_string(),
                    });
                    return shared.finish(&apps, true);
                }
            }
        }

        if options.parallel_non_msi <= 1 {
            for (index, app) in apps.iter().enumerate() {
                if shared.aborted() {
                    break;
                }
                run_one(&shared, index, app);
            }
        } else {
            run_parallel(&shared, &apps);
        }

        let aborted = shared.aborted();
        shared.finish(&apps, aborted)
    }
}

/// Launcher protocol handlers need a shell handoff RBU does not perform yet.
///
/// The decision is based on the command actually selected, not on the source:
/// a game entry that dedupe merged with a real Uninstall entry still runs its
/// concrete uninstaller.
fn unsupported_launcher_protocol(app: &AppEntry) -> Option<&'static str> {
    let command = app.uninstaller_command()?;
    if !crate::util::is_launcher_protocol(command) {
        return None;
    }
    if command.trim().to_ascii_lowercase().starts_with("steam://") {
        Some("Steam protocol uninstalls are not supported yet")
    } else {
        Some("launcher protocol uninstalls are not supported yet")
    }
}

fn has_executable_work(app: &AppEntry) -> bool {
    if app.source == AppSource::AppX || app.installer_type == InstallerType::AppX {
        return true;
    }
    app.uninstall_string
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || app
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
}

fn run_parallel(shared: &Arc<Shared>, apps: &[AppEntry]) {
    let mut msi = Vec::new();
    let mut others = VecDeque::new();
    for (index, app) in apps.iter().enumerate() {
        if app.installer_type == InstallerType::Msi {
            msi.push(index);
        } else {
            others.push_back(index);
        }
    }

    let workers = shared.options.parallel_non_msi.max(1);
    let queue = Arc::new(Mutex::new(others));

    thread::scope(|scope| {
        if !msi.is_empty() {
            let shared = Arc::clone(shared);
            scope.spawn(move || {
                for index in msi {
                    if shared.aborted() {
                        break;
                    }
                    run_one(&shared, index, &apps[index]);
                }
            });
        }

        for _ in 0..workers {
            let shared = Arc::clone(shared);
            let queue = Arc::clone(&queue);
            scope.spawn(move || loop {
                if shared.aborted() {
                    break;
                }
                let index = lock(&queue).pop_front();
                let Some(index) = index else {
                    break;
                };
                run_one(&shared, index, &apps[index]);
            });
        }
    });
}

fn run_one(shared: &Arc<Shared>, index: usize, app: &AppEntry) {
    shared.poll_controls();

    if shared.aborted() {
        return;
    }
    // Consume the one-shot flag even when the app is already skipped by id.
    let skip_current = shared.take_skip_current();
    if skip_current || shared.is_skipped(&app.id) {
        let result = result_for(app, QueueItemStatus::Skipped, 0, Some("skipped".into()));
        finish_result(shared, index, result);
        return;
    }

    if let Some(reason) = unsupported_launcher_protocol(app) {
        let result = result_for(app, QueueItemStatus::Skipped, 0, Some(reason.into()));
        finish_result(shared, index, result);
        return;
    }

    if app.source == AppSource::AppX || app.installer_type == InstallerType::AppX {
        run_appx(shared, index, app);
        return;
    }

    let (command, interactive) = match command_for(app, shared) {
        Ok(value) => value,
        Err(message) => {
            let result = result_for(app, QueueItemStatus::Skipped, 0, Some(message));
            finish_result(shared, index, result);
            return;
        }
    };

    if let Err(reason) = shared.acquire_locks(app) {
        let status = if shared.aborted() {
            QueueItemStatus::Cancelled
        } else {
            QueueItemStatus::Skipped
        };
        let result = result_for(app, status, 0, Some(reason));
        finish_result(shared, index, result);
        return;
    }

    let max_attempts = if interactive {
        1
    } else {
        shared.options.max_retries + 1
    };
    let mut attempt = 0u32;
    let mut last_code = None;

    loop {
        if shared.aborted() {
            let result = result_for(
                app,
                QueueItemStatus::Cancelled,
                attempt,
                Some("queue aborted".into()),
            );
            finish_result(shared, index, result);
            return;
        }
        if shared.take_skip_current() || shared.is_skipped(&app.id) {
            let result = result_for(
                app,
                QueueItemStatus::Skipped,
                attempt,
                Some("skipped".into()),
            );
            finish_result(shared, index, result);
            return;
        }

        attempt += 1;
        shared.emit(QueueEvent::AppStarted {
            app_id: app.id.clone(),
            display_name: app.display_name.clone(),
            attempt,
            command: command.command_line(),
        });

        match run_process(shared, &command) {
            Ok(RunOutcome::Exited(code)) => {
                last_code = Some(code);
                match classify_exit(code) {
                    ExitKind::Success => {
                        let result = result_for(app, QueueItemStatus::Succeeded, attempt, None)
                            .with_exit(code);
                        finish_result(shared, index, result);
                        return;
                    }
                    ExitKind::Reboot => {
                        let result = result_for(
                            app,
                            QueueItemStatus::RebootRequired,
                            attempt,
                            Some("reboot required".into()),
                        )
                        .with_exit(code);
                        finish_result(shared, index, result);
                        return;
                    }
                    ExitKind::Cancelled => {
                        let result = result_for(
                            app,
                            QueueItemStatus::Cancelled,
                            attempt,
                            Some("uninstall cancelled by user or installer".into()),
                        )
                        .with_exit(code);
                        finish_result(shared, index, result);
                        return;
                    }
                    ExitKind::Retryable
                        if code == 1603
                            && app.installer_type == InstallerType::Msi
                            && !interactive
                            && !shared.deps.elevated =>
                    {
                        let result = result_for(
                            app,
                            QueueItemStatus::Failed,
                            attempt,
                            Some(
                                "Exit 1603: Windows Installer cannot elevate in /qn quiet mode — restart RBU as admin or disable Quiet mode"
                                    .into(),
                            ),
                        )
                        .with_exit(code);
                        finish_result(shared, index, result);
                        return;
                    }
                    ExitKind::Retryable
                        if code == 1618 && app.installer_type == InstallerType::Msi =>
                    {
                        if attempt > shared.options.max_retries {
                            let result = result_for(
                                app,
                                QueueItemStatus::Failed,
                                attempt,
                                Some("Windows Installer remained busy".into()),
                            )
                            .with_exit(code);
                            finish_result(shared, index, result);
                            return;
                        }
                        match wait_before_retry(shared, app, attempt, Some(code), "installer busy")
                        {
                            RetryWaitOutcome::Elapsed => {}
                            RetryWaitOutcome::Skipped => {
                                let result = result_for(
                                    app,
                                    QueueItemStatus::Skipped,
                                    attempt,
                                    Some("skipped".into()),
                                );
                                finish_result(shared, index, result);
                                return;
                            }
                            RetryWaitOutcome::Aborted => {
                                let result = result_for(
                                    app,
                                    QueueItemStatus::Cancelled,
                                    attempt,
                                    Some("queue aborted".into()),
                                );
                                finish_result(shared, index, result);
                                return;
                            }
                        }
                    }
                    ExitKind::Retryable => {
                        let message = format!("uninstaller exited with code {code}");
                        if attempt >= max_attempts {
                            let result =
                                result_for(app, QueueItemStatus::Failed, attempt, Some(message))
                                    .with_exit(code);
                            finish_result(shared, index, result);
                            return;
                        }
                        match wait_before_retry(
                            shared,
                            app,
                            attempt,
                            Some(code),
                            "uninstall failed",
                        ) {
                            RetryWaitOutcome::Elapsed => {}
                            RetryWaitOutcome::Skipped => {
                                let result = result_for(
                                    app,
                                    QueueItemStatus::Skipped,
                                    attempt,
                                    Some("skipped".into()),
                                );
                                finish_result(shared, index, result);
                                return;
                            }
                            RetryWaitOutcome::Aborted => {
                                let result = result_for(
                                    app,
                                    QueueItemStatus::Cancelled,
                                    attempt,
                                    Some("queue aborted".into()),
                                );
                                finish_result(shared, index, result);
                                return;
                            }
                        }
                    }
                }
            }
            Ok(RunOutcome::TimedOut) => {
                if attempt >= max_attempts {
                    let result = result_for(
                        app,
                        QueueItemStatus::TimedOut,
                        attempt,
                        Some("uninstall timed out".into()),
                    );
                    finish_result(shared, index, result);
                    return;
                }
                match wait_before_retry(shared, app, attempt, None, "uninstall timed out") {
                    RetryWaitOutcome::Elapsed => {}
                    RetryWaitOutcome::Skipped => {
                        let result = result_for(
                            app,
                            QueueItemStatus::Skipped,
                            attempt,
                            Some("skipped".into()),
                        );
                        finish_result(shared, index, result);
                        return;
                    }
                    RetryWaitOutcome::Aborted => {
                        let result = result_for(
                            app,
                            QueueItemStatus::Cancelled,
                            attempt,
                            Some("queue aborted".into()),
                        );
                        finish_result(shared, index, result);
                        return;
                    }
                }
            }
            Ok(RunOutcome::Skipped) => {
                let result = result_for(
                    app,
                    QueueItemStatus::Skipped,
                    attempt,
                    Some("skipped".into()),
                );
                finish_result(shared, index, result);
                return;
            }
            Ok(RunOutcome::Aborted) => {
                let result = result_for(
                    app,
                    QueueItemStatus::Cancelled,
                    attempt,
                    Some("queue aborted".into()),
                );
                finish_result(shared, index, result);
                return;
            }
            Err(error) => {
                let result = result_for(
                    app,
                    QueueItemStatus::Failed,
                    attempt,
                    Some(error.to_string()),
                );
                // A launch that never produced a process has no exit code; only
                // report the last observed code when the installer actually ran.
                let result = match last_code {
                    Some(code) => result.with_exit(code),
                    None => result,
                };
                finish_result(shared, index, result);
                return;
            }
        }
    }
}

fn run_appx(shared: &Arc<Shared>, index: usize, app: &AppEntry) {
    let Some(full_name) = app.id.strip_prefix("appx:") else {
        let result = result_for(
            app,
            QueueItemStatus::Skipped,
            0,
            Some("missing AppX package full name".into()),
        );
        finish_result(shared, index, result);
        return;
    };
    shared.emit(QueueEvent::AppStarted {
        app_id: app.id.clone(),
        display_name: app.display_name.clone(),
        attempt: 1,
        command: format!("RemovePackageAsync({full_name})"),
    });
    match shared.deps.appx_remover.remove(full_name) {
        Ok(()) => {
            let result = result_for(app, QueueItemStatus::Succeeded, 1, None);
            finish_result(shared, index, result);
        }
        Err(error) => {
            let result = result_for(
                app,
                QueueItemStatus::Failed,
                1,
                Some(format!("AppX removal failed: {error}")),
            );
            finish_result(shared, index, result);
        }
    }
}

fn command_for(app: &AppEntry, shared: &Shared) -> Result<(CommandSpec, bool), String> {
    let (raw, interactive) = if shared.options.quiet {
        if let Some(quiet) = app
            .quiet_uninstall_string
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            (quiet, false)
        } else if let Some(normal) = app
            .uninstall_string
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            (normal, true)
        } else {
            return Err("no uninstall command".into());
        }
    } else if let Some(normal) = app
        .uninstall_string
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        (normal, true)
    } else {
        return Err("no uninstall command".into());
    };

    let parsed = parse_command(raw, shared.deps.fs.as_ref());
    if parsed.program.as_os_str().is_empty() {
        return Err("uninstall command has no executable".into());
    }
    if !parsed.program_exists
        && parsed.program.components().count() > 1
        && !parsed.program.as_os_str().to_string_lossy().contains('%')
    {
        return Err(format!(
            "uninstaller not found: {}",
            parsed.program.display()
        ));
    }

    let working_directory = app
        .install_location
        .as_ref()
        .filter(|path| shared.deps.fs.is_dir(path))
        .cloned();
    let mut spec = CommandSpec::from_parsed(&parsed);
    spec.working_directory = working_directory;
    // Quiet overrides only make sense for a silent run: the user is supplying
    // the silent switches the installer could not be classified for. They go
    // straight into argv, never through a shell, and they turn the interactive
    // fallback into a silent invocation.
    let mut overridden = false;
    if shared.options.quiet {
        if let Some(tokens) = shared
            .options
            .quiet_overrides
            .get(&app.id)
            .and_then(|extra| quiet_override_tokens(extra).ok())
        {
            if !tokens.is_empty() {
                spec.push_arguments(tokens);
                overridden = true;
            }
        }
    }
    Ok((spec, interactive && !overridden))
}

/// Outcome of one launched process, distinguishing control-driven stops from
/// a real exit so no exit code is ever fabricated for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunOutcome {
    Exited(i32),
    TimedOut,
    Skipped,
    Aborted,
}

fn run_process(shared: &Shared, command: &CommandSpec) -> Result<RunOutcome, RunnerError> {
    let mut process = shared.deps.launcher.launch(command)?;
    let started = Instant::now();

    loop {
        shared.poll_controls();
        if shared.aborted() {
            let _ = process.terminate();
            return Ok(RunOutcome::Aborted);
        }
        if shared.take_skip_current() {
            let _ = process.terminate();
            return Ok(RunOutcome::Skipped);
        }

        let elapsed = started.elapsed();
        if elapsed >= shared.options.timeout {
            let _ = process.terminate();
            return Ok(RunOutcome::TimedOut);
        }
        let slice = POLL_INTERVAL.min(shared.options.timeout - elapsed);
        match process.wait(slice) {
            Ok(ProcessOutcome::Exited(code)) => return Ok(RunOutcome::Exited(code)),
            Ok(ProcessOutcome::TimedOut) => continue,
            Err(error) => {
                let _ = process.terminate();
                return Err(error);
            }
        }
    }
}

/// Why a retry wait ended: the delay elapsed, or a control stopped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetryWaitOutcome {
    Elapsed,
    Skipped,
    Aborted,
}

fn wait_before_retry(
    shared: &Shared,
    app: &AppEntry,
    attempt: u32,
    exit_code: Option<i32>,
    reason: &str,
) -> RetryWaitOutcome {
    let factor = 1u32 << attempt.saturating_sub(1).min(5);
    let delay = shared.options.retry_delay.saturating_mul(factor);
    shared.emit(QueueEvent::AppRetrying {
        app_id: app.id.clone(),
        attempt: attempt + 1,
        exit_code,
        delay_ms: delay.as_millis().min(u128::from(u32::MAX)) as u64,
        reason: reason.to_string(),
    });

    let deadline = Instant::now() + delay;
    while Instant::now() < deadline {
        shared.poll_controls();
        if shared.aborted() {
            return RetryWaitOutcome::Aborted;
        }
        if shared.take_skip_current() || shared.is_skipped(&app.id) {
            return RetryWaitOutcome::Skipped;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        shared
            .deps
            .sleeper
            .sleep(remaining.min(Duration::from_millis(100)));
    }
    shared.poll_controls();
    if shared.aborted() {
        return RetryWaitOutcome::Aborted;
    }
    if shared.take_skip_current() || shared.is_skipped(&app.id) {
        return RetryWaitOutcome::Skipped;
    }
    RetryWaitOutcome::Elapsed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExitKind {
    Success,
    Reboot,
    Cancelled,
    Retryable,
}

fn classify_exit(code: i32) -> ExitKind {
    match code {
        0 => ExitKind::Success,
        3010 | 1641 => ExitKind::Reboot,
        1602 | 1223 => ExitKind::Cancelled,
        _ => ExitKind::Retryable,
    }
}

fn dry_run_result(app: &AppEntry, shared: &Shared) -> QueueResult {
    if let Some(reason) = unsupported_launcher_protocol(app) {
        return result_for(app, QueueItemStatus::DryRun, 0, Some(reason.into()));
    }
    if app.source == AppSource::AppX || app.installer_type == InstallerType::AppX {
        return result_for(
            app,
            QueueItemStatus::DryRun,
            0,
            Some(format!(
                "RemovePackageAsync({})",
                app.id.trim_start_matches("appx:")
            )),
        );
    }
    match command_for(app, shared) {
        Ok((command, _)) => result_for(
            app,
            QueueItemStatus::DryRun,
            0,
            Some(command.command_line()),
        ),
        Err(message) => result_for(app, QueueItemStatus::DryRun, 0, Some(message)),
    }
}

fn result_for(
    app: &AppEntry,
    status: QueueItemStatus,
    attempts: u32,
    message: Option<String>,
) -> QueueResult {
    QueueResult {
        app_id: app.id.clone(),
        display_name: app.display_name.clone(),
        installer_type: app.installer_type,
        status,
        exit_code: None,
        attempts,
        message,
    }
}

fn finish_result(shared: &Shared, index: usize, result: QueueResult) {
    shared.emit(QueueEvent::AppFinished {
        result: result.clone(),
    });
    shared.store_result(index, result);
}

trait WithExit {
    fn with_exit(self, code: i32) -> Self;
}

impl WithExit for QueueResult {
    fn with_exit(mut self, code: i32) -> Self {
        self.exit_code = Some(code);
        self
    }
}

struct Shared {
    events: Mutex<Sender<QueueEvent>>,
    controls: Mutex<Receiver<QueueControl>>,
    abort: AtomicBool,
    skip_current: AtomicBool,
    skipped: Mutex<HashSet<String>>,
    consents: Mutex<HashSet<String>>,
    results: Mutex<Vec<Option<QueueResult>>>,
    options: UninstallOptions,
    deps: RunnerDeps,
}

impl Shared {
    fn emit(&self, event: QueueEvent) {
        let sender = lock(&self.events);
        let _ = sender.send(event);
    }

    fn aborted(&self) -> bool {
        self.abort.load(Ordering::SeqCst)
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
                Ok(QueueControl::Abort) => {
                    self.abort.store(true, Ordering::SeqCst);
                }
                Ok(QueueControl::SkipCurrent) => {
                    self.skip_current.store(true, Ordering::SeqCst);
                }
                Ok(QueueControl::SkipApp { app_id }) => {
                    lock(&self.skipped).insert(app_id);
                }
                Ok(QueueControl::AllowKill { app_id }) => {
                    lock(&self.consents).insert(app_id);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
    }

    /// Take the locks the uninstall needs. On failure the reason is returned
    /// instead of being emitted as an extra event: `run_one` is the single owner
    /// of the terminal `AppFinished` event, so the wizard never counts one app
    /// twice.
    fn acquire_locks(&self, app: &AppEntry) -> Result<(), String> {
        let Some(location) = app.install_location.as_ref() else {
            return Ok(());
        };
        let processes = self
            .deps
            .process_control
            .find_locking(location)
            .map_err(|error| format!("could not inspect locking processes: {error}"))?;
        if processes.is_empty() {
            return Ok(());
        }

        let kill = if self.options.auto_kill_locking_processes {
            true
        } else {
            self.emit(QueueEvent::AppAwaitingKillConsent {
                app_id: app.id.clone(),
                display_name: app.display_name.clone(),
                processes: processes.clone(),
                timeout_ms: self
                    .options
                    .consent_timeout
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64,
            });
            match self.wait_for_consent(app, &processes) {
                Consent::Allowed => true,
                Consent::Skipped | Consent::TimedOut | Consent::Aborted => {
                    return Err("locking processes were not released".into());
                }
            }
        };

        if kill {
            self.emit(QueueEvent::AppKillingProcesses {
                app_id: app.id.clone(),
                processes: processes.clone(),
            });
            for process in processes {
                if let Err(error) = self.deps.process_control.terminate(process.pid) {
                    return Err(format!(
                        "could not terminate {} ({}): {error}",
                        process.name, process.pid
                    ));
                }
            }
        }
        Ok(())
    }

    fn wait_for_consent(&self, app: &AppEntry, _processes: &[LockingProcess]) -> Consent {
        let started = Instant::now();
        loop {
            self.poll_controls();
            if self.aborted() {
                return Consent::Aborted;
            }
            let skip_current = self.take_skip_current();
            if skip_current || self.is_skipped(&app.id) {
                return Consent::Skipped;
            }
            if lock(&self.consents).remove(&app.id) {
                return Consent::Allowed;
            }
            if started.elapsed() >= self.options.consent_timeout {
                return Consent::TimedOut;
            }
            self.deps.sleeper.sleep(CONSENT_POLL);
        }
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

enum Consent {
    Allowed,
    Skipped,
    TimedOut,
    Aborted,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
