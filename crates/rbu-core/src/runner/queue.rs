//! Sequential and parallel uninstall queue with a structured event stream.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::command::{
    normalize_msiexec_uninstall_switch, quiet_override_tokens, validate_uninstall_command,
    CommandArgument, CommandSpec,
};
use crate::hooks::{run_hook_cancellable, validate_hook, HookConfig, HookPhase};
use crate::model::{AppEntry, AppSource, InstallerType};
use crate::ports::{FileSystem, RegistryReader, RestorePointService};
use crate::quirks::{self, ExitDisposition};
use crate::runner::events::{
    QueueControl, QueueEvent, QueueEvents, QueueItemStatus, QueueResult, QueueSummary,
};
use crate::runner::process::{
    AppxRemover, CancelSignal, CancellationToken, ProcessControl, ProcessLauncher, ProcessOutcome,
    RunnerError, Sleeper,
};
use crate::util::normalize_path_key;

const POLL_INTERVAL: Duration = Duration::from_millis(250);
const CONSENT_POLL: Duration = Duration::from_millis(50);
const MAX_MANUAL_RETRIES: u32 = 3;

/// Only switches understood by this installer count towards queue ordering.
fn is_silent_argument(kind: InstallerType, argument: &str) -> bool {
    let arg = argument.trim_matches('"');
    match kind {
        InstallerType::Nsis => arg == "/S",
        InstallerType::InnoSetup => ["/silent", "/verysilent"]
            .iter()
            .any(|s| arg.eq_ignore_ascii_case(s)),
        InstallerType::Squirrel => arg == "-s" || arg == "--silent",
        InstallerType::Burn => ["/quiet", "-quiet", "/q", "-q"]
            .iter()
            .any(|s| arg.eq_ignore_ascii_case(s)),
        InstallerType::Winget => matches!(arg, "--silent" | "-h"),
        InstallerType::Chocolatey => matches!(arg, "--yes" | "-y"),
        InstallerType::Msi => ["/qn", "/quiet"]
            .iter()
            .any(|s| arg.eq_ignore_ascii_case(s)),
        _ => false,
    }
}

fn uses_msi_lane(app: &AppEntry) -> bool {
    quirks::infer_installer_type(app) == InstallerType::Msi
}

/// Stable launch orders for a queue, with interactive work first.
///
/// The returned values are indices into `apps`. Interactive apps run before
/// silent, MSI, and launcher-protocol apps while preserving relative caller
/// order within each group.
pub fn plan_queue_orders(
    apps: &[AppEntry],
    options: &UninstallOptions,
    fs: &dyn FileSystem,
) -> Vec<usize> {
    fn is_loud(app: &AppEntry, options: &UninstallOptions, fs: &dyn FileSystem) -> bool {
        if uses_msi_lane(app)
            || app
                .uninstaller_command()
                .is_some_and(crate::util::is_launcher_protocol)
        {
            return false;
        }
        let kind = quirks::infer_installer_type(app);
        let Ok((spec, _)) = effective_command(app, options, fs) else {
            return true;
        };
        let has = |flag: &str| {
            spec.arguments
                .iter()
                .any(|arg| arg.as_str().eq_ignore_ascii_case(flag))
        };
        let silent = spec
            .arguments
            .iter()
            .any(|arg| is_silent_argument(kind, arg.as_str()))
            || (quirks::resolve_quirk(app).is_some_and(|rule| rule.id == "chromium")
                && has("--uninstall")
                && has("--force-uninstall"));
        !silent
    }

    let mut loud = Vec::new();
    let mut quiet = Vec::new();
    for (index, app) in apps.iter().enumerate() {
        if is_loud(app, options, fs) {
            loud.push(index);
        } else {
            quiet.push(index);
        }
    }
    loud.extend(quiet);
    loud
}

/// Options controlling a bulk uninstall run.
#[derive(Debug, Clone)]
pub struct UninstallOptions {
    pub dry_run: bool,
    pub quiet: bool,
    /// Reject interactive fallback when the caller requires a silent run.
    pub silent_only: bool,
    pub create_restore_point: bool,
    pub parallel_non_msi: usize,
    pub timeout: Duration,
    pub max_retries: u32,
    pub retry_delay: Duration,
    pub auto_kill_locking_processes: bool,
    pub consent_timeout: Duration,
    /// Optional pre/post hook commands; empty config disables both.
    pub hooks: HookConfig,
    /// Per-app extra silent arguments, keyed by stable app id. In quiet mode
    /// Empty overrides are ignored. Invalid arguments block the command.
    pub quiet_overrides: BTreeMap<String, String>,
}

impl Default for UninstallOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            quiet: true,
            silent_only: false,
            create_restore_point: true,
            parallel_non_msi: 1,
            timeout: Duration::from_secs(15 * 60),
            max_retries: 2,
            retry_delay: Duration::from_secs(2),
            auto_kill_locking_processes: false,
            consent_timeout: Duration::from_secs(60),
            hooks: HookConfig::default(),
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
    pub registry: Arc<dyn RegistryReader>,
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
            cancellation: CancellationToken::new(),
            skip_current: AtomicBool::new(false),
            skipped: Mutex::new(HashSet::new()),
            consents: Mutex::new(HashMap::new()),
            retry_requests: Mutex::new(Vec::new()),
            manual_retries: Mutex::new(HashMap::new()),
            retry_queued: Mutex::new(HashSet::new()),
            active_work: AtomicUsize::new(0),
            running_apps: Mutex::new(HashSet::new()),
            retrying_apps: Mutex::new(HashSet::new()),
            hook_ran: Mutex::new(HashSet::new()),
            terminate_requests: Mutex::new(HashSet::new()),
            active_processes: Mutex::new(HashSet::new()),
            active_tokens: Mutex::new(HashMap::new()),
            removed_uninstallers: Mutex::new(HashSet::new()),
            pending_finished: Mutex::new(HashMap::new()),
            results: Mutex::new((0..apps.len()).map(|_| None).collect()),
            options: options.clone(),
            deps,
        });

        shared.emit(QueueEvent::Started {
            total: apps.len(),
            dry_run: options.dry_run,
        });

        let order = plan_queue_orders(&apps, &options, shared.deps.fs.as_ref());

        if options.dry_run {
            for &index in &order {
                let app = &apps[index];
                let result = dry_run_result(app, &shared);
                shared.store_result(index, result.clone());
                shared.emit(QueueEvent::AppFinished { result });
            }
            return shared.finish(&apps, false);
        }

        if options.create_restore_point
            && apps.iter().any(|app| planned_action(app, &shared).is_ok())
        {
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
            run_sequential(&shared, &apps, &order);
        } else {
            run_parallel(&shared, &apps, &order);
        }
        drain_pending_retries(&shared, &apps);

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

