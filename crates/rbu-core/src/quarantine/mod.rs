//! Unified quarantine batch storage and restore engine.
//!
//! A batch is one directory `%LOCALAPPDATA%\rbu\quarantine\<batch-id>` holding
//! `manifest.json` (schema version 1, strict) plus quarantined file trees and
//! verified registry/startup backup artifacts. Quarantine works unelevated and
//! elevated; it never lives under an admin-only root.
//!
//! Security model, stated honestly: the manifest carries an unkeyed SHA-256
//! integrity digest and each payload carries its own SHA-256 / tree digest.
//! This rejects corruption and naive tampering, but a process running as the
//! same user can rewrite both payload and digests. Same-user tampering cannot
//! be prevented by an unkeyed digest; the Win32 mover still refuses reparse
//! points, unsafe paths and cross-volume copies, and never overwrites a
//! destination.
//!
//! Integration notes for cleanup / CLI / GUI:
//! * Use [`QuarantineStore::create_active_batch`] once per cleanup run, then
//!   [`QuarantineBatch::quarantine_file`], [`QuarantineBatch::record_recycled`],
//!   [`QuarantineBatch::build_registry_backup`] and
//!   [`QuarantineBatch::capture_startup`] as items are processed. Every helper
//!   persists the manifest atomically before returning.
//! * Restore with [`restore_quarantine_batch`] using the platform adapter
//!   ([`QuarantinePlatform`]); purge the reviewed snapshot with [`purge_with_metadata`].
//! * `Win32QuarantineMover` and `Win32QuarantinePlatform` live in `rbu-win32`.

mod batch;
mod fsops;
mod manifest;
mod path;
mod restore;

#[cfg(test)]
mod tests;

pub(crate) use batch::QuarantineAttempt;
pub use batch::{QuarantineBatch, QuarantineStore};
pub use fsops::sha256_file;
pub use manifest::{
    compute_integrity, load_manifest, seal_manifest, validate_batch_id, validate_manifest,
    BackupFileDigest, BatchState, FileIdentity, QuarantineApp, QuarantineDisposition,
    QuarantineEntryKind, QuarantineFileEntry, QuarantineManifest, RegistryBackupRef,
    StartupBackupKind, StartupBackupRef, MAX_MANIFEST_BYTES, QUARANTINE_FILES_DIR,
    QUARANTINE_MANIFEST_FILE, QUARANTINE_MANIFEST_VERSION, QUARANTINE_REGISTRY_DIR,
    QUARANTINE_STARTUP_DIR, QUARANTINE_STARTUP_META_FILE,
};
pub use path::{
    sanitize_item_name, validate_item_id, validate_relative_path, validate_simple_name,
    validate_windows_absolute_path, PathValidationError,
};
pub use restore::{
    purge_quarantine_batch, purge_with_metadata, restore_quarantine_batch, PurgeReport,
    RestoreCategory, RestoreErrorReason, RestoreItemError, RestoreReport,
};

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::junk::{VerifiedBackup, VerifiedBackupFile};
use crate::startup::StartupEntry;

/// Typed move failures shared by the core engine and platform movers.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QuarantineFsError {
    #[error("cross-volume move is not supported: {from} -> {to}")]
    CrossVolume { from: PathBuf, to: PathBuf },
    #[error("destination already exists: {0}")]
    ConflictExists(PathBuf),
    #[error("source does not exist: {0}")]
    SourceMissing(PathBuf),
    #[error("refusing a symlink/junction/reparse point: {0}")]
    RefusedReparse(PathBuf),
    #[error("unsafe path: {0}")]
    UnsafePath(String),
    #[error("path is locked by another process: {0}")]
    Locked(PathBuf),
    #[error("file identity changed during the move: {0}")]
    IdentityChanged(PathBuf),
    #[error("access denied: {0}")]
    AccessDenied(PathBuf),
    #[error("filesystem error: {0}")]
    Other(String),
}

impl QuarantineFsError {
    pub fn reason(&self) -> RestoreErrorReason {
        match self {
            Self::CrossVolume { .. } => RestoreErrorReason::CrossVolume,
            Self::ConflictExists(_) => RestoreErrorReason::ConflictExists,
            Self::SourceMissing(_) => RestoreErrorReason::SourceMissing,
            Self::RefusedReparse(_) => RestoreErrorReason::RefusedReparse,
            Self::UnsafePath(_) => RestoreErrorReason::UnsafePath,
            Self::Locked(_) => RestoreErrorReason::Locked,
            Self::IdentityChanged(_) => RestoreErrorReason::IdentityChanged,
            Self::AccessDenied(_) => RestoreErrorReason::AccessDenied,
            Self::Other(_) => RestoreErrorReason::Io,
        }
    }
}

