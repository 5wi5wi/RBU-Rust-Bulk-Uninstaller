use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use rbu_core::util::{normalize_path_key, path_is_within};
use rbu_core::{
    AppEntry, CleanupStatus, ConfidenceLevel, JunkCandidate, JunkFailure, JunkKind, JunkScanDepth,
    LockingProcess, QueueEvent, QueueItemStatus, QueueResult, QueueSummary, RegistryHive,
    StartupScope, SystemPaths, UninstallOptions,
};
use serde::{Deserialize, Serialize};

use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::history::{now_seconds, RemovalOutcome, UninstallHistoryEntry};
use crate::state::settings::PersistedState;
use crate::state::sort::source_label;

const MANUAL_RETRY_LIMIT: u32 = 3;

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

/// How a run removes the selected applications.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UninstallMode {
    /// Run the vendor/MSI/Store uninstaller normally.
    #[default]
    Native,
    /// Skip the vendor uninstaller and go straight to leftover scanning/cleanup.
    Force,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WizardOptions {
    pub mode: UninstallMode,
    pub quiet: bool,
    pub restore_point: bool,
    pub kill_locking: bool,
    pub backup_registry: bool,
    /// Parallel non-MSI workers; MSI installers always run serially.
    pub parallel_non_msi: usize,
    /// Optional pre-uninstall hook command captured from settings at run start.
    pub pre_uninstall_command: String,
    /// Optional post-uninstall hook command captured from settings at run start.
    pub post_uninstall_command: String,
    /// Per-app silent flags captured when the run opened, so the Review step,
    /// the queue and a resumed session all see the same overrides.
    pub quiet_overrides: BTreeMap<String, String>,
    /// How broadly the post-uninstall and rescan leftover passes search.
    pub junk_scan_depth: JunkScanDepth,
    /// Keep cleaned leftovers in a restorable quarantine batch; false uses the
    /// legacy Recycle Bin disposal. Captured from the saved preference.
    pub quarantine_leftovers: bool,
}

impl Default for WizardOptions {
    fn default() -> Self {
        Self {
            mode: UninstallMode::Native,
            quiet: true,
            restore_point: true,
            kill_locking: false,
            backup_registry: true,
            parallel_non_msi: 1,
            pre_uninstall_command: String::new(),
            post_uninstall_command: String::new(),
            quiet_overrides: BTreeMap::new(),
            junk_scan_depth: JunkScanDepth::Moderate,
            quarantine_leftovers: true,
        }
    }
}

impl WizardOptions {
    pub fn needs_command_review(&self) -> bool {
        !self.pre_uninstall_command.trim().is_empty()
            || !self.post_uninstall_command.trim().is_empty()
            || (self.mode != UninstallMode::Force && self.quiet && !self.quiet_overrides.is_empty())
    }

    pub fn uninstall_options(&self) -> UninstallOptions {
        UninstallOptions {
            quiet: self.quiet,
            create_restore_point: self.restore_point,
            auto_kill_locking_processes: self.mode != UninstallMode::Force && self.kill_locking,
            quiet_overrides: self.quiet_overrides.clone(),
            parallel_non_msi: self.parallel_non_msi.clamp(1, 4),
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
    pub junk_scan_depth: JunkScanDepth,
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
            junk_scan_depth: state.junk_scan_depth,
        }
    }

    /// Mirrors the run's current choices, so a wizard toggle can be saved.
    pub fn from_options(options: WizardOptions) -> Self {
        Self {
            quiet: options.quiet,
            kill_locking: options.kill_locking,
            restore_point: options.restore_point,
            backup_registry: options.backup_registry,
            junk_scan_depth: options.junk_scan_depth,
        }
    }

    /// The options a new uninstall session starts with.
    pub fn options(self) -> WizardOptions {
        WizardOptions {
            mode: UninstallMode::Native,
            quiet: self.quiet,
            kill_locking: self.kill_locking,
            restore_point: self.restore_point,
            backup_registry: self.backup_registry,
            parallel_non_msi: 1,
            pre_uninstall_command: String::new(),
            post_uninstall_command: String::new(),
            quiet_overrides: BTreeMap::new(),
            junk_scan_depth: self.junk_scan_depth,
            quarantine_leftovers: true,
        }
    }

    /// Applies only the four saved preferences to an in-flight run, preserving
    /// `quiet_overrides` and every other option the run already carries.
    pub fn apply_to(self, options: &mut WizardOptions) {
        options.quiet = self.quiet;
        options.kill_locking = options.mode != UninstallMode::Force && self.kill_locking;
        options.restore_point = self.restore_point;
        options.backup_registry = self.backup_registry;
        options.junk_scan_depth = self.junk_scan_depth;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentPrompt {
    pub request_id: u64,
    pub app_id: String,
    pub display_name: String,
    pub processes: Vec<LockingProcess>,
    pub timeout_ms: u64,
    /// When the prompt was raised, so the modal can count down real remaining
    /// time instead of re-printing the configured total.
    pub requested_at: std::time::Instant,
}

impl ConsentPrompt {
    /// Whole seconds left before the queue stops waiting, rounded up so the
    /// final second still reads as 1.
    pub fn remaining_seconds(&self, now: std::time::Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.requested_at);
        let timeout = std::time::Duration::from_millis(self.timeout_ms);
        timeout.saturating_sub(elapsed).as_millis().div_ceil(1_000) as u64
    }
}

/// Progress of one manual-review leftover action.
///
/// Services and scheduled tasks are never deleted automatically, so the review
/// step offers a repair action per row instead. The state machine is explicit
/// because the buttons, the tooltip, and the row status all read from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ManualAction {
    #[default]
    Idle,
    /// The command is in flight; every action on the row is blocked.
    Busy,
    /// Finished with a one-line result the row shows.
    Done(String),
    /// Finished with an error the row shows.
    Failed(String),
}

impl ManualAction {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Busy)
    }

    pub fn is_finished(&self) -> bool {
        matches!(self, Self::Done(_) | Self::Failed(_))
    }

    /// Result text, without the outcome it belongs to.
    pub fn message(&self) -> Option<&str> {
        match self {
            Self::Done(message) | Self::Failed(message) => Some(message),
            Self::Idle | Self::Busy => None,
        }
    }
}

/// Keep the live viewport bounded. Older messages are packed into a single
/// text buffer for the full clipboard export, without retaining row objects.
#[derive(Debug, Clone, Default)]
pub struct RunLog {
    archive: String,
    recent: std::collections::VecDeque<String>,
}

impl RunLog {
    const LIMIT: usize = 1024;

    pub fn push(&mut self, line: String) {
        if self.recent.len() == Self::LIMIT {
            if let Some(old) = self.recent.pop_front() {
                self.archive.push_str(&old);
                self.archive.push('\n');
            }
        }
        self.recent.push_back(line);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn visible(&self) -> &std::collections::VecDeque<String> {
        &self.recent
    }

    pub fn has_archive(&self) -> bool {
        !self.archive.is_empty()
    }

    pub fn export(&self) -> String {
        let mut text = self.archive.clone();
        for (index, line) in self.recent.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            text.push_str(line);
        }
        text
    }
}

