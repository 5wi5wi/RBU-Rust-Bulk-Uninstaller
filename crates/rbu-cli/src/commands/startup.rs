use std::collections::HashSet;

use serde::Serialize;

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
        eprintln!("warning: {}: {}", failure.source.label(), failure.message);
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
            format!("unknown startup entry id(s): {}", unknown.join(", ")),
            args.json,
        ));
    }

    let mut outcomes = Vec::new();
    let mut failed = false;
    for entry in entries {
        let result = match enabled {
            Some(value) => context.startup.set_enabled(&entry, value, args.dry_run),
            None => context.startup.delete(&entry, args.dry_run),
        };
        let (status, message) = match result {
            Ok(()) if args.dry_run => ("dry-run", "no change made".to_string()),
            Ok(()) => ("ok", String::new()),
            Err(error) => {
                failed = true;
                let mut message = error.to_string();
                if error.is_access_denied() {
                    message.push_str("; run elevated for machine-wide entries");
                }
                ("failed", message)
            }
        };
        outcomes.push(StartupOutcome {
            id: entry.id,
            name: entry.name,
            action,
            status,
            message,
        });
    }

    if args.json {
        output::print_json(&outcomes, true)?;
    } else {
        let mut text = String::new();
        for outcome in &outcomes {
            text.push_str(&format!(
                "{} {}: {} ({})\n",
                outcome.status, outcome.action, outcome.name, outcome.id
            ));
            if !outcome.message.is_empty() {
                text.push_str(&format!("  {}\n", outcome.message));
            }
        }
        output::print_text(&text)?;
    }

    Ok(if failed {
        ExitStatus::Partial
    } else {
        ExitStatus::Success
    })
}
