//! Quarantine store and per-run batch helpers.

use std::fs;
use std::path::{Path, PathBuf};

use crate::junk::{verify_backup_directory, RegistryBackup, BACKUP_MANIFEST_FILE};
use crate::ports::{FileWriter, RegistryKey, RegistryReader};
use crate::startup::{StartupEntry, StartupSource};
use crate::util::{normalize_path_key, paths_overlap};

use super::fsops::{directory_digest, file_digest, sha256_file};
use super::manifest::{
    generate_batch_id, load_manifest, seal_manifest, validate_batch_id, validate_manifest,
    write_manifest_atomic, BackupFileDigest, BatchState, QuarantineApp, QuarantineDisposition,
    QuarantineEntryKind, QuarantineFileEntry, QuarantineManifest, RegistryBackupRef,
    StartupBackupKind, StartupBackupRef, QUARANTINE_FILES_DIR, QUARANTINE_REGISTRY_DIR,
    QUARANTINE_STARTUP_DIR,
};
use super::path::{
    create_dir_chain, ensure_plain_dir, is_reparse, reject_reparse_ancestors, sanitize_item_name,
    validate_simple_name, validate_windows_absolute_path,
};
use super::{
    CapturedStartupFile, MoveOutcome, QuarantineError, QuarantineFsError, QuarantineMover,
    QuarantinePlatform,
};

/// One lease per batch, outside the batch so metadata deletion is also covered.
/// Windows drops the exclusive handle and its name even on process termination.
#[derive(Debug)]
pub(super) struct BatchLock {
    _file: fs::File,
}

impl BatchLock {
    pub(super) fn acquire(dir: &Path) -> Result<Self, QuarantineError> {
        reject_reparse_ancestors(dir)?;
        let id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| QuarantineError::Manifest("missing batch ID".into()))?;
        validate_batch_id(id)?;
        let path = dir.with_file_name(format!(".{id}.lock"));
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
            options
                .create_new(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
        }
        #[cfg(not(windows))]
        options.create(true).truncate(false);
        let busy = || QuarantineError::Move(QuarantineFsError::Locked(dir.to_owned()));
        let file = options.open(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists
                || matches!(error.raw_os_error(), Some(32 | 33))
            {
                busy()
            } else {
                error.into()
            }
        })?;
        #[cfg(not(windows))]
        file.try_lock().map_err(|_| busy())?;
        Ok(Self { _file: file })
    }
}

type StoreCheck = fn(&Path) -> Result<(), String>;

/// Owns the quarantine root (`%LOCALAPPDATA%\rbu\quarantine` by default).
#[derive(Debug, Clone)]
pub struct QuarantineStore {
    root: PathBuf,
    prepare: Option<StoreCheck>,
    authorize: Option<StoreCheck>,
}

