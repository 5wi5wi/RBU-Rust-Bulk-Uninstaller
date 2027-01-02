//! Phase 3 integration tests. Every path lives under a TempDir; registry
//! writes and Recycle Bin calls are mocked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rbu_core::junk::{
    CleanupEngine, CleanupOptions, CleanupStatus, JunkKind, JunkScanDepth, JunkScanner,
};
use rbu_core::model::{AppEntry, AppSource};
use rbu_core::paths::SystemPaths;
use rbu_core::ports::{
    DeleteMode, FileRemover, FileWriter, RealFileSystem, RebootDeleteError, RebootDeleter,
    RegistryData, RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue,
    RegistryValueKind, RegistryView, RegistryWriter, RemoveError, RemoveOutcome, ShortcutError,
    ShortcutResolver,
};

#[derive(Default)]
struct MockRegistry {
    entries: Mutex<HashMap<RegistryKey, Vec<RegistryValue>>>,
}

impl MockRegistry {
    fn insert(&self, key: RegistryKey) {
        self.entries.lock().unwrap().insert(key, Vec::new());
    }
}

impl RegistryReader for MockRegistry {
    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        let prefix = format!("{}\\", key.path.to_lowercase());
        let mut names = Vec::new();
        for candidate in self.entries.lock().unwrap().keys() {
            if candidate.hive != key.hive || candidate.view != key.view {
                continue;
            }
            let path = candidate.path.to_lowercase();
            if let Some(rest) = path.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('\\') {
                    names.push(candidate.path.rsplit('\\').next().unwrap().to_string());
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .unwrap_or_default())
    }

    fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
        Ok(self.entries.lock().unwrap().contains_key(key))
    }
}

#[derive(Default)]
struct TestRegistryWriter {
    deleted: Mutex<Vec<RegistryKey>>,
}

impl RegistryWriter for TestRegistryWriter {
    fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        self.deleted.lock().unwrap().push(key.clone());
        Ok(())
    }
}

#[derive(Default)]
struct MemoryWriter {
    files: Mutex<HashMap<PathBuf, Vec<u8>>>,
}

impl FileWriter for MemoryWriter {
    fn verify_backup(&self, root: &Path, manifest: &[u8]) -> std::io::Result<()> {
        let files = self.files.lock().unwrap();
        assert_eq!(files[&root.join("manifest.json")], manifest);
        Ok(())
    }
    fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
        Ok(())
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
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
struct TestRemover {
    removed: Mutex<Vec<(PathBuf, DeleteMode)>>,
}

impl FileRemover for TestRemover {
    fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        let metadata =
            std::fs::metadata(path).map_err(|error| RemoveError::new(0, error.to_string()))?;
        if metadata.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        }
        .map_err(|error| RemoveError::new(0, error.to_string()))?;
        self.removed
            .lock()
            .unwrap()
            .push((path.to_path_buf(), mode));
        Ok(match mode {
            DeleteMode::RecycleBin => RemoveOutcome::Recycled,
            DeleteMode::Permanent => RemoveOutcome::PermanentlyDeleted,
        })
    }
}

/// Refuses every delete the way a running process holding the file would.
struct LockedRemover {
    code: i32,
}

impl FileRemover for LockedRemover {
    fn remove(&self, _path: &Path, _mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        Err(RemoveError::new(
            self.code,
            "the process cannot access the file because it is being used by another process",
        ))
    }
}

/// Simulates the target vanishing between the snapshot check and delete.
struct VanishRemover;

impl FileRemover for VanishRemover {
    fn remove(&self, path: &Path, _mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(path);
        } else {
            let _ = std::fs::remove_file(path);
        }
        Err(RemoveError::new(
            2,
            "the system cannot find the file specified",
        ))
    }
}

struct VanishRegistryWriter {
    registry: Arc<MockRegistry>,
}

impl RegistryWriter for VanishRegistryWriter {
    fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        self.registry.entries.lock().unwrap().remove(key);
        Err(RegistryError::new(
            2,
            "the system cannot find the file specified",
        ))
    }
}

struct DeniedRegistryWriter;

impl RegistryWriter for DeniedRegistryWriter {
    fn delete_tree(&self, _key: &RegistryKey) -> Result<(), RegistryError> {
        Err(RegistryError::new(5, "access is denied"))
    }
}

/// Recycle Bin refuses the locked tree, but a permanent delete still succeeds.
struct RecycleFailsPermanentSucceeds;

impl FileRemover for RecycleFailsPermanentSucceeds {
    fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        match mode {
            DeleteMode::RecycleBin => Err(RemoveError::new(
                32,
                "the process cannot access the file because it is being used by another process",
            )),
            DeleteMode::Permanent => {
                let metadata = std::fs::metadata(path)
                    .map_err(|error| RemoveError::new(0, error.to_string()))?;
                if metadata.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                }
                .map_err(|error| RemoveError::new(0, error.to_string()))?;
                Ok(RemoveOutcome::PermanentlyDeleted)
            }
        }
    }
}

#[derive(Default)]
struct TestRebootDeleter {
    scheduled: Mutex<Vec<PathBuf>>,
    /// Set to model an unelevated process, which Windows always refuses.
    blocked: bool,
}

impl RebootDeleter for TestRebootDeleter {
    fn schedule(&self, path: &Path) -> Result<(), RebootDeleteError> {
        if self.blocked {
            return Err(RebootDeleteError::elevation_required());
        }
        self.scheduled.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

struct TestShortcuts {
    targets: HashMap<PathBuf, PathBuf>,
}

impl ShortcutResolver for TestShortcuts {
    fn resolve(&self, shortcut: &Path) -> Result<PathBuf, ShortcutError> {
        self.targets
            .get(shortcut)
            .cloned()
            .ok_or_else(|| ShortcutError::new(1, "no test target"))
    }
}

fn app(install: &Path, registry_key: RegistryKey) -> AppEntry {
    let mut app = AppEntry::new("app:acme", "Acme Editor", AppSource::Registry);
    app.publisher = Some("Acme".into());
    app.install_location = Some(install.to_path_buf());
    app.registry_key = Some(registry_key);
    app
}

// SafetyEngine canonicalizes real candidates, so mocked app paths must use the
// same long-form root or GitHub's 8.3 TEMP path breaks overlap/score matching.
fn canonical_root(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap();
    let text = canonical.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        canonical
    }
}

fn fixture() -> (
    tempfile::TempDir,
    SystemPaths,
    AppEntry,
    Arc<RealFileSystem>,
    Arc<MockRegistry>,
    Arc<TestShortcuts>,
    PathBuf,
) {
    let temp = tempfile::TempDir::new().unwrap();
    let root = canonical_root(temp.path());
    let paths = SystemPaths::for_test(&root);
    let install = paths
        .program_files
        .as_ref()
        .unwrap()
        .join(r"Acme\Acme Editor");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(install.join("editor.exe"), b"exe").unwrap();

    let appdata = paths.appdata.as_ref().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&appdata).unwrap();
    std::fs::write(appdata.join("settings.bin"), b"data").unwrap();

    let shortcut = paths
        .start_menu_user
        .as_ref()
        .unwrap()
        .join("Acme Editor.lnk");
    std::fs::create_dir_all(shortcut.parent().unwrap()).unwrap();
    std::fs::write(&shortcut, b"lnk").unwrap();

    let registry_key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
    );
    let app = app(&install, registry_key.clone());
    let registry = Arc::new(MockRegistry::default());
    registry.insert(registry_key);

    let mut targets = HashMap::new();
    targets.insert(shortcut.clone(), install.join("editor.exe"));
    let shortcuts = Arc::new(TestShortcuts { targets });

    (
        temp,
        paths,
        app,
        Arc::new(RealFileSystem),
        registry,
        shortcuts,
        install,
    )
}

#[test]
fn leftover_scan_counts_nested_files_and_keeps_personal_data_opt_in() {
    let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
    let low = paths
        .user_profile
        .as_ref()
        .unwrap()
        .join(r"AppData\LocalLow\Acme Editor");
    for root in [&low, &install] {
        let folder = root.join("cache").join("nested");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("state.bin"), b"cache").unwrap();
    }
    let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
    let report = scanner.scan(&[app], &[]);
    let candidate = |path: &Path| {
        report
            .candidates
            .iter()
            .find(|c| c.path.as_deref() == Some(path))
            .unwrap()
    };
    assert_eq!(candidate(&install).file_count, Some(2));
    assert_eq!(candidate(&low).file_count, Some(1));
    assert!(!candidate(&low).selected_by_default);
    assert!(low.join(r"cache\nested\state.bin").is_file());
    assert!(report.candidates.iter().any(|c| c.kind.is_registry()));
}

#[test]
fn saved_data_stays_opt_in_across_duplicate_roots_and_unattended_cleanup() {
    let (_temp, paths, mut app, fs, registry, shortcuts, _) = fixture();
    let low = paths
        .user_profile
        .as_ref()
        .unwrap()
        .join(r"AppData\LocalLow\Acme Editor");
    let roaming = paths.appdata.as_ref().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&low).unwrap();
    std::fs::write(low.join("save.bin"), b"save").unwrap();
    app.install_location = Some(low.clone());
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let selected: Vec<_> = report
        .candidates
        .into_iter()
        .filter(|c| c.path.as_ref().is_some_and(|p| p == &low || p == &roaming))
        .collect();
    assert_eq!(selected.len(), 2);
    assert!(selected
        .iter()
        .all(|c| c.requires_review && !c.selected_by_default));
    let remover = Arc::new(TestRemover::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        remover.clone(),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions::default(),
    );
    let results = engine.run(&selected, &[app], &[]);
    assert_eq!(results.results.len(), 2);
    assert!(remover.removed.lock().unwrap().is_empty());
    assert!(low.join("save.bin").exists());
    assert!(roaming.join("settings.bin").exists());
}

#[test]
fn checked_branches_leave_unchecked_siblings_and_ancestors_intact() {
    use rbu_core::junk::{FolderSelection, Mark};
    let (_temp, paths, app, fs, registry, shortcuts, _) = fixture();
    let root = paths.appdata.as_ref().unwrap().join("Acme Editor");
    let nested = root.join("profile");
    let logs = nested.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("old.log"), b"log").unwrap();
    std::fs::write(nested.join("keep.bin"), b"mine").unwrap();
    std::fs::write(nested.join("remove.bin"), b"junk").unwrap();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let apps = [app];
    let candidate = scanner
        .scan(&apps, &[])
        .candidates
        .into_iter()
        .find(|c| c.path.as_ref() == Some(&root))
        .unwrap();
    let tree = candidate.contents.clone().unwrap();
    let pos = |name: &str| tree.entries.iter().position(|e| e.name == name).unwrap();
    let mut pick = FolderSelection::new(tree.clone(), true);
    pick.toggle(pos("profile"));
    assert_eq!(pick.mark(pos("old.log")), Mark::None);
    pick.toggle(pos("profile"));
    pick.toggle(pos("keep.bin"));
    assert_eq!(pick.mark(pos("profile")), Mark::Mixed);
    let partial: std::collections::BTreeMap<_, _> = [(
        candidate.id.clone(),
        rbu_core::junk::CleanupChoice::Only(pick),
    )]
    .into();
    let candidates = [candidate];
    let remover = Arc::new(TestRemover::default());
    let make = |reboot, remove: Arc<dyn FileRemover>| {
        CleanupEngine::new(
            fs.clone(),
            registry.clone(),
            Arc::new(TestRegistryWriter::default()),
            remove,
            Arc::new(MemoryWriter::default()),
            paths.clone(),
            CleanupOptions {
                reviewed_user_data: true,
                delete_on_reboot: reboot,
                ..CleanupOptions::default()
            },
        )
    };
    let mut overlap = candidates[0].clone();
    overlap.id = "nested".into();
    overlap.path = Some(nested.clone());
    let overlapping = [candidates[0].clone(), overlap];
    let mut both: std::collections::BTreeMap<_, _> = partial.clone();
    both.insert("nested".to_owned(), rbu_core::junk::CleanupChoice::Whole);
    let refused = make(false, remover.clone()).run_reviewed(&overlapping, &apps, &[], &both);
    assert_eq!(refused.results.len(), 2);
    assert!(refused
        .results
        .iter()
        .all(|r| r.status == CleanupStatus::Skipped && r.message.contains("contains")));
    let outer = [(
        candidates[0].id.clone(),
        rbu_core::junk::CleanupChoice::Whole,
    )]
    .into();
    let refused = make(false, remover.clone()).run_reviewed(&overlapping, &apps, &[], &outer);
    assert_eq!(refused.results[0].status, CleanupStatus::Skipped);
    let reboot = make(true, remover.clone()).run_reviewed(&candidates, &apps, &[], &partial);
    assert_eq!(reboot.results[0].status, CleanupStatus::Skipped);
    let locked = make(false, Arc::new(LockedRemover { code: 32 })).run_reviewed(
        &candidates,
        &apps,
        &[],
        &partial,
    );
    assert!(locked.locked_paths.is_empty());
    assert!(
        locked
            .results
            .iter()
            .all(|r| r.status == CleanupStatus::Failed),
        "{locked:?}"
    );
    assert!(remover.removed.lock().unwrap().is_empty());
    let result = make(false, remover.clone()).run_reviewed(&candidates, &apps, &[], &partial);
    assert!(
        result
            .results
            .iter()
            .all(|r| r.status == CleanupStatus::Recycled),
        "{result:?}"
    );
    assert_eq!(std::fs::read(nested.join("keep.bin")).unwrap(), b"mine");
    assert!(!nested.join("remove.bin").exists());
    assert!(!logs.exists());
    assert!(!root.join("settings.bin").exists());
    let requests = remover.removed.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests
        .iter()
        .all(|(p, mode)| p != &root && p != &nested && *mode == DeleteMode::RecycleBin));
}

