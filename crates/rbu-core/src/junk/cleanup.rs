//! Reversible cleanup orchestration.

use super::{CleanupChoice, FolderSelection};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::junk::backup::RegistryBackup;
use crate::junk::model::{JunkCandidate, JunkKind};
use crate::junk::reboot::RebootScheduler;
use crate::model::AppEntry;
use crate::paths::SystemPaths;
use crate::ports::{
    DeleteMode, FileRemover, FileSystem, FileWriter, RebootDeleteErrorKind, RebootDeleter,
    RegistryHive, RegistryKey, RegistryReader, RegistryWriter, RemoveError, RemoveOutcome,
};
use crate::quarantine::{
    QuarantineApp, QuarantineAttempt, QuarantineBatch, QuarantineEntryKind, QuarantineError,
    QuarantineFsError, QuarantineMover, QuarantinePlatform, QuarantineStore,
};
use crate::safety::{ConfidenceLevel, PathRole, RegistryRole, SafetyEngine};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupOptions {
    pub min_confidence: ConfidenceLevel,
    pub allow_questionable: bool,
    /// Opt-in for manually unlocked bad-rated candidates. Hard-blocked
    /// candidates are still rejected by the safety re-check.
    #[serde(default)]
    pub allow_risky: bool,
    /// Allow AppData folders at the selected confidence without authorizing other review-only items.
    #[serde(default)]
    pub include_app_data: bool,
    /// Only the review UI can opt in. CLI confidence is insufficient.
    #[serde(default)]
    pub reviewed_user_data: bool,
    pub delete_mode: DeleteMode,
    pub permanent_fallback: bool,
    /// Opt-in: when a delete fails because a process holds the path, register
    /// it for deletion at the next reboot. Off by default because it needs an
    /// administrator token and leaves the run pending a reboot.
    #[serde(default, alias = "schedule_reboot_delete")]
    pub delete_on_reboot: bool,
    pub backup_root: Option<PathBuf>,
    pub dry_run: bool,
}

