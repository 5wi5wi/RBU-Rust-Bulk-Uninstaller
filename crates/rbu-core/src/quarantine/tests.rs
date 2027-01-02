use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread_local;

use super::manifest::{
    validate_batch_id, write_manifest_atomic, BatchState, QuarantineApp, QuarantineDisposition,
    QuarantineEntryKind, QuarantineManifest, StartupBackupKind,
};
use super::{
    compute_integrity, load_manifest, purge_quarantine_batch, restore_quarantine_batch,
    seal_manifest, validate_manifest, CapturedStartupFile, PlatformRestoreError, QuarantineError,
    QuarantineFsError, QuarantineMover, QuarantinePlatform, QuarantineStore, RestoreCategory,
    RestoreErrorReason, StartupCapture,
};
use crate::ports::{
    DeleteMode, FileRemover, RealFileWriter, RegistryError, RegistryHive, RegistryKey,
    RegistryReader, RegistryValue, RegistryView, RemoveError, RemoveOutcome,
};
use crate::startup::{StartupEntry, StartupScope, StartupSource};
use crate::update::sha256_bytes;

thread_local! {
    static FAIL_NEXT_DIGEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn fail_next_digest() -> bool {
    FAIL_NEXT_DIGEST.with(|flag| flag.replace(false))
}

pub(super) fn arm_digest_failure() {
    FAIL_NEXT_DIGEST.with(|flag| flag.set(true));
}

#[derive(Default)]
struct FakeMover {
    calls: Mutex<Vec<(PathBuf, PathBuf)>>,
    fail: Mutex<Option<QuarantineFsError>>,
}

impl FakeMover {
    fn new() -> Self {
        Self::default()
    }

    fn fail_next(&self, error: QuarantineFsError) {
        *self.fail.lock().unwrap() = Some(error);
    }
}

impl QuarantineMover for FakeMover {
    fn move_no_replace(
        &self,
        source: &Path,
        destination: &Path,
    ) -> Result<super::MoveOutcome, QuarantineFsError> {
        self.calls
            .lock()
            .unwrap()
            .push((source.to_path_buf(), destination.to_path_buf()));
        if let Some(error) = self.fail.lock().unwrap().take() {
            return Err(error);
        }
        if fs::symlink_metadata(destination).is_ok() {
            return Err(QuarantineFsError::ConflictExists(destination.to_path_buf()));
        }
        if fs::symlink_metadata(source).is_err() {
            return Err(QuarantineFsError::SourceMissing(source.to_path_buf()));
        }
        // Hermetic test fake only: production never falls back to fs::rename.
        fs::rename(source, destination)
            .map(|()| super::MoveOutcome::Moved { identity: None })
            .map_err(|error| QuarantineFsError::Other(error.to_string()))
    }
}

#[derive(Default)]
struct FakePlatform {
    calls: Mutex<Vec<String>>,
    fail_registry_startup: Mutex<Option<PlatformRestoreError>>,
    fail_folder: Mutex<Option<PlatformRestoreError>>,
    fail_task: Mutex<Option<PlatformRestoreError>>,
    fail_registry_backup: Mutex<Option<String>>,
    fail_capture: Mutex<Option<String>>,
    original_path: Mutex<Option<String>>,
}

impl QuarantinePlatform for FakePlatform {
    fn import_startup_registry(
        &self,
        file: &crate::junk::VerifiedBackupFile,
        backup: &crate::quarantine::StartupBackupRef,
    ) -> Result<(), PlatformRestoreError> {
        self.calls.lock().unwrap().push(format!(
            "import_registry:{}:{}",
            file.file,
            backup.registry_view.unwrap()
        ));
        match self.fail_registry_startup.lock().unwrap().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn restore_startup_folder(
        &self,
        file: &crate::junk::VerifiedBackupFile,
        original_path: &Path,
    ) -> Result<(), PlatformRestoreError> {
        self.calls.lock().unwrap().push(format!(
            "restore_folder:{}:{}",
            file.file,
            original_path.display()
        ));
        match self.fail_folder.lock().unwrap().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn restore_startup_task(
        &self,
        file: &crate::junk::VerifiedBackupFile,
        location: &str,
    ) -> Result<(), PlatformRestoreError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("restore_task:{}:{location}", file.file));
        match self.fail_task.lock().unwrap().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn import_registry_backup(&self, verified: &crate::junk::VerifiedBackup) -> Result<(), String> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("import_backup:{}", verified.files.len()));
        match self.fail_registry_backup.lock().unwrap().take() {
            Some(message) => Err(message),
            None => Ok(()),
        }
    }

    fn capture_startup(
        &self,
        entry: &StartupEntry,
        dest_dir: &Path,
    ) -> Result<StartupCapture, String> {
        if let Some(message) = self.fail_capture.lock().unwrap().take() {
            return Err(message);
        }
        let artifact = match entry.source {
            StartupSource::Run | StartupSource::RunOnce => "entry.reg",
            StartupSource::StartupFolder => "item.bin",
            StartupSource::ScheduledTask => "task.xml",
        };
        let payload = b"captured-startup-artifact";
        let meta = b"Name: fake\n";
        fs::write(dest_dir.join(artifact), payload).map_err(|error| error.to_string())?;
        fs::write(dest_dir.join("entry.txt"), meta).map_err(|error| error.to_string())?;
        let files = vec![
            CapturedStartupFile {
                file: artifact.to_string(),
                bytes: payload.len() as u64,
                sha256: sha256_bytes(payload),
            },
            CapturedStartupFile {
                file: "entry.txt".to_string(),
                bytes: meta.len() as u64,
                sha256: sha256_bytes(meta),
            },
        ];
        let (original_path, registry_view) = match entry.source {
            StartupSource::StartupFolder => (self.original_path.lock().unwrap().clone(), None),
            StartupSource::Run | StartupSource::RunOnce => (None, Some(64)),
            StartupSource::ScheduledTask => (None, None),
        };
        Ok(StartupCapture {
            files,
            original_path,
            registry_view,
        })
    }
}

struct EmptyRegistry;

impl RegistryReader for EmptyRegistry {
    fn subkeys(&self, _key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        Ok(Vec::new())
    }

    fn values(&self, _key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        Ok(Vec::new())
    }
}

struct FakeRemover;

