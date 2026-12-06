//! Command-line definitions.

use std::path::PathBuf;

use bcu_core::{AppSource, ConfidenceLevel};
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "bcu-cli",
    version,
    about = "Bulk Crap Uninstaller command-line interface"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List discovered applications.
    List(ListArgs),
    /// Uninstall applications by id or a file containing ids.
    Uninstall(UninstallArgs),
    /// Scan for leftovers from one application.
    #[command(name = "scan-junk")]
    ScanJunk(ScanJunkArgs),
    /// List or change startup entries.
    Startup(StartupArgs),
    /// Export applications to JSON or CSV.
    Export(ExportArgs),
}

#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(long, value_parser = parse_source, value_name = "SOURCE")]
    pub source: Option<AppSource>,
    #[arg(long, value_name = "QUERY")]
    pub filter: Option<String>,
    /// Include hidden system components.
    #[arg(long, alias = "include-system")]
    pub all: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UninstallArgs {
    #[arg(required = true, value_name = "APP_ID_OR_LIST_FILE")]
    pub targets: Vec<String>,
    #[arg(long)]
    pub quiet: bool,
    #[arg(
        long,
        value_parser = parse_confidence,
        value_name = "CONFIDENCE"
    )]
    pub remove_junk: Option<ConfidenceLevel>,
    #[arg(long)]
    pub restore_point: bool,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ScanJunkArgs {
    #[arg(value_name = "APP_ID")]
    pub app_id: String,
    #[arg(
        long,
        default_value = "good",
        value_parser = parse_confidence,
        value_name = "CONFIDENCE"
    )]
    pub min_confidence: ConfidenceLevel,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct StartupArgs {
    #[command(subcommand)]
    pub command: StartupCommand,
}

#[derive(Debug, Subcommand)]
pub enum StartupCommand {
    /// List startup entries.
    List(StartupListArgs),
    /// Disable startup entries.
    Disable(StartupMutateArgs),
    /// Enable startup entries.
    Enable(StartupMutateArgs),
    /// Delete startup entries.
    Delete(StartupMutateArgs),
}

#[derive(Debug, Args)]
pub struct StartupListArgs {
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct StartupMutateArgs {
    #[arg(required = true, value_name = "ENTRY_ID")]
    pub ids: Vec<String>,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    #[arg(value_name = "PATH")]
    pub path: PathBuf,
}

fn parse_source(value: &str) -> Result<AppSource, String> {
    match value.to_ascii_lowercase().as_str() {
        "registry" => Ok(AppSource::Registry),
        "msi" => Ok(AppSource::Msi),
        "appx" => Ok(AppSource::AppX),
        "winget" => Ok(AppSource::Winget),
        "scoop" => Ok(AppSource::Scoop),
        "chocolatey" => Ok(AppSource::Chocolatey),
        "steam" => Ok(AppSource::Steam),
        "orphaned" | "orphan" => Ok(AppSource::Orphaned),
        _ => Err(format!(
            "unknown source '{value}'; expected registry, msi, appx, winget, scoop, chocolatey, steam, or orphaned"
        )),
    }
}

fn parse_confidence(value: &str) -> Result<ConfidenceLevel, String> {
    match value
        .to_ascii_lowercase()
        .replace([' ', '-', '_'], "")
        .as_str()
    {
        "bad" => Ok(ConfidenceLevel::Bad),
        "questionable" => Ok(ConfidenceLevel::Questionable),
        "good" => Ok(ConfidenceLevel::Good),
        "verygood" => Ok(ConfidenceLevel::VeryGood),
        _ => Err(format!(
            "unknown confidence '{value}'; expected bad, questionable, good, or very-good"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parses_phase_four_commands() {
        let cli = Cli::try_parse_from([
            "bcu-cli",
            "uninstall",
            "app-1",
            "--remove-junk",
            "questionable",
            "--dry-run",
            "--json",
        ])
        .unwrap();
        match cli.command {
            Command::Uninstall(args) => {
                assert_eq!(args.targets, ["app-1"]);
                assert_eq!(args.remove_junk, Some(ConfidenceLevel::Questionable));
                assert!(args.dry_run);
                assert!(args.json);
            }
            _ => panic!("wrong command"),
        }

        let cli = Cli::try_parse_from(["bcu-cli", "startup", "delete", "id-1", "id-2"]).unwrap();
        assert!(matches!(cli.command, Command::Startup(_)));
    }

    #[test]
    fn rejects_unknown_source() {
        assert!(Cli::try_parse_from(["bcu-cli", "list", "--source", "nope"]).is_err());
    }
}