impl QuarantineStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            prepare: None,
            authorize: None,
        }
    }

    /// Initialize protected storage only when writing, never on a preview.
    pub fn with_preparation(mut self, prepare: StoreCheck, authorize: StoreCheck) -> Self {
        self.prepare = Some(prepare);
        self.authorize = Some(authorize);
        self
    }

    /// `<local_appdata>\rbu\quarantine` for an explicit base.
    pub fn from_local_appdata(local_appdata: &Path) -> Self {
        Self::new(crate::footprint::quarantine_root_in(local_appdata))
    }

    /// The per-user root from the current environment.
    pub fn from_environment() -> Option<Self> {
        crate::footprint::quarantine_root().map(Self::new)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Create a new batch directory (collision-safe via `create_dir`) in which
    /// a cleanup run records every file, recycle, registry and startup action.
    pub fn create_batch(
        &self,
        apps: Vec<QuarantineApp>,
    ) -> Result<QuarantineBatch, QuarantineError> {
        let mut batch = self.create_active_batch(apps)?;
        batch.lease = None;
        Ok(batch)
    }

    /// Keep a lease across the entire cleanup, including operations between captures.
    pub fn create_active_batch(
        &self,
        apps: Vec<QuarantineApp>,
    ) -> Result<QuarantineBatch, QuarantineError> {
        if let Some(prepare) = self.prepare {
            prepare(&self.root).map_err(QuarantineError::Platform)?;
        }
        create_dir_chain(&self.root)?;
        ensure_plain_dir(&self.root)?;
        let created_unix = time::OffsetDateTime::now_utc().unix_timestamp();
        for _ in 0..32 {
            let batch_id = generate_batch_id()?;
            let dir = self.root.join(&batch_id);
            match fs::create_dir(&dir) {
                Ok(()) => {
                    let lease = BatchLock::acquire(&dir)?;
                    let metadata = fs::symlink_metadata(&dir)?;
                    if is_reparse(&metadata) || !metadata.is_dir() {
                        return Err(QuarantineError::RefusedReparse(dir.display().to_string()));
                    }
                    let mut manifest = QuarantineManifest {
                        pending_move: false,
                        version: super::QUARANTINE_MANIFEST_VERSION,
                        batch_id: batch_id.clone(),
                        created_unix,
                        apps: apps.clone(),
                        files: Vec::new(),
                        registry_backups: Vec::new(),
                        startup_backups: Vec::new(),
                        state: BatchState::Active,
                        integrity: String::new(),
                    };
                    seal_manifest(&mut manifest)?;
                    if let Err(error) = validate_manifest(&manifest, Some(&batch_id)) {
                        let _ = fs::remove_dir(&dir);
                        return Err(error);
                    }
                    if let Err(error) = write_manifest_atomic(&dir, &manifest) {
                        let _ = fs::remove_dir(&dir);
                        return Err(error);
                    }
                    if let Some(check) = self.authorize {
                        if let Err(message) = check(&dir) {
                            let _ = fs::remove_file(dir.join(super::QUARANTINE_MANIFEST_FILE));
                            drop(lease);
                            let _ = fs::remove_dir(&dir);
                            return Err(QuarantineError::Platform(message));
                        }
                    }
                    return Ok(QuarantineBatch {
                        lease: Some(lease),
                        root: self.root.clone(),
                        dir,
                        manifest,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(QuarantineError::Io(error)),
            }
        }
        Err(QuarantineError::Manifest(
            "could not allocate a unique batch id".into(),
        ))
    }

    pub fn open_batch(&self, batch_id: &str) -> Result<QuarantineBatch, QuarantineError> {
        self.read_batch(batch_id, true)
    }

    /// Preview never commits a pending move or authorizes a stale deletion.
    pub fn inspect_batch(&self, batch_id: &str) -> Result<QuarantineBatch, QuarantineError> {
        self.read_batch(batch_id, false)
    }

    fn read_batch(
        &self,
        batch_id: &str,
        recover: bool,
    ) -> Result<QuarantineBatch, QuarantineError> {
        validate_batch_id(batch_id)?;
        let dir = self.root.join(batch_id);
        let _lock = BatchLock::acquire(&dir)?;
        let manifest = if recover {
            super::restore::recover_move(&dir, None)?
        } else {
            load_manifest(&dir)?
        };
        validate_manifest(&manifest, Some(batch_id))?;
        Ok(QuarantineBatch {
            lease: None,
            root: self.root.clone(),
            dir,
            manifest,
        })
    }

    /// Existing valid batch directory names, sorted. Unrelated files and
    /// directories under the root are ignored.
    pub fn list_batch_ids(&self) -> Result<Vec<String>, QuarantineError> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        reject_reparse_ancestors(&self.root)?;
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if validate_batch_id(name).is_ok() && entry.file_type()?.is_dir() {
                ids.push(name.to_string());
            }
        }
        ids.sort();
        Ok(ids)
    }
}

/// One live batch. Every mutation helper persists the manifest atomically
/// before returning; callers can create one batch per cleanup run without any
/// `Arc`/trait-object wiring.
#[derive(Debug)]
pub struct QuarantineBatch {
    lease: Option<BatchLock>,
    root: PathBuf,
    dir: PathBuf,
    manifest: QuarantineManifest,
}

pub(crate) enum QuarantineAttempt {
    Moved(QuarantineFileEntry),
    CrossVolume {
        error: QuarantineFsError,
        kind: QuarantineEntryKind,
        size_bytes: u64,
    },
}

impl QuarantineBatch {
    /// The quarantine root that contains this batch.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn manifest(&self) -> &QuarantineManifest {
        &self.manifest
    }

    pub fn batch_id(&self) -> &str {
        &self.manifest.batch_id
    }

    fn begin_change(&self) -> Result<Option<BatchLock>, QuarantineError> {
        let lock = if self.lease.is_none() {
            Some(BatchLock::acquire(&self.dir)?)
        } else {
            None
        };
        if self.manifest.pending_move
            || load_manifest(&self.dir)?.integrity != self.manifest.integrity
        {
            return Err(QuarantineError::Manifest(
                "batch changed; reopen before modifying it".into(),
            ));
        }
        Ok(lock)
    }

    /// Re-seal and atomically write `manifest.json`, validating the whole
    /// schema first. A validation failure never touches the on-disk manifest.
    fn persist(&mut self) -> Result<(), QuarantineError> {
        let mut next = self.manifest.clone();
        next.state = next.computed_state();
        seal_manifest(&mut next)?;
        validate_manifest(&next, None)?;
        write_manifest_atomic(&self.dir, &next)?;
        self.manifest.state = next.state;
        self.manifest.integrity = next.integrity;
        Ok(())
    }

    fn next_sequence(&self, prefix: &str) -> u32 {
        let mut max = 0u32;
        let ids = self
            .manifest
            .files
            .iter()
            .map(|entry| entry.id.as_str())
            .chain(
                self.manifest
                    .registry_backups
                    .iter()
                    .map(|entry| entry.id.as_str()),
            )
            .chain(
                self.manifest
                    .startup_backups
                    .iter()
                    .map(|entry| entry.id.as_str()),
            );
        for id in ids {
            if let Some(rest) = id.strip_prefix(prefix) {
                if let Ok(value) = rest.parse::<u32>() {
                    max = max.max(value);
                }
            }
        }
        max + 1
    }

    fn next_file_sequence(&self) -> u32 {
        self.next_sequence("file-")
    }

    fn files_dir(&self) -> PathBuf {
        self.dir.join(QUARANTINE_FILES_DIR)
    }

    /// Move one file or directory tree into `files/<generated-name>` with the
    /// injected same-volume mover. Journal the intent before touching the source.
    pub fn quarantine_file(
        &mut self,
        mover: &dyn QuarantineMover,
        source: &Path,
    ) -> Result<QuarantineFileEntry, QuarantineError> {
        match self.quarantine_attempt(mover, source)? {
            QuarantineAttempt::Moved(entry) => Ok(entry),
            QuarantineAttempt::CrossVolume { error, .. } => Err(error.into()),
        }
    }

    /// Keep the size and kind observed during verification. After the shell
    /// succeeds there is no longer a source to inspect.
    pub(crate) fn quarantine_attempt(
        &mut self,
        mover: &dyn QuarantineMover,
        source: &Path,
    ) -> Result<QuarantineAttempt, QuarantineError> {
        let _lock = self.begin_change()?;
        let source_str = source.to_str().ok_or_else(|| {
            QuarantineError::UnsafePath("source path is not valid Unicode".into())
        })?;
        validate_windows_absolute_path(source_str)
            .map_err(|error| QuarantineError::UnsafePath(error.to_string()))?;
        let source_path = PathBuf::from(source_str);
        let source_key = normalize_path_key(&source_path);
        if paths_overlap(&source_key, &normalize_path_key(&self.root))
            || paths_overlap(&source_key, &normalize_path_key(&self.dir))
        {
            return Err(QuarantineError::UnsafePath(format!(
                "source overlaps the quarantine storage: {}",
                source_path.display()
            )));
        }
        let parent = source_path
            .parent()
            .ok_or_else(|| QuarantineError::UnsafePath("source has no parent directory".into()))?;
        reject_reparse_ancestors(parent)?;
        let metadata = match fs::symlink_metadata(&source_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(QuarantineFsError::SourceMissing(source_path).into())
            }
            Err(error) => return Err(super::fsops::read_error(&source_path, error)),
        };
        if is_reparse(&metadata) {
            return Err(QuarantineFsError::RefusedReparse(source_path).into());
        }
        let kind = if metadata.is_dir() {
            QuarantineEntryKind::Directory
        } else if metadata.is_file() {
            QuarantineEntryKind::File
        } else {
            return Err(QuarantineError::UnsafePath(format!(
                "unsupported source type: {}",
                source_path.display()
            )));
        };
        let (source_size, source_digest) = match kind {
            QuarantineEntryKind::File => file_digest(&source_path)?,
            QuarantineEntryKind::Directory => directory_digest(&source_path)?,
        };

        let files_dir = self.files_dir();
        create_dir_chain(&files_dir)?;
        ensure_plain_dir(&files_dir)?;
        let leaf = source_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("item");
        let sanitized = sanitize_item_name(leaf);
        let mut sequence = self.next_file_sequence();
        let (item_name, sequence) = loop {
            let name = format!("file-{sequence:04}-{sanitized}");
            let destination = files_dir.join(&name);
            match fs::symlink_metadata(&destination) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    break (name, sequence)
                }
                Ok(_) => sequence += 1,
                Err(error) => return Err(QuarantineError::Io(error)),
            }
        };
        let destination = files_dir.join(&item_name);
        // A crash must leave either the original or a durable record describing
        // exactly what we meant to move. The pending flag is cleared only after verification.
        let mut entry = QuarantineFileEntry {
            id: format!("file-{sequence:04}"),
            original_path: source_str.to_owned(),
            quarantine_rel_path: format!("{QUARANTINE_FILES_DIR}/{item_name}"),
            kind,
            size_bytes: source_size,
            disposition: QuarantineDisposition::Quarantined,
            restored: false,
            sha256: (kind == QuarantineEntryKind::File).then(|| source_digest.clone()),
            tree_digest: (kind == QuarantineEntryKind::Directory).then(|| source_digest.clone()),
            source_identity: None,
            unverified: false,
        };
        let mut intent = self.manifest.clone();
        intent.pending_move = true;
        intent.files.push(entry.clone());
        intent.state = intent.computed_state();
        seal_manifest(&mut intent)?;
        validate_manifest(&intent, None)?;
        write_manifest_atomic(&self.dir, &intent)?;

        let outcome = match mover.move_no_replace(&source_path, &destination) {
            Ok(outcome) => outcome,
            Err(error @ QuarantineFsError::CrossVolume { .. }) => {
                self.persist()?;
                return Ok(QuarantineAttempt::CrossVolume {
                    error,
                    kind,
                    size_bytes: source_size,
                });
            }
            Err(error) => {
                self.persist()?;
                return Err(error.into());
            }
        };
        let failure = match outcome {
            MoveOutcome::MovedUnverified { message } => Some(message),
            MoveOutcome::Moved { identity } => {
                entry.source_identity = identity;
                match digest_payload(kind, &destination) {
                    Ok((size, digest)) if size == source_size && digest == source_digest => None,
                    Ok(_) => Some("contents changed during move".into()),
                    Err(error) => match mover.move_no_replace(&destination, &source_path) {
                        Ok(MoveOutcome::Moved { .. }) => {
                            self.persist()?;
                            return Err(error);
                        }
                        Ok(MoveOutcome::MovedUnverified { message }) => {
                            return Err(QuarantineError::Verify(format!(
                                "rollback needs review at {}: {message}",
                                source_path.display()
                            )));
                        }
                        Err(rollback) => Some(format!(
                            "digest failed ({error}), rollback failed ({rollback})"
                        )),
                    },
                }
            }
        };
        if failure.is_some() {
            entry.unverified = true;
            entry.sha256 = None;
            entry.tree_digest = None;
        }
        self.manifest.files.push(entry.clone());
        if let Err(error) = self.persist() {
            self.manifest = intent;
            return Err(QuarantineError::Verify(format!(
                "move pending recovery at {}: {error}",
                destination.display()
            )));
        }
        if let Some(reason) = failure {
            return Err(QuarantineError::Verify(format!(
                "moved to quarantine but verification is incomplete ({reason}); copy remains at {}",
                destination.display()
            )));
        }
        Ok(QuarantineAttempt::Moved(entry))
    }

    /// Record an item whose source is still available for inspection.
    /// Cleanup uses the snapshot taken before the shell operation instead.
    pub fn record_recycled(
        &mut self,
        source: &Path,
        kind: QuarantineEntryKind,
    ) -> Result<QuarantineFileEntry, QuarantineError> {
        self.record_recycled_inner(source, kind, None)
    }

    pub(crate) fn record_recycled_snapshot(
        &mut self,
        source: &Path,
        kind: QuarantineEntryKind,
        size_bytes: u64,
    ) -> Result<QuarantineFileEntry, QuarantineError> {
        self.record_recycled_inner(source, kind, Some(size_bytes))
    }

    fn record_recycled_inner(
        &mut self,
        source: &Path,
        kind: QuarantineEntryKind,
        snapshot: Option<u64>,
    ) -> Result<QuarantineFileEntry, QuarantineError> {
        let _lock = self.begin_change()?;
        let source_str = source.to_str().ok_or_else(|| {
            QuarantineError::UnsafePath("source path is not valid Unicode".into())
        })?;
        validate_windows_absolute_path(source_str)
            .map_err(|error| QuarantineError::UnsafePath(error.to_string()))?;
        let size_bytes = if let Some(size) = snapshot {
            size
        } else {
            if let Some(parent) = source.parent() {
                reject_reparse_ancestors(parent)?;
            }
            let meta = fs::symlink_metadata(source)?;
            if is_reparse(&meta) {
                return Err(QuarantineError::RefusedReparse(
                    source.display().to_string(),
                ));
            }
            match kind {
                QuarantineEntryKind::File if meta.is_file() => meta.len(),
                QuarantineEntryKind::Directory if meta.is_dir() => directory_digest(source)?.0,
                _ => {
                    return Err(QuarantineError::UnsafePath(
                        "unexpected recycled item type".into(),
                    ))
                }
            }
        };
        let sequence = self.next_file_sequence();
        let entry = QuarantineFileEntry {
            id: format!("file-{sequence:04}"),
            original_path: source_str.to_string(),
            quarantine_rel_path: String::new(),
            kind,
            size_bytes,
            disposition: QuarantineDisposition::RecycleBin,
            restored: false,
            sha256: None,
            tree_digest: None,
            source_identity: None,
            unverified: false,
        };
        self.manifest.files.push(entry.clone());
        if let Err(error) = self.persist() {
            self.manifest.files.pop();
            return Err(error);
        }
        Ok(entry)
    }

    /// Build a v2 `BackupManifest` under `registry/<id>/`, verify it with
    /// `verify_backup_directory`, record the v2 manifest digest and persist.
    pub fn build_registry_backup(
        &mut self,
        reader: &dyn RegistryReader,
        writer: &dyn FileWriter,
        keys: &[RegistryKey],
    ) -> Result<RegistryBackupRef, QuarantineError> {
        self.build_registry_backup_reviewed(reader, writer, keys, &[])
    }

    /// Same as [`Self::build_registry_backup`], plus reviewed registry-value
    /// snapshots (registration removals) in the same verified v2 backup.
    pub fn build_registry_backup_reviewed(
        &mut self,
        reader: &dyn RegistryReader,
        writer: &dyn FileWriter,
        keys: &[RegistryKey],
        registrations: &[(&RegistryKey, Option<&crate::ports::RegistryValue>)],
    ) -> Result<RegistryBackupRef, QuarantineError> {
        let _lock = self.begin_change()?;
        let registry_root = self.dir.join(QUARANTINE_REGISTRY_DIR);
        create_dir_chain(&registry_root)?;
        ensure_plain_dir(&registry_root)?;
        let mut sequence = self.next_sequence("backup-");
        let (id, dir) = loop {
            let id = format!("backup-{sequence:04}");
            let dir = registry_root.join(&id);
            match fs::symlink_metadata(&dir) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break (id, dir),
                Ok(_) => sequence += 1,
                Err(error) => return Err(QuarantineError::Io(error)),
            }
        };
        // The manifest requires an exact direct child. Reserve it exclusively
        // after validation and never remove a competing writer's directory.
        let mut reserved = false;
        let result = (|| -> Result<_, QuarantineError> {
            RegistryBackup::build_with_reservation(
                reader,
                writer,
                &dir,
                keys,
                registrations,
                |path| {
                    fs::create_dir(path)?;
                    reserved = true;
                    Ok(path.to_owned())
                },
            )
            .map_err(|error| QuarantineError::RegistryBackup(error.message))?;
            if let Err(error) = verify_backup_directory(&dir) {
                return Err(QuarantineError::RegistryBackup(error));
            }
            let manifest_sha256 = sha256_file(&dir.join(BACKUP_MANIFEST_FILE))?;
            let entry = RegistryBackupRef {
                id: id.clone(),
                rel_path: format!("{QUARANTINE_REGISTRY_DIR}/{id}"),
                manifest_sha256,
                restored: false,
            };
            self.manifest.registry_backups.push(entry.clone());
            if let Err(error) = self.persist() {
                self.manifest.registry_backups.pop();
                return Err(error);
            }
            Ok(entry)
        })();
        if reserved {
            return finish_capture(&dir, result);
        }
        result
    }

    /// Ask the platform adapter to capture one startup entry into
    /// `startup/<id>/`, verify the produced files, record their digests and
    /// persist. The entry itself is not deleted here.
    pub fn capture_startup(
        &mut self,
        platform: &dyn QuarantinePlatform,
        entry: &StartupEntry,
    ) -> Result<StartupBackupRef, QuarantineError> {
        let _lock = self.begin_change()?;
        let startup_root = self.dir.join(QUARANTINE_STARTUP_DIR);
        create_dir_chain(&startup_root)?;
        ensure_plain_dir(&startup_root)?;
        let mut sequence = self.next_sequence("startup-");
        let (id, dir) = loop {
            let id = format!("startup-{sequence:04}");
            let dir = startup_root.join(&id);
            match fs::symlink_metadata(&dir) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break (id, dir),
                Ok(_) => sequence += 1,
                Err(error) => return Err(QuarantineError::Io(error)),
            }
        };
        fs::create_dir(&dir)?;
        let result = (|| -> Result<_, QuarantineError> {
            let capture = platform
                .capture_startup(entry, &dir)
                .map_err(QuarantineError::Platform)?;
            let files = verify_captured_files(&dir, capture.files)?;
            let source = match entry.source {
                StartupSource::Run | StartupSource::RunOnce => StartupBackupKind::RegistryRun,
                StartupSource::StartupFolder => StartupBackupKind::StartupFolder,
                StartupSource::ScheduledTask => StartupBackupKind::ScheduledTask,
            };
            let backup = StartupBackupRef {
                id: id.clone(),
                rel_path: format!("{QUARANTINE_STARTUP_DIR}/{id}"),
                source,
                location: entry.location.clone(),
                name: entry.name.clone(),
                original_path: capture.original_path,
                registry_view: capture.registry_view,
                files,
                restored: false,
            };
            self.manifest.startup_backups.push(backup.clone());
            if let Err(error) = self.persist() {
                self.manifest.startup_backups.pop();
                return Err(error);
            }
            Ok(backup)
        })();
        finish_capture(&dir, result)
    }

    /// Forget a startup capture whose entry was not deleted (or whose deletion
    /// could not be confirmed), removing its artifacts so the batch never
    /// advertises an undo for a live startup entry.
    pub fn discard_startup_capture(
        &mut self,
        backup: &StartupBackupRef,
    ) -> Result<(), QuarantineError> {
        let _lock = self.begin_change()?;
        let Some(index) = self
            .manifest
            .startup_backups
            .iter()
            .position(|candidate| candidate.id == backup.id)
        else {
            return Ok(());
        };
        let removed = self.manifest.startup_backups.remove(index);
        if let Err(error) = self.persist() {
            self.manifest.startup_backups.insert(index, removed);
            return Err(error);
        }
        let dir = self.dir.join(QUARANTINE_STARTUP_DIR).join(&removed.id);
        if let Err(error) = remove_plain_capture_dir(&dir) {
            self.manifest.startup_backups.insert(index, removed);
            let _ = self.persist();
            return Err(error);
        }
        Ok(())
    }

    /// Remove a batch that gained no records at all. Returns `true` when the
    /// batch directory and manifest are gone. A batch with any record is kept.
    pub fn discard_if_empty(self) -> Result<bool, QuarantineError> {
        let _lock = self.begin_change()?;
        if !self.manifest.files.is_empty()
            || !self.manifest.registry_backups.is_empty()
            || !self.manifest.startup_backups.is_empty()
        {
            return Ok(false);
        }
        for subdir in [
            QUARANTINE_FILES_DIR,
            QUARANTINE_REGISTRY_DIR,
            QUARANTINE_STARTUP_DIR,
        ] {
            match fs::remove_dir(self.dir.join(subdir)) {
                Ok(()) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                    ) => {}
                Err(error) => return Err(QuarantineError::Io(error)),
            }
        }
        for entry in fs::read_dir(&self.dir)? {
            if entry?.file_name() != super::QUARANTINE_MANIFEST_FILE {
                return Ok(false);
            }
        }
        fs::remove_file(self.dir.join(super::QUARANTINE_MANIFEST_FILE))?;
        match fs::remove_dir(&self.dir) {
            Ok(()) => Ok(true),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                Ok(false)
            }
            Err(error) => Err(QuarantineError::Io(error)),
        }
    }
}

