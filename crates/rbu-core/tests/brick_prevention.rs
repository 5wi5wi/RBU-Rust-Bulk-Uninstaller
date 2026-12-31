#![forbid(unsafe_code)]

use rbu_core::command::validate_uninstall_command;
use rbu_core::junk::{CleanupChoice, CleanupEngine, CleanupOptions, RebootScheduler};
use rbu_core::{
    force_eligibility, AppEntry, AppSource, CleanupStatus, CommandSpec, ConfidenceLevel,
    DeadRegistryRemovalResult, DeleteMode, FileRemover, FileWriter, ForceDeps, ForceOptions,
    ForceQueue, JunkCandidate, JunkKind, LockingProcess, PathRole, ProcessControl, ProcessLauncher,
    ProgramFilesScanner, RealFileSystem, RegistryError, RegistryHive, RegistryKey, RegistryReader,
    RegistryRole, RegistryValue, RegistryView, RegistryWriter, RemoveError, RemoveOutcome,
    RunnerError, RunningProcess, SafetyEngine, StartupEntry, StartupError, StartupListing,
    StartupManager, StartupScope, StartupSource, StartupStore, SystemPaths,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn paths() -> (tempfile::TempDir, SystemPaths) {
    let temp = tempfile::tempdir().expect("temp dir");
    let paths = SystemPaths::for_test(temp.path());
    (temp, paths)
}

fn app_at(path: impl Into<PathBuf>) -> AppEntry {
    let mut app = AppEntry::new("app", "Demo", AppSource::Registry);
    app.install_location = Some(path.into());
    app
}

fn hostile_paths() -> Vec<&'static str> {
    vec![
        r"C:\",
        r"C:\Windows",
        r"C:\Windows\System32",
        r"C:\Program Files",
        r"C:\Program Files (x86)",
        r"C:\ProgramData",
        r"C:\Users\tester",
        r"C:\Users\tester\AppData",
        r"C:\Users\tester\AppData\Local",
        r"C:\Users\tester\AppData\Roaming",
        r"C:\Users\tester\Documents",
        r"\\?\C:\Windows",
        r"C:\PROGRA~1",
        r"C:\Program Files\..\Windows",
        r"C:\Windows.",
        r"C:\Apps\foo:bar",
        r"\\server\share",
        r"C:\Games\steamapps\common",
        "",
        "   ",
        "\"",
        r"C:\Apps\CON",
        r"C:\Apps\NUL",
        r"C:\Apps\COM1",
        r"C:\Apps\COM¹",
        r"C:\Apps\LPT¹",
        r"C:\EFI",
        r"C:\ProgramData\Microsoft",
        r"C:\ProgramData\Package Cache",
        r"C:\Users\Public\Documents",
        r"\\localhost\C$\Windows\System32\drivers",
        r"\\127.0.0.1\ADMIN$\System32\drivers",
        r"\\server\C$\Windows",
        r"C:\bootmgr",
        r"C:\bootnxt",
        r"C:\Users\tester\NTUSER.DAT",
    ]
}

#[test]
fn hostile_paths_are_refused_by_force_and_the_safety_engine() {
    let (_temp, paths) = paths();
    let engine = SafetyEngine::new(&RealFileSystem, &paths, &[]);
    for raw in hostile_paths() {
        let app = app_at(raw);
        assert!(
            force_eligibility(&app, false).is_err(),
            "force eligibility must refuse {raw:?}"
        );
        let assessment = engine.assess_path(&app, Path::new(raw), &PathRole::InstallDirectory);
        assert!(
            assessment.hard_blocked && assessment.level == ConfidenceLevel::Bad,
            "{raw:?} must be hard blocked: {assessment:?}"
        );
    }
}

