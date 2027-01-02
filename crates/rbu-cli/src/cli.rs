//! Command-line definitions.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use rbu_core::{AppSource, ConfidenceLevel, JunkScanDepth, PortableFolderConfig};

#[derive(Debug, Parser)]
#[command(
    name = "rbu",
    version,
    about = "RBU - Rust Bulk Uninstaller command-line interface"
)]
pub struct Cli {
    /// Verify uninstaller signatures offline without checking revocation.
    ///
    /// Opt-in: without this flag the `certificate_status` field stays
    /// `unchecked` and discovery skips the WinVerifyTrust pass.
    #[arg(long, global = true)]
    pub verify_signatures: bool,
    /// Ask Windows to check certificate revocation too. May contact certificate authorities.
    #[arg(long, global = true, requires = "verify_signatures")]
    pub verify_revocation: bool,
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
    /// List dead uninstall registry entries and delete them after a backup.
    #[command(name = "dead-registry")]
    DeadRegistry(DeadRegistryArgs),
    /// Scan unclaimed Program Files folders and remove selected ones.
    #[command(name = "program-files")]
    ProgramFiles(ProgramFilesArgs),
    /// Create a Windows System Restore point.
    #[command(name = "restore-point")]
    RestorePoint(RestorePointArgs),
    /// Check for a newer RBU release, or apply it.
    Update(UpdateArgs),
    /// Remove RBU's own runtime caches and atomic-write .tmp files, or all saved user data.
    #[command(name = "self-clean")]
    SelfClean(SelfCleanArgs),
    /// List, restore, or purge quarantine batches.
    Quarantine(QuarantineArgs),
}

/// Field `--sort` orders the application list by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Name,
    Size,
    Date,
    Publisher,
}

#[derive(Debug, Args)]
pub struct PortableScanArgs {
    /// Extra folder to scan for portable apps. May be repeated.
    #[arg(long = "portable-dir", value_name = "PATH")]
    pub dirs: Vec<PathBuf>,
    /// Descend into subfolders of portable roots (bounded by --portable-depth).
    #[arg(long = "portable-recursive")]
    pub recursive: bool,
    /// Maximum folder depth below each portable root (1..=5).
    #[arg(
        long = "portable-depth",
        default_value_t = 2,
        value_parser = clap::value_parser!(u8).range(1..=5),
        value_name = "DEPTH"
    )]
    pub depth: u8,
    /// Exclude a folder name or relative subpath under a portable root. May be repeated.
    #[arg(long = "portable-exclude", value_name = "NAME_OR_SUBPATH")]
    pub excludes: Vec<String>,
}

impl Default for PortableScanArgs {
    fn default() -> Self {
        Self {
            dirs: Vec::new(),
            recursive: false,
            depth: 2,
            excludes: Vec::new(),
        }
    }
}

impl PortableScanArgs {
    pub fn folder_configs(&self) -> Vec<PortableFolderConfig> {
        self.dirs
            .iter()
            .map(|dir| PortableFolderConfig {
                path: dir.clone(),
                include_subfolders: self.recursive,
                max_depth: self.depth,
                exclusions: self.excludes.clone(),
            })
            .collect()
    }
}

