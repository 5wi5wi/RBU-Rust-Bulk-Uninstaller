//! `rbu self-clean`: remove RBU's own footprint for portable and Scoop users.

use rbu_core::{CleanupMode, CleanupRoots, SelfCleanReport};

use crate::cli::SelfCleanArgs;
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

pub fn run(args: SelfCleanArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    let mode = validate(&args)?;
    let Some(roots) = CleanupRoots::detect() else {
        return Err(CommandError::fatal(
            "could not resolve %APPDATA%, %LOCALAPPDATA%, or %TEMP% for self-clean",
            args.json,
        ));
    };
    let owner = std::env::current_exe()
        .map_err(|e| CommandError::fatal(e.to_string(), args.json))?
        .with_file_name("rbu-gui.exe");
    let report = roots.cleanup_with_registry(
        &owner,
        mode,
        args.dry_run,
        Some(context.registry.as_ref()),
        Some(context.registry_writer.as_ref()),
    );
    render(&report, args.json)?;
    Ok(status_for(&report))
}

fn status_for(report: &SelfCleanReport) -> ExitStatus {
    ExitStatus::for_actions(report.removed, report.failed)
}

fn validate(args: &SelfCleanArgs) -> Result<CleanupMode, CommandError> {
    if args.all && args.cache_only {
        return Err(CommandError::usage_json(
            "--all and --cache-only cannot be combined",
            args.json,
        ));
    }
    if args.all && !args.yes && !args.dry_run {
        return Err(CommandError::usage_json(
            "--all deletes RBU user data; pass --yes or preview with --dry-run",
            args.json,
        ));
    }
    if args.all {
        Ok(CleanupMode::All)
    } else {
        Ok(CleanupMode::CacheOnly)
    }
}

fn render(report: &SelfCleanReport, json: bool) -> Result<(), CommandError> {
    if json {
        return output::print_json(report, true);
    }

    let mut text = format!("mode: {}", report.mode.label());
    if report.dry_run {
        text.push_str(" (dry run)");
    }
    text.push('\n');
    for entry in &report.entries {
        if let Some(error) = &entry.error {
            text.push_str(&format!(
                "failed\t{}\t{}\t{error}\n",
                category_label(entry.category),
                entry.path.display()
            ));
        } else if entry.existed {
            let verb = if report.dry_run {
                "would remove"
            } else if entry.removed {
                "removed"
            } else {
                "kept"
            };
            text.push_str(&format!(
                "{verb}\t{}\t{}\n",
                category_label(entry.category),
                entry.path.display()
            ));
        }
    }
    let existing = report.entries.iter().filter(|entry| entry.existed).count();
    if report.dry_run {
        text.push_str(&format!(
            "\n{existing} path(s) would be removed; nothing was deleted\n"
        ));
    } else {
        text.push_str(&format!(
            "\n{} removed, {} failed\n",
            report.removed, report.failed
        ));
    }
    output::print_text(&text)
}

fn category_label(category: rbu_core::FootprintCategory) -> &'static str {
    match category {
        rbu_core::FootprintCategory::RuntimeCache => "cache",
        rbu_core::FootprintCategory::TempUpdater => "temp",
        rbu_core::FootprintCategory::UserData => "user-data",
    }
}

#[cfg(test)]
mod tests {
    use super::{status_for, validate};
    use crate::cli::SelfCleanArgs;
    use crate::exit::ExitStatus;
    use rbu_core::footprint::CleanupEntry;
    use rbu_core::{CleanupMode, FootprintCategory, SelfCleanReport};

    fn args(cache_only: bool, all: bool, dry_run: bool, yes: bool) -> SelfCleanArgs {
        SelfCleanArgs {
            dry_run,
            cache_only,
            all,
            yes,
            json: false,
        }
    }

    #[test]
    fn all_requires_yes_unless_dry_run() {
        assert!(validate(&args(false, true, false, false)).is_err());
        assert!(validate(&args(false, true, false, true)).is_ok());
        assert!(validate(&args(false, true, true, false)).is_ok());
    }

    #[test]
    fn exit_status_distinguishes_total_failure_mixed_and_success() {
        let entry = |removed: bool, error: Option<&str>| CleanupEntry {
            path: std::path::PathBuf::from(r"C:\rbu\state.json"),
            category: FootprintCategory::UserData,
            existed: true,
            removed,
            error: error.map(str::to_owned),
        };
        let report = |entries: Vec<CleanupEntry>| {
            let removed = entries.iter().filter(|entry| entry.removed).count();
            let failed = entries.iter().filter(|entry| entry.error.is_some()).count();
            SelfCleanReport {
                mode: CleanupMode::All,
                dry_run: false,
                entries,
                removed,
                failed,
            }
        };
        assert_eq!(status_for(&report(vec![])), ExitStatus::Success);
        assert_eq!(
            status_for(&report(vec![entry(true, None)])),
            ExitStatus::Success
        );
        assert_eq!(
            status_for(&report(vec![entry(false, None)])),
            ExitStatus::Success,
            "a preserved entry without an error is not a failure"
        );
        assert_eq!(
            status_for(&report(vec![entry(false, Some("denied"))])),
            ExitStatus::Failure
        );
        assert_eq!(
            status_for(&report(vec![
                entry(true, None),
                entry(false, Some("denied"))
            ])),
            ExitStatus::Partial
        );
    }

    #[test]
    fn validation_errors_keep_json_mode() {
        let mut conflicting = args(false, true, false, true);
        conflicting.cache_only = true;
        conflicting.json = true;
        let error = validate(&conflicting).unwrap_err();
        assert!(error.usage && error.json, "{error:?}");
        let mut unconfirmed = args(false, true, false, false);
        unconfirmed.json = true;
        let error = validate(&unconfirmed).unwrap_err();
        assert!(error.usage && error.json, "{error:?}");
    }

    #[test]
    fn default_and_cache_only_select_cache_cleanup() {
        assert_eq!(
            validate(&args(false, false, false, false)).unwrap(),
            CleanupMode::CacheOnly
        );
        assert_eq!(
            validate(&args(true, false, false, false)).unwrap(),
            CleanupMode::CacheOnly
        );
        assert_eq!(
            validate(&args(false, true, false, true)).unwrap(),
            CleanupMode::All
        );
        assert!(validate(&args(true, true, true, true)).is_err());
    }
}