fn digest_payload(
    kind: QuarantineEntryKind,
    path: &Path,
) -> Result<(u64, String), QuarantineError> {
    #[cfg(test)]
    if super::tests::fail_next_digest() {
        return Err(QuarantineError::Io(std::io::Error::other(
            "injected post-move digest failure",
        )));
    }
    match kind {
        QuarantineEntryKind::File => Ok(file_digest(path)?),
        QuarantineEntryKind::Directory => Ok(directory_digest(path)?),
    }
}

fn finish_capture<T>(dir: &Path, result: Result<T, QuarantineError>) -> Result<T, QuarantineError> {
    result.map_err(|error| match remove_plain_capture_dir(dir) {
        Ok(()) => error,
        Err(cleanup) => QuarantineError::Platform(format!(
            "{error}; failed capture needs review at {}: {cleanup}",
            dir.display()
        )),
    })
}

fn remove_plain_capture_dir(dir: &Path) -> Result<(), QuarantineError> {
    reject_reparse_ancestors(dir)?;
    let metadata = match fs::symlink_metadata(dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(QuarantineError::Io(error)),
    };
    if is_reparse(&metadata) || !metadata.is_dir() {
        return Err(QuarantineError::UnsafePath(format!(
            "capture path is not a plain directory: {}",
            dir.display()
        )));
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if is_reparse(&metadata) || !metadata.is_file() {
            return Err(QuarantineError::UnsafePath(format!(
                "unexpected entry in capture: {}",
                path.display()
            )));
        }
        fs::remove_file(&path)?;
    }
    fs::remove_dir(dir)?;
    Ok(())
}