#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(long, value_parser = parse_source, value_name = "SOURCE")]
    pub source: Option<AppSource>,
    /// Show only apps installed on this drive (D, d, D:, or D:\).
    #[arg(long, value_parser = parse_drive, value_name = "LETTER")]
    pub drive: Option<char>,
    #[arg(long, value_name = "QUERY")]
    pub filter: Option<String>,
    /// Include hidden system components.
    #[arg(long, alias = "include-system")]
    pub all: bool,
    /// Include Windows Optional Features (hidden by default).
    #[arg(long)]
    pub include_features: bool,
    /// Include removable Windows Updates (hidden by default).
    #[arg(long)]
    pub include_updates: bool,
    /// Show only registry entries whose uninstall command no longer exists.
    #[arg(long)]
    pub dead_only: bool,
    /// Show only apps whose uninstaller has no Authenticode signature (unsigned).
    ///
    /// Invalid or tampered signatures are not matched; requires `--verify-signatures`,
    /// because without it the status stays unchecked and could not be filtered honestly.
    #[arg(long)]
    pub unsigned_only: bool,
    /// Order results by name, size, date, or publisher.
    #[arg(long, value_parser = parse_sort, value_name = "FIELD")]
    pub sort: Option<SortField>,
    /// Reverse the `--sort` order. The option without a field is a usage error.
    #[arg(long, requires = "sort")]
    pub desc: bool,
    #[command(flatten)]
    pub portable: PortableScanArgs,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UninstallArgs {
    /// Authorize changes. Omit for read-only operations and --dry-run.
    #[arg(long)]
    pub yes: bool,
    #[arg(
        value_name = "APP_ID_OR_LIST_FILE",
        required_unless_present = "preset",
        conflicts_with = "preset"
    )]
    pub targets: Vec<String>,
    /// Resolve app selection from a JSON v1 `.rbul` preset or a read-only `.bcul` list.
    #[arg(long, value_name = "PATH", conflicts_with = "targets")]
    pub preset: Option<PathBuf>,
    /// Only uninstall selected apps discovered from this source.
    #[arg(long, value_parser = parse_source, value_name = "SOURCE")]
    pub source: Option<AppSource>,
    /// Only run silent commands (default). Never fall back to a vendor dialog.
    #[arg(long, conflicts_with = "interactive")]
    pub quiet: bool,
    /// Explicitly allow a vendor uninstaller UI, including for redirected output.
    #[arg(long)]
    pub interactive: bool,
    #[arg(
        long,
        value_parser = parse_confidence,
        value_name = "CONFIDENCE"
    )]
    pub remove_junk: Option<ConfidenceLevel>,
    /// How broadly to search for leftovers when --remove-junk is set.
    #[arg(
        long,
        default_value = "moderate",
        value_parser = parse_junk_depth,
        value_name = "DEPTH"
    )]
    pub junk_depth: JunkScanDepth,
    /// Include matching application data, which may contain settings and personal files.
    #[arg(long, requires = "remove_junk")]
    pub include_app_data: bool,
    #[arg(long)]
    pub restore_point: bool,
    /// Terminate processes that hold an uninstaller open instead of skipping the app.
    #[arg(long)]
    pub kill_locking: bool,
    /// Opt-in: register leftovers a running process keeps locked for deletion
    /// at the next reboot. Requires an elevated process and --remove-junk.
    #[arg(
        long,
        visible_alias = "schedule-reboot-delete",
        requires = "remove_junk"
    )]
    pub delete_on_reboot: bool,
    /// Keep leftovers out of quarantine and use the legacy Recycle Bin path.
    /// By default cleaned leftovers are stored in a restorable quarantine batch.
    #[arg(
        long = "no-quarantine",
        requires = "remove_junk",
        conflicts_with = "permanent"
    )]
    pub no_quarantine: bool,
    /// Delete leftovers permanently instead of quarantining or recycling them.
    #[arg(long, requires = "remove_junk", conflicts_with = "no_quarantine")]
    pub permanent: bool,
    #[command(flatten)]
    pub portable: PortableScanArgs,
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
    /// How broadly to search for leftovers.
    #[arg(
        long,
        default_value = "moderate",
        value_parser = parse_junk_depth,
        value_name = "DEPTH"
    )]
    pub junk_depth: JunkScanDepth,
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
    /// Authorize changes. Omit for read-only operations and --dry-run.
    #[arg(long)]
    pub yes: bool,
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

#[derive(Debug, Args)]
pub struct DeadRegistryArgs {
    /// Authorize changes. Omit for read-only operations and --dry-run.
    #[arg(long)]
    pub yes: bool,
    /// Report what would be removed without writing a backup or deleting a key.
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ProgramFilesArgs {
    /// Authorize changes. Omit for read-only operations and --dry-run.
    #[arg(long)]
    pub yes: bool,
    /// Remove selected folders. Empty directories are removed non-recursively
    /// without the Recycle Bin and only while they are still empty.
    #[arg(long)]
    pub remove: bool,
    /// With `--remove`, remove every reported folder rather than the default selection.
    #[arg(long)]
    pub all: bool,
    /// Remove one specific folder. Repeatable; every folder is re-validated.
    #[arg(long, value_name = "DIR")]
    pub path: Vec<PathBuf>,
    /// Minimum confidence to report and remove.
    #[arg(
        long,
        default_value = "good",
        value_parser = parse_confidence,
        value_name = "CONFIDENCE"
    )]
    pub min_confidence: ConfidenceLevel,
    /// Delete permanently instead of moving folders to the Recycle Bin.
    #[arg(long)]
    pub permanent: bool,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct QuarantineArgs {
    #[command(subcommand)]
    pub command: QuarantineCommand,
}