impl Default for CleanupOptions {
    fn default() -> Self {
        Self {
            min_confidence: ConfidenceLevel::Good,
            allow_questionable: false,
            allow_risky: false,
            reviewed_user_data: false,
            include_app_data: false,
            delete_mode: DeleteMode::RecycleBin,
            permanent_fallback: false,
            delete_on_reboot: false,
            backup_root: None,
            dry_run: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupStatus {
    Cleaned,
    Recycled,
    /// Moved into the run's quarantine batch (restorable from History).
    Quarantined,
    /// Locked: registered for deletion at the next reboot, still on disk.
    #[serde(rename = "scheduled_on_reboot", alias = "scheduled_for_reboot")]
    ScheduledOnReboot,
    Skipped,
    Failed,
    DryRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupResult {
    pub candidate_id: String,
    pub kind: JunkKind,
    pub display: String,
    pub status: CleanupStatus,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledOnRebootSummary {
    /// Locked leftover candidates registered for boot-time removal.
    pub count: usize,
    /// Every file and directory actually queued in `PendingFileRenameOperations`.
    pub paths: Vec<PathBuf>,
    pub reboot_recommended: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupSummary {
    /// Successfully removed or recycled leftover candidates.
    pub deleted: usize,
    pub failed: usize,
    pub scheduled_on_reboot: ScheduledOnRebootSummary,
}

/// Explained before an elevated cleanup moves leftovers into the
/// administrator-only machine recovery store.
pub const ELEVATED_RECOVERY_NOTICE: &str = "Running as administrator: quarantined leftovers are stored in the administrator-only recovery store under %ProgramData%\\RBU-Recovery-v1\\<SID>. Restore them in an elevated session with the same Windows account, or delete the batch from History.";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupReport {
    pub results: Vec<CleanupResult>,
    pub backup_directory: Option<PathBuf>,
    /// Explains the recovery mode when this run can quarantine into the
    /// administrator-only machine store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_notice: Option<String>,
    pub aborted: bool,
    /// Paths whose delete failed because a running process holds them. A
    /// reboot-scheduled delete is the only way left for these, and the GUI
    /// offers it explicitly instead of trying it on a default run.
    #[serde(default)]
    pub locked_paths: Vec<PathBuf>,
    /// Every path the platform accepted for deletion at the next reboot.
    #[serde(default)]
    pub scheduled_on_reboot_paths: Vec<PathBuf>,
    /// Quarantine batch directory holding this run's moved leftovers and
    /// registry/startup artifacts, when quarantine was used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantine_directory: Option<PathBuf>,
}

impl CleanupReport {
    /// Items registered for deletion at the next reboot.
    pub fn scheduled_on_reboot(&self) -> usize {
        self.results
            .iter()
            .filter(|result| result.status == CleanupStatus::ScheduledOnReboot)
            .count()
    }

    /// Backwards-compatible spelling for callers that used the older name.
    pub fn scheduled_for_reboot(&self) -> usize {
        self.scheduled_on_reboot()
    }

    pub fn scheduled_on_reboot_paths(&self) -> &[PathBuf] {
        &self.scheduled_on_reboot_paths
    }

    /// The run changed the machine but needs a reboot to finish.
    pub fn reboot_recommended(&self) -> bool {
        self.scheduled_on_reboot() > 0
    }

    /// Backwards-compatible spelling for callers that used the older name.
    pub fn requires_reboot(&self) -> bool {
        self.reboot_recommended()
    }

    pub fn summary(&self) -> CleanupSummary {
        let deleted = self
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    CleanupStatus::Cleaned | CleanupStatus::Recycled | CleanupStatus::Quarantined
                )
            })
            .count();
        let failed = self
            .results
            .iter()
            .filter(|result| result.status == CleanupStatus::Failed)
            .count();
        let count = self.scheduled_on_reboot();
        CleanupSummary {
            deleted,
            failed,
            scheduled_on_reboot: ScheduledOnRebootSummary {
                count,
                paths: self.scheduled_on_reboot_paths.clone(),
                reboot_recommended: count > 0,
            },
        }
    }
}

pub struct CleanupEngine {
    fs: Arc<dyn FileSystem>,
    registry: Arc<dyn RegistryReader>,
    registry_writer: Arc<dyn RegistryWriter>,
    remover: Arc<dyn FileRemover>,
    writer: Arc<dyn FileWriter>,
    paths: SystemPaths,
    options: CleanupOptions,
    /// Only set when the caller opted into reboot scheduling; without it the
    /// engine reports locked paths and deletes nothing extra.
    rebooter: Option<Arc<dyn RebootDeleter>>,
    tasks: Option<Arc<dyn super::TaskFolders>>,
    /// Injected quarantine adapters. Without them cleanup keeps its legacy
    /// Recycle Bin / Permanent behavior.
    quarantine_mover: Option<Arc<dyn QuarantineMover>>,
    quarantine_platform: Option<Arc<dyn QuarantinePlatform>>,
}

impl CleanupEngine {
    pub fn new(
        fs: Arc<dyn FileSystem>,
        registry: Arc<dyn RegistryReader>,
        registry_writer: Arc<dyn RegistryWriter>,
        remover: Arc<dyn FileRemover>,
        writer: Arc<dyn FileWriter>,
        paths: SystemPaths,
        options: CleanupOptions,
    ) -> Self {
        Self {
            fs,
            registry,
            registry_writer,
            remover,
            writer,
            paths,
            options,
            rebooter: None,
            tasks: None,
            quarantine_mover: None,
            quarantine_platform: None,
        }
    }

    pub fn with_task_folders(mut self, tasks: Arc<dyn super::TaskFolders>) -> Self {
        self.tasks = Some(tasks);
        self
    }

    /// Quarantine file/folder leftovers and registry backups into one batch
    /// under `%LOCALAPPDATA%\rbu\quarantine` (resolved from `paths`). Ignored
    /// when `CleanupOptions::delete_mode` is [`DeleteMode::Permanent`].
    pub fn with_quarantine(
        mut self,
        mover: Arc<dyn QuarantineMover>,
        platform: Arc<dyn QuarantinePlatform>,
    ) -> Self {
        self.quarantine_mover = Some(mover);
        self.quarantine_platform = Some(platform);
        self
    }

    /// Quarantine applies to the default Recycle Bin disposal only; an explicit
    /// permanent run and callers without adapters keep legacy behavior.
    fn quarantine_active(&self) -> bool {
        self.options.delete_mode == DeleteMode::RecycleBin
            && self.quarantine_mover.is_some()
            && self.quarantine_platform.is_some()
    }

    fn elevated_writer(&self) -> bool {
        self.writer.supports_backup_hive(RegistryHive::Hklm)
            && !self.writer.supports_backup_hive(RegistryHive::Hkcu)
    }

    /// Recovery-mode explanation for an elevated quarantine run, when one
    /// applies. Callers can show it before running the cleanup.
    pub fn recovery_notice(&self) -> Option<&'static str> {
        (self.quarantine_active() && self.elevated_writer()).then_some(ELEVATED_RECOVERY_NOTICE)
    }

    /// Opt in to registering locked leftovers for deletion at the next reboot.
    /// Ignored unless [`CleanupOptions::delete_on_reboot`] is also set.
    pub fn with_reboot_deleter(mut self, deleter: Arc<dyn RebootDeleter>) -> Self {
        self.rebooter = Some(deleter);
        self
    }

    pub fn run(
        &self,
        candidates: &[JunkCandidate],
        uninstalled: &[AppEntry],
        remaining: &[AppEntry],
    ) -> CleanupReport {
        self.run_reviewed(
            candidates,
            uninstalled,
            remaining,
            &candidates
                .iter()
                .map(|c| (c.id.clone(), CleanupChoice::Whole))
                .collect(),
        )
    }

    pub fn run_reviewed(
        &self,
        candidates: &[JunkCandidate],
        uninstalled: &[AppEntry],
        remaining: &[AppEntry],
        choices: &BTreeMap<String, CleanupChoice>,
    ) -> CleanupReport {
        let safety = SafetyEngine::new(self.fs.as_ref(), &self.paths, remaining);
        let mut report = CleanupReport {
            recovery_notice: self.recovery_notice().map(str::to_owned),
            ..CleanupReport::default()
        };
        let mut selected = Vec::new();

        for candidate in candidates {
            let Some(choice) = choices.get(&candidate.id) else {
                continue;
            };
            let key = candidate.registry_key.as_ref().or_else(|| {
                candidate
                    .registration
                    .as_ref()?
                    .backup()
                    .map(|(key, _)| key)
            });
            if key.is_some_and(|key| !self.writer.supports_backup_hive(key.hive)) {
                report.results.push(skip(
                    candidate,
                    "Use an administrator session for HKLM and a normal session for HKCU.",
                ));
                continue;
            }
            if let Some(conflict) = selection_conflict(candidate, candidates, choices) {
                report.results.push(skip(candidate, &conflict));
                continue;
            }
            let Some(app) = uninstalled
                .iter()
                .find(|app| candidate.app_ids.iter().any(|id| id == &app.id))
            else {
                report.results.push(skip(
                    candidate,
                    "source application is not in the uninstall list",
                ));
                continue;
            };
            if app.source.skips_leftovers() {
                report.results.push(skip(
                    candidate,
                    "Windows features and updates are managed by Component Based Servicing; leftover cleanup is skipped",
                ));
                continue;
            }

            if matches!(
                candidate.kind,
                JunkKind::TaskFolder | JunkKind::RegisteredApplication | JunkKind::EmptyRegistryKey
            ) || candidate.registration.is_some()
            {
                let curated_value = candidate
                    .curated
                    .as_ref()
                    .is_some_and(|evidence| evidence.family.is_value());
                let exact_curated =
                    curated_value && candidate.exact_auto_select && !candidate.requires_review;
                let eligible = if exact_curated {
                    !candidate.manual_only
                        && !candidate.hard_blocked
                        && matches!(choice, CleanupChoice::Whole)
                        && candidate.registry_key.is_none()
                        && candidate.path.is_none()
                        && candidate.confidence >= self.options.min_confidence
                        && (candidate.confidence != ConfidenceLevel::Questionable
                            || self.options.allow_questionable)
                } else {
                    self.options.reviewed_user_data
                        && self.options.allow_questionable
                        && self.options.min_confidence <= ConfidenceLevel::Questionable
                        && !candidate.manual_only
                        && !candidate.hard_blocked
                        && matches!(choice, CleanupChoice::Whole)
                        && candidate.registry_key.is_none()
                        && candidate.path.is_none()
                };
                let curated_ok = match &candidate.curated {
                    Some(evidence) if evidence.family.is_value() => {
                        safety.assess_curated_value(app, evidence)
                    }
                    Some(_) => Err("curated registry value evidence is invalid".into()),
                    None if !curated_value => Ok(()),
                    None => Err("curated registry value evidence is missing".into()),
                };
                let registration = candidate.registration.as_ref();
                let current =
                    registration.map(|r| r.current(self.registry.as_ref(), self.tasks.as_deref()));
                if !eligible
                    || curated_ok.is_err()
                    || !registration.is_some_and(|r| r.matches(app, candidate, remaining))
                {
                    report.results.push(skip(
                        candidate,
                        "Registration changed or could not be verified. Scan again.",
                    ));
                } else if matches!(current, Some(Ok(true))) {
                    selected.push(candidate.clone());
                } else if matches!(current, Some(Ok(false)))
                    && registration.is_some_and(|r| {
                        matches!(r.already_absent(self.registry.as_ref()), Ok(true))
                    })
                {
                    report.results.push(cleaned(candidate, "already absent"));
                } else {
                    report.results.push(skip(
                        candidate,
                        "Registration changed or could not be verified. Scan again.",
                    ));
                }
                continue;
            }
            let mut fresh = crate::safety::FolderPreview::default();
            let assessment = match (&candidate.registry_key, &candidate.path) {
                (Some(key), _) if candidate.kind.is_registry() => {
                    if let Some(evidence) = &candidate.curated {
                        if evidence.family.is_key() {
                            safety.assess_curated_registry(app, key, evidence)
                        } else {
                            crate::safety::SafetyAssessment {
                                level: ConfidenceLevel::Bad,
                                hard_blocked: true,
                                reasons: vec!["curated registry value must not target a key".into()],
                                stats: None,
                            }
                        }
                    } else {
                        let role = match candidate.kind {
                            JunkKind::UninstallRegistryKey => RegistryRole::UninstallKey,
                            _ => RegistryRole::AppKey,
                        };
                        safety.assess_registry(app, key, role)
                    }
                }
                (_, Some(path)) => {
                    let role = cleanup_path_role(candidate);
                    safety.assess_with_preview(
                        app,
                        path,
                        &role,
                        candidate.contents.as_ref().map(|_| &mut fresh),
                    )
                }
                _ => {
                    report
                        .results
                        .push(skip(candidate, "candidate has no path or registry key"));
                    continue;
                }
            };
            if candidate.kind == JunkKind::AppDataDirectory
                && !self.options.reviewed_user_data
                && !self.options.include_app_data
            {
                report.results.push(skip(
                    candidate,
                    "application data requires explicit selection",
                ));
                continue;
            }
            if candidate.kind == JunkKind::GameDataDirectory && !self.options.reviewed_user_data {
                report
                    .results
                    .push(skip(candidate, "saved data requires explicit selection"));
                continue;
            }
            if candidate.requires_review
                && candidate.kind != JunkKind::AppDataDirectory
                && !self.options.reviewed_user_data
            {
                report
                    .results
                    .push(skip(candidate, "saved data requires explicit selection"));
                continue;
            }
            if candidate.manual_only {
                report.results.push(skip(
                    candidate,
                    "scheduled tasks and services require manual review",
                ));
                continue;
            }
            if assessment.hard_blocked {
                report.results.push(skip(
                    candidate,
                    &format!("safety blocked: {}", assessment.reasons.join("; ")),
                ));
                continue;
            }
            if assessment.level == ConfidenceLevel::Bad && !self.options.allow_risky {
                report.results.push(skip(
                    candidate,
                    &format!(
                        "bad-rated candidate requires explicit unlock: {}",
                        assessment.reasons.join("; ")
                    ),
                ));
                continue;
            }
            if assessment.level < self.options.min_confidence {
                report.results.push(skip(
                    candidate,
                    &format!(
                        "confidence {} below minimum {}",
                        assessment.level.label(),
                        self.options.min_confidence.label()
                    ),
                ));
                continue;
            }
            if assessment.level == ConfidenceLevel::Questionable && !self.options.allow_questionable
            {
                report.results.push(skip(
                    candidate,
                    "questionable candidate requires explicit opt-in",
                ));
                continue;
            }
            if let Some(tree) = &candidate.contents {
                if tree.as_ref() != &fresh
                    || assessment.stats.is_none()
                    || candidate.file_count != assessment.stats.map(|(_, files)| files)
                    || candidate.size_bytes != assessment.stats.map(|(bytes, _)| bytes)
                {
                    report.results.push(skip(
                        candidate,
                        "Folder contents changed. Scan again before cleaning.",
                    ));
                    continue;
                }
            }
            if let CleanupChoice::Only(pick) = choice {
                if candidate.contents.as_ref() != Some(&pick.tree)
                    || candidate.registry_key.is_some()
                    || candidate.path.is_none()
                    || !self.options.reviewed_user_data
                    || self.options.delete_on_reboot
                    || pick.summary() != super::Mark::Mixed
                {
                    report.results.push(skip(
                        candidate,
                        "Invalid folder selection. Scan again before cleaning.",
                    ));
                    continue;
                }
            }
            selected.push(candidate.clone());
        }

        if self.options.dry_run {
            for candidate in &selected {
                report.results.push(CleanupResult {
                    candidate_id: candidate.id.clone(),
                    kind: candidate.kind,
                    display: candidate.display.clone(),
                    status: CleanupStatus::DryRun,
                    message: "would be cleaned".into(),
                });
            }
            return report;
        }

        let mut reconciled_registry = Vec::new();
        selected.retain(|candidate| {
            if !candidate.kind.is_registry() || candidate.registration.is_some() {
                return true;
            }
            let Some(key) = candidate.registry_key.as_ref() else {
                return true;
            };
            if matches!(self.registry.key_exists(key), Ok(false)) {
                reconciled_registry.push(candidate.clone());
                false
            } else {
                true
            }
        });
        for candidate in reconciled_registry {
            report.results.push(cleaned(&candidate, "already absent"));
        }

        // Curated entries and registrations are re-read immediately before the
        // backup snapshot. A changed key or value is skipped, never exported
        // and deleted blindly.
        let mut verified = Vec::with_capacity(selected.len());
        for candidate in selected {
            if candidate.curated.is_none() && candidate.registration.is_none() {
                verified.push(candidate);
                continue;
            }
            let Some(app) = uninstalled
                .iter()
                .find(|app| candidate.app_ids.iter().any(|id| id == &app.id))
            else {
                report.results.push(skip(
                    &candidate,
                    "source application is no longer in the uninstall list",
                ));
                continue;
            };
            if let Some(evidence) = &candidate.curated {
                if evidence.family.is_key() {
                    if let Err(reason) =
                        curated_key_check(&safety, self.registry.as_ref(), app, &candidate)
                    {
                        report.results.push(skip(
                            &candidate,
                            &format!("Curated registry key changed. Scan again. {reason}"),
                        ));
                        continue;
                    }
                } else if let Err(reason) = safety.assess_curated_value(app, evidence) {
                    report.results.push(skip(
                        &candidate,
                        &format!("Curated registry evidence changed. Scan again. {reason}"),
                    ));
                    continue;
                }
            }
            if let Some(registration) = candidate.registration.as_ref() {
                if !registration.matches(app, &candidate, remaining) {
                    report.results.push(skip(
                        &candidate,
                        "Registration changed or could not be verified. Scan again.",
                    ));
                    continue;
                }
                match registration.current(self.registry.as_ref(), self.tasks.as_deref()) {
                    Ok(true) => {}
                    Ok(false)
                        if matches!(
                            registration.already_absent(self.registry.as_ref()),
                            Ok(true)
                        ) =>
                    {
                        report.results.push(cleaned(&candidate, "already absent"));
                        continue;
                    }
                    _ => {
                        report.results.push(skip(
                            &candidate,
                            "Registration changed or could not be verified. Scan again.",
                        ));
                        continue;
                    }
                }
            }
            verified.push(candidate);
        }
        let selected = verified;

        let registry_keys: Vec<RegistryKey> = selected
            .iter()
            .filter_map(|candidate| candidate.registry_key.clone())
            .collect();
        let registrations: Vec<_> = selected
            .iter()
            .filter_map(|c| c.registration.as_ref()?.backup())
            .collect();
        let quarantine_store = if self.quarantine_active() {
            let store = self
                .paths
                .local_appdata
                .as_deref()
                .ok_or_else(|| "No local storage available".to_string())
                .and_then(|local| {
                    self.quarantine_platform
                        .as_ref()
                        .expect("active platform")
                        .quarantine_store(local)
                });
            match store {
                Ok(store) => Some(store),
                Err(message) => {
                    report.aborted = true;
                    for candidate in &selected {
                        report.results.push(failed(
                            candidate,
                            format!("Quarantine unavailable, nothing deleted: {message}"),
                        ));
                    }
                    return report;
                }
            }
        } else {
            None
        };
        let quarantine_apps: Vec<QuarantineApp> = {
            let mut seen: Vec<&str> = Vec::new();
            let mut apps: Vec<QuarantineApp> = Vec::new();
            for candidate in &selected {
                for app_id in &candidate.app_ids {
                    if seen.contains(&app_id.as_str()) {
                        continue;
                    }
                    seen.push(app_id.as_str());
                    if let Some(app) = uninstalled.iter().find(|app| &app.id == app_id) {
                        apps.push(QuarantineApp::from_source(&app.id, &app.display_name));
                    }
                }
            }
            apps
        };
        // One batch per cleanup run, created lazily when the first item needs it.
        let mut quarantine: Option<QuarantineBatch> = None;

        if !registry_keys.is_empty() || !registrations.is_empty() {
            let backup_directory = if let Some(store) = &quarantine_store {
                let batch = match ensure_quarantine_batch(
                    &mut quarantine,
                    &mut report,
                    store,
                    &quarantine_apps,
                ) {
                    Ok(batch) => batch,
                    Err(error) => {
                        report.aborted = true;
                        for candidate in &selected {
                            report.results.push(failed(
                                candidate,
                                format!(
                                    "quarantine batch could not be created, nothing deleted: {error}"
                                ),
                            ));
                        }
                        return report;
                    }
                };
                match batch.build_registry_backup_reviewed(
                    self.registry.as_ref(),
                    self.writer.as_ref(),
                    &registry_keys,
                    &registrations,
                ) {
                    Ok(backup) => Some(batch.dir().join(backup.rel_path)),
                    Err(error) => {
                        report.aborted = true;
                        for candidate in &selected {
                            report.results.push(failed(
                                candidate,
                                format!("backup failed, nothing deleted: {error}"),
                            ));
                        }
                        return report;
                    }
                }
            } else {
                let root = self.backup_root();
                let backup = root.as_deref().map(|root| {
                    RegistryBackup::build_reviewed(
                        self.registry.as_ref(),
                        self.writer.as_ref(),
                        root,
                        &registry_keys,
                        &registrations,
                    )
                });
                match backup {
                    Some(Ok(backup)) => Some(backup.directory.clone()),
                    Some(Err(error)) => {
                        report.aborted = true;
                        for candidate in &selected {
                            report.results.push(failed(
                                candidate,
                                format!("backup failed, nothing deleted: {error}"),
                            ));
                        }
                        return report;
                    }
                    None => {
                        report.aborted = true;
                        for candidate in &selected {
                            report.results.push(failed(
                                candidate,
                                "no backup directory available, nothing deleted".into(),
                            ));
                        }
                        return report;
                    }
                }
            };
            report.backup_directory = backup_directory;
        }

        for candidate in selected
            .iter()
            .filter(|candidate| candidate.kind.is_registry())
        {
            if candidate.registration.is_some() {
                continue;
            }
            let Some(key) = &candidate.registry_key else {
                continue;
            };
            let Some(app) = uninstalled
                .iter()
                .find(|app| candidate.app_ids.iter().any(|id| id == &app.id))
            else {
                report.results.push(skip(
                    candidate,
                    "source application is no longer in the uninstall list",
                ));
                continue;
            };
            let role = match candidate.kind {
                JunkKind::UninstallRegistryKey => RegistryRole::UninstallKey,
                _ => RegistryRole::AppKey,
            };
            // The uninstall key may have been reused while backup was running.
            if role == RegistryRole::UninstallKey && app.originals.is_some() {
                if let Err(message) =
                    crate::providers::registry::verify_registration(app, self.registry.as_ref())
                {
                    report.results.push(skip(candidate, &message));
                    continue;
                }
            }
            let recheck = if let Some(evidence) = &candidate.curated {
                if evidence.family.is_key() {
                    safety.assess_curated_registry(app, key, evidence)
                } else {
                    report.results.push(skip(
                        candidate,
                        "curated registry value must never be deleted as a key",
                    ));
                    continue;
                }
            } else {
                safety.assess_registry(app, key, role)
            };
            if recheck.hard_blocked {
                report.results.push(skip(
                    candidate,
                    &format!("safety blocked: {}", recheck.reasons.join("; ")),
                ));
                continue;
            }
            if candidate
                .curated
                .as_ref()
                .is_some_and(|evidence| evidence.family.is_key())
            {
                if let Err(reason) =
                    curated_key_check(&safety, self.registry.as_ref(), app, candidate)
                {
                    report.results.push(skip(
                        candidate,
                        &format!("Curated registry key changed. Nothing deleted. {reason}"),
                    ));
                    continue;
                }
            }
            if candidate.curated.is_none()
                && candidate.kind == JunkKind::AppRegistryKey
                && crate::safety::is_direct_software_child(&key.path)
            {
                match super::registry::key_is_empty(self.registry.as_ref(), key) {
                    Ok(true) => {}
                    Ok(false) => {
                        report.results.push(skip(
                            candidate,
                            "registry key is no longer empty; nothing deleted",
                        ));
                        continue;
                    }
                    Err(error) => {
                        report.results.push(skip(
                            candidate,
                            &format!("could not verify empty registry key: {error}"),
                        ));
                        continue;
                    }
                }
            }
            report.results.push(
                if candidate.curated.is_none()
                    && candidate.kind == JunkKind::AppRegistryKey
                    && crate::safety::is_direct_software_child(&key.path)
                {
                    match self.registry_writer.delete_empty_key(key) {
                        Ok(()) => cleaned(candidate, "empty registry key deleted"),
                        Err(error)
                            if error.is_not_found()
                                && matches!(self.registry.key_exists(key), Ok(false)) =>
                        {
                            cleaned(candidate, "already absent")
                        }
                        Err(error) => failed(candidate, error.to_string()),
                    }
                } else {
                    match self.registry_writer.delete_tree(key) {
                        Ok(()) => cleaned(candidate, "registry key deleted"),
                        Err(error)
                            if error.is_not_found()
                                && matches!(self.registry.key_exists(key), Ok(false)) =>
                        {
                            cleaned(candidate, "already absent")
                        }
                        Err(error) => failed(candidate, error.to_string()),
                    }
                },
            );
        }

        for candidate in &selected {
            if let Some(registration) = &candidate.registration {
                report.results.push(
                    match registration.remove(
                        self.registry.as_ref(),
                        self.registry_writer.as_ref(),
                        self.tasks.as_deref(),
                        remaining,
                    ) {
                        Ok(()) => cleaned(candidate, "Removed and verified"),
                        Err(message) => failed(candidate, message),
                    },
                );
            }
        }

        // A complete reviewed parent already includes its children. Recycling
        // them first would invalidate the parent's snapshot and double-count bytes.
        let mut included = BTreeMap::<String, Vec<String>>::new();
        let mut files: Vec<&JunkCandidate> = selected
            .iter()
            .filter(|candidate| !candidate.kind.is_registry() && candidate.registration.is_none())
            .collect();
        files.sort_by_key(|candidate| {
            std::cmp::Reverse(
                candidate
                    .path
                    .as_deref()
                    .map(|path| path.components().count())
                    .unwrap_or(0),
            )
        });
        // File-only runs create the batch here, right before the first move.
        let mut quarantine_blocked = false;
        if let Some(store) = &quarantine_store {
            if quarantine.is_none() && !files.is_empty() {
                match store.create_active_batch(quarantine_apps.clone()) {
                    Ok(batch) => {
                        report.quarantine_directory = Some(batch.dir().to_path_buf());
                        quarantine = Some(batch);
                    }
                    Err(error) => {
                        for candidate in &files {
                            report.results.push(failed(
                                candidate,
                                format!(
                                    "quarantine batch could not be created, nothing deleted: {error}"
                                ),
                            ));
                        }
                        quarantine_blocked = true;
                    }
                }
            }
        }
        for candidate in files {
            if quarantine_blocked {
                continue;
            }
            if let Some(parent) = candidates
                .iter()
                .filter(|other| {
                    other.contents.is_some()
                        && matches!(choices.get(&other.id), Some(CleanupChoice::Whole))
                        && contains_candidate(other, candidate)
                })
                .min_by_key(|other| other.path.as_ref().map(|p| p.components().count()))
            {
                included
                    .entry(parent.id.clone())
                    .or_default()
                    .push(candidate.display.clone());
                continue;
            }
            if candidates.iter().any(|other| {
                contains_candidate(candidate, other) && !selected.iter().any(|s| s.id == other.id)
            }) {
                report.results.push(skip(
                    candidate,
                    "An inner selection could not be verified. Scan again.",
                ));
                continue;
            }
            let Some(path) = &candidate.path else {
                continue;
            };
            if let Err(reason) = crate::safety::checked_path_for_role(
                self.fs.as_ref(),
                path,
                &cleanup_path_role(candidate),
            ) {
                report.results.push(skip(candidate, &reason));
                continue;
            }
            if !self.fs.may_exist(path) {
                report.results.push(cleaned(candidate, "already absent"));
                continue;
            }
            if candidate.kind == JunkKind::PublisherDirectory
                && !self
                    .fs
                    .read_dir(path)
                    .is_ok_and(|entries| entries.is_empty())
            {
                report
                    .results
                    .push(skip(candidate, "publisher folder is no longer empty"));
                continue;
            }
            if let Some(CleanupChoice::Only(pick)) = choices.get(&candidate.id) {
                self.recycle_selected(candidate, path, pick, &mut report, quarantine.as_mut());
                continue;
            }
            if let Some(tree) = &candidate.contents {
                let mut now = crate::safety::FolderPreview::default();
                if path.ancestors().any(|p| self.fs.is_reparse_point(p))
                    || !self.fs.is_dir(path)
                    || !crate::safety::inspect_directory_tree(
                        self.fs.as_ref(),
                        path,
                        &PathRole::AppDataDirectory,
                        Some(&mut now),
                    )
                    .is_ok_and(|check| check.block_reason().is_none() && now == **tree)
                {
                    report.results.push(skip(
                        candidate,
                        "Folder changed. Scan again before cleaning.",
                    ));
                    continue;
                }
            }
            let mut fallback = None;
            let outcome = match quarantine.as_mut() {
                Some(batch) => {
                    let mover = self
                        .quarantine_mover
                        .as_deref()
                        .expect("a live batch always has an injected mover");
                    match batch.quarantine_attempt(mover, path) {
                        Ok(QuarantineAttempt::Moved(_)) => {
                            report.results.push(CleanupResult {
                                candidate_id: candidate.id.clone(),
                                kind: candidate.kind,
                                display: candidate.display.clone(),
                                status: CleanupStatus::Quarantined,
                                message: "moved to quarantine".into(),
                            });
                            continue;
                        }
                        Ok(QuarantineAttempt::CrossVolume {
                            kind, size_bytes, ..
                        }) => {
                            // Quarantine is same-volume only; cross-volume targets
                            // keep the reversible Recycle Bin disposition.
                            fallback = Some((batch, kind, size_bytes));
                            self.remover.remove(path, DeleteMode::RecycleBin)
                        }
                        Err(error) => {
                            let result =
                                self.quarantine_error(candidate, path, &error, &mut report);
                            report.results.push(result);
                            continue;
                        }
                    }
                }
                None => self.remover.remove(path, self.options.delete_mode),
            };
            let outcome = match outcome {
                Ok(RemoveOutcome::Recycled) => {
                    let (status, message) = match fallback {
                        Some((batch, kind, size)) => record_recycled(batch, path, kind, size),
                        None => (CleanupStatus::Recycled, "moved to Recycle Bin".into()),
                    };
                    report.results.push(CleanupResult {
                        candidate_id: candidate.id.clone(),
                        kind: candidate.kind,
                        display: candidate.display.clone(),
                        status,
                        message,
                    });
                    continue;
                }
                Ok(RemoveOutcome::PermanentlyDeleted) => {
                    report.results.push(cleaned(
                        candidate,
                        if fallback.is_some() {
                            "cross-volume fallback deleted permanently"
                        } else {
                            "deleted permanently"
                        },
                    ));
                    continue;
                }
                Err(error) => error,
            };
            if outcome.code == RemoveError::RECYCLE_REFUSED {
                report.results.push(failed(candidate, outcome.to_string()));
                continue;
            }
            if outcome.is_not_found() && self.safely_absent(path) {
                report.results.push(cleaned(candidate, "already absent"));
                continue;
            }

            // Finish the ordinary deletion strategy before considering the
            // reboot fallback: a permanent retry may still remove the item.
            let mut final_error = outcome.clone();
            let mut failure_message = outcome.to_string();
            if self.options.delete_mode == DeleteMode::RecycleBin && self.options.permanent_fallback
            {
                match self.remover.remove(path, DeleteMode::Permanent) {
                    Ok(RemoveOutcome::PermanentlyDeleted) => {
                        report.results.push(cleaned(
                            candidate,
                            "Recycle Bin failed; deleted permanently",
                        ));
                        continue;
                    }
                    Ok(RemoveOutcome::Recycled) => {
                        report
                            .results
                            .push(cleaned(candidate, "Recycle Bin failed; removed"));
                        continue;
                    }
                    Err(retry) => {
                        if retry.is_not_found() && self.safely_absent(path) {
                            report.results.push(cleaned(candidate, "already absent"));
                            continue;
                        }
                        failure_message = format!("{outcome}; permanent retry failed: {retry}");
                        final_error = retry;
                    }
                }
            }

            let result = if final_error.is_sharing_violation() {
                self.locked_result(candidate, path, &failure_message, &mut report)
            } else {
                failed(candidate, failure_message)
            };
            report.results.push(result);
        }

        for result in &mut report.results {
            if let Some(children) = included.remove(&result.candidate_id) {
                result
                    .display
                    .push_str(&format!(" (including {})", children.join(", ")));
            }
        }
        report
    }

    fn recycle_selected(
        &self,
        candidate: &JunkCandidate,
        root: &std::path::Path,
        pick: &FolderSelection,
        report: &mut CleanupReport,
        mut quarantine: Option<&mut QuarantineBatch>,
    ) {
        let Some(targets) = pick.targets(root) else {
            report.results.push(skip(
                candidate,
                "Invalid folder selection. Rescan before cleanup.",
            ));
            return;
        };
        for (path, index) in targets {
            let mut result = CleanupResult {
                candidate_id: candidate.id.clone(),
                kind: candidate.kind,
                display: path.display().to_string(),
                status: CleanupStatus::Skipped,
                message: "Path changed. Scan again before cleaning.".into(),
            };
            if self.safely_absent(&path) {
                result.status = CleanupStatus::Cleaned;
                result.message = "already absent".into();
                report.results.push(result);
                continue;
            }
            if path.starts_with(root)
                && path != root
                && crate::safety::checked_local_path(self.fs.as_ref(), &path).is_ok()
                && pick.unchanged(self.fs.as_ref(), &path, index)
            {
                let mut handled = false;
                if let Some(batch) = quarantine.as_deref_mut() {
                    let mover = self
                        .quarantine_mover
                        .as_deref()
                        .expect("a live batch always has an injected mover");
                    match batch.quarantine_attempt(mover, &path) {
                        Ok(QuarantineAttempt::Moved(_)) => {
                            result.status = CleanupStatus::Quarantined;
                            result.message = "moved to quarantine".into();
                            handled = true;
                        }
                        Ok(QuarantineAttempt::CrossVolume {
                            kind, size_bytes, ..
                        }) => {
                            match self.remover.remove(&path, DeleteMode::RecycleBin) {
                                Ok(RemoveOutcome::Recycled) => {
                                    (result.status, result.message) =
                                        record_recycled(batch, &path, kind, size_bytes);
                                }
                                Ok(RemoveOutcome::PermanentlyDeleted) => {
                                    result.status = CleanupStatus::Cleaned;
                                    result.message =
                                        "cross-volume fallback deleted permanently".into();
                                }
                                Err(error) => {
                                    if error.is_not_found() && self.safely_absent(&path) {
                                        result.status = CleanupStatus::Cleaned;
                                        result.message = "already absent".into();
                                    } else {
                                        result.status = CleanupStatus::Failed;
                                        result.message = error.to_string();
                                    }
                                }
                            }
                            handled = true;
                        }
                        Err(error) => {
                            result = self.quarantine_error(candidate, &path, &error, report);
                            result.display = path.display().to_string();
                            handled = true;
                        }
                    }
                }
                if !handled {
                    match self.remover.remove(&path, DeleteMode::RecycleBin) {
                        Ok(RemoveOutcome::Recycled) => {
                            result.status = CleanupStatus::Recycled;
                            result.message = "moved to Recycle Bin".into();
                        }
                        Ok(RemoveOutcome::PermanentlyDeleted) => {
                            result.status = CleanupStatus::Cleaned;
                            result.message = "deleted permanently".into();
                        }
                        Err(error) => {
                            if error.is_not_found() && self.safely_absent(&path) {
                                result.status = CleanupStatus::Cleaned;
                                result.message = "already absent".into();
                            } else {
                                result.status = CleanupStatus::Failed;
                                result.message = error.to_string();
                            }
                        }
                    }
                }
            } else {
                result.message = "Path changed. Stopped cleaning this folder. Scan again.".into();
                report.results.push(result);
                break;
            }
            report.results.push(result);
        }
    }

    fn quarantine_error(
        &self,
        candidate: &JunkCandidate,
        path: &std::path::Path,
        error: &QuarantineError,
        report: &mut CleanupReport,
    ) -> CleanupResult {
        if let QuarantineError::Move(QuarantineFsError::Locked(locked)) = error {
            let message = format!("{error}. Close the application and retry cleanup.");
            // Never escalate a failed hash to permanent removal. Only the
            // selected target itself can enter the opt-in reboot path.
            if locked == path {
                return self.locked_result(candidate, path, &message, report);
            }
            return failed(candidate, message);
        }
        // Access denied is not evidence of a lock.
        failed(candidate, quarantine_failure(error))
    }

    fn locked_result(
        &self,
        candidate: &JunkCandidate,
        path: &std::path::Path,
        message: &str,
        report: &mut CleanupReport,
    ) -> CleanupResult {
        report.locked_paths.push(path.to_owned());
        let Some((result, scheduled_paths)) = self.schedule_reboot(candidate, path, message) else {
            return failed(candidate, message.to_owned());
        };
        for scheduled in scheduled_paths {
            if !report.scheduled_on_reboot_paths.contains(&scheduled) {
                report.scheduled_on_reboot_paths.push(scheduled);
            }
        }
        result
    }

    /// Opt-in reboot fallback for a confirmed lock on this path.
    fn schedule_reboot(
        &self,
        candidate: &JunkCandidate,
        path: &std::path::Path,
        failure_message: &str,
    ) -> Option<(CleanupResult, Vec<PathBuf>)> {
        if !self.options.delete_on_reboot {
            return None;
        }
        let Some(deleter) = self.rebooter.as_ref() else {
            return Some((
                failed(
                    candidate,
                    format!(
                        "{failure_message}; deletion on reboot not scheduled: no scheduler configured"
                    ),
                ),
                Vec::new(),
            ));
        };
        let roots = [
            self.paths.program_files.clone(),
            self.paths.program_files_x86.clone(),
        ]
        .into_iter()
        .flatten();
        let report = RebootScheduler::new(self.fs.clone(), deleter.clone())
            .with_roots(roots)
            .schedule(path);
        if report.scheduled.is_empty() {
            if report
                .failures
                .iter()
                .any(|failure| failure.kind == RebootDeleteErrorKind::RequiresElevation)
            {
                return Some((
                    failed(
                        candidate,
                        "Locked by another process — restart RBU as Administrator to schedule removal on next reboot"
                            .into(),
                    ),
                    Vec::new(),
                ));
            }
            let reason = report
                .failures
                .first()
                .map(|failure| failure.message.clone())
                .unwrap_or_else(|| "no path could be scheduled".into());
            return Some((
                failed(
                    candidate,
                    format!("{failure_message}; deletion on reboot not scheduled: {reason}"),
                ),
                Vec::new(),
            ));
        }
        let mut message = format!(
            "locked; {} path(s) scheduled for deletion on reboot",
            report.scheduled.len()
        );
        if !report.failures.is_empty() {
            message.push_str(&format!(", {} not scheduled", report.failures.len()));
        }
        Some((
            CleanupResult {
                candidate_id: candidate.id.clone(),
                kind: candidate.kind,
                display: candidate.display.clone(),
                status: CleanupStatus::ScheduledOnReboot,
                message,
            },
            report.scheduled,
        ))
    }

    fn backup_root(&self) -> Option<PathBuf> {
        if let Some(root) = &self.options.backup_root {
            return Some(root.clone());
        }
        let base = crate::footprint::backups_root_in(self.paths.local_appdata.as_ref()?);
        Some(base.join(time::OffsetDateTime::now_utc().unix_timestamp().to_string()))
    }

    fn safely_absent(&self, path: &std::path::Path) -> bool {
        !self.fs.may_exist(path)
            && !path
                .ancestors()
                .any(|ancestor| self.fs.is_reparse_point(ancestor))
    }
}

// Called only after the shell confirmed recycling. A history failure must
// never trigger a second removal or turn that success into a failed delete.
fn record_recycled(
    batch: &mut QuarantineBatch,
    path: &std::path::Path,
    kind: QuarantineEntryKind,
    size_bytes: u64,
) -> (CleanupStatus, String) {
    let mut message =
        String::from("cross-volume: moved to Recycle Bin. Restore from the Windows Recycle Bin.");
    if let Err(error) = batch.record_recycled_snapshot(path, kind, size_bytes) {
        message.push_str(&format!(
            " Warning: quarantine history was not saved: {error}"
        ));
    }
    (CleanupStatus::Recycled, message)
}

fn quarantine_failure(error: &QuarantineError) -> String {
    match error {
        QuarantineError::Verify(_) => format!("quarantine needs review: {error}"),
        _ => format!("quarantine failed: {error}"),
    }
}

/// Create the run's batch on first use and publish its directory in the report.
fn ensure_quarantine_batch<'a>(
    slot: &'a mut Option<QuarantineBatch>,
    report: &mut CleanupReport,
    store: &QuarantineStore,
    apps: &[QuarantineApp],
) -> Result<&'a mut QuarantineBatch, String> {
    if slot.is_none() {
        let batch = store
            .create_active_batch(apps.to_vec())
            .map_err(|error| error.to_string())?;
        report.quarantine_directory = Some(batch.dir().to_path_buf());
        *slot = Some(batch);
    }
    Ok(slot.as_mut().expect("batch was just created"))
}

