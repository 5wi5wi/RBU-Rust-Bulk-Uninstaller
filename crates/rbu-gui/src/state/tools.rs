use std::collections::BTreeSet;
use std::path::PathBuf;

use rbu_core::{ConfidenceLevel, ProgramFilesCandidate, ProgramFilesReport};

use crate::worker::FolderDeletion;

pub const DEFAULT_RESTORE_DESCRIPTION: &str = "RBU manual restore point";
pub const MAX_RESTORE_DESCRIPTION: usize = 200;

#[derive(Default)]
pub struct ToolsState {
    pub program_files: ProgramFilesState,
    pub restore: RestorePointState,
}

#[derive(Default)]
pub struct ProgramFilesState {
    pub open: bool,
    pub scanning: bool,
    pub deleting: bool,
    pub report: Option<ProgramFilesReport>,
    pub selected: BTreeSet<PathBuf>,
    pub deletions: Vec<FolderDeletion>,
    pub error: Option<String>,
    /// First activation of `Delete selected` arms the inline confirmation, the
    /// same two-step friction the history modal uses for `Clear history`.
    pub delete_armed: bool,
}

impl ProgramFilesState {
    pub fn begin(&mut self) {
        self.open = true;
        self.begin_scan();
    }

    pub fn begin_scan(&mut self) {
        self.scanning = true;
        self.deleting = false;
        self.report = None;
        self.selected.clear();
        self.deletions.clear();
        self.error = None;
        self.delete_armed = false;
    }

    pub fn on_ready(&mut self, report: ProgramFilesReport) {
        self.scanning = false;
        self.selected = report
            .candidates
            .iter()
            .filter(|candidate| candidate.selected_by_default)
            .map(|candidate| candidate.path.clone())
            .collect();
        self.report = Some(report);
        self.delete_armed = false;
    }

    pub fn begin_delete(&mut self) {
        self.deleting = true;
        self.error = None;
        self.delete_armed = false;
    }

    pub fn on_deleted(&mut self, deletions: Vec<FolderDeletion>, report: ProgramFilesReport) {
        self.deleting = false;
        self.deletions = deletions;
        self.on_ready(report);
    }

    pub fn on_failed(&mut self, message: String) {
        self.scanning = false;
        self.deleting = false;
        self.error = Some(message);
    }

    pub fn toggle(&mut self, path: &PathBuf) {
        if !self.selected.remove(path) {
            self.selected.insert(path.clone());
        }
        // A changed target set invalidates an armed confirmation.
        self.delete_armed = false;
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected.iter().cloned().collect()
    }

    pub fn selected_size(&self) -> u64 {
        let Some(report) = &self.report else {
            return 0;
        };
        report
            .candidates
            .iter()
            .filter(|candidate| self.selected.contains(&candidate.path))
            .fold(0, |total, candidate| {
                total.saturating_add(candidate.size_bytes)
            })
    }
}

pub fn is_selectable(candidate: &ProgramFilesCandidate) -> bool {
    candidate.confidence != ConfidenceLevel::Bad
}

#[derive(Default)]
pub struct RestorePointState {
    pub open: bool,
    pub description: String,
    pub busy: bool,
    pub focus_pending: bool,
    pub result: Option<Result<String, String>>,
}

impl RestorePointState {
    pub fn begin(&mut self) {
        self.open = true;
        self.description = DEFAULT_RESTORE_DESCRIPTION.to_string();
        self.busy = false;
        self.focus_pending = true;
        self.result = None;
    }

    pub fn begin_create(&mut self) -> Option<String> {
        let description = sanitize_restore_description(&self.description)?;
        self.description = description.clone();
        self.busy = true;
        self.result = None;
        Some(description)
    }

    pub fn on_finished(&mut self, result: Result<(), String>) {
        self.busy = false;
        self.result = Some(result.map(|()| {
            format!(
                "Restore point \"{}\" created successfully.",
                self.description
            )
        }));
    }
}

