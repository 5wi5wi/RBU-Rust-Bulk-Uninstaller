use std::collections::BTreeSet;

use rbu_core::{
    AppEntry, ConfidenceLevel, JunkCandidate, JunkFailure, JunkKind, LockingProcess, QueueEvent,
    QueueItemStatus, QueueResult, QueueSummary, UninstallOptions,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardStep {
    Review,
    Options,
    Running,
    Leftovers,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        }
    }
}

impl WizardState {
    pub fn open(&mut self, apps: Vec<AppEntry>) {
        if apps.is_empty() {
            return;
        }
        self.open = true;
        self.step = WizardStep::Review;
        self.apps = apps;
        self.options = WizardOptions::default();
        self.log.clear();
        self.results.clear();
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
    }

    pub fn close(&mut self) {
        self.open = false;
        self.consent = None;
    }

    pub fn is_active(&self) -> bool {
        self.open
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
        self.step = WizardStep::Leftovers;
        self.leftover_scanning = true;
        self.leftovers.clear();
        self.leftover_selected.clear();
        self.leftover_failures.clear();
    }

    pub fn on_leftovers(&mut self, leftovers: Vec<JunkCandidate>, failures: Vec<JunkFailure>) {
        self.step = WizardStep::Leftovers;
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
        self.cleanup = Some(report);
        self.step = WizardStep::Done;
    }

    pub fn on_cleanup_failure(&mut self, message: String) {
        self.cleanup_pending = false;
        self.error = Some(message);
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
    use super::{
        is_selectable, leftover_scan_inputs, sample_candidate, WizardOptions, WizardState,
        WizardStep,
    };
    use rbu_core::{
        AppEntry, AppSource, ConfidenceLevel, InstallerType, JunkKind, QueueEvent, QueueItemStatus,
        QueueResult, QueueSummary,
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
}
