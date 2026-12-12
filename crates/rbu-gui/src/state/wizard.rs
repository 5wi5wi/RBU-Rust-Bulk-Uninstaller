use std::collections::{BTreeMap, BTreeSet};

use rbu_core::util::{normalize_path_key, path_is_within};
use rbu_core::{
    AppEntry, CleanupStatus, ConfidenceLevel, JunkCandidate, JunkFailure, JunkKind, LockingProcess,
    QueueEvent, QueueItemStatus, QueueResult, QueueSummary, RegistryHive, SystemPaths,
    UninstallOptions,
};
use serde::{Deserialize, Serialize};

use crate::state::history::{now_seconds, RemovalOutcome, UninstallHistoryEntry};
use crate::state::settings::PersistedState;
use crate::state::sort::source_label;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WizardStep {
    #[default]
    Review,
    Options,
    Running,
    Leftovers,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WizardOptions {
    pub quiet: bool,
    pub restore_point: bool,
    pub kill_locking: bool,
    pub backup_registry: bool,
}

impl Default for WizardOptions {
    fn default() -> Self {
        Self {
            quiet: true,
            restore_point: true,
            kill_locking: false,
            backup_registry: true,
        }
    }
}

impl WizardOptions {
    pub fn uninstall_options(self) -> UninstallOptions {
        UninstallOptions {
            quiet: self.quiet,
            create_restore_point: self.restore_point,
            auto_kill_locking_processes: self.kill_locking,
            ..UninstallOptions::default()
        }
    }
}

/// The four wizard options the user can save as defaults for future runs.
///
/// One value type bridges [`WizardOptions`] and [`PersistedState`], so the
/// settings file and a new wizard session cannot drift apart about which
/// choices are remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WizardPreferences {
    pub quiet: bool,
    pub kill_locking: bool,
    pub restore_point: bool,
    pub backup_registry: bool,
}

impl Default for WizardPreferences {
    fn default() -> Self {
        Self::from_options(WizardOptions::default())
    }
}

impl WizardPreferences {
    /// Reads the saved preferences; a field missing from an older file already
    /// fell back to its built-in default during deserialization.
    pub fn from_persisted(state: &PersistedState) -> Self {
        Self {
            quiet: state.quiet,
            kill_locking: state.kill_locking,
            restore_point: state.create_restore_point,
            backup_registry: state.backup_registry,
        }
    }

    /// Mirrors the run's current choices, so a wizard toggle can be saved.
    pub fn from_options(options: WizardOptions) -> Self {
        Self {
            quiet: options.quiet,
            kill_locking: options.kill_locking,
            restore_point: options.restore_point,
            backup_registry: options.backup_registry,
        }
    }

    /// The options a new uninstall session starts with.
    pub fn options(self) -> WizardOptions {
        WizardOptions {
            quiet: self.quiet,
            kill_locking: self.kill_locking,
            restore_point: self.restore_point,
            backup_registry: self.backup_registry,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentPrompt {
    pub app_id: String,
    pub processes: Vec<LockingProcess>,
    pub timeout_ms: u64,
}

pub struct WizardState {
    pub open: bool,
    pub step: WizardStep,
    pub apps: Vec<AppEntry>,
    pub options: WizardOptions,
    pub log: Vec<String>,
    pub results: Vec<QueueResult>,
    skipped: Vec<QueueResult>,
    pub total: usize,
    pub finished: usize,
    pub consent: Option<ConsentPrompt>,
    pub leftovers: Vec<JunkCandidate>,
    pub leftover_failures: Vec<JunkFailure>,
    pub leftover_selected: BTreeSet<String>,
    pub leftover_scanning: bool,
    pub cleanup: Option<rbu_core::CleanupReport>,
    pub cleanup_pending: bool,
    pub aborted: bool,
    pub error: Option<String>,
    /// At least one uninstall or leftover cleanup succeeded.
    pub did_modify_apps: bool,
    /// The finished run was already appended to the Uninstall History log.
    history_recorded: bool,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            open: false,
            step: WizardStep::Review,
            apps: Vec::new(),
            options: WizardOptions::default(),
            log: Vec::new(),
            results: Vec::new(),
            skipped: Vec::new(),
            total: 0,
            finished: 0,
            consent: None,
            leftovers: Vec::new(),
            leftover_failures: Vec::new(),
            leftover_selected: BTreeSet::new(),
            leftover_scanning: false,
            cleanup: None,
            cleanup_pending: false,
            aborted: false,
            error: None,
            did_modify_apps: false,
            history_recorded: false,
        }
    }
}

impl WizardState {
    pub fn open(&mut self, apps: Vec<AppEntry>) {
        self.open_with_options(apps, WizardOptions::default());
    }

