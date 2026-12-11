//! Handing a verified update to Inno Setup, or swapping a portable copy.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rbu_core::ports::{ElevationError, ElevationService};
use rbu_core::update::InstallScope;

use crate::elevation::Win32Elevation;
use crate::error::Win32Error;
use crate::process::spawn_detached;

/// How long the file swap waits for the old GUI to exit.
pub const PORTABLE_WAIT_SECONDS: u32 = 60;

/// Every updater entry RBU stages under `%TEMP%` starts with this prefix.
///
/// The updater owns this namespace: `rbu-update-<version>` staging folders and
/// `rbu-update-apply-<pid>.ps1` helpers. Anything else in `%TEMP%` is left alone.
pub const TEMP_PREFIX: &str = "rbu-update-";

/// How an installer must be started for the detected install scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallerLaunch {
    /// Launch directly: RBU already has the rights it needs.
    Direct,
    /// All-users install from an unelevated process: `ShellExecuteExW` with the
    /// `runas` verb so Windows raises a normal UAC prompt.
    Elevated,
}

/// Decide the launch path for an installer update.
///
/// A per-user install is always launched unelevated, even when RBU happens to be
/// running as administrator, so the update keeps writing to the same hive.
pub fn installer_launch(scope: InstallScope, elevated: bool) -> InstallerLaunch {
    match scope {
        InstallScope::PerUser => InstallerLaunch::Direct,
        InstallScope::Machine if elevated => InstallerLaunch::Direct,
        InstallScope::Machine => InstallerLaunch::Elevated,
    }
}

/// Why an installer update could not be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateLaunchError {
    /// The user dismissed the UAC prompt; the update is retryable as-is.
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for UpdateLaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Administrator approval was cancelled"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<Win32Error> for UpdateLaunchError {
    fn from(error: Win32Error) -> Self {
        Self::Failed(format!("could not start the installer: {error}"))
    }
}

impl From<ElevationError> for UpdateLaunchError {
    fn from(error: ElevationError) -> Self {
        match error {
            ElevationError::Cancelled => Self::Cancelled,
            other => Self::Failed(format!("could not start the installer: {other}")),
        }
    }
}

/// Inno Setup switches for an in-place update: silent, close and reopen RBU,
/// never reboot, and the same install scope so the update does not duplicate the
/// installation next to the existing one.
pub fn installer_arguments(scope: InstallScope) -> Vec<&'static str> {
    vec![
        "/SILENT",
        "/CLOSEAPPLICATIONS",
        "/RESTARTAPPLICATIONS",
        "/NORESTART",
        match scope {
            InstallScope::Machine => "/ALLUSERS",
            InstallScope::PerUser => "/CURRENTUSER",
        },
    ]
}

/// Start the verified installer and return its process id.
///
/// The caller exits afterwards so Inno Setup can replace the binaries it owns.
pub fn launch_installer(setup: &Path, scope: InstallScope) -> Result<u32, Win32Error> {
    let arguments = installer_arguments(scope);
    let arguments: Vec<&OsStr> = arguments.iter().map(OsStr::new).collect();
    spawn_detached(setup, &arguments)
}

/// Launch a verified installer, raising UAC for an all-users update when RBU is
/// unelevated.
///
/// The elevated path goes through `ShellExecuteExW` + `runas` rather than
/// `CreateProcess`, because only the shell verb raises the consent prompt. A
/// dismissed prompt returns [`UpdateLaunchError::Cancelled`] so the update modal
/// can stay open and offer a retry instead of exiting.
pub fn launch_installer_checked(
    setup: &Path,
    scope: InstallScope,
    elevated: bool,
) -> Result<Option<u32>, UpdateLaunchError> {
    match installer_launch(scope, elevated) {
        InstallerLaunch::Direct => Ok(Some(launch_installer(setup, scope)?)),
        InstallerLaunch::Elevated => {
            let arguments: Vec<String> = installer_arguments(scope)
                .into_iter()
                .map(str::to_owned)
                .collect();
            Win32Elevation::new()
                .spawn_elevated(setup, &arguments)
                .map_err(UpdateLaunchError::from)?;
            // The elevated process handle is owned by the shell handoff, not RBU.
            Ok(None)
        }
    }
}

/// Whether a `%TEMP%` entry is updater staging RBU created.
///
/// Strict prefix match: `rbu-update-old` matches, `rbu-update` and
/// `xrbu-update-1` do not.
pub fn is_update_temp_entry(name: &str) -> bool {
    name.strip_prefix(TEMP_PREFIX)
        .is_some_and(|rest| !rest.is_empty())
}

