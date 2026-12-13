
<div align="center">
  <img src="assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU - Rust Bulk Uninstaller</h1>
  <p><strong>Bulk-uninstall Windows software, clean up what is left, and keep the machine fast.</strong></p>
  <p>A native Rust rewrite of Bulk Crap Uninstaller for Windows 10 and 11 (x64 and Arm64).</p>
</div>

---

RBU is an independent, clean-room Rust rewrite of [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller). It keeps the idea that made BCU useful — discover everything installed, remove many apps in one pass, then review the leftovers by confidence — and rebuilds it as a native Windows application.

- **Fast and self-contained.** Native Rust binaries compiled against the static C runtime — no .NET runtime, no WebView2, no background service, and nothing else to install.
- **Memory-safe where it counts.** `rbu-core`, `rbu-cli`, and `rbu-gui` enforce `#![forbid(unsafe_code)]`. All Win32/WinRT API calls are isolated in `rbu-win32`.
- **Two frontends, one engine.** A Fluent-inspired `egui` desktop app (Dark, Light, and System themes) and a scriptable CLI with JSON output share the same parallel discovery, uninstall, and cleanup engine.
- **Safe defaults.** Dry runs, System Restore points, mandatory `.reg` backups before registry deletion, Recycle Bin deletion, a system-path denylist, and shared-leftover protection.

> [!NOTE]
> RBU is not affiliated with or endorsed by Klocman or the BCU project. BCU is the inspiration; RBU is a from-scratch implementation.

## Screenshots

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshot-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/screenshot-light.png">
  <img alt="RBU main window with the application table, filters, and Disk Footprint treemap" src="assets/screenshot-dark.png">
</picture>

### RBU vs BCU comparison

https://github.com/user-attachments/assets/d515ce5a-6b83-4256-a82d-e5e6eee54c26

## Features

**Discovery** — scans twelve sources in parallel and merges duplicates:

- Registry uninstall keys in HKLM and HKCU, both 32- and 64-bit views
- MSI products through the Windows Installer API
- Microsoft Store / MSIX packages through WinRT
- Winget, Scoop (including custom roots), and Chocolatey
- Steam libraries and app manifests
- Epic Games Launcher, GOG Galaxy, EA App, and Ubisoft Connect game installs
- Orphaned application folders that no registered provider claims

**Bulk uninstall** — quiet uninstall strings, installer heuristics, a command tokenizer that handles spaces and quotes, and Job Objects that track child processes to completion. MSI installs run one at a time; other installers can run in parallel. Per-app timeouts, retries, skip/abort controls, and a live event stream keep both frontends informed.

**Leftover & dead-registry cleanup** — after uninstalling, RBU can scan for:

- Leftover install directories, empty publisher folders, and Start Menu or Desktop shortcuts
- Files under `%APPDATA%`, `%LOCALAPPDATA%`, and `%PROGRAMDATA%`
- Registry keys under HKCU and HKLM, including `WOW6432Node`
- Scheduled tasks and services that point at missing executables

Every candidate gets a confidence level (`VeryGood`, `Good`, `Questionable`, `Bad`) and a human-readable reason. Registry-backed apps whose uninstaller executable is missing are also flagged under **Invalid uninstallers** so dead entries can be removed safely after an automatic `.reg` backup.

**Disk Footprint treemap** — an interactive storage strip beneath the app list showing space usage across your filtered apps, with `Linear` / `Balanced` scaling, a **Hide games** toggle, click-to-inspect, and `Ctrl+Click` selection.

**Startup Manager** — sortable table of Run/RunOnce entries, Startup folder items, and scheduled tasks with instant `Ctrl+F` search, quick filters (`Enabled`, `Disabled`, `User`, `Machine`), and one-click enable, disable, or delete.

**Desktop GUI** — a Fluent-inspired layered interface with Light, Dark, and System themes; a virtualized, sortable app table with exception-first status badges; a **Hidden** apps tab; an Inspector sidebar with custom notes; persistent window placement; a review-first bulk uninstall wizard; an optional elevation restart; a SHA-256 verified **in-app updater** for both installer and portable builds; and a persistent **Uninstall history** that records reclaimed space.