impl FileRemover for FakeRemover {
    fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        if mode != DeleteMode::Permanent {
            return Ok(RemoveOutcome::Recycled);
        }
        let metadata =
            fs::symlink_metadata(path).map_err(|error| RemoveError::new(0, error.to_string()))?;
        if metadata.is_dir() {
            fs::remove_dir_all(path).map_err(|error| RemoveError::new(0, error.to_string()))?;
        } else {
            fs::remove_file(path).map_err(|error| RemoveError::new(0, error.to_string()))?;
        }
        Ok(RemoveOutcome::PermanentlyDeleted)
    }
}

fn store(root: &Path) -> QuarantineStore {
    QuarantineStore::new(root.join("quarantine"))
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn batch_ids_are_validated_and_unique() {
    let mut seen = std::collections::HashSet::new();
    for _ in 0..8 {
        let id = super::manifest::generate_batch_id().unwrap();
        validate_batch_id(&id).unwrap();
        assert!(seen.insert(id), "generated batch id repeated");
    }
    for invalid in [
        "",
        "..",
        "../escape",
        "a/b",
        "a\\b",
        "CON",
        "20261230T155021Z-0123456789ABCDEF",
        "20261230T155021Z-0123456789abcde",
        "20261230T155021Z-0123456789abcdef0",
        "20261230T155021Z_0123456789abcdef",
    ] {
        assert!(validate_batch_id(invalid).is_err(), "accepted {invalid:?}");
    }

    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let first = store.create_batch(Vec::new()).unwrap();
    let second = store.create_batch(Vec::new()).unwrap();
    assert_ne!(first.batch_id(), second.batch_id());
    let ids = store.list_batch_ids().unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&first.batch_id().to_string()));
}

#[test]
fn quarantine_and_restore_file_roundtrip_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let mut batch = store
        .create_batch(vec![QuarantineApp {
            id: "app-1".into(),
            name: "Test App".into(),
        }])
        .unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "hello quarantine");

    let entry = batch.quarantine_file(&mover, &source).unwrap();
    assert_eq!(entry.disposition, QuarantineDisposition::Quarantined);
    assert_eq!(entry.kind, QuarantineEntryKind::File);
    assert_eq!(
        entry.sha256.as_deref(),
        Some(sha256_bytes(b"hello quarantine").as_str())
    );
    assert_eq!(entry.size_bytes, 16);
    assert!(!entry.restored);
    assert_eq!(
        entry.quarantine_rel_path, "files/file-0001-hello.txt",
        "generated item name must be safe and predictable"
    );
    assert!(!source.exists());
    let quarantined = batch.dir().join(&entry.quarantine_rel_path);
    assert_eq!(
        fs::read_to_string(&quarantined).unwrap(),
        "hello quarantine"
    );

    let loaded = load_manifest(batch.dir()).unwrap();
    assert_eq!(loaded.files.len(), 1);
    assert_eq!(loaded.state, BatchState::Active);
    assert!(loaded.files[0].sha256.is_some());

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 1);
    assert_eq!(report.files_conflicted, 0);
    assert_eq!(report.errors, Vec::new());
    assert_eq!(fs::read_to_string(&source).unwrap(), "hello quarantine");
    assert!(!quarantined.exists());
    let loaded = load_manifest(batch.dir()).unwrap();
    assert!(loaded.files[0].restored);
    assert_eq!(loaded.state, BatchState::Restored);

    let again = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(again.files_restored, 1);
    assert_eq!(again.files_conflicted, 0);
    assert!(again.errors.is_empty());
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::Restored
    );
}

#[test]
fn quarantine_and_restore_directory_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let folder = dir.path().join("work").join("tree");
    write(&folder.join("a.txt"), "alpha");
    write(&folder.join("sub").join("b.txt"), "beta");

    let entry = batch.quarantine_file(&mover, &folder).unwrap();
    assert_eq!(entry.kind, QuarantineEntryKind::Directory);
    assert!(entry.tree_digest.is_some());
    assert!(entry.sha256.is_none());
    assert_eq!(entry.size_bytes, 9);
    assert!(!folder.exists());
    let quarantined = batch.dir().join(&entry.quarantine_rel_path);
    assert!(quarantined.join("sub").join("b.txt").exists());

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 1);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "alpha");
    assert_eq!(
        fs::read_to_string(folder.join("sub").join("b.txt")).unwrap(),
        "beta"
    );
    assert!(!quarantined.exists());
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::Restored
    );
}

#[test]
fn conflict_exists_keeps_destination_and_quarantined_copy_intact() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "original");
    let entry = batch.quarantine_file(&mover, &source).unwrap();
    write(&source, "new content");
    let quarantined = batch.dir().join(&entry.quarantine_rel_path);

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 0);
    assert_eq!(report.files_conflicted, 1);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].category, RestoreCategory::File);
    assert_eq!(report.errors[0].reason, RestoreErrorReason::ConflictExists);
    assert_eq!(fs::read_to_string(&source).unwrap(), "new content");
    assert_eq!(fs::read_to_string(&quarantined).unwrap(), "original");
    let loaded = load_manifest(batch.dir()).unwrap();
    assert!(!loaded.files[0].restored);
    assert_eq!(loaded.state, BatchState::Active);

    fs::remove_file(&source).unwrap();
    let retry = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(retry.files_restored, 1);
    assert_eq!(retry.files_conflicted, 0);
    assert!(retry.errors.is_empty());
    assert_eq!(fs::read_to_string(&source).unwrap(), "original");
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::Restored
    );
}

