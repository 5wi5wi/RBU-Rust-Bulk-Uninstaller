//! Hermetic registry tests for the curated deep leftover roots.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rbu_core::junk::{
    verify_backup_directory, CleanupEngine, CleanupOptions, CleanupStatus, JunkReport,
    JunkScanDepth, JunkScanner, TaskFolders, VerifiedBackup,
};
use rbu_core::model::{AppEntry, AppSource};
use rbu_core::paths::SystemPaths;
use rbu_core::ports::{
    DeleteMode, FileRemover, FileWriter, RealFileSystem, RegistryData, RegistryError, RegistryHive,
    RegistryKey, RegistryReader, RegistryValue, RegistryValueKind, RegistryView, RegistryWriter,
    RemoveError, RemoveOutcome, ShortcutError, ShortcutResolver,
};
use rbu_core::safety::{CuratedRegistryFamily, CURATED_REGISTRY_ROOTS};

#[derive(Default)]
struct TestRegistry {
    entries: Mutex<HashMap<RegistryKey, Vec<RegistryValue>>>,
    deleted_trees: Mutex<Vec<RegistryKey>>,
    deleted_empty: Mutex<Vec<RegistryKey>>,
    deleted_values: Mutex<Vec<(RegistryKey, RegistryValue)>>,
    values_reads: Mutex<HashMap<String, usize>>,
    subkey_reads: Mutex<HashMap<String, usize>>,
}

fn read_key(key: &RegistryKey) -> String {
    format!(
        "{}:{:?}:{}",
        key.hive as u8,
        key.view as u8,
        key.path.to_lowercase()
    )
}

impl TestRegistry {
    fn insert_key(&self, key: RegistryKey) {
        self.entries.lock().unwrap().entry(key).or_default();
    }

    fn insert_value(&self, key: RegistryKey, value: RegistryValue) {
        let mut entries = self.entries.lock().unwrap();
        let target = entries
            .keys()
            .find(|existing| {
                existing.hive == key.hive
                    && existing.view == key.view
                    && existing.path.eq_ignore_ascii_case(&key.path)
            })
            .cloned()
            .unwrap_or(key);
        entries.entry(target).or_default().push(value);
    }

    fn get_values(&self, key: &RegistryKey) -> Vec<RegistryValue> {
        let entries = self.entries.lock().unwrap();
        entries
            .iter()
            .find(|(existing, _)| {
                existing.hive == key.hive
                    && existing.view == key.view
                    && existing.path.eq_ignore_ascii_case(&key.path)
            })
            .map(|(_, values)| values.clone())
            .unwrap_or_default()
    }

    fn replace_values(&self, key: &RegistryKey, values: Vec<RegistryValue>) {
        let mut entries = self.entries.lock().unwrap();
        let target = entries
            .keys()
            .find(|existing| {
                existing.hive == key.hive
                    && existing.view == key.view
                    && existing.path.eq_ignore_ascii_case(&key.path)
            })
            .cloned()
            .unwrap_or_else(|| key.clone());
        entries.insert(target, values);
    }

    fn key_exists_ci(&self, key: &RegistryKey) -> bool {
        self.entries.lock().unwrap().keys().any(|existing| {
            existing.hive == key.hive
                && existing.view == key.view
                && existing.path.eq_ignore_ascii_case(&key.path)
        })
    }

    fn removed_trees(&self) -> Vec<RegistryKey> {
        self.deleted_trees.lock().unwrap().clone()
    }

    fn removed_empty(&self) -> Vec<RegistryKey> {
        self.deleted_empty.lock().unwrap().clone()
    }

    fn read_count(&self, key: &RegistryKey, operation: &str) -> usize {
        let map = match operation {
            "values" => self.values_reads.lock().unwrap(),
            _ => self.subkey_reads.lock().unwrap(),
        };
        map.get(&read_key(key)).copied().unwrap_or(0)
    }
}

impl RegistryReader for TestRegistry {
    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        *self
            .subkey_reads
            .lock()
            .unwrap()
            .entry(read_key(key))
            .or_default() += 1;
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
        names.dedup();
        Ok(names)
    }

    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        *self
            .values_reads
            .lock()
            .unwrap()
            .entry(read_key(key))
            .or_default() += 1;
        Ok(self.get_values(key))
    }

    fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
        Ok(self.key_exists_ci(key))
    }
}

fn same_raw(left: &RegistryValue, right: &RegistryValue) -> bool {
    left.name.eq_ignore_ascii_case(&right.name)
        && left.raw_type == right.raw_type
        && left.raw_bytes == right.raw_bytes
}

impl RegistryWriter for TestRegistry {
    fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        self.deleted_trees.lock().unwrap().push(key.clone());
        let prefix = format!("{}\\", key.path.to_lowercase());
        self.entries.lock().unwrap().retain(|candidate, _| {
            if candidate.hive != key.hive || candidate.view != key.view {
                return true;
            }
            let path = candidate.path.to_lowercase();
            !(path == key.path.to_lowercase() || path.starts_with(&prefix))
        });
        Ok(())
    }

    fn delete_empty_key(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        self.deleted_empty.lock().unwrap().push(key.clone());
        self.entries.lock().unwrap().retain(|candidate, _| {
            !(candidate.hive == key.hive
                && candidate.view == key.view
                && candidate.path.eq_ignore_ascii_case(&key.path))
        });
        Ok(())
    }

    fn delete_matching_value(
        &self,
        key: &RegistryKey,
        value: &RegistryValue,
    ) -> Result<(), RegistryError> {
        self.deleted_values
            .lock()
            .unwrap()
            .push((key.clone(), value.clone()));
        let mut entries = self.entries.lock().unwrap();
        let Some(target) = entries
            .keys()
            .find(|existing| {
                existing.hive == key.hive
                    && existing.view == key.view
                    && existing.path.eq_ignore_ascii_case(&key.path)
            })
            .cloned()
        else {
            return Err(RegistryError::new(2, "key not found"));
        };
        let Some(values) = entries.get_mut(&target) else {
            return Err(RegistryError::new(2, "key not found"));
        };
        let Some(position) = values
            .iter()
            .position(|candidate| same_raw(candidate, value))
        else {
            return Err(RegistryError::new(0, "value changed"));
        };
        values.remove(position);
        Ok(())
    }
}

use rbu_core::ports::RealFileWriter as RealWriter;

struct NeverRemover;

impl FileRemover for NeverRemover {
    fn remove(&self, _path: &Path, _mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        Err(RemoveError::new(1, "unexpected file deletion"))
    }
}

struct NoShortcuts;

impl ShortcutResolver for NoShortcuts {
    fn resolve(&self, _shortcut: &Path) -> Result<PathBuf, ShortcutError> {
        Err(ShortcutError::new(1, "no shortcuts in fixture"))
    }
}

struct Fixture {
    _temp: tempfile::TempDir,
    paths: SystemPaths,
    install: PathBuf,
    app: AppEntry,
    registry: Arc<TestRegistry>,
    backup_root: PathBuf,
}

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

fn make_fixture() -> Fixture {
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
    let mut app = AppEntry::new("app:acme", "Acme Editor", AppSource::Registry);
    app.publisher = Some("Acme".into());
    app.install_location = Some(install.clone());
    app.registry_key = Some(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Acme\Acme Editor",
    ));
    let backup_root = root.join("backups");
    Fixture {
        _temp: temp,
        paths,
        install,
        app,
        registry: Arc::new(TestRegistry::default()),
        backup_root,
    }
}

fn curated_root(family: CuratedRegistryFamily) -> RegistryKey {
    let root = CURATED_REGISTRY_ROOTS
        .iter()
        .find(|root| {
            root.family == family && !root.path.to_ascii_lowercase().contains("wow6432node")
        })
        .unwrap();
    RegistryKey::new(root.hive, root.view, root.path)
}

