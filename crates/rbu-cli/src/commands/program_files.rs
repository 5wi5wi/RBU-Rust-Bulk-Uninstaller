//! `rbu program-files`: scan unclaimed Program Files folders and remove safe ones.

use std::path::PathBuf;

use rbu_core::{DeleteMode, ProgramFilesCandidate, ProgramFilesDeletion, ProgramFilesReport};
use serde::Serialize;

use crate::cli::ProgramFilesArgs;
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

#[derive(Serialize)]
struct DeletionView {
    path: PathBuf,
    outcome: Option<&'static str>,
    error: Option<String>,
}

#[derive(Serialize)]
struct ProgramFilesOutput {
    dry_run: bool,
    /// True when the command was asked to delete rather than only to scan.
    remove: bool,
    delete_mode: &'static str,
    report: ProgramFilesReport,
    /// Folders the run would delete (dry run) or did delete.
    targets: Vec<PathBuf>,
    deletions: Vec<DeletionView>,
}

pub fn run(args: ProgramFilesArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    validate(&args)?;

    let discovered = context.discovery().discover();
    for failure in &discovered.failures {
        output::diagnostic(format_args!(
            "warning: {}: {}",
            failure.provider, failure.message
        ));
    }
    if args.remove || args.dry_run {
        discovered
            .check_owners()
            .map_err(|error| CommandError::fatal(error, args.json))?;
    }
    let remaining = discovered.apps;

    let scanner = rbu_core::ProgramFilesScanner::new(context.fs.clone(), &context.paths)
        .with_services(context.registry.clone());
    let report = scanner.scan(&remaining);
    let targets = select_targets(&report.candidates, &args);

    for requested in &args.path {
        if !targets.iter().any(|target| same_path(requested, target)) {
            return Err(CommandError::fatal(
                format!(
                    "Not a reviewed, unclaimed folder at the requested confidence: {}",
                    requested.display()
                ),
                args.json,
            ));
        }
    }
    let reviewed: Vec<_> = report
        .candidates
        .iter()
        .filter(|item| targets.contains(&item.path))
        .cloned()
        .collect();
    let mode = if args.permanent {
        DeleteMode::Permanent
    } else {
        DeleteMode::RecycleBin
    };
    let deletions = if args.remove && !args.dry_run {
        let current = context
            .discovery()
            .discover()
            .into_owners()
            .map_err(|error| CommandError::fatal(error, args.json))?;
        scanner.delete_reviewed(
            &reviewed,
            args.min_confidence,
            &current,
            context.remover.as_ref(),
            mode,
        )
    } else {
        Vec::new()
    };

    let status = status_for(&deletions);
    render(
        &ProgramFilesOutput {
            dry_run: args.dry_run,
            remove: args.remove,
            delete_mode: delete_mode_label(mode),
            report,
            targets,
            deletions: deletions.iter().map(deletion_view).collect(),
        },
        &args,
        &deletions,
    )?;
    Ok(status)
}

/// A run where some folders could not be removed is partial; if every
/// attempted removal failed, the command reports total failure.
fn status_for(deletions: &[ProgramFilesDeletion]) -> ExitStatus {
    let failed = deletions
        .iter()
        .filter(|deletion| deletion.error.is_some())
        .count();
    ExitStatus::for_actions(deletions.len().saturating_sub(failed), failed)
}

/// Reject combinations that would silently ignore an option.
fn validate(args: &ProgramFilesArgs) -> Result<(), CommandError> {
    if args.all && !args.remove && !args.dry_run {
        return Err(CommandError::usage_json(
            "--all needs --remove (to delete) or --dry-run (to preview)",
            args.json,
        ));
    }
    if !args.path.is_empty() && !args.remove && !args.dry_run {
        return Err(CommandError::usage_json(
            "--path needs --remove (to delete) or --dry-run (to preview)",
            args.json,
        ));
    }
    if args.all && !args.path.is_empty() {
        return Err(CommandError::usage_json(
            "--all and --path cannot be combined; --all already covers every reported folder",
            args.json,
        ));
    }
    if args.permanent && !args.remove {
        return Err(CommandError::usage_json(
            "--permanent only applies when --remove deletes something",
            args.json,
        ));
    }
    Ok(())
}