#[test]
fn nested_whole_folders_recycle_once_and_refuse_a_changed_parent() {
    use rbu_core::junk::CleanupChoice;
    for changed in [false, true] {
        let (_temp, paths, app, fs, registry, shortcuts, _) = fixture();
        let root = paths.appdata.as_ref().unwrap().join("Acme Editor");
        let child = root.join("Acme Editor");
        std::fs::create_dir_all(&child).unwrap();
        std::fs::write(child.join("app.exe"), b"exe").unwrap();
        let mut inner_app = app.clone();
        inner_app.install_location = Some(child.clone());
        let apps = [inner_app];
        let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
        let candidates: Vec<_> = scanner
            .scan(&apps, &[])
            .candidates
            .into_iter()
            .filter(|c| c.path.as_ref().is_some_and(|p| p == &root || p == &child))
            .collect();
        assert_eq!(candidates.len(), 2);
        let choices = candidates
            .iter()
            .map(|c| (c.id.clone(), CleanupChoice::Whole))
            .collect();
        let remover = Arc::new(TestRemover::default());
        let engine = CleanupEngine::new(
            fs,
            registry,
            Arc::new(TestRegistryWriter::default()),
            remover.clone(),
            Arc::new(MemoryWriter::default()),
            paths,
            CleanupOptions {
                reviewed_user_data: true,
                ..CleanupOptions::default()
            },
        );
        if changed {
            std::fs::write(root.join("new.txt"), b"keep").unwrap();
        }
        let report = engine.run_reviewed(&candidates, &apps, &[], &choices);
        let calls = remover.removed.lock().unwrap();
        if changed {
            assert!(calls.is_empty());
            assert!(root.join("new.txt").exists() && child.exists());
        } else {
            assert_eq!(*calls, vec![(root, DeleteMode::RecycleBin)], "{report:?}");
            assert_eq!(report.results.len(), 1);
            assert!(report.results[0].display.contains("including"));
        }
    }
}

#[test]
fn partial_selection_rejects_unreviewed_changes() {
    let (_temp, paths, app, fs, registry, shortcuts, _) = fixture();
    let root = paths.appdata.as_ref().unwrap().join("Acme Editor");
    let file = root.join("remove.txt");
    std::fs::write(&file, b"abc").unwrap();
    let apps = [app];
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let remover = Arc::new(TestRemover::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        remover.clone(),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            reviewed_user_data: true,
            ..CleanupOptions::default()
        },
    );
    for change in 0..3 {
        let c = scanner
            .scan(&apps, &[])
            .candidates
            .into_iter()
            .find(|c| c.path.as_ref() == Some(&root))
            .unwrap();
        let tree = c.contents.clone().unwrap();
        let mut pick = rbu_core::junk::FolderSelection::new(tree.clone(), false);
        pick.toggle(
            tree.entries
                .iter()
                .position(|e| e.name == "remove.txt")
                .unwrap(),
        );
        match change {
            0 => std::fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000))
                .unwrap(),
            1 => std::fs::write(&file, b"updated").unwrap(),
            _ => std::fs::write(root.join("new.txt"), b"new").unwrap(),
        }
        let partial = [(c.id.clone(), rbu_core::junk::CleanupChoice::Only(pick))].into();
        let result = engine.run_reviewed(&[c], &apps, &[], &partial);
        assert_eq!(result.results[0].status, CleanupStatus::Skipped);
        assert!(remover.removed.lock().unwrap().is_empty());
        assert!(file.exists() && root.join("settings.bin").exists());
    }
}

#[test]
fn scanner_finds_reversible_leftovers_and_blocks_shared_installs() {
    let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
    let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let kinds: Vec<_> = report
        .candidates
        .iter()
        .map(|candidate| candidate.kind)
        .collect();
    assert!(kinds.contains(&JunkKind::InstallDirectory));
    assert!(kinds.contains(&JunkKind::AppDataDirectory));
    assert!(kinds.contains(&JunkKind::StartMenuShortcut));
    assert!(kinds.contains(&JunkKind::UninstallRegistryKey));
    assert!(report
        .candidates
        .iter()
        .filter(|candidate| candidate.kind != JunkKind::StartMenuShortcut)
        .all(|candidate| !candidate.selected_by_default
            || candidate.confidence >= rbu_core::ConfidenceLevel::Good));

    let mut still_installed = AppEntry::new("app:other", "Other", AppSource::Registry);
    still_installed.install_location = Some(install);
    let report = scanner.scan(std::slice::from_ref(&app), &[still_installed]);
    let install_candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::InstallDirectory)
        .unwrap();
    assert!(!install_candidate.selected_by_default);
    assert!(install_candidate
        .reasons
        .iter()
        .any(|reason| reason.contains("overlaps still-installed")));
}

#[test]
fn scanner_skips_windows_features_and_updates_leftovers() {
    let (_temp, paths, base_app, fs, registry, shortcuts, install) = fixture();
    for source in [AppSource::WindowsFeature, AppSource::WindowsUpdate] {
        let mut app = base_app.clone();
        app.source = source;
        app.install_location = Some(install.clone());
        let scanner = JunkScanner::new(
            fs.clone(),
            registry.clone(),
            shortcuts.clone(),
            paths.clone(),
        );
        let report = scanner.scan(std::slice::from_ref(&app), &[]);
        assert!(
            report.candidates.is_empty(),
            "{source:?} must never scan filesystem or registry leftovers"
        );
        assert!(
            report
                .failures
                .iter()
                .any(|failure| failure.message.contains("leftover scan skipped")),
            "{source:?} must explain why the leftover scan was skipped"
        );
    }
}

#[test]
fn nested_streamrift_app_key_is_publisher_heuristic_and_not_auto_selected() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = SystemPaths::for_test(&canonical_root(temp.path()));
    let mut app = AppEntry::new("app:streamrift", "StreamRift", AppSource::Registry);
    app.publisher = Some("StreamRift Inc".into());
    let key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\streamrift\StreamRift",
    );
    let registry = Arc::new(MockRegistry::default());
    registry.insert(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\streamrift",
    ));
    registry.insert(key.clone());
    let scanner = JunkScanner::new(
        Arc::new(RealFileSystem),
        registry,
        Arc::new(TestShortcuts {
            targets: HashMap::new(),
        }),
        paths,
    );

    let report = scanner.scan(&[app], &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.registry_key.as_ref() == Some(&key))
        .expect("the exact nested app registry key must be discovered");

    assert_eq!(candidate.kind, JunkKind::AppRegistryKey);
    assert_eq!(candidate.confidence, rbu_core::ConfidenceLevel::Good);
    assert!(!candidate.hard_blocked);
    assert!(!candidate.selected_by_default);
    assert!(
        candidate.match_reason.contains("publisher"),
        "{:?}",
        candidate.match_reason
    );
}

#[test]
fn cleanup_writes_utf16_backup_before_deleting() {
    let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let backup_root = _temp.path().join("backup");
    let registry_writer = Arc::new(TestRegistryWriter::default());
    let remover = Arc::new(TestRemover::default());
    let writer = Arc::new(MemoryWriter::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        registry_writer.clone(),
        remover.clone(),
        writer.clone(),
        paths,
        CleanupOptions {
            backup_root: Some(backup_root.clone()),
            ..CleanupOptions::default()
        },
    );

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);
    assert!(!cleaned.aborted);
    assert_eq!(registry_writer.deleted.lock().unwrap().len(), 1);
    assert!(remover
        .removed
        .lock()
        .unwrap()
        .iter()
        .any(|(path, _)| path == &install));
    assert!(!install.exists());

    let files = writer.files.lock().unwrap();
    let reg = files
        .iter()
        .find(|(path, _)| path.extension().is_some_and(|extension| extension == "reg"))
        .expect("reg backup");
    assert_eq!(&reg.1[..2], &[0xff, 0xfe]);
    assert!(files
        .keys()
        .any(|path| path.file_name().is_some_and(|name| name == "manifest.json")));
}

#[test]
fn startup_folder_scan_is_exact_unchecked_and_snapshot_bound() {
    let (_temp, paths, _, fs, registry, shortcuts, _) = fixture();
    let root = paths.program_data.clone().unwrap();
    let dir = root.join("Demo-Startup-Production");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Demo.StartupLauncher.exe"), b"exe").unwrap();
    std::fs::write(dir.join("Demo.StartupLauncher.log"), b"log").unwrap();
    let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
    let scan = || scanner.scan_related_data("Demo", &[], None).unwrap().1;
    let found = scan();
    assert_eq!(found.candidates.len(), 1);
    let item = &found.candidates[0];
    assert_eq!(item.path.as_ref(), Some(&dir));
    assert_eq!(item.file_count, Some(2));
    assert_eq!(item.size_bytes, Some(6));
    assert!(item.requires_review && !item.hard_blocked && !item.selected_by_default);
    std::fs::write(dir.join("unrelated.txt"), b"new data").unwrap();
    assert!(scan().candidates.is_empty());
    assert_eq!(scan().failures.len(), 1);
}

