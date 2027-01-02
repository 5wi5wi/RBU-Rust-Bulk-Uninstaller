//! Platform-neutral startup-entry model and manager.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::junk::ScanWarningReason;
use crate::util::stable_id;

/// Where a startup entry lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupSource {
    Run,
    RunOnce,
    StartupFolder,
    ScheduledTask,
}

impl StartupSource {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::RunOnce => "run_once",
            Self::StartupFolder => "startup_folder",
            Self::ScheduledTask => "scheduled_task",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Run => "Run",
            Self::RunOnce => "RunOnce",
            Self::StartupFolder => "Startup folder",
            Self::ScheduledTask => "Scheduled task",
        }
    }
}

/// Whether an entry applies to the current user or all users.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupScope {
    User,
    Machine,
}

impl StartupScope {
    pub fn tag(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Machine => "machine",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Machine => "machine",
        }
    }
}

/// One entry reported by a [`StartupStore`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    /// Local scan metadata only. Preserve the original command, stable ID and CLI schema.
    #[serde(skip)]
    pub launch_path: Option<std::path::PathBuf>,
    #[serde(skip)]
    pub missing_target: Option<std::path::PathBuf>,
    /// Exact scheduled-task XML fingerprint from this scan, never trusted from JSON.
    #[serde(skip)]
    pub task_xml_sha256: Option<String>,
    pub source: StartupSource,
    pub scope: StartupScope,
    pub enabled: bool,
    pub location: String,
}

impl StartupEntry {
    /// The registration can be recreated with different arguments, case or task principal.
    pub fn same_registration(&self, other: &Self) -> bool {
        self.id.eq_ignore_ascii_case(&other.id)
            || (self.source == other.source
                && self.location.eq_ignore_ascii_case(&other.location)
                && (self.source == StartupSource::ScheduledTask
                    || self.name.eq_ignore_ascii_case(&other.name)))
    }

