//! Persistent log of completed removals, stored beside `gui-state.json`.
//!
//! The log is intentionally small and self-contained: one JSON file with at most
//! [`HISTORY_LIMIT`] entries, written atomically so a crash mid-save leaves the
//! previous history intact. A missing or malformed file is never fatal — the log
//! starts empty and the caller surfaces a warning.

use crate::i18n::{self, TextKey, UiLanguage};

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use rbu_core::ports::ElevationService;
use rbu_win32::plain_file::read_plain_user_file;

/// Newest entries kept on disk; older removals are pruned first-in first-out.
pub const HISTORY_LIMIT: usize = 500;
pub const HISTORY_VERSION: u32 = 1;
pub const HISTORY_FILE: &str = rbu_core::footprint::UNINSTALL_HISTORY_FILE;
/// `.reg` files one backup folder may contribute to the restore action.
///
/// A run writes one file per registry key; the cap keeps a hand-edited folder
/// from turning one confirmation into an unbounded import.
pub const BACKUP_FILE_LIMIT: usize = rbu_core::junk::MAX_BACKUP_FILES;

/// How a recorded removal ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalOutcome {
    #[default]
    Uninstalled,
    /// A dead uninstall registry key was deleted; no app bytes were reclaimed.
    DeadEntryRemoved,
    BackupCreated,
    /// The app uninstalled, but at least one of its leftover candidates failed.
    PartialCleanup,
    /// Locked leftovers are queued for deletion at the next reboot, so no
    /// reboot happened yet and their bytes are not reclaimed.
    RebootScheduled,
    /// The uninstaller exited without error, but RBU could not confirm the
    /// application disappeared from the installed list.
    Unconfirmed,
    Failed,
}

impl RemovalOutcome {
    pub fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::Uninstalled => i18n::t(lang, TextKey::HistoryStateUninstalled),
            Self::BackupCreated => i18n::t(lang, TextKey::HistoryStateBackupSaved),
            Self::DeadEntryRemoved => i18n::t(lang, TextKey::HistoryStateDeadEntryRemoved),
            Self::PartialCleanup => i18n::t(lang, TextKey::HistoryStatePartialCleanup),
            Self::RebootScheduled => i18n::t(lang, TextKey::HistoryStateRebootScheduled),
            Self::Unconfirmed => i18n::t(lang, TextKey::CommonRemovalUnconfirmed),
            Self::Failed => i18n::t(lang, TextKey::CommonFailed),
        }
    }

    /// Only exceptions earn a toned badge; normal removals stay quiet text.
    pub fn is_exception(self) -> bool {
        matches!(
            self,
            Self::PartialCleanup | Self::RebootScheduled | Self::Unconfirmed | Self::Failed
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRecord {
    pub stage: String,
    pub directory: PathBuf,
    pub owners: Vec<String>,
}

pub fn operation_id() -> u64 {
    use std::hash::BuildHasher;
    std::collections::hash_map::RandomState::new()
        .hash_one(std::process::id())
        .max(1)
}

/// One completed removal. `timestamp` is UTC Unix seconds; the UI renders it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UninstallHistoryEntry {
    pub operation_id: u64,
    pub app_id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub backups: Vec<BackupRecord>,
    pub timestamp: u64,
    pub display_name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub source: String,
    /// Estimated app size plus bytes of leftovers that were actually deleted.
    pub reclaimed_bytes: u64,
    pub outcome: RemovalOutcome,
    /// Folder holding the `.reg` backups written for this app's registry
    /// leftovers, when the run created any.
    ///
    /// Optional and skipped when empty, so a history file written before this
    /// field existed still parses and an untouched entry does not grow a null.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_dir: Option<PathBuf>,
    /// Quarantine batch directory holding this run's moved leftovers, when the
    /// run quarantined instead of recycling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantine_dir: Option<PathBuf>,
}

impl UninstallHistoryEntry {
    /// Case-insensitive match over the fields the history table shows.
    pub fn matches(&self, query: &str, lang: UiLanguage) -> bool {
        self.matches_lower(&query.trim().to_lowercase(), lang)
    }

    /// Same as [`Self::matches`] for a query the caller already lowered.
    ///
    /// The modal filters on every painted frame, so the query must be lowered
    /// once per frame instead of once per entry.
    pub fn matches_lower(&self, query_lower: &str, lang: UiLanguage) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        let timestamp = format_timestamp(self.timestamp);
        self.matches_lower_with_timestamp(query_lower, &timestamp, lang)
    }

    /// Same as [`Self::matches_lower`], with the UTC timestamp the caller has
    /// already formatted (the history view caches one per entry).
    fn matches_lower_with_timestamp(
        &self,
        query_lower: &str,
        timestamp: &str,
        lang: UiLanguage,
    ) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        let haystacks = [
            self.display_name.as_str(),
            self.publisher.as_deref().unwrap_or_default(),
            self.version.as_deref().unwrap_or_default(),
            self.source.as_str(),
            self.outcome.label(lang),
            timestamp,
        ];
        haystacks
            .iter()
            .any(|value| value.to_lowercase().contains(query_lower))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
struct HistoryFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    entries: Vec<UninstallHistoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLoad {
    pub entries: Vec<UninstallHistoryEntry>,
    pub warning: Option<String>,
    /// True only for malformed history JSON that explicit recovery may
    /// preserve and replace. Newer schemas and unreadable files must not reset.
    pub recoverable: bool,
}

/// `%APPDATA%\rbu\uninstall-history.json`, beside `gui-state.json`.
pub fn history_path() -> PathBuf {
    rbu_core::footprint::uninstall_history_path()
}

/// One cached backup folder: canonical files plus its manifest trust state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupFolder {
    pub scope: String,
    pub others: Vec<BackupFolder>,
    pub directory: PathBuf,
    pub files: Vec<PathBuf>,
    pub health: rbu_core::junk::BackupHealth,
}

/// Inspect a backup folder without touching the UI thread. Returns `None` for
/// a missing, malformed, reparse-point or empty folder so it offers no action.
pub fn inspect_backup_folder(directory: &Path, lang: UiLanguage) -> Option<BackupFolder> {
    use rbu_core::junk::{inspect_backup_contents, legacy_backup_files, BackupHealth};
    match inspect_backup_contents(directory) {
        Ok(Some(verified)) => (!verified.files.is_empty()).then(|| BackupFolder {
            scope: String::new(),
            others: vec![],
            directory: verified.directory,
            files: verified.files.into_iter().map(|file| file.path).collect(),
            health: BackupHealth::Verified,
        }),
        Ok(None) => {
            let (root, files) = legacy_backup_files(directory).ok()?;
            Some(BackupFolder {
                scope: String::new(),
                others: vec![],
                directory: root,
                files,
                health: BackupHealth::LegacyUnverified,
            })
        }
        Err(message) if message.contains(i18n::t(lang, TextKey::HistoryStateFilesSkipped)) => {
            Some(BackupFolder {
                directory: directory.to_owned(),
                files: vec![],
                scope: String::new(),
                others: vec![],
                health: BackupHealth::Invalid(message),
            })
        }
        Err(_) => None,
    }
}

/// Worker-inspected summary of one quarantine batch referenced by history.
///
/// Built off the UI thread from the validated manifest, so painting never
/// touches the batch directory or parses its JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarantineBatch {
    pub integrity: String,
    pub directory: PathBuf,
    pub state: rbu_core::quarantine::BatchState,
    /// Quarantined files/folders still owned by the batch.
    pub files: usize,
    pub folders: usize,
    /// Items disposed to the Recycle Bin, which this batch cannot restore.
    pub recycle_bin: usize,
    pub registry: usize,
    pub startup: usize,
    /// Bytes held in quarantine (quarantined items only, not Recycle Bin ones).
    pub bytes: u64,
    /// Quarantined items not yet marked restored, across every category.
    pub pending: usize,
    /// Pre-formatted count line for the strip, so painting does no pluralizing.
    pub summary: String,
}

impl QuarantineBatch {
    /// A batch can be restored while it is not fully restored and work remains.
    pub fn can_restore(&self) -> bool {
        self.state != rbu_core::quarantine::BatchState::Restored && self.pending > 0
    }