#[test]
fn related_folders_require_product_boundaries_and_dedicated_contents() {
    let (_temp, paths, mut app, fs, registry, shortcuts, _) = fixture();
    let local = paths.local_appdata.clone().unwrap();
    let public = paths.public_root.clone().unwrap();
    let shared = paths.program_data.clone().unwrap();
    let add = |dir: &std::path::Path, file: &str| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(file), b"x").unwrap();
    };
    add(&local.join(".Nova Notes.backups"), "user.db");
    add(&local.join("nova notes app.exe"), "settings");
    add(&local.join(".Nova Notes Plus.backups"), "user.db");
    add(&local.join("Nova Notes projects"), "user.txt");
    add(&public.join("Nova Notes"), "Nova Notes.Launcher.exe");
    add(&public.join("Nova Notes"), "Nova Notes.Launcher.log");
    add(
        &shared.join("Nova Notes-Startup-S-1-5-21-7"),
        "Nova Notes.StartupLauncher.exe",
    );
    add(
        &shared.join("Nova Notes-Startup-S-1-5-21-8"),
        "Nova Notes.StartupLauncher.exe",
    );
    add(&shared.join("Nova Notes-Launcher"), "Other.Launcher.exe");
    add(&shared.join("Nova Notes"), "Nova Notes.exe");
    add(
        &shared.join("SquirrelMachineInstalls"),
        "Nova Notes.Launcher.exe",
    );
    let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
    let scan = || {
        scanner
            .scan_related_data("Nova Notes", &[], Some("S-1-5-21-7"))
            .unwrap()
            .1
    };
    let items = scan().candidates;
    assert_eq!(items.len(), 4, "{items:?}");
    assert!(items
        .iter()
        .all(|c| c.requires_review && !c.selected_by_default && !c.hard_blocked));
    assert_eq!(items.iter().filter(|c| c.public_launcher).count(), 1);
    assert_eq!(items.iter().filter(|c| c.is_backup_folder()).count(), 1);
    assert!(items.iter().any(|c| c
        .path
        .as_ref()
        .unwrap()
        .ends_with("Nova Notes-Startup-S-1-5-21-7")));
    add(&public.join("Nova Notes").join("private"), "notes.db");
    assert!(!scan().candidates.iter().any(|c| c.public_launcher));
    app.display_name = "Nova Notes".into();
    assert!(scanner
        .scan_related_data("Nova Notes", &[app], None)
        .is_err());
}

#[test]
fn removed_name_search_is_exact_guarded_and_never_preselected() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let local = paths.local_appdata.as_ref().unwrap().join("acme editor");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("app.dll"), b"lib").unwrap();
    let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
    for query in [
        "",
        r"..\x",
        "..",
        "*",
        r"C:\Users",
        "Packages",
        "npm-cache",
        "microsoft",
    ] {
        assert!(scanner.scan_removed_data(query, &[]).is_err(), "{query}");
    }
    assert!(scanner
        .scan_removed_data("Acme-Editor", std::slice::from_ref(&app))
        .is_err());
    assert!(scanner
        .scan_removed_data("Acme", &[])
        .unwrap()
        .1
        .candidates
        .is_empty());
    let mut installed = app.clone();
    installed.display_name = "Microsoft Visual Studio Code (User)".into();
    assert!(scanner
        .scan_removed_data("Code", std::slice::from_ref(&installed))
        .is_err());
    installed.display_name = "Example IDE".into();
    installed.display_icon = Some(r#""C:\Apps\Vendor\Code.exe",0"#.into());
    assert!(scanner.scan_removed_data("Code", &[installed]).is_err());
    let scan = || scanner.scan_removed_data("Acme Editor", &[]).unwrap().1;
    let found = scan();
    assert_eq!(found.candidates.len(), 2);
    assert!(found.candidates.iter().all(|c| c.requires_review
        && !c.selected_by_default
        && !c.hard_blocked
        && c.kind == JunkKind::AppDataDirectory));
    let candidate = found
        .candidates
        .iter()
        .find(|c| c.path.as_ref() == Some(&local))
        .unwrap();
    assert_eq!(
        candidate.confidence,
        rbu_core::ConfidenceLevel::Questionable
    );
    assert_eq!(candidate.size_bytes, Some(3));
    assert!(candidate.reasons[0].contains("1 DLL"));
    assert_eq!(found, scan());
    std::fs::write(local.join("new.bin"), b"x").unwrap();
    assert!(!scan().candidates.contains(candidate));
    std::fs::write(local.join("driver.sys"), b"x").unwrap();
    assert!(scan()
        .candidates
        .iter()
        .any(|c| c.confidence == rbu_core::ConfidenceLevel::Bad));
}

#[test]
fn appdata_install_dlls_still_require_review_without_a_false_binary_warning() {
    let (_temp, paths, mut app, fs, registry, shortcuts, _install) = fixture();
    let folder = paths.appdata.as_ref().unwrap().join("Acme Editor");
    app.install_location = Some(folder.clone());
    std::fs::write(folder.join("app.dll"), b"abc").unwrap();
    let report = JunkScanner::new(fs, registry, shortcuts, paths).scan(&[app], &[]);
    let matched: Vec<_> = report
        .candidates
        .iter()
        .filter(|c| c.path.as_ref() == Some(&folder))
        .collect();
    assert_eq!(matched.len(), 1);
    assert!(matched[0].requires_review && !matched[0].selected_by_default);
    assert!(matched[0].confidence >= rbu_core::ConfidenceLevel::Good);
}

#[test]
fn bad_rated_leftover_requires_explicit_unlock_and_hard_blocks_still_win() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let appdata = paths.appdata.as_ref().unwrap().join("Acme Editor");
    std::fs::write(appdata.join("driver.sys"), b"sys").unwrap();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let risky = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::AppDataDirectory)
        .expect("appdata candidate");
    assert_eq!(risky.confidence, rbu_core::ConfidenceLevel::Bad);
    assert!(!risky.hard_blocked);
    assert!(risky.requires_review && !risky.selected_by_default);
    assert_eq!((risky.file_count, risky.size_bytes), (Some(2), Some(7)));
    assert!(risky.reasons.iter().any(|r| r.contains("matches the app")));
    assert!(risky.reasons.iter().any(|r| r.contains("1 SYS file")));
    assert!(risky.reasons.iter().any(|r| r.contains("personal data")));

    let engine = |allow_risky| {
        let remover = Arc::new(TestRemover::default());
        let cleanup = CleanupEngine::new(
            fs.clone(),
            registry.clone(),
            Arc::new(TestRegistryWriter::default()),
            remover.clone(),
            Arc::new(MemoryWriter::default()),
            paths.clone(),
            CleanupOptions {
                min_confidence: rbu_core::ConfidenceLevel::Bad,
                allow_questionable: true,
                allow_risky,
                reviewed_user_data: true,
                backup_root: Some(_temp.path().join("backup")),
                ..CleanupOptions::default()
            },
        );
        (cleanup, remover)
    };

    let (cleanup, remover) = engine(false);
    let refused = cleanup.run(std::slice::from_ref(risky), std::slice::from_ref(&app), &[]);
    assert!(refused
        .results
        .iter()
        .any(|result| result.status == CleanupStatus::Skipped
            && result.message.contains("explicit unlock")));
    assert!(remover.removed.lock().unwrap().is_empty());
    assert!(appdata.exists());

    let (cleanup, remover) = engine(true);
    let cleaned = cleanup.run(std::slice::from_ref(risky), std::slice::from_ref(&app), &[]);
    assert!(cleaned
        .results
        .iter()
        .any(|result| result.status == CleanupStatus::Recycled));
    assert!(!remover.removed.lock().unwrap().is_empty());
    assert!(!appdata.exists());
}

#[test]
fn backup_failure_aborts_with_zero_deletions() {
    let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let registry_writer = Arc::new(TestRegistryWriter::default());
    let remover = Arc::new(TestRemover::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        registry_writer.clone(),
        remover.clone(),
        Arc::new(FailingWriter),
        paths,
        CleanupOptions {
            backup_root: Some(_temp.path().join("backup")),
            ..CleanupOptions::default()
        },
    );
    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);
    assert!(cleaned.aborted);
    assert!(registry_writer.deleted.lock().unwrap().is_empty());
    assert!(remover.removed.lock().unwrap().is_empty());
    assert!(install.exists());
}

#[test]
fn empty_publisher_folder_is_reported() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = SystemPaths::for_test(temp.path());
    let publisher = paths.program_files.as_ref().unwrap().join("Acme");
    std::fs::create_dir_all(&publisher).unwrap();
    let install = publisher.join("Gone");
    let registry_key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Gone",
    );
    let app = app(&install, registry_key);
    let registry = Arc::new(MockRegistry::default());
    let scanner = JunkScanner::new(
        Arc::new(RealFileSystem),
        registry,
        Arc::new(TestShortcuts {
            targets: HashMap::new(),
        }),
        paths,
    );
    let report = scanner.scan(&[app], &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::PublisherDirectory)
        .expect("publisher folder");
    assert_eq!(candidate.confidence, rbu_core::ConfidenceLevel::Good);
    assert!(!candidate.selected_by_default);
    assert!(
        candidate.match_reason.contains("shared publisher"),
        "{:?}",
        candidate.match_reason
    );
}

#[test]
fn registry_value_kinds_are_untouched_by_mock() {
    let value = RegistryValue::new(
        "Path",
        RegistryValueKind::String,
        RegistryData::String("x".into()),
    );
    assert_eq!(value.as_str(), Some("x"));
}

#[test]
fn versioned_display_name_discovers_plain_registry_key() {
    // The uninstall entry says "7-Zip 24.08 (x64)" while settings live under
    // HKCU\Software\7-Zip. Discovery must propose it and safety must allow it.
    let temp = tempfile::TempDir::new().unwrap();
    let paths = SystemPaths::for_test(temp.path());
    let install = paths.program_files.as_ref().unwrap().join("7-Zip");
    std::fs::create_dir_all(&install).unwrap();
    let mut app = AppEntry::new("7zip", "7-Zip 24.08 (x64)", AppSource::Registry);
    app.publisher = Some("Igor Pavlov".into());
    app.install_location = Some(install);

    let registry = Arc::new(MockRegistry::default());
    registry.insert(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\7-Zip",
    ));

    let scanner = JunkScanner::new(
        Arc::new(RealFileSystem),
        registry,
        Arc::new(TestShortcuts {
            targets: HashMap::new(),
        }),
        paths,
    );
    let report = scanner.scan(&[app], &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::AppRegistryKey)
        .expect("HKCU\\Software\\7-Zip should be a leftover candidate");
    assert!(
        !candidate.selected_by_default && !candidate.exact_auto_select,
        "a version-stripped registry name is a heuristic, not an exact key"
    );
    assert!(
        candidate.match_reason.contains("matches"),
        "{}",
        candidate.match_reason
    );
}

// --- Reboot-scheduled deletion fallback -------------------------------------

use rbu_core::junk::JunkCandidate;
use rbu_core::safety::ConfidenceLevel;

fn locked_engine(
    temp: &tempfile::TempDir,
    paths: SystemPaths,
    registry: Arc<MockRegistry>,
    code: i32,
    delete_on_reboot: bool,
) -> (CleanupEngine, Arc<TestRebootDeleter>) {
    let deleter = Arc::new(TestRebootDeleter::default());
    let engine = CleanupEngine::new(
        Arc::new(RealFileSystem),
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(LockedRemover { code }),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            delete_on_reboot,
            ..CleanupOptions::default()
        },
    )
    .with_reboot_deleter(deleter.clone());
    (engine, deleter)
}

#[test]
fn reboot_scheduling_is_off_by_default() {
    assert!(
        !CleanupOptions::default().delete_on_reboot,
        "a default cleanup run must never queue a delete for the next reboot"
    );
}