fn run_parallel(shared: &Arc<Shared>, apps: &[AppEntry], order: &[usize]) {
    let mut msi = VecDeque::new();
    let mut others = VecDeque::new();
    for &index in order {
        let app = &apps[index];
        if uses_msi_lane(app) {
            msi.push_back(index);
        } else {
            others.push_back(index);
        }
    }

    let workers = shared.options.parallel_non_msi.max(1);
    let queue = Arc::new(Mutex::new(others));
    let msi_queue = Arc::new(Mutex::new(msi));
    let stop = Arc::new(AtomicBool::new(false));

    let take_next = |queue: &Mutex<VecDeque<usize>>, lane_msi: bool| -> Option<usize> {
        let mut guard = lock(queue);
        if let Some(index) = guard.pop_front() {
            // Mark work active before dropping the queue lock so the coordinator
            // can never observe both an empty queue and active_work == 0.
            shared.begin_work();
            return Some(index);
        }
        drop(guard);
        shared.take_retry_for_lane_and_begin(apps, Some(lane_msi))
    };

    thread::scope(|scope| {
        if !lock(&msi_queue).is_empty() {
            let shared = Arc::clone(shared);
            let msi_queue = Arc::clone(&msi_queue);
            let stop = Arc::clone(&stop);
            scope.spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    shared.poll_controls();
                    if shared.aborted() {
                        break;
                    }
                    if let Some(index) = take_next(&msi_queue, true) {
                        run_one(&shared, index, &apps[index]);
                        shared.end_work();
                        continue;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            });
        }

        for _ in 0..workers {
            let shared = Arc::clone(shared);
            let queue = Arc::clone(&queue);
            let stop = Arc::clone(&stop);
            scope.spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    shared.poll_controls();
                    if shared.aborted() {
                        break;
                    }
                    if let Some(index) = take_next(&queue, false) {
                        run_one(&shared, index, &apps[index]);
                        shared.end_work();
                        continue;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            });
        }

        // Workers stay alive until every lane, active job and retry request is
        // drained. This avoids the old drain race where the last worker exited
        // between a Retry send and its next control poll.
        loop {
            shared.poll_controls();
            if shared.aborted() {
                break;
            }
            if shared.active_work() == 0
                && lock(&queue).is_empty()
                && lock(&msi_queue).is_empty()
                && shared.retry_requests_empty()
            {
                shared.poll_controls();
                if shared.aborted() {
                    break;
                }
                if shared.active_work() == 0
                    && lock(&queue).is_empty()
                    && lock(&msi_queue).is_empty()
                    && shared.retry_requests_empty()
                {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(2));
        }
        stop.store(true, Ordering::SeqCst);
    });
}

fn run_sequential(shared: &Arc<Shared>, apps: &[AppEntry], order: &[usize]) {
    let mut initial: VecDeque<usize> = order.iter().copied().collect();
    loop {
        shared.poll_controls();
        if shared.aborted() {
            break;
        }
        if let Some(index) = initial
            .pop_front()
            .or_else(|| shared.take_retry_for_lane(apps, None))
        {
            run_one(shared, index, &apps[index]);
            continue;
        }
        break;
    }
}

fn drain_pending_retries(shared: &Arc<Shared>, apps: &[AppEntry]) {
    loop {
        shared.poll_controls();
        if shared.aborted() {
            break;
        }
        let Some(index) = shared.take_retry_for_lane(apps, None) else {
            // Close the gap between the last worker checking controls and the
            // final Finished event: a Retry sent during worker exit still runs.
            shared.poll_controls();
            if shared.aborted() {
                break;
            }
            let Some(index) = shared.take_retry_for_lane(apps, None) else {
                break;
            };
            shared.begin_work();
            run_one(shared, index, &apps[index]);
            shared.end_work();
            continue;
        };
        shared.begin_work();
        run_one(shared, index, &apps[index]);
        shared.end_work();
    }
}

fn run_one(shared: &Arc<Shared>, index: usize, app: &AppEntry) {
    shared.mark_running(&app.id);
    let token = shared.register_token(&app.id);
    run_one_inner(shared, index, app, &token);
    if shared.take_hook_ran(&app.id) {
        run_post_hook(shared, app, &token);
    }
    shared.unregister_token(&app.id);
    // Clear running state before emitting AppFinished so a receiver reacting to
    // AppFinished with a manual Retry never collides with this finished attempt,
    // and post-uninstall hooks have already completed.
    shared.unmark_running(&app.id);
    if let Some(result) = lock(&shared.pending_finished).remove(&app.id) {
        shared.emit(QueueEvent::AppFinished { result });
    }
}

fn run_pre_hook(shared: &Shared, app: &AppEntry, token: &CancellationToken) -> Result<(), String> {
    if shared.options.dry_run {
        return Ok(());
    }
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

fn run_post_hook(shared: &Shared, app: &AppEntry, token: &CancellationToken) {
    if shared.options.dry_run {
        return;
    }
    if shared.aborted() {
        return;
    }
    let Some(raw) = shared.options.hooks.command_for(HookPhase::Post) else {
        return;
    };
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
        Ok(outcome) => tracing::warn!(
            app_id = %app.id,
            message = outcome.message.as_deref().unwrap_or("post-uninstall hook failed"),
            "post-uninstall hook warning; uninstall result unchanged"
        ),
        Err(message) => tracing::warn!(
            app_id = %app.id,
            message = %message,
            "post-uninstall hook warning; uninstall result unchanged"
        ),
    }
}

fn pre_hook_failure_result(shared: &Shared, app: &AppEntry, message: String) -> QueueResult {
    if shared.aborted() {
        result_for(
            app,
            QueueItemStatus::Cancelled,
            0,
            Some("queue aborted".into()),
        )
    } else {
        result_for(app, QueueItemStatus::Failed, 0, Some(message))
    }
}

