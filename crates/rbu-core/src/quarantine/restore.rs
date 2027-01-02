//! Restore and purge engine for quarantine batches.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::junk::{
    verify_backup_directory, VerifiedBackup, VerifiedBackupFile, BACKUP_MANIFEST_FILE,
};
use crate::ports::{DeleteMode, FileRemover, RemoveOutcome};
use crate::util::{normalize_path_key, paths_overlap};

use super::batch::BatchLock;
use super::fsops::{directory_digest, file_digest, sha256_file};
use super::manifest::{
    load_manifest, seal_manifest, validate_manifest, write_manifest_atomic, QuarantineDisposition,
    QuarantineEntryKind, QuarantineFileEntry, QuarantineManifest, RegistryBackupRef,
    StartupBackupKind, StartupBackupRef, QUARANTINE_FILES_DIR, QUARANTINE_MANIFEST_FILE,
    QUARANTINE_REGISTRY_DIR, QUARANTINE_STARTUP_DIR,
};
use super::path::{is_reparse, reject_reparse_ancestors, rel_under, validate_simple_name};
use super::{
    MoveOutcome, PlatformRestoreError, QuarantineError, QuarantineFsError, QuarantineMover,
    QuarantinePlatform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreCategory {
    File,
    Registry,
    Startup,
    Batch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreErrorReason {
    ConflictExists,
    CrossVolume,
    SourceMissing,
    RefusedReparse,
    UnsafePath,
    Locked,
    IdentityChanged,
    AccessDenied,
    IntegrityMismatch,
    Corrupt,
    PersistFailed,
    Platform,
    Io,
}

impl RestoreErrorReason {
    fn from_quarantine_error(error: &QuarantineError) -> Self {
        match error {
            QuarantineError::UnsafePath(_) => Self::UnsafePath,
            QuarantineError::RefusedReparse(_) => Self::RefusedReparse,
            QuarantineError::Move(error) => error.reason(),
            QuarantineError::Integrity => Self::IntegrityMismatch,
            QuarantineError::Manifest(_) | QuarantineError::Duplicate { .. } => Self::Corrupt,
            QuarantineError::UnsupportedVersion(_) => Self::Corrupt,
            QuarantineError::Io(_) => Self::Io,
            QuarantineError::RegistryBackup(_) => Self::IntegrityMismatch,
            QuarantineError::Platform(_) => Self::Platform,
            QuarantineError::Verify(_) => Self::Corrupt,
        }
    }
}

/// One structured per-item restore/purge failure. `files_conflicted` counts
/// file conflicts separately; they are also present here with `ConflictExists`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreItemError {
    pub category: RestoreCategory,
    pub id: String,
    pub path: String,
    pub reason: RestoreErrorReason,
    pub message: String,
}

/// Outcome of [`restore_quarantine_batch`]. Restored counts include items that
/// were already marked restored (a retry is a successful no-op).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    /// No-ops included in the cumulative totals, excluded from current CLI successes.
    #[serde(skip)]
    pub already_restored: usize,
    pub files_restored: usize,
    pub files_conflicted: usize,
    pub files_in_recycle_bin: usize,
    pub registry_restored: usize,
    pub startup_restored: usize,
    pub errors: Vec<RestoreItemError>,
}