#[derive(Debug, Subcommand)]
pub enum QuarantineCommand {
    /// List quarantine batches that have a valid manifest.
    List(QuarantineListArgs),
    /// Restore one batch to its original locations.
    Restore(QuarantineMutationArgs),
    /// Permanently delete one batch's quarantined payloads.
    Purge(QuarantineMutationArgs),
}

#[derive(Debug, Args)]
pub struct QuarantineListArgs {
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct QuarantineMutationArgs {
    /// Explicitly select a machine recovery batch for restore or purge in an elevated session,
    /// including HKLM.
    #[arg(long)]
    pub machine: bool,
    /// Batch id shown by `rbu quarantine list`.
    #[arg(value_name = "BATCH_ID")]
    pub batch_id: String,
    /// Confirm changes to this batch. Required unless using --dry-run.
    #[arg(long)]
    pub yes: bool,
    /// Show what would be restored or purged without changing anything.
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct SelfCleanArgs {
    /// Preview what would be removed without deleting anything.
    #[arg(long)]
    pub dry_run: bool,
    /// Remove only runtime caches (sig-cache.v1, sig-cache.v2, storage-cache.json) and
    /// atomic-write .tmp files (storage-cache.json.tmp, gui-state.json.tmp,
    /// uninstall-history.json.tmp); keep saved user data and updater staging.
    #[arg(long, conflicts_with = "all")]
    pub cache_only: bool,
    /// Remove all RBU user data in this profile (settings, history, logs, per-user backups,
    /// quarantine, and staging), caches, and .tmp files under %APPDATA%\rbu and
    /// %LOCALAPPDATA%\rbu. Machine recovery batches under %ProgramData%\RBU-Recovery-v1 are not
    /// removed; purge them explicitly with "rbu quarantine purge BATCH_ID --machine --yes" in an
    /// elevated session.
    #[arg(long, conflicts_with = "cache_only")]
    pub all: bool,
    /// Authorize cache cleanup or the full wipe requested by --all.
    #[arg(long)]
    pub yes: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct RestorePointArgs {
    #[command(subcommand)]
    pub command: RestorePointCommand,
}

#[derive(Debug, Subcommand)]
pub enum RestorePointCommand {
    /// Create a System Restore point. Requires an elevated terminal.
    Create(CreateRestorePointArgs),
}

#[derive(Debug, Args)]
pub struct CreateRestorePointArgs {
    /// Description stored with the restore point.
    #[arg(long, value_name = "TEXT")]
    pub description: Option<String>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Check for a newer release without applying it (the default).
    #[arg(long, conflicts_with = "apply")]
    pub check: bool,
    /// Download, verify the checksum, and start the update.
    #[arg(long)]
    pub apply: bool,
    /// Show what an update would do without downloading or applying anything.
    #[arg(long, conflicts_with = "apply")]
    pub dry_run: bool,
    #[arg(long)]
    pub json: bool,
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
        "epic" | "epic-games" => Ok(AppSource::Epic),
        "gog" | "gog-galaxy" => Ok(AppSource::Gog),
        "ea" | "ea-app" | "origin" => Ok(AppSource::Ea),
        "ubisoft" | "ubisoft-connect" | "uplay" => Ok(AppSource::Ubisoft),
        "orphaned" | "orphan" => Ok(AppSource::Orphaned),
        "windows-feature" | "windowsfeature" | "feature" => Ok(AppSource::WindowsFeature),
        "windows-update" | "windowsupdate" | "update" => Ok(AppSource::WindowsUpdate),
        _ => Err(format!(
            "unknown source '{value}'; expected registry, msi, appx, winget, scoop, chocolatey, steam, epic, gog, ea, ubisoft, orphaned, windows-feature, or windows-update"
        )),
    }
}

fn parse_drive(value: &str) -> Result<char, String> {
    let trimmed = value.trim();
    let trimmed = trimmed.strip_suffix('\\').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix(':').unwrap_or(trimmed);
    let mut chars = trimmed.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) if ch.is_ascii_alphabetic() => Ok(ch.to_ascii_uppercase()),
        _ => Err(format!(
            "invalid drive '{value}'; expected a single ASCII letter such as D or D:\\"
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

fn parse_junk_depth(value: &str) -> Result<JunkScanDepth, String> {
    value.parse()
}

fn parse_sort(value: &str) -> Result<SortField, String> {
    match value.to_ascii_lowercase().as_str() {
        "name" => Ok(SortField::Name),
        "size" => Ok(SortField::Size),
        "date" => Ok(SortField::Date),
        "publisher" => Ok(SortField::Publisher),
        _ => Err(format!(
            "unknown sort field '{value}'; expected name, size, date, or publisher"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn application_data_requires_cleanup_and_explicit_opt_in() {
        assert!(Cli::try_parse_from(["rbu", "uninstall", "item", "--include-app-data"]).is_err());
        let cli = Cli::try_parse_from([
            "rbu",
            "uninstall",
            "item",
            "--remove-junk",
            "good",
            "--include-app-data",
        ])
        .unwrap();
        assert!(matches!(cli.command,Command::Uninstall(args) if args.include_app_data));
    }

    #[test]
    fn r09_only_explicit_yes_authorizes_quarantine_changes() {
        for verb in ["restore", "purge"] {
            for (extra, allowed) in [
                ("", false),
                ("--json", false),
                ("--dry-run", true),
                ("--yes", true),
            ] {
                let cli = Cli::try_parse_from(
                    ["rbu", "quarantine", verb, "batch-1", extra]
                        .into_iter()
                        .filter(|s| !s.is_empty()),
                )
                .unwrap();
                assert_eq!(crate::commands::confirm(&cli.command).is_ok(), allowed);
            }
        }
        let list = Cli::try_parse_from(["rbu", "quarantine", "list"]).unwrap();
        assert!(crate::commands::confirm(&list.command).is_ok());
    }

    #[test]
    fn parses_quarantine_and_disposal_flags() {
        for flag in ["--no-quarantine", "--permanent"] {
            assert!(
                Cli::try_parse_from(["rbu", "uninstall", "item", flag]).is_err(),
                "{flag} requires --remove-junk"
            );
            let cli =
                Cli::try_parse_from(["rbu", "uninstall", "item", "--remove-junk", "good", flag])
                    .unwrap();
            match cli.command {
                Command::Uninstall(args) => {
                    assert_eq!(args.no_quarantine, flag == "--no-quarantine");
                    assert_eq!(args.permanent, flag == "--permanent");
                }
                _ => panic!("wrong command"),
            }
        }
        assert!(Cli::try_parse_from([
            "rbu",
            "uninstall",
            "item",
            "--remove-junk",
            "good",
            "--no-quarantine",
            "--permanent"
        ])
        .is_err());

        let cli = Cli::try_parse_from(["rbu", "quarantine", "list", "--json"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Quarantine(QuarantineArgs {
                command: QuarantineCommand::List(QuarantineListArgs { json: true })
            })
        ));
        let cli =
            Cli::try_parse_from(["rbu", "quarantine", "restore", "batch-1", "--dry-run"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Quarantine(QuarantineArgs {
                command: QuarantineCommand::Restore(QuarantineMutationArgs {
                    batch_id,
                    machine: false,
                    yes: false,
                    dry_run: true,
                    json: false
                })
            }) if batch_id == "batch-1"
        ));
        let cli = Cli::try_parse_from(["rbu", "quarantine", "purge", "batch-1", "--json"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Quarantine(QuarantineArgs {
                command: QuarantineCommand::Purge(QuarantineMutationArgs {
                    batch_id,
                    json: true,
                    ..
                })
            }) if batch_id == "batch-1"
        ));
        assert!(Cli::try_parse_from(["rbu", "quarantine", "restore"]).is_err());
    }

    #[test]
    fn parses_phase_four_commands() {
        let cli = Cli::try_parse_from([
            "rbu",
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
                assert!(!args.include_app_data);
                assert!(args.dry_run);
                assert!(args.json);
            }
            _ => panic!("wrong command"),
        }

        let cli = Cli::try_parse_from(["rbu", "startup", "delete", "id-1", "id-2"]).unwrap();
        assert!(matches!(cli.command, Command::Startup(_)));
    }

    #[test]
    fn parses_junk_depth_for_scan_and_uninstall() {
        let default = Cli::try_parse_from(["rbu", "scan-junk", "app-1"]).unwrap();
        assert!(matches!(
            default.command,
            Command::ScanJunk(args) if args.junk_depth == JunkScanDepth::Moderate
        ));
        for (value, expected) in [
            ("safe", JunkScanDepth::Safe),
            ("moderate", JunkScanDepth::Moderate),
            ("advanced", JunkScanDepth::Advanced),
        ] {
            let scan =
                Cli::try_parse_from(["rbu", "scan-junk", "app-1", "--junk-depth", value]).unwrap();
            assert!(matches!(
                scan.command,
                Command::ScanJunk(args) if args.junk_depth == expected
            ));
            let uninstall =
                Cli::try_parse_from(["rbu", "uninstall", "app-1", "--junk-depth", value]).unwrap();
            assert!(matches!(
                uninstall.command,
                Command::Uninstall(args) if args.junk_depth == expected
            ));
        }
        assert!(
            Cli::try_parse_from(["rbu", "scan-junk", "app-1", "--junk-depth", "deep"]).is_err()
        );
    }

    #[test]
    fn rejects_unknown_source() {
        assert!(Cli::try_parse_from(["rbu", "list", "--source", "nope"]).is_err());
    }

    #[test]
    fn signature_verification_is_opt_in_and_global() {
        let default = Cli::try_parse_from(["rbu", "list"]).unwrap();
        assert!(!default.verify_signatures);
        assert!(!default.verify_revocation);
        assert!(Cli::try_parse_from(["rbu", "list", "--verify-revocation"]).is_err());
        assert!(
            Cli::try_parse_from(["rbu", "list", "--verify-signatures", "--verify-revocation"])
                .unwrap()
                .verify_revocation
        );

        let opted_in = Cli::try_parse_from(["rbu", "list", "--verify-signatures"]).unwrap();
        assert!(opted_in.verify_signatures);

        // Global flags may also precede the subcommand.
        let before =
            Cli::try_parse_from(["rbu", "--verify-signatures", "startup", "list"]).unwrap();
        assert!(before.verify_signatures);
    }

    #[test]
    fn parses_list_filters_and_sorting() {
        let cli = Cli::try_parse_from([
            "rbu",
            "list",
            "--dead-only",
            "--unsigned-only",
            "--sort",
            "size",
            "--desc",
            "--json",
        ])
        .unwrap();
        match cli.command {
            Command::List(args) => {
                assert!(args.dead_only);
                assert!(args.unsigned_only);
                assert_eq!(args.sort, Some(SortField::Size));
                assert!(args.desc);
                assert!(args.json);
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn sort_accepts_every_documented_field() {
        for (raw, expected) in [
            ("name", SortField::Name),
            ("SIZE", SortField::Size),
            ("date", SortField::Date),
            ("Publisher", SortField::Publisher),
        ] {
            let cli = Cli::try_parse_from(["rbu", "list", "--sort", raw]).unwrap();
            match cli.command {
                Command::List(args) => assert_eq!(args.sort, Some(expected)),
                _ => panic!("wrong command"),
            }
        }
    }

    #[test]
    fn drive_filter_accepts_letter_colon_and_root_forms() {
        for raw in ["D", "d", "D:", "D:\\", "d:/"] {
            let cli = Cli::try_parse_from(["rbu", "list", "--drive", raw]).unwrap();
            match cli.command {
                Command::List(args) => assert_eq!(args.drive, Some('D'), "{raw}"),
                _ => panic!("wrong command"),
            }
        }
        for raw in ["", "DD", "1", "D:extra"] {
            assert!(
                Cli::try_parse_from(["rbu", "list", "--drive", raw]).is_err(),
                "{raw}"
            );
        }
    }

    #[test]
    fn desc_without_sort_is_rejected() {
        assert!(Cli::try_parse_from(["rbu", "list", "--desc"]).is_err());
    }

    #[test]
    fn unknown_sort_field_is_rejected() {
        assert!(Cli::try_parse_from(["rbu", "list", "--sort", "colour"]).is_err());
    }

    #[test]
    fn parses_uninstall_kill_locking() {
        let cli = Cli::try_parse_from(["rbu", "uninstall", "app-1", "--kill-locking"]).unwrap();
        match cli.command {
            Command::Uninstall(args) => assert!(args.kill_locking),
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn uninstall_delete_on_reboot_is_opt_in_and_requires_leftover_cleanup() {
        let default =
            Cli::try_parse_from(["rbu", "uninstall", "app-1", "--remove-junk", "good"]).unwrap();
        match default.command {
            Command::Uninstall(args) => assert!(!args.delete_on_reboot),
            _ => panic!("wrong command"),
        }

        let opted_in = Cli::try_parse_from([
            "rbu",
            "uninstall",
            "app-1",
            "--remove-junk",
            "good",
            "--delete-on-reboot",
        ])
        .unwrap();
        match opted_in.command {
            Command::Uninstall(args) => assert!(args.delete_on_reboot),
            _ => panic!("wrong command"),
        }

        assert!(Cli::try_parse_from(["rbu", "uninstall", "app-1", "--delete-on-reboot"]).is_err());
    }

    #[test]
    fn parses_self_clean_modes() {
        let dry = Cli::try_parse_from(["rbu", "self-clean", "--dry-run"]).unwrap();
        match dry.command {
            Command::SelfClean(args) => {
                assert!(args.dry_run);
                assert!(!args.cache_only);
                assert!(!args.all);
                assert!(!args.yes);
            }
            _ => panic!("wrong command"),
        }

        let all = Cli::try_parse_from(["rbu", "self-clean", "--all", "--yes"]).unwrap();
        match all.command {
            Command::SelfClean(args) => {
                assert!(args.all);
                assert!(args.yes);
                assert!(!args.cache_only);
            }
            _ => panic!("wrong command"),
        }

        assert!(Cli::try_parse_from(["rbu", "self-clean", "--cache-only", "--all"]).is_err());
    }

    #[test]
    fn v29_self_clean_help_matches_actual_cache_only_scope() {
        use clap::CommandFactory;
        use rbu_core::{CleanupMode, CleanupRoots};

        struct TempDirGuard(PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let mut root_cmd = Cli::command();
        let sub = root_cmd
            .find_subcommand_mut("self-clean")
            .expect("self-clean subcommand");
        let help = sub.render_long_help().to_string();
        assert!(
            !help.to_ascii_lowercase().contains("stale updater temp"),
            "help must not claim --cache-only deletes stale updater temp files: {help}"
        );

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let temp_root =
            std::env::temp_dir().join(format!("rbu-v29-self-clean-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let _guard = TempDirGuard(temp_root.clone());

        let appdata = temp_root.join("roaming");
        let local = temp_root.join("local");
        let tmp = temp_root.join("temp");
        let local_rbu = local.join("rbu");
        let roaming_rbu = appdata.join("rbu");
        std::fs::create_dir_all(&local_rbu).unwrap();
        std::fs::create_dir_all(&roaming_rbu).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();

        for name in [
            "sig-cache.v1",
            "sig-cache.v2",
            "storage-cache.json",
            "storage-cache.json.tmp",
        ] {
            std::fs::write(local_rbu.join(name), b"x").unwrap();
        }
        for name in ["gui-state.json.tmp", "uninstall-history.json.tmp"] {
            std::fs::write(roaming_rbu.join(name), b"x").unwrap();
        }
        // Updater staging and %TEMP% entries must stay outside --cache-only.
        let staging = local_rbu.join("staging").join("rbu-update-0.9.2");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("payload.zip"), b"keep").unwrap();
        let temp_file = tmp.join("rbu-update-0.9.2.tmp");
        std::fs::write(&temp_file, b"keep").unwrap();

        let roots = CleanupRoots {
            appdata,
            local_appdata: local,
            temp: tmp,
        };
        let dry = roots.cleanup(CleanupMode::CacheOnly, true);
        let dry_names: Vec<String> = dry
            .entries
            .iter()
            .filter(|entry| entry.existed)
            .filter_map(|entry| entry.path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        assert_eq!(dry_names.len(), 6);
        for name in &dry_names {
            assert!(
                help.contains(name),
                "self-clean --help must mention actually removed cache file {name}: {help}"
            );
        }

        let live = roots.cleanup(CleanupMode::CacheOnly, false);
        assert_eq!(live.removed, dry_names.len());
        assert_eq!(live.failed, 0);
        assert!(staging.join("payload.zip").exists());
        assert!(temp_file.exists());
    }

    #[test]
    fn parses_uninstall_preset_with_dry_run_and_json() {
        let cli = Cli::try_parse_from([
            "rbu",
            "uninstall",
            "--preset",
            r"C:\presets\dev.rbul",
            "--dry-run",
            "--json",
        ])
        .unwrap();
        match cli.command {
            Command::Uninstall(args) => {
                assert!(args.targets.is_empty());
                assert_eq!(args.preset, Some(PathBuf::from(r"C:\presets\dev.rbul")));
                assert!(args.dry_run);
                assert!(args.json);
                assert!(!args.quiet);
            }
            _ => panic!("wrong command"),
        }
        assert!(Cli::try_parse_from(["rbu", "uninstall"]).is_err());
        assert!(
            Cli::try_parse_from(["rbu", "uninstall", "app-1", "--preset", "dev.rbul"]).is_err()
        );
    }

    #[test]
    fn parses_uninstall_read_only_bcul_list_path() {
        let cli = Cli::try_parse_from([
            "rbu",
            "uninstall",
            "--preset",
            r"C:\lists\devices.bcul",
            "--dry-run",
            "--json",
        ])
        .unwrap();
        match cli.command {
            Command::Uninstall(args) => {
                assert!(args.targets.is_empty());
                assert_eq!(args.preset, Some(PathBuf::from(r"C:\lists\devices.bcul")));
                assert!(args.dry_run);
                assert!(args.json);
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn parses_dead_registry_flags() {
        let cli = Cli::try_parse_from(["rbu", "dead-registry", "--dry-run", "--json"]).unwrap();
        match cli.command {
            Command::DeadRegistry(args) => {
                assert!(args.dry_run);
                assert!(args.json);
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn parses_program_files_selection() {
        let cli = Cli::try_parse_from([
            "rbu",
            "program-files",
            "--remove",
            "--all",
            "--path",
            r"C:\Program Files\Old",
            "--min-confidence",
            "very-good",
            "--permanent",
            "--dry-run",
            "--json",
        ])
        .unwrap();
        match cli.command {
            Command::ProgramFiles(args) => {
                assert!(args.remove);
                assert!(args.all);
                assert_eq!(args.path, [PathBuf::from(r"C:\Program Files\Old")]);
                assert_eq!(args.min_confidence, ConfidenceLevel::VeryGood);
                assert!(args.permanent);
                assert!(args.dry_run);
                assert!(args.json);
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn program_files_defaults_to_recycle_bin_and_good_confidence() {
        let cli = Cli::try_parse_from(["rbu", "program-files"]).unwrap();
        match cli.command {
            Command::ProgramFiles(args) => {
                assert!(!args.remove);
                assert!(!args.all);
                assert!(args.path.is_empty());
                assert_eq!(args.min_confidence, ConfidenceLevel::Good);
                assert!(!args.permanent);
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn parses_restore_point_create_with_and_without_a_description() {
        let cli = Cli::try_parse_from(["rbu", "restore-point", "create"]).unwrap();
        match cli.command {
            Command::RestorePoint(args) => match args.command {
                RestorePointCommand::Create(args) => {
                    assert_eq!(args.description, None);
                    assert!(!args.json);
                }
            },
            _ => panic!("wrong command"),
        }

        let cli = Cli::try_parse_from([
            "rbu",
            "restore-point",
            "create",
            "--description",
            "before cleanup",
            "--json",
        ])
        .unwrap();
        match cli.command {
            Command::RestorePoint(args) => match args.command {
                RestorePointCommand::Create(args) => {
                    assert_eq!(args.description.as_deref(), Some("before cleanup"));
                    assert!(args.json);
                }
            },
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn parses_update_check_apply_and_dry_run() {
        for args in [
            vec!["rbu", "update"],
            vec!["rbu", "update", "--check"],
            vec!["rbu", "update", "--dry-run"],
        ] {
            let cli = Cli::try_parse_from(args.clone()).unwrap();
            match cli.command {
                Command::Update(update) => assert!(!update.apply, "{args:?}"),
                _ => panic!("wrong command for {args:?}"),
            }
        }

        let cli = Cli::try_parse_from(["rbu", "update", "--apply"]).unwrap();
        match cli.command {
            Command::Update(update) => assert!(update.apply),
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn update_apply_conflicts_with_check_and_dry_run() {
        assert!(Cli::try_parse_from(["rbu", "update", "--apply", "--check"]).is_err());
        assert!(Cli::try_parse_from(["rbu", "update", "--apply", "--dry-run"]).is_err());
    }

    #[test]
    fn parses_launcher_game_sources() {
        for (value, expected) in [
            ("epic", AppSource::Epic),
            ("gog", AppSource::Gog),
            ("ea", AppSource::Ea),
            ("ubisoft", AppSource::Ubisoft),
        ] {
            assert_eq!(parse_source(value).unwrap(), expected, "{value}");
            assert_eq!(
                parse_source(&value.to_ascii_uppercase()).unwrap(),
                expected,
                "{value} is case-insensitive"
            );
        }
        assert!(parse_source("not-a-source").is_err());
    }

    #[test]
    fn parses_windows_component_sources_and_visibility_flags() {
        for (value, expected) in [
            ("windows-feature", AppSource::WindowsFeature),
            ("windowsfeature", AppSource::WindowsFeature),
            ("windows-update", AppSource::WindowsUpdate),
            ("WINDOWS-UPDATE", AppSource::WindowsUpdate),
        ] {
            assert_eq!(parse_source(value).unwrap(), expected, "{value}");
        }
        let cli = Cli::try_parse_from([
            "rbu",
            "list",
            "--source",
            "windows-update",
            "--include-features",
            "--include-updates",
        ])
        .unwrap();
        match cli.command {
            Command::List(args) => {
                assert_eq!(args.source, Some(AppSource::WindowsUpdate));
                assert!(args.include_features);
                assert!(args.include_updates);
            }
            _ => panic!("wrong command"),
        }
        let cli = Cli::try_parse_from([
            "rbu",
            "uninstall",
            "--source",
            "windows-feature",
            "winfeature:NetFx3",
        ])
        .unwrap();
        match cli.command {
            Command::Uninstall(args) => {
                assert_eq!(args.source, Some(AppSource::WindowsFeature));
            }
            _ => panic!("wrong command"),
        }
    }

    #[test]
    fn parses_portable_scan_flags_for_list_and_uninstall() {
        let cli = Cli::try_parse_from([
            "rbu",
            "list",
            "--portable-dir",
            r"D:\Portable",
            "--portable-dir",
            r"E:\Tools\Portable Apps",
            "--portable-recursive",
            "--portable-depth",
            "4",
            "--portable-exclude",
            "Old",
            "--portable-exclude",
            "Games/Skip",
        ])
        .unwrap();
        match cli.command {
            Command::List(args) => {
                let configs = args.portable.folder_configs();
                assert_eq!(configs.len(), 2);
                assert_eq!(configs[0].path, PathBuf::from(r"D:\Portable"));
                assert_eq!(configs[1].path, PathBuf::from(r"E:\Tools\Portable Apps"));
                assert!(configs.iter().all(|config| config.include_subfolders));
                assert!(configs.iter().all(|config| config.max_depth == 4));
                assert_eq!(configs[0].exclusions, vec!["Old", "Games/Skip"]);
            }
            _ => panic!("wrong command"),
        }

        let cli = Cli::try_parse_from([
            "rbu",
            "uninstall",
            "app-1",
            "--portable-dir",
            r"D:\Portable",
            "--portable-exclude",
            "Old",
        ])
        .unwrap();
        match cli.command {
            Command::Uninstall(args) => {
                let configs = args.portable.folder_configs();
                assert_eq!(configs.len(), 1);
                assert!(!configs[0].include_subfolders);
                assert_eq!(configs[0].max_depth, 2);
                assert_eq!(configs[0].exclusions, vec!["Old"]);
            }
            _ => panic!("wrong command"),
        }
        for depth in ["0", "6"] {
            assert!(Cli::try_parse_from([
                "rbu",
                "list",
                "--portable-dir",
                r"D:\Portable",
                "--portable-depth",
                depth,
            ])
            .is_err());
        }
    }
}
