//! Persistent log of completed removals, stored beside `gui-state.json`.
//!
//! The log is intentionally small and self-contained: one JSON file with at most
//! [`HISTORY_LIMIT`] entries, written atomically so a crash mid-save leaves the
//! previous history intact. A missing or malformed file is never fatal — the log
//! starts empty and the caller surfaces a warning.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::state::settings::state_path;

/// Newest entries kept on disk; older removals are pruned first-in first-out.
pub const HISTORY_LIMIT: usize = 500;
pub const HISTORY_VERSION: u32 = 1;
pub const HISTORY_FILE: &str = "uninstall-history.json";

/// How a recorded removal ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalOutcome {
    #[default]
    Uninstalled,
    /// A dead uninstall registry key was deleted; no app bytes were reclaimed.
    DeadEntryRemoved,
    /// The app uninstalled, but at least one of its leftover candidates failed.
    PartialCleanup,
    Failed,
}

impl RemovalOutcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Uninstalled => "Uninstalled",
            Self::DeadEntryRemoved => "Dead entry removed",
            Self::PartialCleanup => "Partial cleanup",
            Self::Failed => "Failed",
        }
    }

    /// Only exceptions earn a toned badge; normal removals stay quiet text.
    pub fn is_exception(self) -> bool {
        matches!(self, Self::PartialCleanup | Self::Failed)
    }
}

/// One completed removal. `timestamp` is UTC Unix seconds; the UI renders it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UninstallHistoryEntry {
    pub timestamp: u64,
    pub display_name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub source: String,
    /// Estimated app size plus bytes of leftovers that were actually deleted.
    pub reclaimed_bytes: u64,
    pub outcome: RemovalOutcome,
}

impl UninstallHistoryEntry {
    /// Case-insensitive match over the fields the history table shows.
    pub fn matches(&self, query: &str) -> bool {
        self.matches_lower(&query.trim().to_lowercase())
    }

    /// Same as [`Self::matches`] for a query the caller already lowered.
    ///
    /// The modal filters on every painted frame, so the query must be lowered
    /// once per frame instead of once per entry.
    pub fn matches_lower(&self, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        let timestamp = format_timestamp(self.timestamp);
        let haystacks = [
            self.display_name.as_str(),
            self.publisher.as_deref().unwrap_or_default(),
            self.version.as_deref().unwrap_or_default(),
            self.source.as_str(),
            self.outcome.label(),
            timestamp.as_str(),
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
}

/// `%APPDATA%\rbu\uninstall-history.json`, beside `gui-state.json`.
pub fn history_path() -> PathBuf {
    state_path().with_file_name(HISTORY_FILE)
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

pub fn load_history(path: &Path) -> HistoryLoad {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<HistoryFile>(&text) {
            Ok(mut file) => {
                let warning = (file.version > HISTORY_VERSION).then(|| {
                    format!(
                        "Uninstall history version {} is newer than supported version {}; starting a fresh log",
                        file.version, HISTORY_VERSION
                    )
                });
                if file.version > HISTORY_VERSION {
                    file.entries.clear();
                }
                file.entries.truncate(HISTORY_LIMIT);
                HistoryLoad {
                    entries: file.entries,
                    warning,
                }
            }
            Err(error) => HistoryLoad {
                entries: Vec::new(),
                warning: Some(format!("Could not parse uninstall history: {error}")),
            },
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => HistoryLoad {
            entries: Vec::new(),
            warning: None,
        },
        Err(error) => HistoryLoad {
            entries: Vec::new(),
            warning: Some(format!("Could not read uninstall history: {error}")),
        },
    }
}

/// Writes the log through a same-directory temporary file, then replaces the
/// previous file. `fs::rename` replaces an existing file on Windows
/// (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`), so an interrupted save
/// cannot truncate the history that was already on disk.
pub fn save_history(path: &Path, entries: &[UninstallHistoryEntry]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Uninstall history path has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let file = HistoryFile {
        version: HISTORY_VERSION,
        entries: entries.iter().take(HISTORY_LIMIT).cloned().collect(),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, json).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&temporary, path) {
        // A reader that still holds the file open can block the replace; fall
        // back to remove-then-rename so the log is at least persisted.
        let _ = fs::remove_file(path);
        if let Err(fallback) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("{error} ({fallback})"));
        }
    }
    Ok(())
}