#[test]
fn locked_leftovers_are_reported_but_not_scheduled_without_opt_in() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs, registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let (engine, deleter) = locked_engine(&temp, paths, registry, 32, false);

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(!cleaned.reboot_recommended());
    assert_eq!(cleaned.scheduled_on_reboot(), 0);
    assert!(
        !cleaned.locked_paths.is_empty(),
        "permanent cleanup must still name what a lock kept alive"
    );
    assert!(cleaned
        .results
        .iter()
        .all(|result| result.status != CleanupStatus::ScheduledOnReboot));
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn opting_in_schedules_locked_leftovers_depth_first() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs, registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let (engine, deleter) = locked_engine(&temp, paths, registry, 32, true);

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    let scheduled = cleaned
        .results
        .iter()
        .filter(|result| result.status == CleanupStatus::ScheduledOnReboot)
        .count();
    assert!(
        scheduled > 0,
        "locked leftovers should be queued: {cleaned:?}"
    );
    assert_eq!(cleaned.scheduled_on_reboot(), scheduled);
    assert!(cleaned.reboot_recommended());
    assert!(cleaned
        .results
        .iter()
        .filter(|result| result.status == CleanupStatus::ScheduledOnReboot)
        .all(|result| result.status != CleanupStatus::Cleaned
            && result.status != CleanupStatus::Failed));
    let summary = cleaned.summary();
    assert_eq!(summary.scheduled_on_reboot.count, scheduled);
    assert!(summary.scheduled_on_reboot.reboot_recommended);
    assert!(!summary.scheduled_on_reboot.paths.is_empty());
    assert_eq!(
        summary.scheduled_on_reboot.paths,
        cleaned.scheduled_on_reboot_paths()
    );

    let queued = deleter.scheduled.lock().unwrap();
    let position = |needle: &str| queued.iter().position(|path| path.ends_with(needle));
    let file = position("editor.exe").expect("the locked file is queued");
    let directory = position("Acme Editor").expect("its folder is queued");
    assert!(
        file < directory,
        "MoveFileExW only removes an empty directory, so the child must be queued first: {queued:?}"
    );
}

#[test]
fn a_non_lock_failure_never_triggers_the_reboot_fallback() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs, registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    // 2 = ERROR_FILE_NOT_FOUND: an ordinary failure, not a held file.
    let (engine, deleter) = locked_engine(&temp, paths, registry, 2, true);

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(!cleaned.reboot_recommended());
    assert!(cleaned.locked_paths.is_empty());
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn a_safety_blocked_candidate_is_never_scheduled_for_reboot() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = SystemPaths::for_test(&canonical_root(temp.path()));
    let program_files = paths.program_files.clone().unwrap();
    let app = AppEntry::new("app:acme", "Acme Editor", AppSource::Registry);
    let candidate = JunkCandidate {
        id: "junk:program-files".into(),
        app_ids: vec![app.id.clone()],
        kind: JunkKind::InstallDirectory,
        path: Some(program_files.clone()),
        registry_key: None,
        target: None,
        display: program_files.display().to_string(),
        size_bytes: None,
        file_count: None,
        contents: None,
        requires_review: false,
        public_launcher: false,
        registration: None,
        curated: None,
        confidence: ConfidenceLevel::Good,
        match_reason: "Exact install directory of Acme Editor.".into(),
        exact_auto_select: true,
        hard_blocked: false,
        reasons: vec!["test fixture".into()],
        selected_by_default: true,
        manual_only: false,
        reparse_point: false,
    };
    let (engine, deleter) =
        locked_engine(&temp, paths, Arc::new(MockRegistry::default()), 32, true);

    let cleaned = engine.run(&[candidate], std::slice::from_ref(&app), &[]);

    assert!(!cleaned.reboot_recommended());
    assert!(
        cleaned
            .results
            .iter()
            .any(|result| result.status == CleanupStatus::Skipped
                && result.message.contains("safety blocked")),
        "SafetyEngine must win over the reboot opt-in: {cleaned:?}"
    );
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn an_unelevated_process_reports_the_missing_administrator_rights() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs, registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let deleter = Arc::new(TestRebootDeleter {
        scheduled: Mutex::new(Vec::new()),
        blocked: true,
    });
    let engine = CleanupEngine::new(
        Arc::new(RealFileSystem),
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(LockedRemover { code: 32 }),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            delete_on_reboot: true,
            ..CleanupOptions::default()
        },
    )
    .with_reboot_deleter(deleter.clone());

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(!cleaned.reboot_recommended());
    assert!(
        cleaned
            .results
            .iter()
            .any(|result| result.status == CleanupStatus::Failed
                && result.message
                    == "Locked by another process — restart RBU as Administrator to schedule removal on next reboot"),
        "the typed elevation error must reach the user: {cleaned:?}"
    );
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[derive(Default)]
struct DemoTasks(Mutex<bool>);
impl rbu_core::junk::TaskFolders for DemoTasks {
    fn is_empty(&self, name: &str) -> Result<bool, String> {
        Ok(name == "Demo" && !*self.0.lock().unwrap())
    }
    fn remove_empty(&self, name: &str) -> Result<(), String> {
        assert_eq!(name, "Demo");
        *self.0.lock().unwrap() = true;
        Ok(())
    }
}

fn user_key(path: &str) -> RegistryKey {
    RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, path)
}

fn reg_string(name: &str, path: &str) -> RegistryValue {
    RegistryValue::new(
        name,
        RegistryValueKind::String,
        RegistryData::String(path.into()),
    )
}

#[test]
fn registrations_are_product_specific_empty_or_provably_stale() {
    let (_tmp, paths, _, fs, reg, shortcuts, _) = fixture();
    let scanner = JunkScanner::new(fs, reg.clone(), shortcuts, paths);
    let registered = user_key(r"Software\RegisteredApplications");
    let package = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages\Vendor.Demo_1.2.3.4_x64__vendor\Demo\Capabilities";
    let expanded = RegistryValue::new(
        "expanded",
        RegistryValueKind::ExpandString,
        RegistryData::String(package.into()),
    );
    reg.entries.lock().unwrap().insert(
        registered,
        vec![
            reg_string("old", package),
            reg_string("other", &package.replace("Vendor.Demo", "Demo.Editor")),
            reg_string("live", r"Software\Demo\Capabilities"),
            reg_string("control", r"Software\Demo Pro\Capabilities"),
            reg_string("bad", r"Software\..\Demo\Capabilities"),
            expanded,
        ],
    );
    let empty = user_key(r"Software\Demo-Production");
    let protocol = user_key(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\demo");
    reg.insert(user_key(r"Software\Demo\Capabilities"));
    reg.insert(user_key(r"Software\Demo"));
    reg.insert(empty.clone());
    reg.insert(protocol.clone());
    let scan = |name: &str, apps: &[AppEntry]| {
        let mut report = rbu_core::JunkReport::default();
        let app = AppEntry::new("id", name, AppSource::Orphaned);
        scanner.scan_registrations(&app, apps, &DemoTasks::default(), &mut report);
        assert!(report.failures.is_empty());
        report.candidates
    };
    let found = scan("Demo", &[]);
    assert_eq!(found.len(), 4);
    assert_eq!(
        found
            .iter()
            .filter(|c| c.kind == JunkKind::RegisteredApplication)
            .count(),
        1
    );
    assert!(found.iter().any(|c| c.display.ends_with("old")));
    assert!(found
        .iter()
        .all(|c| c.requires_review && !c.selected_by_default && c.registry_key.is_none()));
    let installed = AppEntry::new(
        "appx:Vendor.Demo_3.0.0.0_x64__vendor",
        "Localized name",
        AppSource::AppX,
    );
    assert!(scan("Demo", &[installed]).is_empty());
    for name in [
        "Microsoft",
        "Classes",
        "RegisteredApplications",
        r"Demo\Other",
        "Demo.",
        "..",
        "Windows",
    ] {
        reg.insert(user_key(&format!(r"Software\{name}")));
        assert!(scan(name, &[]).is_empty());
    }
    reg.insert(user_key(r"Software\Classes\demo"));
    reg.insert(user_key(package));
    reg.entries
        .lock()
        .unwrap()
        .insert(empty, vec![reg_string("", "default")]);
    let found = scan("Demo", &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, JunkKind::TaskFolder);
}

impl RegistryWriter for MockRegistry {
    fn delete_tree(&self, _: &RegistryKey) -> Result<(), RegistryError> {
        panic!("never delete shared trees")
    }
    fn delete_empty_key(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        assert!(self.entries.lock().unwrap().remove(key).unwrap().is_empty());
        Ok(())
    }
    fn delete_matching_value(
        &self,
        key: &RegistryKey,
        v: &RegistryValue,
    ) -> Result<(), RegistryError> {
        self.entries
            .lock()
            .unwrap()
            .get_mut(key)
            .unwrap()
            .retain(|other| other != v);
        Ok(())
    }
}

#[test]
fn reviewed_registration_cleanup_is_narrow_and_aborts_on_backup_failure() {
    let (_tmp, paths, _, fs, reg, shortcuts, _) = fixture();
    let scanner = JunkScanner::new(fs.clone(), reg.clone(), shortcuts, paths.clone());
    let tasks = Arc::new(DemoTasks::default());
    let registered = user_key(r"Software\RegisteredApplications");
    let stale = reg_string("demo", r"Software\Demo\Capabilities");
    let other = reg_string("Other", r"Software\Other\Capabilities");
    let key = user_key(r"Software\Demo-Production");
    reg.insert(key.clone());
    reg.entries
        .lock()
        .unwrap()
        .insert(registered.clone(), vec![stale, other.clone()]);
    let app = AppEntry::new("id", "Demo", AppSource::Orphaned);
    let mut report = rbu_core::JunkReport::default();
    scanner.scan_registrations(&app, &[], tasks.as_ref(), &mut report);
    assert_eq!(report.candidates.len(), 3);
    let run = |writer: Arc<dyn FileWriter>, remaining: &[AppEntry]| {
        let opts = CleanupOptions {
            min_confidence: rbu_core::ConfidenceLevel::Questionable,
            allow_questionable: true,
            reviewed_user_data: true,
            backup_root: Some(PathBuf::from("backups")),
            ..Default::default()
        };
        CleanupEngine::new(
            fs.clone(),
            reg.clone(),
            reg.clone(),
            Arc::new(TestRemover::default()),
            writer,
            paths.clone(),
            opts,
        )
        .with_task_folders(tasks.clone())
        .run(&report.candidates, std::slice::from_ref(&app), remaining)
    };
    let writer = Arc::new(MemoryWriter::default());
    assert!(run(writer.clone(), std::slice::from_ref(&app))
        .results
        .iter()
        .all(|r| r.status == CleanupStatus::Skipped));
    assert!(run(Arc::new(FailingWriter), &[]).aborted);
    assert!(!*tasks.0.lock().unwrap());
    assert_eq!(reg.values(&registered).unwrap().len(), 2);
    assert!(reg.key_exists(&key).unwrap());
    // A key acquiring a child between review and cleanup must survive.
    reg.insert(key.child("New"));
    let done = run(writer.clone(), &[]);
    assert!(reg.key_exists(&key).unwrap());
    assert_eq!(
        done.results
            .iter()
            .filter(|r| r.status == CleanupStatus::Cleaned)
            .count(),
        2
    );
    assert_eq!(reg.values(&registered).unwrap(), vec![other]);
    let files = writer.files.lock().unwrap();
    let bytes = files
        .iter()
        .find(|(name, _)| name.extension().is_some_and(|ext| ext == "reg"))
        .unwrap()
        .1;
    let text = String::from_utf16(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(text.contains("Capabilities") && !text.contains("Other"));
}

#[test]
fn normal_deletion_succeeds_without_calling_the_reboot_scheduler() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let deleter = Arc::new(TestRebootDeleter::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(TestRemover::default()),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            delete_on_reboot: true,
            ..CleanupOptions::default()
        },
    )
    .with_reboot_deleter(deleter.clone());

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(!cleaned.reboot_recommended());
    assert!(cleaned.results.iter().any(|result| matches!(
        result.status,
        CleanupStatus::Cleaned | CleanupStatus::Recycled
    )));
    assert_eq!(cleaned.summary().scheduled_on_reboot.count, 0);
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn dry_run_never_calls_the_reboot_scheduler() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs, registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let deleter = Arc::new(TestRebootDeleter::default());
    let engine = CleanupEngine::new(
        Arc::new(RealFileSystem),
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(LockedRemover { code: 32 }),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            delete_on_reboot: true,
            reviewed_user_data: true,
            dry_run: true,
            ..CleanupOptions::default()
        },
    )
    .with_reboot_deleter(deleter.clone());

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(cleaned
        .results
        .iter()
        .all(|result| result.status == CleanupStatus::DryRun));
    assert!(!cleaned.reboot_recommended());
    assert!(cleaned.scheduled_on_reboot_paths().is_empty());
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn a_risky_candidate_without_opt_in_never_reaches_the_scheduler() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let appdata = paths.appdata.as_ref().unwrap().join("Acme Editor");
    std::fs::write(appdata.join("driver.sys"), b"sys").unwrap();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let risky = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::AppDataDirectory)
        .expect("appdata candidate");
    assert_eq!(risky.confidence, ConfidenceLevel::Bad);

    let deleter = Arc::new(TestRebootDeleter::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(LockedRemover { code: 32 }),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            min_confidence: ConfidenceLevel::Bad,
            allow_questionable: true,
            reviewed_user_data: true,
            allow_risky: false,
            delete_on_reboot: true,
            backup_root: Some(temp.path().join("backup")),
            ..CleanupOptions::default()
        },
    )
    .with_reboot_deleter(deleter.clone());

    let cleaned = engine.run(std::slice::from_ref(risky), std::slice::from_ref(&app), &[]);

    assert!(cleaned
        .results
        .iter()
        .any(|result| result.status == CleanupStatus::Skipped
            && result.message.contains("explicit unlock")));
    assert!(!cleaned.reboot_recommended());
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn personal_document_guardrail_forces_review_and_names_the_file_type() {
    let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
    std::fs::write(install.join("tax-return.pdf"), b"%PDF-1.7").unwrap();
    let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.path.as_deref() == Some(install.as_path()))
        .expect("install directory candidate");
    assert!(candidate.requires_review);
    assert!(!candidate.selected_by_default);
    assert_eq!(
        candidate.confidence,
        rbu_core::ConfidenceLevel::Questionable
    );
    assert!(
        candidate.reasons.iter().any(|reason| {
            reason.contains(".pdf")
                && reason.contains("PDF document")
                && reason.contains("tax-return.pdf")
        }),
        "{:?}",
        candidate.reasons
    );
}