fn curated_root_for(family: CuratedRegistryFamily, hive: RegistryHive) -> RegistryKey {
    let root = CURATED_REGISTRY_ROOTS
        .iter()
        .find(|root| {
            root.family == family
                && root.hive == hive
                && !root.path.to_ascii_lowercase().contains("wow6432node")
        })
        .unwrap();
    RegistryKey::new(root.hive, root.view, root.path)
}

fn string_value(name: &str, data: &str) -> RegistryValue {
    RegistryValue::new(
        name,
        RegistryValueKind::String,
        RegistryData::String(data.into()),
    )
}

fn dword_value(name: &str, data: u32) -> RegistryValue {
    RegistryValue::new(name, RegistryValueKind::Dword, RegistryData::Dword(data))
}

fn scan(
    fixture: &Fixture,
    apps: &[AppEntry],
    remaining: &[AppEntry],
    depth: JunkScanDepth,
) -> JunkReport {
    let scanner = JunkScanner::new(
        Arc::new(RealFileSystem),
        fixture.registry.clone(),
        Arc::new(NoShortcuts),
        fixture.paths.clone(),
    )
    .with_depth(depth);
    scanner.scan(apps, remaining)
}

fn family_candidates(
    report: &JunkReport,
    family: CuratedRegistryFamily,
) -> Vec<rbu_core::JunkCandidate> {
    report
        .candidates
        .iter()
        .filter(|candidate| {
            candidate
                .curated
                .as_ref()
                .is_some_and(|evidence| evidence.family == family)
        })
        .cloned()
        .collect()
}

fn options(backup_root: &Path, reviewed: bool) -> CleanupOptions {
    CleanupOptions {
        min_confidence: if reviewed {
            rbu_core::ConfidenceLevel::Questionable
        } else {
            rbu_core::ConfidenceLevel::Good
        },
        allow_questionable: reviewed,
        reviewed_user_data: reviewed,
        backup_root: Some(backup_root.to_path_buf()),
        ..CleanupOptions::default()
    }
}

fn cleanup(
    fixture: &Fixture,
    candidates: &[rbu_core::JunkCandidate],
    remaining: &[AppEntry],
    reviewed: bool,
) -> rbu_core::CleanupReport {
    cleanup_with(
        fixture,
        candidates,
        remaining,
        reviewed,
        Arc::new(RealWriter),
    )
}

fn cleanup_with(
    fixture: &Fixture,
    candidates: &[rbu_core::JunkCandidate],
    remaining: &[AppEntry],
    reviewed: bool,
    file_writer: Arc<dyn FileWriter>,
) -> rbu_core::CleanupReport {
    let reader: Arc<dyn RegistryReader> = fixture.registry.clone();
    let writer: Arc<dyn RegistryWriter> = fixture.registry.clone();
    CleanupEngine::new(
        Arc::new(RealFileSystem),
        reader,
        writer,
        Arc::new(NeverRemover),
        file_writer,
        fixture.paths.clone(),
        options(&fixture.backup_root, reviewed),
    )
    .run(candidates, std::slice::from_ref(&fixture.app), remaining)
}

fn decode_utf16(bytes: &[u8]) -> String {
    String::from_utf16(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes(*chunk))
            .collect::<Vec<_>>(),
    )
    .unwrap()
}

fn verified(directory: &Path) -> (VerifiedBackup, Vec<(String, String)>) {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["version"], 2);
    for entry in manifest["entries"].as_array().unwrap() {
        assert_eq!(entry["sha256"].as_str().unwrap().len(), 64);
    }
    let backup = verify_backup_directory(directory).unwrap();
    let mut texts = Vec::new();
    for file in &backup.files {
        let bytes = std::fs::read(&file.path).unwrap();
        texts.push((file.file.clone(), decode_utf16(&bytes)));
    }
    (backup, texts)
}

fn seed_value_family(
    fixture: &Fixture,
    family: CuratedRegistryFamily,
    app: &AppEntry,
    evidence_path: &Path,
    seed_key: &RegistryKey,
) {
    let root = if seed_key.path.is_empty() {
        curated_root(family)
    } else {
        seed_key.clone()
    };
    fixture.registry.insert_key(root.clone());
    match family {
        CuratedRegistryFamily::MuiCache => fixture.registry.insert_value(
            root,
            string_value(
                &format!("\"{}\".FriendlyAppName", evidence_path.display()),
                &app.display_name,
            ),
        ),
        CuratedRegistryFamily::AppCompatLayers => fixture.registry.insert_value(
            root,
            string_value(&evidence_path.display().to_string(), "~ RUNASADMIN"),
        ),
        CuratedRegistryFamily::CompatStore => fixture.registry.insert_value(
            root,
            RegistryValue::new(
                evidence_path.display().to_string(),
                RegistryValueKind::Binary,
                RegistryData::Binary(vec![1, 2, 3, 4]),
            ),
        ),
        CuratedRegistryFamily::FirewallRules => fixture.registry.insert_value(
            root,
            string_value(
                "{11111111-1111-1111-1111-111111111111}",
                &format!("v2.30|Action=Allow|App={}|Dir=Out", evidence_path.display()),
            ),
        ),
        CuratedRegistryFamily::RegisteredApplications => fixture.registry.insert_value(
            root,
            string_value(&app.display_name, r"Software\Acme\Acme Editor\Capabilities"),
        ),
        CuratedRegistryFamily::AppPaths => {
            let leaf = root.child("editor.exe");
            fixture.registry.insert_key(leaf.clone());
            fixture.registry.insert_value(
                leaf.clone(),
                string_value("", &evidence_path.display().to_string()),
            );
            fixture.registry.insert_value(
                leaf,
                string_value("Path", &evidence_path.display().to_string()),
            );
        }
        CuratedRegistryFamily::EventLogApplication => {
            let leaf = root.child("AcmeSource");
            fixture.registry.insert_key(leaf.clone());
            fixture.registry.insert_value(
                leaf.clone(),
                string_value("EventMessageFile", &evidence_path.display().to_string()),
            );
            fixture
                .registry
                .insert_value(leaf, dword_value("TypesSupported", 7));
        }
        CuratedRegistryFamily::MsConfigStartupReg => {
            let leaf = root.child("AcmeEntry");
            fixture.registry.insert_key(leaf.clone());
            fixture.registry.insert_value(
                leaf.clone(),
                string_value(
                    "command",
                    &format!("\"{}\" --startup", evidence_path.display()),
                ),
            );
            fixture.registry.insert_value(
                leaf,
                string_value("item", &evidence_path.display().to_string()),
            );
        }
    }
}

const ALL_FAMILIES: [CuratedRegistryFamily; 8] = [
    CuratedRegistryFamily::AppPaths,
    CuratedRegistryFamily::MuiCache,
    CuratedRegistryFamily::AppCompatLayers,
    CuratedRegistryFamily::CompatStore,
    CuratedRegistryFamily::RegisteredApplications,
    CuratedRegistryFamily::FirewallRules,
    CuratedRegistryFamily::EventLogApplication,
    CuratedRegistryFamily::MsConfigStartupReg,
];

#[test]
fn all_curated_roots_are_safe_off_and_moderate_advanced_on() {
    let fixture = make_fixture();
    for family in ALL_FAMILIES {
        seed_value_family(
            &fixture,
            family,
            &fixture.app,
            &fixture.install.join("editor.exe"),
            &RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, ""),
        );
    }
    for depth in [
        JunkScanDepth::Safe,
        JunkScanDepth::Moderate,
        JunkScanDepth::Advanced,
    ] {
        let report = scan(&fixture, std::slice::from_ref(&fixture.app), &[], depth);
        let count = report
            .candidates
            .iter()
            .filter(|candidate| candidate.curated.is_some())
            .count();
        if depth == JunkScanDepth::Safe {
            assert_eq!(count, 0, "Safe must not scan curated roots");
        } else {
            assert_eq!(count, 8, "{depth} should find all curated families");
        }
    }
}