pub struct WizardState {
    pub open: bool,
    pub startup_review: Option<String>,
    pub startup_error: Option<String>,
    pub linked_startup: Vec<rbu_core::StartupEntry>,
    pub confirm_startup: Option<String>,
    pub finder_name: Option<String>,
    pub finder_searched: bool,
    pub step: WizardStep,
    pub apps: Vec<AppEntry>,
    /// Display names of protected apps the queue refused to take. The Review
    /// step shows them so the skip is never silent.
    pub protected_skipped: Vec<String>,
    /// Selected apps the Force pipeline refused (name plus reason), shown on
    /// the Review step so a mixed selection never silently drops entries.
    pub force_skipped: Vec<String>,
    pub options: WizardOptions,
    /// Explicit opt-in recorded on the Force Review step. Never persisted and
    /// never defaulted to true; reset whenever a run opens or changes mode.
    pub approved_commands: Option<WizardOptions>,
    pub force_confirmed: bool,
    pub force_request: Option<u64>,
    pub force_review: Option<Result<BTreeMap<String, String>, String>>,
    pub log: RunLog,
    /// When the running log was last copied, for the brief confirmation label.
    pub log_copied_at: Option<std::time::Instant>,
    pub results: Vec<QueueResult>,
    pub total: usize,
    pub finished: usize,
    pub consent: std::collections::VecDeque<ConsentPrompt>,
    pub leftovers: Vec<JunkCandidate>,
    pub leftover_failures: Vec<JunkFailure>,
    pub leftover_selected: BTreeSet<String>,
    pub partial: BTreeMap<String, rbu_core::junk::FolderSelection>,
    pub tree_generation: u64,
    pub trees_open: bool,
    rescan_pending: bool,
    /// Explicit power-user opt-in for bad-rated, non-hard-blocked leftovers.
    /// Always false for a fresh scan; locking again clears risky selections.
    pub leftover_risky_unlocked: bool,
    /// Opt-in fallback for leftovers held open by a running process. Never
    /// persisted and reset for each fresh scan; only usable when elevated.
    pub leftover_delete_on_reboot: bool,
    pub leftover_scanning: bool,
    pub cleanup: Option<rbu_core::CleanupReport>,
    pub cleanup_pending: bool,
    /// Folder the cleanup wrote the `.reg` backups to, when it backed any up.
    cleanup_backup_dir: Option<PathBuf>,
    /// Quarantine batch the first cleanup pass created, when it quarantined.
    cleanup_quarantine_dir: Option<PathBuf>,
    /// Manual-review action state, keyed by leftover candidate id.
    manual: BTreeMap<String, ManualAction>,
    /// Startup scope of each scheduled-task leftover, resolved by the worker
    /// when the scan finished. A machine-wide task cannot be disabled from an
    /// unelevated process, so the row must know before the click.
    task_scopes: BTreeMap<String, StartupScope>,
    pub aborted: bool,
    pub error: Option<String>,
    /// The queue run currently owns the worker (until its terminal Finished event).
    pub queue_running: bool,
    pub run_id: u64,
    pub confirm_abort: bool,
    /// Apps whose native uninstaller is running now (parallel workers can overlap).
    pub active_running_apps: BTreeMap<String, std::time::Instant>,
    /// Apps currently sleeping in their automatic retry wait.
    pub retrying_apps: BTreeSet<String>,
    /// At least one uninstall or leftover cleanup succeeded.
    pub did_modify_apps: bool,
    /// A non-dry-run uninstall run started or a cleanup was requested.
    pub did_execute_apps: bool,
    /// The finished run was already appended to the Uninstall History log.
    history_recorded: bool,
    /// Operation key assigned to the persisted rows.
    history_operation: Option<u64>,
    /// Operation and installation IDs awaiting a persisted reboot status.
    pending_reboot_history_update: Option<(u64, Vec<String>)>,
    /// Force-mode pre-hook failures keyed by app id, synthesized into results.
    force_hook_failures: BTreeMap<String, String>,
    /// Manual Retry requests already sent for a failed row this run.
    manual_retry_counts: BTreeMap<String, u32>,
    /// Failed/waiting rows whose Retry request is in flight, to prevent double-clicks.
    retry_pending: BTreeSet<String>,
    /// Active apps for which End process was already requested this attempt.
    terminate_requested: BTreeSet<String>,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            open: false,
            startup_review: None,
            startup_error: None,
            linked_startup: Vec::new(),
            confirm_startup: None,
            finder_name: None,
            finder_searched: false,
            step: WizardStep::Review,
            apps: Vec::new(),
            protected_skipped: Vec::new(),
            force_skipped: Vec::new(),
            options: WizardOptions::default(),
            approved_commands: None,
            force_confirmed: false,
            force_request: None,
            force_review: None,
            log: RunLog::default(),
            log_copied_at: None,
            results: Vec::new(),
            total: 0,
            finished: 0,
            consent: Default::default(),
            leftovers: Vec::new(),
            leftover_failures: Vec::new(),
            leftover_selected: BTreeSet::new(),
            partial: BTreeMap::new(),
            tree_generation: 0,
            trees_open: true,
            rescan_pending: false,
            leftover_risky_unlocked: false,
            leftover_delete_on_reboot: false,
            leftover_scanning: false,
            cleanup: None,
            cleanup_pending: false,
            cleanup_backup_dir: None,
            cleanup_quarantine_dir: None,
            manual: BTreeMap::new(),
            task_scopes: BTreeMap::new(),
            aborted: false,
            error: None,
            queue_running: false,
            run_id: 0,
            confirm_abort: false,
            active_running_apps: BTreeMap::new(),
            retrying_apps: BTreeSet::new(),
            did_modify_apps: false,
            did_execute_apps: false,
            history_recorded: false,
            history_operation: None,
            pending_reboot_history_update: None,
            force_hook_failures: BTreeMap::new(),
            manual_retry_counts: BTreeMap::new(),
            retry_pending: BTreeSet::new(),
            terminate_requested: BTreeSet::new(),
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
        if self.operation_pending() || apps.is_empty() {
            return;
        }
        self.open = true;
        self.startup_review = None;
        self.startup_error = None;
        self.linked_startup.clear();
        self.confirm_startup = None;
        self.finder_name = None;
        self.finder_searched = false;
        self.step = WizardStep::Review;
        self.apps = apps;
        self.protected_skipped.clear();
        self.force_skipped.clear();
        self.options = options;
        if self.is_force() {
            self.options.kill_locking = false;
        }
        self.clear_force_review();
        self.log.clear();
        self.log_copied_at = None;
        self.results.clear();
        self.total = 0;
        self.finished = 0;
        self.consent.clear();
        self.leftovers.clear();
        self.leftover_failures.clear();
        self.partial.clear();
        self.leftover_selected.clear();
        self.leftover_risky_unlocked = false;
        self.leftover_delete_on_reboot = false;
        self.leftover_scanning = false;
        self.cleanup = None;
        self.cleanup_pending = false;
        self.cleanup_backup_dir = None;
        self.cleanup_quarantine_dir = None;
        self.manual.clear();
        self.task_scopes.clear();
        self.aborted = false;
        self.error = None;
        self.queue_running = false;
        self.active_running_apps.clear();
        self.retrying_apps.clear();
        self.did_modify_apps = false;
        self.did_execute_apps = false;
        self.history_recorded = false;
        self.history_operation = None;
        self.pending_reboot_history_update = None;
        self.force_hook_failures.clear();
        self.manual_retry_counts.clear();
        self.retry_pending.clear();
        self.terminate_requested.clear();
    }

    pub fn open_startup_review(&mut self, name: String) {
        if self.operation_pending() {
            return;
        }
        *self = Self {
            open: true,
            step: WizardStep::Leftovers,
            startup_review: Some(name),
            tree_generation: self.tree_generation,
            ..Default::default()
        };
    }

    pub fn open_finder(&mut self) {
        if self.operation_pending() {
            return;
        }
        *self = Self {
            open: true,
            step: WizardStep::Leftovers,
            finder_name: Some(String::new()),
            tree_generation: self.tree_generation,
            ..Default::default()
        };
    }

    pub fn close(&mut self) {
        if self.queue_running || self.cleanup_pending {
            return;
        }
        self.open = false;
        self.consent.clear();
    }

    /// True when the wizard closed after an executed run and no background step still runs.
    pub fn should_rescan(&self) -> bool {
        !self.open && self.did_execute_apps && !self.leftover_scanning && !self.cleanup_pending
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

    pub fn operation_pending(&self) -> bool {
        self.queue_running || self.is_busy() || self.manual.values().any(ManualAction::is_busy)
    }

    pub fn worker_failed(&mut self, message: String) {
        self.queue_running = false;
        self.confirm_abort = false;
        self.aborted = true;
        self.cleanup_pending = false;
        self.confirm_startup = None;
        self.manual.clear();
        self.active_running_apps.clear();
        self.retrying_apps.clear();
        self.retry_pending.clear();
        self.terminate_requested.clear();
        self.consent.clear();
        self.clear_force_review();
        self.on_leftover_failure(message);
    }

    pub fn failed_results(&self) -> impl Iterator<Item = &QueueResult> {
        self.results.iter().filter(|result| {
            matches!(
                result.status,
                QueueItemStatus::Unconfirmed | QueueItemStatus::Failed | QueueItemStatus::TimedOut
            )
        })
    }

    pub fn skipped_results(&self) -> impl Iterator<Item = &QueueResult> {
        self.results.iter().filter(|result| {
            matches!(
                result.status,
                QueueItemStatus::Skipped | QueueItemStatus::Cancelled | QueueItemStatus::DryRun
            )
        })
    }

    pub fn succeeded_count(&self) -> usize {
        self.results
            .iter()
            .filter(|result| matches!(result.status, QueueItemStatus::Succeeded))
            .count()
    }

    pub fn has_failures(&self) -> bool {
        self.failed_results().next().is_some()
    }

    pub fn queue_finished(&self) -> bool {
        self.total > 0 && self.finished >= self.total
    }

    /// Retry is actionable only while the native queue still accepts controls
    /// and this app is either sleeping in retry backoff or terminally failed.
    pub fn can_retry_app(&self, app_id: &str) -> bool {
        if !self.queue_running || self.is_force() || self.retry_pending.contains(app_id) {
            return false;
        }
        if self.retrying_apps.contains(app_id) {
            return true;
        }
        self.manual_retry_counts.get(app_id).copied().unwrap_or(0) < MANUAL_RETRY_LIMIT
            && self.results.iter().any(|result| {
                result.app_id == app_id
                    && matches!(
                        result.status,
                        QueueItemStatus::Failed | QueueItemStatus::TimedOut
                    )
            })
    }

    /// Terminate Hung targets any app with an active operation, including
    /// Force hooks/removal and AppX removal.
    pub fn can_terminate_app(&self, app_id: &str) -> bool {
        self.queue_running
            && self.active_running_apps.contains_key(app_id)
            && !self.terminate_requested.contains(app_id)
    }

    /// True while at least one running app can be terminated.
    pub fn can_terminate_hung(&self) -> bool {
        self.active_running_apps
            .keys()
            .any(|app_id| self.can_terminate_app(app_id))
    }

    pub fn note_retry_requested(&mut self, app_id: &str) {
        if !self.retry_pending.insert(app_id.to_owned()) {
            return;
        }
        if self.retrying_apps.contains(app_id) {
            return;
        }
        *self
            .manual_retry_counts
            .entry(app_id.to_owned())
            .or_insert(0) += 1;
    }

    pub fn stop_pending(&self, app_id: &str) -> bool {
        self.terminate_requested.contains(app_id)
    }

    pub fn note_terminate_requested(&mut self, app_id: &str) {
        self.terminate_requested.insert(app_id.to_owned());
    }

    pub fn app_display_name(&self, app_id: &str) -> String {
        self.apps
            .iter()
            .find(|app| app.id == app_id)
            .map_or_else(|| app_id.to_owned(), |app| app.display_name.clone())
    }

    /// Queued apps whose uninstaller is dead, in queue order.
    pub fn dead_registry_queued_ids(&self, dead: &BTreeSet<String>) -> Vec<String> {
        self.apps
            .iter()
            .filter(|app| dead.contains(&app.id))
            .map(|app| app.id.clone())
            .collect()
    }

    /// Failed apps that can be cleaned up as dead registry entries.
    pub fn dead_registry_failed_ids(&self, dead: &BTreeSet<String>) -> Vec<String> {
        let mut ids: Vec<String> = self
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut
                )
            })
            .map(|result| result.app_id.clone())
            .filter(|id| dead.contains(id))
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn clear_force_review(&mut self) {
        self.approved_commands = None;
        self.force_request = None;
        self.force_review = None;
        self.force_confirmed = false;
    }

    pub fn remove_app(&mut self, index: usize) {
        if index < self.apps.len() {
            self.apps.remove(index);
            self.clear_force_review();
        }
    }

    /// Change the run mode, clearing any confirmation given for the other mode.
    pub fn set_mode(&mut self, mode: UninstallMode) {
        if self.options.mode != mode {
            self.options.mode = mode;
            if self.is_force() {
                self.options.kill_locking = false;
            }
            self.clear_force_review();
        }
    }

    pub fn is_force(&self) -> bool {
        self.options.mode == UninstallMode::Force
    }

    /// Start is allowed for native runs, or for Force once the Review checkbox
    /// was explicitly checked.
    pub fn can_start(&self) -> bool {
        !self.apps.is_empty()
            && (!self.is_force()
                || (self.force_confirmed
                    && self.force_request.is_some()
                    && matches!(&self.force_review,Some(Ok(details)) if details.len()==self.apps.len() && self.apps.iter().all(|app|details.contains_key(&app.id)))))
    }

    #[cfg(test)]
    pub(crate) fn confirm_test_review(&mut self) {
        self.force_request = Some(1);
        self.force_review = Some(Ok(self
            .apps
            .iter()
            .map(|app| (app.id.clone(), "reviewed".into()))
            .collect()));
        self.force_confirmed = true;
    }

    pub fn begin_options(&mut self) {
        if self.can_start() {
            self.step = WizardStep::Options;
        }
    }

    pub fn back_to_review(&mut self) {
        self.approved_commands = None;
        self.step = WizardStep::Review;
    }

    pub fn can_execute(&self) -> bool {
        self.can_start()
            && (!self.options.needs_command_review()
                || self.approved_commands.as_ref() == Some(&self.options))
    }

    pub fn start(&mut self, lang: UiLanguage) -> Vec<String> {
        if !self.can_execute() {
            return Vec::new();
        }
        self.step = WizardStep::Running;
        self.total = self.apps.len();
        self.finished = 0;
        self.results.clear();
        self.log.clear();
        self.log_copied_at = None;
        self.aborted = false;
        self.error = None;
        self.run_id = crate::state::history::operation_id();
        self.confirm_abort = false;
        self.queue_running = true;
        self.did_execute_apps = true;
        self.active_running_apps.clear();
        self.retrying_apps.clear();
        self.force_hook_failures.clear();
        self.manual_retry_counts.clear();
        self.retry_pending.clear();
        self.terminate_requested.clear();
        if self.is_force() {
            self.log.push(i18n::fill(
                lang,
                TextKey::WizardStateStartingForceUninstallRunSNativeUninstaller,
                &[("0", &self.apps.len().to_string())],
            ));
        } else {
            self.log.push(i18n::fill(
                lang,
                TextKey::WizardStateStartingUninstallS,
                &[("0", &self.apps.len().to_string())],
            ));
        }
        self.apps.iter().map(|app| app.id.clone()).collect()
    }

    pub fn apply_event(&mut self, event: QueueEvent, lang: UiLanguage) {
        match event {
            QueueEvent::Started { total, dry_run } => {
                self.total = total;
                self.step = WizardStep::Running;
                self.queue_running = true;
                if dry_run {
                    self.did_execute_apps = false;
                } else if total > 0 {
                    self.did_execute_apps = true;
                }
                self.active_running_apps.clear();
                self.retrying_apps.clear();
                self.retry_pending.clear();
                self.terminate_requested.clear();
                self.log.push(if dry_run {
                    i18n::fill(
                        lang,
                        TextKey::WizardStateDryRunStartedForAppS,
                        &[("total", &total.to_string())],
                    )
                } else {
                    i18n::fill(
                        lang,
                        TextKey::WizardStateQueueStartedWithAppS,
                        &[("total", &total.to_string())],
                    )
                });
            }
            QueueEvent::RestorePointCreating => self
                .log
                .push(i18n::t(lang, TextKey::WizardStateCreatingRestorePoint).into()),
            QueueEvent::RestorePointCreated => self
                .log
                .push(i18n::t(lang, TextKey::WizardStateRestorePointCreated).into()),
            QueueEvent::RestorePointFailed { message } => {
                self.log.push(i18n::error(
                    lang,
                    TextKey::WizardStateRestorePointFailed,
                    &message,
                ));
            }
            QueueEvent::AppStarted {
                app_id,
                display_name,
                attempt,
                command,
            } => {
                self.did_execute_apps = true;
                if let Some(position) = self
                    .results
                    .iter()
                    .position(|result| result.app_id == app_id)
                {
                    self.results.remove(position);
                    self.finished = self.finished.saturating_sub(1);
                }
                self.retry_pending.remove(&app_id);
                self.retrying_apps.remove(&app_id);
                self.terminate_requested.remove(&app_id);
                self.active_running_apps
                    .insert(app_id, std::time::Instant::now());
                self.log.push(i18n::fill(
                    lang,
                    TextKey::WizardStateStartingAttempt,
                    &[
                        ("display_name", &display_name),
                        ("attempt", &attempt.to_string()),
                        ("command", &command),
                    ],
                ));
            }
            QueueEvent::AppRetrying {
                app_id,
                attempt,
                exit_code,
                delay_ms,
                reason,
            } => {
                self.active_running_apps.remove(&app_id);
                self.terminate_requested.remove(&app_id);
                self.retrying_apps.insert(app_id);
                let exit_code = format!("{exit_code:?}");
                self.log.push(i18n::fill(
                    lang,
                    TextKey::WizardStateRetryInMsAfterExit,
                    &[
                        ("attempt", &attempt.to_string()),
                        ("delay_ms", &delay_ms.to_string()),
                        ("exit_code", &exit_code),
                        ("reason", &reason),
                    ],
                ));
            }
            QueueEvent::AppAwaitingKillConsent {
                request_id,
                requested_at,
                app_id,
                display_name,
                processes,
                timeout_ms,
            } => {
                self.consent.push_back(ConsentPrompt {
                    request_id,
                    app_id,
                    display_name,
                    processes,
                    timeout_ms,
                    requested_at,
                });
            }
            QueueEvent::AppKillingProcesses { app_id, processes } => {
                self.consent.retain(|prompt| prompt.app_id != app_id);
                self.log.push(i18n::fill(
                    lang,
                    TextKey::WizardStateEndingLockingProcessEsFor,
                    &[("0", &processes.len().to_string()), ("1", &app_id)],
                ));
            }
            QueueEvent::AppFinished { result } => {
                self.consent.retain(|prompt| prompt.app_id != result.app_id);
                let replaced = self
                    .results
                    .iter()
                    .position(|existing| existing.app_id == result.app_id);
                if let Some(position) = replaced {
                    self.results[position] = result.clone();
                } else {
                    self.results.push(result.clone());
                    self.finished = self.finished.saturating_add(1);
                }
                self.active_running_apps.remove(&result.app_id);
                self.retrying_apps.remove(&result.app_id);
                self.retry_pending.remove(&result.app_id);
                self.terminate_requested.remove(&result.app_id);
                let suffix = result
                    .message
                    .as_deref()
                    .map(|message| {
                        i18n::fill(lang, TextKey::WizardStateText, &[("message", message)])
                    })
                    .unwrap_or_default();
                self.log.push(format!(
                    "{}: {:?}{}",
                    result.display_name, result.status, suffix
                ));
            }
            QueueEvent::Finished { summary } => {
                let succeeded = summary.succeeded();
                let reboot_required = summary.reboot_required();
                let failed = summary.failed();
                let skipped = summary.skipped();
                self.results = summary.results;
                self.queue_running = false;
                self.confirm_abort = false;
                self.active_running_apps.clear();
                self.retrying_apps.clear();
                self.retry_pending.clear();
                self.terminate_requested.clear();
                // A reboot-pending removal still changed the machine, so it must
                // also trigger the post-wizard rescan of installed apps.
                self.did_modify_apps |= succeeded > 0 || reboot_required > 0;
                self.aborted = summary.aborted;
                self.finished = self.results.len();
                self.consent.clear();
                self.log.push(i18n::fill(
                    lang,
                    TextKey::WizardStateFinishedSucceededRebootRequiredFailedSkipped,
                    &[
                        ("succeeded", &succeeded.to_string()),
                        ("reboot_required", &reboot_required.to_string()),
                        ("failed", &failed.to_string()),
                        ("skipped", &skipped.to_string()),
                    ],
                ));
            }
        }
    }

    pub fn on_leftover_scanning(&mut self, lang: UiLanguage) {
        if self.is_force() {
            self.step = WizardStep::Running;
            if self.results.is_empty() {
                self.total = self.apps.len();
                self.finished = self.total;
                // Compatibility for the pre-queue Force flow: when no queue
                // events populated results, synthesize them for the scan.
                self.results = self
                    .apps
                    .iter()
                    .map(|app| {
                        if let Some(message) = self.force_hook_failures.get(&app.id) {
                            let mut result = QueueResult::new(
                                app.id.clone(),
                                app.display_name.clone(),
                                app.installer_type,
                                QueueItemStatus::Failed,
                            );
                            result.message = Some(message.clone());
                            return result;
                        }
                        let mut result = QueueResult::new(
                            app.id.clone(),
                            app.display_name.clone(),
                            app.installer_type,
                            QueueItemStatus::Succeeded,
                        );
                        result.message = Some(
                            i18n::t(
                                lang,
                                TextKey::WizardStateForceUninstallNativeUninstallerSkipped,
                            )
                            .into(),
                        );
                        result
                    })
                    .collect();
            }
            self.log.push(i18n::fill(
                lang,
                TextKey::WizardStateForceScanningLeftoversForAppS,
                &[("0", &self.apps.len().to_string())],
            ));
        } else if !self.has_failures() {
            self.step = WizardStep::Leftovers;
        }
        self.leftover_scanning = true;
        self.leftovers.clear();
        self.partial.clear();
        self.leftover_selected.clear();
        self.leftover_risky_unlocked = false;
        self.leftover_delete_on_reboot = false;
        self.leftover_failures.clear();
        self.cleanup_backup_dir = None;
        self.cleanup_quarantine_dir = None;
        self.manual.clear();
        self.task_scopes.clear();
    }

    pub fn on_pre_hook_failed(
        &mut self,
        app_id: String,
        app_name: String,
        message: String,
        lang: UiLanguage,
    ) {
        self.log.push(i18n::fill(
            lang,
            TextKey::WizardStatePreUninstallHookFailedFor,
            &[("app_name", &app_name), ("message", &message)],
        ));
        self.force_hook_failures.insert(app_id, message);
    }

    pub fn push_hook_message(&mut self, message: String) {
        self.log.push(message);
    }

    pub fn request_leftover_rescan(&mut self) {
        self.step = WizardStep::Leftovers;
        self.cleanup = None;
        self.leftover_scanning = true;
        self.rescan_pending = true;
        self.confirm_startup = None;
        self.linked_startup.clear();
        self.error = None;
        self.leftovers.clear();
        self.clear_leftovers();
    }

    pub fn on_leftovers(&mut self, leftovers: Vec<JunkCandidate>, failures: Vec<JunkFailure>) {
        if !self.aborted && (self.is_force() || !self.has_failures()) {
            self.step = WizardStep::Leftovers;
        }
        self.leftover_scanning = false;
        self.leftover_risky_unlocked = false;
        self.partial.clear();
        self.set_trees_open(true);
        self.leftover_delete_on_reboot = false;
        self.leftover_selected = leftovers
            .iter()
            .filter(|candidate| {
                !candidate.requires_review
                    && !candidate.separate_selection()
                    && candidate.confidence >= ConfidenceLevel::Good
                    && candidate.selected_by_default
                    && self.leftover_is_selectable(candidate)
            })
            .map(|candidate| candidate.id.clone())
            .collect();
        if std::mem::take(&mut self.rescan_pending) {
            self.clear_leftovers();
        }
        self.leftovers = leftovers;
        self.leftover_failures = failures;
        // A rescan invalidates both the action results and the scope ledger.
        self.manual.clear();
        self.task_scopes.clear();
    }

    /// Record the startup scope the worker resolved for each scheduled-task
    /// leftover, so the row can gate its disable action before the click.
    pub fn set_task_scopes(&mut self, scopes: BTreeMap<String, StartupScope>) {
        self.task_scopes = scopes;
    }

    /// Resolved scope of a scheduled-task leftover, when the worker found one.
    pub fn task_scope(&self, candidate_id: &str) -> Option<StartupScope> {
        self.task_scopes.get(candidate_id).copied()
    }

    /// Manual-review state of one candidate; every untracked row is `Idle`.
    pub fn manual_action(&self, candidate_id: &str) -> ManualAction {
        self.manual.get(candidate_id).cloned().unwrap_or_default()
    }

    /// Marks a row busy and reports whether the caller should send the command.
    ///
    /// Refuses while another action on the same row is in flight; a finished
    /// row may run again, because "Disable task" is idempotent and a failed
    /// import may be retried after the user fixes the cause.
    pub fn begin_manual_action(&mut self, candidate_id: &str) -> bool {
        if self.manual_action(candidate_id).is_busy() {
            return false;
        }
        self.manual
            .insert(candidate_id.to_owned(), ManualAction::Busy);
        true
    }

    /// Folds a manual action's result back into the row.
    pub fn finish_manual_action(&mut self, candidate_id: &str, result: Result<String, String>) {
        let state = match result {
            Ok(message) => ManualAction::Done(message),
            Err(message) => ManualAction::Failed(message),
        };
        self.manual.insert(candidate_id.to_owned(), state);
    }

    pub fn on_leftover_failure(&mut self, message: String) {
        self.leftover_scanning = false;
        self.error = Some(message);
        self.step = WizardStep::Done;
    }

    pub fn on_cleanup(&mut self, report: rbu_core::CleanupReport, lang: UiLanguage) {
        self.cleanup_pending = false;
        self.did_execute_apps = true;
        self.did_modify_apps |= report.results.iter().any(|result| {
            matches!(
                result.status,
                CleanupStatus::Cleaned
                    | CleanupStatus::Recycled
                    | CleanupStatus::Quarantined
                    | CleanupStatus::ScheduledOnReboot
            )
        });
        if report.reboot_recommended() {
            self.log.push(i18n::count(
                lang,
                TextKey::WizardStateLeftoverSScheduledForDeletionOnReboot,
                report.scheduled_on_reboot(),
            ));
        }
        // A follow-up report (reboot scheduling from the Done screen) merges
        // into the first report instead of replacing it, so first-pass
        // results stay on screen. Its newly scheduled owners also queue a
        // history promotion: those entries were already recorded.
        if self.history_recorded && self.cleanup.is_some() {
            if let Some(operation) = self.history_operation {
                let mut ids: Vec<String> = Vec::new();
                for result in &report.results {
                    if result.status != CleanupStatus::ScheduledOnReboot {
                        continue;
                    }
                    let Some(candidate) = self
                        .leftovers
                        .iter()
                        .find(|candidate| candidate.id == result.candidate_id)
                    else {
                        continue;
                    };
                    for app_id in &candidate.app_ids {
                        let Some(owner) =
                            self.results.iter().find(|queued| &queued.app_id == app_id)
                        else {
                            continue;
                        };
                        if !ids.contains(&owner.app_id) {
                            ids.push(owner.app_id.clone());
                        }
                    }
                }
                if !ids.is_empty() {
                    match &mut self.pending_reboot_history_update {
                        Some((pending_operation, pending_ids))
                            if *pending_operation == operation =>
                        {
                            for id in ids {
                                if !pending_ids.contains(&id) {
                                    pending_ids.push(id);
                                }
                            }
                        }
                        pending => *pending = Some((operation, ids)),
                    }
                }
            }
        }
        if let Some(mut existing) = self.cleanup.take() {
            for incoming in report.results {
                if let Some(slot) = existing
                    .results
                    .iter_mut()
                    .find(|result| result.candidate_id == incoming.candidate_id)
                {
                    *slot = incoming;
                } else {
                    existing.results.push(incoming);
                }
            }
            existing.aborted |= report.aborted;
            for path in report.locked_paths {
                if !existing.locked_paths.contains(&path) {
                    existing.locked_paths.push(path);
                }
            }
            for path in report.scheduled_on_reboot_paths {
                if !existing.scheduled_on_reboot_paths.contains(&path) {
                    existing.scheduled_on_reboot_paths.push(path);
                }
            }
            existing.backup_directory = existing.backup_directory.or(report.backup_directory);
            existing.quarantine_directory = existing
                .quarantine_directory
                .or(report.quarantine_directory);
            // Preserve the first pass's cleanup_backup_dir / quarantine batch;
            // the history entries recorded from it already point there.
            self.cleanup = Some(existing);
        } else {
            // The engine owns the folder names; the history entry only stores them.
            self.cleanup_backup_dir = report.backup_directory.clone();
            self.cleanup_quarantine_dir = report.quarantine_directory.clone();
            self.cleanup = Some(report);
        }
        self.step = WizardStep::Done;
    }

    /// One-shot pending `RebootScheduled` promotion queued by a follow-up
    /// cleanup: the recorded run's timestamp and the owners' display names.
    pub fn take_reboot_history_update(&mut self) -> Option<(u64, Vec<String>)> {
        self.pending_reboot_history_update.take()
    }

    /// The pending promotion without consuming it, so the app can retry after
    /// a failed history save.
    pub fn pending_reboot_history_update(&self) -> Option<&(u64, Vec<String>)> {
        self.pending_reboot_history_update.as_ref()
    }

    /// Drops the pending promotion once it has been applied successfully.
    pub fn clear_reboot_history_update(&mut self) -> Option<(u64, Vec<String>)> {
        self.pending_reboot_history_update.take()
    }

    #[cfg(test)]
    pub(crate) fn set_pending_reboot_history_update_for_test(
        &mut self,
        timestamp: u64,
        display_names: Vec<String>,
    ) {
        self.pending_reboot_history_update = Some((timestamp, display_names));
    }

    /// Locked leftovers still worth offering the reboot fallback for.
    ///
    /// Only candidates the safety engine already passed and whose normal delete
    /// failed because a process holds them: everything else failed for a reason
    /// a reboot would not fix, so offering it would be a lie.
    pub fn locked_leftovers(&self) -> Vec<&JunkCandidate> {
        let Some(report) = &self.cleanup else {
            return Vec::new();
        };
        report
            .locked_paths
            .iter()
            .filter_map(|path| {
                self.leftovers
                    .iter()
                    .find(|candidate| candidate.path.as_deref() == Some(path.as_path()))
            })
            .filter(|candidate| is_selectable(candidate))
            .filter(|candidate| {
                // Already queued for the next reboot: nothing left to offer.
                !report.results.iter().any(|result| {
                    result.candidate_id == candidate.id
                        && result.status == CleanupStatus::ScheduledOnReboot
                })
            })
            .collect()
    }

    /// Re-runs cleanup for the locked leftovers with the reboot fallback on.
    ///
    /// The engine owns every rule (safety re-check, lock-only, opt-in), so this
    /// only forwards the ids that failed a normal delete.
    pub fn begin_reboot_schedule(&mut self) -> bool {
        self.begin_cleanup()
    }

    pub fn begin_cleanup(&mut self) -> bool {
        if self.cleanup_pending {
            return false;
        }
        self.confirm_startup = None;
        self.cleanup_pending = true;
        self.did_execute_apps = true;
        true
    }

    pub fn on_cleanup_failure(&mut self, message: String) {
        self.confirm_startup = None;
        self.cleanup_pending = false;
        self.did_execute_apps = true;
        self.error = Some(message);
    }

    /// Build the history entries for the run that just ended without marking
    /// them committed. Call [`Self::mark_history_recorded`] only after the
    /// write succeeds so a transient I/O error can be retried with the same
    /// `operation_id` and no duplicates.
    pub fn pending_history(&mut self, lang: UiLanguage) -> Vec<UninstallHistoryEntry> {
        let terminal = !self.open || self.step == WizardStep::Done;
        if !terminal || self.history_recorded || self.leftover_scanning || self.cleanup_pending {
            return Vec::new();
        }

        // Attribute deleted leftover bytes to the apps that own each candidate.
        // A shared candidate splits its size evenly so the sum stays accurate.
        let mut target_sizes = BTreeMap::new();
        for c in &self.leftovers {
            if let (Some(pick), Some(root)) = (self.partial.get(&c.id), &c.path) {
                target_sizes.insert(c.id.as_str(), pick.target_sizes(root));
            }
        }
        let cleanup_only_reclaimed: u64 = self
            .cleanup
            .as_ref()
            .map(|report| {
                report
                    .results
                    .iter()
                    .filter_map(|result| {
                        if !matches!(
                            result.status,
                            CleanupStatus::Cleaned | CleanupStatus::Recycled
                        ) {
                            return None;
                        }
                        let candidate = self
                            .leftovers
                            .iter()
                            .find(|candidate| candidate.id == result.candidate_id)?;
                        Some(
                            target_sizes
                                .get(candidate.id.as_str())
                                .and_then(|sizes| sizes.get(&result.display))
                                .copied()
                                .unwrap_or_else(|| candidate.size_bytes.unwrap_or_default()),
                        )
                    })
                    .fold(0u64, u64::saturating_add)
            })
            .unwrap_or_default();
        let mut leftover_bytes: BTreeMap<String, u64> = BTreeMap::new();
        let mut partial: BTreeSet<String> = BTreeSet::new();
        // Scheduled for the next reboot: the bytes are still on disk, so they
        // are recorded as a pending outcome rather than as reclaimed space.
        let mut reboot_scheduled: BTreeSet<String> = BTreeSet::new();
        // Apps whose registry leftovers went through the run's `.reg` backup:
        // a deleted key and a failed delete both leave the backup on disk, so
        // both can be restored from the History modal.
        let mut backed_up: BTreeSet<String> = BTreeSet::new();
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
                        let bytes = match target_sizes.get_mut(candidate.id.as_str()) {
                            Some(sizes) => sizes.remove(&result.display).unwrap_or_default(),
                            None => candidate.size_bytes.unwrap_or_default(),
                        };
                        let owners = candidate.app_ids.len().max(1) as u64;
                        for (index, app_id) in candidate.app_ids.iter().enumerate() {
                            let share = bytes / owners + u64::from((index as u64) < bytes % owners);
                            *leftover_bytes.entry(app_id.clone()).or_default() += share;
                        }
                    }
                    // Quarantined bytes still occupy disk, so they are not
                    // counted as reclaimed space.
                    CleanupStatus::Quarantined => {}
                    CleanupStatus::Failed => partial.extend(candidate.app_ids.iter().cloned()),
                    CleanupStatus::ScheduledOnReboot => {
                        reboot_scheduled.extend(candidate.app_ids.iter().cloned())
                    }
                    CleanupStatus::Skipped | CleanupStatus::DryRun => {}
                }
                if candidate.kind.is_registry()
                    && matches!(
                        result.status,
                        CleanupStatus::Cleaned | CleanupStatus::Recycled | CleanupStatus::Failed
                    )
                {
                    backed_up.extend(candidate.app_ids.iter().cloned());
                }
            }
        }
        let backup_dir = self.cleanup_backup_dir.clone();
        let quarantine_dir = self.cleanup_quarantine_dir.clone();

        let timestamp = now_seconds();
        if self.run_id == 0 {
            self.run_id = crate::state::history::operation_id();
        }
        self.history_operation = Some(self.run_id);
        let mut entries: Vec<UninstallHistoryEntry> = self
            .results
            .iter()
            .filter_map(|result| {
                let app = self.apps.iter().find(|app| app.id == result.app_id);
                let (outcome, reclaimed_bytes) = match result.status {
                    QueueItemStatus::RebootRequired => (RemovalOutcome::RebootScheduled, 0),
                    QueueItemStatus::Succeeded => {
                        // The footprint includes caches and personal data that can
                        // survive the uninstall. Count only program bytes here.
                        let estimated = app
                            .and_then(|app| {
                                app.disk_usage
                                    .map(|usage| usage.program)
                                    .or(app.estimated_size_bytes)
                            })
                            .unwrap_or(0);
                        let leftovers = leftover_bytes
                            .get(&result.app_id)
                            .copied()
                            .unwrap_or_default();
                        let outcome = if reboot_scheduled.contains(&result.app_id) {
                            // Distinct from PartialCleanup: nothing failed, the
                            // removal simply is not finished until the reboot.
                            RemovalOutcome::RebootScheduled
                        } else if partial.contains(&result.app_id) {
                            RemovalOutcome::PartialCleanup
                        } else {
                            RemovalOutcome::Uninstalled
                        };
                        (outcome, estimated.saturating_add(leftovers))
                    }
                    QueueItemStatus::Unconfirmed => (RemovalOutcome::Unconfirmed, 0),
                    QueueItemStatus::Failed | QueueItemStatus::TimedOut => {
                        (RemovalOutcome::Failed, 0)
                    }
                    _ => return None,
                };
                Some(UninstallHistoryEntry {
                    operation_id: self.run_id,
                    app_id: result.app_id.clone(),
                    backups: backup_dir
                        .iter()
                        .filter(|_| backed_up.contains(&result.app_id))
                        .map(|dir| crate::state::history::BackupRecord {
                            stage: i18n::t(lang, TextKey::WizardStateCleanup).into(),
                            directory: dir.clone(),
                            owners: backed_up.iter().cloned().collect(),
                        })
                        .collect(),
                    timestamp,
                    display_name: result.display_name.clone(),
                    publisher: app.and_then(|app| app.publisher.clone()),
                    version: app.and_then(|app| app.version.clone()),
                    source: app.map_or_else(
                        || i18n::t(lang, TextKey::CommonUnknown).to_owned(),
                        |app| source_label(app.source, lang).to_owned(),
                    ),
                    reclaimed_bytes,
                    outcome,
                    backup_dir: backup_dir
                        .clone()
                        .filter(|_| backed_up.contains(&result.app_id)),
                    quarantine_dir: quarantine_dir.clone(),
                })
            })
            .collect();
        if entries.is_empty() {
            if let Some(quarantine_dir) = quarantine_dir.clone() {
                let startup_cleanup = self.startup_review.is_some();
                entries.push(UninstallHistoryEntry {
                    timestamp,
                    display_name: if startup_cleanup {
                        i18n::t(lang, TextKey::WizardStateStartupCleanup).to_owned()
                    } else {
                        i18n::t(lang, TextKey::WizardStateLeftoverCleanup).to_owned()
                    },
                    publisher: None,
                    version: None,
                    source: if startup_cleanup {
                        i18n::t(lang, TextKey::CommonStartup).to_owned()
                    } else {
                        i18n::t(lang, TextKey::CommonLeftovers).to_owned()
                    },
                    reclaimed_bytes: cleanup_only_reclaimed,
                    outcome: RemovalOutcome::PartialCleanup,
                    backup_dir: backup_dir.clone(),
                    quarantine_dir: Some(quarantine_dir),
                    operation_id: self.run_id,
                    ..Default::default()
                });
            }
        }
        entries
    }

    /// Record that [`Self::pending_history`] has been durably written.
    pub fn mark_history_recorded(&mut self) {
        self.history_recorded = true;
    }

    /// History entries for the run that just ended, marking them committed
    /// immediately (convenience helper for callers/tests without a separate
    /// persistence step).
    pub fn take_history(&mut self, lang: UiLanguage) -> Vec<UninstallHistoryEntry> {
        let entries = self.pending_history(lang);
        if !entries.is_empty() {
            self.mark_history_recorded();
        }
        entries
    }

    /// Quarantine batch the recorded cleanup pass saved, when it quarantined.
    pub fn cleanup_quarantine_dir(&self) -> Option<&std::path::Path> {
        self.cleanup_quarantine_dir.as_deref()
    }

    pub(crate) fn groups(&self) -> BTreeMap<LeftoverGroup, Vec<usize>> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (index, candidate) in self.leftovers.iter().enumerate() {
            let group = if candidate.hard_blocked {
                LeftoverGroup::Blocked
            } else if candidate.manual_only {
                LeftoverGroup::Manual
            } else if !self.registry_cleanup_enabled() && candidate.kind.is_registry() {
                LeftoverGroup::RegistryOff
            } else if candidate.registration.is_some() {
                LeftoverGroup::Registrations
            } else if candidate.public_launcher {
                LeftoverGroup::Public
            } else if candidate.is_backup_folder() {
                LeftoverGroup::Backups
            } else if is_risky(candidate) {
                LeftoverGroup::Risky
            } else if candidate.requires_review {
                LeftoverGroup::AppData
            } else if candidate.confidence == ConfidenceLevel::Questionable {
                LeftoverGroup::Uncertain
            } else {
                LeftoverGroup::Likely
            };
            groups.entry(group).or_default().push(index);
        }
        groups
    }

    pub fn selection_totals(&self) -> (usize, usize, Option<u64>) {
        let mut total = 0;
        let mut selected = 0;
        let mut bytes = Some(0u64);
        let selected_roots: BTreeSet<_> = self
            .leftovers
            .iter()
            .filter(|c| {
                c.contents.is_some()
                    && self.leftover_is_selectable(c)
                    && self.leftover_selected.contains(&c.id)
                    && !self.partial.contains_key(&c.id)
            })
            .filter_map(|c| c.path.as_deref().map(rbu_core::util::normalize_path_key))
            .collect();
        for c in self
            .leftovers
            .iter()
            .filter(|c| self.leftover_is_selectable(c))
        {
            if !selected_roots.is_empty()
                && self.leftover_selected.contains(&c.id)
                && !self.partial.contains_key(&c.id)
                && c.path.as_ref().is_some_and(|path| {
                    path.ancestors()
                        .skip(1)
                        .any(|p| selected_roots.contains(&rbu_core::util::normalize_path_key(p)))
                })
            {
                continue;
            }
            let count = c.contents.as_ref().map_or(1, |t| 1 + t.entries.len());
            total += count;
            if !self.leftover_selected.contains(&c.id) {
                continue;
            }
            let size = if let Some(pick) = self.partial.get(&c.id) {
                selected += pick.count();
                Some(pick.selected_bytes())
            } else {
                selected += count;
                if c.kind.is_registry() {
                    Some(0)
                } else {
                    c.size_bytes
                }
            };
            bytes = bytes.zip(size).map(|(a, b)| a.saturating_add(b));
        }
        (selected, total, bytes)
    }

    pub fn set_trees_open(&mut self, open: bool) {
        self.trees_open = open;
        self.tree_generation = self.tree_generation.wrapping_add(1);
    }

    pub fn toggle_entry(&mut self, id: &str, index: usize) {
        use rbu_core::junk::{FolderSelection, Mark};
        let Some(c) = self.leftovers.iter().find(|c| c.id == id) else {
            return;
        };
        let Some(tree) = &c.contents else { return };
        if self.cleanup_pending
            || !self.leftover_is_selectable(c)
            || index >= tree.entries.len()
            || c.file_count.map(|files| files + tree.subfolders) != Some(tree.entries.len() as u64)
        {
            return;
        }
        let checked = self.leftover_selected.contains(id);
        let pick = self
            .partial
            .entry(id.to_owned())
            .or_insert_with(|| FolderSelection::new(tree.clone(), checked));
        pick.toggle(index);
        let mark = pick.summary();
        if mark != Mark::Mixed {
            self.partial.remove(id);
        }
        if mark == Mark::None {
            self.leftover_selected.remove(id);
        } else {
            self.leftover_selected.insert(id.to_owned());
        }
    }

    pub fn toggle_leftover(&mut self, id: &str) {
        if self.cleanup_pending {
            return;
        }
        let selectable = self
            .leftovers
            .iter()
            .find(|candidate| candidate.id == id)
            .is_some_and(|candidate| self.leftover_is_selectable(candidate));
        if !selectable {
            return;
        }
        if self.partial.remove(id).is_none() && self.leftover_selected.contains(id) {
            self.leftover_selected.remove(id);
        } else {
            self.leftover_selected.insert(id.to_owned());
        }
    }

    pub fn leftover_is_selectable(&self, candidate: &JunkCandidate) -> bool {
        (self.registry_cleanup_enabled() || !candidate.kind.is_registry())
            && is_selectable_with_risky(candidate, self.leftover_risky_unlocked)
    }

    pub fn registry_cleanup_enabled(&self) -> bool {
        self.is_force() || self.options.backup_registry
    }

    pub fn set_leftover_risky_unlocked(&mut self, unlocked: bool) {
        self.leftover_risky_unlocked = unlocked;
        if !unlocked {
            let risky_ids: BTreeSet<String> = self
                .leftovers
                .iter()
                .filter(|candidate| is_risky(candidate))
                .map(|candidate| candidate.id.clone())
                .collect();
            self.partial.retain(|id, _| !risky_ids.contains(id));
            self.leftover_selected.retain(|id| !risky_ids.contains(id));
        }
    }

    /// Leave separately reviewed backups and shared launchers exactly as the user marked them.
    pub fn select_all_leftovers(&mut self) {
        let mut selected = BTreeSet::new();
        for candidate in &self.leftovers {
            if !self.leftover_is_selectable(candidate) {
                continue;
            }
            if candidate.separate_selection() {
                if self.leftover_selected.contains(&candidate.id) {
                    selected.insert(candidate.id.clone());
                }
            } else {
                self.partial.remove(&candidate.id);
                selected.insert(candidate.id.clone());
            }
        }
        self.partial.retain(|id, _| selected.contains(id));
        self.leftover_selected = selected;
    }

    pub fn select_safe_leftovers(&mut self) {
        self.partial.clear();
        self.leftover_selected = self
            .leftovers
            .iter()
            .filter(|candidate| {
                is_selectable(candidate)
                    && !candidate.separate_selection()
                    && candidate.confidence >= ConfidenceLevel::Good
                    && !candidate.requires_review
                    && (self.registry_cleanup_enabled() || !candidate.kind.is_registry())
            })
            .map(|candidate| candidate.id.clone())
            .collect();
    }

    pub fn clear_leftovers(&mut self) {
        self.partial.clear();
        self.leftover_selected.clear();
    }

    pub fn cleanup_candidates(&self, backup_registry: bool) -> Vec<JunkCandidate> {
        // Force runs always require registry backups; the worker enforces the
        // same rule independently of this UI-side choice.
        let backup_registry = backup_registry || self.is_force();
        self.leftovers
            .iter()
            .filter(|candidate| self.leftover_selected.contains(&candidate.id))
            .filter(|candidate| self.leftover_is_selectable(candidate))
            .filter(|candidate| backup_registry || !candidate.kind.is_registry())
            .cloned()
            .collect()
    }
}