impl RestoreReport {
    pub fn has_failures(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Outcome of [`purge_quarantine_batch`]. Counts include payloads that were
/// already absent from an earlier partial purge.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PurgeReport {
    /// No-ops included in the cumulative totals, excluded from current CLI successes.
    #[serde(skip)]
    pub already_absent: usize,
    pub files_purged: usize,
    pub registry_purged: usize,
    pub startup_purged: usize,
    pub errors: Vec<RestoreItemError>,
}

impl PurgeReport {
    pub fn has_failures(&self) -> bool {
        !self.errors.is_empty()
    }
}

fn item_error(
    category: RestoreCategory,
    id: &str,
    path: &str,
    reason: RestoreErrorReason,
    message: impl Into<String>,
) -> RestoreItemError {
    RestoreItemError {
        category,
        id: id.to_string(),
        path: path.to_string(),
        reason,
        message: message.into(),
    }
}

/// Verify the quarantined payload for one file entry and return its path.
fn verify_quarantined_entry(
    batch_dir: &Path,
    entry: &QuarantineFileEntry,
    allow_unverified: bool,
) -> Result<PathBuf, (RestoreErrorReason, String)> {
    let path = rel_under(batch_dir, &entry.quarantine_rel_path, QUARANTINE_FILES_DIR)
        .map_err(|error| (RestoreErrorReason::UnsafePath, error.to_string()))?;
    let Some(parent) = path.parent() else {
        return Err((RestoreErrorReason::UnsafePath, "missing parent".into()));
    };
    reject_reparse_ancestors(parent).map_err(|error| (error_reason(&error), error.to_string()))?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err((
                RestoreErrorReason::SourceMissing,
                format!("quarantined copy is missing: {}", path.display()),
            ))
        }
        Err(error) => return Err((RestoreErrorReason::Io, error.to_string())),
    };
    if is_reparse(&metadata) {
        return Err((
            RestoreErrorReason::RefusedReparse,
            format!("quarantined copy is a reparse point: {}", path.display()),
        ));
    }
    if entry.unverified && !allow_unverified {
        return Err((
            RestoreErrorReason::Corrupt,
            "entry was recorded without successful post-move verification; restore refused".into(),
        ));
    }
    match entry.kind {
        QuarantineEntryKind::File => {
            if !metadata.is_file() {
                return Err((
                    RestoreErrorReason::Corrupt,
                    "quarantined entry is not a regular file".into(),
                ));
            }
            if entry.unverified {
                return Ok(path);
            }
            let (bytes, digest) =
                file_digest(&path).map_err(|error| (error_reason(&error), error.to_string()))?;
            if bytes != entry.size_bytes || Some(digest.as_str()) != entry.sha256.as_deref() {
                return Err((
                    RestoreErrorReason::IntegrityMismatch,
                    "quarantined file size or SHA-256 differs from the manifest".into(),
                ));
            }
        }
        QuarantineEntryKind::Directory => {
            if !metadata.is_dir() {
                return Err((
                    RestoreErrorReason::Corrupt,
                    "quarantined entry is not a directory".into(),
                ));
            }
            if entry.unverified {
                return Ok(path);
            }
            let (bytes, digest) = directory_digest(&path)
                .map_err(|error| (error_reason(&error), error.to_string()))?;
            if bytes != entry.size_bytes || Some(digest.as_str()) != entry.tree_digest.as_deref() {
                return Err((
                    RestoreErrorReason::IntegrityMismatch,
                    "quarantined tree digest differs from the manifest".into(),
                ));
            }
        }
    }
    Ok(path)
}

fn error_reason(error: &QuarantineError) -> RestoreErrorReason {
    RestoreErrorReason::from_quarantine_error(error)
}

/// Whether an existing destination already contains exactly the recorded
/// bytes. Used only to recognize a restore whose manifest update was
/// interrupted; it never authorizes replacing different content.
fn destination_matches_entry(destination: &Path, entry: &QuarantineFileEntry) -> bool {
    let Ok(metadata) = fs::symlink_metadata(destination) else {
        return false;
    };
    if is_reparse(&metadata) {
        return false;
    }
    match entry.kind {
        QuarantineEntryKind::File => {
            if !metadata.is_file() {
                return false;
            }
            file_digest(destination).is_ok_and(|(bytes, digest)| {
                bytes == entry.size_bytes && Some(digest.as_str()) == entry.sha256.as_deref()
            })
        }
        QuarantineEntryKind::Directory => {
            if !metadata.is_dir() {
                return false;
            }
            directory_digest(destination).is_ok_and(|(bytes, digest)| {
                bytes == entry.size_bytes && Some(digest.as_str()) == entry.tree_digest.as_deref()
            })
        }
    }
}