#[test]
fn hostile_registry_targets_are_refused_for_every_role() {
    let (_temp, paths) = paths();
    let engine = SafetyEngine::new(&RealFileSystem, &paths, &[]);
    let mut app = AppEntry::new("app", "Demo", AppSource::Registry);
    for path in [
        "",
        "SOFTWARE",
        r"SOFTWARE\Microsoft",
        r"SOFTWARE\Classes",
        r"SYSTEM\CurrentControlSet\Services",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\..\Run",
        r"HKLM\SOFTWARE\Microsoft",
    ] {
        let key = RegistryKey::new(RegistryHive::Hklm, RegistryView::Native64, path);
        app.registry_key = Some(key.clone());
        for role in [
            RegistryRole::UninstallKey,
            RegistryRole::AppKey,
            RegistryRole::Other,
        ] {
            let assessment = engine.assess_registry(&app, &key, role);
            assert!(
                assessment.hard_blocked,
                "{path:?} as {role:?} must be hard blocked: {assessment:?}"
            );
        }
        assert!(
            !rbu_core::safety::registry_tree_removal_allowed(RegistryHive::Hklm, path),
            "{path:?} must never be tree-deleted"
        );
    }
    assert!(!rbu_core::safety::registry_tree_removal_allowed(
        RegistryHive::Hkcu,
        r"Software\Vendor"
    ));
    assert!(rbu_core::safety::registry_tree_removal_allowed(
        RegistryHive::Hkcu,
        r"Software\Vendor\Demo"
    ));
}

#[test]
fn hostile_uninstall_commands_are_refused() {
    let commands = [
        r"C:\Apps\unins.exe & calc",
        r"C:\Apps\unins.exe | calc",
        r"C:\Apps\unins.exe ; calc",
        r"C:\Apps\unins.exe > out.txt",
        r"C:\Apps\unins.exe < in.txt",
        r"C:\Apps\unins.exe ^ calc",
        "C:\\Apps\\unins.exe\r\n",
        r"C:\Windows\System32\cmd.exe /c rd /s /q C:\",
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powersh~1.exe -EncodedCommand AAA",
        r"C:\Windows\System32\msiexec.exe /x {11111111-1111-1111-1111-111111111111} && calc",
        r"powershell -EncodedCommand AAA",
        r"powershell.exe. -NoProfile -ExecutionPolicy Bypass -File C:\Users\me\p.ps1",
        r"msiexec.exe /i C:\Users\me\evil.msi /qn",
    ];
    for command in commands {
        assert!(
            validate_uninstall_command(command, &RealFileSystem).is_err(),
            "{command:?} must be refused"
        );
    }
    assert!(validate_uninstall_command(
        r#""C:\Program Files\Demo\unins000.exe" /S"#,
        &RealFileSystem
    )
    .is_ok());
}

#[test]
fn msi_product_code_uninstall_passes_but_package_installs_do_not() {
    let guid = "{11111111-2222-3333-4444-555555555555}";
    assert!(
        validate_uninstall_command(&format!(r"MsiExec.exe /I{guid} /qn"), &RealFileSystem).is_ok()
    );
    assert!(validate_uninstall_command(
        r"MsiExec.exe /i C:\Users\me\evil.msi /qn",
        &RealFileSystem
    )
    .is_err());
    assert!(
        validate_uninstall_command(&format!(r"MsiExec.exe /i {guid} /a"), &RealFileSystem).is_err()
    );
}

#[test]
fn literal_ampersand_in_a_path_is_allowed_but_shell_chaining_is_not() {
    assert!(validate_uninstall_command(
        r#""C:\Program Files\B&O\App\unins.exe" /S"#,
        &RealFileSystem
    )
    .is_ok());
    assert!(validate_uninstall_command(r"C:\Apps\unins.exe /S & calc", &RealFileSystem).is_err());
}

#[derive(Default)]
struct SpyRemover {
    calls: Mutex<Vec<PathBuf>>,
}

impl FileRemover for SpyRemover {
    fn remove(&self, path: &Path, _mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        self.calls.lock().unwrap().push(path.to_path_buf());
        Ok(RemoveOutcome::Recycled)
    }
}

#[derive(Default)]
struct SpyRegistryWriter {
    deleted: Mutex<Vec<RegistryKey>>,
}

impl RegistryWriter for SpyRegistryWriter {
    fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        self.deleted.lock().unwrap().push(key.clone());
        Ok(())
    }

    fn delete_empty_key(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        self.deleted.lock().unwrap().push(key.clone());
        Ok(())
    }
}

#[derive(Default)]
struct EmptyRegistry;

impl RegistryReader for EmptyRegistry {
    fn subkeys(&self, _key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        Ok(Vec::new())
    }

    fn values(&self, _key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        Ok(Vec::new())
    }
}

struct FailingWriter;

impl FileWriter for FailingWriter {
    fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
        Ok(())
    }

    fn write(&self, _path: &Path, _bytes: &[u8]) -> std::io::Result<()> {
        Err(std::io::Error::other("disk full"))
    }
}