    /// Opens a fresh run with the Safety defaults seeded from the saved
    /// preferences. This only supplies the starting values: a per-run choice
    /// applied afterwards — including one restored from an elevation restart
    /// snapshot — still wins over the seed.
    pub fn open_with_options(&mut self, apps: Vec<AppEntry>, options: WizardOptions) {
        if apps.is_empty() {
            return;
        }
        self.open = true;
        self.step = WizardStep::Review;
        self.apps = apps;
        self.options = options;
        self.log.clear();
        self.results.clear();
        self.skipped.clear();
        self.total = 0;
        self.finished = 0;
        self.consent = None;
        self.leftovers.clear();
        self.leftover_failures.clear();
        self.leftover_selected.clear();
        self.leftover_scanning = false;
        self.cleanup = None;
        self.cleanup_pending = false;
        self.aborted = false;
        self.error = None;
        self.did_modify_apps = false;
        self.history_recorded = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.consent = None;
    }

    /// True when the wizard closed after changing apps and no background step still runs.
    pub fn should_rescan(&self) -> bool {
        !self.open && self.did_modify_apps && !self.leftover_scanning && !self.cleanup_pending
    }

    pub fn is_active(&self) -> bool {
        self.open
    }

    /// A background step whose progress only the wizard's own frames show.
    ///
    /// Everything else arrives as a worker event, and each event requests its
    /// own repaint, so an open but idle wizard must not hold a frame timer.
    pub fn is_busy(&self) -> bool {
        self.leftover_scanning || self.cleanup_pending
    }

    pub fn failed_results(&self) -> impl Iterator<Item = &QueueResult> {
        self.results.iter().filter(|result| {
            matches!(
                result.status,
                QueueItemStatus::Failed | QueueItemStatus::TimedOut | QueueItemStatus::Skipped
            )
        })
    }