fn curated_key_check(
    safety: &SafetyEngine<'_>,
    reader: &dyn RegistryReader,
    app: &AppEntry,
    candidate: &JunkCandidate,
) -> Result<(), String> {
    let evidence = candidate
        .curated
        .as_ref()
        .ok_or("missing curated registry evidence")?;
    let key = candidate
        .registry_key
        .as_ref()
        .ok_or("missing curated registry key")?;
    if !evidence.family.is_key() || evidence.key != *key {
        return Err("curated registry evidence does not match the key".into());
    }
    let assessment = safety.assess_curated_registry(app, key, evidence);
    if assessment.hard_blocked {
        return Err(assessment.reasons.join("; "));
    }
    let install_key = safety.curated_install_key(app, evidence)?;
    crate::safety::verify_curated_key_live(reader, evidence, &install_key)
}

fn cleanup_path_role(candidate: &JunkCandidate) -> PathRole {
    match candidate.kind {
        JunkKind::StartMenuShortcut
        | JunkKind::DesktopShortcut
        | JunkKind::QuickLaunchShortcut
        | JunkKind::SendToShortcut => PathRole::Shortcut {
            target: candidate.target.clone(),
        },
        JunkKind::InstallDirectory => PathRole::InstallDirectory,
        JunkKind::PublisherDirectory => PathRole::PublisherDirectory,
        JunkKind::CommonFilesDirectory => PathRole::CommonFilesApp,
        JunkKind::StartMenuFolder => PathRole::StartMenuFolder,
        JunkKind::DesktopFolder => PathRole::DesktopFolder,
        JunkKind::QuickLaunchFolder => PathRole::QuickLaunchFolder,
        JunkKind::SendToFolder => PathRole::SendToFolder,
        JunkKind::GameDataDirectory => PathRole::UserGamesData,
        _ => PathRole::AppDataDirectory,
    }
}