#[test]
fn partial_restore_is_idempotent_and_conflicts_stay_put() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let first = dir.path().join("work").join("first.txt");
    let second = dir.path().join("work").join("second.txt");
    write(&first, "one");
    write(&second, "two");
    let first_entry = batch.quarantine_file(&mover, &first).unwrap();
    let second_entry = batch.quarantine_file(&mover, &second).unwrap();

    let journal = batch.dir().join("manifest.json");
    let before = fs::read(&journal).unwrap();
    write(&second, "someone else's two");
    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 1);
    assert_eq!(report.files_conflicted, 1);
    assert_eq!(fs::read_to_string(&first).unwrap(), "one");
    assert_eq!(fs::read_to_string(&second).unwrap(), "someone else's two");
    assert!(!batch.dir().join(&first_entry.quarantine_rel_path).exists());
    assert!(batch.dir().join(&second_entry.quarantine_rel_path).exists());
    let loaded = load_manifest(batch.dir()).unwrap();
    assert_eq!(loaded.state, BatchState::PartiallyRestored);
    assert!(loaded.files[0].restored);
    assert!(!loaded.files[1].restored);

    let retry = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(
        retry.files_restored, 1,
        "already restored is a no-op success"
    );
    assert_eq!(retry.already_restored, 1);
    assert_eq!(retry.files_conflicted, 1);
    assert_eq!(retry.errors.len(), 1);
    assert_eq!(retry.errors[0].reason, RestoreErrorReason::ConflictExists);

    // Simulate a crash after the first move but before its checkpoint.
    fs::write(&journal, before).unwrap();
    let recovered = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(recovered.already_restored, 1);
    assert_eq!(recovered.files_restored, 1);
    assert_eq!(recovered.errors.len(), 1);
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::PartiallyRestored
    );

    fs::remove_file(&second).unwrap();
    let final_report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(final_report.files_restored, 2);
    assert_eq!(final_report.files_conflicted, 0);
    assert!(final_report.errors.is_empty());
    assert_eq!(fs::read_to_string(&second).unwrap(), "two");
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::Restored
    );
}

#[test]
fn interrupted_manifest_update_is_reconciled_by_destination_digest() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "original");
    let entry = batch.quarantine_file(&mover, &source).unwrap();
    let quarantined = batch.dir().join(&entry.quarantine_rel_path);
    // Simulate a crash after the payload move but before the manifest write:
    // the destination has the exact recorded bytes and the quarantine path is gone.
    fs::rename(&quarantined, &source).unwrap();

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 1);
    assert_eq!(report.errors, Vec::new());
    assert!(fs::read_to_string(&source).unwrap() == "original");
    let loaded = load_manifest(batch.dir()).unwrap();
    assert!(loaded.files[0].restored);
    assert_eq!(loaded.state, BatchState::Restored);
}

#[test]
fn same_name_different_content_is_still_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "original");
    let entry = batch.quarantine_file(&mover, &source).unwrap();
    let quarantined = batch.dir().join(&entry.quarantine_rel_path);
    fs::copy(&quarantined, &source).unwrap();
    write(&source, "different");

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_conflicted, 1);
    assert_eq!(report.errors[0].reason, RestoreErrorReason::ConflictExists);
    assert_eq!(fs::read_to_string(&source).unwrap(), "different");
    assert!(quarantined.exists());
}

fn fresh_manifest(base: &Path) -> (PathBuf, QuarantineManifest) {
    let store = store(base);
    let batch = store.create_batch(Vec::new()).unwrap();
    let dir = batch.dir().to_path_buf();
    (dir, batch.manifest().clone())
}

fn recycled_entry(original_path: &str) -> super::QuarantineFileEntry {
    super::QuarantineFileEntry {
        id: "file-0001".into(),
        original_path: original_path.into(),
        quarantine_rel_path: String::new(),
        kind: QuarantineEntryKind::File,
        size_bytes: 0,
        disposition: QuarantineDisposition::RecycleBin,
        restored: false,
        sha256: None,
        tree_digest: None,
        source_identity: None,
        unverified: false,
    }
}

fn manifest_with_recycled(original_path: &str) -> QuarantineManifest {
    QuarantineManifest {
        pending_move: false,
        version: 1,
        batch_id: "20261230T155021Z-0123456789abcdef".into(),
        created_unix: 0,
        apps: Vec::new(),
        files: vec![recycled_entry(original_path)],
        registry_backups: Vec::new(),
        startup_backups: Vec::new(),
        state: BatchState::Active,
        integrity: String::new(),
    }
}

fn write_raw_manifest(dir: &Path, manifest: &QuarantineManifest) {
    fs::write(
        dir.join(super::QUARANTINE_MANIFEST_FILE),
        serde_json::to_vec_pretty(manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn unsafe_original_and_quarantine_paths_are_rejected() {
    for bad_path in [
        r"C:\folder\..\evil.txt",
        r"C:\folder\.\evil.txt",
        r"C:\folder\evil.txt:stream",
        r"\\server\share\evil.txt",
        r"\\?\C:\evil.txt",
        r"\\.\C:\evil.txt",
        r"C:\",
        r"C:\folder\CON.txt",
        r"C:\folder\trailing. ",
        r"C:\folder\trailing.",
        "C:\\folder\\evil\x07.txt",
        r"C:/forward/slash.txt",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (batch_dir, _) = fresh_manifest(dir.path());
        let mut manifest = manifest_with_recycled(bad_path);
        manifest.batch_id = batch_dir.file_name().unwrap().to_str().unwrap().into();
        seal_manifest(&mut manifest).unwrap();
        write_raw_manifest(&batch_dir, &manifest);
        assert!(
            load_manifest(&batch_dir).is_err(),
            "accepted unsafe original path {bad_path:?}"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let (batch_dir, mut manifest) = fresh_manifest(dir.path());
    manifest.files = vec![recycled_entry(
        &dir.path().join("work").join("x.txt").to_string_lossy(),
    )];
    manifest.files[0].disposition = QuarantineDisposition::Quarantined;
    manifest.files[0].quarantine_rel_path = "../outside".into();
    manifest.files[0].sha256 = Some("0".repeat(64));
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    assert!(
        load_manifest(&batch_dir).is_err(),
        "accepted traversal rel path"
    );

    manifest.files[0].quarantine_rel_path = "registry/elsewhere".into();
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    assert!(
        load_manifest(&batch_dir).is_err(),
        "accepted rel path outside files/"
    );
}

#[test]
fn tampered_manifest_unknown_field_and_version_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let (batch_dir, manifest) = fresh_manifest(dir.path());

    let mut altered = manifest.clone();
    altered.integrity = "0".repeat(64);
    write_raw_manifest(&batch_dir, &altered);
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::Integrity)
    ));

    let mut value = serde_json::to_value(&manifest).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("unexpected".into(), serde_json::Value::Bool(true));
    fs::write(
        batch_dir.join(super::QUARANTINE_MANIFEST_FILE),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::Manifest(_))
    ));

    let mut version = manifest.clone();
    version.version = 2;
    seal_manifest(&mut version).unwrap();
    write_raw_manifest(&batch_dir, &version);
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::UnsupportedVersion(2))
    ));

    let mut partial = serde_json::to_value(&manifest).unwrap();
    partial.as_object_mut().unwrap().remove("apps");
    fs::write(
        batch_dir.join(super::QUARANTINE_MANIFEST_FILE),
        serde_json::to_vec(&partial).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::Manifest(_))
    ));
}