    pub fn succeeded_count(&self) -> usize {
        self.results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    QueueItemStatus::Succeeded | QueueItemStatus::RebootRequired
                )
            })
            .count()
    }

    pub fn has_failures(&self) -> bool {
        self.failed_results().next().is_some()
    }

    pub fn queue_finished(&self) -> bool {
        self.total > 0 && self.finished >= self.total
    }

    /// Queued apps whose uninstaller is dead, in queue order.
    pub fn dead_registry_queued_ids(&self, dead: &BTreeSet<String>) -> Vec<String> {
        self.apps
            .iter()
            .filter(|app| dead.contains(&app.id))
            .map(|app| app.id.clone())
            .collect()
    }

    /// Failed or skipped apps that can be cleaned up as dead registry entries.
    pub fn dead_registry_failed_ids(&self, dead: &BTreeSet<String>) -> Vec<String> {
        let mut ids: Vec<String> = self
            .results
            .iter()
            .chain(self.skipped.iter())
            .filter(|result| {
                matches!(
                    result.status,
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut | QueueItemStatus::Skipped
                )
            })
            .map(|result| result.app_id.clone())
            .filter(|id| dead.contains(id))
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn remove_app(&mut self, index: usize) {
        if index < self.apps.len() {
            self.apps.remove(index);
        }
    }

    pub fn begin_options(&mut self) {
        if !self.apps.is_empty() {
            self.step = WizardStep::Options;
        }
    }

    pub fn back_to_review(&mut self) {
        self.step = WizardStep::Review;
    }

    pub fn start(&mut self) -> Vec<String> {
        self.step = WizardStep::Running;
        self.total = self.apps.len();
        self.finished = 0;
        self.results.clear();
        self.skipped.clear();
        self.log.clear();
        self.aborted = false;
        self.error = None;
        self.log
            .push(format!("Starting {} uninstall(s)", self.apps.len()));
        self.apps.iter().map(|app| app.id.clone()).collect()
    }

    pub fn apply_event(&mut self, event: QueueEvent) {
        match event {
            QueueEvent::Started { total, dry_run } => {
                self.total = total;
                self.step = WizardStep::Running;
                self.log.push(if dry_run {
                    format!("Dry run started for {total} app(s)")
                } else {
                    format!("Queue started with {total} app(s)")
                });
            }
            QueueEvent::RestorePointCreating => self.log.push("Creating restore point".into()),
            QueueEvent::RestorePointCreated => self.log.push("Restore point created".into()),
            QueueEvent::RestorePointFailed { message } => {
                self.log.push(format!("Restore point failed: {message}"));
            }
            QueueEvent::AppStarted {
                app_id,
                display_name,
                attempt,
                command,
            } => {
                let _ = app_id;
                self.log.push(format!(
                    "Starting {display_name} (attempt {attempt}): {command}"
                ));
            }
            QueueEvent::AppRetrying {
                app_id: _,
                attempt,
                exit_code,
                delay_ms,
                reason,
            } => self.log.push(format!(
                "Retry {attempt} in {delay_ms} ms after exit {exit_code:?}: {reason}"
            )),
            QueueEvent::AppAwaitingKillConsent {
                app_id,
                processes,
                timeout_ms,
            } => {
                self.consent = Some(ConsentPrompt {
                    app_id,
                    processes,
                    timeout_ms,
                });
            }
            QueueEvent::AppKillingProcesses { app_id, processes } => {
                if self
                    .consent
                    .as_ref()
                    .is_some_and(|prompt| prompt.app_id == app_id)
                {
                    self.consent = None;
                }
                self.log.push(format!(
                    "Ending {} locking process(es) for {}",
                    processes.len(),
                    app_id
                ));
            }
            QueueEvent::AppFinished { result } => {
                if self
                    .consent
                    .as_ref()
                    .is_some_and(|prompt| prompt.app_id == result.app_id)
                {
                    self.consent = None;
                }
                self.finished = self.finished.saturating_add(1);
                self.log.push(format!(
                    "{}: {:?}{}",
                    result.display_name,
                    result.status,
                    result
                        .message
                        .as_deref()
                        .map(|message| format!(" ({message})"))
                        .unwrap_or_default()
                ));
                self.results.push(result);
            }
            QueueEvent::AppSkipped { app_id, reason } => {
                if self
                    .consent
                    .as_ref()
                    .is_some_and(|prompt| prompt.app_id == app_id)
                {
                    self.consent = None;
                }
                self.finished = self.finished.saturating_add(1);
                let (display_name, installer_type) = self
                    .apps
                    .iter()
                    .find(|app| app.id == app_id)
                    .map(|app| (app.display_name.clone(), app.installer_type))
                    .unwrap_or((app_id.clone(), rbu_core::InstallerType::default()));
                let mut result = QueueResult::new(
                    app_id.clone(),
                    display_name,
                    installer_type,
                    QueueItemStatus::Skipped,
                );
                result.message = Some(reason.clone());
                self.skipped.push(result);
                self.log.push(format!("Skipped {app_id}: {reason}"));
            }
            QueueEvent::QueueAborted { reason } => {
                self.aborted = true;
                self.log.push(format!("Queue aborted: {reason}"));
            }
            QueueEvent::Finished { summary } => {
                let succeeded = summary.succeeded();
                let reboot_required = summary.reboot_required();
                let failed = summary.failed();
                let skipped = summary.skipped();
                self.results = summary.results;
                for result in self.skipped.drain(..) {
                    if !self
                        .results
                        .iter()
                        .any(|existing| existing.app_id == result.app_id)
                    {
                        self.results.push(result);
                    }
                }
                self.did_modify_apps |= succeeded > 0;
                self.aborted = summary.aborted;
                self.finished = self.results.len();
                self.consent = None;
                self.log.push(format!(
                    "Finished: {succeeded} succeeded, {reboot_required} reboot required, {failed} failed, {skipped} skipped"
                ));
            }
        }
    }

    pub fn on_leftover_scanning(&mut self) {
        if !self.has_failures() {
            self.step = WizardStep::Leftovers;
        }
        self.leftover_scanning = true;
        self.leftovers.clear();
        self.leftover_selected.clear();
        self.leftover_failures.clear();
    }

    pub fn on_leftovers(&mut self, leftovers: Vec<JunkCandidate>, failures: Vec<JunkFailure>) {
        if !self.has_failures() {
            self.step = WizardStep::Leftovers;
        }
        self.leftover_scanning = false;
        self.leftover_selected = leftovers
            .iter()
            .filter(|candidate| candidate.selected_by_default && is_selectable(candidate))
            .map(|candidate| candidate.id.clone())
            .collect();
        self.leftovers = leftovers;
        self.leftover_failures = failures;
    }

    pub fn on_leftover_failure(&mut self, message: String) {
        self.leftover_scanning = false;
        self.error = Some(message);
        self.step = WizardStep::Done;
    }

    pub fn on_cleanup(&mut self, report: rbu_core::CleanupReport) {
        self.cleanup_pending = false;
        self.did_modify_apps |= report.results.iter().any(|result| {
            matches!(
                result.status,
                CleanupStatus::Cleaned | CleanupStatus::Recycled
            )
        });
        self.cleanup = Some(report);
        self.step = WizardStep::Done;
    }

    pub fn on_cleanup_failure(&mut self, message: String) {
        self.cleanup_pending = false;
        self.error = Some(message);
    }

    /// History entries for the run that just ended, exactly once.
    ///
    /// Empty while the wizard is open before the Done screen, and while a
    /// leftover scan or cleanup it started is still reporting, so the recorded
    /// byte totals include the leftovers that were actually deleted.
    pub fn take_history(&mut self) -> Vec<UninstallHistoryEntry> {
        let terminal = !self.open || self.step == WizardStep::Done;
        if !terminal
            || self.history_recorded
            || self.leftover_scanning
            || self.cleanup_pending
            || self.results.is_empty()
        {
            return Vec::new();
        }
        self.history_recorded = true;

        // Attribute deleted leftover bytes to the apps that own each candidate.
        // A shared candidate splits its size evenly so the sum stays accurate.
        let mut leftover_bytes: BTreeMap<String, u64> = BTreeMap::new();
        let mut partial: BTreeSet<String> = BTreeSet::new();
        if let Some(report) = &self.cleanup {
            for result in &report.results {
                let Some(candidate) = self
                    .leftovers
                    .iter()
                    .find(|candidate| candidate.id == result.candidate_id)
                else {
                    continue;
                };
                match result.status {
                    CleanupStatus::Cleaned | CleanupStatus::Recycled => {
                        let bytes = candidate.size_bytes.unwrap_or(0);
                        let owners = candidate.app_ids.len().max(1) as u64;
                        for (index, app_id) in candidate.app_ids.iter().enumerate() {
                            let share = bytes / owners + u64::from((index as u64) < bytes % owners);
                            *leftover_bytes.entry(app_id.clone()).or_default() += share;
                        }
                    }
                    CleanupStatus::Failed => partial.extend(candidate.app_ids.iter().cloned()),
                    CleanupStatus::Skipped | CleanupStatus::DryRun => {}
                }
            }
        }

        let timestamp = now_seconds();
        self.results
            .iter()
            .filter_map(|result| {
                let app = self.apps.iter().find(|app| app.id == result.app_id);
                let (outcome, reclaimed_bytes) = match result.status {
                    QueueItemStatus::Succeeded | QueueItemStatus::RebootRequired => {
                        let estimated = app.and_then(|app| app.estimated_size_bytes).unwrap_or(0);
                        let leftovers = leftover_bytes
                            .get(&result.app_id)
                            .copied()
                            .unwrap_or_default();
                        let outcome = if partial.contains(&result.app_id) {
                            RemovalOutcome::PartialCleanup
                        } else {
                            RemovalOutcome::Uninstalled
                        };
                        (outcome, estimated.saturating_add(leftovers))
                    }
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut => {
                        (RemovalOutcome::Failed, 0)
                    }
                    _ => return None,
                };
                Some(UninstallHistoryEntry {
                    timestamp,
                    display_name: result.display_name.clone(),
                    publisher: app.and_then(|app| app.publisher.clone()),
                    version: app.and_then(|app| app.version.clone()),
                    source: app.map_or_else(
                        || "Unknown".to_owned(),
                        |app| source_label(app.source).to_owned(),
                    ),
                    reclaimed_bytes,
                    outcome,
                })
            })
            .collect()
    }

    pub fn groups(&self) -> Vec<(ConfidenceLevel, Vec<usize>)> {
        [
            ConfidenceLevel::VeryGood,
            ConfidenceLevel::Good,
            ConfidenceLevel::Questionable,
            ConfidenceLevel::Bad,
        ]
        .into_iter()
        .filter_map(|level| {
            let indices: Vec<usize> = self
                .leftovers
                .iter()
                .enumerate()
                .filter(|(_, candidate)| candidate.confidence == level)
                .map(|(index, _)| index)
                .collect();
            if indices.is_empty() {
                None
            } else {
                Some((level, indices))
            }
        })
        .collect()
    }

    pub fn toggle_leftover(&mut self, id: &str) {
        if self.leftover_selected.contains(id) {
            self.leftover_selected.remove(id);
        } else {
            self.leftover_selected.insert(id.to_owned());
        }
    }

    pub fn select_safe_leftovers(&mut self) {
        self.leftover_selected = self
            .leftovers
            .iter()
            .filter(|candidate| is_selectable(candidate))
            .map(|candidate| candidate.id.clone())
            .collect();
    }

    pub fn clear_leftovers(&mut self) {
        self.leftover_selected.clear();
    }

    pub fn cleanup_candidates(&self, backup_registry: bool) -> Vec<JunkCandidate> {
        self.leftovers
            .iter()
            .filter(|candidate| self.leftover_selected.contains(&candidate.id))
            .filter(|candidate| is_selectable(candidate))
            .filter(|candidate| backup_registry || !candidate.kind.is_registry())
            .cloned()
            .collect()
    }
}