    pub fn state_label(&self, lang: UiLanguage) -> &'static str {
        match self.state {
            rbu_core::quarantine::BatchState::RecycleBinOnly => {
                i18n::t(lang, TextKey::ToolsMovedToTheRecycleBin)
            }
            rbu_core::quarantine::BatchState::Active => i18n::t(lang, TextKey::HistoryStateActive),
            rbu_core::quarantine::BatchState::PartiallyRestored => {
                i18n::t(lang, TextKey::HistoryStatePartiallyRestored)
            }
            rbu_core::quarantine::BatchState::Restored => {
                i18n::t(lang, TextKey::HistoryStateRestored)
            }
        }
    }
}

fn counted(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

/// Why a quarantine pointer recorded in History has no usable batch summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuarantineUnavailable {
    /// The recorded batch folder no longer exists.
    Missing,
    /// The folder or manifest cannot be read by this session, for example an
    /// administrator-only machine recovery batch viewed unelevated.
    Inaccessible,
    /// The folder exists and is readable, but its manifest is absent, edited,
    /// or otherwise invalid.
    Invalid,
}

/// Worker-validated quarantine states for the History modal, keyed by row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuarantineCache {
    pub batches: BTreeMap<usize, QuarantineBatch>,
    pub unavailable: BTreeMap<usize, QuarantineUnavailable>,
}

fn unavailable_reason(error: &rbu_core::quarantine::QuarantineError) -> QuarantineUnavailable {
    match error {
        rbu_core::quarantine::QuarantineError::Io(error)
            if error.kind() == io::ErrorKind::PermissionDenied =>
        {
            QuarantineUnavailable::Inaccessible
        }
        _ => QuarantineUnavailable::Invalid,
    }
}

/// Validate and summarize one batch, distinguishing a missing folder from an
/// inaccessible or invalid one.
pub fn inspect_quarantine_batch_status(
    directory: &Path,
    lang: UiLanguage,
) -> Result<QuarantineBatch, QuarantineUnavailable> {
    use rbu_core::quarantine::{load_manifest, QuarantineDisposition, QuarantineEntryKind};
    match fs::metadata(directory) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(QuarantineUnavailable::Invalid),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(QuarantineUnavailable::Missing)
        }
        Err(_) => return Err(QuarantineUnavailable::Inaccessible),
    }
    let manifest = load_manifest(directory).map_err(|error| unavailable_reason(&error))?;
    let mut files = 0usize;
    let mut folders = 0usize;
    let mut recycle_bin = 0usize;
    let mut bytes = 0u64;
    let mut pending = 0usize;
    for entry in &manifest.files {
        if entry.disposition == QuarantineDisposition::RecycleBin {
            recycle_bin += 1;
            continue;
        }
        bytes = bytes.saturating_add(entry.size_bytes);
        match entry.kind {
            QuarantineEntryKind::File => files += 1,
            QuarantineEntryKind::Directory => folders += 1,
        }
        if !entry.restored {
            pending += 1;
        }
    }
    let registry = manifest.registry_backups.len();
    let startup = manifest.startup_backups.len();
    pending += manifest
        .registry_backups
        .iter()
        .filter(|backup| !backup.restored)
        .count();
    pending += manifest
        .startup_backups
        .iter()
        .filter(|backup| !backup.restored)
        .count();

    let mut parts = Vec::new();
    if files > 0 {
        let noun = i18n::noun(lang, files, i18n::NounKind::File);
        parts.push(counted(files, noun, noun));
    }
    if folders > 0 {
        let noun = i18n::noun(lang, folders, i18n::NounKind::Folder);
        parts.push(counted(folders, noun, noun));
    }
    if registry > 0 {
        parts.push(counted(
            registry,
            i18n::t(lang, TextKey::HistoryStateRegistryBackup),
            i18n::t(lang, TextKey::HistoryStateRegistryBackups),
        ));
    }
    if startup > 0 {
        parts.push(counted(
            startup,
            i18n::t(lang, TextKey::HistoryStateStartupItem),
            i18n::t(lang, TextKey::HistoryStateStartupItems),
        ));
    }
    if parts.is_empty() {
        parts.push(i18n::t(lang, TextKey::HistoryStateNoRestorableItems).to_owned());
    } else {
        parts.push(crate::state::view_model::format_size(Some(bytes)));
    }
    Ok(QuarantineBatch {
        state: manifest.computed_state(),
        integrity: manifest.integrity,
        directory: directory.to_path_buf(),
        files,
        folders,
        recycle_bin,
        registry,
        startup,
        bytes,
        pending,
        summary: parts.join(" · "),
    })
}

/// Validate and summarize one batch. Returns `None` when the manifest is
/// missing, tampered with, or not a valid version-1 batch, so the caller offers
/// no restore action for it.
pub fn inspect_quarantine_batch(directory: &Path, lang: UiLanguage) -> Option<QuarantineBatch> {
    inspect_quarantine_batch_status(directory, lang).ok()
}

/// Quarantine summaries and unavailable reasons for the History modal, keyed
/// by history index. Runs on the worker thread beside
/// [`inspect_backup_folder`].
pub fn quarantine_cache(entries: &[UninstallHistoryEntry], lang: UiLanguage) -> QuarantineCache {
    let mut cache = QuarantineCache::default();
    let mut seen: BTreeMap<&Path, Result<QuarantineBatch, QuarantineUnavailable>> = BTreeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        let Some(directory) = entry.quarantine_dir.as_deref() else {
            continue;
        };
        let status = seen
            .entry(directory)
            .or_insert_with(|| inspect_quarantine_batch_status(directory, lang));
        match status {
            Ok(batch) => {
                cache.batches.insert(index, batch.clone());
            }
            Err(reason) => {
                cache.unavailable.insert(index, *reason);
            }
        }
    }
    cache
}

/// `.reg` files under `directory`, sorted by file name and capped at
/// [`BACKUP_FILE_LIMIT`].
///
/// The worker enumerates this once per backup folder per history snapshot,
/// then the modal reuses the list: a paint pass must never walk the filesystem. A missing or
/// unreadable folder reports no files instead of an error, because "the run
/// left nothing to restore" and "the folder was deleted" are the same state to
/// the user: the restore action is unavailable.
pub fn backup_reg_files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("reg"))
        })
        .collect();
    files.sort();
    if files.len() > BACKUP_FILE_LIMIT {
        return Vec::new();
    }
    files
}

/// Seconds since the Unix epoch, or `0` for a clock before 1970.
pub fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Clean UTC rendering for a stored timestamp: `2023-11-14 22:13`.
pub fn format_timestamp(seconds: u64) -> String {
    let Ok(seconds) = i64::try_from(seconds) else {
        return "—".to_owned();
    };
    match time::OffsetDateTime::from_unix_timestamp(seconds) {
        Ok(stamp) => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            stamp.year(),
            u8::from(stamp.month()),
            stamp.day(),
            stamp.hour(),
            stamp.minute()
        ),
        Err(_) => "—".to_owned(),
    }
}

pub fn load_history(path: &Path, lang: UiLanguage) -> HistoryLoad {
    load_history_with_elevation(path, &rbu_win32::Win32Elevation::new(), lang)
}

pub fn load_history_with_elevation(
    path: &Path,
    _elevation: &dyn ElevationService,
    lang: UiLanguage,
) -> HistoryLoad {
    let text = match read_plain_user_file(path, 8 * 1024 * 1024)
        .and_then(|bytes| String::from_utf8(bytes).map_err(io::Error::other))
    {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return HistoryLoad {
                entries: Vec::new(),
                warning: None,
                recoverable: false,
            };
        }
        Err(error) => {
            return HistoryLoad {
                entries: Vec::new(),
                warning: Some(i18n::error(
                    lang,
                    TextKey::HistoryStateCouldNotReadUninstallHistory,
                    &error.to_string(),
                )),
                recoverable: false,
            };
        }
    };
    match serde_json::from_str::<HistoryFile>(&text) {
        Ok(mut file) => {
            let newer = file.version > HISTORY_VERSION;
            let warning = newer.then(|| {
                i18n::fill(
                    lang,
                    TextKey::HistoryStateUninstallHistoryVersionIsNewerThanSupported,
                    &[
                        ("0", &file.version.to_string()),
                        ("1", &HISTORY_VERSION.to_string()),
                    ],
                )
            });
            if newer {
                file.entries.clear();
            }
            file.entries.truncate(HISTORY_LIMIT);
            HistoryLoad {
                entries: file.entries,
                warning,
                recoverable: false,
            }
        }
        Err(error) => HistoryLoad {
            entries: Vec::new(),
            warning: Some(i18n::error(
                lang,
                TextKey::HistoryStateCouldNotParseUninstallHistory,
                &error.to_string(),
            )),
            recoverable: true,
        },
    }
}