fn contains_candidate(parent: &JunkCandidate, child: &JunkCandidate) -> bool {
    use crate::util::{is_path_child, normalize_path_key};
    parent.id != child.id
        && parent
            .path
            .as_ref()
            .zip(child.path.as_ref())
            .is_some_and(|(outer, inner)| {
                is_path_child(&normalize_path_key(inner), &normalize_path_key(outer))
            })
}

fn selection_conflict(
    candidate: &JunkCandidate,
    candidates: &[JunkCandidate],
    choices: &BTreeMap<String, CleanupChoice>,
) -> Option<String> {
    use crate::util::{normalize_path_key, path_is_within};
    let path = candidate.path.as_ref()?;
    let key = normalize_path_key(path);
    for other in candidates {
        if other.id == candidate.id {
            continue;
        }
        let Some(other_path) = &other.path else {
            continue;
        };
        let other_key = normalize_path_key(other_path);
        let inner = path_is_within(&other_key, &key);
        let outer = path_is_within(&key, &other_key);
        if (inner
            && (!matches!(choices.get(&other.id), Some(CleanupChoice::Whole))
                || matches!(choices.get(&candidate.id), Some(CleanupChoice::Only(_)))))
            || (outer && matches!(choices.get(&other.id), Some(CleanupChoice::Only(_))))
        {
            let (parent, child) = if inner {
                (path, other_path)
            } else {
                (other_path, path)
            };
            return Some(format!(
                "{} contains {}. Uncheck the outer folder and review the inner folder separately.",
                parent.display(),
                child.display()
            ));
        }
    }
    None
}