pub fn is_selectable(candidate: &JunkCandidate) -> bool {
    !candidate.manual_only && candidate.confidence != ConfidenceLevel::Bad
}

pub fn is_machine_wide(app: &AppEntry) -> bool {
    if app
        .registry_key
        .as_ref()
        .is_some_and(|key| key.hive == RegistryHive::Hklm)
    {
        return true;
    }
    let Some(location) = app.install_location.as_deref() else {
        return false;
    };
    let location = normalize_path_key(location);
    let paths = SystemPaths::detect();
    [paths.program_files, paths.program_files_x86]
        .into_iter()
        .flatten()
        .any(|root| path_is_within(&location, &normalize_path_key(&root)))
}

pub fn leftover_scan_inputs(
    summary: &QueueSummary,
    all_apps: &[AppEntry],
) -> (Vec<AppEntry>, Vec<AppEntry>) {
    let succeeded: BTreeSet<&str> = summary
        .results
        .iter()
        .filter(|result| {
            matches!(
                result.status,
                QueueItemStatus::Succeeded | QueueItemStatus::RebootRequired
            )
        })
        .map(|result| result.app_id.as_str())
        .collect();
    let uninstalled = all_apps
        .iter()
        .filter(|app| succeeded.contains(app.id.as_str()))
        .cloned()
        .collect();
    let remaining = all_apps
        .iter()
        .filter(|app| !succeeded.contains(app.id.as_str()))
        .cloned()
        .collect();
    (uninstalled, remaining)
}