fn verify_captured_files(
    dir: &Path,
    captured: Vec<CapturedStartupFile>,
) -> Result<Vec<BackupFileDigest>, QuarantineError> {
    let mut actual: Vec<String> = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let metadata = fs::symlink_metadata(entry.path())?;
        if is_reparse(&metadata) || !metadata.is_file() {
            return Err(QuarantineError::RefusedReparse(
                entry.path().display().to_string(),
            ));
        }
        actual.push(name);
    }
    let mut listed: Vec<String> = captured.iter().map(|file| file.file.clone()).collect();
    actual.sort();
    listed.sort();
    if actual != listed {
        return Err(QuarantineError::Platform(
            "captured startup files do not match the artifact directory".into(),
        ));
    }
    let mut files = Vec::new();
    for file in captured {
        validate_simple_name(&file.file)
            .map_err(|error| QuarantineError::Platform(error.to_string()))?;
        let (bytes, sha256) = file_digest(&dir.join(&file.file))?;
        if bytes != file.bytes || sha256 != file.sha256 {
            return Err(QuarantineError::Platform(format!(
                "captured artifact {} failed digest verification",
                file.file
            )));
        }
        files.push(BackupFileDigest {
            file: file.file,
            bytes,
            sha256,
        });
    }
    Ok(files)
}