fn same_path(left: &std::path::Path, right: &std::path::Path) -> bool {
    left == right
        || left
            .to_str()
            .zip(right.to_str())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// The folders a removal run would touch.
///
/// Explicit `--path` targets win; otherwise the default selection is the empty
/// folders, and `--all` widens that to every folder at or above the confidence
/// floor.
fn select_targets(candidates: &[ProgramFilesCandidate], args: &ProgramFilesArgs) -> Vec<PathBuf> {
    if !args.remove && !args.dry_run {
        return Vec::new();
    }
    candidates
        .iter()
        .filter(|candidate| candidate.confidence >= args.min_confidence)
        .filter(|candidate| candidate.confidence != rbu_core::ConfidenceLevel::Bad)
        .filter(|candidate| {
            if args.path.is_empty() {
                candidate.selected_by_default || (args.all && !candidate.contains_personal_files())
            } else {
                args.path
                    .iter()
                    .any(|requested| same_path(requested, &candidate.path))
            }
        })
        .map(|candidate| candidate.path.clone())
        .collect()
}

/// Folders excluded from `--all` specifically because personal files were detected.
fn skipped_personal_data_candidates<'a>(
    candidates: &'a [ProgramFilesCandidate],
    args: &ProgramFilesArgs,
) -> Vec<&'a ProgramFilesCandidate> {
    if !args.all || (!args.remove && !args.dry_run) {
        return Vec::new();
    }
    candidates
        .iter()
        .filter(|candidate| candidate.confidence >= args.min_confidence)
        .filter(|candidate| candidate.confidence != rbu_core::ConfidenceLevel::Bad)
        .filter(|candidate| !candidate.selected_by_default && candidate.contains_personal_files())
        .collect()
}

/// Selected targets that carry personal files (only possible via explicit `--path`).
fn selected_personal_data_warnings(
    candidates: &[ProgramFilesCandidate],
    targets: &[PathBuf],
) -> Vec<(PathBuf, String)> {
    candidates
        .iter()
        .filter(|candidate| {
            targets
                .iter()
                .any(|target| same_path(target, &candidate.path))
        })
        .filter_map(|candidate| {
            candidate
                .personal_data_warning()
                .map(|warning| (candidate.path.clone(), warning))
        })
        .collect()
}

fn delete_mode_label(mode: DeleteMode) -> &'static str {
    match mode {
        DeleteMode::RecycleBin => "recycle-bin",
        DeleteMode::Permanent => "permanent",
    }
}

fn deletion_view(deletion: &ProgramFilesDeletion) -> DeletionView {
    DeletionView {
        path: deletion.path.clone(),
        outcome: deletion.outcome.map(|outcome| match outcome {
            rbu_core::RemoveOutcome::Recycled => "recycled",
            rbu_core::RemoveOutcome::PermanentlyDeleted => "permanently-deleted",
        }),
        error: deletion.error.clone(),
    }
}