/// What the user can do with each item, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LeftoverGroup {
    Registrations,
    Likely,
    AppData,
    Public,
    Backups,
    Uncertain,
    Risky,
    Manual,
    RegistryOff,
    Blocked,
}

/// Whether a candidate is a bad-rated item that power users may explicitly unlock.
pub fn is_risky(candidate: &JunkCandidate) -> bool {
    !candidate.manual_only
        && !candidate.hard_blocked
        && candidate.confidence == ConfidenceLevel::Bad
}

pub fn is_selectable(candidate: &JunkCandidate) -> bool {
    is_selectable_with_risky(candidate, false)
}

/// Selection gate shared by the Leftovers UI, state cleanup list, and worker.
/// Hard-blocked and manual-only candidates stay excluded even when risky items
/// are unlocked.
pub fn is_selectable_with_risky(candidate: &JunkCandidate, allow_risky: bool) -> bool {
    !candidate.manual_only
        && !candidate.hard_blocked
        && (candidate.confidence != ConfidenceLevel::Bad || allow_risky)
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
        .filter(|result| matches!(result.status, QueueItemStatus::Succeeded))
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
    lang: UiLanguage,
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
        file_count: None,
        contents: None,
        requires_review: false,
        public_launcher: false,
        registration: None,
        curated: None,
        confidence,
        match_reason: i18n::t(lang, TextKey::WizardStateMatchedTheRemovedApplication).into(),
        exact_auto_select: false,
        hard_blocked: false,
        reasons: Vec::new(),
        selected_by_default: true,
        manual_only,
        reparse_point: false,
    }
}