pub fn sanitize_restore_description(input: &str) -> Option<String> {
    let mut output = String::new();
    let mut last_space = false;
    for character in input.trim().chars() {
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if character.is_whitespace() {
            if !output.is_empty() && !last_space {
                output.push(' ');
                last_space = true;
            }
        } else {
            output.push(character);
            last_space = false;
            if output.chars().count() >= MAX_RESTORE_DESCRIPTION {
                break;
            }
        }
    }
    let output = output.trim_end();
    if output.is_empty() {
        None
    } else {
        Some(output.to_string())
    }
}

pub fn restore_point_error(code: u32) -> String {
    match code {
        5 | 0x8007_0005 => {
            "Access denied. Restart RBU as administrator and try again.".to_string()
        }
        1056 | 0x8007_0424 => {
            "System Restore is not available on this PC. Check that System Protection is enabled."
                .to_string()
        }
        1058 | 0x8007_0422 => {
            "System Protection is disabled for this drive. Enable it in System Properties and try again."
                .to_string()
        }
        1062 | 0x8007_0426 => {
            "The System Restore service is not running. Start it and try again.".to_string()
        }
        _ => format!(
            "Windows rejected the restore point (code 0x{code:08X}). If System Protection is disabled or a restore point was created in the last 24 hours, wait and try again."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use rbu_core::{ProgramFilesCandidate, ProgramFilesReport};

    fn candidate(name: &str, confidence: ConfidenceLevel, selected: bool) -> ProgramFilesCandidate {
        ProgramFilesCandidate {
            path: PathBuf::from(format!("C:\\Program Files\\{name}")),
            size_bytes: 1024,
            file_count: 1,
            confidence,
            reasons: vec!["test".into()],
            selected_by_default: selected,
            empty: false,
        }
    }

    fn report(candidates: Vec<ProgramFilesCandidate>) -> ProgramFilesReport {
        ProgramFilesReport {
            candidates,
            failures: Vec::new(),
            roots: Vec::new(),
        }
    }

    #[test]
    fn sanitizes_restore_description() {
        assert_eq!(sanitize_restore_description("   "), None);
        assert_eq!(
            sanitize_restore_description("  before\tupdate \r\n test  ").as_deref(),
            Some("before update test")
        );
        let long = "x".repeat(250);
        assert_eq!(
            sanitize_restore_description(&long).unwrap().chars().count(),
            MAX_RESTORE_DESCRIPTION
        );
    }

    #[test]
    fn maps_restore_point_errors() {
        assert!(restore_point_error(1058).contains("disabled"));
        assert!(restore_point_error(5).contains("Access denied"));
        assert!(restore_point_error(0x1234_5678).contains("0x12345678"));
        assert!(restore_point_error(0x1234_5678).contains("24 hours"));
    }

    #[test]
    fn preselects_only_safe_candidates() {
        let mut state = ProgramFilesState::default();
        state.on_ready(report(vec![
            candidate("Empty", ConfidenceLevel::VeryGood, true),
            candidate("Leftover", ConfidenceLevel::Questionable, false),
        ]));

        assert!(!state.scanning);
        assert_eq!(
            state.selected_paths(),
            vec![PathBuf::from("C:\\Program Files\\Empty")]
        );
    }

    #[test]
    fn delete_refreshes_and_drops_stale_selection() {
        let mut state = ProgramFilesState::default();
        state.on_ready(report(vec![
            candidate("Empty", ConfidenceLevel::VeryGood, true),
            candidate("Leftover", ConfidenceLevel::Questionable, false),
        ]));
        state.toggle(&PathBuf::from("C:\\Program Files\\Leftover"));
        state.begin_delete();
        assert!(state.deleting);

        state.on_deleted(Vec::new(), report(Vec::new()));

        assert!(!state.deleting);
        assert!(state.selected.is_empty());
        assert!(state.report.unwrap().candidates.is_empty());
    }

    #[test]
    fn restore_state_transitions() {
        let mut state = RestorePointState::default();
        state.begin();
        assert_eq!(state.description, DEFAULT_RESTORE_DESCRIPTION);
        assert!(state.focus_pending);

        state.description = "  manual  point  ".into();
        assert_eq!(state.begin_create().as_deref(), Some("manual point"));
        assert!(state.busy);
        assert!(state.result.is_none());

        state.on_finished(Ok(()));
        assert!(!state.busy);
        assert!(state.result.unwrap().unwrap().contains("manual point"));
    }
}