#[derive(Default)]
struct SpyRebootDeleter {
    scheduled: Mutex<Vec<PathBuf>>,
}

impl rbu_core::ports::RebootDeleter for SpyRebootDeleter {
    fn schedule(&self, path: &Path) -> Result<(), rbu_core::ports::RebootDeleteError> {
        self.scheduled.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

#[test]
fn reboot_scheduler_refuses_protected_and_device_paths() {
    let (_temp, _paths) = paths();
    let deleter = Arc::new(SpyRebootDeleter::default());
    let scheduler = RebootScheduler::new(Arc::new(RealFileSystem), deleter.clone());
    for path in [
        r"C:\Windows\System32",
        r"C:\Program Files",
        r"\\localhost\C$\Windows\System32",
        r"C:\Windows.",
        r"\\?\C:\Windows",
        r"C:\Users\tester\AppData\Local\Vendor\app.exe",
    ] {
        let report = scheduler.schedule(Path::new(path));
        assert!(report.scheduled.is_empty(), "{path} must not be scheduled");
        assert!(!report.failures.is_empty(), "{path} must report a refusal");
    }
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn program_files_delete_refuses_hostile_targets() {
    let (_temp, paths) = paths();
    let remover = Arc::new(SpyRemover::default());
    let scanner = ProgramFilesScanner::new(Arc::new(RealFileSystem), &paths);
    let targets = [
        r"C:\Windows",
        r"C:\Program Files",
        r"C:\Program Files\..\Windows",
        r"\\?\C:\Windows",
        r"C:\Program Files\CON",
    ];
    let results = scanner.delete(
        &targets.iter().map(PathBuf::from).collect::<Vec<_>>(),
        &[],
        remover.as_ref(),
        DeleteMode::RecycleBin,
    );
    assert_eq!(results.len(), targets.len());
    assert!(results.iter().all(|result| result.outcome.is_none()));
    assert!(remover.calls.lock().unwrap().is_empty());
}

fn valid_uninstall_app(install: PathBuf, key: RegistryKey) -> AppEntry {
    let mut app = AppEntry::new("app", "Demo", AppSource::Registry);
    app.install_location = Some(install);
    app.registry_key = Some(key);
    app
}

fn hostile_candidate(kind: JunkKind, path: PathBuf) -> JunkCandidate {
    JunkCandidate {
        id: "candidate".into(),
        app_ids: vec!["app".into()],
        kind,
        path: Some(path),
        registration: None,
        curated: None,
        registry_key: None,
        target: None,
        display: "Demo".into(),
        size_bytes: Some(0),
        file_count: Some(0),
        contents: None,
        confidence: ConfidenceLevel::VeryGood,
        match_reason: "Exact test match.".into(),
        exact_auto_select: true,
        hard_blocked: false,
        reasons: Vec::new(),
        selected_by_default: true,
        requires_review: false,
        public_launcher: false,
        manual_only: false,
        reparse_point: false,
    }
}

#[test]
fn cleanup_refuses_hostile_paths_and_registry_keys() {
    let (temp, paths) = paths();
    let remover = Arc::new(SpyRemover::default());
    let registry_writer = Arc::new(SpyRegistryWriter::default());
    let engine = CleanupEngine::new(
        Arc::new(RealFileSystem),
        Arc::new(EmptyRegistry),
        registry_writer.clone(),
        remover.clone(),
        Arc::new(FailingWriter),
        paths,
        CleanupOptions {
            ..CleanupOptions::default()
        },
    );
    let _ = temp;
    let hostile_key = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\Microsoft",
    );
    let app = valid_uninstall_app(r"C:\Windows".into(), hostile_key.clone());
    let mut path_candidate = hostile_candidate(JunkKind::InstallDirectory, r"C:\Windows".into());
    path_candidate.id = "path".into();
    let mut registry_candidate =
        hostile_candidate(JunkKind::UninstallRegistryKey, PathBuf::from(r"C:\Windows"));
    registry_candidate.id = "registry".into();
    registry_candidate.path = None;
    registry_candidate.registry_key = Some(hostile_key);
    let candidates = vec![path_candidate, registry_candidate];
    let choices: BTreeMap<_, _> = candidates
        .iter()
        .map(|candidate| (candidate.id.clone(), CleanupChoice::Whole))
        .collect();
    let report = engine.run_reviewed(&candidates, std::slice::from_ref(&app), &[], &choices);
    assert!(remover.calls.lock().unwrap().is_empty());
    assert!(registry_writer.deleted.lock().unwrap().is_empty());
    assert!(report
        .results
        .iter()
        .all(|result| result.status == CleanupStatus::Skipped));
}

#[test]
fn backup_write_failure_aborts_cleanup_before_any_deletion() {
    let (temp, paths) = paths();
    let install = paths.program_files.as_ref().unwrap().join("Demo");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(install.join("app.exe"), b"MZ").unwrap();
    let key = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Demo",
    );
    let app = valid_uninstall_app(install.clone(), key.clone());
    let remover = Arc::new(SpyRemover::default());
    let registry_writer = Arc::new(SpyRegistryWriter::default());
    let engine = CleanupEngine::new(
        Arc::new(RealFileSystem),
        Arc::new(EmptyRegistry),
        registry_writer.clone(),
        remover.clone(),
        Arc::new(FailingWriter),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backups")),
            reviewed_user_data: true,
            allow_questionable: true,
            allow_risky: true,
            include_app_data: true,
            ..CleanupOptions::default()
        },
    );
    let mut file_candidate = hostile_candidate(JunkKind::InstallDirectory, install);
    file_candidate.id = "file".into();
    let mut registry_candidate =
        hostile_candidate(JunkKind::UninstallRegistryKey, PathBuf::from(r"C:\Windows"));
    registry_candidate.id = "registry".into();
    registry_candidate.path = None;
    registry_candidate.registry_key = Some(key);
    let candidates = vec![file_candidate, registry_candidate];
    let choices: BTreeMap<_, _> = candidates
        .iter()
        .map(|candidate| (candidate.id.clone(), CleanupChoice::Whole))
        .collect();
    let report = engine.run_reviewed(&candidates, std::slice::from_ref(&app), &[], &choices);
    assert!(report.aborted, "backup failure must abort the whole run");
    assert!(remover.calls.lock().unwrap().is_empty());
    assert!(registry_writer.deleted.lock().unwrap().is_empty());
    assert!(report
        .results
        .iter()
        .all(|result| result.status == CleanupStatus::Failed
            && result.message.contains("backup failed")));
}