/// A single matching source means the rename never happened. A single
/// matching payload means it finished. Anything else needs manual review.
fn pending_was_moved(dir: &Path, entry: &QuarantineFileEntry) -> Result<bool, QuarantineError> {
    let source = Path::new(&entry.original_path);
    let payload = rel_under(dir, &entry.quarantine_rel_path, QUARANTINE_FILES_DIR)?;
    let present = |path: &Path| -> Result<bool, QuarantineError> {
        if let Some(parent) = path.parent() {
            reject_reparse_ancestors(parent)?;
        }
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    };
    match (present(source)?, present(&payload)?) {
        (true, false) if destination_matches_entry(source, entry) => Ok(false),
        (false, true) if destination_matches_entry(&payload, entry) => Ok(true),
        _ => Err(QuarantineError::Verify(format!(
            "ambiguous source and payload: {} and {}",
            source.display(),
            payload.display()
        ))),
    }
}

/// Called under the batch lease. Only restore may continue past an unresolved
/// journal entry. Manifest validation and persistence failures remain fatal.
pub(super) fn recover_move(
    dir: &Path,
    report: Option<&mut RestoreReport>,
) -> Result<QuarantineManifest, QuarantineError> {
    let mut manifest = load_manifest(dir)?;
    if !manifest.pending_move {
        return Ok(manifest);
    }
    let entry = manifest.files.last().expect("validated pending entry");
    match pending_was_moved(dir, entry) {
        Ok(false) => {
            manifest.files.pop();
        }
        Ok(true) => {}
        Err(error) => {
            let Some(report) = report else {
                return Err(error);
            };
            report.errors.push(item_error(
                RestoreCategory::File,
                &entry.id,
                &entry.original_path,
                error_reason(&error),
                format!("Interrupted move needs manual review: {error}"),
            ));
            return Ok(manifest);
        }
    }
    manifest.pending_move = false;
    manifest.state = manifest.computed_state();
    seal_manifest(&mut manifest)?;
    validate_manifest(&manifest, None)?;
    write_manifest_atomic(dir, &manifest)?;
    Ok(manifest)
}

