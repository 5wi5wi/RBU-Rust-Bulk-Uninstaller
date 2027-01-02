use std::collections::HashSet;

use serde::Serialize;

use rbu_core::quarantine::{QuarantineApp, QuarantineBatch};
use rbu_core::{StartupEntry, StartupError};

use crate::cli::{StartupArgs, StartupCommand, StartupListArgs, StartupMutateArgs};
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

#[derive(Serialize)]
struct StartupOutcome {
    id: String,
    name: String,
    action: &'static str,
    status: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    quarantine_directory: Option<String>,
}

pub fn run(args: StartupArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    match args.command {
        StartupCommand::List(args) => list(args, context),
        StartupCommand::Disable(args) => mutate(args, context, "disable", Some(false)),
        StartupCommand::Enable(args) => mutate(args, context, "enable", Some(true)),
        StartupCommand::Delete(args) => mutate(args, context, "delete", None),
    }
}

fn list(args: StartupListArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    let listing = context.startup.list();
    if args.json {
        return output::print_json(&listing, true).map(|()| ExitStatus::Success);
    }

    let mut text = String::from("ENABLED\tSOURCE\tSCOPE\tNAME\tID\tCOMMAND\tLOCATION\n");
    for entry in &listing.entries {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            if entry.enabled { "yes" } else { "no" },
            entry.source.label(),
            entry.scope.label(),
            output::cell(&entry.name),
            entry.id,
            output::cell(&entry.command),
            output::cell(&entry.location),
        ));
    }
    for failure in &listing.failures {
        output::diagnostic(format_args!(
            "warning: {}: {}",
            failure.source.label(),
            failure.message
        ));
    }
    text.push_str(&format!(
        "\n{} startup entr{}\n",
        listing.entries.len(),
        if listing.entries.len() == 1 {
            "y"
        } else {
            "ies"
        }
    ));
    output::print_text(&text).map(|()| ExitStatus::Success)
}

fn mutate(
    args: StartupMutateArgs,
    context: &Context,
    action: &'static str,
    enabled: Option<bool>,
) -> Result<ExitStatus, CommandError> {
    let listing = context.startup.list();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let mut unknown = Vec::new();
    for id in &args.ids {
        if !seen.insert(id.to_ascii_lowercase()) {
            continue;
        }
        match listing
            .entries
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
        {
            Some(entry) => entries.push(entry.clone()),
            None => unknown.push(id.clone()),
        }
    }
    if !unknown.is_empty() {
        return Err(CommandError::fatal(
            unknown_ids_message(&unknown, &listing.failures),
            args.json,
        ));
    }

    let mut batch: Option<QuarantineBatch> = None;
    let mut outcomes = Vec::new();
    for entry in entries {
        let (status, message) = match enabled {
            Some(value) => match context.startup.set_enabled(&entry, value, args.dry_run) {
                Ok(()) if args.dry_run => ("dry-run", "no change made".to_string()),
                Ok(()) => ("ok", String::new()),
                Err(error) => ("failed", startup_error_message(error)),
            },
            None if context.quarantine_store.is_none() => (
                "failed",
                "quarantine storage is unavailable; startup entry was not removed".to_owned(),
            ),
            None if args.dry_run => match context.startup.delete(&entry, true) {
                Ok(()) => ("dry-run", "no change made".to_string()),
                Err(error) => ("failed", startup_error_message(error)),
            },
            None => {
                let batch =
                    match ensure_batch(&mut batch, context.quarantine_store.as_ref(), &entry) {
                        Ok(batch) => batch,
                        Err(message) => {
                            outcomes.push(StartupOutcome {
                                id: entry.id,
                                name: entry.name,
                                action,
                                status: "failed",
                                message,
                                quarantine_directory: None,
                            });
                            continue;
                        }
                    };
                let backup =
                    match batch.capture_startup(context.quarantine_platform.as_ref(), &entry) {
                        Ok(backup) => backup,
                        Err(error) => {
                            outcomes.push(StartupOutcome {
                                id: entry.id,
                                name: entry.name,
                                action,
                                status: "failed",
                                message: format!("not removed; recovery capture failed: {error}"),
                                quarantine_directory: None,
                            });
                            continue;
                        }
                    };
                match context.startup.delete(&entry, false) {
                    Ok(()) => ("ok", String::new()),
                    Err(error) => {
                        let mut message = startup_error_message(error);
                        if let Err(discard) = batch.discard_startup_capture(&backup) {
                            message.push_str(&format!(
                                "; recovery capture could not be discarded: {discard}"
                            ));
                        }
                        ("failed", message)
                    }
                }
            }
        };
        outcomes.push(StartupOutcome {
            id: entry.id,
            name: entry.name,
            action,
            status,
            message,
            quarantine_directory: None,
        });
    }

    let mut batch_warning = None;
    let batch_dir = match batch {
        Some(batch) if batch.manifest().startup_backups.is_empty() => {
            if let Err(error) = batch.discard_if_empty() {
                batch_warning = Some(format!(
                    "warning: empty startup quarantine batch could not be removed: {error}"
                ));
            }
            None
        }
        Some(batch) => Some(batch.dir().to_path_buf()),
        None => None,
    };
    if let Some(directory) = &batch_dir {
        for outcome in &mut outcomes {
            if outcome.action == "delete" && outcome.status != "dry-run" {
                outcome.quarantine_directory = Some(directory.display().to_string());
            }
        }
    }
    if let Some(warning) = batch_warning {
        output::diagnostic(format_args!("{warning}"));
    }

    if args.json {
        output::print_json(&outcomes, true)?;
    } else {
        let mut text = String::new();
        let mut printed_quarantine = false;
        for outcome in &outcomes {
            text.push_str(&format!(
                "{} {}: {} ({})\n",
                outcome.status, outcome.action, outcome.name, outcome.id
            ));
            if !outcome.message.is_empty() {
                text.push_str(&format!("  {}\n", outcome.message));
            }
            if !printed_quarantine {
                if let Some(directory) = &outcome.quarantine_directory {
                    text.push_str(&format!("  quarantine batch: {directory}\n"));
                    printed_quarantine = true;
                }
            }
        }
        output::print_text(&text)?;
    }

    Ok(outcome_status(&outcomes))
}