**CLI** — the same engine with machine-readable JSON output, CSV/JSON export, and stable exit codes for scripts and automation.

## Installation

### Windows installer

Download the latest release from [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Platform | Installer |
| --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` |
| Windows on Arm | `rbu-<version>-aarch64-setup.exe` |

The installer can install for the current user (no administrator required, into `%LocalAppData%\Programs\RBU`) or for all users (administrator required, into `%ProgramFiles%\RBU`). Start Menu and Desktop shortcuts are optional, as is adding `rbu` to `PATH`.

> [!NOTE]
> RBU starts unelevated by design. Click **Restart as admin** in the GUI, or launch the CLI from an elevated terminal, when you need to remove all-users installs, create a restore point, modify HKLM, or clean protected locations.

### Portable

Download `rbu-<version>-x86_64-pc-windows-msvc.zip` or `rbu-<version>-aarch64-pc-windows-msvc.zip`, extract it anywhere, and run `rbu-gui.exe` or `rbu.exe`. Each archive contains both executables, this README, both license files, and `SHA256SUMS.txt`.

### In-app updates & download verification

When a newer GitHub Release is available, the GUI shows an **Update** pill in the title bar. Opening it displays release notes and lets you update in place (launching the Inno Setup installer for installed builds or staging a clean binary swap for portable builds). Every download is fetched over HTTPS from GitHub's release hosts and verified against `SHA256SUMS.txt` before execution or extraction.

For manual downloads, compare the archive hash before running it:

```powershell
Get-FileHash .\rbu-<version>-x86_64-pc-windows-msvc.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

You can also verify the extracted binaries against the `SHA256SUMS.txt` inside the archive.

> [!WARNING]
> Release binaries are not code-signed yet, so Windows SmartScreen may warn when you run them. Verify the SHA-256 hash against the release's `SHA256SUMS.txt` before bypassing the warning.

## Quick start

The examples below assume `rbu` is on `PATH`. For a portable copy, use `.\rbu.exe` instead.

### GUI

Launch `rbu-gui` from the Start Menu, or run `.\rbu-gui.exe` from a portable extraction. RBU scans on startup. Search or filter the list, select the apps you want, then choose **Uninstall selected**. The wizard walks through review, options, running, leftover review, and completion.

### CLI

App IDs are printed by `rbu list`. IDs are source-prefixed, for example `winget:Git.Git`, `scoop:7zip`, `choco:git`, `msi:{GUID}`, `appx:<package-full-name>`, or `steam:<app-id>`. Registry IDs are stable hashes, so copy those from the list rather than typing them.

```powershell
# See everything RBU can uninstall
rbu list

# Filter by source or text
rbu list --source winget --filter git

# Preview a removal without changing the machine
rbu uninstall "winget:Git.Git" --dry-run

# Quiet uninstall, with a restore point and leftover cleanup
rbu uninstall "winget:Git.Git" --quiet --restore-point --remove-junk good

# Inspect leftovers for one app
rbu scan-junk "winget:Git.Git" --min-confidence good

# Startup entries and a full export
rbu startup list
rbu export apps.json

# Registry and Program Files cleanup (both preview first)
rbu dead-registry --dry-run
rbu program-files --min-confidence good
rbu program-files --remove --dry-run

# Close whatever holds an uninstaller open instead of skipping the app
rbu uninstall "winget:Git.Git" --kill-locking

# Restore point and update check
rbu restore-point create --description "before cleanup"
rbu update --check
```

To remove several apps, pass multiple IDs or a text file with one ID per line:

```powershell
rbu uninstall .\apps-to-remove.txt --restore-point
```

> [!TIP]
> Use `--dry-run` first, and keep the default sequential handling for MSI products. Bulk removals are easier to review in the GUI wizard.

## CLI reference

| Command | Description |
| --- | --- |
| `rbu list` | List discovered applications. |
| `rbu uninstall <id-or-list-file>...` | Uninstall one or more apps, or read IDs from a file. |
| `rbu scan-junk <id>` | Scan for leftovers belonging to one app. |
| `rbu startup <list\|disable\|enable\|delete>` | Manage startup entries. |
| `rbu export <path.json\|path.csv>` | Export the full discovery report. |
| `rbu dead-registry` | List dead uninstall registry entries and delete them after a `.reg` backup. |
| `rbu program-files` | Scan unclaimed Program Files folders and remove selected safe ones. |
| `rbu restore-point create` | Create a Windows System Restore point. |
| `rbu update` | Check the GitHub release feed, or apply a verified update. |

### `rbu list`

| Option | Description |
| --- | --- |
| `--source <source>` | Limit results to `registry`, `msi`, `appx`, `winget`, `scoop`, `chocolatey`, `steam`, `epic`, `gog`, `ea`, `ubisoft`, or `orphaned`. |
| `--filter <query>` | Match against app ID, display name, or publisher. |
| `--all`, `--include-system` | Include system components that are hidden by default. |
| `--dead-only` | Show only registry entries whose uninstall command is already gone. |
| `--unsigned-only` | Show only apps whose uninstaller is unsigned. Requires `--verify-signatures`. |
| `--sort <field>` | Sort by `name`, `size`, `date`, or `publisher`. Missing values always sort last. |
| `--desc` | Reverse the `--sort` order. Not valid without `--sort`. |
| `--json` | Print JSON instead of tab-separated text. |

### `rbu uninstall`

| Option | Description |
| --- | --- |
| `--quiet` | Prefer quiet uninstall commands and synthesized silent arguments. |
| `--remove-junk <level>` | After uninstalling, remove leftovers at or above the given confidence. |
| `--restore-point` | Create a System Restore point before starting. Requires elevation. |
| `--kill-locking` | Terminate processes holding an uninstaller open instead of skipping the app. |
| `--dry-run` | Resolve and report the plan without running uninstallers or deleting anything. |
| `--json` | Print structured JSON results. |

### `rbu scan-junk`

| Option | Description |
| --- | --- |
| `--min-confidence <level>` | Minimum confidence to report: `bad`, `questionable`, `good`, or `very-good`. Defaults to `good`. |
| `--json` | Print JSON instead of text. |

### `rbu startup`

`list` shows Run/RunOnce registry entries, Startup folder items, and scheduled tasks. `disable`, `enable`, and `delete` take one or more entry IDs and support `--dry-run` and `--json`. The CLI never prompts: if an app must be closed before removal, it skips that app instead of waiting for consent.

### `rbu dead-registry`

Finds uninstall registry keys whose recorded uninstaller no longer exists and deletes them. Every key is exported to a `.reg` file under `%LOCALAPPDATA%\rbu\backups\dead-registry-<timestamp>\` before it is removed; if a backup fails, that key is left untouched. HKLM keys need an elevated terminal.

| Option | Description |
| --- | --- |
| `--dry-run` | List the dead entries and the backup folder without writing or deleting anything. |
| `--json` | Print `entries`, `removals`, and `backup_directory` as JSON. |

Exit status is `3` when at least one key could not be removed (for example, no elevation), `1` when no backup folder can be resolved, and `0` otherwise.

### `rbu program-files`

Scans direct children of the Program Files roots for folders no installed app claims. Empty folders are the default selection; other leftovers appear at lower confidence. Every target is re-checked before deletion: it must still be a direct child of Program Files, must not be a reparse point, and must still be unclaimed. Folders go to the Recycle Bin unless `--permanent` is passed.

| Option | Description |
| --- | --- |
| `--remove` | Delete the selected folders. Without this (or `--dry-run`) the command only lists candidates. |
| `--all` | With `--remove`, delete every reported folder instead of only the default selection. |
| `--path <dir>` | Delete one specific folder, repeatable. Cannot be combined with `--all`. |
| `--min-confidence <level>` | Minimum confidence to report and remove: `bad`, `questionable`, `good` (default), or `very-good`. |
| `--permanent` | Delete permanently instead of using the Recycle Bin. |
| `--dry-run` | Show the target list and mode without deleting anything. |
| `--json` | Print the scan report and deletions as JSON. |

Exit status is `3` when at least one folder could not be removed, and `0` otherwise.

### `rbu restore-point create`

Creates a Windows System Restore point. The terminal must already be elevated; RBU reports the same cause (access denied, System Protection disabled, service stopped) that the GUI does instead of exiting silently.

| Option | Description |
| --- | --- |
| `--description <text>` | Description stored with the point. Sanitized like the GUI: control characters and repeated whitespace collapse, and the text is capped at 200 characters. Defaults to `RBU manual restore point`. |
| `--json` | Print `{ "created": true, "description": "..." }`. |

### `rbu update`

Checks GitHub for a newer stable release of RBU. `--apply` downloads the asset for this copy, verifies it against the release `SHA256SUMS.txt`, and then hands it to Inno Setup (installed copy) or the portable file swap. The downloaded payload is deleted if the checksum does not match.

| Option | Description |
| --- | --- |
| `--check` | Check only. This is also the default when `--apply` is absent. |
| `--apply` | Download, verify, and start the update. Cannot be combined with `--check` or `--dry-run`. |
| `--dry-run` | Print the plan (current version, release, asset, checksum policy) without downloading. |
| `--json` | Print the check or apply result as JSON. |

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success. |
| `1` | Failure, including an aborted operation. |
| `2` | Usage error. |
| `3` | Partial success: one or more items failed or were skipped, or cleanup failed. |
| `4` | Success, but a reboot is required. |

In `--json` mode, runtime errors are printed to stdout as `{"error": "..."}` with exit code `1`. Argument and usage errors stay on stderr with exit code `2`. Logging, when enabled, goes to stderr.

## GUI reference

The main table shows Name, Publisher, Version, Size, Install date, Source, Certificate, and Quiet support. Use the search field or the toggle and diagnostic chips — **Hide system**, **Store apps**, **Orphaned**, **Invalid uninstallers**, and **Unsigned** — to narrow the list.

| Shortcut | Action |
| --- | --- |
| `Ctrl+F` | Focus the search field (Applications, Hidden, and Startup). |
| `F5` | Rescan installed software. |
| `Ctrl+A` | Select all currently visible apps. |
| `Up` / `Down` | Move the focused row through the visible order. |
| `Space` | Toggle the focused row's checkbox (Applications and Hidden). |
| `Shift+Click` | Extend the selection from the last clicked row across the visible order. |
| `Delete` | Open the uninstall wizard for the selection. |
| `Ctrl+Enter` | Save the note editor. |

Right-click an app for details, **Open install dir**, **Open in Regedit**, **Verify signature**, **Search web**, **`Copy ▸`** (Name, Publisher, Version, Install location, Uninstall command, Uninstaller SHA-256, Registry key, App ID, or full summary), **Hide app**, **Edit custom note**, **Remove dead registry entry** (when invalid), or **Uninstall**. **Verify signature** and **Uninstaller SHA-256** stay disabled until a local uninstaller executable resolves.

The bulk wizard has four steps plus a completion screen: **Review**, **Options**, **Running**, **Leftovers**, and **Done**. Options include quiet mode, a restore point (requires elevation), registry backup, and consent to terminate processes that lock the install directory. Leftovers are grouped by confidence; registry candidates are only removed after a `.reg` backup is written.

**Tools ▾** holds the cleanup utilities — **Clean up "Program Files" folders…**, **Start Disk Cleanup**, and **Create a new restore point** — plus **Uninstall history…**, which lists the latest 500 recorded removals with a filter, the reclaimed space for each entry, and a running total. Clearing the log needs a second confirmation click.

GUI settings (including theme, hidden apps, custom notes, and window placement) are stored in `%APPDATA%\rbu\gui-state.json` (falling back to `%LOCALAPPDATA%`). Recovery backups are written under `%LOCALAPPDATA%\rbu\backups\`. Uninstall history lives beside `gui-state.json` in `%APPDATA%\rbu\uninstall-history.json`, capped at the latest 500 entries and written atomically.

## Safety model

RBU treats deletion as the last step, not the first.

- **System denylist.** Hardcoded guards block Windows, System32, the root of Program Files, the root of Users, and other critical locations.
- **Shared-leftover protection.** Every candidate is checked against all remaining installed apps, so shared publisher folders, runtimes, and other versions of the same app are not offered for deletion.
- **Generic-name guard.** Generic names such as `Updater`, `Setup`, `Common`, `Bin`, and `Microsoft` are never used on their own to claim a leftover.
- **Confidence and reasons.** Each candidate carries a level and an explanation, so questionable items can be reviewed instead of blindly deleted.
- **Backups.** Registry keys are exported to timestamped `.reg` files before removal (with accurate `WOW6432Node` paths for 32-bit HKLM entries); files can go to the Recycle Bin instead of being permanently deleted.
- **Reversible steps.** `--dry-run` reports the plan without acting, and System Restore points are available before bulk changes.

> [!WARNING]
> Running process termination, restore points, and all-users uninstalls need administrator rights. RBU deliberately starts without elevation so that per-user work stays low-risk.

## Architecture

RBU is a Cargo workspace with a strict engine/UI split:

| Crate | Responsibility |
| --- | --- |
| `rbu-win32` | Win32 and WinRT wrappers: registry, MSI, AppX, signatures, elevation, restore points, Job Objects, Recycle Bin, shortcuts, restart manager, scheduled tasks, and update handoff. |
| `rbu-core` | Domain model, discovery providers, deduplication, installer heuristics, uninstall queue, leftover scanner, safety rules, startup manager, and SHA-256 update verification. Platform access goes through traits in `ports`. |
| `rbu-cli` | `clap` command-line frontend with JSON/CSV output and stable exit codes. |
| `rbu-gui` | `eframe`/`egui` desktop frontend: Fluent table, Disk Footprint treemap, filters, bulk wizard, inspector, hidden tab, startup manager, in-app updater, and persistence. |

```mermaid
flowchart LR
    CLI[rbu-cli] --> Core[rbu-core]
    GUI[rbu-gui] --> Core
    Core --> Ports[ports traits]
    Ports --> Win32[rbu-win32]
    Win32 --> API[Windows APIs]
```

Discovery providers run in parallel through `rayon`. The engine deduplicates results, classifies installers, verifies signatures, and hands the merged list to the CLI or GUI. Uninstall jobs report progress as structured events; cleanup runs only after the uninstall queue finishes.

RBU has no account system, telemetry, or background daemon. Scanning and uninstalling happen locally; the only network requests are the GUI's GitHub Releases update check and user-initiated downloads.

## Building from source

Requirements:

- Windows 10 or 11
- Rust 1.92 or newer with the MSVC toolchain
- Visual Studio 2022 Build Tools with **Desktop development with C++**, plus the Windows SDK (`rc.exe` is used for the manifest and icon)
- Inno Setup 6.3 or newer, only for building the installer

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --release
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

The release binaries are written to `target\release\rbu-gui.exe` and `target\release\rbu.exe`.

Build a portable archive:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc
```

Build the installer:

```powershell
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc
```

For Arm64, install the target first, then pass it to both scripts:

```powershell
rustup target add aarch64-pc-windows-msvc
cargo build --release --target aarch64-pc-windows-msvc -p rbu-gui -p rbu-cli
.\scripts\package.ps1 -Target aarch64-pc-windows-msvc
.\scripts\build-installer.ps1 -Target aarch64-pc-windows-msvc
```

Both scripts read the version from the workspace and write their outputs to `dist\`.

### Diagnostics

Both frontends keep tracing off unless `RUST_LOG` is set. Logs go to stderr, so CLI JSON on stdout stays clean:

```powershell
$env:RUST_LOG = "rbu=debug"
rbu list --json
```

Timing spans close with a duration, which is useful when investigating slow discovery or signature checks.

---

RBU is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
