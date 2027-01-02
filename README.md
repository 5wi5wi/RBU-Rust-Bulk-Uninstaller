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
  <p>
    <strong>English</strong> ·
    <a href="docs/readme/README.uk.md">Українська</a> ·
    <a href="docs/readme/README.zh-CN.md">简体中文</a> ·
    <a href="docs/readme/README.tr.md">Türkçe</a> ·
    <a href="docs/readme/README.hi.md">हिन्दी</a> ·
    <a href="docs/readme/README.es.md">Español</a> ·
    <a href="docs/readme/README.ar.md">العربية</a> ·
    <a href="docs/readme/README.fr.md">Français</a> ·
    <a href="docs/readme/README.pt.md">Português</a> ·
    <a href="docs/readme/README.id.md">Bahasa Indonesia</a> ·
    <a href="docs/readme/README.ru.md">Русский</a>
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

<details>
<summary>More screens (Startup Manager, Leftovers, Settings)</summary>

| Startup Manager | Wizard Leftovers | Settings |
| --- | --- | --- |
| ![Startup Manager](assets/screenshot-startup-dark.png) | ![Wizard Leftovers](assets/screenshot-leftovers-dark.png) | ![Settings](assets/screenshot-settings-dark.png) |

</details>

### RBU vs BCU comparison

https://github.com/user-attachments/assets/4cd813bf-65c1-43d3-8863-69e44eeb4fea

## Highlights

- **11-Language GUI:** Zero-dependency live switching for English, Українська, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia, and Русский, with script font fallbacks and Arabic RTL support.
- **14-Source Parallel Discovery:** Registry (HKLM/HKCU 32- and 64-bit), MSI, Store/MSIX, WinGet, Scoop, Chocolatey, Steam, Epic, GOG, EA App, Ubisoft Connect, orphaned apps, and custom portable folders — plus opt-in Windows Features and Updates.
- **Modern Fluent UI:** Four-zone layout, Startup Manager, grouped virtualized table, disk-footprint treemap, slide-over Inspector, ranked search, and flash-free Dark/Light/System themes.
- **Smart Bulk & Force Uninstall:** Interactive-first ordering, opt-in parallel non-MSI runs, Chromium-aware exit checks, pre/post hooks, **Retry** / **Terminate Hung**, and **Force Uninstall** for broken uninstallers.
- **Safe Leftover & Quarantine Cleanup:** Confidence-scored file and registry cleanup with review guardrails, SHA-256 verified quarantine, Recycle Bin fallback, and authenticated `.reg` backups.
- **Fast Triage & Power Tools:** Signature checks, disk-usage cache, cross-search selection, tags, **Target Window** matching, `.rbul`/`.bcul` presets, Explorer context menu, history, and verified updates.

## Safety First

Read the [private reporting guidance](SECURITY.md) before sharing sensitive details. For ordinary fixes, see the [contribution guide](CONTRIBUTING.md).

- **Starts unelevated** by design—elevate only when removing all-users apps, HKLM keys, or creating restore points. Opt-in **Settings → General → Always launch as administrator** requests UAC when the GUI opens; cancelling continues unelevated.
- **Quarantine:** Restore with the same account and elevation level. Ordinary sessions use `%LOCALAPPDATA%\rbu\quarantine` for user data. Elevated sessions use `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`. Older user batches cannot be restored with elevation. Cross-volume cleanup requires a confirmed Recycle Bin transfer. Machine recovery data under `%ProgramData%\RBU-Recovery-v1\<SID>` is never removed by `/PURGEDATA` or `rbu self-clean --all`; purge a selected machine batch explicitly with `rbu quarantine purge BATCH_ID --machine --yes` in an elevated session.
- **Registry backups:** Restore HKCU without elevation. For HKLM, preview the batch as administrator and confirm with `rbu quarantine restore BATCH_ID --machine --yes`. Restore preserves the registry view and skips identical values. Conflicting values roll back the affected file.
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

<details>
<summary>Maintainer release &amp; signing checklist</summary>

**Maintainers.** Wait for the main branch CI run, including release tests, to pass on the exact candidate commit before creating a new version tag. Protect release tags from edits and deletion in repository rules. A failed release needs a fresh tag if its commit changes. To sign releases, configure `RBU_SIGNING_PFX` (base64 PFX) and `RBU_SIGNING_PASSWORD` as Actions secrets. Set the repository variable `RBU_REQUIRE_SIGNATURE=true` to block unsigned releases. Signing runs only for tags. The publisher checks the tag again and compares every draft asset digest before publication.

</details>

### Verify release provenance

Compare the download's SHA-256 with the entry for that exact filename in `SHA256SUMS.txt`. A match checks the local copy. To check the build's origin, verify the attestation against the expected repository, workflow and version tag. Substitute the version and filename you downloaded.

```powershell
$tag = 'v0.9.2'
$asset = 'rbu-0.9.2-x86_64-pc-windows-msvc.zip'
Get-FileHash -Algorithm SHA256 -LiteralPath $asset
gh attestation verify $asset -R 5wi5wi/RBU-Rust-Bulk-Uninstaller --signer-workflow 5wi5wi/RBU-Rust-Bulk-Uninstaller/.github/workflows/release.yml --source-ref "refs/tags/$tag"
```

If verification fails, stop before installation. The automatic updater only accepts this project's release channel. Authenticode checks on installed uninstallers are separate from release provenance.

### Uninstall & cleanup