/// Errors from manifest/batch operations. Batch methods never silently skip a
/// path or a persistence failure.
#[derive(Debug, Error)]
pub enum QuarantineError {
    #[error("unsafe path: {0}")]
    UnsafePath(String),
    #[error("refusing to traverse a reparse point: {0}")]
    RefusedReparse(String),
    #[error(transparent)]
    Move(#[from] QuarantineFsError),
    #[error("manifest error: {0}")]
    Manifest(String),
    #[error("manifest integrity check failed")]
    Integrity,
    #[error("duplicate {kind}: {value}")]
    Duplicate { kind: &'static str, value: String },
    #[error("unsupported manifest version {0}")]
    UnsupportedVersion(u32),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("registry backup failed: {0}")]
    RegistryBackup(String),
    #[error("platform action failed: {0}")]
    Platform(String),
    #[error("post-move verification failed: {0}")]
    Verify(String),
}

/// Result of a rename that already happened. A post-move inspection failure
/// must never be reported as "nothing moved": callers still have to track the
/// payload at its destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveOutcome {
    /// The object is at the destination and its identity was verified when
    /// the platform could provide one.
    Moved { identity: Option<FileIdentity> },
    /// The rename succeeded but the platform could not verify the destination
    /// identity. Callers must track the payload as unverified.
    MovedUnverified { message: String },
}

impl MoveOutcome {
    pub fn identity(self) -> Option<FileIdentity> {
        match self {
            Self::Moved { identity } => identity,
            Self::MovedUnverified { .. } => None,
        }
    }

    pub fn is_unverified(&self) -> bool {
        matches!(self, Self::MovedUnverified { .. })
    }
}

/// A platform move implementation must atomically move *without replacing*
/// anything on the same volume and refuse cross-volume moves. The Win32
/// implementation uses `MoveFileExW(MOVEFILE_WRITE_THROUGH)` only.
pub trait QuarantineMover: Send + Sync {
    /// Move `source` to `destination` without replacement. A successful
    /// rename is always reported as [`MoveOutcome`], even when a later
    /// inspection cannot verify the destination identity. An `Err` means the
    /// rename itself did not happen.
    fn move_no_replace(
        &self,
        source: &Path,
        destination: &Path,
    ) -> Result<MoveOutcome, QuarantineFsError>;

    /// Recreate missing destination parents and move without replacement.
    ///
    /// Platform movers that can create the parent chain while holding pinned
    /// no-follow handles override this so no ancestor can be swapped between
    /// validation, creation and the rename.
    fn move_no_replace_restore(
        &self,
        source: &Path,
        destination: &Path,
    ) -> Result<MoveOutcome, QuarantineFsError> {
        match path::ensure_parent_chain_create(destination) {
            Ok(()) => self.move_no_replace(source, destination),
            Err(QuarantineError::RefusedReparse(path)) => {
                Err(QuarantineFsError::RefusedReparse(PathBuf::from(path)))
            }
            Err(QuarantineError::UnsafePath(message)) => {
                Err(QuarantineFsError::UnsafePath(message))
            }
            Err(QuarantineError::Io(error)) => Err(QuarantineFsError::Other(error.to_string())),
            Err(other) => Err(QuarantineFsError::Other(other.to_string())),
        }
    }
}

/// Structured platform restore failure. `reason` lets the engine surface
/// `ConflictExists` without clobbering anything.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct PlatformRestoreError {
    pub reason: RestoreErrorReason,
    pub message: String,
}

impl PlatformRestoreError {
    pub fn new(reason: RestoreErrorReason, message: impl Into<String>) -> Self {
        Self {
            reason,
            message: message.into(),
        }
    }

    pub fn platform(message: impl Into<String>) -> Self {
        Self::new(RestoreErrorReason::Platform, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(RestoreErrorReason::ConflictExists, message)
    }
}

/// Result of platform-specific startup capture: the files written into the
/// batch `startup/<id>/` directory plus the metadata needed for restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupCapture {
    pub files: Vec<CapturedStartupFile>,
    pub original_path: Option<String>,
    pub registry_view: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedStartupFile {
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
}

/// Platform actions needed by restore, purge-adjacent cleanup and capture.
/// `Win32QuarantinePlatform` implements this on Windows.
pub trait QuarantinePlatform: Send + Sync {
    fn quarantine_store(&self, local: &Path) -> Result<QuarantineStore, String> {
        Ok(QuarantineStore::from_local_appdata(local))
    }

    /// Import one verified startup `.reg` artifact for a 32/64-bit registry view.
    fn import_startup_registry(
        &self,
        file: &VerifiedBackupFile,
        backup: &crate::quarantine::StartupBackupRef,
    ) -> Result<(), PlatformRestoreError>;
    /// Restore a Startup folder item at `original_path` with create-new/no
    /// overwrite and no-follow parents.
    fn restore_startup_folder(
        &self,
        file: &VerifiedBackupFile,
        original_path: &Path,
    ) -> Result<(), PlatformRestoreError>;
    /// Register a captured Scheduled Task XML at its original task path. The
    /// payload is data for Task Scheduler; it is never executed directly.
    fn restore_startup_task(
        &self,
        file: &VerifiedBackupFile,
        location: &str,
    ) -> Result<(), PlatformRestoreError>;
    /// Import a v2 registry backup previously verified with
    /// `verify_backup_directory` (normally via `import_verified_backup`).
    fn import_registry_backup(&self, verified: &VerifiedBackup) -> Result<(), String>;
    /// Capture one startup entry into an existing empty directory under the
    /// batch `startup/` folder. Implementations must not delete the entry.
    fn capture_startup(
        &self,
        entry: &StartupEntry,
        dest_dir: &Path,
    ) -> Result<StartupCapture, String>;
}