    pub fn owner<'a>(
        &self,
        index: &'a crate::util::InstallOwnerIndex,
    ) -> Option<(&'a str, &'a str)> {
        match &self.launch_path {
            Some(path) => index.unique_owner_of(path),
            None => index.owner_of_command(&self.command),
        }
    }

    /// A launcher for scripts or browser apps is not the owner of their entries.
    pub fn is_shared_host(&self, path: &std::path::Path) -> bool {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let command = self.command.to_ascii_lowercase();
        stem.starts_with("python")
            || stem.starts_with("autohotkey")
            || matches!(
                stem.as_str(),
                "cmd"
                    | "powershell"
                    | "pwsh"
                    | "node"
                    | "wscript"
                    | "cscript"
                    | "rundll32"
                    | "mshta"
                    | "java"
                    | "javaw"
                    | "dotnet"
                    | "explorer"
                    | "msiexec"
                    | "bash"
                    | "wsl"
                    | "deno"
                    | "ruby"
                    | "perl"
            )
            || command.contains("--app-id")
            || command.contains("--app=")
    }

    pub fn location_command(&self) -> String {
        self.launch_path
            .as_ref()
            .map(|path| format!(r#""{}""#, path.display()))
            .unwrap_or_else(|| self.command.clone())
    }

    pub fn new(
        name: impl Into<String>,
        command: impl Into<String>,
        source: StartupSource,
        scope: StartupScope,
        enabled: bool,
        location: impl Into<String>,
    ) -> Self {
        let name = name.into();
        let command = command.into();
        let location = location.into();
        let id = stable_id("startup", &[source.tag(), scope.tag(), &location, &name]);
        Self {
            id,
            name,
            command,
            launch_path: None,
            missing_target: None,
            task_xml_sha256: None,
            source,
            scope,
            enabled,
            location,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupFailure {
    pub source: StartupSource,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<StartupScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ScanWarningReason>,
}

impl StartupFailure {
    pub fn new(source: StartupSource, message: impl Into<String>) -> Self {
        Self {
            source,
            message: message.into(),
            scope: None,
            location: None,
            reason: None,
        }
    }

    pub fn warning(
        source: StartupSource,
        scope: StartupScope,
        location: impl Into<String>,
        reason: ScanWarningReason,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            source,
            message: detail.into(),
            scope: Some(scope),
            location: Some(location.into()),
            reason: Some(reason),
        }
    }

    /// Machine-scope access denials are an expected privilege boundary when
    /// RBU is not elevated, not an unknown scan failure.
    pub fn is_expected_privilege_boundary(&self, elevated: bool) -> bool {
        !elevated
            && self.scope == Some(StartupScope::Machine)
            && matches!(
                self.reason,
                Some(ScanWarningReason::RequiresAdministrator | ScanWarningReason::AccessDenied)
            )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupListing {
    pub entries: Vec<StartupEntry>,
    pub failures: Vec<StartupFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("startup error {code}: {message}")]
pub struct StartupError {
    pub code: i32,
    pub message: String,
}

impl StartupError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn is_access_denied(&self) -> bool {
        self.code == 5 || self.code as u32 == 0x8007_0005
    }
}

/// OS access used by the startup manager. Implementations must never prompt.
pub trait StartupStore: Send + Sync {
    fn entries(&self) -> StartupListing;
    fn set_enabled(&self, entry: &StartupEntry, enabled: bool) -> Result<(), StartupError>;
    fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError>;
    /// Check whether `delete` would be allowed for `entry`, without changing
    /// anything. Preview (`dry_run`) and execution share this validation.
    fn validate_delete(&self, _entry: &StartupEntry) -> Result<(), StartupError> {
        Ok(())
    }
}

/// Lists, deduplicates and mutates startup entries.
#[derive(Clone)]
pub struct StartupManager {
    store: Arc<dyn StartupStore>,
}

impl StartupManager {
    pub fn new(store: Arc<dyn StartupStore>) -> Self {
        Self { store }
    }

    pub fn list(&self) -> StartupListing {
        let mut listing = self.store.entries();
        let mut by_id: BTreeMap<String, StartupEntry> = BTreeMap::new();
        for entry in listing.entries.drain(..) {
            match by_id.get(&entry.id) {
                Some(existing) if existing.enabled == entry.enabled => {
                    listing.failures.push(StartupFailure::new(
                        entry.source,
                        format!("duplicate startup entry ignored: {}", entry.name),
                    ));
                }
                Some(existing) => {
                    listing.failures.push(StartupFailure::new(
                        entry.source,
                        format!("conflicting startup entries merged: {}", entry.name),
                    ));
                    if entry.enabled && !existing.enabled {
                        by_id.insert(entry.id.clone(), entry);
                    }
                }
                None => {
                    by_id.insert(entry.id.clone(), entry);
                }
            }
        }
        listing.entries = by_id.into_values().collect();
        listing.entries.sort_by(|left, right| {
            left.scope
                .cmp(&right.scope)
                .then(left.source.cmp(&right.source))
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
                .then_with(|| left.id.cmp(&right.id))
        });
        listing
    }

    pub fn find(&self, id: &str) -> Option<StartupEntry> {
        self.list()
            .entries
            .into_iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
    }

    pub fn set_enabled(
        &self,
        entry: &StartupEntry,
        enabled: bool,
        dry_run: bool,
    ) -> Result<(), StartupError> {
        if entry.enabled == enabled || dry_run {
            return Ok(());
        }
        self.store.set_enabled(entry, enabled)
    }

    pub fn delete(&self, entry: &StartupEntry, dry_run: bool) -> Result<(), StartupError> {
        self.store.validate_delete(entry)?;
        if dry_run {
            return Ok(());
        }
        self.store.delete(entry)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct MemoryStore {
        entries: Mutex<Vec<StartupEntry>>,
        toggles: Mutex<Vec<(String, bool)>>,
        deletes: Mutex<Vec<String>>,
        error: Mutex<Option<StartupError>>,
        validations: Mutex<Vec<String>>,
        validation_error: Mutex<Option<StartupError>>,
    }

    impl StartupStore for MemoryStore {
        fn entries(&self) -> StartupListing {
            StartupListing {
                entries: self.entries.lock().unwrap().clone(),
                failures: Vec::new(),
            }
        }

        fn set_enabled(&self, entry: &StartupEntry, enabled: bool) -> Result<(), StartupError> {
            if let Some(error) = self.error.lock().unwrap().clone() {
                return Err(error);
            }
            self.toggles
                .lock()
                .unwrap()
                .push((entry.id.clone(), enabled));
            Ok(())
        }

        fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
            if let Some(error) = self.error.lock().unwrap().clone() {
                return Err(error);
            }
            self.deletes.lock().unwrap().push(entry.id.clone());
            Ok(())
        }

        fn validate_delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
            self.validations.lock().unwrap().push(entry.id.clone());
            match self.validation_error.lock().unwrap().clone() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
    }

    fn entry(name: &str, source: StartupSource, enabled: bool) -> StartupEntry {
        StartupEntry::new(
            name,
            format!("{name}.exe"),
            source,
            StartupScope::User,
            enabled,
            r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
        )
    }

    #[test]
    fn lists_sorted_and_dedupes_preferring_enabled() {
        let store = Arc::new(MemoryStore::default());
        let disabled = entry("Beta", StartupSource::Run, false);
        let enabled = entry("Beta", StartupSource::Run, true);
        *store.entries.lock().unwrap() = vec![
            entry("Zulu", StartupSource::StartupFolder, true),
            disabled,
            enabled.clone(),
            entry("Alpha", StartupSource::RunOnce, true),
        ];
        let manager = StartupManager::new(store);

        let listing = manager.list();

        assert_eq!(listing.entries.len(), 3);
        assert_eq!(listing.failures.len(), 1);
        assert!(
            listing
                .entries
                .iter()
                .find(|item| item.name == "Beta")
                .unwrap()
                .enabled
        );
        assert_eq!(listing.entries[0].name, "Beta");
        assert_eq!(listing.entries[1].name, "Alpha");
    }

    #[test]
    fn toggles_and_deletes_only_when_needed() {
        let store = Arc::new(MemoryStore::default());
        let manager = StartupManager::new(store.clone());
        let mut item = entry("Demo", StartupSource::Run, true);

        manager.set_enabled(&item, true, false).unwrap();
        assert!(store.toggles.lock().unwrap().is_empty());

        manager.set_enabled(&item, false, false).unwrap();
        item.enabled = false;
        manager.set_enabled(&item, true, false).unwrap();
        assert_eq!(
            store.toggles.lock().unwrap().as_slice(),
            &[(item.id.clone(), false), (item.id.clone(), true)]
        );

        manager.delete(&item, false).unwrap();
        assert_eq!(store.deletes.lock().unwrap().as_slice(), &[item.id]);
    }

    #[test]
    fn dry_run_never_calls_the_store() {
        let store = Arc::new(MemoryStore::default());
        let manager = StartupManager::new(store.clone());
        let item = entry("Demo", StartupSource::Run, true);

        manager.set_enabled(&item, false, true).unwrap();
        manager.delete(&item, true).unwrap();

        assert!(store.toggles.lock().unwrap().is_empty());
        assert!(store.deletes.lock().unwrap().is_empty());
    }

    #[test]
    fn delete_validates_preview_and_execution_before_mutating() {
        let store = Arc::new(MemoryStore::default());
        let manager = StartupManager::new(store.clone());
        let item = entry("Demo", StartupSource::Run, true);

        manager.delete(&item, true).unwrap();
        manager.delete(&item, false).unwrap();
        assert_eq!(
            store.validations.lock().unwrap().as_slice(),
            &[item.id.clone(), item.id.clone()]
        );
        assert_eq!(
            store.deletes.lock().unwrap().as_slice(),
            std::slice::from_ref(&item.id)
        );

        *store.validation_error.lock().unwrap() = Some(StartupError::new(0, "blocked"));
        assert_eq!(manager.delete(&item, true).unwrap_err().message, "blocked");
        assert_eq!(manager.delete(&item, false).unwrap_err().message, "blocked");
        assert_eq!(store.validations.lock().unwrap().len(), 4);
        assert_eq!(store.deletes.lock().unwrap().len(), 1);
    }

    #[test]
    fn finds_ids_case_insensitively_and_maps_access_denied() {
        let store = Arc::new(MemoryStore::default());
        let item = entry("Demo", StartupSource::Run, true);
        *store.entries.lock().unwrap() = vec![item.clone()];
        let manager = StartupManager::new(store.clone());

        assert!(manager.find(&item.id.to_uppercase()).is_some());

        *store.error.lock().unwrap() = Some(StartupError::new(5, "denied"));
        let error = manager.set_enabled(&item, false, false).unwrap_err();
        assert!(error.is_access_denied());
        assert!(StartupError::new(0x8007_0005u32 as i32, "denied").is_access_denied());
    }

    #[test]
    fn machine_access_denied_is_only_a_privilege_boundary_when_unelevated() {
        let machine = StartupFailure::warning(
            StartupSource::Run,
            StartupScope::Machine,
            r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run",
            ScanWarningReason::AccessDenied,
            "Access is denied.",
        );
        assert!(machine.is_expected_privilege_boundary(false));
        assert!(!machine.is_expected_privilege_boundary(true));
        assert_eq!(
            machine.location.as_deref(),
            Some(r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run")
        );

        let user = StartupFailure::warning(
            StartupSource::Run,
            StartupScope::User,
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            ScanWarningReason::AccessDenied,
            "Access is denied.",
        );
        assert!(!user.is_expected_privilege_boundary(false));

        let machine_io = StartupFailure::warning(
            StartupSource::Run,
            StartupScope::Machine,
            "HKLM",
            ScanWarningReason::IoError,
            "I/O failure",
        );
        assert!(!machine_io.is_expected_privilege_boundary(false));
    }
}