#[test]
fn directory_not_empty_lock_is_a_reboot_fallback_trigger() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs, registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let (engine, deleter) = locked_engine(&temp, paths, registry, 145, true);

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(cleaned.reboot_recommended());
    assert!(cleaned
        .results
        .iter()
        .any(|result| result.status == CleanupStatus::ScheduledOnReboot));
    assert!(!deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn permanent_retry_runs_before_scheduling_for_reboot() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let deleter = Arc::new(TestRebootDeleter::default());
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(RecycleFailsPermanentSucceeds),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            permanent_fallback: true,
            delete_on_reboot: true,
            ..CleanupOptions::default()
        },
    )
    .with_reboot_deleter(deleter.clone());

    let cleaned = engine.run(&report.candidates, std::slice::from_ref(&app), &[]);

    assert!(cleaned
        .results
        .iter()
        .any(|result| result.status == CleanupStatus::Cleaned
            && result.message.contains("deleted permanently")));
    assert!(!cleaned.reboot_recommended());
    assert!(deleter.scheduled.lock().unwrap().is_empty());
}

#[test]
fn not_found_file_remove_is_reconciled_only_when_the_target_is_gone() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let candidates: Vec<_> = report
        .candidates
        .iter()
        .filter(|candidate| {
            matches!(
                candidate.kind,
                JunkKind::InstallDirectory | JunkKind::StartMenuShortcut
            )
        })
        .cloned()
        .collect();
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(VanishRemover),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions::default(),
    );
    let cleaned = engine.run(&candidates, std::slice::from_ref(&app), &[]);
    assert!(!cleaned.results.is_empty());
    assert!(
        cleaned
            .results
            .iter()
            .all(|result| result.status == CleanupStatus::Cleaned
                && result.message == "already absent"),
        "{cleaned:?}"
    );
    assert_eq!(cleaned.summary().failed, 0);

    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let candidates: Vec<_> = report
        .candidates
        .iter()
        .filter(|candidate| {
            matches!(
                candidate.kind,
                JunkKind::InstallDirectory | JunkKind::StartMenuShortcut
            )
        })
        .cloned()
        .collect();
    let engine = CleanupEngine::new(
        fs,
        registry,
        Arc::new(TestRegistryWriter::default()),
        Arc::new(LockedRemover { code: 5 }),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions::default(),
    );
    let denied = engine.run(&candidates, std::slice::from_ref(&app), &[]);
    assert!(
        denied
            .results
            .iter()
            .any(|result| result.status == CleanupStatus::Failed),
        "{denied:?}"
    );
    assert!(!denied
        .results
        .iter()
        .any(|result| result.message == "already absent"));
}

#[test]
fn not_found_registry_delete_is_reconciled_only_after_key_is_absent() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::UninstallRegistryKey)
        .cloned()
        .expect("uninstall registry key candidate");
    let engine = CleanupEngine::new(
        fs.clone(),
        registry.clone(),
        Arc::new(VanishRegistryWriter {
            registry: registry.clone(),
        }),
        Arc::new(TestRemover::default()),
        Arc::new(MemoryWriter::default()),
        paths.clone(),
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            ..CleanupOptions::default()
        },
    );
    let cleaned = engine.run(
        std::slice::from_ref(&candidate),
        std::slice::from_ref(&app),
        &[],
    );
    assert_eq!(cleaned.results.len(), 1);
    assert_eq!(cleaned.results[0].status, CleanupStatus::Cleaned);
    assert_eq!(cleaned.results[0].message, "already absent");
    assert!(!registry
        .key_exists(candidate.registry_key.as_ref().unwrap())
        .unwrap());

    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let report = scanner.scan(std::slice::from_ref(&app), &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::UninstallRegistryKey)
        .cloned()
        .expect("uninstall registry key candidate");
    let engine = CleanupEngine::new(
        fs,
        registry.clone(),
        Arc::new(DeniedRegistryWriter),
        Arc::new(TestRemover::default()),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(_temp.path().join("backup")),
            ..CleanupOptions::default()
        },
    );
    let denied = engine.run(
        std::slice::from_ref(&candidate),
        std::slice::from_ref(&app),
        &[],
    );
    assert_eq!(denied.results.len(), 1);
    assert_eq!(denied.results[0].status, CleanupStatus::Failed);
    assert!(registry
        .key_exists(candidate.registry_key.as_ref().unwrap())
        .unwrap());
}

#[test]
fn cleanup_rechecks_direct_software_key_is_still_empty_before_delete() {
    let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Acme Editor",
    );
    registry.insert(key.clone());
    let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
    let scan = scanner.scan(std::slice::from_ref(&app), &[]);
    let candidate = scan
        .candidates
        .iter()
        .find(|candidate| {
            candidate.kind == JunkKind::AppRegistryKey
                && candidate.registry_key.as_ref() == Some(&key)
        })
        .cloned()
        .expect("empty direct software key candidate");
    registry
        .entries
        .lock()
        .unwrap()
        .insert(key.clone(), vec![reg_string("Setting", "1")]);

    let engine = CleanupEngine::new(
        fs,
        registry.clone(),
        registry.clone(),
        Arc::new(TestRemover::default()),
        Arc::new(MemoryWriter::default()),
        paths,
        CleanupOptions {
            backup_root: Some(temp.path().join("backup")),
            ..CleanupOptions::default()
        },
    );
    let report = engine.run(
        std::slice::from_ref(&candidate),
        std::slice::from_ref(&app),
        &[],
    );
    assert_eq!(report.results.len(), 1);
    assert_eq!(report.results[0].status, CleanupStatus::Skipped);
    assert!(
        report.results[0].message.contains("no longer empty"),
        "{:?}",
        report.results[0]
    );
    assert!(registry.key_exists(&key).unwrap());
    assert_eq!(registry.values(&key).unwrap().len(), 1);
}

#[test]
fn scan_depths_grade_exact_and_advanced_matches() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let exact_software = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Acme Editor",
    );
    registry.insert(exact_software.clone());

    let common = paths.common_program_files.clone().unwrap();
    let common_app = common.join("Acme Editor");
    std::fs::create_dir_all(&common_app).unwrap();
    std::fs::write(common_app.join("shared.dat"), b"x").unwrap();
    let common_vendor = common.join("Acme");
    std::fs::create_dir_all(&common_vendor).unwrap();
    let start_folder = paths.start_menu_user.as_ref().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&start_folder).unwrap();
    let desktop_folder = paths.desktop_user.as_ref().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&desktop_folder).unwrap();
    let quick_launch = paths.quick_launch().unwrap();
    let quick_launch_folder = quick_launch.join("Acme Editor");
    std::fs::create_dir_all(&quick_launch_folder).unwrap();
    std::fs::write(quick_launch.join("Acme Editor.lnk"), b"lnk").unwrap();
    let send_to = paths.send_to().unwrap();
    let send_to_folder = send_to.join("Acme Editor");
    std::fs::create_dir_all(&send_to_folder).unwrap();
    std::fs::write(send_to.join("Acme Editor.lnk"), b"lnk").unwrap();
    let my_games = paths.my_games().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&my_games).unwrap();
    let saved_games = paths.saved_games().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&saved_games).unwrap();
    let local_low_deep = paths
        .user_profile
        .as_ref()
        .unwrap()
        .join(r"AppData\LocalLow")
        .join("SomeContainer")
        .join("Acme Editor");
    std::fs::create_dir_all(&local_low_deep).unwrap();

    let scan = |depth| {
        JunkScanner::new(
            fs.clone(),
            registry.clone(),
            shortcuts.clone(),
            paths.clone(),
        )
        .with_depth(depth)
        .scan(std::slice::from_ref(&app), &[])
    };

    let safe = scan(JunkScanDepth::Safe);
    assert!(safe.candidates.iter().all(|candidate| matches!(
        candidate.kind,
        JunkKind::InstallDirectory | JunkKind::UninstallRegistryKey | JunkKind::AppRegistryKey
    )));
    assert!(safe
        .candidates
        .iter()
        .all(|candidate| candidate.exact_auto_select && candidate.selected_by_default));
    assert!(safe
        .candidates
        .iter()
        .all(|candidate| !candidate.match_reason.is_empty()));
    assert!(safe.candidates.iter().any(|candidate| {
        candidate.kind == JunkKind::InstallDirectory && candidate.selected_by_default
    }));
    assert!(safe.candidates.iter().any(|candidate| {
        candidate.kind == JunkKind::UninstallRegistryKey && candidate.selected_by_default
    }));
    assert!(safe.candidates.iter().any(|candidate| {
        candidate.kind == JunkKind::AppRegistryKey
            && candidate.registry_key.as_ref() == Some(&exact_software)
            && candidate.selected_by_default
    }));
    assert!(!safe.candidates.iter().any(|candidate| matches!(
        candidate.kind,
        JunkKind::AppDataDirectory | JunkKind::StartMenuShortcut
    ) || candidate.kind.is_advanced_only()));

    let moderate = scan(JunkScanDepth::Moderate);
    assert!(moderate.candidates.iter().any(|candidate| {
        candidate.kind == JunkKind::AppDataDirectory
            && candidate.requires_review
            && !candidate.selected_by_default
            && candidate.match_reason.contains("AppData")
    }));
    assert!(moderate
        .candidates
        .iter()
        .any(|candidate| candidate.kind == JunkKind::StartMenuShortcut));
    assert!(moderate
        .candidates
        .iter()
        .all(|candidate| !candidate.kind.is_advanced_only()));
    assert!(!moderate
        .candidates
        .iter()
        .any(|candidate| candidate.path.as_deref() == Some(common_app.as_path())));

    let advanced = scan(JunkScanDepth::Advanced);
    let has = |kind: JunkKind, path: &Path| {
        advanced
            .candidates
            .iter()
            .any(|candidate| candidate.kind == kind && candidate.path.as_deref() == Some(path))
    };
    assert!(has(JunkKind::CommonFilesDirectory, &common_app));
    assert!(has(JunkKind::CommonFilesDirectory, &common_vendor));
    assert!(has(JunkKind::StartMenuFolder, &start_folder));
    assert!(has(JunkKind::DesktopFolder, &desktop_folder));
    assert!(has(JunkKind::QuickLaunchFolder, &quick_launch_folder));
    assert!(has(JunkKind::SendToFolder, &send_to_folder));
    assert!(has(JunkKind::GameDataDirectory, &my_games));
    assert!(has(JunkKind::GameDataDirectory, &saved_games));
    assert!(advanced.candidates.iter().any(|candidate| {
        candidate.path.as_deref() == Some(&quick_launch.join("Acme Editor.lnk"))
            && candidate.kind == JunkKind::QuickLaunchShortcut
    }));
    assert!(advanced.candidates.iter().any(|candidate| {
        candidate.path.as_deref() == Some(&send_to.join("Acme Editor.lnk"))
            && candidate.kind == JunkKind::SendToShortcut
    }));
    assert!(advanced.candidates.iter().any(|candidate| {
        candidate.path.as_deref() == Some(local_low_deep.as_path())
            && candidate.match_reason.contains("LocalLow")
    }));
    assert!(advanced.candidates.iter().all(|candidate| {
        !candidate.kind.is_advanced_only()
            || (candidate.confidence <= rbu_core::ConfidenceLevel::Questionable
                && candidate.requires_review
                && !candidate.selected_by_default
                && !candidate.exact_auto_select
                && !candidate.match_reason.is_empty())
    }));
    let vendor = advanced
        .candidates
        .iter()
        .find(|candidate| candidate.path.as_deref() == Some(common_vendor.as_path()))
        .unwrap();
    assert!(
        vendor.match_reason.contains("Shared vendor"),
        "{}",
        vendor.match_reason
    );
    assert!(vendor.requires_review && !vendor.selected_by_default);
}