/// Writes the log through a same-directory temporary file, syncs it, then
/// replaces the previous file. An interrupted save cannot truncate the log.
pub fn save_history(path: &Path, entries: &[UninstallHistoryEntry]) -> Result<(), String> {
    save_history_with_elevation(path, entries, &rbu_win32::Win32Elevation::new())
}

pub fn save_history_with_elevation(
    path: &Path,
    entries: &[UninstallHistoryEntry],
    _elevation: &dyn ElevationService,
) -> Result<(), String> {
    let lock = rbu_win32::plain_file::StateLock::acquire(path).map_err(|e| e.to_string())?;
    write_history(&lock, entries)
}

fn write_history(
    lock: &rbu_win32::plain_file::StateLock<'_>,
    entries: &[UninstallHistoryEntry],
) -> Result<(), String> {
    let file = HistoryFile {
        version: HISTORY_VERSION,
        entries: entries.iter().take(HISTORY_LIMIT).cloned().collect(),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
    lock.replace(&json).map_err(|e| e.to_string())
}

/// Loaded history plus the file it belongs to.
pub struct UninstallHistory {
    path: PathBuf,
    entries: Vec<UninstallHistoryEntry>,
    warning: Option<String>,
    recoverable: bool,
    elevation: Arc<dyn ElevationService>,
    /// Bumped whenever `entries` changes, so derived views can cache.
    generation: u64,
}

/// Canonical, case-folded key for `path`, resolving its longest existing
/// ancestor so a directory already deleted by a purge still matches the long
/// (or 8.3 short) spelling captured before deletion.
pub(crate) fn canonical_path_key(path: &Path) -> String {
    let mut missing = Vec::new();
    let mut current = path;
    while let Some(parent) = current.parent() {
        if let Ok(resolved) = fs::canonicalize(current) {
            let mut resolved = resolved;
            for part in missing.iter().rev() {
                resolved.push(part);
            }
            return rbu_core::util::normalize_path_key(&resolved);
        }
        let Some(name) = current.file_name() else {
            break;
        };
        missing.push(name.to_os_string());
        current = parent;
    }
    rbu_core::util::normalize_path_key(path)
}

impl UninstallHistory {
    pub fn load(path: PathBuf) -> Self {
        Self::load_with_elevation(path, Arc::new(rbu_win32::Win32Elevation::new()))
    }

    pub fn load_with_elevation(path: PathBuf, elevation: Arc<dyn ElevationService>) -> Self {
        Self::from_loaded_with_elevation(
            path.clone(),
            load_history_with_elevation(&path, elevation.as_ref(), UiLanguage::En),
            elevation,
        )
    }

    /// Builds from a load the worker already performed off the UI thread.
    pub fn from_loaded(path: PathBuf, loaded: HistoryLoad) -> Self {
        Self::from_loaded_with_elevation(path, loaded, Arc::new(rbu_win32::Win32Elevation::new()))
    }

    pub fn from_loaded_with_elevation(
        path: PathBuf,
        loaded: HistoryLoad,
        elevation: Arc<dyn ElevationService>,
    ) -> Self {
        Self {
            path,
            entries: loaded.entries,
            warning: loaded.warning,
            recoverable: loaded.recoverable,
            elevation,
            generation: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn load_for_test(path: PathBuf) -> Self {
        Self::load_with_elevation(path, Arc::new(crate::test_support::FakeElevation(false)))
    }

    /// Changes every time [`Self::entries`] can return different data.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Setup warning (unreadable, malformed, or newer-than-supported file).
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// Whether explicit recovery may preserve and replace the malformed file.
    pub fn recoverable(&self) -> bool {
        self.recoverable
    }

    pub fn entries(&self) -> &[UninstallHistoryEntry] {
        &self.entries
    }

    /// Explicit recovery path for a corrupt history JSON file: preserves the
    /// original bytes into a `.corrupt.<ts>.bak` file, resets the history file
    /// to an empty v1 log, and clears the load warning. Refuses to overwrite
    /// newer schema versions or temporarily inaccessible files.
    pub fn recover_corrupt(&mut self) -> Result<PathBuf, String> {
        let lock =
            rbu_win32::plain_file::StateLock::acquire(&self.path).map_err(|e| e.to_string())?;
        let raw = read_plain_user_file(&self.path, 8 * 1024 * 1024).map_err(|error| {
            format!("Cannot recover history because the existing file is unavailable: {error}")
        })?;
        if let Ok(text) = std::str::from_utf8(&raw) {
            if let Ok(existing) = serde_json::from_str::<HistoryFile>(text) {
                if existing.version > HISTORY_VERSION {
                    return Err(i18n::fill(
                        UiLanguage::En,
                        TextKey::HistoryStateUninstallHistoryVersionIsNewerThanSupported,
                        &[
                            ("0", &existing.version.to_string()),
                            ("1", &HISTORY_VERSION.to_string()),
                        ],
                    ));
                }
                return Err("Uninstall history file is valid; recovery is not needed.".into());
            }
        }
        let backup = crate::state::settings::write_corrupt_backup(&self.path, &raw)?;
        write_history(&lock, &[])?;
        self.entries.clear();
        self.warning = None;
        self.recoverable = false;
        self.generation = self.generation.wrapping_add(1);
        Ok(backup)
    }

    /// Read under the writer lock so a stale window cannot drop another run.
    fn latest(&self) -> Result<Vec<UninstallHistoryEntry>, String> {
        let latest = load_history(&self.path, UiLanguage::En);
        if let Some(message) = latest.warning {
            return Err(message);
        }
        Ok(if !self.path.try_exists().map_err(|e| e.to_string())? {
            self.entries.clone()
        } else {
            latest.entries
        })
    }

    pub fn record(&mut self, batch: Vec<UninstallHistoryEntry>) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        let lock =
            rbu_win32::plain_file::StateLock::acquire(&self.path).map_err(|e| e.to_string())?;
        let mut entries = self.latest()?;
        for mut entry in batch {
            if entry.operation_id != 0 && !entry.app_id.is_empty() {
                if let Some(index) = entries.iter().position(|old| {
                    old.operation_id == entry.operation_id && old.app_id == entry.app_id
                }) {
                    let old = entries.remove(index);
                    for backup in old.backups {
                        if !entry.backups.contains(&backup) {
                            entry.backups.push(backup);
                        }
                    }
                    entry.backup_dir = entry.backup_dir.or(old.backup_dir);
                    entry.quarantine_dir = entry.quarantine_dir.or(old.quarantine_dir);
                }
            }
            entries.insert(0, entry);
            entries.truncate(HISTORY_LIMIT);
        }
        write_history(&lock, &entries)?;
        self.entries = entries;
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    /// Promotes entries recorded for one wizard run to `RebootScheduled`.
    ///
    pub fn mark_reboot_scheduled(
        &mut self,
        operation_id: u64,
        app_ids: &[String],
    ) -> Result<usize, String> {
        let lock =
            rbu_win32::plain_file::StateLock::acquire(&self.path).map_err(|e| e.to_string())?;
        let mut entries = self.latest()?;
        let mut changed = 0;
        for entry in &mut entries {
            if operation_id != 0
                && entry.operation_id == operation_id
                && app_ids.contains(&entry.app_id)
                && entry.outcome != RemovalOutcome::RebootScheduled
            {
                entry.outcome = RemovalOutcome::RebootScheduled;
                changed += 1;
            }
        }
        if changed == 0 {
            return Ok(0);
        }
        write_history(&lock, &entries)?;
        self.entries = entries;
        self.generation = self.generation.wrapping_add(1);
        Ok(changed)
    }

    pub fn clear(&mut self) -> Result<(), String> {
        save_history_with_elevation(&self.path, &[], self.elevation.as_ref())?;
        self.entries.clear();
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    /// Clears `quarantine_dir` from every entry pointing at a purged batch and
    /// persists the log. Returns how many entries changed; a failed save leaves
    /// the in-memory entries untouched.
    pub fn clear_quarantine_dir(&mut self, directory: &Path) -> Result<usize, String> {
        let target = canonical_path_key(directory);
        let mut entries = self.entries.clone();
        let lock =
            rbu_win32::plain_file::StateLock::acquire(&self.path).map_err(|e| e.to_string())?;
        // Unsaved in-memory histories have no disk snapshot. Otherwise use
        // the latest locked version, including changes by another instance.
        if self.path.try_exists().map_err(|e| e.to_string())? {
            entries = self.latest()?;
        }
        let mut changed = 0;
        for entry in &mut entries {
            if entry
                .quarantine_dir
                .as_deref()
                .is_some_and(|dir| canonical_path_key(dir) == target)
            {
                entry.quarantine_dir = None;
                // A nested registry backup lived inside the batch and went with
                // it; an external legacy backup keeps its pointer.
                if entry.backup_dir.as_deref().is_some_and(|backup| {
                    rbu_core::util::path_is_within(&canonical_path_key(backup), &target)
                }) {
                    entry.backup_dir = None;
                }
                changed += 1;
            }
        }
        if changed == 0 {
            return Ok(0);
        }
        write_history(&lock, &entries)?;
        self.entries = entries;
        self.generation = self.generation.wrapping_add(1);
        Ok(changed)
    }

    pub fn total_reclaimed(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| entry.reclaimed_bytes)
            .fold(0, u64::saturating_add)
    }

    pub fn total_removals(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HistoryViewKey {
    generation: u64,
    query: String,
}

/// Memoized History rows and their pre-formatted UTC timestamps.
///
/// Mirrors [`crate::state::startup::StartupView`]: filtering and timestamp
/// formatting run only when the history generation or the query changes, so a
/// repaint is a slice read rather than an O(entries) scan with allocations.
#[derive(Debug, Default)]
pub struct HistoryView {
    indices: Vec<usize>,
    timestamps: Vec<String>,
    timestamp_generation: Option<u64>,
    key: Option<HistoryViewKey>,
}

impl HistoryView {
    pub fn indices(&self) -> &[usize] {
        &self.indices
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// UTC label for the entry at `index` (not the row position).
    pub fn timestamp(&self, index: usize) -> &str {
        self.timestamps.get(index).map_or("—", String::as_str)
    }

    /// Returns `true` when the cached rows were rebuilt.
    pub fn sync(&mut self, history: &UninstallHistory, query: &str, lang: UiLanguage) -> bool {
        let generation = history.generation();
        if self.timestamp_generation != Some(generation) {
            self.timestamps = history
                .entries()
                .iter()
                .map(|entry| format_timestamp(entry.timestamp))
                .collect();
            self.timestamp_generation = Some(generation);
        }

        let key = HistoryViewKey {
            generation,
            query: query.to_owned(),
        };
        if self.key.as_ref() == Some(&key) {
            return false;
        }

        let query_lower = query.trim().to_lowercase();
        self.indices.clear();
        self.indices.extend(
            history
                .entries()
                .iter()
                .enumerate()
                .filter(|(index, entry)| {
                    entry.matches_lower_with_timestamp(&query_lower, &self.timestamps[*index], lang)
                })
                .map(|(index, _)| index),
        );
        self.key = Some(key);
        true
    }
}

#[cfg(test)]
pub(crate) mod test_fixture {
    //! Hermetic version-1 batch manifests for History/Settings tests. No batch
    //! payload files are written: `load_manifest` validates metadata only.
    use super::*;
    use rbu_core::quarantine::{
        seal_manifest, BackupFileDigest, BatchState, QuarantineApp, QuarantineDisposition,
        QuarantineEntryKind, QuarantineFileEntry, QuarantineManifest, RegistryBackupRef,
        StartupBackupKind, StartupBackupRef, QUARANTINE_MANIFEST_FILE,
    };

    pub(crate) const BATCH_ID: &str = "20261230T155021Z-0123456789abcdef";
    const HEX_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HEX_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn file_entry(
        id: &str,
        original_path: &str,
        rel: &str,
        size_bytes: u64,
        kind: QuarantineEntryKind,
        disposition: QuarantineDisposition,
        restored: bool,
    ) -> QuarantineFileEntry {
        let quarantined = disposition == QuarantineDisposition::Quarantined;
        QuarantineFileEntry {
            id: id.to_owned(),
            original_path: original_path.to_owned(),
            quarantine_rel_path: rel.to_owned(),
            kind,
            size_bytes,
            disposition,
            restored,
            sha256: (quarantined && kind == QuarantineEntryKind::File).then(|| HEX_A.to_owned()),
            tree_digest: (quarantined && kind == QuarantineEntryKind::Directory)
                .then(|| HEX_B.to_owned()),
            source_identity: None,
            unverified: false,
        }
    }

    /// Writes a valid batch under `root` and returns its directory: two
    /// quarantined files (4 KiB + 2 KiB), one quarantined folder (8 KiB), one
    /// Recycle Bin file (1000 B), one registry backup and one startup item.
    pub(crate) fn write_batch(root: &Path, state: BatchState) -> PathBuf {
        use BatchState::{PartiallyRestored, Restored};
        let directory = root.join(BATCH_ID);
        std::fs::create_dir_all(&directory).unwrap();
        let manifest = QuarantineManifest {
            pending_move: false,
version: 1,
            batch_id: BATCH_ID.to_owned(),
            created_unix: 1_700_000_000,
            apps: vec![QuarantineApp {
                id: "ghost-app".to_owned(),
                name: "Ghost App".to_owned(),
            }],
            files: vec![
                file_entry(
                    "file-0001",
                    r"C:\Program Files\Ghost\ghost.exe",
                    "files/file-0001-ghost.exe",
                    4096,
                    QuarantineEntryKind::File,
                    QuarantineDisposition::Quarantined,
                    matches!(state, PartiallyRestored | Restored),
                ),
                file_entry(
                    "file-0002",
                    r"C:\Program Files\Ghost\data.bin",
                    "files/file-0002-data.bin",
                    2048,
                    QuarantineEntryKind::File,
                    QuarantineDisposition::Quarantined,
                    state == Restored,
                ),
                file_entry(
                    "dir-0001",
                    r"C:\ProgramData\Ghost",
                    "files/dir-0001-ghost-data",
                    8192,
                    QuarantineEntryKind::Directory,
                    QuarantineDisposition::Quarantined,
                    state == Restored,
                ),
                file_entry(
                    "file-0003",
                    r"C:\Users\Test\AppData\Local\Temp\ghost.log",
                    "",
                    1000,
                    QuarantineEntryKind::File,
                    QuarantineDisposition::RecycleBin,
                    false,
                ),
            ],
            registry_backups: vec![RegistryBackupRef {
                id: "reg-0001".to_owned(),
                rel_path: "registry/reg-0001".to_owned(),
                manifest_sha256: HEX_A.to_owned(),
                restored: state == Restored,
            }],
            startup_backups: vec![StartupBackupRef {
                id: "startup-0001".to_owned(),
                rel_path: "startup/startup-0001".to_owned(),
                source: StartupBackupKind::StartupFolder,
                location: "Startup folder".to_owned(),
                name: "Ghost.lnk".to_owned(),
                original_path: Some(
                    r"C:\Users\Test\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Ghost.lnk"
                        .to_owned(),
                ),
                registry_view: None,
                files: vec![
                    BackupFileDigest {
                        file: "entry.txt".to_owned(),
                        bytes: 12,
                        sha256: HEX_A.to_owned(),
                    },
                    BackupFileDigest {
                        file: "item.bin".to_owned(),
                        bytes: 34,
                        sha256: HEX_B.to_owned(),
                    },
                ],
                restored: state == Restored,
            }],
            state,
            integrity: String::new(),
        };
        let mut manifest = manifest;
        seal_manifest(&mut manifest).unwrap();
        std::fs::write(
            directory.join(QUARANTINE_MANIFEST_FILE),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        directory
    }
}

#[cfg(test)]
mod tests {
    use super::{
        backup_reg_files, format_timestamp, now_seconds, save_history_with_elevation, HistoryView,
        RemovalOutcome, UninstallHistory, UninstallHistoryEntry, BACKUP_FILE_LIMIT, HISTORY_LIMIT,
    };
    use crate::i18n::UiLanguage;
    use std::path::Path;

    fn entry(name: &str, timestamp: u64, bytes: u64) -> UninstallHistoryEntry {
        UninstallHistoryEntry {
            timestamp,
            operation_id: timestamp,
            app_id: name.into(),
            backups: vec![],
            display_name: name.to_owned(),
            publisher: Some("Example Publisher".to_owned()),
            version: Some("1.2.3".to_owned()),
            source: "Registry".to_owned(),
            reclaimed_bytes: bytes,
            outcome: RemovalOutcome::Uninstalled,
            backup_dir: None,
            quarantine_dir: None,
        }
    }

    fn store(dir: &Path) -> UninstallHistory {
        UninstallHistory::load_for_test(dir.join("uninstall-history.json"))
    }

    fn save_for_test(path: &Path, entries: &[UninstallHistoryEntry]) -> Result<(), String> {
        save_history_with_elevation(path, entries, &crate::test_support::FakeElevation(false))
    }

    fn load_history_for_test(path: &Path) -> super::HistoryLoad {
        super::load_history_with_elevation(
            path,
            &crate::test_support::FakeElevation(false),
            UiLanguage::En,
        )
    }

    #[test]
    fn round_trips_entries_and_outcomes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let entries = vec![
            UninstallHistoryEntry {
                outcome: RemovalOutcome::PartialCleanup,
                ..entry("Ghost", 1_700_000_000, 512)
            },
            UninstallHistoryEntry {
                outcome: RemovalOutcome::DeadEntryRemoved,
                publisher: None,
                version: None,
                reclaimed_bytes: 0,
                ..entry("Dead", 1_700_000_100, 0)
            },
            UninstallHistoryEntry {
                outcome: RemovalOutcome::Failed,
                ..entry("Broken", 1_700_000_200, 0)
            },
        ];
        save_for_test(&path, &entries).unwrap();

        let loaded = load_history_for_test(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.entries, entries);
        assert_eq!(loaded.entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(loaded.entries[1].publisher, None);

        // Saving over an existing file replaces it atomically.
        save_for_test(&path, &entries[..1]).unwrap();
        assert_eq!(load_history_for_test(&path).entries, entries[..1]);
    }

    #[test]
    fn caps_the_log_at_the_latest_entries() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = store(dir.path());
        let batch: Vec<_> = (0..HISTORY_LIMIT + 20)
            .map(|index| entry(&format!("App {index}"), index as u64, 1))
            .collect();
        history.record(batch).unwrap();

        assert_eq!(history.entries().len(), HISTORY_LIMIT);
        assert_eq!(history.entries()[0].display_name, "App 519");
        assert_eq!(
            history.entries()[HISTORY_LIMIT - 1].display_name,
            "App 20",
            "the oldest 20 entries are pruned"
        );
        // The cap survives a reload, not just the in-memory vector.
        assert_eq!(
            load_history_for_test(&dir.path().join("uninstall-history.json"))
                .entries
                .len(),
            HISTORY_LIMIT
        );

        // Prepending a newer entry drops the oldest one.
        history.record(vec![entry("Newest", 9_999, 1)]).unwrap();
        assert_eq!(history.entries()[0].display_name, "Newest");
        assert_eq!(history.entries().len(), HISTORY_LIMIT);
        assert!(history
            .entries()
            .iter()
            .all(|entry| entry.display_name != "App 20"));
    }

    #[test]
    fn malformed_file_recovers_with_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        std::fs::write(&path, "{not json").unwrap();

        let loaded = load_history_for_test(&path);
        assert!(loaded.entries.is_empty());
        assert!(loaded.warning.is_some());

        let history = UninstallHistory::load_for_test(path);
        assert!(history.warning().is_some());
        assert_eq!(history.total_reclaimed(), 0);

        let mut history = history;
        assert!(history.record(vec![entry("Recovered", 1, 42)]).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("uninstall-history.json")).unwrap(),
            "{not json"
        );
    }

    #[test]
    fn missing_file_is_an_empty_log_without_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load_history_for_test(&dir.path().join("absent.json"));
        assert!(loaded.entries.is_empty());
        assert!(loaded.warning.is_none());
    }

    /// The `.reg` folder survives a save/load cycle unchanged, and an entry
    /// without one keeps serializing without the key.
    #[test]
    fn backup_directory_round_trips_and_stays_optional() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let backup = dir.path().join("backups").join("gui-uninstall-1700000000");
        let entries = vec![
            UninstallHistoryEntry {
                backup_dir: Some(backup.clone()),
                ..entry("With Backup", 1_700_000_000, 10)
            },
            entry("No Backup", 1_700_000_100, 10),
        ];
        save_for_test(&path, &entries).unwrap();

        let loaded = load_history_for_test(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.entries, entries, "the round trip is lossless");
        assert_eq!(
            loaded.entries[0].backup_dir.as_deref(),
            Some(backup.as_path())
        );
        assert_eq!(loaded.entries[1].backup_dir, None);

        // An entry without a backup never writes the key at all.
        let json = std::fs::read_to_string(&path).unwrap();
        assert_eq!(json.matches("backup_dir").count(), 1, "{json}");
    }

    /// A history file written before `backup_dir` existed still parses, and the
    /// missing field defaults to `None` instead of discarding the log.
    #[test]
    fn legacy_history_without_backup_dir_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        std::fs::write(
            &path,
            r#"{
  "version": 1,
  "entries": [
    {
      "timestamp": 1700000000,
      "display_name": "Legacy App",
      "publisher": "Old Publisher",
      "version": "0.1.0",
      "source": "Registry",
      "reclaimed_bytes": 2048,
      "outcome": "uninstalled"
    }
  ]
}"#,
        )
        .unwrap();

        let loaded = load_history_for_test(&path);
        assert!(loaded.warning.is_none(), "{:?}", loaded.warning);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].display_name, "Legacy App");
        assert_eq!(loaded.entries[0].backup_dir, None);
        assert_eq!(loaded.entries[0].outcome, RemovalOutcome::Uninstalled);
    }

    /// The quarantine batch folder survives a save/load cycle unchanged, and an
    /// entry without one keeps serializing without the key.
    #[test]
    fn quarantine_directory_round_trips_and_stays_optional() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let batch = dir.path().join("quarantine").join("batch-1");
        let entries = vec![
            UninstallHistoryEntry {
                quarantine_dir: Some(batch.clone()),
                ..entry("Quarantined", 1_700_000_000, 10)
            },
            entry("Recycled", 1_700_000_100, 10),
        ];
        save_for_test(&path, &entries).unwrap();

        let loaded = load_history_for_test(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.entries, entries, "the round trip is lossless");
        assert_eq!(
            loaded.entries[0].quarantine_dir.as_deref(),
            Some(batch.as_path())
        );
        assert_eq!(loaded.entries[1].quarantine_dir, None);
        let json = std::fs::read_to_string(&path).unwrap();
        assert_eq!(json.matches("quarantine_dir").count(), 1, "{json}");
    }

    /// A history file written before `quarantine_dir` existed still parses and
    /// keeps its legacy `.reg` backup folder.
    #[test]
    fn legacy_history_without_quarantine_dir_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let backup = dir.path().join("backups").join("run");
        std::fs::write(
            &path,
            format!(
                r#"{{
  "version": 1,
  "entries": [
    {{
      "timestamp": 1700000000,
      "display_name": "Legacy App",
      "publisher": "Old Publisher",
      "version": "0.1.0",
      "source": "Registry",
      "reclaimed_bytes": 2048,
      "outcome": "uninstalled",
      "backup_dir": {:?}
    }}
  ]
}}"#,
                backup.display().to_string()
            ),
        )
        .unwrap();

        let loaded = load_history_for_test(&path);
        assert!(loaded.warning.is_none(), "{:?}", loaded.warning);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(
            loaded.entries[0].backup_dir.as_deref(),
            Some(backup.as_path())
        );
        assert_eq!(loaded.entries[0].quarantine_dir, None);
    }

    #[test]
    fn clear_quarantine_dir_persists_and_keeps_other_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let batch = dir.path().join("quarantine").join("batch-1");
        let other = dir.path().join("quarantine").join("batch-2");
        save_for_test(
            &path,
            &[
                UninstallHistoryEntry {
                    quarantine_dir: Some(batch.clone()),
                    ..entry("A", 1, 1)
                },
                UninstallHistoryEntry {
                    quarantine_dir: Some(other.clone()),
                    ..entry("B", 2, 1)
                },
            ],
        )
        .unwrap();
        let mut history = UninstallHistory::load_for_test(path.clone());
        assert_eq!(history.clear_quarantine_dir(&batch).unwrap(), 1);
        assert_eq!(history.entries()[0].quarantine_dir, None);
        assert_eq!(
            history.entries()[1].quarantine_dir.as_deref(),
            Some(other.as_path())
        );
        let reloaded = load_history_for_test(&path);
        assert_eq!(reloaded.entries[0].quarantine_dir, None);
        assert_eq!(history.clear_quarantine_dir(&batch).unwrap(), 0);
    }

    #[test]
    fn clear_quarantine_dir_clears_nested_backup_across_path_forms_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let batch = dir.path().join("quarantine").join("batch-1");
        let nested = batch.join("registry-backup");
        let external = dir.path().join("legacy-backup");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&external).unwrap();
        let mut canonical_batch = std::fs::canonicalize(&batch).unwrap();
        let mut canonical_nested = std::fs::canonicalize(&nested).unwrap();
        // Windows paths are case-insensitive: the canonical form differs from
        // the raw tempdir spelling (8.3 short on CI), and upper-casing adds a
        // third spelling the comparison must still fold together.
        if cfg!(windows) {
            canonical_batch =
                std::path::PathBuf::from(canonical_batch.to_string_lossy().to_ascii_uppercase());
            canonical_nested =
                std::path::PathBuf::from(canonical_nested.to_string_lossy().to_ascii_uppercase());
        }
        save_for_test(
            &path,
            &[
                UninstallHistoryEntry {
                    quarantine_dir: Some(canonical_batch),
                    backup_dir: Some(canonical_nested),
                    ..entry("Nested", 1, 1)
                },
                UninstallHistoryEntry {
                    quarantine_dir: Some(batch.clone()),
                    backup_dir: Some(external.clone()),
                    ..entry("Legacy", 2, 1)
                },
            ],
        )
        .unwrap();

        // The clean purge removed the batch before the history log is updated.
        std::fs::remove_dir_all(&batch).unwrap();
        let mut history = UninstallHistory::load_for_test(path.clone());
        assert_eq!(history.clear_quarantine_dir(&batch).unwrap(), 2);
        assert_eq!(history.entries()[0].quarantine_dir, None);
        assert_eq!(history.entries()[0].backup_dir, None);
        assert_eq!(history.entries()[1].quarantine_dir, None);
        assert_eq!(
            history.entries()[1].backup_dir.as_deref(),
            Some(external.as_path())
        );
        let reloaded = load_history_for_test(&path);
        assert_eq!(reloaded.entries[0].backup_dir, None);
        assert_eq!(
            reloaded.entries[1].backup_dir.as_deref(),
            Some(external.as_path())
        );
    }

    #[test]
    fn backup_folder_lists_only_reg_files_in_name_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.reg", "a.REG", "notes.txt", "c.reg"] {
            std::fs::write(dir.path().join(name), b"Windows Registry Editor").unwrap();
        }
        std::fs::create_dir(dir.path().join("sub.reg")).unwrap();

        let files = backup_reg_files(dir.path());
        let names: Vec<String> = files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.REG", "b.reg", "c.reg"]);

        assert!(backup_reg_files(&dir.path().join("absent")).is_empty());
    }

    #[test]
    fn backup_folder_caps_what_one_restore_can_import() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..BACKUP_FILE_LIMIT + 5 {
            std::fs::write(dir.path().join(format!("{index:03}.reg")), b"x").unwrap();
        }
        assert!(backup_reg_files(dir.path()).is_empty());
        let folder = super::inspect_backup_folder(dir.path(), UiLanguage::En).unwrap();
        assert!(
            folder.files.is_empty()
                && matches!(folder.health, rbu_core::junk::BackupHealth::Invalid(_))
        );
    }

    #[test]
    fn newer_version_starts_a_fresh_log() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        std::fs::write(
            &path,
            format!(
                r#"{{"version":99,"entries":[{}]}}"#,
                serde_json::to_string(&entry("Future", 1, 7)).unwrap()
            ),
        )
        .unwrap();
        let loaded = load_history_for_test(&path);
        assert!(loaded.entries.is_empty());
        assert!(loaded.warning.is_some());
    }

    #[test]
    fn totals_aggregate_reclaimed_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = store(dir.path());
        history
            .record(vec![
                entry("A", 3, 1_024),
                entry("B", 2, 2_048),
                entry("C", 1, 0),
            ])
            .unwrap();
        assert_eq!(history.total_reclaimed(), 3_072);
        assert_eq!(history.total_removals(), 3);

        history.clear().unwrap();
        assert_eq!(history.total_reclaimed(), 0);
        assert_eq!(history.total_removals(), 0);
        assert!(
            load_history_for_test(&dir.path().join("uninstall-history.json"))
                .entries
                .is_empty()
        );
    }

    #[test]
    fn filters_match_visible_fields() {
        let ghost = UninstallHistoryEntry {
            outcome: RemovalOutcome::DeadEntryRemoved,
            ..entry("Ghost App", 1_700_000_000, 0)
        };
        assert!(ghost.matches("ghost", UiLanguage::En));
        assert!(ghost.matches("example publisher", UiLanguage::En));
        assert!(ghost.matches("dead entry", UiLanguage::En));
        assert!(ghost.matches("2023-11-14", UiLanguage::En));
        assert!(!ghost.matches("spotify", UiLanguage::En));
        assert!(ghost.matches("  ", UiLanguage::En));
    }

    #[test]
    fn timestamps_render_in_utc() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13");
        assert_ne!(format_timestamp(u64::MAX), "");
        assert!(now_seconds() > 1_600_000_000);
    }

    #[test]
    fn history_view_rebuilds_only_when_the_generation_or_query_changes() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = store(dir.path());
        history
            .record(vec![entry("Alpha", 3, 1), entry("Beta", 2, 1)])
            .unwrap();

        let mut view = HistoryView::default();
        assert!(
            view.sync(&history, "", UiLanguage::En),
            "the first sync builds"
        );
        assert_eq!(view.indices(), &[0, 1]);
        assert_eq!(view.timestamp(0), format_timestamp(2));
        assert!(
            !view.sync(&history, "", UiLanguage::En),
            "the same key reuses the cache"
        );

        assert!(view.sync(&history, "beta", UiLanguage::En));
        assert_eq!(view.indices(), &[0]);
        assert!(!view.sync(&history, "beta", UiLanguage::En));

        history.record(vec![entry("Gamma", 1, 1)]).unwrap();
        assert!(
            view.sync(&history, "beta", UiLanguage::En),
            "a new generation rebuilds"
        );
        assert_eq!(view.indices(), &[1]);
    }

    #[test]
    fn mark_reboot_scheduled_promotes_only_the_matching_entry_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("backups").join("run");
        let mut history = store(dir.path());
        history
            .record(vec![
                UninstallHistoryEntry {
                    outcome: RemovalOutcome::PartialCleanup,
                    backup_dir: Some(backup.clone()),
                    ..entry("Target", 100, 512)
                },
                entry("Target", 200, 999),
                entry("Other", 100, 123),
            ])
            .unwrap();

        let generation = history.generation();
        let changed = history
            .mark_reboot_scheduled(100, &["Target".to_owned()])
            .unwrap();
        assert_eq!(changed, 1);
        assert_eq!(history.generation(), generation.wrapping_add(1));
        assert_eq!(
            history.entries().len(),
            3,
            "no duplicate entries are created"
        );

        let promoted = history
            .entries()
            .iter()
            .find(|entry| entry.timestamp == 100 && entry.display_name == "Target")
            .unwrap();
        assert_eq!(promoted.outcome, RemovalOutcome::RebootScheduled);
        assert_eq!(promoted.reclaimed_bytes, 512);
        assert_eq!(promoted.backup_dir.as_deref(), Some(backup.as_path()));
        assert_eq!(promoted.publisher.as_deref(), Some("Example Publisher"));
        assert_eq!(promoted.version.as_deref(), Some("1.2.3"));
        assert_eq!(promoted.source, "Registry");

        let untouched = history
            .entries()
            .iter()
            .filter(|entry| !(entry.timestamp == 100 && entry.display_name == "Target"))
            .collect::<Vec<_>>();
        assert_eq!(untouched.len(), 2);
        assert!(untouched
            .iter()
            .all(|entry| entry.outcome == RemovalOutcome::Uninstalled));
        assert!(untouched.iter().any(|entry| entry.reclaimed_bytes == 999));
        assert!(untouched.iter().any(|entry| entry.reclaimed_bytes == 123));

        // The promotion survives a reload from disk.
        let reloaded = store(dir.path());
        assert_eq!(
            reloaded
                .entries()
                .iter()
                .find(|entry| entry.timestamp == 100 && entry.display_name == "Target")
                .unwrap()
                .outcome,
            RemovalOutcome::RebootScheduled
        );

        // Idempotent: a second call, and a call matching nothing, change
        // neither the entries nor the generation.
        let generation = history.generation();
        assert_eq!(
            history
                .mark_reboot_scheduled(100, &["Target".to_owned()])
                .unwrap(),
            0
        );
        assert_eq!(
            history
                .mark_reboot_scheduled(999, &["Missing".to_owned()])
                .unwrap(),
            0
        );
        assert_eq!(history.generation(), generation);
        assert_eq!(history.entries().len(), 3);
    }

    #[test]
    fn failed_promotion_save_keeps_entries_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        let history_dir = dir.path().join("history");
        let path = history_dir.join("uninstall-history.json");
        let mut history = UninstallHistory::load_for_test(path.clone());
        history
            .record(vec![UninstallHistoryEntry {
                outcome: RemovalOutcome::PartialCleanup,
                ..entry("Target", 100, 512)
            }])
            .unwrap();
        let generation = history.generation();

        // Replace the history folder with a regular file so saving fails.
        std::fs::remove_dir_all(&history_dir).unwrap();
        std::fs::write(&history_dir, b"not a directory").unwrap();
        let error = history
            .mark_reboot_scheduled(100, &["Target".to_owned()])
            .expect_err("saving into a file path must fail");
        assert!(!error.is_empty());
        assert_eq!(
            history.entries()[0].outcome,
            RemovalOutcome::PartialCleanup,
            "a failed save must not mutate the in-memory entry"
        );
        assert_eq!(history.generation(), generation);

        // Removing the blocker lets a later retry persist the promotion.
        std::fs::remove_file(&history_dir).unwrap();
        assert_eq!(
            history
                .mark_reboot_scheduled(100, &["Target".to_owned()])
                .unwrap(),
            1
        );
        assert_eq!(
            history.entries()[0].outcome,
            RemovalOutcome::RebootScheduled
        );
        assert_eq!(
            load_history_for_test(&path).entries[0].outcome,
            RemovalOutcome::RebootScheduled
        );
    }

    #[test]
    fn failed_record_save_keeps_entries_and_generation() {
        let dir = tempfile::tempdir().unwrap();
        let history_dir = dir.path().join("history");
        let path = history_dir.join("uninstall-history.json");
        let mut history = UninstallHistory::load_for_test(path.clone());
        history.record(vec![entry("Existing", 100, 512)]).unwrap();
        let entries_snapshot = history.entries().to_vec();
        let generation = history.generation();
        let new_entry = entry("New", 200, 256);

        // Replace the history folder with a regular file so saving fails.
        std::fs::remove_dir_all(&history_dir).unwrap();
        std::fs::write(&history_dir, b"not a directory").unwrap();
        let error = history
            .record(vec![new_entry.clone()])
            .expect_err("saving into a file path must fail");
        assert!(!error.is_empty());
        assert_eq!(
            history.entries(),
            entries_snapshot.as_slice(),
            "a failed save must keep the existing entries untouched"
        );
        assert_eq!(history.generation(), generation);

        // Removing the blocker lets a later retry persist the entry.
        std::fs::remove_file(&history_dir).unwrap();
        history.record(vec![new_entry.clone()]).unwrap();
        assert_eq!(history.generation(), generation.wrapping_add(1));
        assert_eq!(history.entries()[0], new_entry);
        assert_eq!(history.entries()[1], entries_snapshot[0]);
        assert_eq!(load_history_for_test(&path).entries, history.entries());
    }

    #[test]
    fn failed_clear_save_keeps_entries_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        let history_dir = dir.path().join("history");
        let path = history_dir.join("uninstall-history.json");
        let mut history = UninstallHistory::load_for_test(path.clone());
        history
            .record(vec![entry("First", 100, 512), entry("Second", 200, 256)])
            .unwrap();
        let entries_snapshot = history.entries().to_vec();
        let generation = history.generation();

        // Replace the history folder with a regular file so saving fails.
        std::fs::remove_dir_all(&history_dir).unwrap();
        std::fs::write(&history_dir, b"not a directory").unwrap();
        let error = history
            .clear()
            .expect_err("saving into a file path must fail");
        assert!(!error.is_empty());
        assert_eq!(history.entries(), entries_snapshot.as_slice());
        assert_eq!(history.generation(), generation);

        // Removing the blocker lets a later retry clear and persist.
        std::fs::remove_file(&history_dir).unwrap();
        history.clear().unwrap();
        assert!(history.entries().is_empty());
        assert_eq!(history.generation(), generation.wrapping_add(1));
        assert!(load_history_for_test(&path).entries.is_empty());
    }

    #[test]
    fn history_save_is_atomic_and_succeeds_when_elevated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");
        let elevation: std::sync::Arc<dyn rbu_core::ports::ElevationService> =
            std::sync::Arc::new(crate::test_support::FakeElevation(true));
        let mut history = UninstallHistory::load_with_elevation(path.clone(), elevation.clone());
        history.record(vec![entry("First", 100, 512)]).unwrap();
        history.record(vec![entry("Second", 200, 256)]).unwrap();
        assert_eq!(history.entries().len(), 2);
        assert_eq!(load_history_for_test(&path).entries, history.entries());
        assert!(!path.with_extension("json.tmp").exists());

        let entries = history.entries().to_vec();
        save_history_with_elevation(&path, &entries, elevation.as_ref()).unwrap();
        let loaded = super::load_history_with_elevation(&path, elevation.as_ref(), UiLanguage::En);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.entries, entries);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn concurrent_instances_do_not_merge_same_name_or_second() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let a = UninstallHistory::load(path.clone());
        let b = UninstallHistory::load(path.clone());
        std::thread::scope(|s| {
            for (mut history, id) in [(a, "one"), (b, "two")] {
                s.spawn(move || {
                    history
                        .record(vec![UninstallHistoryEntry {
                            app_id: id.into(),
                            ..entry("Same", 100, 1)
                        }])
                        .unwrap()
                });
            }
        });
        let mut history = UninstallHistory::load(path.clone());
        assert_eq!(history.entries().len(), 2);
        assert_eq!(
            history.mark_reboot_scheduled(100, &["two".into()]).unwrap(),
            1
        );
        for row in UninstallHistory::load(path).entries() {
            assert_eq!(
                row.outcome == RemovalOutcome::RebootScheduled,
                row.app_id == "two"
            );
        }
    }

    #[test]
    fn early_force_backup_survives_failure_and_a_second_stage() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = store(dir.path());
        let force = super::BackupRecord {
            stage: "Force".into(),
            directory: dir.path().join("first"),
            owners: vec!["Demo".into()],
        };
        history
            .record(vec![UninstallHistoryEntry {
                backups: vec![force.clone()],
                backup_dir: Some(force.directory.clone()),
                outcome: RemovalOutcome::BackupCreated,
                ..entry("Demo", 42, 0)
            }])
            .unwrap();
        let mut reopened = store(dir.path());
        reopened
            .record(vec![UninstallHistoryEntry {
                outcome: RemovalOutcome::Failed,
                ..entry("Demo", 42, 0)
            }])
            .unwrap();
        assert_eq!(
            reopened.entries()[0].backup_dir.as_ref(),
            Some(&force.directory)
        );
        let cleanup = super::BackupRecord {
            stage: "Cleanup".into(),
            directory: dir.path().join("second"),
            owners: vec!["Demo".into(), "Other".into()],
        };
        history
            .record(vec![UninstallHistoryEntry {
                backups: vec![cleanup.clone()],
                ..entry("Demo", 42, 0)
            }])
            .unwrap();
        let reloaded = store(dir.path());
        assert_eq!(reloaded.entries().len(), 1);
        assert_eq!(reloaded.entries()[0].backups, vec![cleanup, force]);
    }

    #[test]
    fn r10_old_recycled_batch_has_no_restore_action() {
        use super::{inspect_quarantine_batch, test_fixture};
        use rbu_core::quarantine::{
            load_manifest, seal_manifest, BatchState, QuarantineDisposition,
            QUARANTINE_MANIFEST_FILE,
        };
        let temp = tempfile::tempdir().unwrap();
        let dir = test_fixture::write_batch(temp.path(), BatchState::Active);
        let mut old = load_manifest(&dir).unwrap();
        old.registry_backups.clear();
        old.startup_backups.clear();
        old.files
            .retain(|f| f.disposition == QuarantineDisposition::RecycleBin);
        seal_manifest(&mut old).unwrap();
        std::fs::write(
            dir.join(QUARANTINE_MANIFEST_FILE),
            serde_json::to_vec(&old).unwrap(),
        )
        .unwrap();
        let summary = inspect_quarantine_batch(&dir, UiLanguage::En).unwrap();
        assert_eq!(summary.state, BatchState::RecycleBinOnly);
        assert!(!summary.can_restore());
        assert_eq!(
            summary.state_label(UiLanguage::En),
            "Moved to the Recycle Bin"
        );
        assert_eq!(load_manifest(&dir).unwrap(), old);
    }

    #[test]
    fn quarantine_summary_counts_categories_sizes_and_recycle_bin() {
        use super::{inspect_quarantine_batch, test_fixture};
        use rbu_core::quarantine::BatchState;
        let dir = tempfile::tempdir().unwrap();
        let batch = test_fixture::write_batch(dir.path(), BatchState::Active);
        let summary =
            inspect_quarantine_batch(&batch, UiLanguage::En).expect("fixture manifest is valid");
        assert_eq!(summary.directory, batch);
        assert_eq!(summary.state, BatchState::Active);
        assert_eq!(summary.files, 2);
        assert_eq!(summary.folders, 1);
        assert_eq!(summary.recycle_bin, 1);
        assert_eq!(summary.registry, 1);
        assert_eq!(summary.startup, 1);
        assert_eq!(summary.bytes, 4096 + 2048 + 8192);
        assert_eq!(summary.pending, 5, "Recycle Bin items are not restorable");
        assert_eq!(
            summary.summary,
            "2 files · 1 folder · 1 registry backup · 1 startup item · 14.0 KB"
        );
        assert!(summary.can_restore());
        assert_eq!(summary.state_label(UiLanguage::En), "Active");
    }

    #[test]
    fn restored_and_partial_batches_report_state_and_restorability() {
        use super::{inspect_quarantine_batch, test_fixture};
        use rbu_core::quarantine::BatchState;
        let dir = tempfile::tempdir().unwrap();
        let partial = inspect_quarantine_batch(
            &test_fixture::write_batch(dir.path(), BatchState::PartiallyRestored),
            UiLanguage::En,
        )
        .unwrap();
        assert_eq!(partial.state_label(UiLanguage::En), "Partially restored");
        assert_eq!(
            partial.pending, 4,
            "one quarantined file was already restored"
        );
        assert!(partial.can_restore(), "a partial batch can be retried");

        let other = tempfile::tempdir().unwrap();
        let restored = inspect_quarantine_batch(
            &test_fixture::write_batch(other.path(), BatchState::Restored),
            UiLanguage::En,
        )
        .unwrap();
        assert_eq!(restored.state_label(UiLanguage::En), "Restored");
        assert_eq!(restored.pending, 0);
        assert!(!restored.can_restore());
    }

    #[test]
    fn tampered_or_missing_manifests_are_not_cached() {
        use super::{
            inspect_quarantine_batch, inspect_quarantine_batch_status, quarantine_cache,
            test_fixture, unavailable_reason, QuarantineUnavailable,
        };
        use rbu_core::quarantine::{BatchState, QuarantineError};
        let dir = tempfile::tempdir().unwrap();
        let bad = tempfile::tempdir().unwrap();
        let broken = test_fixture::write_batch(bad.path(), BatchState::Active);
        let manifest = broken.join("manifest.json");
        let mut raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        raw["files"][0]["size_bytes"] = serde_json::json!(1);
        std::fs::write(&manifest, serde_json::to_vec(&raw).unwrap()).unwrap();
        assert!(
            inspect_quarantine_batch(&broken, UiLanguage::En).is_none(),
            "an edited field breaks the integrity digest"
        );
        assert_eq!(
            inspect_quarantine_batch_status(&broken, UiLanguage::En),
            Err(QuarantineUnavailable::Invalid)
        );

        std::fs::remove_file(&manifest).unwrap();
        assert!(inspect_quarantine_batch(&broken, UiLanguage::En).is_none());
        assert!(inspect_quarantine_batch(&bad.path().join("missing"), UiLanguage::En).is_none());
        let missing = bad.path().join("missing");
        assert_eq!(
            inspect_quarantine_batch_status(&missing, UiLanguage::En),
            Err(QuarantineUnavailable::Missing)
        );
        assert_eq!(
            unavailable_reason(&QuarantineError::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "denied"
            ))),
            QuarantineUnavailable::Inaccessible
        );

        let valid = test_fixture::write_batch(dir.path(), BatchState::Active);
        let mut first = entry("Ghost App", 1_700_000_000, 0);
        first.quarantine_dir = Some(valid);
        let mut second = entry("Broken Batch", 1_700_000_100, 0);
        second.quarantine_dir = Some(broken);
        let mut third = entry("Missing Batch", 1_700_000_150, 0);
        third.quarantine_dir = Some(missing);
        let legacy = entry("Legacy", 1_700_000_200, 0);
        let cache = quarantine_cache(&[first, second, third, legacy], UiLanguage::En);
        assert_eq!(
            cache.batches.keys().copied().collect::<Vec<_>>(),
            vec![0],
            "only valid batch manifests are cached"
        );
        assert_eq!(
            cache.unavailable.get(&1),
            Some(&QuarantineUnavailable::Invalid)
        );
        assert_eq!(
            cache.unavailable.get(&2),
            Some(&QuarantineUnavailable::Missing)
        );
        assert!(!cache.unavailable.contains_key(&3));
    }

    #[test]
    fn r18_history_recovers_corrupt_file_preserves_original_and_tracks_unconfirmed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uninstall-history.json");

        std::fs::write(&path, r#"{"version":999,"entries":[]}"#).unwrap();
        let mut newer = UninstallHistory::load_for_test(path.clone());
        assert!(newer.warning().is_some());
        assert!(!newer.recoverable());
        assert!(newer.recover_corrupt().is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"version":999,"entries":[]}"#,
            "refusing a newer schema must not alter the file"
        );

        std::fs::write(&path, b"corrupt-history").unwrap();
        let mut corrupt = UninstallHistory::load_for_test(path.clone());
        assert!(corrupt.warning().is_some());
        assert!(corrupt.recoverable());
        let backup = corrupt.recover_corrupt().expect("recover corrupt history");
        assert_eq!(std::fs::read(&backup).unwrap(), b"corrupt-history");
        assert!(corrupt.warning().is_none());
        assert!(!corrupt.recoverable());

        let mut unconfirmed = entry("Maybe Gone", 1_700_000_000, 0);
        unconfirmed.operation_id = 42;
        unconfirmed.app_id = "app:42".into();
        unconfirmed.outcome = RemovalOutcome::Unconfirmed;
        corrupt.record(vec![unconfirmed.clone()]).unwrap();
        // Re-recording the same (operation_id, app_id) deduplicates cleanly.
        corrupt.record(vec![unconfirmed]).unwrap();
        assert_eq!(corrupt.entries().len(), 1);
        assert_eq!(corrupt.entries()[0].outcome, RemovalOutcome::Unconfirmed);
        assert!(RemovalOutcome::Unconfirmed.is_exception());
    }
}