#[test]
fn curated_roots_are_snapshotted_once_with_multiple_apps() {
    let fixture = make_fixture();
    let mut other = AppEntry::new("app:beta", "Beta App", AppSource::Registry);
    other.install_location = Some(
        fixture
            .paths
            .program_files
            .as_ref()
            .unwrap()
            .join(r"Beta\Beta App"),
    );
    std::fs::create_dir_all(other.install_location.as_ref().unwrap()).unwrap();
    for (family, app) in [
        (CuratedRegistryFamily::MuiCache, &fixture.app),
        (CuratedRegistryFamily::MuiCache, &other),
    ] {
        seed_value_family(
            &fixture,
            family,
            app,
            &app.install_location.as_ref().unwrap().join("editor.exe"),
            &RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
            ),
        );
    }
    for app in [&fixture.app, &other] {
        seed_value_family(
            &fixture,
            CuratedRegistryFamily::AppPaths,
            app,
            &app.install_location.as_ref().unwrap().join("editor.exe"),
            &curated_root(CuratedRegistryFamily::AppPaths),
        );
    }
    let mui = curated_root(CuratedRegistryFamily::MuiCache);
    let app_paths = curated_root(CuratedRegistryFamily::AppPaths);
    fixture.registry.values_reads.lock().unwrap().clear();
    fixture.registry.subkey_reads.lock().unwrap().clear();
    let report = scan(
        &fixture,
        &[fixture.app.clone(), other],
        &[],
        JunkScanDepth::Moderate,
    );
    assert!(report.candidates.iter().any(|c| c.curated.is_some()));
    assert_eq!(fixture.registry.read_count(&mui, "values"), 1);
    assert_eq!(fixture.registry.read_count(&app_paths, "subkeys"), 1);
}

fn run_value_cleanup(family: CuratedRegistryFamily) {
    let fixture = make_fixture();
    let root = curated_root(family);
    seed_value_family(
        &fixture,
        family,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &root,
    );
    let unrelated = string_value("OtherApp", "C:\\Other\\app.exe");
    fixture
        .registry
        .insert_value(root.clone(), unrelated.clone());
    if family == CuratedRegistryFamily::RegisteredApplications {
        fixture.registry.insert_key(RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Acme\Acme Editor",
        ));
    }
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, family);
    assert_eq!(candidates.len(), 1, "{family:?} candidate");
    let candidate = &candidates[0];
    assert!(candidate.registration.is_some(), "{family:?}");
    assert!(candidate.registry_key.is_none(), "{family:?} value target");
    assert!(candidate.selected_by_default, "{family:?} exact safe");
    assert!(
        !candidate.requires_review,
        "{family:?} should not need review"
    );
    assert!(!candidate.match_reason.is_empty());
    let before = fixture.registry.get_values(&root);
    let done = cleanup(&fixture, &candidates, &[], false);
    assert_eq!(
        done.results
            .iter()
            .filter(|result| result.status == CleanupStatus::Cleaned)
            .count(),
        1,
        "{family:?}: {:?}",
        done.results
    );
    assert!(
        fixture.registry.key_exists_ci(&root),
        "{family:?} parent kept"
    );
    let after = fixture.registry.get_values(&root);
    assert_eq!(after.len(), before.len() - 1, "{family:?}");
    assert!(after.iter().any(|value| value.name == "OtherApp"));
    assert!(fixture.registry.removed_trees().is_empty(), "{family:?}");
    assert!(fixture.registry.removed_empty().is_empty(), "{family:?}");
    let (backup, texts) = verified(done.backup_directory.as_deref().unwrap());
    assert_eq!(backup.entries.len(), 1, "{family:?}");
    assert_eq!(backup.entries[0].hive, root.hive, "{family:?}");
    assert_eq!(backup.entries[0].view, root.view, "{family:?}");
    assert_eq!(
        backup.entries[0].key.to_lowercase(),
        root.path.to_lowercase()
    );
    let text = &texts[0].1;
    assert!(
        text.contains("Windows Registry Editor Version 5.00"),
        "{family:?}"
    );
    assert!(
        !text.contains("OtherApp"),
        "{family:?} exported unrelated value"
    );
}

#[test]
fn value_families_delete_only_the_matching_value() {
    for family in [
        CuratedRegistryFamily::MuiCache,
        CuratedRegistryFamily::AppCompatLayers,
        CuratedRegistryFamily::CompatStore,
        CuratedRegistryFamily::RegisteredApplications,
        CuratedRegistryFamily::FirewallRules,
    ] {
        run_value_cleanup(family);
    }
}

fn run_key_cleanup(family: CuratedRegistryFamily) {
    let fixture = make_fixture();
    let root = curated_root(family);
    fixture.registry.insert_key(root.clone());
    seed_value_family(
        &fixture,
        family,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &root,
    );
    let leaf = if family == CuratedRegistryFamily::AppPaths {
        root.child("editor.exe")
    } else if family == CuratedRegistryFamily::EventLogApplication {
        root.child("AcmeSource")
    } else {
        root.child("AcmeEntry")
    };
    let sibling = root.child("Sibling");
    fixture.registry.insert_key(sibling.clone());
    fixture
        .registry
        .insert_value(sibling.clone(), string_value("keep", "value"));
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, family);
    assert_eq!(candidates.len(), 1, "{family:?}");
    let candidate = &candidates[0];
    assert_eq!(candidate.registry_key.as_ref(), Some(&leaf), "{family:?}");
    assert!(!candidate.hard_blocked, "{family:?}");
    if family == CuratedRegistryFamily::EventLogApplication {
        assert!(candidate.requires_review);
        assert!(!candidate.selected_by_default);
    } else {
        assert!(!candidate.requires_review);
        assert!(candidate.selected_by_default);
    }
    let reviewed = family == CuratedRegistryFamily::EventLogApplication;
    let done = cleanup(&fixture, &candidates, &[], reviewed);
    assert_eq!(
        done.results
            .iter()
            .filter(|result| result.status == CleanupStatus::Cleaned)
            .count(),
        1,
        "{family:?}: {:?}",
        done.results
    );
    assert!(
        !fixture.registry.key_exists_ci(&leaf),
        "{family:?} leaf gone"
    );
    assert!(
        fixture.registry.key_exists_ci(&root),
        "{family:?} container kept"
    );
    assert!(
        fixture.registry.key_exists_ci(&sibling),
        "{family:?} sibling kept"
    );
    assert_eq!(
        fixture.registry.removed_trees(),
        vec![leaf.clone()],
        "{family:?}"
    );
    assert!(fixture.registry.removed_empty().is_empty());
    let (backup, texts) = verified(done.backup_directory.as_deref().unwrap());
    assert_eq!(backup.entries.len(), 1, "{family:?}");
    assert_eq!(backup.entries[0].hive, leaf.hive, "{family:?}");
    assert_eq!(backup.entries[0].view, leaf.view, "{family:?}");
    assert_eq!(
        backup.entries[0].key.to_lowercase(),
        leaf.path.to_lowercase()
    );
    assert!(!backup.entries[0].key.to_lowercase().contains("sibling"));
    let text = &texts[0].1;
    assert!(text.contains("Windows Registry Editor Version 5.00"));
    assert!(text.to_lowercase().contains(&leaf.path.to_lowercase()));
    assert!(!text.contains("\\Sibling"));
}

