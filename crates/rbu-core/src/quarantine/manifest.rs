//! Strict schema, validation and atomic persistence for quarantine manifests.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::hash::BuildHasher;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::junk::is_lowercase_sha256_hex;
use crate::update::sha256_bytes;

use super::fsops::open_plain_file;
use super::path::{
    ensure_plain_dir, is_reparse, reject_reparse_ancestors, validate_item_id,
    validate_relative_path, validate_simple_name, validate_windows_absolute_path,
};
use super::QuarantineError;

pub const QUARANTINE_MANIFEST_VERSION: u32 = 1;
pub const QUARANTINE_MANIFEST_FILE: &str = "manifest.json";
pub const QUARANTINE_FILES_DIR: &str = "files";
pub const QUARANTINE_REGISTRY_DIR: &str = "registry";
pub const QUARANTINE_STARTUP_DIR: &str = "startup";
pub const QUARANTINE_STARTUP_META_FILE: &str = "entry.txt";

fn is_false(value: &bool) -> bool {
    !*value
}
pub const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuarantineApp {
    pub id: String,
    pub name: String,
}

impl QuarantineApp {
    /// IDs from providers contain a colon. Use a deterministic, path-safe
    /// mapping without conflating punctuation or truncating a Unicode name.
    pub fn from_source(id: &str, name: &str) -> Self {
        Self {
            id: crate::util::stable_path_id("app", &[id]),
            name: name.replace(char::is_control, " "),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineDisposition {
    Quarantined,
    RecycleBin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineEntryKind {
    File,
    Directory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileIdentity {
    pub volume_serial: u32,
    pub file_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuarantineFileEntry {
    pub id: String,
    /// Exact original path string, stored without lossy conversion.
    pub original_path: String,
    /// Batch-relative forward-slash path; empty for a Recycle Bin disposition.
    pub quarantine_rel_path: String,
    pub kind: QuarantineEntryKind,
    pub size_bytes: u64,
    pub disposition: QuarantineDisposition,
    #[serde(default)]
    pub restored: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_identity: Option<FileIdentity>,
    /// Set when the payload moved but post-move identity or digest
    /// verification failed. Restore refuses such entries; purge still removes
    /// them so the user can reclaim the bytes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unverified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryBackupRef {
    pub id: String,
    /// Batch-relative directory holding a v2 BackupManifest and its `.reg` files.
    pub rel_path: String,
    /// SHA-256 of the v2 `manifest.json` bytes recorded at capture time.
    pub manifest_sha256: String,
    #[serde(default)]
    pub restored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupFileDigest {
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupBackupKind {
    RegistryRun,
    StartupFolder,
    ScheduledTask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupBackupRef {
    pub id: String,
    /// Batch-relative directory under `startup/`.
    pub rel_path: String,
    pub source: StartupBackupKind,
    pub location: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_view: Option<u32>,
    pub files: Vec<BackupFileDigest>,
    #[serde(default)]
    pub restored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchState {
    Active,
    PartiallyRestored,
    Restored,
    /// Nothing in RBU to restore. The shell owns all items.
    RecycleBinOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuarantineManifest {
    pub version: u32,
    pub batch_id: String,
    pub created_unix: i64,
    pub apps: Vec<QuarantineApp>,
    pub files: Vec<QuarantineFileEntry>,
    pub registry_backups: Vec<RegistryBackupRef>,
    pub startup_backups: Vec<StartupBackupRef>,
    /// The last file was journaled before its rename. Absent in completed v1 batches.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pending_move: bool,
    pub state: BatchState,
    pub integrity: String,
}

impl QuarantineManifest {
    /// Derive the state for display as well as writes. Older recycle-only
    /// manifests were sealed as Active and must stay byte-for-byte intact on preview.
    pub fn computed_state(&self) -> BatchState {
        let mut pending = false;
        let mut restored = false;
        for done in self
            .files
            .iter()
            .filter(|f| f.disposition == QuarantineDisposition::Quarantined)
            .map(|f| f.restored)
            .chain(self.registry_backups.iter().map(|b| b.restored))
            .chain(self.startup_backups.iter().map(|b| b.restored))
        {
            pending |= !done;
            restored |= done;
        }
        match (pending, restored) {
            (true, true) => BatchState::PartiallyRestored,
            (false, true) => BatchState::Restored,
            (false, false) if !self.files.is_empty() => BatchState::RecycleBinOnly,
            _ => BatchState::Active,
        }
    }
}

fn manifest_error(message: impl Into<String>) -> QuarantineError {
    QuarantineError::Manifest(message.into())
}

fn check_unique(
    seen: &mut HashSet<String>,
    kind: &'static str,
    value: &str,
) -> Result<(), QuarantineError> {
    if !seen.insert(value.to_lowercase()) {
        return Err(QuarantineError::Duplicate {
            kind,
            value: value.to_string(),
        });
    }
    Ok(())
}

fn no_control(value: &str, what: &str) -> Result<(), QuarantineError> {
    if value.chars().any(char::is_control) {
        return Err(manifest_error(format!(
            "{what} contains a control character"
        )));
    }
    Ok(())
}

/// A batch id is `YYYYMMDDTHHMMSSZ-<16 lowercase hex>`: a UTC timestamp plus a
/// random suffix. Anything else (including `..`, slashes and reserved names) is
/// rejected.
pub fn validate_batch_id(id: &str) -> Result<(), QuarantineError> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || id.chars().any(char::is_control)
    {
        return Err(manifest_error("invalid batch id"));
    }
    let bytes = id.as_bytes();
    let valid_format = bytes.len() == 33
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'T'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'Z'
        && bytes[16] == b'-'
        && bytes[17..].iter().all(u8::is_ascii_hexdigit)
        && bytes[17..].iter().all(|byte| !byte.is_ascii_uppercase());
    if !valid_format {
        return Err(manifest_error(
            "batch id must be YYYYMMDDTHHMMSSZ-<16 lowercase hex>",
        ));
    }
    Ok(())
}

fn random_u64() -> u64 {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let state = std::collections::hash_map::RandomState::new();
    state.hash_one((std::process::id(), nanos, sequence))
}

pub(crate) fn generate_batch_id() -> Result<String, QuarantineError> {
    let now = time::OffsetDateTime::now_utc();
    let stamp = format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let id = format!("{stamp}-{:016x}", random_u64());
    validate_batch_id(&id)?;
    Ok(id)
}

/// SHA-256 of the manifest serialization with `integrity` blanked. This is an
/// unkeyed digest: it detects corruption and naive edits, not a same-user
/// attacker who can rewrite both the payload and this field.
pub fn compute_integrity(manifest: &QuarantineManifest) -> Result<String, QuarantineError> {
    let mut copy = manifest.clone();
    copy.integrity.clear();
    let bytes = serde_json::to_vec(&copy).map_err(|error| manifest_error(error.to_string()))?;
    Ok(sha256_bytes(&bytes))
}

/// Fill in the manifest integrity digest.
pub fn seal_manifest(manifest: &mut QuarantineManifest) -> Result<(), QuarantineError> {
    manifest.integrity = compute_integrity(manifest)?;
    Ok(())
}

fn validate_backup_files(files: &[BackupFileDigest]) -> Result<(), QuarantineError> {
    if files.is_empty() {
        return Err(manifest_error("startup backup lists no artifact files"));
    }
    let mut names = HashSet::new();
    for file in files {
        validate_simple_name(&file.file)
            .map_err(|error| manifest_error(format!("invalid artifact name: {error}")))?;
        if !is_lowercase_sha256_hex(&file.sha256) {
            return Err(manifest_error(format!(
                "invalid artifact SHA-256 for {}",
                file.file
            )));
        }
        if !names.insert(file.file.to_lowercase()) {
            return Err(QuarantineError::Duplicate {
                kind: "startup file",
                value: file.file.clone(),
            });
        }
    }
    Ok(())
}

fn validate_manifest_fields(manifest: &QuarantineManifest) -> Result<(), QuarantineError> {
    if manifest.version != QUARANTINE_MANIFEST_VERSION {
        return Err(QuarantineError::UnsupportedVersion(manifest.version));
    }
    validate_batch_id(&manifest.batch_id)?;

    if manifest.pending_move
        && !manifest.files.last().is_some_and(|entry| {
            entry.disposition == QuarantineDisposition::Quarantined
                && !entry.restored
                && !entry.unverified
        })
    {
        return Err(manifest_error("invalid pending file move"));
    }
    let mut ids = HashSet::new();
    let mut original_paths = HashSet::new();
    let mut rel_paths = HashSet::new();

    for app in &manifest.apps {
        validate_item_id(&app.id).map_err(|error| manifest_error(error.to_string()))?;
        no_control(&app.name, "app name")?;
        check_unique(&mut ids, "app id", &app.id)?;
    }

    for entry in &manifest.files {
        validate_item_id(&entry.id).map_err(|error| manifest_error(error.to_string()))?;
        check_unique(&mut ids, "file id", &entry.id)?;
        validate_windows_absolute_path(&entry.original_path)
            .map_err(|error| manifest_error(format!("unsafe original path: {error}")))?;
        if !original_paths.insert(entry.original_path.to_lowercase()) {
            return Err(QuarantineError::Duplicate {
                kind: "original path",
                value: entry.original_path.clone(),
            });
        }
        if let Some(sha256) = &entry.sha256 {
            if !is_lowercase_sha256_hex(sha256) {
                return Err(manifest_error(format!(
                    "invalid file SHA-256 for {}",
                    entry.id
                )));
            }
        }
        if let Some(tree_digest) = &entry.tree_digest {
            if !is_lowercase_sha256_hex(tree_digest) {
                return Err(manifest_error(format!(
                    "invalid tree digest for {}",
                    entry.id
                )));
            }
        }
        match entry.disposition {
            QuarantineDisposition::Quarantined => {
                validate_relative_path(&entry.quarantine_rel_path, QUARANTINE_FILES_DIR)
                    .map_err(|error| manifest_error(error.to_string()))?;
                if !rel_paths.insert(entry.quarantine_rel_path.to_lowercase()) {
                    return Err(QuarantineError::Duplicate {
                        kind: "quarantine rel path",
                        value: entry.quarantine_rel_path.clone(),
                    });
                }
                match entry.kind {
                    QuarantineEntryKind::File if entry.sha256.is_none() && !entry.unverified => {
                        return Err(manifest_error(format!(
                            "quarantined file {} has no SHA-256",
                            entry.id
                        )));
                    }
                    QuarantineEntryKind::Directory
                        if entry.tree_digest.is_none() && !entry.unverified =>
                    {
                        return Err(manifest_error(format!(
                            "quarantined directory {} has no tree digest",
                            entry.id
                        )));
                    }
                    _ => {}
                }
            }
            QuarantineDisposition::RecycleBin => {
                if !entry.quarantine_rel_path.is_empty() {
                    return Err(manifest_error(format!(
                        "recycled entry {} must not have a quarantine path",
                        entry.id
                    )));
                }
            }
        }
    }

    for backup in &manifest.registry_backups {
        validate_item_id(&backup.id).map_err(|error| manifest_error(error.to_string()))?;
        check_unique(&mut ids, "registry backup id", &backup.id)?;
        validate_relative_path(&backup.rel_path, QUARANTINE_REGISTRY_DIR)
            .map_err(|error| manifest_error(error.to_string()))?;
        if backup.rel_path.split('/').count() != 2 {
            return Err(manifest_error(format!(
                "registry backup {} must be a direct child of registry/",
                backup.id
            )));
        }
        if !rel_paths.insert(backup.rel_path.to_lowercase()) {
            return Err(QuarantineError::Duplicate {
                kind: "registry rel path",
                value: backup.rel_path.clone(),
            });
        }
        if !is_lowercase_sha256_hex(&backup.manifest_sha256) {
            return Err(manifest_error(format!(
                "invalid v2 manifest SHA-256 for registry backup {}",
                backup.id
            )));
        }
    }

    for backup in &manifest.startup_backups {
        validate_item_id(&backup.id).map_err(|error| manifest_error(error.to_string()))?;
        check_unique(&mut ids, "startup backup id", &backup.id)?;
        validate_relative_path(&backup.rel_path, QUARANTINE_STARTUP_DIR)
            .map_err(|error| manifest_error(error.to_string()))?;
        if backup.rel_path.split('/').count() != 2 {
            return Err(manifest_error(format!(
                "startup backup {} must be a direct child of startup/",
                backup.id
            )));
        }
        if !rel_paths.insert(backup.rel_path.to_lowercase()) {
            return Err(QuarantineError::Duplicate {
                kind: "startup rel path",
                value: backup.rel_path.clone(),
            });
        }
        if backup.location.is_empty() {
            return Err(manifest_error(format!(
                "startup backup {} has no location",
                backup.id
            )));
        }
        no_control(&backup.location, "startup location")?;
        no_control(&backup.name, "startup name")?;
        validate_backup_files(&backup.files)?;
        let has_file = |name: &str| backup.files.iter().any(|file| file.file == name);
        if !has_file(QUARANTINE_STARTUP_META_FILE) {
            return Err(manifest_error(format!(
                "startup backup {} has no entry.txt",
                backup.id
            )));
        }
        let required = match backup.source {
            StartupBackupKind::RegistryRun => "entry.reg",
            StartupBackupKind::StartupFolder => "item.bin",
            StartupBackupKind::ScheduledTask => "task.xml",
        };
        if !has_file(required) {
            return Err(manifest_error(format!(
                "startup backup {} has no {required}",
                backup.id
            )));
        }
        match backup.source {
            StartupBackupKind::RegistryRun => {
                if !matches!(backup.registry_view, Some(32 | 64)) {
                    return Err(manifest_error(format!(
                        "startup registry backup {} needs a 32/64 view",
                        backup.id
                    )));
                }
                if backup.original_path.is_some() {
                    return Err(manifest_error(format!(
                        "startup registry backup {} must not carry a file path",
                        backup.id
                    )));
                }
            }
            StartupBackupKind::StartupFolder => {
                let original = backup.original_path.as_deref().ok_or_else(|| {
                    manifest_error(format!(
                        "startup folder backup {} has no original path",
                        backup.id
                    ))
                })?;
                validate_windows_absolute_path(original)
                    .map_err(|error| manifest_error(format!("unsafe startup path: {error}")))?;
                if backup.registry_view.is_some() {
                    return Err(manifest_error(format!(
                        "startup folder backup {} must not carry a registry view",
                        backup.id
                    )));
                }
            }
            StartupBackupKind::ScheduledTask => {
                if !backup.location.starts_with('\\') || backup.location.len() < 2 {
                    return Err(manifest_error(format!(
                        "scheduled task backup {} has an invalid task path",
                        backup.id
                    )));
                }
                if backup.original_path.is_some() || backup.registry_view.is_some() {
                    return Err(manifest_error(format!(
                        "scheduled task backup {} carries unexpected metadata",
                        backup.id
                    )));
                }
            }
        }
    }

    if manifest.integrity.len() != 64 || !is_lowercase_sha256_hex(&manifest.integrity) {
        return Err(QuarantineError::Integrity);
    }
    let expected = compute_integrity(manifest)?;
    if expected != manifest.integrity {
        return Err(QuarantineError::Integrity);
    }
    Ok(())
}

/// Validate version, batch id (optionally against the containing directory),
/// every path, id uniqueness, paths confined under their prefixes, per-item
/// digests, and the manifest integrity digest.
pub fn validate_manifest(
    manifest: &QuarantineManifest,
    expected_batch_id: Option<&str>,
) -> Result<(), QuarantineError> {
    validate_manifest_fields(manifest)?;
    if let Some(expected) = expected_batch_id {
        if !manifest.batch_id.eq_ignore_ascii_case(expected) {
            return Err(manifest_error(
                "manifest batch_id does not match the batch directory",
            ));
        }
    }
    Ok(())
}

/// Read and strictly validate `<batch_dir>/manifest.json`.
pub fn load_manifest(batch_dir: &Path) -> Result<QuarantineManifest, QuarantineError> {
    reject_reparse_ancestors(batch_dir)?;
    let expected_batch_id = batch_dir
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| manifest_error("batch directory has no valid name"))?
        .to_string();
    let path = batch_dir.join(QUARANTINE_MANIFEST_FILE);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(manifest_error("manifest.json is missing"))
        }
        Err(error) => return Err(QuarantineError::Io(error)),
    };
    if is_reparse(&metadata) {
        return Err(QuarantineError::RefusedReparse(path.display().to_string()));
    }
    if !metadata.is_file() {
        return Err(manifest_error("manifest.json is not a plain file"));
    }
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err(manifest_error("manifest.json is too large"));
    }
    let mut file = open_plain_file(&path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(manifest_error("manifest.json is too large"));
    }
    let manifest: QuarantineManifest = serde_json::from_slice(&bytes)
        .map_err(|error| manifest_error(format!("invalid manifest.json: {error}")))?;
    validate_manifest(&manifest, Some(&expected_batch_id))?;
    Ok(manifest)
}

/// Atomically replace `manifest.json`: seal first, write a unique exclusive
/// temp file, `sync_all`, then rename. A failed write removes only its temp.
pub(crate) fn write_manifest_atomic(
    batch_dir: &Path,
    manifest: &QuarantineManifest,
) -> Result<(), QuarantineError> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    ensure_plain_dir(batch_dir)?;
    let mut sealed = manifest.clone();
    seal_manifest(&mut sealed)?;
    let bytes =
        serde_json::to_vec_pretty(&sealed).map_err(|error| manifest_error(error.to_string()))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(manifest_error("manifest.json is too large"));
    }
    let path = batch_dir.join(QUARANTINE_MANIFEST_FILE);
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if is_reparse(&metadata) {
            return Err(QuarantineError::RefusedReparse(path.display().to_string()));
        }
        if !metadata.is_file() {
            return Err(manifest_error("manifest.json is not a plain file"));
        }
    }
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temp = batch_dir.join(format!(
        ".{QUARANTINE_MANIFEST_FILE}.{}.{}.tmp",
        std::process::id(),
        sequence
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| -> Result<(), QuarantineError> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &path)?;
        let metadata = fs::symlink_metadata(&path)?;
        if is_reparse(&metadata) || !metadata.is_file() {
            return Err(QuarantineError::RefusedReparse(path.display().to_string()));
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}