/// Remove leftover updater staging from earlier runs.
///
/// Best effort by design: a locked or in-use entry is skipped silently, and the
/// count of removed entries is returned for logging. Entries that are not updater
/// staging are never touched, and the helper script belonging to `current_pid` is
/// kept so a running apply is not disturbed.
pub fn cleanup_stale_update_temp_in(root: &Path, current_pid: u32) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let own_script = format!("{TEMP_PREFIX}apply-{current_pid}.ps1");
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !is_update_temp_entry(name) || name == own_script {
            continue;
        }
        let path = entry.path();
        let ok = match entry.file_type() {
            Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(&path).is_ok(),
            Ok(_) => std::fs::remove_file(&path).is_ok(),
            Err(_) => false,
        };
        if ok {
            removed += 1;
        }
    }
    removed
}

/// Remove leftover updater staging from `%TEMP%` for this process.
pub fn cleanup_stale_update_temp() -> usize {
    cleanup_stale_update_temp_in(&std::env::temp_dir(), std::process::id())
}

/// A PowerShell literal: single quotes, with embedded quotes doubled.
fn ps_literal(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}

/// The detached helper that replaces a portable copy once the GUI has exited.
///
/// Windows locks running executables, so the copy happens after the process is
/// gone. Everything is a single-quoted literal, and the script is run with
/// `-File` so no shell ever parses a path.
pub fn portable_update_script(staged: &Path, target: &Path, gui: &Path, pid: u32) -> String {
    format!(
        r#"# RBU portable update helper.
$ErrorActionPreference = 'Stop'
$targetPid = {pid}
$staged = {staged}
$target = {target}
$gui = {gui}

try {{
    $deadline = [DateTime]::UtcNow.AddSeconds({wait})
    while ([DateTime]::UtcNow -lt $deadline) {{
        if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) {{ break }}
        Start-Sleep -Milliseconds 200
    }}

    Get-ChildItem -LiteralPath $staged -Force | ForEach-Object {{
        Copy-Item -LiteralPath $_.FullName -Destination $target -Recurse -Force
    }}

    Start-Process -FilePath $gui -WorkingDirectory $target
}}
finally {{
    Remove-Item -LiteralPath (Split-Path -Parent $staged) -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
}}
"#,
        staged = ps_literal(staged),
        target = ps_literal(target),
        gui = ps_literal(gui),
        wait = PORTABLE_WAIT_SECONDS,
    )
}

