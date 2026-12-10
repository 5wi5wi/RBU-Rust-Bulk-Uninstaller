//! Handing a verified update to Inno Setup, or swapping a portable copy.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rbu_core::update::InstallScope;

use crate::error::Win32Error;
use crate::process::spawn_detached;

/// How long the file swap waits for the old GUI to exit.
pub const PORTABLE_WAIT_SECONDS: u32 = 60;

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
}