#[test]
fn key_families_delete_only_the_matching_leaf() {
    for family in [
        CuratedRegistryFamily::AppPaths,
        CuratedRegistryFamily::EventLogApplication,
        CuratedRegistryFamily::MsConfigStartupReg,
    ] {
        run_key_cleanup(family);
    }
}

#[test]
fn value_raw_data_and_type_mismatch_blocks_deletion() {
    for family in [
        CuratedRegistryFamily::MuiCache,
        CuratedRegistryFamily::AppCompatLayers,
        CuratedRegistryFamily::CompatStore,
        CuratedRegistryFamily::RegisteredApplications,
        CuratedRegistryFamily::FirewallRules,
    ] {
        let fixture = make_fixture();
        let root = curated_root(family);
        seed_value_family(
            &fixture,
            family,
            &fixture.app,
            &fixture.install.join("editor.exe"),
            &root,
        );
        if family == CuratedRegistryFamily::RegisteredApplications {
            fixture.registry.insert_key(RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                r"Software\Acme\Acme Editor",
            ));
        }
        let report = scan(
            &fixture,
            std::slice::from_ref(&fixture.app),
            &[],
            JunkScanDepth::Moderate,
        );
        let candidates = family_candidates(&report, family);
        assert_eq!(candidates.len(), 1);
        let values = fixture.registry.get_values(&root);
        let mut changed = values.clone();
        for value in &mut changed {
            value.raw_type = value.raw_type.wrapping_add(1);
        }
        fixture.registry.replace_values(&root, changed.clone());
        let done = cleanup(&fixture, &candidates, &[], false);
        assert!(
            done.results
                .iter()
                .all(|result| result.status != CleanupStatus::Cleaned),
            "{family:?}: {:?}",
            done.results
        );
        assert_eq!(fixture.registry.get_values(&root), changed);
    }
}

#[test]
fn key_unexpected_child_or_changed_value_blocks_deletion() {
    for family in [
        CuratedRegistryFamily::AppPaths,
        CuratedRegistryFamily::EventLogApplication,
        CuratedRegistryFamily::MsConfigStartupReg,
    ] {
        for unexpected_child in [false, true] {
            let fixture = make_fixture();
            let root = curated_root(family);
            fixture.registry.insert_key(root.clone());
            seed_value_family(
                &fixture,
                family,
                &fixture.app,
                &fixture.install.join("editor.exe"),
                &root,
            );
            let leaf = if family == CuratedRegistryFamily::AppPaths {
                root.child("editor.exe")
            } else if family == CuratedRegistryFamily::EventLogApplication {
                root.child("AcmeSource")
            } else {
                root.child("AcmeEntry")
            };
            let report = scan(
                &fixture,
                std::slice::from_ref(&fixture.app),
                &[],
                JunkScanDepth::Moderate,
            );
            let candidates = family_candidates(&report, family);
            assert_eq!(candidates.len(), 1);
            if unexpected_child {
                fixture.registry.insert_key(leaf.child("NewChild"));
            } else {
                fixture
                    .registry
                    .insert_value(leaf.clone(), string_value("NewValue", "changed"));
            }
            let done = cleanup(
                &fixture,
                &candidates,
                &[],
                family == CuratedRegistryFamily::EventLogApplication,
            );
            assert!(
                done.results
                    .iter()
                    .all(|result| result.status != CleanupStatus::Cleaned),
                "{family:?}: {:?}",
                done.results
            );
            assert!(fixture.registry.key_exists_ci(&leaf));
            assert!(fixture.registry.removed_trees().is_empty());
        }
    }
}

struct MutatingWriter {
    inner: RealWriter,
    registry: Arc<TestRegistry>,
    leaf: RegistryKey,
    value: RegistryValue,
    mutate_value: bool,
}

impl FileWriter for MutatingWriter {
    fn reserve_backup(&self, root: &Path) -> std::io::Result<PathBuf> {
        self.inner.reserve_backup(root)
    }
    fn verify_backup(&self, root: &Path, manifest: &[u8]) -> std::io::Result<()> {
        self.inner.verify_backup(root, manifest)
    }

    fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
        self.inner.create_dir_all(path)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.write(path, bytes)?;
        if path.file_name().is_some_and(|name| name == "manifest.json") {
            if self.mutate_value {
                self.registry
                    .insert_value(self.leaf.clone(), self.value.clone());
            } else {
                self.registry.insert_key(self.leaf.child("AfterBackup"));
            }
        }
        Ok(())
    }
}

#[test]
fn key_is_revalidated_after_backup_before_delete_tree() {
    for family in [
        CuratedRegistryFamily::AppPaths,
        CuratedRegistryFamily::EventLogApplication,
        CuratedRegistryFamily::MsConfigStartupReg,
    ] {
        let fixture = make_fixture();
        let root = curated_root(family);
        fixture.registry.insert_key(root.clone());
        seed_value_family(
            &fixture,
            family,
            &fixture.app,
            &fixture.install.join("editor.exe"),
            &root,
        );
        let leaf = if family == CuratedRegistryFamily::AppPaths {
            root.child("editor.exe")
        } else if family == CuratedRegistryFamily::EventLogApplication {
            root.child("AcmeSource")
        } else {
            root.child("AcmeEntry")
        };
        let report = scan(
            &fixture,
            std::slice::from_ref(&fixture.app),
            &[],
            JunkScanDepth::Moderate,
        );
        let candidates = family_candidates(&report, family);
        assert_eq!(candidates.len(), 1);
        let reader: Arc<dyn RegistryReader> = fixture.registry.clone();
        let writer: Arc<dyn RegistryWriter> = fixture.registry.clone();
        let engine = CleanupEngine::new(
            Arc::new(RealFileSystem),
            reader,
            writer,
            Arc::new(NeverRemover),
            Arc::new(MutatingWriter {
                inner: RealWriter,
                registry: fixture.registry.clone(),
                leaf: leaf.clone(),
                value: string_value("AfterBackup", "changed"),
                mutate_value: true,
            }),
            fixture.paths.clone(),
            options(
                &fixture.backup_root,
                family == CuratedRegistryFamily::EventLogApplication,
            ),
        );
        let done = engine.run(&candidates, std::slice::from_ref(&fixture.app), &[]);
        assert!(
            done.backup_directory.is_some(),
            "{family:?}: {:?}",
            done.results
        );
        assert!(
            done.results
                .iter()
                .all(|result| result.status != CleanupStatus::Cleaned),
            "{family:?}: {:?}",
            done.results
        );
        assert!(fixture.registry.key_exists_ci(&leaf), "{family:?}");
        assert!(fixture.registry.removed_trees().is_empty(), "{family:?}");
    }
}

fn assert_no_candidates(fixture: &Fixture, family: CuratedRegistryFamily, remaining: &[AppEntry]) {
    let report = scan(
        fixture,
        std::slice::from_ref(&fixture.app),
        remaining,
        JunkScanDepth::Moderate,
    );
    assert!(
        family_candidates(&report, family).is_empty(),
        "{family:?} produced an unsafe candidate: {:#?}",
        family_candidates(&report, family)
    );
}

#[test]
fn curated_roots_reject_outside_sibling_and_unresolved_paths() {
    for family in ALL_FAMILIES {
        if family == CuratedRegistryFamily::RegisteredApplications {
            continue;
        }
        for kind in 0..3 {
            let fixture = make_fixture();
            let bad = match kind {
                0 => fixture
                    .paths
                    .program_files
                    .as_ref()
                    .unwrap()
                    .join(r"Other\editor.exe"),
                1 => fixture
                    .install
                    .parent()
                    .unwrap()
                    .join(r"Acme Editor2\editor.exe"),
                _ => PathBuf::from(r"%RBU_UNRESOLVED_VARIABLE%\editor.exe"),
            };
            let root = curated_root(family);
            fixture.registry.insert_key(root.clone());
            seed_value_family(&fixture, family, &fixture.app, &bad, &root);
            assert_no_candidates(&fixture, family, &[]);
        }
    }
}