fn powershell() -> PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
    Path::new(&root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// Write the file-swap script and start it detached. Returns the script path.
pub fn spawn_portable_update(
    staged: &Path,
    target: &Path,
    gui: &Path,
    pid: u32,
) -> Result<PathBuf, Win32Error> {
    let script_path = std::env::temp_dir().join(format!("rbu-update-apply-{pid}.ps1"));
    let script = portable_update_script(staged, target, gui, pid);
    // PowerShell 5.1 reads a BOM-less script as ANSI, which mangles non-ASCII
    // user names in the paths above.
    let mut body = Vec::with_capacity(script.len() + 3);
    body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    body.extend_from_slice(script.as_bytes());
    std::fs::write(&script_path, body)?;

    let program = powershell();
    let script_arg = script_path.as_os_str();
    let arguments: [&OsStr; 8] = [
        OsStr::new("-NoProfile"),
        OsStr::new("-NonInteractive"),
        OsStr::new("-ExecutionPolicy"),
        OsStr::new("Bypass"),
        OsStr::new("-WindowStyle"),
        OsStr::new("Hidden"),
        OsStr::new("-File"),
        script_arg,
    ];
    spawn_detached(&program, &arguments)?;
    Ok(script_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_switch_set_matches_the_scope() {
        let per_user = installer_arguments(InstallScope::PerUser);
        assert_eq!(
            per_user[..4],
            [
                "/SILENT",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
                "/NORESTART"
            ]
        );
        assert_eq!(per_user[4], "/CURRENTUSER");
        assert_eq!(installer_arguments(InstallScope::Machine)[4], "/ALLUSERS");
    }

    #[test]
    fn script_uses_quoted_literals_and_the_running_pid() {
        let script = portable_update_script(
            Path::new(r"C:\Temp\rbu-update-0.4.0\staged"),
            Path::new(r"C:\Users\ana\AppData\Local\Programs\RBU"),
            Path::new(r"C:\Program Files\RBU\rbu-gui.exe"),
            4242,
        );
        assert!(script.contains("$targetPid = 4242"));
        assert!(script.contains(r"$staged = 'C:\Temp\rbu-update-0.4.0\staged'"));
        assert!(script.contains(r"$gui = 'C:\Program Files\RBU\rbu-gui.exe'"));
        assert!(script.contains("AddSeconds(60)"));
        assert!(script.contains("Start-Process -FilePath $gui"));
    }

    #[test]
    fn script_escapes_quotes_in_paths() {
        let script = portable_update_script(
            Path::new(r"C:\Temp\o'brien\staged"),
            Path::new(r"C:\Temp\o'brien\rbu"),
            Path::new(r"C:\Temp\o'brien\rbu\rbu-gui.exe"),
            7,
        );
        assert!(script.contains(r"$target = 'C:\Temp\o''brien\rbu'"));
        assert!(!script.contains(r"'C:\Temp\o'brien\rbu'"));
    }

    #[test]
    fn elevation_decision_matrix_covers_scope_and_token() {
        // Per-user stays unelevated in both token states so the update keeps
        // writing to the same hive.
        assert_eq!(
            installer_launch(InstallScope::PerUser, false),
            InstallerLaunch::Direct
        );
        assert_eq!(
            installer_launch(InstallScope::PerUser, true),
            InstallerLaunch::Direct
        );
        // All-users uses the direct path only when RBU already holds the rights.
        assert_eq!(
            installer_launch(InstallScope::Machine, true),
            InstallerLaunch::Direct
        );
        assert_eq!(
            installer_launch(InstallScope::Machine, false),
            InstallerLaunch::Elevated
        );
    }

    #[test]
    fn elevated_all_users_install_passes_the_expected_switch_set() {
        let arguments = installer_arguments(InstallScope::Machine);
        assert_eq!(
            arguments,
            vec![
                "/SILENT",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
                "/NORESTART",
                "/ALLUSERS",
            ]
        );
        // The elevated path forwards exactly these switches to ShellExecuteExW.
        assert!(arguments.contains(&"/ALLUSERS"));
        assert!(!installer_arguments(InstallScope::PerUser).contains(&"/ALLUSERS"));
    }

    #[test]
    fn cancellation_display_is_retryable_wording() {
        let cancelled = UpdateLaunchError::from(ElevationError::Cancelled);
        assert_eq!(cancelled, UpdateLaunchError::Cancelled);
        assert_eq!(
            cancelled.to_string(),
            "Administrator approval was cancelled"
        );
        let failed = UpdateLaunchError::from(ElevationError::Failed("boom".into()));
        assert!(matches!(failed, UpdateLaunchError::Failed(_)));
    }

    #[test]
    fn temp_prefix_is_strict() {
        for name in [
            "rbu-update-0.4.0",
            "rbu-update-apply-1234.ps1",
            "rbu-update-x",
        ] {
            assert!(is_update_temp_entry(name), "rejected {name:?}");
        }
        for name in [
            "rbu-update-",
            "rbu-update",
            "xrbu-update-1",
            "rbu-restart-1.json",
            "rbu-signature-cache",
            "unrelated.tmp",
            "",
        ] {
            assert!(!is_update_temp_entry(name), "accepted {name:?}");
        }
    }

    #[test]
    fn stale_temp_cleanup_only_touches_updater_staging() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        std::fs::create_dir(root.join("rbu-update-0.3.1")).expect("old staging dir");
        std::fs::write(root.join("rbu-update-0.3.1").join("staged.zip"), b"x")
            .expect("staged payload");
        std::fs::create_dir(root.join("rbu-update-0.3.2")).expect("newer staging dir");
        std::fs::write(root.join("rbu-update-apply-999.ps1"), b"# helper").expect("old helper");
        // Kept: the current process helper, another RBU family, and a stranger.
        std::fs::write(root.join("rbu-update-apply-4242.ps1"), b"# ours").expect("own helper");
        std::fs::write(root.join("rbu-restart-1.json"), b"{}").expect("restart handoff");
        std::fs::create_dir(root.join("not-rbu")).expect("foreign dir");
        std::fs::write(root.join("rbu-update"), b"no dash").expect("near miss file");

        let removed = cleanup_stale_update_temp_in(root, 4242);

        assert_eq!(removed, 3, "two staging dirs and the stale helper");
        assert!(!root.join("rbu-update-0.3.1").exists());
        assert!(!root.join("rbu-update-0.3.2").exists());
        assert!(!root.join("rbu-update-apply-999.ps1").exists());
        assert!(
            root.join("rbu-update-apply-4242.ps1").exists(),
            "the running helper must survive"
        );
        assert!(root.join("rbu-restart-1.json").exists());
        assert!(root.join("not-rbu").exists());
        assert!(root.join("rbu-update").exists());
    }

    #[test]
    fn stale_temp_cleanup_is_harmless_without_a_temp_dir() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("no-such-directory");
        assert_eq!(cleanup_stale_update_temp_in(&missing, 1), 0);
    }
}