pub fn sample_candidate(
    id: &str,
    kind: JunkKind,
    confidence: ConfidenceLevel,
    manual_only: bool,
) -> JunkCandidate {
    JunkCandidate {
        id: id.into(),
        app_ids: vec!["app".into()],
        kind,
        path: None,
        registry_key: None,
        target: None,
        display: id.into(),
        size_bytes: None,
        confidence,
        reasons: Vec::new(),
        selected_by_default: true,
        manual_only,
        reparse_point: false,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{
        is_machine_wide, is_selectable, leftover_scan_inputs, sample_candidate, PersistedState,
        WizardOptions, WizardPreferences, WizardState, WizardStep,
    };
    use crate::state::history::RemovalOutcome;
    use rbu_core::{
        AppEntry, AppSource, CleanupReport, CleanupResult, CleanupStatus, ConfidenceLevel,
        InstallerType, JunkKind, QueueEvent, QueueItemStatus, QueueResult, QueueSummary,
        RegistryHive, RegistryKey, RegistryView, SystemPaths,
    };

    fn app(id: &str) -> AppEntry {
        AppEntry::new(id, id, AppSource::Registry)
    }

    fn result(id: &str, status: QueueItemStatus) -> QueueResult {
        QueueResult {
            app_id: id.into(),
            display_name: id.into(),
            installer_type: InstallerType::Unknown,
            status,
            exit_code: None,
            attempts: 1,
            message: None,
        }
    }

    #[test]
    fn wizard_requires_apps_and_advances() {
        let mut wizard = WizardState::default();
        wizard.open(Vec::new());
        assert!(!wizard.open);
        wizard.open(vec![app("a")]);
        assert_eq!(wizard.step, WizardStep::Review);
        wizard.begin_options();
        assert_eq!(wizard.step, WizardStep::Options);
        assert_eq!(wizard.start(), vec!["a".to_string()]);
        assert_eq!(wizard.step, WizardStep::Running);
    }

    #[test]
    fn new_run_inherits_the_saved_restore_point_preference() {
        for preference in [true, false] {
            let mut wizard = WizardState::default();
            wizard.open_with_options(
                vec![app("a")],
                WizardOptions {
                    restore_point: preference,
                    ..WizardOptions::default()
                },
            );
            assert_eq!(
                wizard.options.restore_point, preference,
                "the saved preference seeds a new run"
            );
            // Only the seeded choice changes; the other Safety defaults stay put.
            assert!(wizard.options.backup_registry);
            assert!(wizard.options.quiet);
        }
    }

    #[test]
    fn new_run_inherits_the_saved_kill_locking_preference() {
        for preference in [true, false] {
            let mut wizard = WizardState::default();
            wizard.open_with_options(
                vec![app("a")],
                WizardOptions {
                    kill_locking: preference,
                    ..WizardOptions::default()
                },
            );
            assert_eq!(
                wizard.options.kill_locking, preference,
                "the saved preference seeds a new run"
            );
            // Unrelated defaults stay untouched.
            assert!(wizard.options.restore_point);
            assert!(wizard.options.backup_registry);
        }
    }

    #[test]
    fn new_run_inherits_all_four_saved_preferences() {
        for preference in [true, false] {
            let prefs = WizardPreferences {
                quiet: preference,
                kill_locking: !preference,
                restore_point: preference,
                backup_registry: !preference,
            };
            let mut wizard = WizardState::default();
            wizard.open_with_options(vec![app("a")], prefs.options());
            assert_eq!(wizard.options, prefs.options());
            assert_eq!(wizard.options.quiet, preference);
            assert_eq!(wizard.options.kill_locking, !preference);
            assert_eq!(wizard.options.restore_point, preference);
            assert_eq!(wizard.options.backup_registry, !preference);
        }
    }

    #[test]
    fn wizard_preferences_round_trip_through_persisted_state() {
        let prefs = WizardPreferences {
            quiet: false,
            kill_locking: true,
            restore_point: false,
            backup_registry: false,
        };
        let state = PersistedState {
            quiet: prefs.quiet,
            kill_locking: prefs.kill_locking,
            create_restore_point: prefs.restore_point,
            backup_registry: prefs.backup_registry,
            ..PersistedState::default()
        };
        assert_eq!(WizardPreferences::from_persisted(&state), prefs);
        assert_eq!(WizardPreferences::from_options(prefs.options()), prefs);
        assert_eq!(
            WizardPreferences::default(),
            WizardPreferences::from_options(WizardOptions::default())
        );
        assert_eq!(
            WizardPreferences::default().options(),
            WizardOptions::default()
        );
    }

    #[test]
    fn plain_open_keeps_the_built_in_defaults() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        assert_eq!(wizard.options, WizardOptions::default());
        assert!(wizard.options.restore_point);
        assert!(!wizard.options.kill_locking);
        assert!(wizard.options.backup_registry);
    }

    #[test]
    fn leftover_scan_only_uses_successful_apps() {
        let all = vec![app("ok"), app("reboot"), app("failed"), app("skipped")];
        let summary = QueueSummary {
            results: vec![
                result("ok", QueueItemStatus::Succeeded),
                result("reboot", QueueItemStatus::RebootRequired),
                result("failed", QueueItemStatus::Failed),
                result("skipped", QueueItemStatus::Skipped),
            ],
            aborted: false,
        };
        let (uninstalled, remaining) = leftover_scan_inputs(&summary, &all);
        assert_eq!(
            uninstalled
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            vec!["ok", "reboot"]
        );
        assert_eq!(remaining.len(), 2);
    }

    #[test]
    fn backup_off_keeps_registry_candidates() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        wizard.on_leftovers(
            vec![
                sample_candidate(
                    "file",
                    JunkKind::InstallDirectory,
                    ConfidenceLevel::Good,
                    false,
                ),
                sample_candidate(
                    "reg",
                    JunkKind::UninstallRegistryKey,
                    ConfidenceLevel::Good,
                    false,
                ),
            ],
            Vec::new(),
        );
        wizard.select_safe_leftovers();
        assert_eq!(wizard.cleanup_candidates(false).len(), 1);
        assert_eq!(wizard.cleanup_candidates(true).len(), 2);
    }

    #[test]
    fn manual_and_bad_candidates_are_not_selectable() {
        assert!(!is_selectable(&sample_candidate(
            "task",
            JunkKind::ScheduledTask,
            ConfidenceLevel::VeryGood,
            true
        )));
        assert!(!is_selectable(&sample_candidate(
            "bad",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Bad,
            false
        )));
    }

    #[test]
    fn rescan_only_after_closing_a_wizard_that_changed_apps() {
        let mut changed = WizardState::default();
        changed.open(vec![app("ok")]);
        changed.start();
        changed.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("ok", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        assert!(!changed.should_rescan(), "still open");
        changed.close();
        assert!(changed.should_rescan());

        let mut all_failed = WizardState::default();
        all_failed.open(vec![app("bad")]);
        all_failed.start();
        all_failed.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("bad", QueueItemStatus::Failed)],
                aborted: true,
            },
        });
        all_failed.close();
        assert!(!all_failed.should_rescan());

        let mut cancelled = WizardState::default();
        cancelled.open(vec![app("later")]);
        cancelled.close();
        assert!(!cancelled.should_rescan());
    }

    #[test]
    fn rescan_waits_for_leftover_scan_and_cleanup() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("ok")]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("ok", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        wizard.close();
        wizard.leftover_scanning = true;
        assert!(!wizard.should_rescan());
        wizard.on_leftovers(Vec::new(), Vec::new());
        assert!(wizard.should_rescan());

        let mut cleanup = WizardState::default();
        cleanup.open(vec![app("ok")]);
        cleanup.close();
        cleanup.cleanup_pending = true;
        assert!(!cleanup.should_rescan());
        cleanup.on_cleanup(CleanupReport {
            results: vec![CleanupResult {
                candidate_id: "c".into(),
                kind: JunkKind::InstallDirectory,
                display: "c".into(),
                status: CleanupStatus::Cleaned,
                message: String::new(),
            }],
            backup_directory: None,
            aborted: false,
        });
        assert!(cleanup.should_rescan());
    }

    #[test]
    fn finished_event_sets_summary() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("a", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        assert_eq!(wizard.results.len(), 1);
        assert_eq!(wizard.finished, 1);
    }

    #[test]
    fn history_records_each_finished_run_once() {
        let mut ok = app("ok");
        ok.publisher = Some("Publisher".into());
        ok.version = Some("2.0".into());
        ok.estimated_size_bytes = Some(4_096);
        let mut failed = app("bad");
        failed.estimated_size_bytes = Some(9_999);

        let mut wizard = WizardState::default();
        wizard.open(vec![ok, failed]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![
                    result("ok", QueueItemStatus::Succeeded),
                    result("bad", QueueItemStatus::Failed),
                ],
                aborted: false,
            },
        });

        assert!(
            wizard.take_history().is_empty(),
            "an open wizard has not finished"
        );

        wizard.close();
        let entries = wizard.take_history();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].display_name, "ok");
        assert_eq!(entries[0].outcome, RemovalOutcome::Uninstalled);
        assert_eq!(entries[0].reclaimed_bytes, 4_096);
        assert_eq!(entries[0].publisher.as_deref(), Some("Publisher"));
        assert_eq!(entries[0].version.as_deref(), Some("2.0"));
        assert_eq!(entries[0].source, "Registry");
        assert!(entries[0].timestamp > 0);
        assert_eq!(entries[1].outcome, RemovalOutcome::Failed);
        assert_eq!(entries[1].reclaimed_bytes, 0);

        assert!(
            wizard.take_history().is_empty(),
            "the same run is never recorded twice"
        );
        wizard.open(vec![app("next")]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("next", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        wizard.close();
        assert_eq!(wizard.take_history().len(), 1, "a new run records again");
    }

    #[test]
    fn history_adds_deleted_leftover_bytes() {
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(1_000);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("app", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        wizard.close();

        let mut candidate = sample_candidate(
            "file",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
        );
        candidate.size_bytes = Some(500);
        wizard.on_leftovers(vec![candidate], Vec::new());
        wizard.on_cleanup(CleanupReport {
            results: vec![CleanupResult {
                candidate_id: "file".into(),
                kind: JunkKind::InstallDirectory,
                display: "file".into(),
                status: CleanupStatus::Cleaned,
                message: String::new(),
            }],
            backup_directory: None,
            aborted: false,
        });

        let entries = wizard.take_history();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].reclaimed_bytes, 1_500);
        assert_eq!(entries[0].outcome, RemovalOutcome::Uninstalled);
    }

    #[test]
    fn history_records_at_the_done_step_without_closing() {
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(2_048);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("app", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        wizard.on_leftovers(Vec::new(), Vec::new());
        wizard.on_cleanup(CleanupReport::default());
        assert_eq!(wizard.step, WizardStep::Done);
        assert!(wizard.open, "the Done screen is still open");

        let entries = wizard.take_history();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].reclaimed_bytes, 2_048);
        assert_eq!(entries[0].outcome, RemovalOutcome::Uninstalled);
    }

    #[test]
    fn history_marks_a_failed_leftover_cleanup_as_partial() {
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(750);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![result("app", QueueItemStatus::Succeeded)],
                aborted: false,
            },
        });
        wizard.close();

        let mut candidate = sample_candidate(
            "file",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
        );
        candidate.size_bytes = Some(500);
        wizard.on_leftovers(vec![candidate], Vec::new());
        wizard.on_cleanup(CleanupReport {
            results: vec![CleanupResult {
                candidate_id: "file".into(),
                kind: JunkKind::InstallDirectory,
                display: "file".into(),
                status: CleanupStatus::Failed,
                message: "access denied".into(),
            }],
            backup_directory: None,
            aborted: false,
        });

        let entries = wizard.take_history();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(entries[0].reclaimed_bytes, 750);
    }

    #[test]
    fn failures_stay_on_progress_and_keep_scan_results() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("failed"), app("ok")]);
        wizard.start();
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: vec![
                    result("failed", QueueItemStatus::Failed),
                    result("ok", QueueItemStatus::Succeeded),
                ],
                aborted: false,
            },
        });
        assert_eq!(wizard.step, WizardStep::Running);
        assert!(wizard.has_failures());
        assert_eq!(wizard.succeeded_count(), 1);

        wizard.on_leftover_scanning();
        assert_eq!(wizard.step, WizardStep::Running);
        wizard.on_leftovers(
            vec![sample_candidate(
                "file",
                JunkKind::InstallDirectory,
                ConfidenceLevel::Good,
                false,
            )],
            Vec::new(),
        );
        assert_eq!(wizard.step, WizardStep::Running);
        assert_eq!(wizard.leftovers.len(), 1);
    }

    #[test]
    fn machine_wide_uses_hklm_or_program_files() {
        let mut hklm = app("hklm");
        hklm.registry_key = Some(RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Demo",
        ));
        assert!(is_machine_wide(&hklm));

        let mut hkcu = app("hkcu");
        hkcu.registry_key = Some(RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Demo",
        ));
        hkcu.install_location = Some(PathBuf::from(r"C:\Users\demo\AppData\Local\Demo"));
        assert!(!is_machine_wide(&hkcu));

        let mut program_files = app("program-files");
        let root = SystemPaths::detect().program_files.unwrap();
        program_files.install_location = Some(root.join("Demo"));
        assert!(is_machine_wide(&program_files));
    }

    #[test]
    fn options_map_to_core_options() {
        let options = WizardOptions {
            quiet: false,
            restore_point: false,
            kill_locking: true,
            backup_registry: false,
        };
        let mapped = options.uninstall_options();
        assert!(!mapped.quiet);
        assert!(!mapped.create_restore_point);
        assert!(mapped.auto_kill_locking_processes);
    }

    #[test]
    fn finished_run_gates_controls_and_preserves_skips() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("gone")]);
        assert!(!wizard.queue_finished());
        wizard.start();
        assert!(!wizard.queue_finished());
        wizard.apply_event(QueueEvent::AppSkipped {
            app_id: "gone".into(),
            reason: "uninstaller executable missing".into(),
        });
        assert!(wizard.queue_finished());
        assert!(wizard.failed_results().next().is_none());
        wizard.apply_event(QueueEvent::Finished {
            summary: QueueSummary {
                results: Vec::new(),
                aborted: false,
            },
        });
        assert_eq!(wizard.results.len(), 1);
        assert_eq!(wizard.results[0].status, QueueItemStatus::Skipped);
        assert_eq!(
            wizard.results[0].message.as_deref(),
            Some("uninstaller executable missing")
        );
        assert!(wizard.has_failures());
    }

    #[test]
    fn dead_registry_helpers_intersect_wizard_items() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a"), app("b"), app("c")]);
        let dead: std::collections::BTreeSet<String> =
            ["a", "c"].into_iter().map(String::from).collect();
        assert_eq!(wizard.dead_registry_queued_ids(&dead), vec!["a", "c"]);
        wizard.start();
        wizard.apply_event(QueueEvent::AppFinished {
            result: result("a", QueueItemStatus::Failed),
        });
        wizard.apply_event(QueueEvent::AppFinished {
            result: result("b", QueueItemStatus::Succeeded),
        });
        wizard.apply_event(QueueEvent::AppSkipped {
            app_id: "c".into(),
            reason: "uninstaller executable missing".into(),
        });
        assert_eq!(wizard.dead_registry_failed_ids(&dead), vec!["a", "c"]);
        let only_c: std::collections::BTreeSet<String> =
            ["c"].into_iter().map(String::from).collect();
        assert_eq!(wizard.dead_registry_failed_ids(&only_c), vec!["c"]);
    }
}