- **Inno Setup install:** Uninstall RBU from Windows Settings, or run the uninstaller with `/VERYSILENT /PURGEDATA` for a silent uninstall that also removes saved settings, history, logs, quarantined files, and `.reg` backups. This applies only to the current user profile; machine recovery data under `%ProgramData%\RBU-Recovery-v1` is not removed—delete selected batches with `rbu quarantine purge BATCH_ID --machine --yes` from an elevated session.
- When another RBU installation is registered or owns an Explorer command or PATH marker, cleanup preserves shared user data. Only the updater reclaims abandoned update sessions.
- **Portable / Scoop:** `rbu self-clean --dry-run` previews removals. Run `rbu self-clean --cache-only --yes` to clear RBU's runtime caches (`sig-cache.v1`, `sig-cache.v2`, `storage-cache.json`) and atomic-write `.tmp` files (`storage-cache.json.tmp`, `gui-state.json.tmp`, `uninstall-history.json.tmp`), or `rbu self-clean --all --yes` to remove all saved RBU user data too. `rbu self-clean --all` removes only the current user's RBU data; machine recovery batches under `%ProgramData%\RBU-Recovery-v1` are not removed—purge selected batches explicitly with `rbu quarantine purge BATCH_ID --machine --yes` in an elevated session.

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
rbu quarantine purge <BATCH_ID> --machine --dry-run
rbu self-clean --dry-run
rbu export apps.json
rbu restore-point create --description "before cleanup"
rbu update --check
```

For portable updates, JSON reports `handed_off: true` when the helper starts. The CLI leaves `applied` false until installation can be confirmed. On a subsequent `rbu update --check --json`, `last_portable_result` shows the last recorded outcome for that installation, if available.

**Exit codes:** `0` success · `1` failure/aborted · `2` usage error · `3` partial success · `4` reboot required.

<details>
<summary>CLI technical contract (signature checks, Windows commands, script migration)</summary>

**Signature checks.** GUI background checks and `--verify-signatures` use offline Authenticode verification, including Windows catalogs. The JSON status `valid` excludes revocation checks; the legacy value `valid_offline` is read as `valid`. Add `--verify-revocation` to request Windows chain revocation checks, which may contact certificate authorities. Successful checks report `valid_with_revocation`. `unsigned` means no signature was found, while `unchecked` means no verdict was obtained. Rescan if an inspected executable changes before launch.

**Windows commands.** RBU runs native EXE uninstallers. Bare names resolve only to an EXE in System32 or PATH. WinGet and Chocolatey require their native executables. Scoop installations with only a CMD or PowerShell shim are skipped. BAT, CMD, PS1 and MSI files cannot be launched directly. MSI removals use msiexec.exe. For a trusted custom hook, explicitly name an interpreter EXE and review the command before approving it in the wizard.

**Script migration.** Preview with `--dry-run`, then replace it with `--yes` to authorize `uninstall`, `startup enable/disable/delete`, `dead-registry`, `program-files --remove`, `quarantine restore/purge`, or `self-clean`. Elevated HKLM restores use `rbu quarantine restore BATCH_ID --machine --yes`. Missing confirmation exits with code 2 without a prompt. Keep the same mode for both runs. The CLI defaults to `--quiet` and skips apps without a silent command. Use `--interactive` to run the vendor's normal uninstaller. Pipes and `--json` affect only output. Skips return code 3 even during preview. Review the `plan` and cleanup report before running. Windows components need elevation and reboot cleanup also needs administrator rights. Vendor-specific requirements and live locks can still change the outcome.

</details>

<details>
<summary>Reviewing leftovers &amp; restoring startup backups</summary>

Use the leftover finder to search by application name after the app is gone.
Clear a checkbox to keep a specific file. RBU skips folders it cannot fully
list. Use **Open folder** to inspect them in Explorer. On the command line,
`--remove-junk` keeps application data unless you add `--include-app-data`.
The confidence threshold and shared path checks still apply.

Personal-document and save-file leftovers are flagged for review, unselected by default, and skipped unless explicitly selected. The CLI `scan-junk` table marks them in the `REVIEW` column and explains why in `REASON`.

Before removing a startup entry, RBU saves a copy in a quarantine batch
under `%LOCALAPPDATA%\rbu\quarantine` (or `%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`
for machine-wide entries in an elevated session). Removal stops if the copy
fails. Keep these batches private—they can contain command arguments and task
definitions.

- Restore a startup backup from **History** in the GUI, or from the CLI by
  finding its batch ID with `rbu quarantine list` and running
  `rbu quarantine restore <BATCH_ID> --yes` (preview first with `--dry-run`).
- For machine-wide startup entries captured in an elevated session, run
  `rbu quarantine restore <BATCH_ID> --machine --yes` as administrator
  (preview first with `--dry-run`).
- Restoring recreates Run/RunOnce values in their original registry view,
  scheduled tasks, or Startup folder files/shortcuts without overwriting
  existing entries.

</details>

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

<details>
<summary>Frame measurements</summary>

Run the two 5,000-entry probes independently in the Windows test profile. Each records the median of 12 headless egui frames after warm-up. Measure the peak working set of each test executable separately. Results include layout and shape preparation, excluding GPU presentation.

```powershell
cargo test --workspace --locked frame_probe_selected_5000 -- --ignored --nocapture --test-threads=1
cargo test --workspace --locked frame_probe_log_5000 -- --ignored --nocapture --test-threads=1
```

The live log displays the latest 1,024 messages. Copy log exports the entire run.

</details>

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
