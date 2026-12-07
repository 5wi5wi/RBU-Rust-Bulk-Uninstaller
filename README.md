# RBU - Rust Bulk Uninstaller

A memory-safe, fully offline Windows uninstaller with a native `egui` desktop app and a scriptable CLI — no WebView2, no telemetry, no background services.

[![CI](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/ci.yml/badge.svg)](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/ci.yml)
[![Release](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/release.yml/badge.svg)](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/release.yml)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?logo=windows&logoColor=white)](#installation--quick-start)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

## Overview

`RBU` is a from-scratch Rust bulk uninstaller for Windows 10 and 11 (x64 and ARM64). It finds software across every major installation source, removes it in bulk with unattended-friendly options, and then offers to clean up what the vendor uninstaller left behind.

The application ships as a native Windows installer or a portable `.zip`, both containing two executables: a dense native desktop UI for review and bulk selection, and a headless CLI for scripting and inventory export. Both run as ordinary user processes until you explicitly elevate.

**What makes it different**

- **Pure Rust, no WebView2.** The interface is drawn with `eframe`/`egui`; there is no HTML, CSS, Tauri, or embedded browser.
- **100% offline.** No HTTP client, telemetry, analytics, or update pings are compiled in.
- **Eight discovery sources**, deduplicated into one application list.
- **Safety-gated cleanup.** Every leftover candidate is confidence-scored and filtered before it can be deleted.
- **Portable by design.** Static CRT linking means no Visual C++ Redistributable requirement.

## Key Features

### Discovery

| Source | What is read |
|---|---|
| Registry | `Software\Microsoft\Windows\CurrentVersion\Uninstall` in HKLM/HKCU and 64/32-bit registry views |
| MSI | Windows Installer product enumeration and product info, including hidden products |
| MSIX / AppX | Installed packages through the WinRT `PackageManager` API |
| Winget | Package inventory exposed by winget |
| Scoop | Scoop applications, including custom `SCOOP` roots |
| Chocolatey | Chocolatey package directory inventory |
| Steam | `libraryfolders.vdf` plus each library's `appmanifest_*.acf` |
| Orphaned folders | Executable-bearing directories under `Program Files`, `Program Files (x86)`, and `%LOCALAPPDATA%\Programs` that no provider claims |

Results are merged and deduplicated so the same product is not listed twice because it appears in both the registry and MSI. Installer type, architecture, quiet-uninstall support, and Authenticode status are attached to each entry.

### Bulk uninstallation

- Sequential execution by default; MSI installers are always serialized because Windows Installer is single-instance.
- Optional parallel execution for independent non-MSI uninstallers.
- Every child process runs inside a Windows Job Object, so a bootstrapper that spawns helpers is not reported as finished early.
- Restart Manager detects processes locking the install directory; the queue can list them, request consent, and terminate them before uninstalling.
- Configurable per-app timeout, retry count, skip, and abort.
- Optional System Restore point before the queue starts.
- Structured event stream feeds both the GUI progress log and CLI JSON output.

### Leftover scanner

After an uninstall, `rbu` inspects the former install directory, empty publisher folders, `%APPDATA%`, `%LOCALAPPDATA%`, `%PROGRAMDATA%`, Start Menu and Desktop shortcuts, registry keys under HKCU/HKLM (including `WOW6432Node`), orphaned uninstall keys, scheduled tasks, and services that point at deleted executables.

Each candidate receives one of four confidence levels — `very-good`, `good`, `questionable`, or `bad` — with a human-readable reason. Only candidates at or above the requested threshold are eligible for cleanup.

### Startup manager

Lists entries from `Run`, `RunOnce`, per-user and machine Startup folders, and scheduled tasks. Entries can be disabled (moved to the disabled store), re-enabled, or deleted. The CLI mirrors the same operations.

### Native desktop GUI

- Virtualized, sortable table with columns for name, publisher, version, size, install date, source, certificate status, and quiet support.
- Instant search and filter chips: Hide system, Store apps, Orphaned, Invalid uninstallers, Unsigned.
- Docked inspector with details, notes, install path, and uninstall command.
- Five-step uninstall wizard: Review, Options, Running, Leftovers, Done.
- System, Light, and Dark themes.
- Background scanning with a responsive progress bar; no modal blocking during discovery.

### Headless CLI

Scriptable equivalents of every major workflow, JSON output on request, and stable exit codes for automation.

## Architecture

The workspace separates the engine from both frontends. `rbu-core` contains no platform-specific code: all OS access goes through traits in `rbu-core::ports`, implemented by `rbu-win32`. Raw Win32/WinRT calls live only in `rbu-win32`; `rbu-core`, `rbu-cli`, and `rbu-gui` are marked `#![forbid(unsafe_code)]`.

```mermaid
flowchart LR
    GUI["rbu-gui<br/>egui desktop UI"]
    CLI["rbu-cli<br/>headless commands"]
    CORE["rbu-core<br/>discovery · queue · junk · safety"]
    PORTS["port traits<br/>registry · filesystem · processes"]
    WIN32["rbu-win32<br/>Win32 / WinRT adapters"]
    OS["Windows<br/>registry · MSI · AppX · Restart Manager"]

    GUI --> CORE
    CLI --> CORE
    CORE --> PORTS
    PORTS --> WIN32
    WIN32 --> OS
```

| Crate | Produces | Responsibility |
|---|---|---|
| `rbu-core` | library | Domain model, discovery engine, heuristics, uninstall queue, junk scanner, safety engine, startup manager |
| `rbu-win32` | library | Registry (both views), MSI, AppX, Restart Manager, Job Objects, UAC, restore points, Recycle Bin, Authenticode, shortcuts, icons |
| `rbu-cli` | `rbu.exe` | `clap` command surface, JSON/CSV output, exit codes |
| `rbu-gui` | `rbu-gui.exe` | `eframe`/`egui` desktop interface, wizard, themes, persistence |

## Safety & Privacy Model

`rbu` deletes files and registry keys for a living, so destructive actions pass through several independent gates.

**Privilege model**

The executable manifest requests `asInvoker`. The application starts unelevated; the GUI exposes a **Restart as admin** action that relaunches through `ShellExecuteW` with the `runas` verb. Elevation is opt-in, and the CLI does not silently elevate.

**Path and registry denylists**

Hardcoded guards block deletion of drive roots, `C:\Windows` and its critical subdirectories (`System32`, `SysWOW64`, `WinSxS`, `Boot`, `Recovery`, `System32\config`), the `Program Files` and `Program Files (x86)` roots, `Common Files`, the user profile and `\Users` root, `ProgramData`, `AppData`, `LocalAppData`, and known folders such as Desktop, Documents, Downloads, Pictures, Videos, Start Menu, and Startup. Because known folders are resolved through the shell, redirected locations such as a OneDrive Desktop or Documents folder fall under the same protection.

Shared-runtime segments are refused as well: .NET and `Microsoft.NET` directories, Reference Assemblies, WebView2, and Visual C++ Redistributable paths.

Shortcut candidates must be `.lnk` files inside a known Start Menu or Desktop root. Registry guards block critical hives while allowing the narrow uninstall-key exceptions the scanner needs.

**Shared-leftover protection**

Before a candidate is marked safe, it is cross-checked against every app that remains installed. Shared publisher folders, shared runtimes, and another installed version of the same product are never offered for deletion.

**Generic-name guard**

A candidate whose name consists only of generic tokens — `Setup`, `Installer`, `Updater`, `Common`, `Shared`, `Bin`, `App`, `Microsoft`, `Windows`, `Program Files`, and similar — is blocked even when it sits in an otherwise plausible location.

**Backups and reversibility**

- Registry keys are exported to a timestamped, UTF-16LE `.reg` file before any registry deletion.
- File deletion defaults to the Windows Recycle Bin; permanent deletion is never the default.
- `--dry-run` reports what would happen without touching the system.
- An optional System Restore point can be created before a bulk queue runs.

**Privacy**

There is no network stack in the dependency graph, no telemetry, no crash uploader, and no update checker. Everything the application knows stays on the machine. Settings live in `%APPDATA%\rbu\gui-state.json`; GUI registry backups live under `%LOCALAPPDATA%\rbu\backups\`.

**SmartScreen**

The release archives and installers are currently unsigned. Windows SmartScreen may warn when you run them. Verify the download against `SHA256SUMS.txt` before choosing **More info → Run anyway**.

## Installation & Quick Start

### Windows installer

Download `rbu-<version>-<arch>-setup.exe` from the [releases page](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases), where `<arch>` is `x86_64` or `aarch64`.

The installer offers two scopes:

- **Per-user** (default, no elevation): installs to `%LocalAppData%\Programs\RBU`.
- **All users**: installs to `%ProgramFiles%\RBU` and requires elevation.

Both scopes can create a Start Menu shortcut (selected by default), an optional Desktop shortcut, and optionally add the `rbu` CLI to `PATH` (selected by default). Remove the application from **Settings → Apps → Installed apps**.

The x64 installer also runs on Windows 11 Arm64 through x64 emulation; use the `aarch64` installer for native Arm64.

### Portable archive

Download `rbu-<version>-<target>.zip` from the [releases page](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases), where `<target>` is `x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`.

Each archive contains:

```text
rbu-<version>-<target>/
├── rbu-gui.exe
├── rbu.exe
├── README.md
├── LICENSE-MIT
├── LICENSE-APACHE
└── SHA256SUMS.txt
```

Both executables are statically linked against the C runtime, so no Visual C++ Redistributable is required. Extract anywhere and run `rbu-gui.exe` for the desktop app or `rbu.exe` for the command line.

```powershell
Expand-Archive .\rbu-0.1.0-x86_64-pc-windows-msvc.zip -DestinationPath .\rbu
.\rbu\rbu-gui.exe
```

### Verify the download

The GitHub release also publishes a combined `SHA256SUMS.txt` covering the `.zip` archives and `-setup.exe` installers. Compare it with locally computed hashes:

```powershell
Get-FileHash .\rbu-0.1.0-x86_64-pc-windows-msvc.zip -Algorithm SHA256
Get-FileHash .\rbu-0.1.0-x86_64-setup.exe -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The `SHA256SUMS.txt` inside the extracted folder covers `rbu-gui.exe` and `rbu.exe`. Hash comparisons are case-insensitive.

### First run

1. Launch `rbu-gui.exe` from the Start Menu, the installation folder, or the extracted archive. Discovery starts in the background.
2. Review the table; system components are hidden by default.
3. Select entries and choose **Uninstall selected**.
4. In the wizard, keep or change quiet mode, restore point, process termination, and registry backup.
5. Review leftover candidates by confidence, then delete or skip them.

For a headless inventory:

```powershell
rbu list --json
```

Open a new terminal after installation so the updated `PATH` is visible. If you did not add the CLI to `PATH`, run `rbu.exe` from the installation folder or the extracted archive instead.

## CLI Reference

```text
rbu <COMMAND>

Commands:
  list        List installed applications
  uninstall   Uninstall one or more applications
  scan-junk   Scan for leftover files and registry keys
  startup     Manage startup entries
  export      Export the application list as JSON or CSV
```

### `list`

```text
rbu list [--source <SOURCE>] [--filter <QUERY>] [--all] [--json]
```

`--source` accepts `registry`, `msi`, `appx`, `winget`, `scoop`, `chocolatey`, `steam`, or `orphaned`. `--all` (alias `--include-system`) includes hidden system components.

```powershell
rbu list
rbu list --source winget --filter git
rbu list --all --json
```

### `uninstall`

```text
rbu uninstall [OPTIONS] <APP_ID_OR_LIST_FILE>...
```

| Option | Effect |
|---|---|
| `--quiet` | Prefer the vendor quiet-uninstall command |
| `--remove-junk <CONFIDENCE>` | Delete leftovers at or above `bad`, `questionable`, `good`, or `very-good` |
| `--restore-point` | Create a System Restore point first |
| `--dry-run` | Print actions without executing them |
| `--json` | Emit machine-readable results |

The positional argument accepts one or more application IDs, or a file containing one ID per line.

```powershell
rbu uninstall "Example App" --dry-run
rbu uninstall "Example App" --quiet --restore-point
rbu uninstall .\apps.txt --remove-junk good --json
```

### `scan-junk`

```text
rbu scan-junk [OPTIONS] <APP_ID>
```

`--min-confidence` defaults to `good`. The confidence parser accepts case-insensitive values with spaces, hyphens, or underscores.

```powershell
rbu scan-junk "Example App"
rbu scan-junk "Example App" --min-confidence very-good --json
```

### `startup`

```text
rbu startup list [--json]
rbu startup disable <ENTRY_ID>... [--dry-run] [--json]
rbu startup enable  <ENTRY_ID>... [--dry-run] [--json]
rbu startup delete  <ENTRY_ID>... [--dry-run] [--json]
```

### `export`

```text
rbu export <PATH>
```

The format is inferred from the extension: `.json` or `.csv`.

```powershell
rbu export .\inventory.json
rbu export .\inventory.csv
```

### Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Failure |
| `2` | Usage error |
| `3` | Partial success |
| `4` | Reboot required |

When `--json` is set, errors are returned as an `{"error": ...}` object on standard output.

## GUI Reference

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+F` | Focus search and switch to the Applications tab |
| `F5` | Rescan installed software |
| `Ctrl+A` | Select all filtered rows |
| `Delete` | Open the uninstall wizard for the current selection |
| `Ctrl+Enter` | Save the note editor |
| `Esc` | Close the active modal or cancel the note editor |

Global shortcuts are suppressed while a modal is open or focus is inside a text field.

### Views and actions

- **Applications** and **Startup** tabs in the title bar.
- Theme selector: System, Light, Dark.
- Filter chips: Hide system, Store apps, Orphaned, Invalid uninstallers, Unsigned; a ghost action clears all active filters.
- Right-click menu: Show details, Open install dir, Open in Regedit, Copy uninstall command, Edit note, Uninstall.
- Status bar: visible and total counts, selected count and size, scan progress, and transient success or error messages.

## Building from Source

### Prerequisites

- **Rust 1.92** or newer (workspace MSRV).
- **Visual Studio 2022 Build Tools** with the Desktop development with C++ workload.
- **Windows SDK** providing `rc.exe` for the embedded application manifest and icon.

### Build

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller
cargo build --release -p rbu-gui -p rbu-cli
```

The binaries land in `target\release\rbu-gui.exe` and `target\release\rbu.exe`. `.cargo\config.toml` enables `+crt-static` for both supported MSVC targets.

For ARM64:

```powershell
rustup target add aarch64-pc-windows-msvc
cargo build --release --target aarch64-pc-windows-msvc -p rbu-gui -p rbu-cli
```

### Package a portable archive

```powershell
pwsh scripts/package.ps1 -Target x86_64-pc-windows-msvc
```

The script stages the two executables with the licenses and a generated `SHA256SUMS.txt`, then writes `dist\rbu-<version>-<target>.zip`. The version defaults to the `rbu-gui` workspace package version.

### Build a Windows installer

Install [Inno Setup 6.3 or newer](https://jrsoftware.org/isdl.php); `winget install JRSoftware.InnoSetup` also works. Then build the binaries and run:

```powershell
pwsh scripts/build-installer.ps1 -Target x86_64-pc-windows-msvc
```

For ARM64, build the ARM64 binaries first, then run the script with the matching target:

```powershell
cargo build --release --target aarch64-pc-windows-msvc -p rbu-gui -p rbu-cli
pwsh scripts/build-installer.ps1 -Target aarch64-pc-windows-msvc
```

The script reads the version from the `rbu-gui` package and writes `dist\rbu-<version>-x86_64-setup.exe` or `dist\rbu-<version>-aarch64-setup.exe`. It uses the portable binaries in `target\<target>\release`, falling back to `target\release`.

### Checks

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

CI runs the same checks on `windows-latest` and cross-checks the ARM64 target. The release workflow builds both targets and their installers on tags matching `v*`.

## License

Licensed under either of:

- MIT License — see [LICENSE-MIT](LICENSE-MIT)
- Apache License, Version 2.0 — see [LICENSE-APACHE](LICENSE-APACHE)

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project shall be dual-licensed as above, without additional terms or conditions.