#[test]
fn advanced_game_data_requires_reviewed_cleanup_opt_in() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let save = paths.my_games().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&save).unwrap();
    std::fs::write(save.join("save.dat"), b"save").unwrap();
    let report = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone())
        .with_depth(JunkScanDepth::Advanced)
        .scan(std::slice::from_ref(&app), &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.kind == JunkKind::GameDataDirectory)
        .cloned()
        .expect("saved-game candidate");
    assert_eq!(
        candidate.confidence,
        rbu_core::ConfidenceLevel::Questionable
    );
    assert!(candidate.requires_review);
    assert!(!candidate.selected_by_default);
    assert!(!candidate.exact_auto_select);

    let remover = Arc::new(TestRemover::default());
    let make = |reviewed_user_data: bool| {
        CleanupEngine::new(
            fs.clone(),
            registry.clone(),
            Arc::new(TestRegistryWriter::default()),
            remover.clone(),
            Arc::new(MemoryWriter::default()),
            paths.clone(),
            CleanupOptions {
                reviewed_user_data,
                allow_questionable: reviewed_user_data,
                min_confidence: rbu_core::ConfidenceLevel::Questionable,
                ..CleanupOptions::default()
            },
        )
    };
    let skipped = make(false).run(
        std::slice::from_ref(&candidate),
        std::slice::from_ref(&app),
        &[],
    );
    assert!(skipped
        .results
        .iter()
        .all(|result| result.status == CleanupStatus::Skipped));
    assert!(save.exists());

    let mut forced = candidate.clone();
    forced.requires_review = false;
    forced.selected_by_default = true;
    let refused = make(false).run(&[forced], std::slice::from_ref(&app), &[]);
    assert!(refused
        .results
        .iter()
        .all(|result| result.status == CleanupStatus::Skipped));
    assert!(save.exists());

    let cleaned = make(true).run(
        std::slice::from_ref(&candidate),
        std::slice::from_ref(&app),
        &[],
    );
    assert!(!cleaned
        .results
        .iter()
        .any(|result| result.status == CleanupStatus::Skipped));
    assert!(!save.exists());
}

#[test]
fn merged_weaker_match_clears_exact_auto_select_and_keeps_reasons() {
    let (_temp, paths, mut app, fs, registry, shortcuts, _install) = fixture();
    let appdata = paths.appdata.clone().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&appdata).unwrap();
    std::fs::write(appdata.join("settings.bin"), b"data").unwrap();
    app.install_location = Some(appdata.clone());
    let report =
        JunkScanner::new(fs, registry, shortcuts, paths).scan(std::slice::from_ref(&app), &[]);
    let candidate = report
        .candidates
        .iter()
        .find(|candidate| candidate.path.as_deref() == Some(appdata.as_path()))
        .expect("merged candidate");
    assert!(!candidate.selected_by_default);
    assert!(candidate.requires_review);
    assert!(!candidate.exact_auto_select);
    assert!(
        candidate.match_reason.contains("Exact install directory"),
        "{}",
        candidate.match_reason
    );
    assert!(
        candidate.match_reason.contains("AppData folder"),
        "{}",
        candidate.match_reason
    );
    assert!(candidate
        .reasons
        .iter()
        .any(|reason| reason.contains("settings or personal data")));
}

#[test]
fn advanced_locations_respect_remaining_app_conflicts() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let common_app = paths
        .common_program_files
        .as_ref()
        .unwrap()
        .join("Acme Editor");
    std::fs::create_dir_all(&common_app).unwrap();
    let mut remaining = AppEntry::new("app:other", "Acme Editor", AppSource::Registry);
    remaining.install_location = Some(paths.program_files.as_ref().unwrap().join("Other"));
    let report = JunkScanner::new(fs, registry, shortcuts, paths)
        .with_depth(JunkScanDepth::Advanced)
        .scan(std::slice::from_ref(&app), std::slice::from_ref(&remaining));
    assert!(report
        .candidates
        .iter()
        .filter(|candidate| candidate.kind == JunkKind::CommonFilesDirectory)
        .all(|candidate| candidate.hard_blocked && !candidate.selected_by_default));
}

#[test]
fn every_scanned_candidate_serializes_a_match_reason() {
    let (_temp, paths, app, fs, registry, shortcuts, _install) = fixture();
    let report = JunkScanner::new(fs, registry, shortcuts, paths)
        .with_depth(JunkScanDepth::Advanced)
        .scan(std::slice::from_ref(&app), &[]);
    assert!(!report.candidates.is_empty());
    assert!(report
        .candidates
        .iter()
        .all(|candidate| !candidate.match_reason.trim().is_empty()));
    let json = serde_json::to_string(&report).unwrap();
    assert!(json.contains("\"match_reason\""));
}

#[test]
fn safe_depth_excludes_personal_install_directories() {
    let (_temp, paths, mut app, fs, registry, shortcuts, _install) = fixture();
    let personal = paths.appdata.clone().unwrap().join("Acme Editor");
    std::fs::create_dir_all(&personal).unwrap();
    app.install_location = Some(personal.clone());
    let report = JunkScanner::new(fs, registry, shortcuts, paths)
        .with_depth(JunkScanDepth::Safe)
        .scan(std::slice::from_ref(&app), &[]);
    assert!(!report
        .candidates
        .iter()
        .any(|candidate| candidate.path.as_deref() == Some(personal.as_path())));
}

#[test]
fn junk_scan_depth_parses_serializes_and_defaults_to_moderate() {
    assert_eq!(JunkScanDepth::default(), JunkScanDepth::Moderate);
    for (depth, text) in [
        (JunkScanDepth::Safe, "safe"),
        (JunkScanDepth::Moderate, "moderate"),
        (JunkScanDepth::Advanced, "advanced"),
    ] {
        assert_eq!(depth.to_string(), text);
        assert_eq!(text.parse::<JunkScanDepth>().unwrap(), depth);
        assert_eq!(
            serde_json::to_string(&depth).unwrap(),
            format!("\"{text}\"")
        );
        assert_eq!(
            serde_json::from_str::<JunkScanDepth>(&format!("\"{text}\"")).unwrap(),
            depth
        );
        assert!(!depth.label().is_empty());
    }
    assert!("deep".parse::<JunkScanDepth>().is_err());
}

mod quarantine_cleanup {
    use super::*;
    use rbu_core::junk::{
        CleanupChoice, FolderSelection, Mark, VerifiedBackup, VerifiedBackupFile,
    };
    use rbu_core::quarantine::{
        load_manifest, restore_quarantine_batch, BatchState, PlatformRestoreError,
        QuarantineDisposition, QuarantineFsError, QuarantineMover, QuarantinePlatform,
        QuarantineStore, RestoreReport, StartupCapture,
    };
    use rbu_core::startup::StartupEntry;
    use rbu_core::ConfidenceLevel;

    #[derive(Clone, Copy, Debug)]
    enum MoverBehavior {
        Rename,
        CrossVolume,
        Fail,
    }

    struct TestQuarantineMover {
        behavior: MoverBehavior,
    }

    impl QuarantineMover for TestQuarantineMover {
        fn move_no_replace(
            &self,
            source: &Path,
            destination: &Path,
        ) -> Result<rbu_core::quarantine::MoveOutcome, QuarantineFsError> {
            match self.behavior {
                MoverBehavior::Rename => {
                    if destination.exists() {
                        return Err(QuarantineFsError::ConflictExists(destination.to_path_buf()));
                    }
                    std::fs::rename(source, destination)
                        .map_err(|error| QuarantineFsError::Other(error.to_string()))?;
                    Ok(rbu_core::quarantine::MoveOutcome::Moved { identity: None })
                }
                MoverBehavior::CrossVolume => Err(QuarantineFsError::CrossVolume {
                    from: source.to_path_buf(),
                    to: destination.to_path_buf(),
                }),
                MoverBehavior::Fail => {
                    Err(QuarantineFsError::Other("simulated mover failure".into()))
                }
            }
        }
    }

    #[derive(Default)]
    struct TestQuarantinePlatform {
        imported: Mutex<Vec<PathBuf>>,
    }

    impl QuarantinePlatform for TestQuarantinePlatform {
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

        fn import_registry_backup(&self, verified: &VerifiedBackup) -> Result<(), String> {
            self.imported
                .lock()
                .unwrap()
                .push(verified.directory.clone());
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

    struct QuarantineRun {
        _temp: tempfile::TempDir,
        paths: SystemPaths,
        report: rbu_core::CleanupReport,
        remover: Arc<TestRemover>,
        platform: Arc<TestQuarantinePlatform>,
        _app: AppEntry,
    }

    fn run_cleanup(
        behavior: MoverBehavior,
        delete_mode: DeleteMode,
        with_quarantine: bool,
    ) -> QuarantineRun {
        let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
        let root = paths.appdata.as_ref().unwrap().join("Acme Editor");
        let nested = root.join("profile");
        let logs = nested.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("old.log"), b"log").unwrap();
        std::fs::write(nested.join("keep.bin"), b"mine").unwrap();
        std::fs::write(nested.join("remove.bin"), b"junk").unwrap();

        let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
        let apps = [app.clone()];
        let candidates = scanner.scan(&apps, &[]).candidates;
        let choices: std::collections::BTreeMap<_, _> = candidates
            .iter()
            .filter(|candidate| !candidate.hard_blocked)
            .map(|candidate| (candidate.id.clone(), CleanupChoice::Whole))
            .collect();
        let remover = Arc::new(TestRemover::default());
        let platform = Arc::new(TestQuarantinePlatform::default());
        let engine = CleanupEngine::new(
            fs,
            registry,
            Arc::new(TestRegistryWriter::default()),
            remover.clone(),
            Arc::new(rbu_core::ports::RealFileWriter),
            paths.clone(),
            CleanupOptions {
                reviewed_user_data: true,
                include_app_data: true,
                allow_questionable: true,
                min_confidence: ConfidenceLevel::Good,
                delete_mode,
                backup_root: None,
                ..CleanupOptions::default()
            },
        );
        let engine = if with_quarantine {
            engine.with_quarantine(Arc::new(TestQuarantineMover { behavior }), platform.clone())
        } else {
            engine
        };
        let report = engine.run_reviewed(&candidates, &apps, &[], &choices);
        QuarantineRun {
            _temp: temp,
            paths,
            report,
            remover,
            platform,
            _app: app,
        }
    }