#[test]
fn dead_registry_refuses_hostile_targets_and_fails_closed_without_a_backup() {
    let (temp, _paths) = paths();
    let writer = Arc::new(SpyRegistryWriter::default());
    let mut hostile = AppEntry::new("hostile", "Demo", AppSource::Registry);
    hostile.registry_key = Some(RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    ));
    hostile.uninstall_string = Some(r"C:\Gone\unins.exe".into());
    let results: Vec<DeadRegistryRemovalResult> = rbu_core::remove_dead_registry_entries(
        &[hostile],
        &RealFileSystem,
        &EmptyRegistry,
        writer.as_ref(),
        &FailingWriter,
        &temp.path().join("backups"),
    );
    assert_eq!(results.len(), 1);
    assert!(results[0].error.is_some());
    assert!(writer.deleted.lock().unwrap().is_empty());

    let mut dead = AppEntry::new("dead", "Demo", AppSource::Registry);
    dead.registry_key = Some(RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Dead",
    ));
    dead.uninstall_string = Some(r"C:\Gone\unins.exe".into());
    let results = rbu_core::remove_dead_registry_entries(
        &[dead],
        &RealFileSystem,
        &EmptyRegistry,
        writer.as_ref(),
        &FailingWriter,
        &temp.path().join("backups"),
    );
    assert!(writer.deleted.lock().unwrap().is_empty());
    assert!(results[0]
        .error
        .as_deref()
        .is_some_and(|error| error.contains("backup failed")));
}

struct NeverLauncher {
    launches: Mutex<usize>,
}

impl ProcessLauncher for NeverLauncher {
    fn launch(&self, _command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
        *self.launches.lock().unwrap() += 1;
        Err(RunnerError::launch("must not launch"))
    }
}

struct NeverControl;

impl ProcessControl for NeverControl {
    fn find_locking(&self, _path: &Path) -> Result<Vec<LockingProcess>, RunnerError> {
        Ok(Vec::new())
    }

    fn terminate(&self, _process: &LockingProcess) -> Result<(), RunnerError> {
        Ok(())
    }
}

