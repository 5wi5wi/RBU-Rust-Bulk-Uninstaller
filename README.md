<div align="center">
  <img src="assets/rbu-icon.svg" alt="RBU icon" width="112">
  <h1>RBU — Rust Bulk Uninstaller</h1>
  <p><strong>Bulk-uninstall Windows software, clean up leftovers, and keep your PC clean.</strong></p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/badge/Download-Latest_Release-2ea44f?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Download latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/blob/main/CHANGELOG.md"><img src="https://img.shields.io/badge/Docs-Changelog-0969da?style=for-the-badge&amp;logo=gitbook&amp;logoColor=white" alt="Changelog"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=bug_report.yml"><img src="https://img.shields.io/badge/Report-a_Bug-d73a4a?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Report a bug"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/issues/new?template=feature_request.yml"><img src="https://img.shields.io/badge/Request-a_Feature-a371f7?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Request a feature"></a>
  </p>
  <p>A fast, native Rust rewrite of Bulk Crap Uninstaller for Windows 10 and 11 (x64 &amp; Arm64).</p>
  <p>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest"><img src="https://img.shields.io/github/v/release/5wi5wi/RBU-Rust-Bulk-Uninstaller?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Latest%20Release" alt="Latest release"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases"><img src="https://img.shields.io/github/downloads/5wi5wi/RBU-Rust-Bulk-Uninstaller/total?style=for-the-badge&amp;logo=github&amp;logoColor=white&amp;label=Downloads" alt="Total downloads"></a>
    <a href="https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/5wi5wi/RBU-Rust-Bulk-Uninstaller/ci.yml?branch=main&amp;style=for-the-badge&amp;logo=githubactions&amp;logoColor=white&amp;label=CI" alt="CI build status"></a>
    <a href="#installation"><img src="https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20ARM64-0078D4?style=for-the-badge&amp;logo=windows11&amp;logoColor=white" alt="Platform: Windows x64 and ARM64"></a>
    <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-3da639?style=for-the-badge&amp;logo=opensourceinitiative&amp;logoColor=white" alt="License: MIT or Apache-2.0"></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Built_with-Rust-000000?style=for-the-badge&amp;logo=rust&amp;logoColor=white" alt="Built with Rust"></a>
    <a href="https://rustyard.store/apps/rbu/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" height="28"></a>
  </p>
  <!-- Pending listings: uncomment each line once the package is live.
    <img src="https://img.shields.io/badge/Scoop-RBU-2f81f7?style=for-the-badge" alt="Scoop">
    <img src="https://img.shields.io/badge/WinGet-RBU-0078D4?style=for-the-badge" alt="WinGet">
  -->
</div>

---