#[test]
fn duplicate_ids_and_rel_paths_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let (batch_dir, mut manifest) = fresh_manifest(dir.path());
    let first = super::QuarantineFileEntry {
        id: "file-0001".into(),
        original_path: dir.path().join("one.txt").to_string_lossy().into_owned(),
        quarantine_rel_path: String::new(),
        kind: QuarantineEntryKind::File,
        size_bytes: 1,
        disposition: QuarantineDisposition::RecycleBin,
        restored: false,
        sha256: None,
        tree_digest: None,
        source_identity: None,
        unverified: false,
    };
    let mut second = first.clone();
    second.original_path = dir.path().join("two.txt").to_string_lossy().into_owned();
    manifest.files = vec![first, second];
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::Duplicate {
            kind: "file id",
            ..
        })
    ));

    manifest.files[1].id = "file-0002".into();
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    load_manifest(&batch_dir).unwrap();

    manifest.files[1].original_path = manifest.files[0].original_path.clone();
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::Duplicate {
            kind: "original path",
            ..
        })
    ));

    let dir = tempfile::tempdir().unwrap();
    let (batch_dir, mut manifest) = fresh_manifest(dir.path());
    let first = super::QuarantineFileEntry {
        id: "file-0001".into(),
        original_path: dir.path().join("one.txt").to_string_lossy().into_owned(),
        quarantine_rel_path: "files/file-0001-one.txt".into(),
        kind: QuarantineEntryKind::File,
        size_bytes: 1,
        disposition: QuarantineDisposition::Quarantined,
        restored: false,
        sha256: Some("0".repeat(64)),
        tree_digest: None,
        source_identity: None,
        unverified: false,
    };
    let mut second = first.clone();
    second.id = "file-0002".into();
    second.original_path = dir.path().join("two.txt").to_string_lossy().into_owned();
    second.quarantine_rel_path = "files/file-0002-two.txt".into();
    manifest.files = vec![first.clone(), second.clone()];
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    load_manifest(&batch_dir).unwrap();

    second.quarantine_rel_path = first.quarantine_rel_path.clone();
    manifest.files = vec![first, second];
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(&batch_dir, &manifest);
    assert!(matches!(
        load_manifest(&batch_dir),
        Err(QuarantineError::Duplicate {
            kind: "quarantine rel path",
            ..
        })
    ));
}

#[test]
fn fake_cross_volume_move_records_nothing_and_keeps_source() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "hello");
    mover.fail_next(QuarantineFsError::CrossVolume {
        from: source.clone(),
        to: batch.dir().join("files").join("x"),
    });
    let error = batch.quarantine_file(&mover, &source).unwrap_err();
    assert!(matches!(
        error,
        QuarantineError::Move(QuarantineFsError::CrossVolume { .. })
    ));
    assert!(source.exists());
    assert!(batch.manifest().files.is_empty());
    assert!(load_manifest(batch.dir()).unwrap().files.is_empty());
}

#[test]
fn recycle_disposition_is_recorded_and_never_restored() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("recycled.txt");
    write(&source, "to recycle bin");
    let entry = batch
        .record_recycled(&source, QuarantineEntryKind::File)
        .unwrap();
    assert_eq!(entry.disposition, QuarantineDisposition::RecycleBin);
    assert!(entry.quarantine_rel_path.is_empty());
    assert_eq!(entry.size_bytes, 14);
    load_manifest(batch.dir()).unwrap();

    for _ in 0..2 {
        let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
        assert_eq!(report.files_restored, 0);
        assert_eq!(report.files_in_recycle_bin, 1);
        assert_eq!(report.files_conflicted, 0);
        assert!(report.errors.is_empty());
    }
    assert!(source.exists(), "restore never touches a recycled entry");
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::RecycleBinOnly
    );
}

#[test]
fn registry_backup_is_verified_persisted_and_restored_through_platform() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\RbuQuarantineTest",
    );
    let reference = batch
        .build_registry_backup(&EmptyRegistry, &RealFileWriter, &[key])
        .unwrap();
    assert_eq!(reference.rel_path, "registry/backup-0001");
    assert!(!reference.restored);
    let backup_dir = batch.dir().join(&reference.rel_path);
    assert!(backup_dir.join("manifest.json").is_file());
    let verified = crate::junk::verify_backup_directory(&backup_dir).unwrap();
    assert_eq!(
        reference.manifest_sha256,
        sha256_bytes(&fs::read(backup_dir.join("manifest.json")).unwrap())
    );
    assert_eq!(verified.files.len(), 1);

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.registry_restored, 1);
    assert_eq!(report.startup_restored, 0);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(
        platform.calls.lock().unwrap().as_slice(),
        ["import_backup:1"]
    );
    let loaded = load_manifest(batch.dir()).unwrap();
    assert!(loaded.registry_backups[0].restored);
    assert_eq!(loaded.state, BatchState::Restored);

    let again = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(again.registry_restored, 1);
    assert_eq!(
        platform.calls.lock().unwrap().len(),
        1,
        "already restored is a no-op"
    );
    assert!(again.errors.is_empty());
}

#[test]
fn tampered_registry_backup_is_refused_before_import() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\RbuQuarantineTamper",
    );
    let reference = batch
        .build_registry_backup(&EmptyRegistry, &RealFileWriter, &[key])
        .unwrap();
    let backup_dir = batch.dir().join(&reference.rel_path);
    let verified = crate::junk::verify_backup_directory(&backup_dir).unwrap();
    let reg_file = backup_dir.join(&verified.files[0].file);
    let mut bytes = fs::read(&reg_file).unwrap();
    bytes.push(b'X');
    fs::write(&reg_file, bytes).unwrap();

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.registry_restored, 0);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].category, RestoreCategory::Registry);
    assert!(platform.calls.lock().unwrap().is_empty());
    assert!(!load_manifest(batch.dir()).unwrap().registry_backups[0].restored);
}