#[test]
fn force_queue_refuses_hostile_install_locations_without_touching_anything() {
    let (temp, paths) = paths();
    let launcher = Arc::new(NeverLauncher {
        launches: Mutex::new(0),
    });
    let remover = Arc::new(SpyRemover::default());
    let registry_writer = Arc::new(SpyRegistryWriter::default());
    let deps = ForceDeps {
        launcher: launcher.clone(),
        process_control: Arc::new(NeverControl),
        registry: Arc::new(EmptyRegistry),
        registry_writer: registry_writer.clone(),
        fs: Arc::new(RealFileSystem),
        remover: remover.clone(),
        writer: Arc::new(FailingWriter),
        startup: None,
        paths,
        quarantine_store: None,
        quarantine_platform: None,
        quarantine_captures: None,
    };
    let app = app_at(r"C:\Windows");
    let options = ForceOptions {
        backup_root: Some(temp.path().join("backups")),
        ..ForceOptions::default()
    };
    let (queue, _events) = ForceQueue::new(vec![app.clone()], vec![app.clone()], options, deps);
    let summary = queue.run();
    assert_eq!(summary.results.len(), 1);
    assert_eq!(
        summary.results[0].status,
        rbu_core::QueueItemStatus::Skipped
    );
    assert_eq!(*launcher.launches.lock().unwrap(), 0);
    assert!(remover.calls.lock().unwrap().is_empty());
    assert!(registry_writer.deleted.lock().unwrap().is_empty());
}

#[test]
fn force_backup_failure_aborts_before_registry_or_file_removal() {
    let (temp, paths) = paths();
    let install = paths.program_files.as_ref().unwrap().join("Demo");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(install.join("app.exe"), b"MZ").unwrap();
    let key = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Demo",
    );
    let app = valid_uninstall_app(install, key);
    let launcher = Arc::new(NeverLauncher {
        launches: Mutex::new(0),
    });
    let remover = Arc::new(SpyRemover::default());
    let registry_writer = Arc::new(SpyRegistryWriter::default());
    let deps = ForceDeps {
        launcher: launcher.clone(),
        process_control: Arc::new(NeverControl),
        registry: Arc::new(EmptyRegistry),
        registry_writer: registry_writer.clone(),
        fs: Arc::new(RealFileSystem),
        remover: remover.clone(),
        writer: Arc::new(FailingWriter),
        startup: None,
        paths,
        quarantine_store: None,
        quarantine_platform: None,
        quarantine_captures: None,
    };
    let options = ForceOptions {
        backup_root: Some(temp.path().join("backups")),
        ..ForceOptions::default()
    };
    let (queue, _events) = ForceQueue::new(vec![app.clone()], vec![app], options, deps);
    let summary = queue.run();
    assert_eq!(summary.results.len(), 1);
    assert_eq!(summary.results[0].status, rbu_core::QueueItemStatus::Failed);
    assert!(summary.results[0]
        .message
        .as_deref()
        .is_some_and(|message| message.contains("backup failed")));
    assert_eq!(*launcher.launches.lock().unwrap(), 0);
    assert!(remover.calls.lock().unwrap().is_empty());
    assert!(registry_writer.deleted.lock().unwrap().is_empty());
}

#[derive(Default)]
struct FailingStartupStore {
    deletes: Mutex<usize>,
}

impl StartupStore for FailingStartupStore {
    fn entries(&self) -> StartupListing {
        StartupListing::default()
    }

    fn set_enabled(&self, _entry: &StartupEntry, _enabled: bool) -> Result<(), StartupError> {
        Ok(())
    }

    fn delete(&self, _entry: &StartupEntry) -> Result<(), StartupError> {
        *self.deletes.lock().unwrap() += 1;
        Err(StartupError::new(0, "backup failed"))
    }
}

#[test]
fn startup_deletion_reports_backup_failure_without_claiming_success() {
    let store = Arc::new(FailingStartupStore::default());
    let manager = StartupManager::new(store.clone());
    let entry = StartupEntry::new(
        "Demo",
        r"C:\Apps\Demo\demo.exe",
        StartupSource::Run,
        StartupScope::User,
        true,
        r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
    );
    let error = manager
        .delete(&entry, false)
        .expect_err("a failed backup must fail the delete");
    assert!(error.message.contains("backup failed"));
    assert_eq!(*store.deletes.lock().unwrap(), 1);
}