fn cleaned(candidate: &JunkCandidate, message: &str) -> CleanupResult {
    CleanupResult {
        candidate_id: candidate.id.clone(),
        kind: candidate.kind,
        display: candidate.display.clone(),
        status: CleanupStatus::Cleaned,
        message: message.into(),
    }
}

fn failed(candidate: &JunkCandidate, message: String) -> CleanupResult {
    CleanupResult {
        candidate_id: candidate.id.clone(),
        kind: candidate.kind,
        display: candidate.display.clone(),
        status: CleanupStatus::Failed,
        message,
    }
}

fn skip(candidate: &JunkCandidate, message: &str) -> CleanupResult {
    CleanupResult {
        candidate_id: candidate.id.clone(),
        kind: candidate.kind,
        display: candidate.display.clone(),
        status: CleanupStatus::Skipped,
        message: message.into(),
    }
}

#[test]
#[cfg(windows)]
fn r10_recycle_history_write_denial_preserves_shell_success() {
    use std::{fs, os::windows::fs::OpenOptionsExt};
    let temp = tempfile::tempdir().unwrap();
    let store = QuarantineStore::new(temp.path().join("quarantine"));
    let mut batch = store.create_batch(vec![]).unwrap();
    let source = temp.path().join("sample.bin");
    fs::write(&source, b"data").unwrap();
    let bin = temp.path().join("shell-owned");
    fs::rename(&source, &bin).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(batch.dir().join("manifest.json"))
        .unwrap();
    let (status, message) = record_recycled(&mut batch, &source, QuarantineEntryKind::File, 4);
    assert_eq!(status, CleanupStatus::Recycled);
    assert!(message.contains("history was not saved"));
    assert!(message.contains("Restore from the Windows Recycle Bin"));
    drop(lock);
    assert_eq!(fs::read(bin).unwrap(), b"data");
    let reopened = store.open_batch(batch.batch_id()).unwrap();
    assert!(reopened.manifest().files.is_empty());
    assert_eq!(batch.manifest(), reopened.manifest());
}