/// Restore one batch. Every payload is verified before it moves; file moves
/// use `move_no_replace` and a pre-existing destination is refused with
/// `ConflictExists` while the quarantined copy stays intact. A destination
/// with the recorded digest counts as restored only if the payload is gone.
/// Checkpoint each successful item before starting the next one.
pub fn restore_quarantine_batch(
    batch_dir: &Path,
    mover: &dyn QuarantineMover,
    platform: &dyn QuarantinePlatform,
) -> Result<RestoreReport, QuarantineError> {
    let _lease = BatchLock::acquire(batch_dir)?;
    let mut report = RestoreReport::default();
    let mut manifest = recover_move(batch_dir, Some(&mut report))?;
    let pending = manifest.pending_move.then(|| {
        let entry = manifest.files.last().expect("validated pending entry");
        (
            normalize_path_key(Path::new(&entry.original_path)),
            normalize_path_key(&batch_dir.join(&entry.quarantine_rel_path)),
        )
    });
    let batch_key = normalize_path_key(batch_dir);
    let root_key = batch_dir.parent().map(normalize_path_key);

    for index in 0..manifest.files.len() {
        if manifest.pending_move && index + 1 == manifest.files.len() {
            continue; // Still journaled. Never reinterpret it as a completed move.
        }
        let entry = manifest.files[index].clone();
        match entry.disposition {
            QuarantineDisposition::RecycleBin => {
                report.files_in_recycle_bin += 1;
                continue;
            }
            QuarantineDisposition::Quarantined => {}
        }
        if entry.restored {
            report.already_restored += 1;
            report.files_restored += 1;
            continue;
        }
        let original = PathBuf::from(&entry.original_path);
        let original_key = normalize_path_key(&original);
        if pending.as_ref().is_some_and(|(source, payload)| {
            let held = normalize_path_key(&batch_dir.join(&entry.quarantine_rel_path));
            [source, payload]
                .iter()
                .any(|key| paths_overlap(&original_key, key) || paths_overlap(&held, key))
        }) {
            report.errors.push(item_error(
                RestoreCategory::File,
                &entry.id,
                &entry.original_path,
                RestoreErrorReason::UnsafePath,
                "path overlaps an interrupted move awaiting review",
            ));
            continue;
        }
        if paths_overlap(&original_key, &batch_key)
            || root_key
                .as_deref()
                .is_some_and(|root| paths_overlap(&original_key, root))
        {
            report.errors.push(item_error(
                RestoreCategory::File,
                &entry.id,
                &entry.original_path,
                RestoreErrorReason::UnsafePath,
                "restore target overlaps the quarantine storage",
            ));
            continue;
        }
        if let Err(error) = reject_reparse_ancestors(original.parent().unwrap_or(&original)) {
            report.errors.push(item_error(
                RestoreCategory::File,
                &entry.id,
                &entry.original_path,
                error_reason(&error),
                error.to_string(),
            ));
            continue;
        }
        match fs::symlink_metadata(&original) {
            Ok(_) => {
                let payload =
                    rel_under(batch_dir, &entry.quarantine_rel_path, QUARANTINE_FILES_DIR)?;
                reject_reparse_ancestors(payload.parent().unwrap_or(batch_dir))?;
                let gone = matches!(fs::symlink_metadata(&payload), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
                if gone && destination_matches_entry(&original, &entry) {
                    // The move may have completed before a crash prevented the
                    // manifest update. Identical bytes are a successful no-op;
                    // different bytes are a conflict and are never replaced.
                    manifest.files[index].restored = true;
                    report.already_restored += 1;
                    report.files_restored += 1;
                    if !checkpoint(batch_dir, &mut manifest, &mut report) {
                        return Ok(report);
                    }
                } else {
                    report.files_conflicted += 1;
                    report.errors.push(item_error(
                        RestoreCategory::File,
                        &entry.id,
                        &entry.original_path,
                        RestoreErrorReason::ConflictExists,
                        "destination already exists; quarantined copy left intact",
                    ));
                }
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                report.errors.push(item_error(
                    RestoreCategory::File,
                    &entry.id,
                    &entry.original_path,
                    RestoreErrorReason::Io,
                    error.to_string(),
                ));
                continue;
            }
        }
        let quarantined = match verify_quarantined_entry(batch_dir, &entry, false) {
            Ok(path) => path,
            Err((reason, message)) => {
                report.errors.push(item_error(
                    RestoreCategory::File,
                    &entry.id,
                    &entry.original_path,
                    reason,
                    message,
                ));
                continue;
            }
        };
        let moved = match mover.move_no_replace_restore(&quarantined, &original) {
            Ok(MoveOutcome::Moved { .. }) => Ok(()),
            Ok(MoveOutcome::MovedUnverified { message }) => {
                if destination_matches_entry(&original, &entry) {
                    Ok(())
                } else {
                    Err(item_error(
                        RestoreCategory::File,
                        &entry.id,
                        &entry.original_path,
                        RestoreErrorReason::IdentityChanged,
                        format!(
                            "the move completed but the destination could not be verified: {message}"
                        ),
                    ))
                }
            }
            Err(error) => {
                if matches!(error, QuarantineFsError::ConflictExists(_)) {
                    report.files_conflicted += 1;
                }
                let reason = error.reason();
                Err(item_error(
                    RestoreCategory::File,
                    &entry.id,
                    &entry.original_path,
                    reason,
                    error.to_string(),
                ))
            }
        };
        match moved {
            Ok(()) => {
                manifest.files[index].restored = true;
                report.files_restored += 1;
                if !checkpoint(batch_dir, &mut manifest, &mut report) {
                    return Ok(report);
                }
            }
            Err(error) => report.errors.push(error),
        }
    }

    for index in 0..manifest.registry_backups.len() {
        let backup = manifest.registry_backups[index].clone();
        if backup.restored {
            report.already_restored += 1;
            report.registry_restored += 1;
            continue;
        }
        match restore_registry_backup(batch_dir, &backup, platform) {
            Ok(()) => {
                manifest.registry_backups[index].restored = true;
                report.registry_restored += 1;
                if !checkpoint(batch_dir, &mut manifest, &mut report) {
                    return Ok(report);
                }
            }
            Err((reason, message)) => report.errors.push(item_error(
                RestoreCategory::Registry,
                &backup.id,
                &backup.rel_path,
                reason,
                message,
            )),
        }
    }

    for index in 0..manifest.startup_backups.len() {
        let backup = manifest.startup_backups[index].clone();
        if backup.restored {
            report.already_restored += 1;
            report.startup_restored += 1;
            continue;
        }
        if let (Some((source, payload)), Some(path)) = (&pending, &backup.original_path) {
            let key = normalize_path_key(Path::new(path));
            if paths_overlap(&key, source) || paths_overlap(&key, payload) {
                report.errors.push(item_error(
                    RestoreCategory::Startup,
                    &backup.id,
                    path,
                    RestoreErrorReason::UnsafePath,
                    "startup target overlaps an interrupted move awaiting review",
                ));
                continue;
            }
        }
        match restore_startup_backup(batch_dir, &backup, platform) {
            Ok(()) => {
                manifest.startup_backups[index].restored = true;
                report.startup_restored += 1;
                if !checkpoint(batch_dir, &mut manifest, &mut report) {
                    return Ok(report);
                }
            }
            Err((reason, message)) => report.errors.push(item_error(
                RestoreCategory::Startup,
                &backup.id,
                &backup.rel_path,
                reason,
                message,
            )),
        }
    }

    Ok(report)
}

fn checkpoint(dir: &Path, manifest: &mut QuarantineManifest, report: &mut RestoreReport) -> bool {
    manifest.state = manifest.computed_state();
    let saved = seal_manifest(manifest)
        .and_then(|()| validate_manifest(manifest, None))
        .and_then(|()| write_manifest_atomic(dir, manifest));
    if let Err(error) = saved {
        report.errors.push(item_error(
            RestoreCategory::Batch,
            &manifest.batch_id,
            &dir.display().to_string(),
            RestoreErrorReason::PersistFailed,
            error.to_string(),
        ));
        return false;
    }
    true
}

fn restore_registry_backup(
    batch_dir: &Path,
    backup: &RegistryBackupRef,
    platform: &dyn QuarantinePlatform,
) -> Result<(), (RestoreErrorReason, String)> {
    let dir = rel_under(batch_dir, &backup.rel_path, QUARANTINE_REGISTRY_DIR)
        .map_err(|error| (error_reason(&error), error.to_string()))?;
    let verified: VerifiedBackup = verify_backup_directory(&dir)
        .map_err(|message| (RestoreErrorReason::IntegrityMismatch, message))?;
    let manifest_sha = sha256_file(&dir.join(BACKUP_MANIFEST_FILE))
        .map_err(|error| (error_reason(&error), error.to_string()))?;
    if manifest_sha != backup.manifest_sha256 {
        return Err((
            RestoreErrorReason::IntegrityMismatch,
            "v2 registry backup manifest differs from the digest recorded in the batch manifest"
                .into(),
        ));
    }
    platform
        .import_registry_backup(&verified)
        .map_err(|message| (RestoreErrorReason::Platform, message))
}

fn verify_artifact_file(
    path: &Path,
    file: &str,
    expected_bytes: u64,
    expected_sha256: &str,
) -> Result<VerifiedBackupFile, (RestoreErrorReason, String)> {
    validate_simple_name(file)
        .map_err(|error| (RestoreErrorReason::UnsafePath, error.to_string()))?;
    let Some(parent) = path.parent() else {
        return Err((RestoreErrorReason::UnsafePath, "missing parent".into()));
    };
    reject_reparse_ancestors(parent).map_err(|error| (error_reason(&error), error.to_string()))?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err((
                RestoreErrorReason::SourceMissing,
                format!("startup artifact is missing: {}", path.display()),
            ))
        }
        Err(error) => return Err((RestoreErrorReason::Io, error.to_string())),
    };
    if is_reparse(&metadata) {
        return Err((
            RestoreErrorReason::RefusedReparse,
            format!("startup artifact is a reparse point: {}", path.display()),
        ));
    }
    if !metadata.is_file() {
        return Err((
            RestoreErrorReason::Corrupt,
            "startup artifact is not a regular file".into(),
        ));
    }
    let (bytes, sha256) =
        file_digest(path).map_err(|error| (error_reason(&error), error.to_string()))?;
    if bytes != expected_bytes || sha256 != expected_sha256 {
        return Err((
            RestoreErrorReason::IntegrityMismatch,
            format!("startup artifact {} differs from the manifest digest", file),
        ));
    }
    Ok(VerifiedBackupFile {
        file: file.to_string(),
        path: path.to_path_buf(),
        bytes,
        sha256,
    })
}

