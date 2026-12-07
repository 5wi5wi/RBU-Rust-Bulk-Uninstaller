//! CLI commands.

mod export;
mod junk;
mod list;
mod startup;
mod uninstall;

use crate::cli::Command;
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};

pub fn run(command: Command, context: &Context) -> Result<ExitStatus, CommandError> {
    match command {
        Command::List(args) => list::run(args, context),
        Command::Uninstall(args) => uninstall::run(args, context),
        Command::ScanJunk(args) => junk::run(args, context),
        Command::Startup(args) => startup::run(args, context),
        Command::Export(args) => export::run(args, context),
    }
}

pub(crate) fn source_name(source: rbu_core::AppSource) -> String {
    format!("{source:?}").to_ascii_lowercase()
}

pub(crate) fn installer_name(installer: rbu_core::InstallerType) -> String {
    format!("{installer:?}").to_ascii_lowercase()
}