RBU is an independent, clean-room Rust rewrite of [Bulk Crap Uninstaller (BCU)](https://github.com/Klocman/Bulk-Crap-Uninstaller). It ships as self-contained native binaries (no .NET runtime, no WebView2, no background service, no telemetry) with both a Fluent-styled `egui` desktop app and a scriptable CLI sharing one engine.

> [!NOTE]
> RBU is inspired by BCU but is not affiliated with or endorsed by Klocman or the BCU project.

## Screenshots

| Dark | Light |
| --- | --- |
| ![RBU Dark Theme](assets/screenshot-dark.png) | ![RBU Light Theme](assets/screenshot-light.png) |

### RBU vs BCU comparison

https://github.com/user-attachments/assets/6d4133b4-62cc-4216-a092-bf14dd74c99d

## Highlights

- **14-Source Parallel Discovery:** Scans Registry (HKLM/HKCU 32- and 64-bit), MSI, Microsoft Store/MSIX, Winget, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, orphaned apps and recursive custom portable folders with local Inno Setup uninstaller detection, plus opt-in Windows Optional Features and removable Windows Updates.
- **Modern 4-Zone Fluent UI:** Redesigned Startup Manager with a 2-column collapsible sidebar, status rails, synced source/scope pills, warning banner, and bidirectional **Boot** ↔ Startup Manager jumps. Applications adds `DRIVES` filtering, freely resizable, drag-and-drop reorderable columns (including `Name` and `Command`), pinned active-filter chips, ranked search with inline highlights and a `shown / total` counter, a grouped virtualized table (flat A–Z by default, with optional `New programs`, `Source`, `Publisher`, `Certificate`, `Install date`, and `Size` grouping), resizable **Disk Footprint** treemap with app icons and hover sync, slide-over **Inspector**, flash-free Dark/Light/System themes, and opt-in Classic BCU row tinting.
- **10-Language GUI:** Zero-dependency localization with live switching for English, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia, and Русский, with system script font fallbacks and Arabic RTL support.
- **Smart Bulk & Force Uninstall:** Runs interactive installers before quiet ones, supports opt-in parallel non-MSI execution (with serialized MSI), Chromium-aware exit verification, manual **Retry** / **Terminate Hung**, pre/post hooks, and **Force Uninstall** for broken uninstallers. Consistent **Abort** / **Terminate Hung** cancellation reaches Force hooks, removal stages, and AppX removal; Installer Quirks surface in CLI `--dry-run` and the Inspector.
- **Safe Leftover & Registry Cleanup:** Confidence-scored cleanup (`VeryGood` to `Bad`) for leftover folders, AppData/ProgramData, shortcuts, registry keys, scheduled tasks, dead uninstall entries, and unclaimed Program Files folders, with dedicated `WindowsComponent` guards, Leftovers v2 curated registry roots, reversible quarantine batches for leftover, startup, and registry removals (restore or purge in History or via `rbu quarantine`), SHA-256 authenticated `.reg` backup manifests (tamper/reparse refusal and explicit legacy-backup confirmation), personal-document/save-file review guardrails, and an opt-in elevated delete-on-reboot fallback for locked leftovers.
- **Fast Triage & Power Tools:** Background signature verification and persistent disk-usage caching, persistent cross-search selection + **Selected Apps** popover, field/regex ranked search, local tags (`Safe`, `Bloatware`, `Caution`), **Target Window** crosshair + `.lnk`/folder drag-and-drop matching, optional per-user Explorer **Uninstall with RBU** context menu, reusable `.rbul` presets and read-only `.bcul` list import (GUI & CLI), Startup Manager with inline toggles, default-browser web search, uninstall history, and SHA-256 verified in-app updates.

## Safety First

Read the [private reporting guidance](SECURITY.md) before sharing sensitive details. For ordinary fixes, see the [contribution guide](CONTRIBUTING.md).

- **Starts unelevated** by design—elevate only when removing all-users apps, HKLM keys, or creating restore points. Opt-in **Settings → General → Always launch as administrator** requests UAC when the GUI opens; cancelling continues unelevated.
- **Backups, Quarantine & Recycle Bin:** Leftover cleanup moves same-volume files and folders into RBU's SHA-256 verified quarantine under `%LOCALAPPDATA%\rbu\quarantine` by default, while cross-volume leftover items fall back to the Windows Recycle Bin (restorable via Windows Explorer). Registry keys are exported to `.reg` backups with SHA-256 authenticated manifests before deletion; tampered, reparse-point, or unverified legacy backups require explicit confirmation. Program Files cleanup sends non-empty folders to the Recycle Bin by default.
- **Hard guardrails:** System-path denylist, shared-leftover protection, generic-name guards, and strict Force Uninstall blocks for Protected, system, Store/AppX, game-launcher, MSI, and system-root entries.
- **Memory safety:** `rbu-core`, `rbu-cli`, and `rbu-gui` enforce `#![forbid(unsafe_code)]`; all Win32/WinRT FFI is isolated in `rbu-win32`.

## Installation

Download the latest release from [GitHub Releases](https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest):

| Platform | Installer | Portable ZIP |
| --- | --- | --- |
| Windows x64 | `rbu-<version>-x86_64-setup.exe` | `rbu-<version>-x86_64-pc-windows-msvc.zip` |
| Windows Arm64 | `rbu-<version>-aarch64-setup.exe` | `rbu-<version>-aarch64-pc-windows-msvc.zip` |

- **Installer:** Supports per-user (no admin) or all-users installs, optional shortcuts, and adding `rbu` to `PATH`.
- **Portable:** Extract and run `rbu-gui.exe` or `rbu.exe`.
- **Updates:** Automatic installation checks SHA-256 and attempts GitHub build attestation for the exact release workflow and tag with the GitHub CLI in the standard Program Files directory. Without `RBU_REQUIRE_ATTESTATION=1`, a missing or unauthenticated CLI skips attestation with a warning. Failed attestation verification, or a missing or unauthenticated CLI when `RBU_REQUIRE_ATTESTATION=1`, refuses the update.

> [!WARNING]
> Authenticode signing is optional. Windows SmartScreen may warn about unsigned builds. A checksum detects file changes. Verify provenance with the attestation below.

**Maintainers.** Wait for the main branch CI run, including release tests, to pass on the exact candidate commit before creating a new version tag. Protect release tags from edits and deletion in repository rules. A failed release needs a fresh tag if its commit changes. To sign releases, configure `RBU_SIGNING_PFX` (base64 PFX) and `RBU_SIGNING_PASSWORD` as Actions secrets. Set the repository variable `RBU_REQUIRE_SIGNATURE=true` to block unsigned releases. Signing runs only for tags. The publisher checks the tag again and compares every draft asset digest before publication.

### Verify release provenance

Compare the download's SHA-256 with the entry for that exact filename in `SHA256SUMS.txt`. A match checks the local copy. To check the build's origin, verify the attestation against the expected repository, workflow and version tag. Substitute the version and filename you downloaded.

```powershell
$tag = 'v0.9.0'
$asset = 'rbu-0.9.0-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

If verification fails, stop before installation. The automatic updater only accepts this project's release channel. Authenticode checks on installed uninstallers are separate from release provenance.

### Uninstall & cleanup

- **Inno Setup install:** Uninstall RBU from Windows Settings, or run the uninstaller with `/VERYSILENT /PURGEDATA` for a silent uninstall that also removes saved settings, history, logs, quarantined files, and `.reg` backups.
- When another RBU installation is registered or owns an Explorer command or PATH marker, cleanup preserves shared user data. Only the updater reclaims abandoned update sessions.
- **Portable / Scoop:** `rbu self-clean --dry-run` previews removals. Run `rbu self-clean --cache-only --yes` to clear RBU caches and temp files, including `storage-cache.json`, or `rbu self-clean --all --yes` to remove all saved RBU user data too.

## Quick Start

### GUI

Run `rbu-gui.exe`. Use the sidebar to search, filter, group, or tag apps, select everything you want to remove across searches, and click **Uninstall** (or **Uninstall Quietly** / **Force Uninstall**).

Open a file, folder, or shortcut directly with `rbu-gui.exe --target-path <path>`, or drop it onto `rbu-gui.exe`. Enable the per-user Explorer **Uninstall with RBU** menu in **Settings → Explorer integration**.

| Shortcut | Action |
| --- | --- |
| `Ctrl+F` | Focus search |
| `F5` | Rescan apps |
| `Ctrl+A` | Select all visible apps |
| `Up` / `Down` / `Space` | Navigate rows / toggle checkbox (or capture armed **Target Window**) |
| `Delete` | Open uninstall wizard for selection |
| `Esc` | Cancel **Target Window** or close active modal |

### CLI

**Signature checks.** GUI background checks and `--verify-signatures` use offline Authenticode verification, including Windows catalogs. The JSON status `valid` excludes revocation checks; the legacy value `valid_offline` is read as `valid`. Add `--verify-revocation` to request Windows chain revocation checks, which may contact certificate authorities. Successful checks report `valid_with_revocation`. `unsigned` means no signature was found, while `unchecked` means no verdict was obtained. Rescan if an inspected executable changes before launch.

**Windows commands.** RBU runs native EXE uninstallers. Bare names resolve only to an EXE in System32 or PATH. WinGet and Chocolatey require their native executables. Scoop installations with only a CMD or PowerShell shim are skipped. BAT, CMD, PS1 and MSI files cannot be launched directly. MSI removals use msiexec.exe. For a trusted custom hook, explicitly name an interpreter EXE and review the command before approving it in the wizard.

**Script migration.** Preview with `--dry-run`, then replace it with `--yes` to authorize `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge`, or `self-clean`. Missing confirmation exits with code 2 without a prompt (`0` = success, `1` = fatal error or all targets failed, `2` = usage/confirmation error, `3` = partial success or skipped targets, `4` = reboot required/scheduled). Keep the same mode for both runs. The CLI defaults to `--quiet` and skips apps without a silent command. Use `--interactive` to run the vendor's normal uninstaller. Pipes and `--json` affect only output. Skips return code 3 even during preview. Review the `plan` and cleanup report before running. Windows components need elevation and reboot cleanup also needs administrator rights. Vendor-specific requirements and live locks can still change the outcome.

Plain `.bcul` lists accept at most 4,096 entries. Oversized imports fail as a whole. Supply an exact installed ID when a name is ambiguous. The GUI excludes protected apps from preset selections.

Run `rbu --help` or `rbu <command> --help` for full options.

```powershell
# List and filter installed apps
rbu list --source winget --filter git

# Filter by drive; optionally include lazy-loaded Windows components and updates
rbu list --drive D:\ --json
rbu list --include-features --include-updates

# Preview an uninstall without making changes
rbu uninstall "winget:Git.Git" --dry-run

# Quiet uninstall with restore point and leftover cleanup
rbu uninstall "winget:Git.Git" --yes --quiet --restore-point --remove-junk good
# Review the dry run before including settings and personal files.
rbu uninstall "winget:Git.Git" --dry-run --remove-junk good --include-app-data

# Register locked leftovers for deletion at next reboot (elevated, requires --remove-junk)
rbu uninstall "winget:Git.Git" --yes --quiet --remove-junk good --delete-on-reboot

# Run a reusable .rbul preset (preview first)
rbu uninstall --preset .\cleanup.rbul --dry-run --json

# Import a read-only .bcul list; --dry-run shows detected Installer Quirks
rbu uninstall --preset .\other-pc.bcul --dry-run

# Maintenance utilities
rbu scan-junk "winget:Git.Git"
rbu dead-registry --dry-run
rbu program-files --remove --dry-run
rbu startup list
rbu quarantine list
rbu quarantine restore <BATCH_ID> --dry-run
rbu self-clean --dry-run
rbu export apps.json
rbu restore-point create --description "before cleanup"
rbu update --check
```

For portable updates, JSON reports `handed_off: true` when the helper starts. The CLI leaves `applied` false until installation can be confirmed. On a subsequent `rbu update --check --json`, `last_portable_result` shows the last recorded outcome for that installation, if available.

**Exit codes:** `0` success · `1` failure/aborted · `2` usage error · `3` partial success · `4` reboot required.

### Quarantine CLI migration

Existing scripts must now pass `--yes` for `rbu quarantine restore` and `rbu quarantine purge`, including with `--json`. Without confirmation these commands exit with code 2 before opening the store. Listing and previews do not require confirmation. Replace `BATCH_ID` with the ID from the list and review the preview before replacing `--dry-run` with `--yes`.

```powershell
rbu quarantine list
rbu quarantine restore BATCH_ID --dry-run --json
rbu quarantine purge BATCH_ID --dry-run
```

The preview field `actions` counts individual payloads. Restore skips completed backups. Purge permanently deletes retained registry and startup copies, including those already restored, and removes the batch metadata. Use the Windows Recycle Bin to recover items moved there from another volume. Those items are excluded from both action counts.

### Reviewing leftovers and restoring startup entries

Use the leftover finder to search by application name after the app is gone.
Clear a checkbox to keep a specific file. RBU skips folders it cannot fully
list. Use **Open folder** to inspect them in Explorer. On the command line,
`--remove-junk` keeps application data unless you add `--include-app-data`.
The confidence threshold and shared path checks still apply.

Personal-document and save-file leftovers are flagged for review, unselected by default, and skipped unless explicitly selected. The CLI `scan-junk` table marks them in the `REVIEW` column and explains why in `REASON`.

Before removing a startup entry, RBU saves a copy under
`%LOCALAPPDATA%\rbu\startup-backups`. Removal stops if the copy fails.
Keep these files private. They can contain command arguments. Each backup
has an `entry.txt` with the original location and enabled state.

- For Run or RunOnce, inspect `entry.reg` and use the import command in
  its comment to restore the original registry view.
- For a scheduled task, import `task.xml` in the original Task Scheduler
  folder. You may need to recreate the folder or supply account credentials.
- For a Startup file, copy `item.bin` back to the exact path in `entry.txt`,
  including the disabled suffix if present.

## Building from Source

Requires Windows 10/11, Rust 1.92+ (MSVC), Visual Studio 2022 C++ Build Tools + Windows SDK, and PowerShell. Installer builds download a portable copy of Inno Setup 6.7.1 and verify the pinned SHA-256 before extraction.

```powershell
git clone https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller.git
cd RBU-Rust-Bulk-Uninstaller

cargo build --locked --release --target x86_64-pc-windows-msvc
cargo test --workspace --locked
```

Use the same target for compilation and packaging. For ARM64 replace `x86_64` with `aarch64` in both the target triple and the source directory. To build release packages into `dist\`:

```powershell
.\scripts\package.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
.\scripts\build-installer.ps1 -Target x86_64-pc-windows-msvc -SourceDir .\target\x86_64-pc-windows-msvc\release
```

### Frame measurements

Run the two 5,000-entry probes independently in the Windows test profile. Each records the median of 12 headless egui frames after warm-up. Measure the peak working set of each test executable separately. Results include layout and shape preparation, excluding GPU presentation.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

The live log displays the latest 1,024 messages. Copy log exports the entire run.

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