fn run_one_inner(shared: &Arc<Shared>, index: usize, app: &AppEntry, token: &CancellationToken) {
    shared.poll_controls();

    if shared.aborted() {
        return;
    }
    // A TerminateHung sent just as a previous attempt exited must never kill
    // the next manual retry of this app.
    shared.clear_terminate_request(&app.id);
    token.clear_terminate();
    // Consume the one-shot flag even when the app is already skipped by id.
    let skip_current = shared.take_skip_current();
    if skip_current || shared.is_skipped(&app.id) {
        let result = result_for(app, QueueItemStatus::Skipped, 0, Some("skipped".into()));
        finish_result(shared, index, result);
        return;
    }

    let (mut command, interactive) = match planned_action(app, shared) {
        Ok(PlannedAction::Native(command, interactive)) => (command, interactive),
        Ok(PlannedAction::Appx) => {
            if let Err(message) = run_pre_hook(shared, app, token) {
                let result = pre_hook_failure_result(shared, app, message);
                finish_result(shared, index, result);
                return;
            }
            run_appx(shared, index, app, token);
            return;
        }
        Err(message) => {
            finish_result(
                shared,
                index,
                result_for(app, QueueItemStatus::Skipped, 0, Some(message)),
            );
            return;
        }
    };
    let chromium = quirks::resolve_quirk(app).is_some_and(|rule| rule.id == "chromium");
    let chromium_force = chromium
        && command
            .arguments
            .iter()
            .any(|argument| argument.as_str().eq_ignore_ascii_case("--force-uninstall"));
    if chromium_force {
        command
            .arguments
            .retain(|argument| !argument.as_str().eq_ignore_ascii_case("--force-uninstall"));
    }
    let uninstaller_keys = shared.uninstaller_keys(&command.program);
    let quirk = quirks::resolve_quirk(app);
    // Only a path we can address at exit time counts as removal evidence. A
    // bare executable name resolved via PATH stays unknown rather than becoming
    // a false positive when the name is absent from RBU's working directory.
    let known_uninstaller = (command.program.is_absolute()
        || shared.deps.fs.exists(&command.program))
    .then(|| command.program.clone());

    let processes_absent = match shared.acquire_locks(app) {
        Ok(absent) => absent,
        Err(reason) => {
            let status = if shared.aborted() {
                QueueItemStatus::Cancelled
            } else {
                QueueItemStatus::Skipped
            };
            let result = result_for(app, status, 0, Some(reason));
            finish_result(shared, index, result);
            return;
        }
    };
    if chromium_force && processes_absent {
        command
            .arguments
            .push(CommandArgument::Quoted("--force-uninstall".into()));
    }

    if let Err(message) = run_pre_hook(shared, app, token) {
        let result = pre_hook_failure_result(shared, app, message);
        finish_result(shared, index, result);
        return;
    }

    let mut attempt = 0u32;
    let max_attempts = if interactive {
        1
    } else {
        shared.options.max_retries + 1
    };

    loop {
        shared.poll_controls();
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

        // The pre-hook or an earlier attempt may have changed the registration.
        if app.originals.is_some() && app.registry_key.is_some() {
            if let Err(message) =
                crate::providers::registry::verify_registration(app, shared.deps.registry.as_ref())
            {
                finish_result(
                    shared,
                    index,
                    result_for(app, QueueItemStatus::Unconfirmed, attempt, Some(message)),
                );
                return;
            }
        }
        attempt += 1;
        shared.emit(QueueEvent::AppStarted {
            app_id: app.id.clone(),
            display_name: app.display_name.clone(),
            attempt,
            command: command.command_line(),
        });

        match run_process(shared, app, &command, token) {
            Ok(RunOutcome::Exited(code)) => {
                let disposition = quirks::classify_exit(quirk, code);
                let failure = match disposition {
                    ExitDisposition::Success
                    | ExitDisposition::Reboot
                    | ExitDisposition::Cancelled => {
                        let status = match disposition {
                            ExitDisposition::Success => {
                                let grace = quirk
                                    .map(|rule| rule.process_behavior.async_detach_grace)
                                    .unwrap_or_default();
                                // An exact key disappearing after a successful process can confirm
                                // removal even when another product keeps a shared installer.
                                let evidence = if app.registry_key.is_some() {
                                    None
                                } else {
                                    known_uninstaller.as_deref()
                                };
                                let removed = if has_removal_signal(app, evidence) {
                                    wait_for_removal(shared, app, grace, evidence)
                                } else {
                                    true
                                };
                                if shared.aborted() {
                                    QueueItemStatus::Cancelled
                                } else if removed {
                                    QueueItemStatus::Succeeded
                                } else {
                                    QueueItemStatus::Unconfirmed
                                }
                            }
                            ExitDisposition::Reboot => QueueItemStatus::RebootRequired,
                            _ => QueueItemStatus::Cancelled,
                        };
                        let message = match status {
                            QueueItemStatus::Unconfirmed => Some("Process finished, but removal could not be confirmed. Cleanup deferred. Rescan Applications.".into()),
                            QueueItemStatus::RebootRequired => Some("reboot required".into()),
                            QueueItemStatus::Cancelled => {
                                Some("uninstall cancelled by user or installer".into())
                            }
                            _ => None,
                        };
                        if matches!(
                            status,
                            QueueItemStatus::Succeeded | QueueItemStatus::RebootRequired
                        ) {
                            shared.record_removed_uninstaller(&uninstaller_keys);
                        }
                        let result = result_for(app, status, attempt, message).with_exit(code);
                        finish_result(shared, index, result);
                        return;
                    }
                    ExitDisposition::VerifyAbsent => {
                        let grace = quirk
                            .map(|rule| rule.process_behavior.async_detach_grace)
                            .unwrap_or(Duration::ZERO);
                        let verified =
                            wait_for_removal(shared, app, grace, known_uninstaller.as_deref());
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
                        if verified {
                            shared.record_removed_uninstaller(&uninstaller_keys);
                            let result = result_for(
                                app,
                                QueueItemStatus::Succeeded,
                                attempt,
                                Some(format!(
                                    "Uninstaller exited with code {code}, but the app was removed"
                                )),
                            )
                            .with_exit(code);
                            finish_result(shared, index, result);
                            return;
                        }
                        quirks::failure_message(quirk, code)
                    }
                    ExitDisposition::Retryable => quirks::failure_message(quirk, code),
                };

                let msi = quirks::infer_installer_type(app) == InstallerType::Msi;
                if code == 1603 && msi && !interactive && !shared.deps.elevated {
                    let result = result_for(
                        app,
                        QueueItemStatus::Failed,
                        attempt,
                        Some(
                            "Exit 1603: Windows Installer cannot elevate in /qn quiet mode; restart RBU as admin or disable Quiet mode"
                                .into(),
                        ),
                    )
                    .with_exit(code);
                    finish_result(shared, index, result);
                    return;
                }
                if code == 1618 && msi {
                    let retry_allowed = attempt < max_attempts;
                    if !retry_allowed {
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
                    match wait_before_retry(shared, app, attempt, Some(code), "installer busy") {
                        RetryWaitOutcome::Elapsed => continue,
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

                let message = failure;
                let retry_allowed = attempt < max_attempts;
                if !retry_allowed {
                    let result = result_for(app, QueueItemStatus::Failed, attempt, Some(message))
                        .with_exit(code);
                    finish_result(shared, index, result);
                    return;
                }
                match wait_before_retry(shared, app, attempt, Some(code), "uninstall failed") {
                    RetryWaitOutcome::Elapsed => continue,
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
            Ok(RunOutcome::Terminated) => {
                let result = result_for(
                    app,
                    QueueItemStatus::Failed,
                    attempt,
                    Some("Terminated by user".into()),
                );
                finish_result(shared, index, result);
                return;
            }
            Ok(RunOutcome::TimedOut) => {
                let retry_allowed = attempt < max_attempts;
                if !retry_allowed {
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
                finish_result(shared, index, result);
                return;
            }
        }
    }
}

fn run_appx(shared: &Arc<Shared>, index: usize, app: &AppEntry, token: &CancellationToken) {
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
    shared.poll_controls();
    match token.signal() {
        CancelSignal::Aborted => {
            let result = result_for(
                app,
                QueueItemStatus::Cancelled,
                0,
                Some("queue aborted".into()),
            );
            finish_result(shared, index, result);
            return;
        }
        CancelSignal::Terminated => {
            let result = result_for(
                app,
                QueueItemStatus::Failed,
                0,
                Some("Terminated by user".into()),
            );
            finish_result(shared, index, result);
            return;
        }
        CancelSignal::None => {}
    }
    if shared.take_skip_current() || shared.is_skipped(&app.id) {
        let result = result_for(app, QueueItemStatus::Skipped, 0, Some("skipped".into()));
        finish_result(shared, index, result);
        return;
    }
    shared.emit(QueueEvent::AppStarted {
        app_id: app.id.clone(),
        display_name: app.display_name.clone(),
        attempt: 1,
        command: format!("RemovePackageAsync({full_name})"),
    });
    let remove = shared.deps.appx_remover.remove_with_cancel(
        full_name,
        shared.options.timeout,
        token,
        &|| shared.poll_controls(),
    );
    match remove {
        Ok(()) => {
            let result = result_for(app, QueueItemStatus::Succeeded, 1, None);
            finish_result(shared, index, result);
        }
        Err(RunnerError::Aborted) => {
            let result = result_for(
                app,
                QueueItemStatus::Cancelled,
                1,
                Some("queue aborted".into()),
            );
            finish_result(shared, index, result);
        }
        Err(RunnerError::Terminated) => {
            let result = result_for(
                app,
                QueueItemStatus::Failed,
                1,
                Some("Terminated by user".into()),
            );
            finish_result(shared, index, result);
        }
        Err(RunnerError::TimedOut) => {
            let result = result_for(
                app,
                QueueItemStatus::TimedOut,
                1,
                Some("AppX removal timed out".into()),
            );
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

enum PlannedAction {
    Appx,
    Native(CommandSpec, bool),
}

/// Resolve the same static blockers before either preview or execution.
fn planned_action(app: &AppEntry, shared: &Shared) -> Result<PlannedAction, String> {
    // The primary row owns both command strings and the registry key even
    // when deduplication changes the displayed provider to a game launcher.
    if shared.deps.elevated
        && app
            .registry_key
            .as_ref()
            .is_some_and(|key| key.hive == crate::RegistryHive::Hkcu)
    {
        return Err(super::HKCU_ELEVATED_REFUSAL.into());
    }
    if let Some(reason) = unsupported_launcher_protocol(app) {
        return Err(reason.into());
    }
    if app.source.requires_elevation() && !shared.deps.elevated {
        let label = match app.source {
            AppSource::WindowsFeature => "Windows feature removal",
            AppSource::WindowsUpdate => "Windows update removal",
            _ => "This uninstall",
        };
        return Err(format!(
            "{label} requires Administrator privileges: restart RBU as administrator"
        ));
    }
    if app.source == AppSource::AppX || app.installer_type == InstallerType::AppX {
        return Ok(PlannedAction::Appx);
    }
    let (command, interactive) =
        resolve_for_queue(app, &shared.options, shared.deps.fs.as_ref(), Some(shared))?;
    if interactive && shared.options.silent_only {
        return Err("no silent uninstall command".into());
    }
    Ok(PlannedAction::Native(command, interactive))
}

/// Resolve the same argv for user review and actual launch.
pub fn effective_command(
    app: &AppEntry,
    options: &UninstallOptions,
    fs: &dyn FileSystem,
) -> Result<(CommandSpec, bool), String> {
    resolve_for_queue(app, options, fs, None)
}

fn resolve_for_queue(
    app: &AppEntry,
    options: &UninstallOptions,
    fs: &dyn FileSystem,
    queue: Option<&Shared>,
) -> Result<(CommandSpec, bool), String> {
    let override_tokens = if options.quiet {
        options
            .quiet_overrides
            .get(&app.id)
            .map(|extra| quiet_override_tokens(extra))
            .transpose()?
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let (raw, interactive) = if options.quiet {
        let raw = quirks::quiet_command_base(app, fs, &override_tokens)
            .ok_or_else(|| "no uninstall command".to_string())?;
        let interactive = app
            .quiet_uninstall_string
            .as_deref()
            .is_none_or(|value| value.trim().is_empty());
        (raw, interactive)
    } else if let Some(normal) = app
        .uninstall_string
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        (normal, true)
    } else {
        return Err("no uninstall command".into());
    };

    let parsed = validate_uninstall_command(raw, fs)
        .map_err(|error| format!("unsafe uninstall command: {error}"))?;
    let mut parsed = if options.quiet {
        let mut normalized = normalize_msiexec_uninstall_switch(&parsed);
        if normalized.program != parsed.program {
            normalized.program_exists =
                fs.exists(&normalized.program) && !fs.is_dir(&normalized.program);
        }
        normalized
    } else {
        parsed
    };
    if !parsed.program_exists
        && parsed.program.components().count() > 1
        && !parsed.program.as_os_str().to_string_lossy().contains('%')
    {
        if queue.is_some_and(|shared| shared.uninstaller_was_removed(&parsed.program)) {
            return Err("Already removed by earlier uninstall in this queue".into());
        }
        return Err(format!(
            "uninstaller not found: {}",
            parsed.program.display()
        ));
    }

    let working_directory = app
        .install_location
        .as_ref()
        .and_then(|path| crate::safety::checked_local_path(fs, path).ok())
        .filter(|path| fs.is_dir(path));
    let overridden = !override_tokens.is_empty();
    if overridden {
        let trailing_nsis = parsed
            .arguments
            .iter()
            .rposition(|argument| argument.trim_start().starts_with("_?="))
            .map(|index| parsed.arguments.remove(index));
        parsed.arguments.extend(override_tokens);
        if let Some(raw) = trailing_nsis {
            parsed.arguments.push(raw);
        }
    }
    let msi = parsed
        .program
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("msiexec"));
    crate::command::validate_final_arguments(msi, &parsed.arguments)
        .map_err(|error| format!("unsafe uninstall command: {error}"))?;
    let mut spec = CommandSpec::from_parsed(&parsed);
    spec.working_directory = working_directory;
    Ok((spec, interactive && !overridden))
}

/// Outcome of one launched process, distinguishing control-driven stops from
/// a real exit so no exit code is ever fabricated for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunOutcome {
    Exited(i32),
    TimedOut,
    Terminated,
    Skipped,
    Aborted,
}

fn run_process(
    shared: &Shared,
    app: &AppEntry,
    command: &CommandSpec,
    token: &CancellationToken,
) -> Result<RunOutcome, RunnerError> {
    let app_id = app.id.as_str();
    let mut process = shared
        .deps
        .launcher
        .launch_uninstaller(command, app.registry_key.as_ref().map(|key| key.hive))?;
    shared.set_active_process(app_id);
    let started = Instant::now();

    loop {
        shared.poll_controls();
        match token.signal() {
            CancelSignal::Aborted => {
                let _ = process.terminate();
                shared.clear_active_process(app_id);
                return Ok(RunOutcome::Aborted);
            }
            CancelSignal::Terminated => {
                let _ = process.terminate();
                shared.clear_active_process(app_id);
                return Ok(RunOutcome::Terminated);
            }
            CancelSignal::None => {}
        }
        if shared.take_skip_current() || shared.is_skipped(app_id) {
            let _ = process.terminate();
            shared.clear_active_process(app_id);
            return Ok(RunOutcome::Skipped);
        }

        let elapsed = started.elapsed();
        if elapsed >= shared.options.timeout {
            let _ = process.terminate();
            shared.clear_active_process(app_id);
            return Ok(RunOutcome::TimedOut);
        }
        let slice = POLL_INTERVAL.min(shared.options.timeout - elapsed);
        match process.wait(slice) {
            Ok(ProcessOutcome::Exited(code)) => {
                // A control may have arrived while wait was blocked; Abort must
                // win over a just-finished process so every lane stops.
                shared.poll_controls();
                shared.clear_active_process(app_id);
                if shared.aborted() {
                    return Ok(RunOutcome::Aborted);
                }
                return Ok(RunOutcome::Exited(code));
            }
            Ok(ProcessOutcome::TimedOut) => continue,
            Err(error) => {
                let _ = process.terminate();
                shared.clear_active_process(app_id);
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

    shared.set_retrying(&app.id, true);
    let deadline = Instant::now() + delay;
    while Instant::now() < deadline {
        shared.poll_controls();
        if shared.aborted() {
            shared.set_retrying(&app.id, false);
            return RetryWaitOutcome::Aborted;
        }
        if shared.take_skip_current() || shared.is_skipped(&app.id) {
            shared.set_retrying(&app.id, false);
            return RetryWaitOutcome::Skipped;
        }
        if shared.take_retry_request(&app.id) {
            shared.set_retrying(&app.id, false);
            return RetryWaitOutcome::Elapsed;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        shared
            .deps
            .sleeper
            .sleep(remaining.min(Duration::from_millis(100)));
    }
    shared.poll_controls();
    shared.set_retrying(&app.id, false);
    if shared.aborted() {
        return RetryWaitOutcome::Aborted;
    }
    if shared.take_skip_current() || shared.is_skipped(&app.id) {
        return RetryWaitOutcome::Skipped;
    }
    let _ = shared.take_retry_request(&app.id);
    RetryWaitOutcome::Elapsed
}

const REMOVAL_POLL_INTERVAL: Duration = Duration::from_millis(250);

fn is_system_uninstaller(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let lower = name.to_ascii_lowercase();
            let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
            matches!(
                stem,
                "msiexec" | "dism" | "wusa" | "winget" | "choco" | "scoop"
            )
        })
}

fn has_removal_signal(app: &AppEntry, uninstaller: Option<&Path>) -> bool {
    app.registry_key.is_some()
        || uninstaller
            .is_some_and(|path| !path.as_os_str().is_empty() && !is_system_uninstaller(path))
}

/// Poll for verified removal during a quirk's async-detach grace window.
///
/// A zero grace is one immediate check. The sleeper is injected so grace loops
/// stay deterministic and instant in tests.
fn wait_for_removal(
    shared: &Shared,
    app: &AppEntry,
    grace: Duration,
    uninstaller: Option<&Path>,
) -> bool {
    let verified = || {
        removal_verified(
            app,
            shared.deps.registry.as_ref(),
            shared.deps.fs.as_ref(),
            uninstaller,
        )
    };
    if verified() {
        return true;
    }
    if grace.is_zero() || !has_removal_signal(app, uninstaller) {
        return false;
    }
    let step = REMOVAL_POLL_INTERVAL.min(grace);
    let mut remaining = grace;
    while remaining > Duration::ZERO {
        if shared.aborted() {
            return false;
        }
        let chunk = step.min(remaining);
        shared.deps.sleeper.sleep(chunk);
        remaining = remaining.saturating_sub(chunk);
        shared.poll_controls();
        if shared.aborted() {
            return false;
        }
        if verified() {
            return true;
        }
    }
    false
}

/// A non-zero exit still counts as removed only when at least one reliable
/// ownership signal was checked and every known signal is now absent.
fn removal_verified(
    app: &AppEntry,
    registry: &dyn RegistryReader,
    fs: &dyn FileSystem,
    uninstaller: Option<&Path>,
) -> bool {
    let mut checked = false;
    if let Some(key) = app.registry_key.as_ref() {
        checked = true;
        match registry.key_exists(key) {
            Ok(false) => {}
            Ok(true) | Err(_) => return false,
        }
    }
    if let Some(path) =
        uninstaller.filter(|path| !path.as_os_str().is_empty() && !is_system_uninstaller(path))
    {
        checked = true;
        if fs.may_exist(path) {
            return false;
        }
    }
    checked
}

fn dry_run_result(app: &AppEntry, shared: &Shared) -> QueueResult {
    let message = match planned_action(app, shared) {
        Ok(PlannedAction::Appx) => {
            format!("RemovePackageAsync({})", app.id.trim_start_matches("appx:"))
        }
        Ok(PlannedAction::Native(command, _)) => command.command_line(),
        Err(reason) => return result_for(app, QueueItemStatus::Skipped, 0, Some(reason)),
    };
    result_for(app, QueueItemStatus::DryRun, 0, Some(message))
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
        installer_type: quirks::infer_installer_type(app),
        status,
        exit_code: None,
        attempts,
        message,
    }
}

fn apply_skip_current(
    running: &HashSet<String>,
    skipped: &mut HashSet<String>,
    skip_current: &AtomicBool,
) {
    if running.len() == 1 {
        if let Some(app_id) = running.iter().next().cloned() {
            skipped.insert(app_id);
        }
    } else if running.is_empty() {
        skip_current.store(true, Ordering::SeqCst);
    }
    // When multiple workers are running in parallel, SkipCurrent is ambiguous;
    // callers must use QueueControl::SkipApp { app_id }.
}

fn post_hook_eligible(status: QueueItemStatus) -> bool {
    status == QueueItemStatus::Succeeded
}

fn finish_result(shared: &Shared, index: usize, result: QueueResult) {
    // Commit before emitting: run_one emits AppFinished once after any post-hook
    // finishes and after unmark_running clears the active marker.
    shared.store_result(index, result.clone());
    lock(&shared.retry_queued).remove(&index);
    shared.clear_active_process(&result.app_id);
    if post_hook_eligible(result.status) {
        // Post-uninstall hooks run once, only after confirmed removal. Every
        // other terminal outcome (skip, terminate, timeout, failure, cancel,
        // unconfirmed, reboot-required) leaves this unset.
        shared.mark_hook_ran(&result.app_id);
    }
    lock(&shared.pending_finished).insert(result.app_id.clone(), result);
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
    cancellation: CancellationToken,
    skip_current: AtomicBool,
    skipped: Mutex<HashSet<String>>,
    consents: Mutex<HashMap<(String, u64), bool>>,
    retry_requests: Mutex<Vec<String>>,
    manual_retries: Mutex<HashMap<String, u32>>,
    retry_queued: Mutex<HashSet<usize>>,
    active_work: AtomicUsize,
    running_apps: Mutex<HashSet<String>>,
    retrying_apps: Mutex<HashSet<String>>,
    hook_ran: Mutex<HashSet<String>>,
    terminate_requests: Mutex<HashSet<String>>,
    active_processes: Mutex<HashSet<String>>,
    active_tokens: Mutex<HashMap<String, CancellationToken>>,
    removed_uninstallers: Mutex<HashSet<String>>,
    pending_finished: Mutex<HashMap<String, QueueResult>>,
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
                Ok(QueueControl::Abort) => {
                    self.cancellation.abort();
                }
                Ok(QueueControl::SkipCurrent) => {
                    let running = lock(&self.running_apps).clone();
                    apply_skip_current(&running, &mut lock(&self.skipped), &self.skip_current);
                }
                Ok(QueueControl::SkipApp { app_id }) => {
                    lock(&self.skipped).insert(app_id);
                }
                Ok(QueueControl::AllowKill { app_id, request_id }) => {
                    lock(&self.consents)
                        .entry((app_id, request_id))
                        .or_insert(true);
                }
                Ok(QueueControl::DenyKill { app_id, request_id }) => {
                    lock(&self.consents).insert((app_id, request_id), false);
                }
                Ok(QueueControl::Retry { app_id }) => {
                    lock(&self.retry_requests).push(app_id);
                }
                Ok(QueueControl::TerminateHung { app_id }) => {
                    let active = lock(&self.active_tokens);
                    if let Some(token) = active.get(&app_id) {
                        token.request_terminate();
                    } else {
                        lock(&self.terminate_requests).insert(app_id);
                    }
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
    }

    fn take_retry_request(&self, app_id: &str) -> bool {
        let mut requests = lock(&self.retry_requests);
        let Some(position) = requests.iter().position(|id| id == app_id) else {
            return false;
        };
        requests.remove(position);
        true
    }

    fn retry_requests_empty(&self) -> bool {
        lock(&self.retry_requests).is_empty()
    }

    fn take_retry_for_lane_and_begin(
        &self,
        apps: &[AppEntry],
        lane_msi: Option<bool>,
    ) -> Option<usize> {
        let mut requests = lock(&self.retry_requests);
        let picked = self.take_retry_locked(&mut requests, apps, lane_msi)?;
        // Mark work active while still holding retry_requests so the coordinator
        // never observes both an empty retry list and active_work == 0.
        self.begin_work();
        Some(picked)
    }

    fn take_retry_for_lane(&self, apps: &[AppEntry], lane_msi: Option<bool>) -> Option<usize> {
        let mut requests = lock(&self.retry_requests);
        self.take_retry_locked(&mut requests, apps, lane_msi)
    }

    fn take_retry_locked(
        &self,
        requests: &mut Vec<String>,
        apps: &[AppEntry],
        lane_msi: Option<bool>,
    ) -> Option<usize> {
        if requests.is_empty() {
            return None;
        }
        let running = lock(&self.running_apps).clone();
        let retrying = lock(&self.retrying_apps).clone();
        let mut index = 0;
        while index < requests.len() {
            let app_id = requests[index].clone();
            let Some(app_index) = apps.iter().position(|app| app.id == app_id) else {
                requests.remove(index);
                continue;
            };
            let app = &apps[app_index];
            let is_msi = uses_msi_lane(app);
            if lane_msi.is_some_and(|want_msi| want_msi != is_msi) {
                index += 1;
                continue;
            }
            if running.contains(&app_id) || retrying.contains(&app_id) {
                index += 1;
                continue;
            }
            requests.remove(index);
            let failed = lock(&self.results)
                .get(app_index)
                .and_then(Option::as_ref)
                .is_some_and(|result| {
                    matches!(
                        result.status,
                        QueueItemStatus::Failed | QueueItemStatus::TimedOut
                    )
                });
            if !failed {
                continue;
            }
            let mut queued = lock(&self.retry_queued);
            if queued.contains(&app_index) {
                continue;
            }
            let mut retries = lock(&self.manual_retries);
            let count = retries.entry(app_id).or_insert(0);
            if *count >= MAX_MANUAL_RETRIES {
                continue;
            }
            *count += 1;
            queued.insert(app_index);
            return Some(app_index);
        }
        None
    }

    fn begin_work(&self) {
        self.active_work.fetch_add(1, Ordering::SeqCst);
    }

    fn end_work(&self) {
        self.active_work.fetch_sub(1, Ordering::SeqCst);
    }

    fn active_work(&self) -> usize {
        self.active_work.load(Ordering::SeqCst)
    }

    fn mark_running(&self, app_id: &str) {
        lock(&self.running_apps).insert(app_id.to_owned());
    }

    fn unmark_running(&self, app_id: &str) {
        lock(&self.running_apps).remove(app_id);
    }

    fn set_retrying(&self, app_id: &str, retrying: bool) {
        if retrying {
            lock(&self.retrying_apps).insert(app_id.to_owned());
        } else {
            lock(&self.retrying_apps).remove(app_id);
        }
    }

    fn mark_hook_ran(&self, app_id: &str) {
        lock(&self.hook_ran).insert(app_id.to_owned());
    }

    fn take_hook_ran(&self, app_id: &str) -> bool {
        lock(&self.hook_ran).remove(app_id)
    }

    fn clear_terminate_request(&self, app_id: &str) {
        lock(&self.terminate_requests).remove(app_id);
    }

    fn register_token(&self, app_id: &str) -> CancellationToken {
        let token = self.cancellation.fork();
        lock(&self.active_tokens).insert(app_id.to_owned(), token.clone());
        token
    }

    fn unregister_token(&self, app_id: &str) {
        lock(&self.active_tokens).remove(app_id);
        lock(&self.terminate_requests).remove(app_id);
    }

    fn set_active_process(&self, app_id: &str) {
        lock(&self.active_processes).insert(app_id.to_owned());
    }

    fn clear_active_process(&self, app_id: &str) {
        lock(&self.active_processes).remove(app_id);
        lock(&self.terminate_requests).remove(app_id);
        if let Some(token) = lock(&self.active_tokens).get(app_id) {
            token.clear_terminate();
        }
    }

    fn uninstaller_keys(&self, program: &Path) -> Vec<String> {
        let mut keys = vec![normalize_path_key(program)];
        let key = canonical_path_key(self.deps.fs.as_ref(), program);
        if !keys.contains(&key) {
            keys.push(key);
        }
        keys
    }

    fn record_removed_uninstaller(&self, keys: &[String]) {
        lock(&self.removed_uninstallers).extend(keys.iter().cloned());
    }

    fn uninstaller_was_removed(&self, program: &Path) -> bool {
        let removed = lock(&self.removed_uninstallers);
        removed.contains(&normalize_path_key(program))
            || removed.contains(&canonical_path_key(self.deps.fs.as_ref(), program))
    }

    /// Take the locks the uninstall needs. On failure the reason is returned
    /// instead of being emitted as an extra event: `run_one` is the single owner
    /// of the terminal `AppFinished` event, so the wizard never counts one app
    /// twice.
    fn acquire_locks(&self, app: &AppEntry) -> Result<bool, String> {
        let Some(location) = app
            .install_location
            .as_ref()
            .and_then(|p| crate::safety::checked_local_path(self.deps.fs.as_ref(), p).ok())
            .filter(|p| self.deps.fs.is_dir(p))
        else {
            return Ok(false);
        };
        let processes = self
            .deps
            .process_control
            .find_locking(&location)
            .map_err(|error| format!("could not inspect locking processes: {error}"))?;
        if processes.is_empty() {
            return Ok(true);
        }

        // Reject the whole set before prompting or killing any member.
        for process in &processes {
            process
                .check_termination()
                .map_err(|error| error.to_string())?;
        }
        let kill = if self.options.auto_kill_locking_processes {
            true
        } else {
            static REQUESTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let request_id = REQUESTS.fetch_add(1, Ordering::Relaxed);
            let requested_at = Instant::now();
            self.emit(QueueEvent::AppAwaitingKillConsent {
                request_id,
                requested_at,
                app_id: app.id.clone(),
                display_name: app.display_name.clone(),
                processes: processes.clone(),
                timeout_ms: self
                    .options
                    .consent_timeout
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64,
            });
            match self.wait_for_consent(app, request_id, requested_at) {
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
                if let Err(error) = self
                    .deps
                    .process_control
                    .terminate_locking(&location, &process)
                {
                    return Err(format!(
                        "could not terminate {} ({}): {error}",
                        process.name, process.pid
                    ));
                }
            }
        }
        let remaining = self
            .deps
            .process_control
            .find_locking(&location)
            .map_err(|error| format!("could not inspect locking processes: {error}"))?;
        if !remaining.is_empty() {
            return Err("locking processes were not released".into());
        }
        Ok(true)
    }

    fn wait_for_consent(&self, app: &AppEntry, request_id: u64, started: Instant) -> Consent {
        let key = (app.id.clone(), request_id);
        loop {
            self.poll_controls();
            if self.aborted() {
                return Consent::Aborted;
            }
            let skip_current = self.take_skip_current();
            if skip_current || self.is_skipped(&app.id) {
                return Consent::Skipped;
            }
            let decision = lock(&self.consents).remove(&key);
            if started.elapsed() >= self.options.consent_timeout {
                return Consent::TimedOut;
            }
            if let Some(allow) = decision {
                return if allow {
                    Consent::Allowed
                } else {
                    Consent::Skipped
                };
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
                    installer_type: quirks::infer_installer_type(app),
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

/// Canonicalize the longest existing ancestor so a deleted file keeps the
/// same key as before deletion, including across Windows 8.3 short paths.
fn canonical_path_key(fs: &dyn FileSystem, path: &Path) -> String {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut probe = path.to_path_buf();
    loop {
        if let Ok(canonical) = fs.canonicalize(&probe) {
            let mut full = canonical;
            for part in tail.iter().rev() {
                full.push(part);
            }
            return normalize_path_key(&full);
        }
        let Some(name) = probe.file_name().map(|name| name.to_os_string()) else {
            return normalize_path_key(path);
        };
        tail.push(name);
        if !probe.pop() {
            return normalize_path_key(path);
        }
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

#[cfg(test)]
mod tests {
    use super::{canonical_path_key, is_silent_argument, removal_verified, InstallerType};
    use crate::model::{AppEntry, AppSource};
    use crate::ports::{FileSystem, RegistryReader};
    use crate::test_support::{InMemoryFileSystem, MockRegistry};
    use crate::util::normalize_path_key;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ShortPathFs {
        deleted: AtomicBool,
    }

    impl FileSystem for ShortPathFs {
        fn read_dir(&self, _: &Path) -> std::io::Result<Vec<crate::ports::DirEntryInfo>> {
            Ok(Vec::new())
        }

        fn read_to_string(&self, _: &Path) -> std::io::Result<String> {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing"))
        }

        fn read_prefix(&self, _: &Path, _: usize) -> std::io::Result<Vec<u8>> {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing"))
        }

        fn exists(&self, path: &Path) -> bool {
            self.canonicalize(path).is_ok()
        }

        fn is_dir(&self, path: &Path) -> bool {
            self.canonicalize(path).is_ok() && path.extension().is_none()
        }

        fn file_size(&self, _: &Path) -> Option<u64> {
            None
        }

        fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
            let text = path.to_string_lossy();
            let Some(rest) = text.strip_prefix(r"C:\Users\RUNNER~1") else {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing"));
            };
            if self.deleted.load(Ordering::SeqCst) && rest.ends_with("shared-uninstaller.exe") {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "deleted"));
            }
            Ok(PathBuf::from(format!(r"C:\Users\runneradmin{rest}")))
        }
    }

    #[test]
    fn removed_uninstaller_key_matches_after_deletion_of_short_path() {
        let fs = ShortPathFs {
            deleted: AtomicBool::new(false),
        };
        let short =
            PathBuf::from(r"C:\Users\RUNNER~1\AppData\Local\Temp\.tmpX\shared-uninstaller.exe");
        let long =
            PathBuf::from(r"C:\Users\runneradmin\AppData\Local\Temp\.tmpX\shared-uninstaller.exe");
        let before = canonical_path_key(&fs, &short);
        assert_eq!(before, normalize_path_key(&long));
        assert_ne!(normalize_path_key(&short), before);
        fs.deleted.store(true, Ordering::SeqCst);
        assert_eq!(canonical_path_key(&fs, &short), before);
    }

    #[test]
    fn removal_verification_rejects_missing_evidence() {
        let app = AppEntry::new("unknown", "Unknown", AppSource::Registry);
        let registry = MockRegistry::new();
        let fs = InMemoryFileSystem::new();
        assert!(
            !removal_verified(
                &app,
                &registry as &dyn RegistryReader,
                &fs as &dyn FileSystem,
                None
            ),
            "neither registry key nor uninstaller path must never count as removed"
        );
    }

    #[test]
    fn crosscheck_queue_silent_markers() {
        use InstallerType::*;
        for arg in [
            "-h",
            "/norestart",
            "/S",
            "/s",
            "--force-uninstall",
            "/quiet",
            "/qn",
        ] {
            assert!(!is_silent_argument(Unknown, arg));
        }
        assert!(is_silent_argument(Nsis, "/S"));
        assert!(!is_silent_argument(Nsis, "/s"));
        assert!(is_silent_argument(InnoSetup, "/VERYSILENT"));
        assert!(!is_silent_argument(InnoSetup, "/norestart"));
        assert!(is_silent_argument(Squirrel, "-s"));
        assert!(is_silent_argument(Burn, "/quiet"));
        assert!(!is_silent_argument(InstallShield, "/s"));
        assert!(is_silent_argument(Msi, "/qn"));
        assert!(!is_silent_argument(Msi, "/qb"));
    }
    #[test]
    fn r06_preview_and_execution_validate_final_argv() {
        use crate::test_support::InMemoryFileSystem;
        let fs = InMemoryFileSystem::new().with_file(crate::command::pinned_msiexec(), vec![]);
        let mut app =
            crate::model::AppEntry::new("demo", "Demo", crate::model::AppSource::Registry);
        app.uninstall_string = Some("msiexec.exe /i {11111111-2222-3333-4444-555555555555}".into());
        let mut opts = super::UninstallOptions::default();
        for extra in [
            "/qn",
            "/passive",
            "/not-allowed",
            "/x {11111111-2222-3333-4444-555555555555}",
            "/c",
        ] {
            opts.quiet_overrides.insert(app.id.clone(), extra.into());
            opts.dry_run = true;
            let preview = super::effective_command(&app, &opts, &fs);
            opts.dry_run = false;
            let actual = super::resolve_for_queue(&app, &opts, &fs, None);
            assert_eq!(preview, actual);
            assert_eq!(
                actual.is_ok(),
                matches!(extra, "/qn" | "/passive"),
                "{extra} {actual:?}"
            );
        }
    }

    #[test]
    fn v19_system_uninstallers_match_exe_case_and_do_not_prove_removal() {
        use super::{has_removal_signal, is_system_uninstaller};
        for name in [
            "MsiExec.Exe",
            "Wusa.Exe",
            "msiexec.exe",
            "DISM.EXE",
            "Winget.Exe",
            "choco.EXE",
            "Scoop.exe",
        ] {
            assert!(
                is_system_uninstaller(Path::new(name)),
                "{name} must be recognized as a system uninstaller"
            );
        }
        assert!(!is_system_uninstaller(Path::new(r"C:\Demo\unins000.exe")));
        let app = crate::model::AppEntry::new("demo", "Demo", crate::model::AppSource::Registry);
        for system in [
            r"C:\Windows\System32\MsiExec.Exe",
            r"C:\Windows\System32\Wusa.Exe",
        ] {
            assert!(
                !has_removal_signal(&app, Some(Path::new(system))),
                "{system} must not count as proof that the app was removed"
            );
        }
        assert!(has_removal_signal(
            &app,
            Some(Path::new(r"C:\Demo\unins000.exe"))
        ));
    }

    #[test]
    fn v11_quiet_overrides_are_inserted_before_trailing_nsis_directory() {
        use crate::test_support::InMemoryFileSystem;
        let program = r"C:\Program Files\Demo\unins000.exe";
        let fs = InMemoryFileSystem::new().with_file(program, vec![]);
        let mut app =
            crate::model::AppEntry::new("demo", "Demo", crate::model::AppSource::Registry);
        app.uninstall_string = Some(format!(r#""{program}" /S _?=C:\Program Files\Demo"#));
        let mut opts = super::UninstallOptions {
            quiet: true,
            ..Default::default()
        };
        opts.quiet_overrides
            .insert(app.id.clone(), "/SUPPRESSMSGBOXES".into());
        let (spec, _) = super::effective_command(&app, &opts, &fs).unwrap();
        let expected =
            r#""C:\Program Files\Demo\unins000.exe" /S /SUPPRESSMSGBOXES _?=C:\Program Files\Demo"#;
        assert_eq!(spec.command_line(), expected);
        opts.dry_run = true;
        assert_eq!(super::effective_command(&app, &opts, &fs).unwrap().0, spec);
        opts.dry_run = false;
        assert_eq!(
            super::resolve_for_queue(&app, &opts, &fs, None).unwrap().0,
            spec
        );

        app.uninstall_string = Some(r#""C:\Demo\setup.exe" /VERYSILENT"#.to_owned());
        let fs = InMemoryFileSystem::new().with_file(r"C:\Demo\setup.exe", vec![]);
        opts.quiet_overrides
            .insert(app.id.clone(), "/NORESTART".into());
        let (other, _) = super::effective_command(&app, &opts, &fs).unwrap();
        assert_eq!(
            other.command_line(),
            r#"C:\Demo\setup.exe /VERYSILENT /NORESTART"#
        );
    }

    #[test]
    fn post_hook_is_eligible_only_for_confirmed_success() {
        use super::{post_hook_eligible, QueueItemStatus};
        let statuses = [
            QueueItemStatus::Pending,
            QueueItemStatus::Running,
            QueueItemStatus::Succeeded,
            QueueItemStatus::Unconfirmed,
            QueueItemStatus::RebootRequired,
            QueueItemStatus::Failed,
            QueueItemStatus::TimedOut,
            QueueItemStatus::Skipped,
            QueueItemStatus::DryRun,
            QueueItemStatus::Cancelled,
        ];
        let eligible: Vec<_> = statuses
            .into_iter()
            .filter(|status| post_hook_eligible(*status))
            .collect();
        assert_eq!(eligible, vec![QueueItemStatus::Succeeded]);
    }

    #[test]
    fn r17_skip_current_scopes_to_single_running_app_and_ignores_parallel_ambiguity() {
        use super::*;
        let mut running = HashSet::new();
        let mut skipped = HashSet::new();
        let skip_current = AtomicBool::new(false);

        // Two concurrent running apps: ambiguous SkipCurrent must not target either.
        running.insert("app-a".into());
        running.insert("app-b".into());
        apply_skip_current(&running, &mut skipped, &skip_current);
        assert!(skipped.is_empty());
        assert!(!skip_current.load(Ordering::SeqCst));

        // Single running app: SkipCurrent targets that specific app_id.
        running.remove("app-b");
        apply_skip_current(&running, &mut skipped, &skip_current);
        assert!(skipped.contains("app-a"));
        assert!(!skipped.contains("app-b"));
        assert!(!skip_current.load(Ordering::SeqCst));

        // Zero running apps (pre-start sequential): arms one-shot skip_current.
        running.clear();
        apply_skip_current(&running, &mut skipped, &skip_current);
        assert!(skip_current.load(Ordering::SeqCst));
    }
}