    fn batch_ids(paths: &SystemPaths) -> Vec<String> {
        QuarantineStore::from_local_appdata(paths.local_appdata.as_ref().unwrap())
            .list_batch_ids()
            .unwrap()
    }

    struct ElevatedWriter;
    impl FileWriter for ElevatedWriter {
        fn supports_backup_hive(&self, hive: RegistryHive) -> bool {
            hive == RegistryHive::Hklm
        }
        fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
            std::fs::create_dir_all(path)
        }
        fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            std::fs::write(path, bytes)
        }
    }

    #[test]
    fn elevated_quarantine_explains_recovery_mode_before_cleanup() {
        let (_temp, paths, app, fs, registry, _shortcuts, _install) = fixture();
        let mut options = CleanupOptions {
            reviewed_user_data: true,
            ..CleanupOptions::default()
        };
        options.delete_mode = DeleteMode::RecycleBin;
        let engine = CleanupEngine::new(
            fs.clone(),
            registry.clone(),
            Arc::new(TestRegistryWriter::default()),
            Arc::new(TestRemover::default()),
            Arc::new(ElevatedWriter),
            paths.clone(),
            options.clone(),
        );
        assert!(
            engine.recovery_notice().is_none(),
            "no notice without quarantine adapters"
        );
        let engine = engine.with_quarantine(
            Arc::new(TestQuarantineMover {
                behavior: MoverBehavior::Rename,
            }),
            Arc::new(TestQuarantinePlatform::default()),
        );
        let notice = engine.recovery_notice().expect("elevated notice");
        assert!(notice.contains("%ProgramData%\\RBU-Recovery-v1"));
        assert!(notice.contains("same Windows account"));
        let report = engine.run_reviewed(
            &[],
            std::slice::from_ref(&app),
            &[],
            &std::collections::BTreeMap::new(),
        );
        assert_eq!(report.recovery_notice.as_deref(), Some(notice));

        let unelevated = CleanupEngine::new(
            fs,
            registry,
            Arc::new(TestRegistryWriter::default()),
            Arc::new(TestRemover::default()),
            Arc::new(rbu_core::ports::RealFileWriter),
            paths,
            options,
        )
        .with_quarantine(
            Arc::new(TestQuarantineMover {
                behavior: MoverBehavior::Rename,
            }),
            Arc::new(TestQuarantinePlatform::default()),
        );
        assert!(unelevated.recovery_notice().is_none());
    }

    #[test]
    fn cleanup_quarantines_files_and_registry_in_one_batch_and_restores() {
        let run = run_cleanup(MoverBehavior::Rename, DeleteMode::RecycleBin, true);
        let report = &run.report;
        let batch_dir = report
            .quarantine_directory
            .clone()
            .expect("quarantine batch directory reported");
        assert_eq!(
            batch_ids(&run.paths),
            vec![batch_dir.file_name().unwrap().to_string_lossy().to_string()]
        );
        let quarantined: Vec<_> = report
            .results
            .iter()
            .filter(|result| result.status == CleanupStatus::Quarantined)
            .collect();
        assert!(
            quarantined
                .iter()
                .any(|r| r.display.contains("Acme Editor")),
            "folder leftover must be quarantined: {report:?}"
        );
        assert!(
            report
                .results
                .iter()
                .filter(|r| r.status == CleanupStatus::Cleaned)
                .all(|r| !r.kind.is_registry() || r.message.contains("registry")),
            "{report:?}"
        );
        assert!(run.remover.removed.lock().unwrap().is_empty());
        assert!(!run
            .paths
            .appdata
            .as_ref()
            .unwrap()
            .join("Acme Editor")
            .join("settings.bin")
            .exists());

        let manifest = load_manifest(&batch_dir).unwrap();
        assert_eq!(manifest.files.len(), quarantined.len());
        assert!(manifest
            .files
            .iter()
            .all(|entry| entry.disposition == QuarantineDisposition::Quarantined));

        let backup_dir = report
            .backup_directory
            .clone()
            .expect("registry backup reported");
        assert!(backup_dir.starts_with(batch_dir.join("registry")));
        rbu_core::junk::verify_backup_directory(&backup_dir).unwrap();
        assert_eq!(manifest.registry_backups.len(), 1);

        let mover = TestQuarantineMover {
            behavior: MoverBehavior::Rename,
        };
        let restored: RestoreReport =
            restore_quarantine_batch(&batch_dir, &mover, run.platform.as_ref()).unwrap();
        assert!(restored.errors.is_empty(), "{restored:?}");
        assert_eq!(restored.files_restored, quarantined.len());
        assert_eq!(restored.registry_restored, 1);
        assert_eq!(
            load_manifest(&batch_dir).unwrap().state,
            BatchState::Restored
        );
        assert!(run
            .paths
            .appdata
            .as_ref()
            .unwrap()
            .join("Acme Editor")
            .join("settings.bin")
            .is_file());
        assert_eq!(
            run.platform.imported.lock().unwrap().as_slice(),
            std::slice::from_ref(&backup_dir)
        );
    }

    #[test]
    fn f07_cross_volume_refusal_keeps_original_without_history_or_retry() {
        struct RefusingBin;
        impl FileRemover for RefusingBin {
            fn remove(&self, _: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
                assert_eq!(mode, DeleteMode::RecycleBin, "unexpected permanent retry");
                Err(RemoveError::recycle_refused("item too large"))
            }
        }

        let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
        let marker = install.join("f07.bin");
        std::fs::write(&marker, b"sentinel").unwrap();
        let apps = [app];
        let scan = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone())
            .scan(&apps, &[]);
        let candidate = scan
            .candidates
            .iter()
            .find(|c| c.path.as_deref() == Some(install.as_path()))
            .unwrap();
        let deleter = Arc::new(TestRebootDeleter::default());
        let engine = CleanupEngine::new(
            fs,
            registry,
            Arc::new(TestRegistryWriter::default()),
            Arc::new(RefusingBin),
            Arc::new(rbu_core::ports::RealFileWriter),
            paths.clone(),
            CleanupOptions {
                permanent_fallback: true,
                delete_on_reboot: true,
                reviewed_user_data: true,
                ..CleanupOptions::default()
            },
        )
        .with_quarantine(
            Arc::new(TestQuarantineMover {
                behavior: MoverBehavior::CrossVolume,
            }),
            Arc::new(TestQuarantinePlatform::default()),
        )
        .with_reboot_deleter(deleter.clone());
        let report = engine.run_reviewed(
            std::slice::from_ref(candidate),
            &apps,
            &[],
            &[(candidate.id.clone(), CleanupChoice::Whole)]
                .into_iter()
                .collect(),
        );
        assert_eq!(report.results.len(), 1, "{report:?}");
        assert_eq!(
            report.results[0].status,
            CleanupStatus::Failed,
            "{report:?}"
        );
        assert!(
            report.results[0].message.contains("item too large"),
            "{report:?}"
        );
        assert!(report.locked_paths.is_empty());
        assert!(deleter.scheduled.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(marker).unwrap(), b"sentinel");
        let store = QuarantineStore::from_local_appdata(paths.local_appdata.as_ref().unwrap());
        for id in batch_ids(&paths) {
            assert!(load_manifest(&store.root().join(id))
                .unwrap()
                .files
                .is_empty());
        }
    }

    #[test]
    fn cleanup_cross_volume_falls_back_to_recycle_bin_and_records_it() {
        let run = run_cleanup(MoverBehavior::CrossVolume, DeleteMode::RecycleBin, true);
        let report = &run.report;
        let batch_dir = report.quarantine_directory.clone().unwrap();
        let recycled: Vec<_> = report
            .results
            .iter()
            .filter(|result| result.status == CleanupStatus::Recycled)
            .collect();
        assert!(!recycled.is_empty(), "{report:?}");
        assert!(report
            .results
            .iter()
            .all(|result| result.status != CleanupStatus::Quarantined));
        let removed = run.remover.removed.lock().unwrap();
        assert!(!removed.is_empty());
        assert!(removed
            .iter()
            .all(|(_, mode)| *mode == DeleteMode::RecycleBin));
        let manifest = load_manifest(&batch_dir).unwrap();
        let recorded: Vec<_> = manifest
            .files
            .iter()
            .filter(|entry| entry.disposition == QuarantineDisposition::RecycleBin)
            .collect();
        assert_eq!(recorded.len(), recycled.len());
        assert!(recorded
            .iter()
            .all(|entry| entry.quarantine_rel_path.is_empty()));
        let mover = TestQuarantineMover {
            behavior: MoverBehavior::Rename,
        };
        let restored = restore_quarantine_batch(&batch_dir, &mover, run.platform.as_ref()).unwrap();
        assert!(restored.errors.is_empty(), "{restored:?}");
        assert_eq!(restored.files_in_recycle_bin, recorded.len());
        assert_eq!(restored.files_restored, 0);
    }

    #[test]
    fn cleanup_permanent_mode_and_legacy_runs_bypass_quarantine() {
        let permanent = run_cleanup(MoverBehavior::Rename, DeleteMode::Permanent, true);
        assert_eq!(permanent.report.quarantine_directory, None);
        assert!(batch_ids(&permanent.paths).is_empty());
        assert!(permanent
            .report
            .results
            .iter()
            .all(|result| result.status != CleanupStatus::Quarantined));
        assert!(permanent
            .remover
            .removed
            .lock()
            .unwrap()
            .iter()
            .all(|(_, mode)| *mode == DeleteMode::Permanent));

        let legacy = run_cleanup(MoverBehavior::Rename, DeleteMode::RecycleBin, false);
        assert_eq!(legacy.report.quarantine_directory, None);
        assert!(batch_ids(&legacy.paths).is_empty());
        assert!(legacy
            .report
            .results
            .iter()
            .any(|result| result.status == CleanupStatus::Recycled));
        assert!(!legacy.remover.removed.lock().unwrap().is_empty());
    }

    #[test]
    fn partial_folder_selection_quarantines_or_falls_back_cross_volume() {
        for (behavior, expected) in [
            (MoverBehavior::Rename, CleanupStatus::Quarantined),
            (MoverBehavior::CrossVolume, CleanupStatus::Recycled),
        ] {
            let (temp, paths, app, fs, registry, shortcuts, _install) = fixture();
            let root = paths.appdata.as_ref().unwrap().join("Acme Editor");
            let nested = root.join("profile");
            let logs = nested.join("logs");
            std::fs::create_dir_all(&logs).unwrap();
            std::fs::write(logs.join("old.log"), b"log").unwrap();
            std::fs::write(nested.join("keep.bin"), b"mine").unwrap();
            std::fs::write(nested.join("remove.bin"), b"junk").unwrap();
            let scanner = JunkScanner::new(fs.clone(), registry.clone(), shortcuts, paths.clone());
            let apps = [app];
            let candidate = scanner
                .scan(&apps, &[])
                .candidates
                .into_iter()
                .find(|c| c.path.as_ref() == Some(&root))
                .unwrap();
            let tree = candidate.contents.clone().unwrap();
            let pos = |name: &str| tree.entries.iter().position(|e| e.name == name).unwrap();
            let mut pick = FolderSelection::new(tree.clone(), true);
            pick.toggle(pos("profile"));
            pick.toggle(pos("profile"));
            pick.toggle(pos("keep.bin"));
            assert_eq!(pick.mark(pos("profile")), Mark::Mixed);
            let choices: std::collections::BTreeMap<_, _> =
                [(candidate.id.clone(), CleanupChoice::Only(pick))].into();
            let candidates = [candidate];
            let remover = Arc::new(TestRemover::default());
            let platform = Arc::new(TestQuarantinePlatform::default());
            let report = CleanupEngine::new(
                fs,
                registry,
                Arc::new(TestRegistryWriter::default()),
                remover.clone(),
                Arc::new(MemoryWriter::default()),
                paths.clone(),
                CleanupOptions {
                    reviewed_user_data: true,
                    ..CleanupOptions::default()
                },
            )
            .with_quarantine(Arc::new(TestQuarantineMover { behavior }), platform.clone())
            .run_reviewed(&candidates, &apps, &[], &choices);
            assert!(
                report
                    .results
                    .iter()
                    .all(|result| result.status == expected),
                "{behavior:?}: {report:?}"
            );
            assert_eq!(report.results.len(), 3);
            assert!(std::fs::read(nested.join("keep.bin")).unwrap() == b"mine");
            assert!(!nested.join("remove.bin").exists());
            assert!(!logs.exists());
            if matches!(behavior, MoverBehavior::Rename) {
                assert!(remover.removed.lock().unwrap().is_empty());
                let batch_dir = report.quarantine_directory.clone().unwrap();
                let mover = TestQuarantineMover { behavior };
                let restored =
                    restore_quarantine_batch(&batch_dir, &mover, platform.as_ref()).unwrap();
                assert!(restored.errors.is_empty(), "{restored:?}");
                assert_eq!(restored.files_restored, 3);
                assert!(logs.join("old.log").is_file());
                assert!(nested.join("remove.bin").is_file());
                assert!(nested.join("keep.bin").is_file());
            } else {
                let batch_dir = report.quarantine_directory.clone().unwrap();
                let manifest = load_manifest(&batch_dir).unwrap();
                assert_eq!(manifest.files.len(), 3);
                assert_eq!(manifest.state, BatchState::RecycleBinOnly);
                let store =
                    QuarantineStore::from_local_appdata(paths.local_appdata.as_ref().unwrap());
                let reopened = store.open_batch(&manifest.batch_id).unwrap();
                assert_eq!(reopened.manifest(), &manifest);
                let entry = |p: &Path| {
                    manifest
                        .files
                        .iter()
                        .find(|f| Path::new(&f.original_path) == p)
                        .unwrap()
                };
                let file = entry(&nested.join("remove.bin"));
                let folder = entry(&logs);
                use rbu_core::quarantine::QuarantineEntryKind;
                assert_eq!((file.kind, file.size_bytes), (QuarantineEntryKind::File, 4));
                assert_eq!(
                    (folder.kind, folder.size_bytes),
                    (QuarantineEntryKind::Directory, 3)
                );
                assert!(report
                    .results
                    .iter()
                    .all(|r| r.message.contains("Restore from the Windows Recycle Bin")));
                assert!(manifest
                    .files
                    .iter()
                    .all(|entry| entry.disposition == QuarantineDisposition::RecycleBin));
            }
            drop(temp);
        }
    }

    #[cfg(windows)]
    mod hash_failures {
        use super::*;
        use std::os::windows::fs::OpenOptionsExt;

        fn exclusive(path: &Path) -> std::fs::File {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(path)
                .unwrap()
        }

        fn setup(
            nested: bool,
        ) -> (
            tempfile::TempDir,
            AppEntry,
            SystemPaths,
            JunkCandidate,
            PathBuf,
        ) {
            let (temp, paths, app, fs, registry, shortcuts, install) = fixture();
            let target = if nested {
                install
            } else {
                paths
                    .start_menu_user
                    .as_ref()
                    .unwrap()
                    .join("Acme Editor.lnk")
            };
            let candidate = JunkScanner::new(fs, registry, shortcuts, paths.clone())
                .scan(std::slice::from_ref(&app), &[])
                .candidates
                .into_iter()
                .find(|c| c.path.as_ref() == Some(&target))
                .unwrap();
            let file = if nested {
                target.join("editor.exe")
            } else {
                target
            };
            (temp, app, paths, candidate, file)
        }

        fn clean(
            app: &AppEntry,
            paths: &SystemPaths,
            item: &JunkCandidate,
            opt_in: bool,
            blocked: bool,
        ) -> rbu_core::junk::CleanupReport {
            let deleter = Arc::new(TestRebootDeleter {
                blocked,
                ..Default::default()
            });
            let remover = Arc::new(TestRemover::default());
            let engine = CleanupEngine::new(
                Arc::new(RealFileSystem),
                Arc::new(MockRegistry::default()),
                Arc::new(TestRegistryWriter::default()),
                remover.clone(),
                Arc::new(rbu_core::ports::RealFileWriter),
                paths.clone(),
                CleanupOptions {
                    delete_on_reboot: opt_in,
                    permanent_fallback: true,
                    ..Default::default()
                },
            )
            .with_reboot_deleter(deleter.clone())
            .with_quarantine(
                Arc::new(TestQuarantineMover {
                    behavior: MoverBehavior::Rename,
                }),
                Arc::new(TestQuarantinePlatform::default()),
            );
            let report = engine.run(std::slice::from_ref(item), std::slice::from_ref(app), &[]);
            assert!(remover.removed.lock().unwrap().is_empty());
            assert_eq!(
                report.scheduled_on_reboot_paths(),
                deleter.scheduled.lock().unwrap().as_slice()
            );
            report
        }

        #[test]
        fn f03_exclusive_hash_lock_requires_opt_in_and_allows_retry() {
            let (_temp, app, mut paths, item, file) = setup(false);
            let held = exclusive(&file);
            let report = clean(&app, &paths, &item, false, false);
            assert_eq!(
                report.locked_paths,
                std::slice::from_ref(&file),
                "{report:?}"
            );
            assert!(report.results[0].message.contains("retry"));
            assert!(!report.reboot_recommended());
            // Outside the allowed root, then inside a simulated admin root
            // with and without permission. No real boot changes are made.
            assert!(!clean(&app, &paths, &item, true, false).reboot_recommended());
            paths.program_files_x86 = paths.start_menu_user.clone();
            let refused = clean(&app, &paths, &item, true, true);
            assert!(!refused.reboot_recommended());
            assert!(
                refused.results[0].message.contains("Administrator"),
                "{refused:?}"
            );
            let allowed = clean(&app, &paths, &item, true, false);
            assert_eq!(
                allowed.scheduled_on_reboot_paths(),
                std::slice::from_ref(&file),
                "{allowed:?}"
            );
            drop(held);
            assert_eq!(std::fs::read(&file).unwrap(), b"lnk");
            let retry = clean(&app, &paths, &item, false, false);
            assert_eq!(
                retry.results[0].status,
                CleanupStatus::Quarantined,
                "{retry:?}"
            );
            assert!(!file.exists());
        }

        #[test]
        fn f03_nested_hash_lock_never_schedules_parent() {
            let (_temp, app, paths, item, file) = setup(true);
            let held = exclusive(&file);
            let report = clean(&app, &paths, &item, true, false);
            assert!(
                report.locked_paths.is_empty() && !report.reboot_recommended(),
                "{report:?}"
            );
            assert!(
                report.results[0].message.contains("editor.exe"),
                "{report:?}"
            );
            drop(held);
            assert_eq!(std::fs::read(file).unwrap(), b"exe");
        }

        #[test]
        fn f03_access_denied_is_not_a_lock() {
            let (_temp, app, mut paths, item, file) = setup(false);
            paths.program_files_x86 = paths.start_menu_user.clone();
            // Deny only FILE_READ_DATA on the disposable shortcut.
            let acl = |args: &[&str]| {
                let exe = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                    .join(r"System32\icacls.exe");
                assert!(std::process::Command::new(exe)
                    .arg(&file)
                    .args(args)
                    .output()
                    .unwrap()
                    .status
                    .success());
            };
            acl(&["/deny", "*S-1-1-0:(RD)"]);
            let denied = std::fs::File::open(&file).unwrap_err();
            let report = clean(&app, &paths, &item, true, false);
            acl(&["/remove:d", "*S-1-1-0"]);
            assert_eq!(denied.raw_os_error(), Some(5));
            assert!(
                report.locked_paths.is_empty() && !report.reboot_recommended(),
                "{report:?}"
            );
            assert!(
                report.results[0].message.contains("access denied"),
                "{report:?}"
            );
            assert_eq!(std::fs::read(file).unwrap(), b"lnk");
        }
    }

    #[test]
    fn cleanup_move_failure_is_reported_and_not_claimed_quarantined() {
        let run = run_cleanup(MoverBehavior::Fail, DeleteMode::RecycleBin, true);
        let report = &run.report;
        assert!(
            report.results.iter().any(|result| {
                result.status == CleanupStatus::Failed
                    && result.message.contains("quarantine failed")
            }),
            "{report:?}"
        );
        assert!(report
            .results
            .iter()
            .all(|result| result.status != CleanupStatus::Quarantined));
        assert!(run
            .paths
            .appdata
            .as_ref()
            .unwrap()
            .join("Acme Editor")
            .join("settings.bin")
            .is_file());
        if let Some(batch_dir) = &report.quarantine_directory {
            let manifest = load_manifest(batch_dir).unwrap();
            assert!(manifest.files.is_empty(), "{manifest:?}");
        }
    }

    #[test]
    fn cleanup_report_quarantine_directory_is_serde_compatible() {
        let legacy = r#"{"results":[],"backup_directory":null,"aborted":false}"#;
        let report: rbu_core::CleanupReport = serde_json::from_str(legacy).unwrap();
        assert_eq!(report.quarantine_directory, None);
        let mut with_batch = report.clone();
        with_batch.quarantine_directory = Some(PathBuf::from(r"C:\q\batch"));
        let json = serde_json::to_string(&with_batch).unwrap();
        assert!(json.contains("quarantine_directory"));
        let back: rbu_core::CleanupReport = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back.quarantine_directory,
            Some(PathBuf::from(r"C:\q\batch"))
        );
        let legacy_json = serde_json::to_string(&report).unwrap();
        assert!(!legacy_json.contains("quarantine_directory"));
    }

    #[test]
    fn golden_leftover_candidates_and_safety_classifications() {
        let (_temp, paths, app, fs, registry, shortcuts, install) = fixture();
        let expected_appdata = paths.appdata.as_ref().unwrap().join("Acme Editor");
        let expected_shortcut = paths
            .start_menu_user
            .as_ref()
            .unwrap()
            .join("Acme Editor.lnk");
        let expected_key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
        );
        let scanner = JunkScanner::new(fs, registry, shortcuts, paths);
        let report = scanner.scan(std::slice::from_ref(&app), &[]);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        let rows: Vec<_> = report
            .candidates
            .iter()
            .map(|candidate| {
                (
                    candidate.kind,
                    candidate.path.clone(),
                    candidate.registry_key.clone(),
                    candidate.confidence,
                    candidate.selected_by_default,
                    candidate.requires_review,
                    candidate.hard_blocked,
                    candidate.exact_auto_select,
                    candidate.manual_only,
                    candidate.reasons.clone(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                (
                    JunkKind::InstallDirectory,
                    Some(install),
                    None,
                    ConfidenceLevel::VeryGood,
                    true,
                    false,
                    false,
                    true,
                    false,
                    vec!["exact install location of removed app".to_string()],
                ),
                (
                    JunkKind::UninstallRegistryKey,
                    None,
                    Some(expected_key),
                    ConfidenceLevel::VeryGood,
                    true,
                    false,
                    false,
                    true,
                    false,
                    vec!["exact uninstall registry key of removed app".to_string()],
                ),
                (
                    JunkKind::AppDataDirectory,
                    Some(expected_appdata),
                    None,
                    ConfidenceLevel::Good,
                    false,
                    true,
                    false,
                    false,
                    false,
                    vec![
                        "Folder name matches the app.".to_string(),
                        "May contain settings or personal data.".to_string(),
                    ],
                ),
                (
                    JunkKind::StartMenuShortcut,
                    Some(expected_shortcut),
                    None,
                    ConfidenceLevel::Good,
                    true,
                    false,
                    false,
                    true,
                    false,
                    vec!["shortcut target is inside the removed install location".to_string()],
                ),
            ]
        );
    }
}