#[cfg(test)]
mod tests {
    use crate::i18n::UiLanguage;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::{
        is_machine_wide, is_selectable, leftover_scan_inputs, sample_candidate, ConsentPrompt,
        ManualAction, PersistedState, UninstallMode, WizardOptions, WizardPreferences, WizardState,
        WizardStep,
    };
    use crate::state::history::{RemovalOutcome, UninstallHistory};
    use rbu_core::{
        AppEntry, AppSource, CleanupReport, CleanupResult, CleanupStatus, ConfidenceLevel,
        InstallerType, JunkCandidate, JunkKind, QueueEvent, QueueItemStatus, QueueResult,
        QueueSummary, RegistryHive, RegistryKey, RegistryView, StartupScope, SystemPaths,
    };

    // --- Reboot-scheduled deletion fallback --------------------------------

    /// A leftover the safety engine passed whose delete a live process blocked.
    fn locked_candidate(path: &str) -> JunkCandidate {
        let mut candidate = sample_candidate(
            "junk:locked",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        candidate.path = Some(std::path::PathBuf::from(path));
        candidate.reasons = vec!["leftover install directory".into()];
        candidate
    }

    fn locked_run(path: &str) -> WizardState {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("app")]);
        wizard.on_leftovers(vec![locked_candidate(path)], Vec::new());
        wizard.leftover_selected = ["junk:locked".to_owned()].into_iter().collect();
        wizard
    }

    /// A run whose first cleanup failed on a locked registry leftover and
    #[test]
    fn cleanup_history_records_quarantine_dir_without_counting_quarantined_bytes() {
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(1_000);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.results = vec![result("app", QueueItemStatus::Succeeded)];
        let mut candidate = sample_candidate(
            "junk:q",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        candidate.size_bytes = Some(400);
        wizard.on_leftovers(vec![candidate], Vec::new());
        assert!(wizard.begin_cleanup());
        let batch = PathBuf::from(r"C:\Users\demo\AppData\Local\rbu\quarantine\batch-1");
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:q".into(),
                    kind: JunkKind::InstallDirectory,
                    display: r"C:\Program Files\Demo".into(),
                    status: CleanupStatus::Quarantined,
                    message: "moved to quarantine".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: Some(batch.clone()),
            },
            UiLanguage::En,
        );
        assert_eq!(
            wizard
                .cleanup
                .as_ref()
                .unwrap()
                .quarantine_directory
                .as_deref(),
            Some(batch.as_path())
        );
        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].quarantine_dir.as_deref(), Some(batch.as_path()));
        assert_eq!(entries[0].outcome, RemovalOutcome::Uninstalled);
        assert_eq!(
            entries[0].reclaimed_bytes, 1_000,
            "quarantined leftovers are still on disk, not reclaimed bytes"
        );
    }

    #[test]
    fn finder_only_cleanup_records_and_reloads_a_synthetic_history_entry() {
        let mut wizard = WizardState::default();
        wizard.open_finder();
        let mut cleaned = sample_candidate(
            "junk:cleaned",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        cleaned.size_bytes = Some(400);
        let mut quarantined = sample_candidate(
            "junk:quarantined",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        quarantined.size_bytes = Some(250);
        wizard.on_leftovers(vec![cleaned, quarantined], Vec::new());
        let batch = PathBuf::from(r"C:\Users\demo\AppData\Local\rbu\quarantine\batch-finder");
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![
                    CleanupResult {
                        candidate_id: "junk:cleaned".into(),
                        kind: JunkKind::InstallDirectory,
                        display: r"C:\Program Files\Demo\cleaned".into(),
                        status: CleanupStatus::Cleaned,
                        message: "deleted".into(),
                    },
                    CleanupResult {
                        candidate_id: "junk:quarantined".into(),
                        kind: JunkKind::InstallDirectory,
                        display: r"C:\Program Files\Demo\quarantined".into(),
                        status: CleanupStatus::Quarantined,
                        message: "moved to quarantine".into(),
                    },
                ],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: Some(batch.clone()),
            },
            UiLanguage::En,
        );
        assert!(wizard.results.is_empty());
        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].display_name, "Leftover cleanup");
        assert_eq!(entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(entries[0].reclaimed_bytes, 400);
        assert_eq!(entries[0].quarantine_dir.as_deref(), Some(batch.as_path()));
        assert!(
            wizard.take_history(UiLanguage::En).is_empty(),
            "recorded exactly once"
        );

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("uninstall-history.json");
        let mut history = UninstallHistory::load_for_test(path.clone());
        history.record(entries.clone()).unwrap();
        let reloaded = UninstallHistory::load_for_test(path);
        assert_eq!(reloaded.entries(), entries.as_slice());
    }

    #[test]
    fn startup_review_cleanup_records_a_synthetic_history_entry() {
        let mut wizard = WizardState::default();
        wizard.open_startup_review("Startup review".into());
        let batch = PathBuf::from(r"C:\Users\demo\AppData\Local\rbu\quarantine\batch-startup");
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "startup:1".into(),
                    kind: JunkKind::AppRegistryKey,
                    display: "StartupApproved".into(),
                    status: CleanupStatus::Quarantined,
                    message: "moved to quarantine".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: Some(batch.clone()),
            },
            UiLanguage::En,
        );
        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].display_name, "Startup cleanup");
        assert_eq!(entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(entries[0].quarantine_dir.as_deref(), Some(batch.as_path()));
        assert!(wizard.take_history(UiLanguage::En).is_empty());
    }

    #[test]
    fn follow_up_cleanup_preserves_the_first_pass_quarantine_batch() {
        let mut wizard = WizardState::default();
        let first = PathBuf::from(r"C:\Users\demo\AppData\Local\rbu\quarantine\first");
        let second = PathBuf::from(r"C:\Users\demo\AppData\Local\rbu\quarantine\second");
        let report = |batch: &PathBuf| CleanupReport {
            recovery_notice: None,
            results: Vec::new(),
            backup_directory: None,
            aborted: false,
            locked_paths: Vec::new(),
            scheduled_on_reboot_paths: Vec::new(),
            quarantine_directory: Some(batch.clone()),
        };
        wizard.on_cleanup(report(&first), UiLanguage::En);
        wizard.on_cleanup(report(&second), UiLanguage::En);
        assert_eq!(
            wizard
                .cleanup
                .as_ref()
                .unwrap()
                .quarantine_directory
                .as_deref(),
            Some(first.as_path())
        );
        assert_eq!(
            wizard.cleanup_quarantine_dir.as_deref(),
            Some(first.as_path())
        );
    }

    /// cleaned another one, already recorded in `history` as PartialCleanup.
    fn partial_locked_run(
        path: &str,
    ) -> (
        WizardState,
        tempfile::TempDir,
        UninstallHistory,
        PathBuf,
        u64,
    ) {
        let backup = PathBuf::from(r"C:\backups\gui-uninstall-1700000000");
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(1_000);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.results = vec![result("app", QueueItemStatus::Succeeded)];

        let mut locked = locked_candidate(path);
        locked.kind = JunkKind::UninstallRegistryKey;
        let mut other = sample_candidate(
            "junk:other",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        other.size_bytes = Some(500);
        wizard.on_leftovers(vec![locked, other], Vec::new());
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![
                    CleanupResult {
                        candidate_id: "junk:locked".into(),
                        kind: JunkKind::UninstallRegistryKey,
                        display: path.into(),
                        status: CleanupStatus::Failed,
                        message: "sharing violation".into(),
                    },
                    CleanupResult {
                        candidate_id: "junk:other".into(),
                        kind: JunkKind::InstallDirectory,
                        display: "other".into(),
                        status: CleanupStatus::Cleaned,
                        message: "deleted".into(),
                    },
                ],
                backup_directory: Some(backup.clone()),
                aborted: false,
                locked_paths: vec![
                    PathBuf::from(path),
                    PathBuf::from(r"C:\Program Files\Acme\Other"),
                ],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(entries[0].backup_dir.as_deref(), Some(backup.as_path()));
        assert_eq!(entries[0].reclaimed_bytes, 1_500);
        let timestamp = entries[0].operation_id;
        assert!(timestamp > 0);

        let dir = tempfile::tempdir().unwrap();
        let mut history =
            UninstallHistory::load_for_test(dir.path().join("uninstall-history.json"));
        history.record(entries).unwrap();
        (wizard, dir, history, backup, timestamp)
    }

    #[test]
    fn startup_review_keeps_worker_ownership_until_rescan() {
        let mut wizard = WizardState::default();
        wizard.open_startup_review("Demo".into());
        assert!(wizard.open && wizard.leftover_selected.is_empty());
        wizard.confirm_startup = Some("demo-task".into());
        wizard.cleanup_pending = true;
        wizard.close();
        assert!(wizard.open);
        wizard.cleanup_pending = false;
        wizard.request_leftover_rescan();
        wizard.on_leftovers(vec![], vec![]);
        assert_eq!(wizard.startup_review.as_deref(), Some("Demo"));
        assert!(!wizard.leftover_scanning && wizard.leftover_selected.is_empty());
        wizard.close();
        assert!(!wizard.open);
    }

    #[test]
    fn a_locked_leftover_is_offered_only_after_its_delete_failed() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let mut wizard = locked_run(path);
        assert!(wizard.locked_leftovers().is_empty(), "no cleanup ran yet");

        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::Failed,
                    message: "sharing violation".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: vec![std::path::PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let offered: Vec<&str> = wizard
            .locked_leftovers()
            .iter()
            .map(|candidate| candidate.id.as_str())
            .collect();
        assert_eq!(offered, vec!["junk:locked"]);
    }

    #[test]
    fn a_clean_run_offers_no_reboot_action() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let mut wizard = locked_run(path);
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::Cleaned,
                    message: "deleted permanently".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        assert!(wizard.locked_leftovers().is_empty());
    }

    #[test]
    fn a_scheduled_leftover_reads_distinctly_in_the_summary_and_history() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let mut wizard = locked_run(path);
        wizard.results = vec![result("app", QueueItemStatus::Succeeded)];
        wizard.cleanup_pending = true;
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::ScheduledOnReboot,
                    message: "locked; 2 path(s) scheduled for deletion on reboot".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: vec![std::path::PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        assert!(
            wizard
                .log
                .visible()
                .iter()
                .any(|line| line.contains("scheduled for deletion on reboot")),
            "the summary must say a reboot is required: {:?}",
            wizard.log
        );

        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, RemovalOutcome::RebootScheduled);
        assert_eq!(
            entries[0].reclaimed_bytes, 0,
            "a reboot-scheduled leftover is still on disk, so its bytes are not reclaimed yet"
        );
        assert_eq!(
            wizard.take_reboot_history_update(),
            None,
            "a first-pass schedule is recorded directly, with no pending promotion"
        );
    }

    #[test]
    fn a_scheduled_leftover_is_no_longer_offered() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let mut wizard = locked_run(path);
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::Failed,
                    message: "sharing violation".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: vec![std::path::PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );
        assert_eq!(wizard.locked_leftovers().len(), 1);
        assert!(wizard.begin_reboot_schedule());
        assert!(
            !wizard.begin_reboot_schedule(),
            "a second click while the cleanup runs is ignored"
        );

        // The re-run reports the same candidates as scheduled.
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::ScheduledOnReboot,
                    message: "locked; 3 path(s) scheduled for deletion on reboot".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: vec![std::path::PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        assert!(wizard.locked_leftovers().is_empty());
        assert!(!wizard.cleanup_pending);
    }

    #[test]
    fn a_blocked_schedule_keeps_the_failure_message_and_offers_it_again() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let mut wizard = locked_run(path);
        // The re-run failed to schedule anything: the reason must survive.
        wizard.on_cleanup(CleanupReport {
            recovery_notice: None,
            results: vec![CleanupResult {
                candidate_id: "junk:locked".into(),
                kind: JunkKind::InstallDirectory,
                display: path.into(),
                status: CleanupStatus::Failed,
                message: "sharing violation; deletion on reboot not scheduled: needs administrator rights"
                    .into(),
            }],
            backup_directory: None,
            aborted: false,
            locked_paths: vec![std::path::PathBuf::from(path)],
            scheduled_on_reboot_paths: Vec::new(),
            quarantine_directory: None,
        }, UiLanguage::En);

        assert!(!wizard.cleanup.as_ref().unwrap().requires_reboot());
        assert_eq!(
            wizard.locked_leftovers().len(),
            1,
            "the action stays available after a failure"
        );
        assert!(wizard.cleanup.as_ref().unwrap().results[0]
            .message
            .contains("needs administrator rights"));
    }

    #[test]
    fn consent_countdown_decays_with_time() {
        let requested_at = std::time::Instant::now();
        let prompt = ConsentPrompt {
            request_id: 1,
            app_id: "demo".into(),
            display_name: "Demo".into(),
            processes: Vec::new(),
            timeout_ms: 30_000,
            requested_at,
        };
        assert_eq!(prompt.remaining_seconds(requested_at), 30);
        assert_eq!(
            prompt.remaining_seconds(requested_at + std::time::Duration::from_secs(10)),
            20
        );
        assert_eq!(
            prompt.remaining_seconds(requested_at + std::time::Duration::from_secs(29)),
            1,
            "the last second still reads as 1"
        );
        assert_eq!(
            prompt.remaining_seconds(requested_at + std::time::Duration::from_secs(31)),
            0
        );
    }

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
        assert_eq!(wizard.start(UiLanguage::En), vec!["a".to_string()]);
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
                junk_scan_depth: rbu_core::JunkScanDepth::Advanced,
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
            junk_scan_depth: rbu_core::JunkScanDepth::Advanced,
        };
        let state = PersistedState {
            quiet: prefs.quiet,
            kill_locking: prefs.kill_locking,
            create_restore_point: prefs.restore_point,
            backup_registry: prefs.backup_registry,
            junk_scan_depth: prefs.junk_scan_depth,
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
        assert_eq!(
            wizard.options.junk_scan_depth,
            rbu_core::JunkScanDepth::Moderate
        );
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
            vec!["ok"]
        );
        assert_eq!(remaining.len(), 3);
    }

    #[test]
    fn startup_select_all_preserves_separately_reviewed_items() {
        let mut wizard = WizardState::default();
        wizard.open_startup_review("Demo".into());
        let mut data = sample_candidate(
            "normal",
            JunkKind::AppDataDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        data.requires_review = true;
        let mut backup = data.clone();
        backup.id = "backup".into();
        backup.path = Some(r"C:\Local\.Demo.backups".into());
        let mut shared = data.clone();
        shared.id = "shared".into();
        shared.public_launcher = true;
        wizard.on_leftovers(vec![data, backup, shared], vec![]);
        assert!(wizard.leftover_selected.is_empty());
        wizard.select_all_leftovers();
        assert_eq!(wizard.leftover_selected.len(), 1);
        assert!(wizard.leftover_selected.contains("normal"));
        wizard.toggle_leftover("backup");
        wizard.select_all_leftovers();
        assert!(wizard.leftover_selected.contains("backup"));
        assert!(!wizard.leftover_selected.contains("shared"));
    }

    #[test]
    fn personal_data_requires_individual_selection() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        let mut data = sample_candidate(
            "data",
            JunkKind::AppDataDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        data.requires_review = true;
        wizard.on_leftovers(vec![data], Vec::new());
        wizard.select_safe_leftovers();
        assert!(wizard.cleanup_candidates(true).is_empty());
        wizard.toggle_leftover("data");
        assert_eq!(wizard.cleanup_candidates(true).len(), 1);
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
                    UiLanguage::En,
                ),
                sample_candidate(
                    "reg",
                    JunkKind::UninstallRegistryKey,
                    ConfidenceLevel::Good,
                    false,
                    UiLanguage::En,
                ),
            ],
            Vec::new(),
        );
        wizard.select_safe_leftovers();
        assert_eq!(wizard.cleanup_candidates(false).len(), 1);
        assert_eq!(wizard.cleanup_candidates(true).len(), 2);
    }

    #[test]
    fn disabled_registry_cleanup_excludes_keys_from_all_selection_paths() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        wizard.options.backup_registry = false;
        let file = sample_candidate(
            "file",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        let key = sample_candidate(
            "reg",
            JunkKind::UninstallRegistryKey,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        wizard.on_leftovers(vec![file, key.clone()], vec![]);
        assert_eq!(wizard.leftover_selected.len(), 1);
        assert!(wizard.leftover_selected.contains("file"));
        assert!(!wizard.leftover_is_selectable(&key));
        wizard.clear_leftovers();
        wizard.select_safe_leftovers();
        wizard.set_leftover_risky_unlocked(true);
        wizard.toggle_leftover("reg");
        assert!(!wizard.leftover_selected.contains("reg"));
        assert_eq!(wizard.cleanup_candidates(true).len(), 1);
        wizard.set_mode(UninstallMode::Force);
        wizard.select_safe_leftovers();
        assert!(wizard.leftover_selected.contains("reg"));
        assert_eq!(wizard.cleanup_candidates(false).len(), 2);
    }

    #[test]
    fn manual_and_bad_candidates_are_not_selectable() {
        assert!(!is_selectable(&sample_candidate(
            "task",
            JunkKind::ScheduledTask,
            ConfidenceLevel::VeryGood,
            true,
            UiLanguage::En
        )));
        assert!(!is_selectable(&sample_candidate(
            "bad",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Bad,
            false,
            UiLanguage::En
        )));
    }

    #[test]
    fn risky_unlock_allows_bad_item_but_never_hard_blocked_and_relocks_cleanly() {
        let mut bad = sample_candidate(
            "bad",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Bad,
            false,
            UiLanguage::En,
        );
        bad.selected_by_default = false;
        let mut blocked = sample_candidate(
            "blocked",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        blocked.hard_blocked = true;
        blocked.selected_by_default = false;

        let mut wizard = WizardState::default();
        wizard.on_leftovers(vec![bad, blocked], Vec::new());
        wizard.set_leftover_risky_unlocked(true);
        wizard.toggle_leftover("bad");
        wizard.toggle_leftover("blocked");
        assert!(wizard.leftover_selected.contains("bad"));
        assert!(!wizard.leftover_selected.contains("blocked"));
        assert_eq!(wizard.cleanup_candidates(true).len(), 1);

        wizard.set_leftover_risky_unlocked(false);
        assert!(wizard.leftover_selected.is_empty());
        assert!(wizard.cleanup_candidates(true).is_empty());
    }

    #[test]
    fn rescan_only_after_closing_a_wizard_that_changed_apps() {
        let mut changed = WizardState::default();
        changed.open(vec![app("ok")]);
        changed.start(UiLanguage::En);
        changed.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("ok", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        assert!(!changed.should_rescan(), "still open");
        changed.close();
        assert!(changed.should_rescan());

        let mut all_failed = WizardState::default();
        all_failed.open(vec![app("bad")]);
        all_failed.start(UiLanguage::En);
        all_failed.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("bad", QueueItemStatus::Failed)],
                    aborted: true,
                },
            },
            UiLanguage::En,
        );
        all_failed.close();
        assert!(
            all_failed.should_rescan(),
            "a run that executed and failed still changed what may be installed"
        );

        let mut dry_run = WizardState::default();
        dry_run.open(vec![app("dry")]);
        dry_run.start(UiLanguage::En);
        dry_run.apply_event(
            QueueEvent::Started {
                total: 1,
                dry_run: true,
            },
            UiLanguage::En,
        );
        dry_run.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("dry", QueueItemStatus::DryRun)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        dry_run.close();
        assert!(!dry_run.should_rescan(), "a dry run must not rescan");

        let mut cancelled = WizardState::default();
        cancelled.open(vec![app("later")]);
        cancelled.close();
        assert!(!cancelled.should_rescan());
    }

    #[test]
    fn closing_after_a_failed_cleanup_still_rescans() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("ok")]);
        assert!(wizard.begin_cleanup());
        wizard.close();
        assert!(
            !wizard.should_rescan(),
            "the pending cleanup must finish before the rescan"
        );
        wizard.on_cleanup_failure("cleanup failed".into());
        assert!(wizard.is_active(), "keep the error visible");
        assert!(!wizard.should_rescan());
        wizard.close();
        assert!(wizard.should_rescan());
    }

    #[test]
    fn rescan_waits_for_leftover_scan_and_cleanup() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("ok")]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("ok", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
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
        cleanup.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "c".into(),
                    kind: JunkKind::InstallDirectory,
                    display: "c".into(),
                    status: CleanupStatus::Cleaned,
                    message: String::new(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );
        assert!(cleanup.should_rescan());
    }

    #[test]
    fn finished_event_sets_summary() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("a", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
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
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![
                        result("ok", QueueItemStatus::Succeeded),
                        result("bad", QueueItemStatus::Failed),
                    ],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );

        assert!(
            wizard.take_history(UiLanguage::En).is_empty(),
            "an open wizard has not finished"
        );

        wizard.close();
        let entries = wizard.take_history(UiLanguage::En);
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
            wizard.take_history(UiLanguage::En).is_empty(),
            "the same run is never recorded twice"
        );
        wizard.open(vec![app("next")]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("next", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard.close();
        assert_eq!(
            wizard.take_history(UiLanguage::En).len(),
            1,
            "a new run records again"
        );
    }

    #[test]
    fn history_counts_only_successful_checked_branches() {
        use rbu_core::safety::{FolderPreview, PreviewEntry};
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(1000);
        let mut w = WizardState::default();
        w.open(vec![installed]);
        w.results = vec![result("app", QueueItemStatus::Succeeded)];
        let mut c = locked_candidate(r"C:\Example\App");
        c.file_count = Some(4);
        c.size_bytes = Some(100);
        c.contents = Some(
            FolderPreview {
                subfolders: 0,
                entries: (1..=4)
                    .map(|i| PreviewEntry {
                        name: format!("{i}.txt"),
                        depth: 0,
                        modified: None,
                        bytes: Some(i * 10),
                    })
                    .collect(),
            }
            .into(),
        );
        let root = c.path.clone().unwrap();
        w.on_leftovers(vec![c], Vec::new());
        w.select_all_leftovers();
        w.toggle_entry("junk:locked", 3);
        w.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: (1..=3)
                    .map(|i| CleanupResult {
                        candidate_id: "junk:locked".into(),
                        kind: JunkKind::InstallDirectory,
                        display: root.join(format!("{i}.txt")).display().to_string(),
                        status: if i == 3 {
                            CleanupStatus::Failed
                        } else {
                            CleanupStatus::Recycled
                        },
                        message: String::new(),
                    })
                    .collect(),
                ..Default::default()
            },
            UiLanguage::En,
        );
        w.close();
        assert_eq!(w.take_history(UiLanguage::En)[0].reclaimed_bytes, 1030);
    }

    #[test]
    fn history_adds_deleted_leftover_bytes() {
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(1_000);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("app", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard.close();

        let mut candidate = sample_candidate(
            "file",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        candidate.size_bytes = Some(500);
        wizard.on_leftovers(vec![candidate], Vec::new());
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "file".into(),
                    kind: JunkKind::InstallDirectory,
                    display: "file".into(),
                    status: CleanupStatus::Cleaned,
                    message: String::new(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let entries = wizard.take_history(UiLanguage::En);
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
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("app", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard.on_leftovers(Vec::new(), Vec::new());
        wizard.on_cleanup(CleanupReport::default(), UiLanguage::En);
        assert_eq!(wizard.step, WizardStep::Done);
        assert!(wizard.open, "the Done screen is still open");

        let entries = wizard.take_history(UiLanguage::En);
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
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("app", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard.close();

        let mut candidate = sample_candidate(
            "file",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        candidate.size_bytes = Some(500);
        wizard.on_leftovers(vec![candidate], Vec::new());
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "file".into(),
                    kind: JunkKind::InstallDirectory,
                    display: "file".into(),
                    status: CleanupStatus::Failed,
                    message: "access denied".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, RemovalOutcome::PartialCleanup);
        assert_eq!(entries[0].reclaimed_bytes, 750);
    }

    #[test]
    fn failures_stay_on_progress_and_keep_scan_results() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("failed"), app("ok")]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![
                        result("failed", QueueItemStatus::Failed),
                        result("ok", QueueItemStatus::Succeeded),
                    ],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        assert_eq!(wizard.step, WizardStep::Running);
        assert!(wizard.has_failures());
        assert_eq!(wizard.succeeded_count(), 1);

        wizard.on_leftover_scanning(UiLanguage::En);
        assert_eq!(wizard.step, WizardStep::Running);
        wizard.on_leftovers(
            vec![sample_candidate(
                "file",
                JunkKind::InstallDirectory,
                ConfidenceLevel::Good,
                false,
                UiLanguage::En,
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
            mode: UninstallMode::Native,
            quiet: false,
            restore_point: false,
            kill_locking: true,
            backup_registry: false,
            quiet_overrides: BTreeMap::from([("app".into(), "/S".into())]),
            ..WizardOptions::default()
        };
        let mapped = options.uninstall_options();
        assert!(!mapped.quiet);
        assert!(!mapped.create_restore_point);
        assert!(mapped.auto_kill_locking_processes);
        assert_eq!(
            mapped.quiet_overrides.get("app").map(String::as_str),
            Some("/S")
        );
    }

    #[test]
    fn finished_run_gates_controls_and_preserves_skips() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("gone")]);
        assert!(!wizard.queue_finished());
        wizard.start(UiLanguage::En);
        assert!(!wizard.queue_finished());
        let mut skipped = result("gone", QueueItemStatus::Skipped);
        skipped.message = Some("uninstaller executable missing".into());
        // Skips arrive as the app's single terminal event, never as a second
        // event on top of `AppFinished`.
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: skipped.clone(),
            },
            UiLanguage::En,
        );
        assert!(wizard.queue_finished());
        // Skipped apps are not failures; they stay visible through their own
        // outcome group and never trip the failure banner.
        assert_eq!(wizard.failed_results().count(), 0);
        assert_eq!(wizard.skipped_results().count(), 1);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![skipped],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        assert_eq!(wizard.results.len(), 1);
        assert_eq!(wizard.results[0].status, QueueItemStatus::Skipped);
        assert_eq!(
            wizard.results[0].message.as_deref(),
            Some("uninstaller executable missing")
        );
        assert!(!wizard.has_failures());
    }

    #[test]
    fn dead_registry_helpers_intersect_wizard_items() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a"), app("b"), app("c")]);
        let dead: std::collections::BTreeSet<String> =
            ["a", "c"].into_iter().map(String::from).collect();
        assert_eq!(wizard.dead_registry_queued_ids(&dead), vec!["a", "c"]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: result("a", QueueItemStatus::Failed),
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: result("b", QueueItemStatus::Succeeded),
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: result("c", QueueItemStatus::Skipped),
            },
            UiLanguage::En,
        );
        assert_eq!(wizard.dead_registry_failed_ids(&dead), vec!["a"]);
        let only_c: std::collections::BTreeSet<String> =
            ["c"].into_iter().map(String::from).collect();
        assert!(wizard.dead_registry_failed_ids(&only_c).is_empty());
    }

    #[test]
    fn reboot_required_counts_as_modified_apps() {
        // A successful uninstall that only takes effect after a reboot still
        // changed the machine; the post-wizard rescan must run for it.
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("a", QueueItemStatus::RebootRequired)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        assert!(
            wizard.did_modify_apps,
            "a reboot-pending removal still modified the system"
        );
        assert_eq!(wizard.finished, 1);
    }

    #[test]
    fn leftover_scan_keeps_non_queued_apps_remaining() {
        // The worker must pass every installed app, not only the queued subset:
        // apps that were never queued are still installed and must stay in the
        // safety engine's remaining set.
        let installed = vec![app("queued"), app("also-installed")];
        let summary = QueueSummary {
            results: vec![result("queued", QueueItemStatus::Succeeded)],
            aborted: false,
        };
        let (uninstalled, remaining) = leftover_scan_inputs(&summary, &installed);
        assert_eq!(
            uninstalled
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            vec!["queued"]
        );
        assert_eq!(
            remaining
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            vec!["also-installed"]
        );
    }

    #[test]
    fn history_records_the_registry_backup_folder_per_app() {
        let backup =
            PathBuf::from(r"C:\Users\demo\AppData\Local\rbu\backups\gui-uninstall-1700000000");
        let mut registry_app = app("app");
        registry_app.estimated_size_bytes = Some(1_000);
        let file_app = app("other");

        let mut wizard = WizardState::default();
        wizard.open(vec![registry_app, file_app]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![
                        result("app", QueueItemStatus::Succeeded),
                        result("other", QueueItemStatus::Succeeded),
                    ],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard.close();

        let mut registry = sample_candidate(
            "key",
            JunkKind::UninstallRegistryKey,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        registry.app_ids = vec!["app".into()];
        let mut file = sample_candidate(
            "dir",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        file.app_ids = vec!["other".into()];
        wizard.on_leftovers(vec![registry, file], Vec::new());
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![
                    CleanupResult {
                        candidate_id: "key".into(),
                        kind: JunkKind::UninstallRegistryKey,
                        display: "key".into(),
                        status: CleanupStatus::Cleaned,
                        message: String::new(),
                    },
                    CleanupResult {
                        candidate_id: "dir".into(),
                        kind: JunkKind::InstallDirectory,
                        display: "dir".into(),
                        status: CleanupStatus::Cleaned,
                        message: String::new(),
                    },
                ],
                backup_directory: Some(backup.clone()),
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].backup_dir.as_deref(),
            Some(backup.as_path()),
            "the app whose registry key was backed up carries the folder"
        );
        assert_eq!(
            entries[1].backup_dir, None,
            "an app with only file leftovers has nothing to restore"
        );
    }

    #[test]
    fn a_run_without_registry_leftovers_records_no_backup_folder() {
        let mut installed = app("app");
        installed.estimated_size_bytes = Some(10);
        let mut wizard = WizardState::default();
        wizard.open(vec![installed]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![result("app", QueueItemStatus::Succeeded)],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        wizard.close();
        wizard.on_leftovers(Vec::new(), Vec::new());
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                backup_directory: Some(PathBuf::from("C:\\backups\\empty")),
                ..CleanupReport::default()
            },
            UiLanguage::En,
        );

        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].backup_dir, None);
    }

    #[test]
    fn manual_action_state_machine_is_explicit() {
        let mut wizard = WizardState::default();
        assert_eq!(wizard.manual_action("task"), ManualAction::Idle);

        assert!(wizard.begin_manual_action("task"));
        assert_eq!(wizard.manual_action("task"), ManualAction::Busy);
        assert!(
            !wizard.begin_manual_action("task"),
            "one action per row at a time"
        );

        wizard.finish_manual_action("task", Ok("Task disabled: \\Vendor\\Updater".into()));
        let done = wizard.manual_action("task");
        assert!(done.is_finished());
        assert!(done.message().unwrap().contains("Task disabled"));

        // A finished row may run again: the action is idempotent and a refusal
        // (elevation) may be retried after the user restarts elevated.
        assert!(wizard.begin_manual_action("task"));
        wizard.finish_manual_action(
            "task",
            Err("This task is machine-wide; restart RBU as administrator".into()),
        );
        let failed = wizard.manual_action("task");
        assert!(matches!(failed, ManualAction::Failed(_)));
        assert!(!failed.is_busy());
        assert!(failed.message().unwrap().contains("machine-wide"));
    }

    #[test]
    fn manual_progress_is_per_row() {
        let mut wizard = WizardState::default();
        wizard.begin_manual_action("task-a");
        wizard.finish_manual_action("task-b", Ok("opened".into()));
        assert!(wizard.manual_action("task-a").is_busy());
        assert!(wizard.manual_action("task-b").is_finished());
        assert_eq!(wizard.manual_action("task-c"), ManualAction::Idle);
    }

    #[test]
    fn a_new_scan_clears_manual_results_and_task_scopes() {
        let mut wizard = WizardState::default();
        let mut candidate = sample_candidate(
            "task",
            JunkKind::ScheduledTask,
            ConfidenceLevel::Good,
            true,
            UiLanguage::En,
        );
        candidate.app_ids = vec!["app".into()];
        wizard.on_leftovers(vec![candidate.clone()], Vec::new());
        wizard.set_task_scopes(std::collections::BTreeMap::from([(
            "task".to_owned(),
            StartupScope::Machine,
        )]));
        wizard.finish_manual_action("task", Ok("disabled".into()));
        assert_eq!(wizard.task_scope("task"), Some(StartupScope::Machine));
        assert!(wizard.manual_action("task").is_finished());

        wizard.on_leftovers(vec![candidate], Vec::new());
        assert_eq!(
            wizard.task_scope("task"),
            None,
            "a rescan must not inherit a stale scope"
        );
        assert_eq!(wizard.manual_action("task"), ManualAction::Idle);
    }

    #[test]
    fn follow_up_before_history_is_recorded_still_records_reboot_scheduled() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let mut wizard = locked_run(path);
        wizard.results = vec![result("app", QueueItemStatus::Succeeded)];
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::Failed,
                    message: "sharing violation".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: vec![std::path::PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );
        assert!(wizard.begin_reboot_schedule());
        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::InstallDirectory,
                    display: path.into(),
                    status: CleanupStatus::ScheduledOnReboot,
                    message: "locked; scheduled for deletion on reboot".into(),
                }],
                backup_directory: None,
                aborted: false,
                locked_paths: vec![std::path::PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        assert_eq!(
            wizard.take_reboot_history_update(),
            None,
            "nothing is queued because history had not been recorded yet"
        );
        let entries = wizard.take_history(UiLanguage::En);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, RemovalOutcome::RebootScheduled);
    }

    #[test]
    fn follow_up_reboot_schedule_merges_and_queues_history_promotion() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let (mut wizard, dir, mut history, backup, timestamp) = partial_locked_run(path);
        assert!(wizard.begin_reboot_schedule());

        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::UninstallRegistryKey,
                    display: path.into(),
                    status: CleanupStatus::ScheduledOnReboot,
                    message: "locked; scheduled for deletion on reboot".into(),
                }],
                backup_directory: Some(PathBuf::from(r"C:\backups\second")),
                aborted: true,
                locked_paths: vec![
                    PathBuf::from(path),
                    PathBuf::from(r"C:\Program Files\Acme\Second"),
                ],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let cleanup = wizard.cleanup.as_ref().expect("merged cleanup report");
        assert_eq!(cleanup.results.len(), 2);
        assert_eq!(cleanup.results[0].candidate_id, "junk:locked");
        assert_eq!(
            cleanup.results[0].status,
            CleanupStatus::ScheduledOnReboot,
            "the follow-up replaces the failed result in place"
        );
        assert_eq!(cleanup.results[1].candidate_id, "junk:other");
        assert_eq!(
            cleanup.results[1].status,
            CleanupStatus::Cleaned,
            "the first-pass result is preserved"
        );
        assert!(cleanup.aborted, "aborted is the OR of both passes");
        assert_eq!(
            cleanup.backup_directory.as_deref(),
            Some(backup.as_path()),
            "the first backup directory wins"
        );
        assert_eq!(
            wizard.cleanup_backup_dir.as_deref(),
            Some(backup.as_path()),
            "the first-pass cleanup_backup_dir is preserved"
        );
        assert_eq!(
            cleanup.locked_paths,
            vec![
                PathBuf::from(path),
                PathBuf::from(r"C:\Program Files\Acme\Other"),
                PathBuf::from(r"C:\Program Files\Acme\Second"),
            ],
            "locked paths are a deduplicated union in first-seen order"
        );
        assert!(
            wizard.take_history(UiLanguage::En).is_empty(),
            "the recorded run is never recorded twice"
        );

        let peeked = wizard
            .pending_reboot_history_update()
            .cloned()
            .expect("a scheduled follow-up queues a history promotion");
        assert_eq!(peeked, (timestamp, vec!["app".to_owned()]));
        assert_eq!(
            wizard.pending_reboot_history_update().cloned(),
            Some(peeked),
            "inspecting the pending promotion does not consume it"
        );
        let pending = wizard
            .take_reboot_history_update()
            .expect("a scheduled follow-up queues a history promotion");
        assert_eq!(pending, (timestamp, vec!["app".to_owned()]));
        assert_eq!(wizard.take_reboot_history_update(), None, "one-shot");

        assert_eq!(
            history
                .mark_reboot_scheduled(pending.0, &pending.1)
                .unwrap(),
            1
        );
        assert_eq!(history.entries().len(), 1, "no duplicate entry is created");
        let entry = &history.entries()[0];
        assert_eq!(entry.outcome, RemovalOutcome::RebootScheduled);
        assert_eq!(entry.reclaimed_bytes, 1_500);
        assert_eq!(entry.backup_dir.as_deref(), Some(backup.as_path()));

        let reloaded = UninstallHistory::load_for_test(dir.path().join("uninstall-history.json"));
        assert_eq!(reloaded.entries().len(), 1);
        assert_eq!(
            reloaded.entries()[0].outcome,
            RemovalOutcome::RebootScheduled,
            "the promotion survives a reload"
        );
    }

    #[test]
    fn failed_follow_up_schedule_leaves_history_partial_and_no_promotion() {
        let path = r"C:\Program Files\Acme\Acme Editor";
        let (mut wizard, _dir, history, backup, _timestamp) = partial_locked_run(path);
        assert!(wizard.begin_reboot_schedule());

        wizard.on_cleanup(
            CleanupReport {
                recovery_notice: None,
                results: vec![CleanupResult {
                    candidate_id: "junk:locked".into(),
                    kind: JunkKind::UninstallRegistryKey,
                    display: path.into(),
                    status: CleanupStatus::Failed,
                    message: "sharing violation; deletion on reboot not scheduled: \
                          needs administrator rights"
                        .into(),
                }],
                backup_directory: Some(PathBuf::from(r"C:\backups\second")),
                aborted: false,
                locked_paths: vec![PathBuf::from(path)],
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            },
            UiLanguage::En,
        );

        let cleanup = wizard.cleanup.as_ref().expect("merged cleanup report");
        assert_eq!(cleanup.results.len(), 2);
        assert_eq!(cleanup.results[0].candidate_id, "junk:locked");
        assert_eq!(cleanup.results[0].status, CleanupStatus::Failed);
        assert!(
            cleanup.results[0]
                .message
                .contains("needs administrator rights"),
            "the follow-up failure replaces the first message: {:?}",
            cleanup.results[0].message
        );
        assert_eq!(cleanup.results[1].candidate_id, "junk:other");
        assert_eq!(cleanup.results[1].status, CleanupStatus::Cleaned);
        assert_eq!(cleanup.backup_directory.as_deref(), Some(backup.as_path()));
        assert_eq!(wizard.cleanup_backup_dir.as_deref(), Some(backup.as_path()));
        assert!(wizard.take_history(UiLanguage::En).is_empty());
        assert_eq!(
            wizard.take_reboot_history_update(),
            None,
            "a failed follow-up queues no promotion"
        );
        assert_eq!(history.entries().len(), 1);
        assert_eq!(
            history.entries()[0].outcome,
            RemovalOutcome::PartialCleanup,
            "the recorded history entry is untouched"
        );
        assert_eq!(
            wizard.locked_leftovers().len(),
            1,
            "the leftover is still offered for a retry"
        );
    }

    #[test]
    fn preferences_apply_to_preserves_quiet_overrides() {
        let preferences = WizardPreferences {
            quiet: false,
            kill_locking: true,
            restore_point: false,
            backup_registry: false,
            junk_scan_depth: rbu_core::JunkScanDepth::Advanced,
        };
        let mut options = WizardOptions {
            mode: UninstallMode::Native,
            quiet: true,
            kill_locking: false,
            restore_point: true,
            backup_registry: true,
            quiet_overrides: BTreeMap::from([("app".into(), "/S".into())]),
            ..WizardOptions::default()
        };

        preferences.apply_to(&mut options);

        assert!(!options.quiet);
        assert!(options.kill_locking);
        assert!(!options.restore_point);
        assert!(!options.backup_registry);
        assert_eq!(
            options.quiet_overrides.get("app").map(String::as_str),
            Some("/S"),
            "in-flight per-app overrides survive applying preferences"
        );
    }

    #[test]
    fn force_requires_fresh_review_for_the_exact_selection() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a"), app("b")]);
        wizard.set_mode(UninstallMode::Force);
        wizard.force_confirmed = true;
        assert!(!wizard.can_start());
        wizard.confirm_test_review();
        assert!(wizard.can_start());
        wizard.remove_app(0);
        assert!(wizard.force_request.is_none());
        assert!(!wizard.can_start());
    }

    #[test]
    fn force_mode_starts_unchecked_and_requires_explicit_confirmation() {
        let mut wizard = WizardState::default();
        let options = WizardOptions {
            mode: UninstallMode::Force,
            ..WizardOptions::default()
        };
        wizard.open_with_options(vec![app("a")], options);
        assert_eq!(wizard.step, WizardStep::Review);
        assert!(!wizard.force_confirmed);
        assert!(!wizard.can_start());
        assert!(wizard.start(UiLanguage::En).is_empty());
        assert_eq!(wizard.step, WizardStep::Review);
        wizard.begin_options();
        assert_eq!(wizard.step, WizardStep::Review);

        wizard.confirm_test_review();
        wizard.begin_options();
        assert_eq!(wizard.step, WizardStep::Options);
        assert_eq!(wizard.start(UiLanguage::En), vec!["a".to_string()]);
        assert!(wizard
            .log
            .visible()
            .iter()
            .any(|line| line.contains("Force Uninstall")));
    }

    #[test]
    fn force_confirmation_resets_on_open_and_mode_change() {
        let mut wizard = WizardState::default();
        let force = WizardOptions {
            mode: UninstallMode::Force,
            ..WizardOptions::default()
        };
        wizard.open_with_options(vec![app("a")], force.clone());
        wizard.confirm_test_review();
        wizard.close();
        wizard.open_with_options(vec![app("b")], force);
        assert!(!wizard.force_confirmed, "a fresh run starts unchecked");

        wizard.confirm_test_review();
        wizard.set_mode(UninstallMode::Native);
        assert!(!wizard.force_confirmed);
        assert!(!wizard.is_force());
        wizard.set_mode(UninstallMode::Force);
        assert!(!wizard.force_confirmed);
        assert!(!wizard.can_start());
    }

    #[test]
    fn force_scan_records_successful_apps_and_forces_backup() {
        let mut wizard = WizardState::default();
        wizard.open_with_options(
            vec![app("a"), app("b")],
            WizardOptions {
                mode: UninstallMode::Force,
                backup_registry: false,
                ..WizardOptions::default()
            },
        );
        wizard.confirm_test_review();
        wizard.start(UiLanguage::En);
        wizard.on_leftover_scanning(UiLanguage::En);
        assert_eq!(wizard.step, WizardStep::Running);
        assert!(wizard.leftover_scanning);
        assert_eq!(wizard.results.len(), 2);
        assert!(wizard.results.iter().all(|result| {
            result.status == QueueItemStatus::Succeeded
                && result.message.as_deref() == Some("Force Uninstall: native uninstaller skipped")
        }));
        assert!(wizard
            .log
            .visible()
            .iter()
            .any(|line| line.contains("Force scanning leftovers")));

        let registry = sample_candidate(
            "reg",
            JunkKind::UninstallRegistryKey,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        wizard.on_leftovers(vec![registry], Vec::new());
        assert_eq!(wizard.step, WizardStep::Leftovers);
        assert!(!wizard.leftover_scanning);
        // Even if the run option was off, Force treats backup as mandatory.
        assert_eq!(wizard.cleanup_candidates(false).len(), 1);
    }

    #[test]
    fn force_pre_hook_failure_is_synthesized_as_failed_and_reaches_leftovers_step() {
        let apps = vec![
            AppEntry::new("alpha", "Alpha", AppSource::Registry),
            AppEntry::new("beta", "Beta", AppSource::Registry),
        ];
        let mut wizard = WizardState::default();
        wizard.open_with_options(
            apps,
            WizardOptions {
                mode: UninstallMode::Force,
                ..WizardOptions::default()
            },
        );
        wizard.confirm_test_review();
        wizard.start(UiLanguage::En);
        wizard.on_pre_hook_failed(
            "alpha".into(),
            "Alpha".into(),
            "pre-uninstall hook failed: exit 1".into(),
            UiLanguage::En,
        );
        wizard.on_leftover_scanning(UiLanguage::En);
        let alpha = wizard
            .results
            .iter()
            .find(|result| result.app_id == "alpha")
            .unwrap();
        assert_eq!(alpha.status, QueueItemStatus::Failed);
        assert!(alpha
            .message
            .as_deref()
            .unwrap_or("")
            .contains("pre-uninstall hook failed"));
        let beta = wizard
            .results
            .iter()
            .find(|result| result.app_id == "beta")
            .unwrap();
        assert_eq!(beta.status, QueueItemStatus::Succeeded);
        wizard.on_leftovers(Vec::new(), Vec::new());
        assert_eq!(wizard.step, WizardStep::Leftovers);
    }

    #[test]
    fn running_controls_gate_retry_and_terminate_on_real_queue_state() {
        let apps = vec![
            AppEntry::new("alpha", "Alpha", AppSource::Registry),
            AppEntry::new("beta", "Beta", AppSource::Registry),
        ];
        let mut wizard = WizardState::default();
        wizard.open(apps);
        wizard.start(UiLanguage::En);
        assert!(wizard.queue_running);
        assert!(!wizard.can_terminate_hung());
        assert!(!wizard.can_retry_app("alpha"));

        wizard.apply_event(
            QueueEvent::Started {
                total: 2,
                dry_run: false,
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            QueueEvent::AppStarted {
                app_id: "alpha".into(),
                display_name: "Alpha".into(),
                attempt: 1,
                command: "alpha.exe /S".into(),
            },
            UiLanguage::En,
        );
        assert!(wizard.can_terminate_hung());
        assert!(!wizard.can_retry_app("alpha"));

        wizard.apply_event(
            QueueEvent::AppRetrying {
                app_id: "alpha".into(),
                attempt: 2,
                exit_code: Some(1),
                delay_ms: 200,
                reason: "uninstall failed".into(),
            },
            UiLanguage::En,
        );
        assert!(!wizard.can_terminate_hung());
        assert!(wizard.can_retry_app("alpha"));

        let failed = QueueResult::new(
            "alpha",
            "Alpha",
            rbu_core::InstallerType::Unknown,
            QueueItemStatus::Failed,
        );
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: failed.clone(),
            },
            UiLanguage::En,
        );
        assert!(wizard.can_retry_app("alpha"));

        let succeeded = QueueResult::new(
            "beta",
            "Beta",
            rbu_core::InstallerType::Unknown,
            QueueItemStatus::Succeeded,
        );
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![failed, succeeded],
                    aborted: false,
                },
            },
            UiLanguage::En,
        );
        assert!(!wizard.queue_running);
        assert!(!wizard.can_retry_app("alpha"));
        assert!(!wizard.can_terminate_hung());
    }

    #[test]
    fn parallel_controls_keep_every_active_app_targetable() {
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.installer_type = InstallerType::Nsis;
        let mut beta = AppEntry::new("beta", "Beta", AppSource::Registry);
        beta.installer_type = InstallerType::Nsis;
        let mut store = AppEntry::new("appx:foo", "Store Foo", AppSource::AppX);
        store.installer_type = InstallerType::AppX;
        let mut wizard = WizardState::default();
        wizard.open(vec![alpha, beta, store]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Started {
                total: 3,
                dry_run: false,
            },
            UiLanguage::En,
        );
        for (app_id, display_name) in [
            ("alpha", "Alpha"),
            ("beta", "Beta"),
            ("appx:foo", "Store Foo"),
        ] {
            wizard.apply_event(
                QueueEvent::AppStarted {
                    app_id: app_id.into(),
                    display_name: display_name.into(),
                    attempt: 1,
                    command: "uninstall.exe".into(),
                },
                UiLanguage::En,
            );
        }
        assert_eq!(wizard.active_running_apps.len(), 3);
        assert!(wizard.can_terminate_app("alpha"));
        assert!(wizard.can_terminate_app("beta"));
        assert!(wizard.can_terminate_app("appx:foo"));
        wizard.note_terminate_requested("alpha");
        assert!(!wizard.can_terminate_app("alpha"));
        assert!(wizard.can_terminate_app("beta"));

        wizard.apply_event(
            QueueEvent::AppFinished {
                result: QueueResult::new(
                    "beta",
                    "Beta",
                    InstallerType::Nsis,
                    QueueItemStatus::Succeeded,
                ),
            },
            UiLanguage::En,
        );
        assert!(wizard.active_running_apps.contains_key("alpha"));
        assert!(!wizard.active_running_apps.contains_key("beta"));
        assert!(
            !wizard.can_terminate_app("alpha"),
            "alpha's earlier End process request stays consumed until it finishes"
        );

        wizard.apply_event(
            QueueEvent::AppRetrying {
                app_id: "alpha".into(),
                attempt: 2,
                exit_code: Some(1),
                delay_ms: 100,
                reason: "failed".into(),
            },
            UiLanguage::En,
        );
        assert!(!wizard.can_terminate_app("alpha"));
        assert!(wizard.can_retry_app("alpha"));
        wizard.note_retry_requested("alpha");
        assert!(
            !wizard.can_retry_app("alpha"),
            "pending wake request must hide the Retry button until the next event"
        );
    }

    #[test]
    fn manual_retry_button_stops_after_three_clicks() {
        let mut alpha = AppEntry::new("alpha", "Alpha", AppSource::Registry);
        alpha.installer_type = InstallerType::Nsis;
        let mut wizard = WizardState::default();
        wizard.open(vec![alpha]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Started {
                total: 1,
                dry_run: false,
            },
            UiLanguage::En,
        );
        let failed = QueueResult::new(
            "alpha",
            "Alpha",
            InstallerType::Nsis,
            QueueItemStatus::Failed,
        );
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: failed.clone(),
            },
            UiLanguage::En,
        );
        for attempt in 0..3 {
            assert!(
                wizard.can_retry_app("alpha"),
                "retry {attempt} should be offered"
            );
            wizard.note_retry_requested("alpha");
            assert!(!wizard.can_retry_app("alpha"));
            wizard.apply_event(
                QueueEvent::AppStarted {
                    app_id: "alpha".into(),
                    display_name: "Alpha".into(),
                    attempt: attempt + 2,
                    command: "uninstall.exe".into(),
                },
                UiLanguage::En,
            );
            wizard.apply_event(
                QueueEvent::AppFinished {
                    result: failed.clone(),
                },
                UiLanguage::En,
            );
        }
        assert!(
            !wizard.can_retry_app("alpha"),
            "the UI must honor the 3-retry cap"
        );
    }

    #[test]
    fn force_run_exposes_terminate_and_abort_stays_out_of_leftovers() {
        let mut wizard = WizardState::default();
        wizard.open_with_options(
            vec![app("alpha"), app("beta")],
            WizardOptions {
                mode: UninstallMode::Force,
                ..WizardOptions::default()
            },
        );
        wizard.confirm_test_review();
        wizard.start(UiLanguage::En);
        assert!(wizard.queue_running);
        wizard.apply_event(
            QueueEvent::Started {
                total: 2,
                dry_run: false,
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            QueueEvent::AppStarted {
                app_id: "alpha".into(),
                display_name: "Alpha".into(),
                attempt: 1,
                command: "Force Uninstall".into(),
            },
            UiLanguage::En,
        );
        assert!(wizard.can_terminate_app("alpha"));
        wizard.note_terminate_requested("alpha");
        assert!(!wizard.can_terminate_app("alpha"));

        let alpha_failed = QueueResult::new(
            "alpha",
            "Alpha",
            InstallerType::Unknown,
            QueueItemStatus::Failed,
        );
        wizard.apply_event(
            QueueEvent::AppFinished {
                result: alpha_failed.clone(),
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            QueueEvent::AppStarted {
                app_id: "beta".into(),
                display_name: "Beta".into(),
                attempt: 1,
                command: "Force Uninstall".into(),
            },
            UiLanguage::En,
        );
        assert!(wizard.can_terminate_app("beta"));

        let beta_cancelled = QueueResult::new(
            "beta",
            "Beta",
            InstallerType::Unknown,
            QueueItemStatus::Cancelled,
        );
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![alpha_failed, beta_cancelled],
                    aborted: true,
                },
            },
            UiLanguage::En,
        );
        assert!(wizard.aborted);
        assert!(!wizard.queue_running);
        assert!(!wizard.can_terminate_hung());
        let registry = sample_candidate(
            "reg",
            JunkKind::UninstallRegistryKey,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        wizard.on_leftovers(vec![registry], Vec::new());
        assert_ne!(
            wizard.step,
            WizardStep::Leftovers,
            "an aborted Force run must not auto-advance into leftovers"
        );
    }

    #[test]
    fn appx_run_exposes_terminate_and_abort_stays_out_of_leftovers() {
        let mut first = AppEntry::new("appx:one", "Store One", AppSource::AppX);
        first.installer_type = InstallerType::AppX;
        let mut second = AppEntry::new("appx:two", "Store Two", AppSource::AppX);
        second.installer_type = InstallerType::AppX;
        let mut wizard = WizardState::default();
        wizard.open(vec![first, second]);
        wizard.start(UiLanguage::En);
        wizard.apply_event(
            QueueEvent::Started {
                total: 2,
                dry_run: false,
            },
            UiLanguage::En,
        );
        wizard.apply_event(
            QueueEvent::AppStarted {
                app_id: "appx:one".into(),
                display_name: "Store One".into(),
                attempt: 1,
                command: "RemovePackageAsync(One)".into(),
            },
            UiLanguage::En,
        );
        assert!(wizard.can_terminate_app("appx:one"));
        wizard.note_terminate_requested("appx:one");
        assert!(!wizard.can_terminate_app("appx:one"));
        let cancelled_one = QueueResult::new(
            "appx:one",
            "Store One",
            InstallerType::AppX,
            QueueItemStatus::Cancelled,
        );
        let cancelled_two = QueueResult::new(
            "appx:two",
            "Store Two",
            InstallerType::AppX,
            QueueItemStatus::Cancelled,
        );
        wizard.apply_event(
            QueueEvent::Finished {
                summary: QueueSummary {
                    results: vec![cancelled_one, cancelled_two],
                    aborted: true,
                },
            },
            UiLanguage::En,
        );
        assert!(wizard.aborted);
        assert!(!wizard.queue_running);
        assert!(!wizard.can_terminate_hung());
        wizard.on_leftovers(Vec::new(), Vec::new());
        assert_ne!(wizard.step, WizardStep::Leftovers);
    }

    #[test]
    fn loaded_commands_need_fresh_consent_for_current_options() {
        let mut wizard = WizardState::default();
        wizard.open(vec![app("a")]);
        wizard.options.pre_uninstall_command = "before.exe".into();
        assert!(wizard.start(UiLanguage::En).is_empty());
        wizard.approved_commands = Some(wizard.options.clone());
        assert!(wizard.can_execute());
        wizard.options.post_uninstall_command = "after.exe".into();
        assert!(!wizard.can_execute());
        wizard.open(vec![app("a")]);
        assert!(wizard.approved_commands.is_none());
    }

    #[test]
    fn concurrent_prompts_keep_their_own_deadlines_and_force_forgets_auto_kill() {
        let mut wizard = WizardState::default();
        wizard.options.kill_locking = true;
        wizard.set_mode(UninstallMode::Force);
        assert!(!wizard.options.kill_locking);
        let now = std::time::Instant::now();
        for (request_id, app_id) in [(1, "one"), (2, "two")] {
            wizard.apply_event(
                QueueEvent::AppAwaitingKillConsent {
                    request_id,
                    requested_at: now,
                    app_id: app_id.into(),
                    display_name: app_id.into(),
                    processes: vec![],
                    timeout_ms: request_id * 1000,
                },
                UiLanguage::En,
            );
        }
        let later = now + std::time::Duration::from_secs(1);
        assert_eq!(wizard.consent[0].remaining_seconds(later), 0);
        wizard.consent.retain(|p| p.remaining_seconds(later) > 0);
        assert_eq!(wizard.consent[0].request_id, 2);
        assert_eq!(wizard.consent[0].remaining_seconds(later), 1);
    }

    #[test]
    fn bounded_log_exports_every_message_and_resets() {
        let mut log = super::RunLog::default();
        for i in 0..5000 {
            log.push(i.to_string());
        }
        assert_eq!(log.visible().len(), 1024);
        assert_eq!(log.visible()[0], "3976");
        assert_eq!(
            log.export(),
            (0..5000)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        );
        log.clear();
        assert!(log.export().is_empty() && !log.has_archive());
    }
}
