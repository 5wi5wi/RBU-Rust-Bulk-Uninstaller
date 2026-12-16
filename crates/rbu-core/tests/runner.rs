use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rbu_core::runner::{
    AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, ProcessOutcome, QueueControl,
    QueueEvent, QueueItemStatus, RunnerDeps, RunnerError, RunningProcess, Sleeper,
    UninstallOptions, UninstallQueue,
};
use rbu_core::{
    AppEntry, AppSource, CommandSpec, InstallerType, RealFileSystem, RestorePointError,
    RestorePointService,
};

#[derive(Clone, Copy)]
enum Behavior {
    Exit(i32),
    Timeout,
    LaunchError,
}

struct FakeLauncher {
    behaviors: Mutex<VecDeque<Behavior>>,
    launched: Mutex<Vec<String>>,
    active: Arc<AtomicUsize>,
    max_active: Arc<AtomicUsize>,
    delay: Duration,
}

impl FakeLauncher {
    fn new(behaviors: impl IntoIterator<Item = Behavior>) -> Arc<Self> {
        Arc::new(Self {
            behaviors: Mutex::new(behaviors.into_iter().collect()),
            launched: Mutex::new(Vec::new()),
            active: Arc::new(AtomicUsize::new(0)),
            max_active: Arc::new(AtomicUsize::new(0)),
            delay: Duration::ZERO,
        })
    }

    fn with_delay(self: Arc<Self>, delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            behaviors: Mutex::new(self.behaviors.lock().unwrap().drain(..).collect()),
            launched: Mutex::new(Vec::new()),
            active: Arc::new(AtomicUsize::new(0)),
            max_active: Arc::new(AtomicUsize::new(0)),
            delay,
        })
    }

    fn commands(&self) -> Vec<String> {
        self.launched.lock().unwrap().clone()
    }
}

impl ProcessLauncher for FakeLauncher {
    fn launch(&self, command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
        self.launched
            .lock()
            .unwrap()
            .push(command.command_line().to_string());
        let current = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(current, Ordering::SeqCst);
        let behavior = self
            .behaviors
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Behavior::Exit(0));
        if matches!(behavior, Behavior::LaunchError) {
            self.active.fetch_sub(1, Ordering::SeqCst);
            return Err(RunnerError::Launch("launch failed".into()));
        }
        Ok(Box::new(FakeProcess {
            active: self.active.clone(),
            behavior,
            delay: self.delay,
            done: false,
        }))
    }
}

struct FakeProcess {
    active: Arc<AtomicUsize>,
    behavior: Behavior,
    delay: Duration,
    done: bool,
}

impl RunningProcess for FakeProcess {
    fn id(&self) -> u32 {
        1
    }

    fn wait(&mut self, _timeout: Duration) -> Result<ProcessOutcome, RunnerError> {
        if self.done {
            return Ok(ProcessOutcome::Exited(0));
        }
        std::thread::sleep(self.delay);
        match self.behavior {
            Behavior::Exit(code) => {
                self.done = true;
                self.active.fetch_sub(1, Ordering::SeqCst);
                Ok(ProcessOutcome::Exited(code))
            }
            Behavior::Timeout => Ok(ProcessOutcome::TimedOut),
            Behavior::LaunchError => unreachable!("a failed launch never yields a process"),
        }
    }

    fn terminate(&mut self) -> Result<(), RunnerError> {
        self.done = true;
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    }
}

impl Drop for FakeProcess {
    fn drop(&mut self) {
        if !self.done {
            self.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

struct FakeRestore {
    calls: AtomicUsize,
    fail: bool,
}

impl FakeRestore {
    fn ok() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            fail: false,
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            fail: true,
        })
    }
}

impl RestorePointService for FakeRestore {
    fn create(&self, _description: &str) -> Result<(), RestorePointError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            Err(RestorePointError::new(5))
        } else {
            Ok(())
        }
    }
}

struct FakeControl {
    locks: Vec<LockingProcess>,
    uninspectable: bool,
    killed: Mutex<Vec<u32>>,
}

impl FakeControl {
    fn empty() -> Arc<Self> {
        Arc::new(Self {
            locks: Vec::new(),
            uninspectable: false,
            killed: Mutex::new(Vec::new()),
        })
    }

    fn locking(pid: u32) -> Arc<Self> {
        Arc::new(Self {
            locks: vec![LockingProcess {
                pid,
                name: "locker.exe".to_string(),
            }],
            uninspectable: false,
            killed: Mutex::new(Vec::new()),
        })
    }