fn restore_startup_backup(
    batch_dir: &Path,
    backup: &StartupBackupRef,
    platform: &dyn QuarantinePlatform,
) -> Result<(), (RestoreErrorReason, String)> {
    let dir = rel_under(batch_dir, &backup.rel_path, QUARANTINE_STARTUP_DIR)
        .map_err(|error| (error_reason(&error), error.to_string()))?;
    let mut verified: Vec<VerifiedBackupFile> = Vec::new();
    for file in &backup.files {
        verified.push(verify_artifact_file(
            &dir.join(&file.file),
            &file.file,
            file.bytes,
            &file.sha256,
        )?);
    }
    let find = |name: &str| -> Result<VerifiedBackupFile, (RestoreErrorReason, String)> {
        verified
            .iter()
            .find(|file| file.file == name)
            .cloned()
            .ok_or_else(|| {
                (
                    RestoreErrorReason::Corrupt,
                    format!("startup backup is missing {name}"),
                )
            })
    };
    let result: Result<(), PlatformRestoreError> = match backup.source {
        StartupBackupKind::RegistryRun => {
            let file = find("entry.reg")?;
            backup.registry_view.ok_or_else(|| {
                (
                    RestoreErrorReason::Corrupt,
                    "startup registry backup has no view".to_string(),
                )
            })?;
            platform.import_startup_registry(&file, backup)
        }
        StartupBackupKind::StartupFolder => {
            let file = find("item.bin")?;
            let original = backup.original_path.as_deref().ok_or_else(|| {
                (
                    RestoreErrorReason::Corrupt,
                    "startup folder backup has no original path".to_string(),
                )
            })?;
            platform.restore_startup_folder(&file, Path::new(original))
        }
        StartupBackupKind::ScheduledTask => {
            let file = find("task.xml")?;
            platform.restore_startup_task(&file, &backup.location)
        }
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) => Err((error.reason, error.message)),
    }
}