#[test]
fn startup_capture_and_restore_use_platform_hooks_per_kind() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let startup_file = dir.path().join("Startup").join("Fake.lnk");
    *platform.original_path.lock().unwrap() = Some(startup_file.to_string_lossy().into_owned());
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();

    let folder_entry = StartupEntry::new(
        "Fake",
        "C:\\Program Files\\Fake\\fake.exe",
        StartupSource::StartupFolder,
        StartupScope::User,
        true,
        dir.path().join("Startup").to_string_lossy().into_owned(),
    );
    let run_entry = StartupEntry::new(
        "FakeRun",
        "C:\\Program Files\\Fake\\fake.exe --run",
        StartupSource::Run,
        StartupScope::User,
        true,
        r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
    );
    let task_entry = StartupEntry::new(
        "FakeTask",
        "C:\\Program Files\\Fake\\fake.exe --task",
        StartupSource::ScheduledTask,
        StartupScope::User,
        true,
        r"\RbuTest\FakeTask",
    );

    let folder_ref = batch.capture_startup(&platform, &folder_entry).unwrap();
    assert_eq!(folder_ref.source, StartupBackupKind::StartupFolder);
    assert_eq!(
        folder_ref.original_path.as_deref(),
        Some(startup_file.to_string_lossy().as_ref())
    );
    assert!(folder_ref.files.iter().any(|file| file.file == "item.bin"));
    assert!(folder_ref.files.iter().any(|file| file.file == "entry.txt"));
    let run_ref = batch.capture_startup(&platform, &run_entry).unwrap();
    assert_eq!(run_ref.source, StartupBackupKind::RegistryRun);
    assert_eq!(run_ref.registry_view, Some(64));
    let task_ref = batch.capture_startup(&platform, &task_entry).unwrap();
    assert_eq!(task_ref.source, StartupBackupKind::ScheduledTask);
    assert_eq!(task_ref.location, r"\RbuTest\FakeTask");
    assert_eq!(load_manifest(batch.dir()).unwrap().startup_backups.len(), 3);

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.startup_restored, 3);
    assert!(report.errors.is_empty(), "{report:?}");
    let calls = platform.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    assert!(calls
        .iter()
        .any(|call| call == "import_registry:entry.reg:64"));
    assert!(calls
        .iter()
        .any(|call| call.starts_with("restore_folder:item.bin:")));
    assert!(calls
        .iter()
        .any(|call| call == "restore_task:task.xml:\\RbuTest\\FakeTask"));
    let loaded = load_manifest(batch.dir()).unwrap();
    assert!(loaded.startup_backups.iter().all(|backup| backup.restored));
    assert_eq!(loaded.state, BatchState::Restored);

    let retry = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(retry.startup_restored, 3);
    assert_eq!(
        platform.calls.lock().unwrap().len(),
        3,
        "retry must not re-run hooks"
    );
}

#[test]
fn startup_conflict_is_reported_and_retryable() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let startup_file = dir.path().join("Startup").join("Fake.lnk");
    *platform.original_path.lock().unwrap() = Some(startup_file.to_string_lossy().into_owned());
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let entry = StartupEntry::new(
        "Fake",
        "C:\\fake.exe",
        StartupSource::StartupFolder,
        StartupScope::User,
        true,
        dir.path().join("Startup").to_string_lossy().into_owned(),
    );
    batch.capture_startup(&platform, &entry).unwrap();
    *platform.fail_folder.lock().unwrap() =
        Some(PlatformRestoreError::conflict("target already exists"));

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.startup_restored, 0);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].reason, RestoreErrorReason::ConflictExists);
    assert!(!load_manifest(batch.dir()).unwrap().startup_backups[0].restored);

    let retry = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(retry.startup_restored, 1);
    assert!(retry.errors.is_empty());
    assert_eq!(
        load_manifest(batch.dir()).unwrap().state,
        BatchState::Restored
    );
}

#[test]
fn tampered_startup_artifact_is_rejected_before_platform_restore() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let entry = StartupEntry::new(
        "FakeTask",
        "C:\\fake.exe",
        StartupSource::ScheduledTask,
        StartupScope::User,
        true,
        r"\RbuTest\FakeTask",
    );
    let reference = batch.capture_startup(&platform, &entry).unwrap();
    let artifact = batch.dir().join(&reference.rel_path).join("task.xml");
    let mut bytes = fs::read(&artifact).unwrap();
    bytes.push(b'!');
    fs::write(&artifact, bytes).unwrap();

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.startup_restored, 0);
    assert_eq!(report.errors.len(), 1);
    assert_eq!(
        report.errors[0].reason,
        RestoreErrorReason::IntegrityMismatch
    );
    assert!(platform.calls.lock().unwrap().is_empty());
    assert!(!load_manifest(batch.dir()).unwrap().startup_backups[0].restored);
}

#[test]
fn purge_removes_payloads_but_keeps_manifest_for_ui() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let file = dir.path().join("work").join("purge-me.txt");
    write(&file, "purge me");
    let folder = dir.path().join("work").join("purge-tree");
    write(&folder.join("a.txt"), "a");
    let file_entry = batch.quarantine_file(&mover, &file).unwrap();
    let dir_entry = batch.quarantine_file(&mover, &folder).unwrap();
    let key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\RbuQuarantinePurge",
    );
    let registry = batch
        .build_registry_backup(&EmptyRegistry, &RealFileWriter, &[key])
        .unwrap();
    let startup = StartupEntry::new(
        "FakeTask",
        "C:\\fake.exe",
        StartupSource::ScheduledTask,
        StartupScope::User,
        true,
        r"\RbuTest\FakeTask",
    );
    let startup_ref = batch.capture_startup(&platform, &startup).unwrap();
    let file_path = batch.dir().join(&file_entry.quarantine_rel_path);
    let folder_path = batch.dir().join(&dir_entry.quarantine_rel_path);
    let registry_path = batch.dir().join(&registry.rel_path);
    let startup_path = batch.dir().join(&startup_ref.rel_path);
    let batch_dir = batch.dir().to_path_buf();
    drop(batch);

    let remover = FakeRemover;
    let report = purge_quarantine_batch(&batch_dir, &remover).unwrap();
    assert_eq!(report.files_purged, 2);
    assert_eq!(report.registry_purged, 1);
    assert_eq!(report.startup_purged, 1);
    assert!(report.errors.is_empty(), "{report:?}");
    assert!(!file_path.exists());
    assert!(!folder_path.exists());
    assert!(!registry_path.exists());
    assert!(!startup_path.exists());
    assert!(
        batch_dir.join("manifest.json").is_file(),
        "UI owns history/dir removal"
    );
    assert!(load_manifest(&batch_dir).is_ok());

    let again = purge_quarantine_batch(&batch_dir, &remover).unwrap();
    assert_eq!(again.already_absent, 4);
    assert_eq!(again.files_purged, 2);
    assert_eq!(again.registry_purged, 1);
    assert_eq!(again.startup_purged, 1);
    assert!(again.errors.is_empty());
}