    /// Lock inspection itself fails, as it does when Restart Manager is unavailable.
    fn uninspectable() -> Arc<Self> {
        Arc::new(Self {
            locks: Vec::new(),
            uninspectable: true,
            killed: Mutex::new(Vec::new()),
        })
    }
}

impl ProcessControl for FakeControl {
    fn find_locking(&self, _path: &Path) -> Result<Vec<LockingProcess>, RunnerError> {
        if self.uninspectable {
            return Err(RunnerError::wait("restart manager unavailable".to_string()));
        }
        Ok(self.locks.clone())
    }

    fn terminate(&self, pid: u32) -> Result<(), RunnerError> {
        self.killed.lock().unwrap().push(pid);
        Ok(())
    }
}

struct FakeAppx {
    removed: Mutex<Vec<String>>,
}

impl FakeAppx {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            removed: Mutex::new(Vec::new()),
        })
    }
}

impl AppxRemover for FakeAppx {
    fn remove(&self, package_full_name: &str) -> Result<(), RunnerError> {
        self.removed
            .lock()
            .unwrap()
            .push(package_full_name.to_string());
        Ok(())
    }
}

struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _duration: Duration) {}
}

fn deps(
    launcher: Arc<dyn ProcessLauncher>,
    restore_points: Arc<dyn RestorePointService>,
    process_control: Arc<dyn ProcessControl>,
    appx_remover: Arc<dyn AppxRemover>,
) -> RunnerDeps {
    RunnerDeps {
        launcher,
        restore_points,
        process_control,
        appx_remover,
        fs: Arc::new(RealFileSystem),
        sleeper: Arc::new(NoSleep),
        elevated: false,
    }
}

fn app(
    dir: &Path,
    id: &str,
    installer_type: InstallerType,
    source: AppSource,
    quiet: bool,
) -> AppEntry {
    let exe = dir.join(format!("{id}.exe"));
    std::fs::write(&exe, b"MZ").unwrap();
    let mut entry = AppEntry::new(id, id, source);
    entry.installer_type = installer_type;
    entry.install_location = Some(dir.to_path_buf());
    entry.uninstall_string = Some(format!("\"{}\" /uninstall", exe.display()));
    if quiet {
        entry.quiet_uninstall_string = Some(format!("\"{}\" /S", exe.display()));
    }
    entry
}

fn run(
    apps: Vec<AppEntry>,
    options: UninstallOptions,
    deps: RunnerDeps,
) -> rbu_core::runner::QueueSummary {
    let (queue, events) = UninstallQueue::new(apps, options, deps);
    let summary = queue.run();
    drop(events);
    summary
}

fn base_options() -> UninstallOptions {
    UninstallOptions {
        create_restore_point: false,
        retry_delay: Duration::ZERO,
        ..UninstallOptions::default()
    }
}

#[test]
fn dry_run_spawns_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([]);
    let restore = FakeRestore::ok();
    let options = UninstallOptions {
        dry_run: true,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            restore.clone(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::DryRun);
    assert!(launcher.commands().is_empty());
    assert_eq!(restore.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn launch_failure_does_not_invent_an_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        base_options(),
        deps(
            FakeLauncher::new([Behavior::LaunchError]),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Failed);
    assert_eq!(
        summary.results[0].exit_code, None,
        "a launch that never produced a process has no exit code"
    );
}

#[test]
fn quiet_success_creates_restore_point() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0)]);
    let restore = FakeRestore::ok();
    let options = UninstallOptions {
        create_restore_point: true,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            restore.clone(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.succeeded(), 1);
    assert_eq!(summary.results[0].exit_code, Some(0));
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(restore.calls.load(Ordering::SeqCst), 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(launcher.commands()[0].ends_with(" /S"));
}

#[test]
fn custom_quiet_override_appends_tokenized_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0)]);
    let mut options = UninstallOptions {
        create_restore_point: false,
        ..base_options()
    };
    options.quiet_overrides.insert(
        "demo".into(),
        r#"/VERYSILENT /DIR="C:\Program Files\Demo""#.into(),
    );
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Unknown,
            AppSource::Registry,
            false,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.succeeded(), 1);
    let command = &launcher.commands()[0];
    assert!(
        command.ends_with(r#"/uninstall /VERYSILENT "/DIR=C:\Program Files\Demo""#),
        "override tokens are appended as argv entries: {command}"
    );
}