#[test]
fn curated_roots_reject_system_shared_and_generic_install_dirs() {
    for kind in 0..8 {
        for family in ALL_FAMILIES {
            if family == CuratedRegistryFamily::RegisteredApplications {
                continue;
            }
            let fixture = make_fixture();
            let install = match kind {
                0 => fixture.paths.windows_dir.as_ref().unwrap().join("System32"),
                1 => fixture.paths.program_files.clone().unwrap(),
                2 => fixture.paths.program_data.clone().unwrap(),
                3 => fixture.paths.user_profile.clone().unwrap(),
                4 => fixture.paths.local_appdata.clone().unwrap(),
                5 => fixture.paths.common_program_files.clone().unwrap(),
                6 => PathBuf::from(r"C:\"),
                _ => PathBuf::from(r"relative\app"),
            };
            let mut app = fixture.app.clone();
            app.install_location = Some(install.clone());
            let root = curated_root(family);
            fixture.registry.insert_key(root.clone());
            seed_value_family(&fixture, family, &app, &install.join("editor.exe"), &root);
            let report = scan(&fixture, &[app], &[], JunkScanDepth::Moderate);
            assert!(
                family_candidates(&report, family).is_empty(),
                "{family:?} accepted generic install dir {}",
                install.display()
            );
        }
    }
}

#[test]
fn curated_roots_reject_install_dirs_shared_with_remaining_apps() {
    for family in ALL_FAMILIES {
        if family == CuratedRegistryFamily::RegisteredApplications {
            continue;
        }
        let fixture = make_fixture();
        let root = curated_root(family);
        fixture.registry.insert_key(root.clone());
        seed_value_family(
            &fixture,
            family,
            &fixture.app,
            &fixture.install.join("editor.exe"),
            &root,
        );
        let mut remaining = AppEntry::new("app:kept", "Kept App", AppSource::Registry);
        remaining.install_location = Some(fixture.install.clone());
        assert_no_candidates(&fixture, family, &[remaining]);
    }
}

#[test]
fn firewall_requires_an_exact_app_field_not_the_rule_name() {
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::FirewallRules);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.install.join("editor.exe").display().to_string(),
            &format!(
                "v2.30|Action=Allow|Application={}|Dir=Out",
                fixture.install.join("editor.exe").display()
            ),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::FirewallRules, &[]);
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::FirewallRules);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            "{rule}",
            &format!(
                "v2.30|Action=Allow|App={}|App={}",
                fixture.install.join("editor.exe").display(),
                fixture
                    .paths
                    .program_files
                    .as_ref()
                    .unwrap()
                    .join(r"Other\other.exe")
                    .display()
            ),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::FirewallRules, &[]);
    // A rule name that looks like a path must not create a candidate by itself.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::FirewallRules);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.install.join("editor.exe").display().to_string(),
            "v2.30|Action=Allow|Dir=Out",
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::FirewallRules, &[]);
}

#[test]
fn eventlog_and_msconfig_reject_mixed_path_lists_and_wrong_fields() {
    // EventMessageFile semicolon list: one outside entry must block the leaf.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::EventLogApplication);
    let leaf = root.child("AcmeSource");
    fixture.registry.insert_key(root);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf.clone(),
        string_value(
            "EventMessageFile",
            &format!(
                "{};{}",
                fixture.install.join("msg.dll").display(),
                fixture
                    .paths
                    .program_files
                    .as_ref()
                    .unwrap()
                    .join(r"Other\msg.dll")
                    .display()
            ),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::EventLogApplication, &[]);
    // Missing EventMessageFile.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::EventLogApplication);
    let leaf = root.child("AcmeSource");
    fixture.registry.insert_key(root);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf,
        string_value(
            "CategoryMessageFile",
            &fixture.install.join("cat.dll").display().to_string(),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::EventLogApplication, &[]);
    // MSConfig: command inside but item outside.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::MsConfigStartupReg);
    let leaf = root.child("AcmeEntry");
    fixture.registry.insert_key(root);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf.clone(),
        string_value(
            "command",
            &fixture.install.join("editor.exe").display().to_string(),
        ),
    );
    fixture.registry.insert_value(
        leaf,
        string_value(
            "item",
            &fixture
                .paths
                .program_files
                .as_ref()
                .unwrap()
                .join(r"Other\editor.exe")
                .display()
                .to_string(),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::MsConfigStartupReg, &[]);
    // App Paths: default inside but Path outside.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::AppPaths);
    let leaf = root.child("editor.exe");
    fixture.registry.insert_key(root);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf.clone(),
        string_value(
            "",
            &fixture.install.join("editor.exe").display().to_string(),
        ),
    );
    fixture.registry.insert_value(
        leaf,
        string_value(
            "Path",
            &fixture
                .paths
                .program_files
                .as_ref()
                .unwrap()
                .join(r"Other")
                .display()
                .to_string(),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::AppPaths, &[]);
}

#[test]
fn r12_app_paths_require_every_directory_to_belong_to_app() {
    for case in ["private", "foreign", "empty", "expanded"] {
        let fixture = make_fixture();
        let family = CuratedRegistryFamily::AppPaths;
        let root = curated_root(family);
        let leaf = root.child("editor.exe");
        let dir = fixture.install.display();
        let value = match case {
            "private" => format!(r#""{dir}\bin";"{dir}\lib""#),
            "foreign" => format!(r"{dir}\bin;C:\Other\lib"),
            "expanded" => format!(r"{dir}\bin;%SystemRoot%\System32"),
            _ => format!(r"{dir}\bin;"),
        };
        fixture.registry.insert_key(root);
        fixture.registry.insert_key(leaf.clone());
        fixture.registry.insert_value(
            leaf.clone(),
            string_value("", &format!(r"{dir}\editor.exe")),
        );
        fixture
            .registry
            .insert_value(leaf.clone(), string_value("Path", &value));
        if case == "private" {
            let report = scan(
                &fixture,
                std::slice::from_ref(&fixture.app),
                &[],
                JunkScanDepth::Moderate,
            );
            let candidates = family_candidates(&report, family);
            assert_eq!(candidates.len(), 1);
            let result = cleanup(&fixture, &candidates, &[], true);
            assert!(
                result
                    .results
                    .iter()
                    .any(|r| r.status == CleanupStatus::Cleaned),
                "{result:?}"
            );
            assert!(!fixture.registry.key_exists_ci(&leaf));
        } else {
            assert_no_candidates(&fixture, family, &[]);
        }
    }
}

#[test]
fn r12_registered_application_checks_both_views_and_rechecks_ownership() {
    let fixture = make_fixture();
    let family = CuratedRegistryFamily::RegisteredApplications;
    let root = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\WOW6432Node\RegisteredApplications",
    );
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.app.display_name,
            r"Software\Acme\Acme Editor\Capabilities",
        ),
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let initial = family_candidates(&report, family);
    assert_eq!(initial.len(), 1);
    let mut other = AppEntry::new("other", "Unrelated", AppSource::Registry);
    let key = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native32,
        r"Software\Acme\Acme Editor",
    );
    other.registry_key = Some(key.clone());
    assert_no_candidates(&fixture, family, std::slice::from_ref(&other));
    let blocked = cleanup(&fixture, &initial, &[other], true);
    assert!(blocked
        .results
        .iter()
        .all(|r| r.status != CleanupStatus::Cleaned));
    fixture.registry.insert_key(key);
    assert_no_candidates(&fixture, family, &[]);
    let blocked = cleanup(&fixture, &initial, &[], true);
    assert!(blocked
        .results
        .iter()
        .all(|r| r.status != CleanupStatus::Cleaned));
    assert_eq!(fixture.registry.get_values(&root).len(), 1);
}