#[test]
fn purge_refuses_tampered_payload_before_removing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let first = dir.path().join("work").join("first.txt");
    let second = dir.path().join("work").join("second.txt");
    write(&first, "first");
    write(&second, "second");
    let first_entry = batch.quarantine_file(&mover, &first).unwrap();
    let second_entry = batch.quarantine_file(&mover, &second).unwrap();
    let first_path = batch.dir().join(&first_entry.quarantine_rel_path);
    let second_path = batch.dir().join(&second_entry.quarantine_rel_path);
    write(&second_path, "tampered");

    let remover = FakeRemover;
    let result = purge_quarantine_batch(batch.dir(), &remover);
    assert!(result.is_err());
    assert!(first_path.exists(), "preflight failure must remove nothing");
    assert!(second_path.exists());
}

#[test]
fn manifest_write_failure_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let (batch_dir, mut manifest) = fresh_manifest(dir.path());
    let manifest_path = batch_dir.join("manifest.json");
    fs::remove_file(&manifest_path).unwrap();
    fs::create_dir(&manifest_path).unwrap();
    let result = write_manifest_atomic(&batch_dir, &manifest);
    assert!(result.is_err());
    let leftovers: Vec<String> = fs::read_dir(&batch_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");

    fs::remove_dir(&manifest_path).unwrap();
    seal_manifest(&mut manifest).unwrap();
    validate_manifest(
        &manifest,
        Some(&batch_dir.file_name().unwrap().to_string_lossy()),
    )
    .unwrap();
    write_manifest_atomic(&batch_dir, &manifest).unwrap();
    let leftovers: Vec<String> = fs::read_dir(&batch_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
    assert_eq!(load_manifest(&batch_dir).unwrap(), manifest);
}

#[test]
fn manifest_integrity_changes_when_any_field_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (batch_dir, manifest) = fresh_manifest(dir.path());
    assert_eq!(compute_integrity(&manifest).unwrap(), manifest.integrity);
    let mut changed = manifest.clone();
    changed.created_unix += 1;
    assert_ne!(compute_integrity(&changed).unwrap(), manifest.integrity);
    seal_manifest(&mut changed).unwrap();
    write_raw_manifest(&batch_dir, &changed);
    validate_manifest(&load_manifest(&batch_dir).unwrap(), None).unwrap();
}

#[cfg(windows)]
fn make_junction(link: &Path, target: &Path) -> bool {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    std::process::Command::new("cmd")
        .current_dir(link.parent().unwrap())
        .args(["/D", "/C", "mklink", "/J"])
        .arg(link.file_name().unwrap())
        .arg(target)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
#[test]
fn junctioned_quarantine_root_source_and_restore_parent_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    fs::create_dir_all(&target).unwrap();
    let link_root = dir.path().join("quarantine-link");
    if !make_junction(&link_root, &target) {
        return; // OS refused junction creation: skip
    }
    let linked_store = QuarantineStore::new(&link_root);
    assert!(matches!(
        linked_store.create_batch(Vec::new()),
        Err(QuarantineError::RefusedReparse(_))
    ));
    assert!(
        target.read_dir().unwrap().next().is_none(),
        "target untouched"
    );

    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source_via_junction = link_root.join("inside.txt");
    write(&target.join("inside.txt"), "inside");
    let result = batch.quarantine_file(&mover, &source_via_junction);
    assert!(matches!(result, Err(QuarantineError::RefusedReparse(_))));
    assert!(target.join("inside.txt").exists());

    let source = dir.path().join("work").join("hello.txt");
    write(&source, "hello");
    let entry = batch.quarantine_file(&mover, &source).unwrap();
    let parent = source.parent().unwrap().to_path_buf();
    fs::remove_dir(&parent).unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    if !make_junction(&parent, &outside) {
        return;
    }
    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 0);
    assert!(report
        .errors
        .iter()
        .any(|error| error.reason == RestoreErrorReason::RefusedReparse));
    assert!(!outside.join("hello.txt").exists());
    assert!(batch.dir().join(&entry.quarantine_rel_path).exists());
    let loaded = load_manifest(batch.dir()).unwrap();
    assert_eq!(loaded.state, BatchState::Active);
}

#[test]
fn rejects_superscript_dos_device_names() {
    for bad in [
        "C:\\folder\\COM\u{00B9}.txt",
        "C:\\folder\\COM\u{00B2}",
        "C:\\folder\\LPT\u{00B3}.log",
    ] {
        assert!(
            super::validate_windows_absolute_path(bad).is_err(),
            "{bad} should be rejected"
        );
    }
    assert!(super::validate_windows_absolute_path(r"C:\folder\COM10.txt").is_ok());
}

#[test]
fn quarantine_rejects_sources_overlapping_the_store_or_batch() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let inside_root = store.root().join("loose.txt");
    write(&inside_root, "inside");
    assert!(matches!(
        batch.quarantine_file(&mover, &inside_root),
        Err(QuarantineError::UnsafePath(_))
    ));
    let inside_batch = batch.dir().join("loose.txt");
    write(&inside_batch, "inside");
    assert!(matches!(
        batch.quarantine_file(&mover, &inside_batch),
        Err(QuarantineError::UnsafePath(_))
    ));
    assert!(matches!(
        batch.quarantine_file(&mover, dir.path()),
        Err(QuarantineError::UnsafePath(_))
    ));
    assert!(inside_root.exists());
    assert!(inside_batch.exists());
}