#[test]
fn custom_quiet_override_is_scoped_to_its_app_and_to_quiet_mode() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0)]);
    let mut options = UninstallOptions {
        create_restore_point: false,
        quiet: false,
        ..base_options()
    };
    options
        .quiet_overrides
        .insert("solo".into(), "/VERYSILENT".into());
    run(
        vec![app(
            dir.path(),
            "solo",
            InstallerType::Unknown,
            AppSource::Registry,
            false,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert!(
        launcher.commands()[0].ends_with("/uninstall"),
        "a quiet override must not leak into an interactive run"
    );

    let launcher = FakeLauncher::new([Behavior::Exit(0)]);
    let mut options = UninstallOptions {
        create_restore_point: false,
        ..base_options()
    };
    options
        .quiet_overrides
        .insert("someone-else".into(), "/VERYSILENT".into());
    run(
        vec![app(
            dir.path(),
            "solo",
            InstallerType::Unknown,
            AppSource::Registry,
            false,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert!(
        !launcher.commands()[0].contains("/VERYSILENT"),
        "an override keyed to a different app must not apply"
    );
}

#[test]
fn whitespace_quiet_override_preserves_interactive_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(1), Behavior::Exit(1), Behavior::Exit(1)]);
    let mut options = base_options();
    assert!(options.quiet, "test requires quiet mode");
    options.quiet_overrides.insert("demo".into(), "   ".into());
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Unknown,
            AppSource::Registry,
            false,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Failed);
    assert_eq!(
        summary.results[0].attempts, 1,
        "a whitespace-only override must not flip the interactive fallback to a retryable silent run"
    );
    assert_eq!(launcher.commands().len(), 1);
    assert!(
        launcher.commands()[0].ends_with(" /uninstall"),
        "no override tokens should be appended: {}",
        launcher.commands()[0]
    );
}

#[test]
fn reboot_exit_code_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(3010)]);
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Msi,
            AppSource::Msi,
            true,
        )],
        base_options(),
        deps(
            launcher,
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.reboot_required(), 1);
    assert_eq!(summary.results[0].status, QueueItemStatus::RebootRequired);
}

#[test]
fn msi_lane_runs_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0), Behavior::Exit(0)])
        .with_delay(Duration::from_millis(30));
    let options = UninstallOptions {
        parallel_non_msi: 2,
        ..base_options()
    };
    let summary = run(
        vec![
            app(
                dir.path(),
                "first",
                InstallerType::Msi,
                AppSource::Msi,
                true,
            ),
            app(
                dir.path(),
                "second",
                InstallerType::Msi,
                AppSource::Msi,
                true,
            ),
        ],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.succeeded(), 2);
    assert_eq!(launcher.max_active.load(Ordering::SeqCst), 1);
}

#[test]
fn non_msi_lane_runs_in_parallel() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0), Behavior::Exit(0)])
        .with_delay(Duration::from_millis(60));
    let options = UninstallOptions {
        parallel_non_msi: 2,
        ..base_options()
    };
    let summary = run(
        vec![
            app(
                dir.path(),
                "first",
                InstallerType::Nsis,
                AppSource::Registry,
                true,
            ),
            app(
                dir.path(),
                "second",
                InstallerType::Nsis,
                AppSource::Registry,
                true,
            ),
        ],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.succeeded(), 2);
    assert_eq!(launcher.max_active.load(Ordering::SeqCst), 2);
}

#[test]
fn retries_msi_busy_then_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(1618), Behavior::Exit(0)]);
    let options = UninstallOptions {
        max_retries: 2,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Msi,
            AppSource::Msi,
            true,
        )],
        options,
        deps(
            launcher,
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.succeeded(), 1);
    assert_eq!(summary.results[0].attempts, 2);
}

#[test]
fn unelevated_msi_1603_is_not_retried() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(1603), Behavior::Exit(0)]);
    let options = UninstallOptions {
        max_retries: 2,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Msi,
            AppSource::Msi,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Failed);
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(summary.results[0]
        .message
        .as_deref()
        .unwrap_or_default()
        .contains("cannot elevate"));
}

#[test]
fn interactive_cancel_is_not_retried() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(1223), Behavior::Exit(0)]);
    let options = UninstallOptions {
        max_retries: 2,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Nsis,
            AppSource::Registry,
            false,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Cancelled);
    assert_eq!(summary.results[0].exit_code, Some(1223));
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
}

#[test]
fn restore_failure_aborts_before_launch() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([]);
    let restore = FakeRestore::failing();
    let options = UninstallOptions {
        create_restore_point: true,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::Msi,
            AppSource::Msi,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            restore,
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert!(summary.aborted);
    assert!(launcher.commands().is_empty());
    // An aborted batch must still identify the applications it cancelled.
    assert_eq!(summary.results.len(), 1);
    assert_eq!(summary.results[0].app_id, "demo");
    assert_eq!(summary.results[0].display_name, "demo");
    assert_eq!(summary.results[0].status, QueueItemStatus::Cancelled);
}