fn render(
    output: &ProgramFilesOutput,
    args: &ProgramFilesArgs,
    deletions: &[ProgramFilesDeletion],
) -> Result<(), CommandError> {
    if args.json {
        return output::print_json(output, true);
    }

    let mut text = String::from("CONFIDENCE\tEMPTY\tSIZE\tPATH\n");
    let mut shown = 0usize;
    for candidate in &output.report.candidates {
        if candidate.confidence < args.min_confidence {
            continue;
        }
        shown += 1;
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            candidate.confidence.label(),
            if candidate.empty { "yes" } else { "no" },
            candidate.size_bytes,
            output::cell(&candidate.path.display().to_string()),
        ));
    }
    text.push_str(&format!(
        "\n{shown} candidate(s) shown ({} scanned), {} failure(s)\n",
        output.report.candidates.len(),
        output.report.failures.len()
    ));

    if output.remove || output.dry_run {
        let skipped_personal = skipped_personal_data_candidates(&output.report.candidates, args);
        for candidate in &skipped_personal {
            if let Some(warning) = candidate.personal_data_warning() {
                output::diagnostic(format_args!(
                    "warning: skipped {} under --all ({warning}); pass --path explicitly to remove it",
                    candidate.path.display()
                ));
            }
        }
        let selected_personal =
            selected_personal_data_warnings(&output.report.candidates, &output.targets);
        for (path, warning) in &selected_personal {
            output::diagnostic(format_args!("warning: {}: {warning}", path.display()));
        }
        text.push_str(&format!(
            "\n{} target(s), {} mode{} (empty folders use non-recursive removal only, without the Recycle Bin)\n",
            output.targets.len(),
            output.delete_mode,
            if output.dry_run { " (dry run)" } else { "" },
        ));
        if !skipped_personal.is_empty() {
            text.push_str(&format!(
                "note: {} folder(s) containing personal files were excluded from --all (use --path after review)\n",
                skipped_personal.len()
            ));
        }
        if output.dry_run {
            for path in &output.targets {
                let marker = selected_personal
                    .iter()
                    .find(|(p, _)| same_path(p, path))
                    .map(|(_, w)| format!("\t[personal data: {w}]"))
                    .unwrap_or_default();
                text.push_str(&format!("would remove\t{}{marker}\n", path.display()));
            }
        } else {
            for deletion in deletions {
                text.push_str(&format!(
                    "{}\t{}\t{}\n",
                    if deletion.error.is_some() {
                        "failed"
                    } else {
                        "removed"
                    },
                    output::cell(&deletion.path.display().to_string()),
                    output::cell(deletion.error.as_deref().unwrap_or("")),
                ));
            }
        }
    }
    for failure in &output.report.failures {
        output::diagnostic(format_args!(
            "warning: {}: {}",
            failure.label, failure.message
        ));
    }
    output::print_text(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::ConfidenceLevel;

    fn candidate(name: &str, confidence: ConfidenceLevel, selected: bool) -> ProgramFilesCandidate {
        ProgramFilesCandidate {
            path: PathBuf::from(format!(r"c:\Program Files\{name}")),
            size_bytes: 10,
            file_count: 1,
            confidence,
            reasons: vec!["test".into()],
            selected_by_default: selected,
            contents: None,
            empty: selected,
        }
    }

    fn args() -> ProgramFilesArgs {
        ProgramFilesArgs {
            yes: false,
            remove: false,
            all: false,
            path: Vec::new(),
            min_confidence: ConfidenceLevel::Good,
            permanent: false,
            dry_run: false,
            json: false,
        }
    }

    #[test]
    fn listing_mode_selects_nothing() {
        let candidates = vec![candidate("Empty", ConfidenceLevel::VeryGood, true)];
        assert!(select_targets(&candidates, &args()).is_empty());
    }

    #[test]
    fn remove_targets_the_default_selection_at_or_above_the_floor() {
        let candidates = vec![
            candidate("Empty", ConfidenceLevel::VeryGood, true),
            candidate("Leftover", ConfidenceLevel::Questionable, false),
        ];
        let mut options = args();
        options.remove = true;
        assert_eq!(
            select_targets(&candidates, &options),
            [PathBuf::from(r"c:\Program Files\Empty")]
        );
    }

    #[test]
    fn all_widens_the_target_set_to_the_confidence_floor() {
        let candidates = vec![
            candidate("Empty", ConfidenceLevel::VeryGood, true),
            candidate("Leftover", ConfidenceLevel::Questionable, false),
            candidate("Junk", ConfidenceLevel::Bad, false),
        ];
        let mut options = args();
        options.remove = true;
        options.all = true;
        options.min_confidence = ConfidenceLevel::Bad;
        // Even the lowest requested floor must not opt in to blocked folders.
        assert_eq!(select_targets(&candidates, &options).len(), 2);

        options.min_confidence = ConfidenceLevel::Questionable;
        assert_eq!(select_targets(&candidates, &options).len(), 2);
    }

    #[test]
    fn dry_run_previews_the_same_default_selection() {
        let candidates = vec![candidate("Empty", ConfidenceLevel::VeryGood, true)];
        let mut options = args();
        options.dry_run = true;
        assert_eq!(select_targets(&candidates, &options).len(), 1);
    }

    #[test]
    fn explicit_paths_require_a_scanned_candidate_and_respect_the_floor() {
        let candidates = vec![
            candidate("Empty", ConfidenceLevel::VeryGood, true),
            candidate("Chosen", ConfidenceLevel::Questionable, false),
        ];
        let mut options = args();
        options.remove = true;
        options.path = vec![PathBuf::from(r"c:\Program Files\Unknown")];
        assert!(select_targets(&candidates, &options).is_empty());
        options.path = vec![PathBuf::from(r"c:\Program Files\Chosen")];
        assert!(select_targets(&candidates, &options).is_empty());
        options.min_confidence = ConfidenceLevel::Questionable;
        assert_eq!(select_targets(&candidates, &options), options.path);
        options.remove = false;
        options.dry_run = true;
        assert_eq!(select_targets(&candidates, &options), options.path);
    }

    #[test]
    fn validate_rejects_options_that_would_be_ignored() {
        let mut all_without_action = args();
        all_without_action.all = true;
        assert!(validate(&all_without_action).is_err());

        let mut path_without_action = args();
        path_without_action.path = vec![PathBuf::from(r"c:\Program Files\Chosen")];
        assert!(validate(&path_without_action).is_err());

        let mut permanent_without_remove = args();
        permanent_without_remove.permanent = true;
        assert!(validate(&permanent_without_remove).is_err());

        let mut both = args();
        both.remove = true;
        both.all = true;
        both.path = vec![PathBuf::from(r"c:\Program Files\Chosen")];
        assert!(validate(&both).is_err());
    }

    #[test]
    fn deletion_exit_status_counts_successes_and_failures() {
        let success = ProgramFilesDeletion {
            path: PathBuf::from(r"C:\Program Files\Empty"),
            outcome: Some(rbu_core::RemoveOutcome::PermanentlyDeleted),
            error: None,
        };
        let failure = ProgramFilesDeletion::failed(
            PathBuf::from(r"C:\Program Files\Locked"),
            "directory is not empty",
        );
        assert_eq!(status_for(&[]), ExitStatus::Success);
        assert_eq!(
            status_for(std::slice::from_ref(&success)),
            ExitStatus::Success
        );
        assert_eq!(
            status_for(std::slice::from_ref(&failure)),
            ExitStatus::Failure
        );
        assert_eq!(status_for(&[success, failure.clone()]), ExitStatus::Partial);
        assert_eq!(status_for(&[failure.clone(), failure]), ExitStatus::Failure);
    }

    #[test]
    fn f07_refused_recycle_has_no_success_outcome() {
        let failed = ProgramFilesDeletion::failed(
            PathBuf::from(r"C:\Program Files\Example"),
            "Recycle Bin transfer failed",
        );
        let value = serde_json::to_value(deletion_view(&failed)).unwrap();
        assert!(value["outcome"].is_null());
        assert_eq!(value["error"], "Recycle Bin transfer failed");
    }

    #[test]
    fn json_keeps_the_documented_shape() {
        let output = ProgramFilesOutput {
            dry_run: true,
            remove: false,
            delete_mode: "recycle-bin",
            report: ProgramFilesReport {
                candidates: vec![candidate("Empty", ConfidenceLevel::VeryGood, true)],
                failures: Vec::new(),
                roots: vec![PathBuf::from(r"c:\Program Files")],
            },
            targets: vec![PathBuf::from(r"c:\Program Files\Empty")],
            deletions: vec![DeletionView {
                path: PathBuf::from(r"c:\Program Files\Empty"),
                outcome: Some("recycled"),
                error: None,
            }],
        };
        let value = serde_json::to_value(output).unwrap();
        assert_eq!(value["dry_run"], true);
        assert_eq!(value["delete_mode"], "recycle-bin");
        assert_eq!(value["targets"][0], r"c:\Program Files\Empty");
        assert_eq!(value["deletions"][0]["outcome"], "recycled");
        assert_eq!(value["report"]["candidates"][0]["empty"], true);
    }

    #[test]
    fn validate_accepts_the_documented_combinations() {
        let mut remove_all = args();
        remove_all.remove = true;
        remove_all.all = true;
        remove_all.permanent = true;
        assert!(validate(&remove_all).is_ok());

        let mut preview = args();
        preview.dry_run = true;
        preview.path = vec![PathBuf::from(r"c:\Program Files\Chosen")];
        assert!(validate(&preview).is_ok());
    }

    #[test]
    fn all_skips_personal_data_while_explicit_path_flags_warning() {
        let mut personal = candidate("PersonalApp", ConfidenceLevel::Questionable, false);
        personal.contents = Some(std::sync::Arc::new(rbu_core::safety::FolderPreview {
            subfolders: 0,
            entries: vec![rbu_core::safety::PreviewEntry {
                depth: 0,
                name: "notes.pdf".into(),
                bytes: Some(512),
                modified: None,
            }],
        }));
        let candidates = vec![
            candidate("Empty", ConfidenceLevel::VeryGood, true),
            personal.clone(),
        ];

        let mut all_opts = args();
        all_opts.dry_run = true;
        all_opts.all = true;
        all_opts.min_confidence = ConfidenceLevel::Questionable;
        let all_targets = select_targets(&candidates, &all_opts);
        assert_eq!(all_targets, vec![PathBuf::from(r"c:\Program Files\Empty")]);
        let skipped = skipped_personal_data_candidates(&candidates, &all_opts);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].path, personal.path);

        let mut path_opts = args();
        path_opts.dry_run = true;
        path_opts.min_confidence = ConfidenceLevel::Questionable;
        path_opts.path = vec![personal.path.clone()];
        let path_targets = select_targets(&candidates, &path_opts);
        assert_eq!(path_targets, vec![personal.path.clone()]);
        let warnings = selected_personal_data_warnings(&candidates, &path_targets);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].1.contains("notes.pdf"), "{}", warnings[0].1);
    }
}