#[test]
fn restore_rejects_targets_overlapping_the_batch() {
    let dir = tempfile::tempdir().unwrap();
    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "hello");
    batch.quarantine_file(&mover, &source).unwrap();
    let mut manifest = load_manifest(batch.dir()).unwrap();
    let target = batch
        .dir()
        .join("files")
        .join("escape.txt")
        .to_string_lossy()
        .into_owned();
    manifest.files[0].original_path = target.clone();
    seal_manifest(&mut manifest).unwrap();
    write_raw_manifest(batch.dir(), &manifest);

    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 0);
    assert!(report
        .errors
        .iter()
        .any(|error| error.reason == RestoreErrorReason::UnsafePath));
    assert!(!Path::new(&target).exists());
}

#[test]
fn post_move_identity_failure_keeps_the_payload_tracked_and_purgeable() {
    struct UnverifiedMover;
    impl QuarantineMover for UnverifiedMover {
        fn move_no_replace(
            &self,
            source: &Path,
            destination: &Path,
        ) -> Result<super::MoveOutcome, QuarantineFsError> {
            fs::rename(source, destination)
                .map_err(|error| QuarantineFsError::Other(error.to_string()))?;
            Ok(super::MoveOutcome::MovedUnverified {
                message: "injected post-move verification failure".into(),
            })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "hello");
    let error = batch
        .quarantine_file(&UnverifiedMover, &source)
        .expect_err("unverified move must be reported");
    assert!(matches!(error, QuarantineError::Verify(_)), "{error}");
    assert!(!source.exists());
    let manifest = load_manifest(batch.dir()).unwrap();
    assert_eq!(manifest.files.len(), 1);
    assert!(manifest.files[0].unverified);
    assert!(manifest.files[0].sha256.is_none());
    assert!(manifest.files[0].tree_digest.is_none());
    let payload = batch.dir().join(&manifest.files[0].quarantine_rel_path);
    assert!(payload.is_file());

    let mover = FakeMover::new();
    let platform = FakePlatform::default();
    let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
    assert_eq!(report.files_restored, 0);
    assert!(report
        .errors
        .iter()
        .any(|error| error.reason == RestoreErrorReason::Corrupt));
    let purge = purge_quarantine_batch(batch.dir(), &FakeRemover).unwrap();
    assert_eq!(purge.files_purged, 1);
    assert!(purge.errors.is_empty());
    assert!(!payload.exists());
}

#[test]
fn post_move_digest_failure_with_failed_rollback_never_stores_a_stale_hash() {
    struct RefuseRollbackMover;
    impl QuarantineMover for RefuseRollbackMover {
        fn move_no_replace(
            &self,
            source: &Path,
            destination: &Path,
        ) -> Result<super::MoveOutcome, QuarantineFsError> {
            if source
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("file-"))
            {
                return Err(QuarantineFsError::Other("rollback refused".into()));
            }
            fs::rename(source, destination)
                .map_err(|error| QuarantineFsError::Other(error.to_string()))?;
            Ok(super::MoveOutcome::Moved { identity: None })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("work").join("hello.txt");
    write(&source, "hello");
    arm_digest_failure();
    let error = batch
        .quarantine_file(&RefuseRollbackMover, &source)
        .expect_err("digest failure must be reported");
    assert!(matches!(error, QuarantineError::Verify(_)), "{error}");
    assert!(!source.exists());
    let manifest = load_manifest(batch.dir()).unwrap();
    assert_eq!(manifest.files.len(), 1);
    assert!(manifest.files[0].unverified);
    assert!(manifest.files[0].sha256.is_none());
    assert!(manifest.files[0].tree_digest.is_none());
    let payload = batch.dir().join(&manifest.files[0].quarantine_rel_path);
    assert!(payload.is_file());
}

#[cfg(windows)]
#[test]
fn junction_above_an_existing_plain_quarantine_leaf_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    fs::create_dir_all(target.join("quarantine")).unwrap();
    let link = dir.path().join("rbu-link");
    if !make_junction(&link, &target) {
        return;
    }
    let store = QuarantineStore::new(link.join("quarantine"));
    assert!(matches!(
        store.create_batch(Vec::new()),
        Err(QuarantineError::RefusedReparse(_))
    ));
    assert!(target
        .join("quarantine")
        .read_dir()
        .unwrap()
        .next()
        .is_none());
}

#[test]
fn quarantine_app_ids_preserve_distinctions_and_clean_display_names() {
    let dir = tempfile::tempdir().unwrap();
    let apps = vec![
        QuarantineApp::from_source("startup:0123456789abcdef", "Acme\nTools"),
        QuarantineApp::from_source("startup_0123456789abcdef", "Tools"),
        QuarantineApp::from_source("registry:x/y", "日本語"),
    ];
    assert_eq!(apps[0].name, "Acme Tools");
    assert_ne!(apps[0].id, apps[1].id);
    let batch = store(dir.path()).create_batch(apps.clone()).unwrap();
    assert_eq!(load_manifest(batch.dir()).unwrap().apps, apps);
}

#[test]
fn active_batch_excludes_other_operations_and_stale_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let active = store.create_active_batch(vec![]).unwrap();
    let mover = FakeMover::new();
    assert!(store.open_batch(active.batch_id()).is_err());
    assert!(
        super::purge_with_metadata(active.dir(), &FakeRemover, &active.manifest().integrity)
            .is_err()
    );
    assert!(restore_quarantine_batch(active.dir(), &mover, &FakePlatform::default()).is_err());
    let mut second = store.create_batch(vec![]).unwrap();
    let stale = store.open_batch(second.batch_id()).unwrap();
    let source = dir.path().join("example.txt");
    write(&source, "bytes");
    second.quarantine_file(&mover, &source).unwrap();
    assert!(
        super::purge_with_metadata(second.dir(), &FakeRemover, &stale.manifest().integrity)
            .is_err()
    );
    assert!(stale.discard_if_empty().is_err());
    assert_eq!(load_manifest(second.dir()).unwrap().files.len(), 1);
    assert!(active.discard_if_empty().unwrap());
}