#[test]
fn skip_current_is_consumed_even_when_the_app_is_already_skipped() {
    use rbu_core::runner::QueueControl;

    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0)]);
    let options = base_options();
    let (queue, events) = UninstallQueue::new(
        vec![
            app(
                dir.path(),
                "one",
                InstallerType::InnoSetup,
                AppSource::Registry,
                true,
            ),
            app(
                dir.path(),
                "two",
                InstallerType::InnoSetup,
                AppSource::Registry,
                true,
            ),
        ],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    events
        .control
        .send(QueueControl::SkipApp {
            app_id: "one".into(),
        })
        .unwrap();
    events.control.send(QueueControl::SkipCurrent).unwrap();

    let summary = queue.run();
    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    assert_eq!(
        summary.results[1].status,
        QueueItemStatus::Succeeded,
        "the one-shot skip must not leak onto the next application"
    );
    assert_eq!(launcher.commands().len(), 1);
}

#[test]
fn timeout_marks_item_timed_out() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Timeout]);
    let options = UninstallOptions {
        timeout: Duration::from_millis(1),
        max_retries: 0,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::TimedOut);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(launcher.commands().len(), 1);
}

#[test]
fn timeout_retry_emits_no_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Timeout, Behavior::Timeout]);
    let options = UninstallOptions {
        timeout: Duration::from_millis(1),
        max_retries: 1,
        ..base_options()
    };
    let (queue, events) = UninstallQueue::new(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    let summary = queue.run();
    let events: Vec<QueueEvent> = events.events.try_iter().collect();

    let retrying: Vec<Option<i32>> = events
        .iter()
        .filter_map(|event| match event {
            QueueEvent::AppRetrying { exit_code, .. } => Some(*exit_code),
            _ => None,
        })
        .collect();
    assert_eq!(retrying, [None], "a timeout retry has no real exit code");
    assert_eq!(summary.results[0].status, QueueItemStatus::TimedOut);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(summary.results[0].attempts, 2);
    assert_eq!(launcher.commands().len(), 2);
}

/// Run one app whose process never exits, send `control` once it has started,
/// and return the summary plus the launcher observations.
fn run_midrun_control(
    control: QueueControl,
) -> (rbu_core::runner::QueueSummary, Arc<FakeLauncher>) {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Timeout]);
    let options = UninstallOptions {
        timeout: Duration::from_secs(60),
        max_retries: 0,
        ..base_options()
    };
    let (queue, events) = UninstallQueue::new(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    let handle = std::thread::spawn(move || queue.run());
    loop {
        match events.events.recv_timeout(Duration::from_secs(5)) {
            Ok(QueueEvent::AppStarted { .. }) => break,
            Ok(_) => continue,
            Err(error) => panic!("queue did not start: {error}"),
        }
    }
    events.control.send(control).unwrap();
    let summary = handle.join().unwrap();
    (summary, launcher)
}

#[test]
fn midrun_skip_current_skips_without_exit_code() {
    let (summary, launcher) = run_midrun_control(QueueControl::SkipCurrent);
    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(summary.results[0].message.as_deref(), Some("skipped"));
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(!summary.aborted);
}

#[test]
fn midrun_abort_cancels_without_exit_code() {
    let (summary, launcher) = run_midrun_control(QueueControl::Abort);
    assert_eq!(summary.results[0].status, QueueItemStatus::Cancelled);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(summary.results[0].message.as_deref(), Some("queue aborted"));
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(summary.aborted);
}