#[test]
fn registered_applications_correlate_uninstall_entries_with_scope_checks() {
    let mut fixture = make_fixture();
    let uninstall = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
    );
    fixture.app.registry_key = Some(uninstall.clone());
    fixture.registry.insert_key(uninstall);
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.app.display_name,
            r"Software\Acme\Acme Editor\Capabilities",
        ),
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::RegisteredApplications);
    assert_eq!(candidates.len(), 1, "{report:#?}");
    assert!(candidates[0].exact_auto_select);
    assert!(candidates[0].selected_by_default);
    let done = cleanup(&fixture, &candidates, &[], false);
    assert_eq!(
        done.results
            .iter()
            .filter(|result| result.status == CleanupStatus::Cleaned)
            .count(),
        1,
        "{:?}",
        done.results
    );
    assert!(fixture.registry.get_values(&root).is_empty());
    assert!(fixture.registry.key_exists_ci(&root));

    // A live capabilities subkey still vetoes removal.
    fixture.registry.insert_key(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Acme\Acme Editor\Capabilities",
    ));
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);

    // A different vendor/product path does not correlate even when the leaf name matches.
    let mut fixture = make_fixture();
    let uninstall = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
    );
    fixture.app.registry_key = Some(uninstall);
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.app.display_name,
            r"Software\Other\Acme Editor\Capabilities",
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);

    // The parent vendor alone is not the installed product.
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_value(
        root,
        string_value(&fixture.app.display_name, r"Software\Acme\Capabilities"),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);

    // Another remaining app owning the capabilities base makes ownership ambiguous.
    let mut fixture = make_fixture();
    let uninstall = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
    );
    fixture.app.registry_key = Some(uninstall);
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root,
        string_value(
            &fixture.app.display_name,
            r"Software\Acme\Acme Editor\Capabilities",
        ),
    );
    let mut other = AppEntry::new("other", "Other", AppSource::Registry);
    other.registry_key = Some(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Acme\Acme Editor",
    ));
    assert_no_candidates(
        &fixture,
        CuratedRegistryFamily::RegisteredApplications,
        &[other],
    );

    // A live target in the other registry view vetoes removal (view mismatch).
    let mut fixture = make_fixture();
    let uninstall = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
    );
    fixture.app.registry_key = Some(uninstall.clone());
    fixture.registry.insert_key(uninstall);
    let root = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SOFTWARE\RegisteredApplications",
    );
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root,
        string_value(
            &fixture.app.display_name,
            r"Software\Acme\Acme Editor\Capabilities",
        ),
    );
    fixture.registry.insert_key(RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native32,
        r"Software\Acme\Acme Editor",
    ));
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);
}

#[test]
fn registered_applications_require_exact_name_and_correlation() {
    // Exact name with a missing, correlated key: auto-safe.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.app.display_name,
            r"Software\Acme\Acme Editor\Capabilities",
        ),
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::RegisteredApplications);
    assert_eq!(candidates.len(), 1);
    assert!(candidates[0].exact_auto_select);
    assert!(!candidates[0].requires_review);
    // A live capabilities subkey vetoes deletion even when its parent matches.
    fixture.registry.insert_key(
        fixture
            .app
            .registry_key
            .as_ref()
            .unwrap()
            .child("Capabilities"),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);
    let result = cleanup(&fixture, &candidates, &[], true);
    assert!(result
        .results
        .iter()
        .all(|r| r.status != CleanupStatus::Cleaned));
    assert_eq!(fixture.registry.get_values(&root).len(), 1);
    // Wrong value name with otherwise matching data: no candidate.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root,
        string_value(r"Some Other App", r"Software\Acme\Acme Editor\Capabilities"),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);
    // Exact name pointing at a live unrelated key: no candidate.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    let unrelated = r"Software\Other\App\Capabilities";
    fixture.registry.insert_key(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Other\App",
    ));
    fixture.registry.insert_value(
        root.clone(),
        string_value(&fixture.app.display_name, unrelated),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);
    // A name alone cannot authorize an unrelated registration, even on review.
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::RegisteredApplications);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root.clone(),
        string_value(
            &fixture.app.display_name,
            r"Software\Gone\Unrelated\Capabilities",
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::RegisteredApplications, &[]);
}

#[test]
fn wow6432node_backup_uses_the_physical_path() {
    let fixture = make_fixture();
    let root = CURATED_REGISTRY_ROOTS
        .iter()
        .find(|root| {
            root.family == CuratedRegistryFamily::AppPaths
                && root.path.to_ascii_lowercase().contains("wow6432node")
        })
        .map(|root| RegistryKey::new(root.hive, root.view, root.path))
        .unwrap();
    let leaf = root.child("editor.exe");
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf.clone(),
        string_value(
            "",
            &fixture.install.join("editor.exe").display().to_string(),
        ),
    );
    fixture.registry.insert_value(
        leaf.clone(),
        string_value("Path", &fixture.install.join("bin").display().to_string()),
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::AppPaths);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].registry_key.as_ref(), Some(&leaf));
    let done = cleanup(&fixture, &candidates, &[], false);
    assert_eq!(done.results[0].status, CleanupStatus::Cleaned);
    let (backup, texts) = verified(done.backup_directory.as_deref().unwrap());
    assert_eq!(backup.entries.len(), 1);
    assert_eq!(backup.entries[0].hive, root.hive);
    assert_eq!(backup.entries[0].view, root.view);
    assert!(backup.entries[0]
        .key
        .to_lowercase()
        .contains(r"software\wow6432node\microsoft\windows\currentversion\app paths"));
    assert!(texts[0].1.to_lowercase().contains("wow6432node"));
    assert!(texts[0].1.contains("Windows Registry Editor Version 5.00"));
}

#[test]
fn curated_value_ids_and_displays_are_distinct_per_value() {
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::MuiCache);
    fixture.registry.insert_key(root.clone());
    for exe in ["editor.exe", "helper.exe"] {
        fixture.registry.insert_value(
            root.clone(),
            string_value(
                &format!("{}.FriendlyAppName", fixture.install.join(exe).display()),
                "Acme Editor",
            ),
        );
    }
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::MuiCache);
    assert_eq!(candidates.len(), 2);
    assert_ne!(candidates[0].id, candidates[1].id);
    assert_ne!(candidates[0].display, candidates[1].display);
    assert!(candidates.iter().all(|c| c.registry_key.is_none()));
}

struct DeniedRoot {
    inner: Arc<TestRegistry>,
    denied: RegistryKey,
}

impl RegistryReader for DeniedRoot {
    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        if key.hive == self.denied.hive
            && key.view == self.denied.view
            && key.path.eq_ignore_ascii_case(&self.denied.path)
        {
            return Err(RegistryError::new(5, "access is denied"));
        }
        self.inner.subkeys(key)
    }

    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        if key.hive == self.denied.hive
            && key.view == self.denied.view
            && key.path.eq_ignore_ascii_case(&self.denied.path)
        {
            return Err(RegistryError::new(5, "access is denied"));
        }
        self.inner.values(key)
    }

    fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
        self.inner.key_exists(key)
    }
}