#[test]
fn changed_bytes_during_move_are_never_restored_or_given_a_new_trusted_digest() {
    struct Changed;
    impl QuarantineMover for Changed {
        fn move_no_replace(
            &self,
            src: &Path,
            dst: &Path,
        ) -> Result<super::MoveOutcome, QuarantineFsError> {
            fs::rename(src, dst).unwrap();
            let changed = if dst.is_dir() {
                dst.join("leaf")
            } else {
                dst.to_owned()
            };
            fs::write(changed, "after").unwrap();
            Ok(super::MoveOutcome::Moved { identity: None })
        }
    }
    for tree in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut batch = store(dir.path()).create_batch(vec![]).unwrap();
        let src = dir.path().join("work").join("item");
        write(&if tree { src.join("leaf") } else { src.clone() }, "first");
        let err = batch.quarantine_file(&Changed, &src).unwrap_err();
        assert!(err.to_string().contains("contents changed"));
        let entry = &load_manifest(batch.dir()).unwrap().files[0];
        assert!(entry.unverified && entry.sha256.is_none() && entry.tree_digest.is_none());
        let parent = src.parent().unwrap();
        fs::remove_dir(parent).unwrap();
        let report =
            restore_quarantine_batch(batch.dir(), &FakeMover::new(), &FakePlatform::default())
                .unwrap();
        assert!(report.has_failures());
        assert!(!parent.exists());
        assert!(batch.dir().join(&entry.quarantine_rel_path).exists());
    }
}

#[test]
fn identical_existing_file_does_not_orphan_the_payload() {
    let dir = tempfile::tempdir().unwrap();
    let mut batch = store(dir.path()).create_batch(vec![]).unwrap();
    let source = dir.path().join("item");
    write(&source, "identical");
    let mover = FakeMover::new();
    let entry = batch.quarantine_file(&mover, &source).unwrap();
    write(&source, "identical");
    let report = restore_quarantine_batch(batch.dir(), &mover, &FakePlatform::default()).unwrap();
    assert_eq!(report.files_conflicted, 1);
    assert!(batch.dir().join(entry.quarantine_rel_path).exists());
    assert!(!load_manifest(batch.dir()).unwrap().files[0].restored);
}

#[test]
fn interrupted_journal_with_two_copies_is_not_silently_committed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let mut batch = store.create_batch(Vec::new()).unwrap();
    let source = dir.path().join("item");
    write(&source, "bytes");
    let entry = batch.quarantine_file(&FakeMover::new(), &source).unwrap();
    let mut pending = load_manifest(batch.dir()).unwrap();
    pending.pending_move = true;
    write_manifest_atomic(batch.dir(), &pending).unwrap();
    write(&source, "bytes");
    for _ in 0..2 {
        assert!(store.open_batch(batch.batch_id()).is_err());
        assert!(purge_quarantine_batch(batch.dir(), &FakeRemover).is_err());
        assert!(batch.dir().join(&entry.quarantine_rel_path).exists());
        assert!(source.exists());
    }
}

#[cfg(windows)]
#[test]
fn failed_manifest_write_preserves_original_and_cleans_uncommitted_backups() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let mut batch = store.create_batch(vec![]).unwrap();
    let source = dir.path().join("item");
    write(&source, "bytes");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(batch.dir().join("manifest.json"))
        .unwrap();
    assert!(batch.quarantine_file(&FakeMover::new(), &source).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"bytes");
    let key = RegistryKey::new(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\RbuQuarantineTest",
    );
    assert!(batch
        .build_registry_backup(&EmptyRegistry, &RealFileWriter, &[key])
        .is_err());
    assert_eq!(batch.dir().join("registry").read_dir().unwrap().count(), 0);
    drop(held);
    let mut reopened = store.open_batch(batch.batch_id()).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(batch.dir().join("manifest.json"))
        .unwrap();
    let entry = StartupEntry::new(
        "FakeRun",
        "fake.exe",
        StartupSource::Run,
        StartupScope::User,
        true,
        r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
    );
    assert!(reopened
        .capture_startup(&FakePlatform::default(), &entry)
        .is_err());
    assert_eq!(batch.dir().join("startup").read_dir().unwrap().count(), 0);
    drop(held);
    assert!(store
        .open_batch(batch.batch_id())
        .unwrap()
        .discard_if_empty()
        .unwrap());
}

#[test]
fn f05_restore_skips_only_disputed_move_and_keeps_journal() {
    for changed_source in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let mut batch = store.create_batch(vec![]).unwrap();
        let mover = FakeMover::new();
        let first = dir.path().join("first");
        let last = dir.path().join("last");
        write(&first, "safe");
        write(&last, "original");
        batch.quarantine_file(&mover, &first).unwrap();
        let item = batch.quarantine_file(&mover, &last).unwrap();
        let held = batch.dir().join(&item.quarantine_rel_path);
        let mut journal = load_manifest(batch.dir()).unwrap();
        journal.pending_move = true;
        write_manifest_atomic(batch.dir(), &journal).unwrap();
        let disputed = if changed_source {
            fs::rename(&held, &last).unwrap();
            &last
        } else {
            &held
        };
        write(disputed, "changed");
        for _ in 0..2 {
            let report =
                restore_quarantine_batch(batch.dir(), &mover, &FakePlatform::default()).unwrap();
            assert_eq!(report.errors.len(), 1);
            assert_eq!(report.errors[0].id, item.id);
            assert!(report.errors[0].message.contains("manual review"));
            assert_eq!(fs::read(&first).unwrap(), b"safe");
            assert_eq!(fs::read(disputed).unwrap(), b"changed");
            assert_eq!(last.exists(), changed_source);
            assert_eq!(held.exists(), !changed_source);
            let current = load_manifest(batch.dir()).unwrap();
            assert_eq!(current.state, BatchState::PartiallyRestored);
            assert!(current.pending_move && current.files[0].restored);
            assert_eq!(current.files[1], item);
            assert!(purge_quarantine_batch(batch.dir(), &FakeRemover).is_err());
        }
        assert_eq!(mover.calls.lock().unwrap().len(), 3);
        write(disputed, "original");
        let report =
            restore_quarantine_batch(batch.dir(), &mover, &FakePlatform::default()).unwrap();
        assert!(!report.has_failures());
        assert_eq!(fs::read(&last).unwrap(), b"original");
        let current = load_manifest(batch.dir()).unwrap();
        assert!(!current.pending_move);
        assert_eq!(current.state, BatchState::Restored);
    }
}