/// Loaded history plus the file it belongs to.
pub struct UninstallHistory {
    path: PathBuf,
    entries: Vec<UninstallHistoryEntry>,
    warning: Option<String>,
    /// Bumped whenever `entries` changes, so derived views can cache.
    generation: u64,
}

impl UninstallHistory {
    pub fn load(path: PathBuf) -> Self {
        let HistoryLoad { entries, warning } = load_history(&path);
        Self {
            path,
            entries,
            warning,
            generation: 0,
        }
    }

    /// Changes every time [`Self::entries`] can return different data.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Setup warning (unreadable, malformed, or newer-than-supported file).
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn entries(&self) -> &[UninstallHistoryEntry] {
        &self.entries
    }

    /// Prepend a completed batch (newest first) and persist it.
    pub fn record(&mut self, batch: Vec<UninstallHistoryEntry>) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        // The batch arrives in completion order; reverse it so the last removal
        // lands at the top and pruning always drops the oldest entries.
        let mut entries: Vec<UninstallHistoryEntry> = batch.into_iter().rev().collect();
        entries.append(&mut self.entries);
        entries.truncate(HISTORY_LIMIT);
        self.entries = entries;
        self.generation = self.generation.wrapping_add(1);
        save_history(&self.path, &self.entries)
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.entries.clear();
        self.generation = self.generation.wrapping_add(1);
        save_history(&self.path, &self.entries)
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

#[cfg(test)]
mod tests {
    use super::{
        format_timestamp, load_history, now_seconds, save_history, RemovalOutcome,
        UninstallHistory, UninstallHistoryEntry, HISTORY_LIMIT,
    };
    use std::path::Path;

    fn entry(name: &str, timestamp: u64, bytes: u64) -> UninstallHistoryEntry {
        UninstallHistoryEntry {
            timestamp,
            display_name: name.to_owned(),
            publisher: Some("Example Publisher".to_owned()),
            version: Some("1.2.3".to_owned()),
            source: "Registry".to_owned(),
            reclaimed_bytes: bytes,
            outcome: RemovalOutcome::Uninstalled,
        }
    }

    fn store(dir: &Path) -> UninstallHistory {
        UninstallHistory::load(dir.join("uninstall-history.json"))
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
        save_history(&path, &entries).unwrap();

        let loaded = load_history(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.entries, entries);
        assert_eq!(loaded.entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(loaded.entries[1].publisher, None);

        // Saving over an existing file replaces it atomically.
        save_history(&path, &entries[..1]).unwrap();
        assert_eq!(load_history(&path).entries, entries[..1]);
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
            load_history(&dir.path().join("uninstall-history.json"))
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

        let loaded = load_history(&path);
        assert!(loaded.entries.is_empty());
        assert!(loaded.warning.is_some());

        let history = UninstallHistory::load(path);
        assert!(history.warning().is_some());
        assert_eq!(history.total_reclaimed(), 0);

        // The next completed removal rewrites a healthy file.
        let mut history = history;
        history.record(vec![entry("Recovered", 1, 42)]).unwrap();
        assert_eq!(
            load_history(&dir.path().join("uninstall-history.json"))
                .entries
                .len(),
            1
        );
    }

    #[test]
    fn missing_file_is_an_empty_log_without_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load_history(&dir.path().join("absent.json"));
        assert!(loaded.entries.is_empty());
        assert!(loaded.warning.is_none());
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
        let loaded = load_history(&path);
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
        assert!(load_history(&dir.path().join("uninstall-history.json"))
            .entries
            .is_empty());
    }

    #[test]
    fn filters_match_visible_fields() {
        let ghost = UninstallHistoryEntry {
            outcome: RemovalOutcome::DeadEntryRemoved,
            ..entry("Ghost App", 1_700_000_000, 0)
        };
        assert!(ghost.matches("ghost"));
        assert!(ghost.matches("example publisher"));
        assert!(ghost.matches("dead entry"));
        assert!(ghost.matches("2023-11-14"));
        assert!(!ghost.matches("spotify"));
        assert!(ghost.matches("  "));
    }

    #[test]
    fn timestamps_render_in_utc() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13");
        assert_ne!(format_timestamp(u64::MAX), "");
        assert!(now_seconds() > 1_600_000_000);
    }
}