#[test]
fn access_denied_is_a_warning_not_an_absent_root() {
    let fixture = make_fixture();
    let denied = curated_root(CuratedRegistryFamily::MuiCache);
    seed_value_family(
        &fixture,
        CuratedRegistryFamily::MuiCache,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &denied,
    );
    seed_value_family(
        &fixture,
        CuratedRegistryFamily::AppCompatLayers,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &curated_root(CuratedRegistryFamily::AppCompatLayers),
    );
    let reader: Arc<dyn RegistryReader> = Arc::new(DeniedRoot {
        inner: fixture.registry.clone(),
        denied: denied.clone(),
    });
    let scanner = JunkScanner::new(
        Arc::new(RealFileSystem),
        reader,
        Arc::new(NoShortcuts),
        fixture.paths.clone(),
    );
    let report = scanner.scan(std::slice::from_ref(&fixture.app), &[]);
    assert!(family_candidates(&report, CuratedRegistryFamily::MuiCache).is_empty());
    assert_eq!(
        family_candidates(&report, CuratedRegistryFamily::AppCompatLayers).len(),
        1
    );
    assert!(report.failures.iter().any(|failure| {
        failure.label.eq_ignore_ascii_case(&denied.path)
            && failure.reason == Some(rbu_core::junk::ScanWarningReason::AccessDenied)
    }));
}

struct NoTaskFolders;

impl TaskFolders for NoTaskFolders {
    fn is_empty(&self, _name: &str) -> Result<bool, String> {
        Ok(false)
    }

    fn remove_empty(&self, _name: &str) -> Result<(), String> {
        Err("unexpected task folder removal".into())
    }
}

#[test]
fn curated_registered_application_dedupes_with_legacy_scan() {
    let fixture = make_fixture();
    let mut app = fixture.app.clone();
    app.registry_key = Some(RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Acme Editor",
    ));
    let root = curated_root_for(
        CuratedRegistryFamily::RegisteredApplications,
        RegistryHive::Hkcu,
    );
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root,
        string_value(&app.display_name, r"Software\Acme Editor\Capabilities"),
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&app),
        &[],
        JunkScanDepth::Moderate,
    );
    assert_eq!(
        report
            .candidates
            .iter()
            .filter(|candidate| candidate.kind == rbu_core::JunkKind::RegisteredApplication)
            .count(),
        1
    );
    let scanner = JunkScanner::new(
        Arc::new(RealFileSystem),
        fixture.registry.clone(),
        Arc::new(NoShortcuts),
        fixture.paths.clone(),
    );
    let mut report = report;
    scanner.scan_registrations(&app, &[], &NoTaskFolders, &mut report);
    assert_eq!(
        report
            .candidates
            .iter()
            .filter(|candidate| candidate.kind == rbu_core::JunkKind::RegisteredApplication)
            .count(),
        1,
        "curated and legacy stale Registrations must not duplicate"
    );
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

#[test]
fn curated_backup_failure_aborts_every_deletion() {
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::MuiCache);
    seed_value_family(
        &fixture,
        CuratedRegistryFamily::MuiCache,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &root,
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::MuiCache);
    assert_eq!(candidates.len(), 1);
    let before = fixture.registry.get_values(&root);
    let done = cleanup_with(&fixture, &candidates, &[], false, Arc::new(FailingWriter));
    assert!(done.aborted);
    assert_eq!(fixture.registry.get_values(&root), before);

    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::AppPaths);
    fixture.registry.insert_key(root.clone());
    seed_value_family(
        &fixture,
        CuratedRegistryFamily::AppPaths,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &root,
    );
    let leaf = root.child("editor.exe");
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::AppPaths);
    assert_eq!(candidates.len(), 1);
    let done = cleanup_with(&fixture, &candidates, &[], false, Arc::new(FailingWriter));
    assert!(done.aborted);
    assert!(fixture.registry.key_exists_ci(&leaf));
    assert!(fixture.registry.removed_trees().is_empty());
}

#[test]
fn shared_containers_never_become_key_candidates() {
    for family in [
        CuratedRegistryFamily::AppPaths,
        CuratedRegistryFamily::EventLogApplication,
        CuratedRegistryFamily::MsConfigStartupReg,
    ] {
        let fixture = make_fixture();
        let root = curated_root(family);
        fixture.registry.insert_key(root.clone());
        let evidence = fixture.install.join("editor.exe");
        match family {
            CuratedRegistryFamily::AppPaths => {
                fixture.registry.insert_value(
                    root.clone(),
                    string_value("", &evidence.display().to_string()),
                );
                fixture
                    .registry
                    .insert_value(root, string_value("Path", &evidence.display().to_string()));
            }
            CuratedRegistryFamily::EventLogApplication => {
                fixture.registry.insert_value(
                    root,
                    string_value("EventMessageFile", &evidence.display().to_string()),
                );
            }
            _ => {
                fixture.registry.insert_value(
                    root.clone(),
                    string_value("command", &evidence.display().to_string()),
                );
                fixture
                    .registry
                    .insert_value(root, string_value("item", &evidence.display().to_string()));
            }
        }
        let report = scan(
            &fixture,
            std::slice::from_ref(&fixture.app),
            &[],
            JunkScanDepth::Moderate,
        );
        assert!(
            family_candidates(&report, family).is_empty(),
            "{family:?} container became a key candidate"
        );
    }
}

#[test]
fn curated_roots_reject_traversal_after_the_executable() {
    for family in ALL_FAMILIES {
        if family == CuratedRegistryFamily::RegisteredApplications {
            continue;
        }
        let fixture = make_fixture();
        let root = curated_root(family);
        fixture.registry.insert_key(root.clone());
        let traversal = fixture
            .install
            .join(r"editor.exe\..\..\Windows\System32\evil.dll");
        seed_value_family(&fixture, family, &fixture.app, &traversal, &root);
        assert_no_candidates(&fixture, family, &[]);
    }
}

#[test]
fn protected_program_files_children_are_refused_but_ordinary_apps_pass() {
    let fixture = make_fixture();
    let ordinary = fixture
        .paths
        .program_files
        .as_ref()
        .unwrap()
        .join("ExampleApp");
    let mut app = fixture.app.clone();
    app.install_location = Some(ordinary.clone());
    let root = curated_root(CuratedRegistryFamily::MuiCache);
    fixture.registry.insert_key(root.clone());
    seed_value_family(
        &fixture,
        CuratedRegistryFamily::MuiCache,
        &app,
        &ordinary.join("example.exe"),
        &root,
    );
    let report = scan(&fixture, &[app], &[], JunkScanDepth::Moderate);
    assert_eq!(
        family_candidates(&report, CuratedRegistryFamily::MuiCache).len(),
        1,
        "ordinary Program Files app must remain eligible"
    );
    for child in [
        "Microsoft",
        "WindowsApps",
        "Internet Explorer",
        "Steam",
        "Common Files",
    ] {
        let fixture = make_fixture();
        let install = fixture.paths.program_files.as_ref().unwrap().join(child);
        let mut app = fixture.app.clone();
        app.install_location = Some(install.clone());
        let root = curated_root(CuratedRegistryFamily::MuiCache);
        fixture.registry.insert_key(root.clone());
        seed_value_family(
            &fixture,
            CuratedRegistryFamily::MuiCache,
            &app,
            &install.join("tool.exe"),
            &root,
        );
        let report = scan(&fixture, &[app], &[], JunkScanDepth::Moderate);
        assert!(
            family_candidates(&report, CuratedRegistryFamily::MuiCache).is_empty(),
            "protected Program Files child {child} was accepted"
        );
    }
}