/// Run one app until it reaches a retry wait, send `control`, and return the
/// summary plus the launcher observations.
fn run_control_during_retry(
    behavior: Behavior,
    options: UninstallOptions,
    control: QueueControl,
) -> (rbu_core::runner::QueueSummary, Arc<FakeLauncher>) {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([behavior]);
    let (queue, events) = UninstallQueue::new(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    let handle = std::thread::spawn(move || queue.run());
    loop {
        match events.events.recv_timeout(Duration::from_secs(5)) {
            Ok(QueueEvent::AppRetrying { .. }) => break,
            Ok(_) => continue,
            Err(error) => panic!("queue did not reach retry wait: {error}"),
        }
    }
    events.control.send(control).unwrap();
    let summary = handle.join().unwrap();
    (summary, launcher)
}

#[test]
fn retry_wait_skip_current_skips_without_exit_code() {
    let options = UninstallOptions {
        max_retries: 2,
        retry_delay: Duration::from_secs(60),
        ..base_options()
    };
    let (summary, launcher) =
        run_control_during_retry(Behavior::Exit(1), options, QueueControl::SkipCurrent);
    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(summary.results[0].message.as_deref(), Some("skipped"));
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(!summary.aborted);
}

#[test]
fn retry_wait_skip_app_skips_without_exit_code() {
    let options = UninstallOptions {
        timeout: Duration::from_millis(1),
        max_retries: 1,
        retry_delay: Duration::from_secs(60),
        ..base_options()
    };
    let (summary, launcher) = run_control_during_retry(
        Behavior::Timeout,
        options,
        QueueControl::SkipApp {
            app_id: "demo".into(),
        },
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(!summary.aborted);
}

#[test]
fn retry_wait_abort_cancels_without_exit_code() {
    let options = UninstallOptions {
        max_retries: 2,
        retry_delay: Duration::from_secs(60),
        ..base_options()
    };
    let (summary, launcher) =
        run_control_during_retry(Behavior::Exit(1), options, QueueControl::Abort);
    assert_eq!(summary.results[0].status, QueueItemStatus::Cancelled);
    assert_eq!(summary.results[0].exit_code, None);
    assert_eq!(summary.results[0].message.as_deref(), Some("queue aborted"));
    assert_eq!(summary.results[0].attempts, 1);
    assert_eq!(launcher.commands().len(), 1);
    assert!(summary.aborted);
}

#[test]
fn appx_package_is_removed_by_full_name() {
    let mut entry = AppEntry::new("appx:Demo_1.0_x64__abc", "Demo", AppSource::AppX);
    entry.installer_type = InstallerType::AppX;
    let appx = FakeAppx::new();
    let summary = run(
        vec![entry],
        base_options(),
        deps(
            FakeLauncher::new([]),
            FakeRestore::ok(),
            FakeControl::empty(),
            appx.clone(),
        ),
    );
    assert_eq!(summary.succeeded(), 1);
    assert_eq!(
        appx.removed.lock().unwrap().as_slice(),
        ["Demo_1.0_x64__abc"]
    );
}

#[test]
fn steam_protocol_is_skipped() {
    let mut entry = AppEntry::new("steam:730", "CS2", AppSource::Steam);
    entry.installer_type = InstallerType::Steam;
    entry.uninstall_string = Some("steam://uninstall/730".to_string());
    let launcher = FakeLauncher::new([]);
    let summary = run(
        vec![entry],
        base_options(),
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    assert!(launcher.commands().is_empty());
}

#[test]
fn locking_process_is_terminated_when_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::new([Behavior::Exit(0)]);
    let control = FakeControl::locking(42);
    let options = UninstallOptions {
        auto_kill_locking_processes: true,
        ..base_options()
    };
    let summary = run(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        options,
        deps(
            launcher,
            FakeRestore::ok(),
            control.clone(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.succeeded(), 1);
    assert_eq!(control.killed.lock().unwrap().as_slice(), [42]);
}

#[test]
fn missing_uninstaller_is_skipped() {
    let mut entry = AppEntry::new("demo", "Demo", AppSource::Registry);
    entry.installer_type = InstallerType::InnoSetup;
    entry.uninstall_string = Some(r"C:\missing\unins000.exe".to_string());
    let launcher = FakeLauncher::new([]);
    let summary = run(
        vec![entry],
        base_options(),
        deps(
            launcher.clone(),
            FakeRestore::ok(),
            FakeControl::empty(),
            FakeAppx::new(),
        ),
    );
    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    assert!(launcher.commands().is_empty());
}

#[test]
fn lock_inspection_failure_reports_one_terminal_event() {
    // This path used to announce a skip twice (a separate skip event plus the
    // finished event), which made the wizard count one app as two. The queue
    // must emit exactly one terminal event per app.
    let dir = tempfile::tempdir().unwrap();
    let (queue, events) = UninstallQueue::new(
        vec![app(
            dir.path(),
            "demo",
            InstallerType::InnoSetup,
            AppSource::Registry,
            true,
        )],
        base_options(),
        deps(
            FakeLauncher::new([]),
            FakeRestore::ok(),
            FakeControl::uninspectable(),
            FakeAppx::new(),
        ),
    );
    let summary = queue.run();
    let events: Vec<QueueEvent> = events.events.try_iter().collect();

    assert_eq!(summary.results[0].status, QueueItemStatus::Skipped);
    let finished = events
        .iter()
        .filter(|event| matches!(event, QueueEvent::AppFinished { .. }))
        .count();
    assert_eq!(finished, 1, "exactly one terminal event per app");
    let message = summary.results[0].message.clone().unwrap_or_default();
    assert!(
        message.contains("could not inspect locking processes"),
        "reason should survive on the finished result: {message}"
    );
}