/// Permanently delete every quarantined payload recorded in the manifest using
/// the injected (handle-pinned) remover. The whole manifest and artifact tree
/// are verified first; any tampering, reparse point, digest mismatch or
/// unexpected file refuses the purge before anything is removed. Payload
/// removal failures are reported in [`PurgeReport::errors`]. The manifest and
/// batch directory are left in place for the caller/UI to remove.
pub fn purge_quarantine_batch(
    batch_dir: &Path,
    remover: &dyn FileRemover,
) -> Result<PurgeReport, QuarantineError> {
    let _lease = BatchLock::acquire(batch_dir)?;
    purge_locked(batch_dir, remover, None)
}

/// Production callers remove metadata under the same lease as payloads.
/// Metadata errors are separate so a successful deletion is never hidden.
pub fn purge_with_metadata(
    batch_dir: &Path,
    remover: &dyn FileRemover,
    expected_integrity: &str,
) -> Result<(PurgeReport, bool, Option<String>), QuarantineError> {
    let _lease = BatchLock::acquire(batch_dir)?;
    let report = purge_locked(batch_dir, remover, Some(expected_integrity))?;
    if report.has_failures() {
        return Ok((report, false, None));
    }
    match remove_purged_batch_metadata(batch_dir) {
        Ok(()) => Ok((report, true, None)),
        Err(error) => Ok((report, false, Some(error.to_string()))),
    }
}