#[test]
fn same_name_occurrences_in_hklm_and_hkcu_are_both_offered() {
    let fixture = make_fixture();
    for hive in [RegistryHive::Hklm, RegistryHive::Hkcu] {
        let root = curated_root_for(CuratedRegistryFamily::AppCompatLayers, hive);
        fixture.registry.insert_key(root.clone());
        seed_value_family(
            &fixture,
            CuratedRegistryFamily::AppCompatLayers,
            &fixture.app,
            &fixture.install.join("editor.exe"),
            &root,
        );
    }
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::AppCompatLayers);
    assert_eq!(candidates.len(), 2);
    assert!(candidates
        .iter()
        .any(|candidate| candidate.curated.as_ref().unwrap().key.hive == RegistryHive::Hklm));
    assert!(candidates
        .iter()
        .any(|candidate| candidate.curated.as_ref().unwrap().key.hive == RegistryHive::Hkcu));

    let fixture = make_fixture();
    for hive in [RegistryHive::Hklm, RegistryHive::Hkcu] {
        let root = curated_root_for(CuratedRegistryFamily::AppPaths, hive);
        fixture.registry.insert_key(root.clone());
        seed_value_family(
            &fixture,
            CuratedRegistryFamily::AppPaths,
            &fixture.app,
            &fixture.install.join("editor.exe"),
            &root,
        );
    }
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::AppPaths);
    assert_eq!(candidates.len(), 2);
    assert!(candidates
        .iter()
        .any(|candidate| candidate.registry_key.as_ref().unwrap().hive == RegistryHive::Hklm));
    assert!(candidates
        .iter()
        .any(|candidate| candidate.registry_key.as_ref().unwrap().hive == RegistryHive::Hkcu));
}

#[test]
fn quoted_paths_display_name_items_and_lowercase_firewall_fields_still_work() {
    let fixture = make_fixture();
    // App Paths: quoted executable and directory values.
    let app_paths = curated_root(CuratedRegistryFamily::AppPaths);
    let leaf = app_paths.child("editor.exe");
    fixture.registry.insert_key(app_paths);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf.clone(),
        string_value(
            "",
            &format!("\"{}\"", fixture.install.join("editor.exe").display()),
        ),
    );
    fixture.registry.insert_value(
        leaf,
        string_value(
            "Path",
            &format!("\"{}\"", fixture.install.join("bin").display()),
        ),
    );
    // Firewall: lowercase field and quoted path.
    let firewall = curated_root(CuratedRegistryFamily::FirewallRules);
    fixture.registry.insert_key(firewall.clone());
    fixture.registry.insert_value(
        firewall,
        string_value(
            "{rule}",
            &format!(
                "v2.30|Action=Allow|app=\"{}\"|Dir=Out",
                fixture.install.join("editor.exe").display()
            ),
        ),
    );
    // MSConfig: quoted command with args and a plain display-name item.
    let msconfig = curated_root(CuratedRegistryFamily::MsConfigStartupReg);
    let entry = msconfig.child("AcmeEntry");
    fixture.registry.insert_key(msconfig);
    fixture.registry.insert_key(entry.clone());
    fixture.registry.insert_value(
        entry.clone(),
        string_value(
            "command",
            &format!(
                "\"{}\" --startup",
                fixture.install.join("editor.exe").display()
            ),
        ),
    );
    fixture
        .registry
        .insert_value(entry, string_value("item", "Acme Startup"));
    // Layers: quoted value name.
    let layers = curated_root(CuratedRegistryFamily::AppCompatLayers);
    fixture.registry.insert_key(layers.clone());
    fixture.registry.insert_value(
        layers,
        string_value(
            &format!("\"{}\"", fixture.install.join("editor.exe").display()),
            "~ RUNASADMIN",
        ),
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    for family in [
        CuratedRegistryFamily::AppPaths,
        CuratedRegistryFamily::FirewallRules,
        CuratedRegistryFamily::MsConfigStartupReg,
        CuratedRegistryFamily::AppCompatLayers,
    ] {
        assert_eq!(
            family_candidates(&report, family).len(),
            1,
            "{family:?} quoted/display-name case"
        );
    }
}

#[test]
fn quoted_command_traversal_after_the_executable_is_rejected() {
    // App Paths default.
    let fixture = make_fixture();
    let quoted_exe = format!("\"{}\"", fixture.install.join("editor.exe").display());
    let root = curated_root(CuratedRegistryFamily::AppPaths);
    let leaf = root.child("editor.exe");
    fixture.registry.insert_key(root);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf,
        string_value(
            "",
            &format!("{quoted_exe}\\..\\..\\Windows\\System32\\cmd.exe"),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::AppPaths, &[]);
    // MSConfig command.
    let fixture = make_fixture();
    let quoted_exe = format!("\"{}\"", fixture.install.join("editor.exe").display());
    let root = curated_root(CuratedRegistryFamily::MsConfigStartupReg);
    let leaf = root.child("AcmeEntry");
    fixture.registry.insert_key(root);
    fixture.registry.insert_key(leaf.clone());
    fixture.registry.insert_value(
        leaf,
        string_value(
            "command",
            &format!("{quoted_exe}\\..\\..\\Windows\\System32\\cmd.exe"),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::MsConfigStartupReg, &[]);
    // Firewall App field.
    let fixture = make_fixture();
    let quoted_exe = format!("\"{}\"", fixture.install.join("editor.exe").display());
    let root = curated_root(CuratedRegistryFamily::FirewallRules);
    fixture.registry.insert_key(root.clone());
    fixture.registry.insert_value(
        root,
        string_value(
            "{rule}",
            &format!(
                "v2.30|Action=Allow|App={quoted_exe}\\..\\..\\Windows\\System32\\cmd.exe|Dir=Out"
            ),
        ),
    );
    assert_no_candidates(&fixture, CuratedRegistryFamily::FirewallRules, &[]);
}

struct MutateOnSecondRead {
    inner: Arc<TestRegistry>,
    target: RegistryKey,
    calls: Mutex<usize>,
    changed: Mutex<bool>,
    replacement: Vec<RegistryValue>,
}

impl RegistryReader for MutateOnSecondRead {
    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        self.inner.subkeys(key)
    }

    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        let matches = key.hive == self.target.hive
            && key.view == self.target.view
            && key.path.eq_ignore_ascii_case(&self.target.path);
        if matches {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            let mut changed = self.changed.lock().unwrap();
            if *calls == 2 && !*changed {
                self.inner
                    .replace_values(&self.target, self.replacement.clone());
                *changed = true;
            }
        }
        self.inner.values(key)
    }

    fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
        self.inner.key_exists(key)
    }
}

#[test]
fn value_is_revalidated_before_backup_and_skipped_when_changed() {
    let fixture = make_fixture();
    let root = curated_root(CuratedRegistryFamily::MuiCache);
    fixture.registry.insert_key(root.clone());
    seed_value_family(
        &fixture,
        CuratedRegistryFamily::MuiCache,
        &fixture.app,
        &fixture.install.join("editor.exe"),
        &root,
    );
    let report = scan(
        &fixture,
        std::slice::from_ref(&fixture.app),
        &[],
        JunkScanDepth::Moderate,
    );
    let candidates = family_candidates(&report, CuratedRegistryFamily::MuiCache);
    assert_eq!(candidates.len(), 1);
    let mut replacement = fixture.registry.get_values(&root);
    replacement[0].raw_type = replacement[0].raw_type.wrapping_add(1);
    let reader: Arc<dyn RegistryReader> = Arc::new(MutateOnSecondRead {
        inner: fixture.registry.clone(),
        target: root.clone(),
        calls: Mutex::new(0),
        changed: Mutex::new(false),
        replacement: replacement.clone(),
    });
    let writer: Arc<dyn RegistryWriter> = fixture.registry.clone();
    let done = CleanupEngine::new(
        Arc::new(RealFileSystem),
        reader,
        writer,
        Arc::new(NeverRemover),
        Arc::new(RealWriter),
        fixture.paths.clone(),
        options(&fixture.backup_root, false),
    )
    .run(&candidates, std::slice::from_ref(&fixture.app), &[]);
    assert!(
        done.results
            .iter()
            .all(|result| result.status != CleanupStatus::Cleaned),
        "{:?}",
        done.results
    );
    assert_eq!(fixture.registry.get_values(&root), replacement);
    assert!(
        !fixture.backup_root.exists(),
        "a skipped value must not be exported before the live check"
    );
}
