//! CLI commands.

mod dead_registry;
mod export;
mod junk;
mod list;
mod program_files;
mod quarantine;
mod restore_point;
mod self_clean;
mod startup;
mod uninstall;
mod update;

use std::time::{SystemTime, UNIX_EPOCH};

use crate::cli::Command;
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};

/// Check before initializing Windows services or touching updater staging.
pub fn confirm(command: &Command) -> Result<(), CommandError> {
    use crate::cli::{QuarantineCommand, StartupCommand};
    let (yes, preview, json) = match command {
        Command::Uninstall(a) => (a.yes, a.dry_run, a.json),
        Command::DeadRegistry(a) => (a.yes, a.dry_run, a.json),
        Command::ProgramFiles(a) if a.remove => (a.yes, a.dry_run, a.json),
        Command::SelfClean(a) => (a.yes, a.dry_run, a.json),
        Command::Quarantine(a) => match &a.command {
            QuarantineCommand::List(_) => return Ok(()),
            QuarantineCommand::Restore(op) | QuarantineCommand::Purge(op) => {
                (op.yes, op.dry_run, op.json)
            }
        },
        Command::Startup(a) => match &a.command {
            StartupCommand::List(_) => return Ok(()),
            StartupCommand::Enable(a) | StartupCommand::Disable(a) | StartupCommand::Delete(a) => {
                (a.yes, a.dry_run, a.json)
            }
        },
        _ => return Ok(()),
    };
    if yes || preview {
        return Ok(());
    }
    Err(CommandError {
        message: "Changes require --yes. Preview first with --dry-run.".into(),
        usage: true,
        json,
    })
}

pub fn run(command: Command, context: &Context) -> Result<ExitStatus, CommandError> {
    match command {
        Command::List(args) => list::run(args, context),
        Command::Uninstall(args) => uninstall::run(args, context),
        Command::ScanJunk(args) => junk::run(args, context),
        Command::Startup(args) => startup::run(args, context),
        Command::Export(args) => export::run(args, context),
        Command::DeadRegistry(args) => dead_registry::run(args, context),
        Command::ProgramFiles(args) => program_files::run(args, context),
        Command::RestorePoint(args) => restore_point::run(args, context),
        Command::Update(args) => update::run(args, context),
        Command::SelfClean(args) => self_clean::run(args, context),
        Command::Quarantine(args) => quarantine::run(args, context),
    }
}

/// Seconds since the Unix epoch, used to name per-run backup folders.
pub(crate) fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

// The CSV vocabulary is owned by `rbu_core::export` so the CLI and the GUI
// cannot drift on a column name or a case convention.
pub(crate) use rbu_core::{installer_name, source_name};