fn outcome_status(outcomes: &[StartupOutcome]) -> ExitStatus {
    let failed = outcomes
        .iter()
        .filter(|outcome| outcome.status == "failed")
        .count();
    ExitStatus::for_actions(outcomes.len().saturating_sub(failed), failed)
}

fn startup_error_message(error: StartupError) -> String {
    let mut message = error.to_string();
    if error.is_access_denied() {
        message.push_str("; run elevated for machine-wide entries");
    }
    message
}

fn ensure_batch<'a>(
    batch: &'a mut Option<QuarantineBatch>,
    store: Option<&rbu_core::quarantine::QuarantineStore>,
    entry: &StartupEntry,
) -> Result<&'a mut QuarantineBatch, String> {
    if batch.is_none() {
        let store = store.ok_or_else(|| {
            "quarantine storage is unavailable; startup entry was not removed".to_string()
        })?;
        let created = store
            .create_active_batch(vec![QuarantineApp::from_source(&entry.id, &entry.name)])
            .map_err(|error| format!("could not create a quarantine batch: {error}"))?;
        *batch = Some(created);
    }
    Ok(batch.as_mut().expect("batch was just created"))
}

/// Explain unknown ids in light of sources that could not be enumerated: an
/// entry in an unreadable hive looks missing even though it still exists.
fn unknown_ids_message(unknown: &[String], failures: &[rbu_core::StartupFailure]) -> String {
    let mut message = format!("unknown startup entry id(s): {}", unknown.join(", "));
    if failures.is_empty() {
        return message;
    }
    let unreadable: Vec<String> = failures
        .iter()
        .map(|failure| format!("{}: {}", failure.source.label(), failure.message))
        .collect();
    message.push_str("; startup sources that could not be read: ");
    message.push_str(&unreadable.join("; "));
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::{StartupFailure, StartupSource};

    #[test]
    fn startup_delete_can_prepare_a_batch_for_a_real_startup_id() {
        let root = std::env::temp_dir().join(format!("rbu-startup-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let store = rbu_core::quarantine::QuarantineStore::new(&root);
        let entry = StartupEntry::new(
            "Example",
            "example.exe",
            StartupSource::Run,
            rbu_core::StartupScope::User,
            true,
            r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
        );
        assert!(entry.id.starts_with("startup:"));
        let mut slot = None;
        assert!(ensure_batch(&mut slot, None, &entry).is_err());
        let batch = ensure_batch(&mut slot, Some(&store), &entry).unwrap();
        assert_eq!(batch.manifest().apps[0].name, entry.name);
        assert!(slot.unwrap().discard_if_empty().unwrap());
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn unknown_id_message_mentions_sources_that_failed_to_load() {
        let unknown = vec!["run:abc".to_string()];
        let failures = vec![StartupFailure::new(StartupSource::Run, "access denied")];
        let message = unknown_ids_message(&unknown, &failures);
        assert!(message.contains("run:abc"), "{message}");
        assert!(message.contains("access denied"), "{message}");
        assert!(message.contains("could not be read"), "{message}");
    }

    #[test]
    fn unknown_id_message_stays_plain_without_failures() {
        let unknown = vec!["run:abc".to_string()];
        assert_eq!(
            unknown_ids_message(&unknown, &[]),
            "unknown startup entry id(s): run:abc"
        );
    }

    #[test]
    fn outcome_status_distinguishes_total_failure_mixed_and_success() {
        let outcome = |status: &'static str| StartupOutcome {
            id: "id".into(),
            name: "Name".into(),
            action: "delete",
            status,
            message: String::new(),
            quarantine_directory: None,
        };
        assert_eq!(outcome_status(&[]), ExitStatus::Success);
        assert_eq!(outcome_status(&[outcome("ok")]), ExitStatus::Success);
        assert_eq!(outcome_status(&[outcome("dry-run")]), ExitStatus::Success);
        assert_eq!(outcome_status(&[outcome("failed")]), ExitStatus::Failure);
        assert_eq!(
            outcome_status(&[outcome("failed"), outcome("failed")]),
            ExitStatus::Failure
        );
        assert_eq!(
            outcome_status(&[outcome("failed"), outcome("ok")]),
            ExitStatus::Partial
        );
        assert_eq!(
            outcome_status(&[outcome("failed"), outcome("dry-run")]),
            ExitStatus::Partial
        );
    }
}