fn purge_locked(
    batch_dir: &Path,
    remover: &dyn FileRemover,
    expected: Option<&str>,
) -> Result<PurgeReport, QuarantineError> {
    let manifest = load_manifest(batch_dir)?;
    if expected.is_some_and(|digest| digest != manifest.integrity) {
        return Err(QuarantineError::Manifest(
            "batch changed; review it again before purge".into(),
        ));
    }
    if manifest.pending_move {
        return Err(QuarantineError::Manifest(
            "interrupted move; reopen and review before purge".into(),
        ));
    }
    let mut file_targets: Vec<(PathBuf, bool)> = Vec::new();
    let mut registry_targets: Vec<(PathBuf, bool)> = Vec::new();
    let mut startup_targets: Vec<(PathBuf, bool)> = Vec::new();

    for entry in &manifest.files {
        if entry.disposition != QuarantineDisposition::Quarantined || entry.restored {
            continue;
        }
        let path = rel_under(batch_dir, &entry.quarantine_rel_path, QUARANTINE_FILES_DIR)?;
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                file_targets.push((path, true));
            }
            Err(error) => return Err(QuarantineError::Io(error)),
            Ok(_) => {
                verify_quarantined_entry(batch_dir, entry, true)
                    .map_err(|(_, message)| QuarantineError::Verify(message))?;
                file_targets.push((path, false));
            }
        }
    }

    for backup in &manifest.registry_backups {
        let dir = rel_under(batch_dir, &backup.rel_path, QUARANTINE_REGISTRY_DIR)?;
        match fs::symlink_metadata(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                registry_targets.push((dir, true));
            }
            Err(error) => return Err(QuarantineError::Io(error)),
            Ok(_) => {
                verify_backup_directory(&dir).map_err(QuarantineError::RegistryBackup)?;
                let manifest_sha = sha256_file(&dir.join(BACKUP_MANIFEST_FILE))?;
                if manifest_sha != backup.manifest_sha256 {
                    return Err(QuarantineError::Integrity);
                }
                registry_targets.push((dir, false));
            }
        }
    }

    for backup in &manifest.startup_backups {
        let dir = rel_under(batch_dir, &backup.rel_path, QUARANTINE_STARTUP_DIR)?;
        match fs::symlink_metadata(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                startup_targets.push((dir, true));
            }
            Err(error) => return Err(QuarantineError::Io(error)),
            Ok(_) => {
                reject_reparse_ancestors(&dir)?;
                let mut listed = HashSet::new();
                for file in &backup.files {
                    validate_simple_name(&file.file)
                        .map_err(|error| QuarantineError::Manifest(error.to_string()))?;
                    listed.insert(file.file.to_ascii_lowercase());
                    verify_artifact_file(
                        &dir.join(&file.file),
                        &file.file,
                        file.bytes,
                        &file.sha256,
                    )
                    .map_err(|(_, message)| QuarantineError::Verify(message))?;
                }
                for entry in fs::read_dir(&dir)? {
                    let entry = entry?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let metadata = fs::symlink_metadata(entry.path())?;
                    if is_reparse(&metadata)
                        || !metadata.is_file()
                        || !listed.contains(&name.to_ascii_lowercase())
                    {
                        return Err(QuarantineError::Verify(format!(
                            "unexpected entry in startup backup: {}",
                            entry.path().display()
                        )));
                    }
                }
                startup_targets.push((dir, false));
            }
        }
    }

    let mut report = PurgeReport::default();
    for (path, absent) in file_targets {
        if absent {
            report.already_absent += 1;
            report.files_purged += 1;
            continue;
        }
        match remover.remove(&path, DeleteMode::Permanent) {
            Ok(RemoveOutcome::PermanentlyDeleted) => report.files_purged += 1,
            Ok(RemoveOutcome::Recycled) => report.errors.push(item_error(
                RestoreCategory::File,
                "",
                &path.display().to_string(),
                RestoreErrorReason::Io,
                "permanent purge unexpectedly recycled a payload",
            )),
            Err(error) => report.errors.push(item_error(
                RestoreCategory::File,
                "",
                &path.display().to_string(),
                if error.is_sharing_violation() {
                    RestoreErrorReason::Locked
                } else {
                    RestoreErrorReason::Io
                },
                error.message,
            )),
        }
    }
    for (path, absent) in registry_targets {
        if absent {
            report.already_absent += 1;
            report.registry_purged += 1;
            continue;
        }
        match remover.remove(&path, DeleteMode::Permanent) {
            Ok(RemoveOutcome::PermanentlyDeleted) => report.registry_purged += 1,
            Ok(RemoveOutcome::Recycled) => report.errors.push(item_error(
                RestoreCategory::Registry,
                "",
                &path.display().to_string(),
                RestoreErrorReason::Io,
                "permanent purge unexpectedly recycled a registry backup",
            )),
            Err(error) => report.errors.push(item_error(
                RestoreCategory::Registry,
                "",
                &path.display().to_string(),
                if error.is_sharing_violation() {
                    RestoreErrorReason::Locked
                } else {
                    RestoreErrorReason::Io
                },
                error.message,
            )),
        }
    }
    for (path, absent) in startup_targets {
        if absent {
            report.already_absent += 1;
            report.startup_purged += 1;
            continue;
        }
        match remover.remove(&path, DeleteMode::Permanent) {
            Ok(RemoveOutcome::PermanentlyDeleted) => report.startup_purged += 1,
            Ok(RemoveOutcome::Recycled) => report.errors.push(item_error(
                RestoreCategory::Startup,
                "",
                &path.display().to_string(),
                RestoreErrorReason::Io,
                "permanent purge unexpectedly recycled a startup backup",
            )),
            Err(error) => report.errors.push(item_error(
                RestoreCategory::Startup,
                "",
                &path.display().to_string(),
                if error.is_sharing_violation() {
                    RestoreErrorReason::Locked
                } else {
                    RestoreErrorReason::Io
                },
                error.message,
            )),
        }
    }

    // Remove only now-empty container directories; never the batch directory
    // or its manifest, which the UI owns.
    for dir in [
        batch_dir.join(QUARANTINE_FILES_DIR),
        batch_dir.join(QUARANTINE_REGISTRY_DIR),
        batch_dir.join(QUARANTINE_STARTUP_DIR),
    ] {
        if fs::symlink_metadata(&dir)
            .is_ok_and(|metadata| metadata.is_dir() && !is_reparse(&metadata))
        {
            let _ = fs::remove_dir(&dir);
        }
    }
    Ok(report)
}

/// Remove the manifest and the now-empty batch directory after an error-free
/// [`purge_quarantine_batch`]. Payload directories are removed by the purge
/// itself; a leftover non-empty directory stays in place. Removing the
/// manifest is what makes the batch stop looking active to History/list.
fn remove_purged_batch_metadata(batch_dir: &Path) -> Result<(), QuarantineError> {
    reject_reparse_ancestors(batch_dir)?;
    for item in fs::read_dir(batch_dir)? {
        let item = item?;
        if item.file_name() != QUARANTINE_MANIFEST_FILE {
            return Err(QuarantineError::Manifest(format!(
                "unexpected remaining item: {}",
                item.path().display()
            )));
        }
    }
    let manifest = batch_dir.join(QUARANTINE_MANIFEST_FILE);
    match fs::remove_file(&manifest) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(QuarantineError::Io(error)),
    }
    // Best effort: an empty directory may still be held open by an indexer.
    let _ = fs::remove_dir(batch_dir);
    Ok(())
}
