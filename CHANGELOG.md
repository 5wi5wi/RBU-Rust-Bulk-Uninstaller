## [Unreleased]

## [0.9.2] - 2027-01-02

### Security & Safety

- **Quarantine recovery (#39, #46):** Crash-safe quarantine journaling (`pending_move` + `BatchLock`), per-SID elevated quarantine separation (`%ProgramData%\RBU-Recovery-v1\<SID>\quarantine`) versus user quarantine (`%LOCALAPPDATA%\rbu\quarantine`), and verified cross-volume Recycle Bin transfers without silent permanent-delete fallback.
- **Registry restore (#46):** View-preserving 32/64-bit HKLM registry backup restoration with explicit `--machine --yes` / elevated confirmation and rollback on conflicting values; HKCU restore stays unelevated.
- **Destructive-action guardrails (#39, #46):** Require `--yes` confirmation for `rbu quarantine restore` and `rbu quarantine purge` (exit code `2` when missing); block elevated execution of HKCU-sourced uninstall commands; revalidate locking processes and exclude protected processes from forced termination; protect default and redirected Downloads/Pictures/Videos/Music roots; safe elevated browser links via validated URL clipboard fallback; non-blocking informational handling when `gh.exe` is missing/unauthenticated during in-app updates unless `RBU_REQUIRE_ATTESTATION=1`.

### Fixed

- **Explorer shortcut icons:** Refresh Windows Explorer shortcut icon cache on Inno Setup install/upgrade (`ChangesAssociations=yes`) and portable self-updates (`SHChangeNotify` in generated Windows PowerShell 5.1 helper).
- **Startup Manager:** Widen `Status` and `Scope` column minimums so localized pills no longer clip at `1280×800`.
- **Arabic BiDi/RTL:** Fixed ordering for status-bar shortcuts (`F5` / `Ctrl+F`), Startup footer counters, LTR size units, and failure-banner exit codes.

### Localization

- Visual-QA terminology and phrasing polish across all 10 non-English locales (`uk`, `zh-CN`, `tr`, `hi`, `es`, `ar`, `fr`, `pt`, `id`, `ru`), standardized `Run`/`RunOnce` as untranslated, and aligned `docs/I18N_GLOSSARY.md`.

### Documentation

- Refreshed Fluent UI Dark/Light screenshots and feature gallery, updated RBU vs BCU launch benchmark video, overhauled `README.md`, and added full README translations for all 10 additional GUI languages under `docs/readme/`.

## [0.9.1] - 2027-01-01

### Performance

- **GUI search & indexing (#36):** Cached live-search highlight spans, incremental note-edit indexing, single-term query fast paths, and language-switch search index recompute.
- **Core hot paths (#37):** Hoisted deduplication keys and indexed AppData leftover matching.

### UI & Fluent Polish

- **Fluent design (#38):** Adopted the Windows 11 Fluent design contract, unified modal chrome, and WCAG contrast tokens across Dark & Light themes; aligned Settings and Wizard Leftovers dividers, spacing, and typography with shared tokens.

### Localization & Bug Fixes

- **Ukrainian (#40):** Added complete Ukrainian (`uk` / Українська) GUI localization as the 11th language (thanks `@VoronUA1`).
- **Localization polish (#41):** Glossary-driven localization polish (`docs/I18N_GLOSSARY.md`) across 9 non-English locales; fixed Arabic BiDi per-line ALM and single-pass composition (eliminating double-reversed exit codes and Startup labels), the `WizardLeftoversText4` missing placeholder argument, and Indonesian inspector signer badge wrapping.

### Maintenance

- **Dependencies:** Bumped `zip` 9.9.0 -> 9.10.1 (#30), `tracing` 0.1.44 -> 0.1.45 with `tracing-attributes` 0.1.31 -> 0.1.32 (#32), `tracing-subscriber` 0.3.23 -> 0.3.24, and `thiserror` 2.0.21 -> 2.0.27 (#33); grouped Dependabot updates in `.github/dependabot.yml` (#33).

## [0.9.0] - 2026-12-31

### Added

- **Localization (#15, #18):** Zero-dependency GUI localization across 10 languages (English, 简体中文, Türkçe, हिन्दी, Español, العربية, Français, Português, Bahasa Indonesia, Русский) with live switching, system script font fallbacks, and Arabic BiDi display compensation.
- **Unified Quarantine batch undo:** Reversible leftover, startup, and registry quarantine store (`MoveFileExW`), restore/purge actions in the History modal, `rbu quarantine` CLI commands, and `/PURGEDATA` installer support.
- **Discovery & leftovers:** Recursive custom portable folder scanning, local Inno Setup uninstaller detection, Leftovers v2 curated registry roots, and a categorized responsive Settings modal.
- **Table & startup UX (thanks `@SecretLUL`):** Drag-and-drop reorderable table columns (PR #23) and the opt-in "Always launch as administrator" startup setting (PR #24 / Issue #20).
- **Verification & diagnostics:** Windows catalog signature detection, a performance probe, asynchronous CJK font loading, and a headless screen renderer for deterministic UI checks.

### Changed

- **GUI polish:** Added frame probes and updated the app icon to Foldline R v2 with a 16px optical cut.

### Fixed

- **Registry & path reliability:** HKCU single-view deduplication avoids duplicate scans while preserving IDs; the Signed badge is restored; Windows 8.3 short-path canonicalization and .NET SHA-256 hashing fix runner/template verification.
- **Tables & quarantine:** Hardened drag-and-drop column-order deserialization, drag cancellation, and resize lookup; widened Size, Install date, and Startup Name minimums to prevent truncation; canonicalized nested quarantine backup eviction paths.
- **Wizard, scans & persistence:** Hardened wizard reporting, scan warnings, silent-uninstall guards, worker startup failure handling, and atomic persistence; updater retry and reboot decisions stay distinct, and release-candidate/history checks are reused.

### Security

- **Windows safety, recovery & release hardening (thanks `@dimadr`, PR #22):** Comprehensive hardening across uninstall ownership checks, registry backup integrity, DPAPI elevation handoff, list virtualization, bounded live log (latest 1,024 messages; full exports retained), nested directory visit isolation, certificate revocation & signer details, and release provenance/installer verification. Hardened imports and packaging, and reconciled updater attestation, JSON status, Recycle Bin pins, and quarantine purge behavior.

## [0.8.0] - 2026-12-28

### Added

- **Authenticated registry backups & review guardrails:** SHA-256 authenticated `.reg` backup manifests with tamper/reparse refusal and explicit confirmation for legacy backups; personal-document and save-file leftovers are flagged `requires_review`, unselected by default, and exposed through CLI `REVIEW` and `REASON` columns.
- **Targeting & Explorer integration:** `rbu-gui.exe --target-path <path>` and drop-on-icon targeting; opt-in per-user HKCU Explorer context menu (**Uninstall with RBU**), cleaned up by `self-clean --all`.
- **Cached storage & faster search:** Persistent disk-usage cache (`storage-cache.json`) with `self-clean --cache-only` cleanup; ranked zero-allocation search with inline match highlighting, a `shown / total` counter, and a clear `×` button.
- **Adversarial regression coverage:** Hermetic `brick_prevention` test suite covering destructive-operation safety boundaries.

### Changed

- **Faster discovery and storage scans:** ~2× faster cold catalog scan (`IPackage8::InstalledPath` 4× AppX speedup, single-pass heuristics 4× speedup, parallel orphan service reads); batched 64 KiB `FileIdExtdDirectoryInfo` streaming storage enumeration with drive-aware SSD/HDD parallel measurement and a 1.5 s per-app background straggler budget.
- **GUI polish:** Flash-free dark/light startup; reduced right-side table pill noise; distinct `Tools` menu divider; free resizing across all table columns including `Name` and `Command`; solid 12 px non-overlapping scrollbar gutter across tables, Applications Inspector, and Startup Inspector.

### Fixed

- Corrupt sparse-file allocation inflation (e.g., Call of Duty: Black Ops III reporting 3.9 EB instead of ~114 GB), and Balanced/Linear treemap `Other` slice weighting.
- Transparent Settings modal/popup backgrounds.
- Automatic unelevated GUI relaunch after Inno Setup and portable updates.
- Preserved Windows desktop shortcut position on upgrade.

### Security

- Handle-pinned TOCTOU-resistant permanent deletion (clearing `FILE_ATTRIBUTE_READONLY` on the pinned handle and rejecting swapped junctions).
- Strict uninstall command validation (blocking shells and disk utilities while preserving legitimate `msiexec /i {GUID}` commands and embedded `&` paths).
- Admin-only `%ProgramFiles%` restriction for `MoveFileExW` reboot deletion.
- Pre/post-canonicalization path and registry tree hardening.

## [0.7.2] - 2026-12-28

### Added

- **Individual leftover review, name finder & startup backups (PR #5, thanks `@winters27`):** Expandable file/folder leftover tree with mixed selections (uncheck specific files/subfolders to keep), sticky selection toolbar/actions while scrolling, and TOCTOU snapshot rechecks before recycling. New **Tools → Find leftovers…** name-based search for apps already removed outside RBU, plus review-only cleanup for stale `RegisteredApplications` values, empty app/protocol registry keys, and empty Task Scheduler folders (with `.reg` backup required and abort-on-failure). Automatic startup recovery backups under `%LOCALAPPDATA%\rbu\startup-backups` before removing any Run/RunOnce, Startup folder, or Scheduled Task entry (removal aborts if backup fails; preserved by `self-clean --cache-only`, removed by `self-clean --all`), improved startup missing-target warnings, and unambiguous-owner **Uninstall app…** action from Startup Manager. Single-app elapsed uninstall timer, clearer "Clean up registry leftovers" wording, and wizard double-click / Enter-carryover guards. Safety hardening: handle-scoped Startup folder/registry deletion, `empty_key_removal_allowed` guard, pre-delete ownership rechecks, and fsynced backups.
- **Background private disk usage & shared space accounting (PR #6, thanks `@winters27`):** Dedicated bounded background storage worker measures private allocated disk usage (`Program / other`, `Likely cache`, `Likely app data`) separately from `Shared` space, deduplicating hard links and excluding nested app folders. Immediate provider estimates (`~`) smoothly upgrade to measured values (and `≥` for partial scans) without shifting rows under the pointer while hovering the table or treemap, with full breakdown in the Inspector and row hover tooltips.
- **Recent grouping, Windows dates, high-DPI icons & treemap artwork (PR #7, thanks `@winters27`):** New **New programs** (`GroupBy::Recent`) grouping option (today + previous 7 local calendar days, separating desktop installs from Store updates) while keeping flat A–Z (`None`) and Classic BCU row tinting OFF as first-run defaults. Improved Windows install-date parsing (numeric `InstallDate` DWORDs, separated year-first dates, zero-dependency native Win32 local-time conversion with historical DST via `SystemTimeToTzSpecificLocalTimeEx`), clearly marking fallback timestamps with `~` and omitting estimates from CSV exports. Cached application icons painted inside the **Disk Footprint** treemap (`160px` default height), high-DPI 80px icons and Store PNG logo loading with dark/light monochrome contrast backdrops, per-monitor DPI-aware window restoration (`GetDpiForMonitor`), scaled `Source` column for Windows features/updates, and collapsed-group-aware `Ctrl+A`.

### Changed

- **CLI `--remove-junk` safety:** `rbu uninstall --remove-junk` now preserves `AppData` folders by default; pass `--include-app-data` after reviewing `--dry-run` to opt into removing matching application data.

### Security / CI

- **CI / Tests:** Fixed 8.3 short `%TEMP%` path handling in `rbu-win32` verbatim icon junction tests.

## [0.7.1] - 2026-12-27

### Added

- **Windows CJK fallback fonts (PR #17, thanks `@jameingh`):** Load Windows system CJK fallback fonts (`msyh`, `NotoSansSC`, `simhei`, `simsun`, `YuGothR`, `malgun`, etc.) into Proportional, Monospace, and Semibold font chains with process-wide `OnceLock` caching so CJK app names and labels render cleanly instead of tofu boxes.

### Fixed

- **Service & driver folder protection (PR #4, thanks `@winters27`):** Protect registered Windows service and kernel driver folders under Program Files and custom portable roots during orphan discovery and unclaimed Program Files cleanup, with fail-closed service enumeration, hardened `ImagePath` parsing, and pre-deletion rechecks.
- **Discovery & deduplication (`#16`):** Filter advertised/non-installed MSI records (`State != INSTALLSTATE_DEFAULT`), rank visible HKCU/Burn entries ahead of hidden `SystemComponent=1` correlates while backfilling descriptive metadata like `InstallLocation`, and stop misclassifying GUID-keyed WiX Burn `Package Cache` entries as MSI.
- **Force Uninstall safety (`#8`, `#9`, `#13`):** Harden startup matching, full-inventory overlap checks, and `--dry-run` preflight parity.
- **Lossless `.reg` backups (`#11`):** Preserve unexpanded `REG_EXPAND_SZ` strings and exact raw `REG_*` value types when exporting registry backups.
- **`.rbul` presets & CLI exit codes (`#10`, `#14`):** Block ambiguous non-ID fallback matches with deterministic sorted `candidate_ids` (exit `1` in CLI, surfaced in GUI Presets modal) and return exit code `3` on partially resolved presets while preserving failure/partial/reboot precedence.
- **Inno Setup installer `PATH` safety (`#12`):** Track `OwnedPathEntry` per install hive (`HKCU`/`HKLM`) so pre-existing or legacy `PATH` entries are never altered or removed, preserve `REG_EXPAND_SZ`/`REG_SZ` types, refuse ambiguous duplicates, and clean up empty `Software\RBU` keys.

### Security / CI

- **Build / CI:** Fix Rust `1.101.0` Clippy `items_after_test_module` lints and Inno Setup version detection in the release workflow.

## [0.7.0] - 2026-12-24

### Added

- **Startup Manager redesign & cross-linking:** Rebuilt the Startup tab with a 2-column collapsible sidebar, 3px status rails, synced source/scope pills, warning banner, and bidirectional Applications `Boot` column ↔ Startup Manager jumps with automatic filter relaxation.
- **Windows Optional Features & Removable Updates providers:** Added two opt-in providers for 14-source discovery, with non-elevated discovery via WMI `Win32_OptionalFeature` and CBS/Uninstall registry; strict `SystemRoot`-anchored `dism.exe`/`wusa.exe` commands with `/NoRestart` and `3010` handling; and dedicated `WindowsComponent` Force/leftover guards.
- **Drive-letter filtering:** Added the Applications sidebar `DRIVES` filter (`C:\`, `D:\`, etc.) with size tooltips and the CLI `--drive` option.
- **Delete-on-reboot fallback:** Added Win32 `MoveFileExW` (`MOVEFILE_DELAY_UNTIL_REBOOT`) for locked leftovers with bottom-up post-order directory scheduling and reparse-point safety, exposed via CLI `--delete-on-reboot` and an elevated GUI option.
- **Read-only `.bcul` import:** Added a zero-dependency, XXE-safe XML parser that matches safe app identity fields while strictly ignoring embedded command/script fields.
- **Data-driven Installer Quirks table:** Added declarative handling for Chromium, Squirrel/Electron, Inno Setup, NSIS (case-sensitive `/S` + trailing unquoted `_?=`), MSI/WiX (`1605` verified-absent), WiX Burn, InstallShield, and launcher-managed games; surfaced in CLI `--dry-run` and GUI Inspector.
- **Zero-trace self-uninstallation:** Added `installer/rbu.iss` opt-in data wipe + `/PURGEDATA`, `rbu self-clean`, updater staging hygiene, admin-guarded PATH handling, and `commandline` privilege overrides.

### Changed

- **UI polish:** Shared table column resizing across Applications, Startup, and Hidden tabs (clamped drag guide, double-click reset), widened default `Source` column for `Windows feature`, aligned `Boot` pills (`On`/`Off`/`None`), active sidebar filter highlighting/dimming, and pinned dismissible active filter chips bar.
- **Release:** Bumped workspace, `Cargo.lock`, installer, and CLI/GUI version to 0.7.0.

### Performance

- **Lazy provider loading:** Lazy-loading Windows Optional Features/Removable Updates and deferring other non-critical startup work cut release cold catalog scans by ~8.4× (`~2.1s → ~250ms` default scan).

### Fixed

- **Consistent Abort & Terminate Hung cancellation:** Wired cancellation through Force-mode pre/post hooks, Force removal stages (preserving `.reg` backup integrity), and Win32 Job Object AppX removal.

### Security / CI

- Pinned all GitHub Actions to 40-char Node 24 SHAs, pinned Inno Setup to `6.7.1`, and added `actions/attest` release provenance attestations.
- Added structured issue forms + auto-labeler workflow, and a Rustyard listing badge to the README.

## [0.6.2] - 2026-12-23

### ⚡ Performance

- *(gui)* Precompute case-folded search fields, cache compiled `SearchQuery` and non-search candidate sets, replace `HashSet<String>` visible membership with `Vec<bool>` + O(1) id index, and cache folded name sort keys (**18.32x** geometric-mean search speedup across 60 scenarios; 5,000-app active typing frames **5.56x** faster at 1.68 ms)
- *(core)* Replace linear `InstallOwnerIndex` prefix scan with an ancestor-walk `HashMap` (**29.72x** faster at 5,000 apps) and index orphan discovery name/claimed-path matching (**13.05x** faster at 5,000 directories)

### 🐛 Bug Fixes

- *(core,gui)* Fix false-positive `bad` leftover classification on nested `Software\<vendor>\<app>` registry keys (e.g., publisher suffixes like `Inc`), separate `hard_blocked` system paths from risky candidates, and add an explicit `Unlock risky items` toggle with inline block reasons in the Bulk Uninstall Leftovers step

### 🧪 Testing

- *(core,gui)* Add 500/5,000-app Criterion search, frame, startup-owner, and mocked orphan discovery benchmarks alongside cache-invalidation and leftover-classification regression tests

### ⚙️ Miscellaneous Tasks

- *(release)* Bump workspace, Cargo.lock, and installer version to 0.6.2

## [0.6.1] - 2026-12-22

### 🚀 Features

- *(gui)* Add color-coded compact pills across Source, Certificate, and Quiet columns synced with sidebar Sources, Quick Filters, and Your Tags
- *(gui)* Add quick `Tag` submenu (`Safe`, `Bloatware`, `Caution`, `Clear tag`) to the Applications right-click menu and inline tag counts with contextual empty states
- *(gui)* Add 3-state vector Boot column icon (green when enabled, red when disabled) and Theme selector in Settings

### 🐛 Bug Fixes

- *(gui)* Fix single right-click on table rows opening the Inspector drawer and dismissing the context menu
- *(gui)* Fix delayed/half-themed frame when switching Dark and Light modes with atomic frame-start theme application
- *(gui)* Unify all remaining wizard, popover, and modal checkboxes onto RBU's Fluent checkbox and clean up `0 B` unknown-size headers in Bulk Uninstall
- *(gui)* Exclude `Orphaned` folders from the `Invalid uninstallers` quick filter and move the `Orphaned` pill into the `Source` column
- *(gui)* Bound the Preset modal missing-app list inside a scroll area so large `.rbul` imports never clip footer actions
- *(gui,core)* Reject unclosed quotes in pre/post-uninstall hook commands and prevent invalid hook drafts from persisting on Settings close
- *(gui,core)* Silence taskbar flash and completion chime when a queue is manually aborted, deduplicate `SILENT_FLAGS`, and remove unused `QueueAborted` event variant

### 🎨 Styling

- *(gui)* Overhaul Light theme contrast, surface hierarchy, treemap fills, semantic badges, and vibrant status rails

### ⚙️ Miscellaneous Tasks

- *(github)* Add structured Bug Report and Uninstaller Quirk issue templates
- *(release)* Bump workspace, Cargo.lock, and installer version to 0.6.1

## [0.6.0] - 2026-12-22

### 🚀 Features

- *(gui)* Add modern 4-zone Fluent BCU workstation: collapsible filter sidebar, grouped applications table, resizable Disk Footprint treemap with bidirectional hover sync, animated slide-over Inspector with pinned quick actions and split Uninstall CTA, and enriched status bar with live Quiet / Restore Point / Admin pills
- *(gui,core)* Add background non-blocking digital signature verification and bounded folder-size estimation
- *(gui)* Add collapsible grouping by Source, Publisher, Certificate, Install date, and Size, header right-click column chooser, Boot startup-presence column, 3px status rails, and opt-in Classic BCU row tinting
- *(gui)* Add persistent cross-search selection and Fluent Selected Apps popover with Show selected only, per-app deselect, and Clear all
- *(gui)* Add advanced search (Any / Name / Publisher / Path / Registry, Contains / Exact / Regex, Invert) plus local AppTag (Safe, Bloatware, Caution) notes and sidebar filters
- *(gui,core)* Add Force / manual uninstall with explicit confirmation, hard safety blocks for Protected, system, Store/AppX, game-launcher, MSI, and shared/system-root targets, and mandatory `.reg` backups
- *(gui)* Add Target Window crosshair picker and `.lnk` / folder drag-and-drop app matching without auto-uninstall
- *(gui,core,win32)* Add custom portable app folders, loud-first queue ordering, opt-in parallel non-MSI execution with serialized MSI, manual Retry and Terminate Hung controls, pre/post-uninstall hooks, Chromium-aware exit handling and post-exit verification, auto-rescan on close, and taskbar flash / completion chime
- *(core,cli,gui)* Add reusable `.rbul` v1 JSON presets in the GUI (Tools -> Save preset… / Load preset…) and CLI (`rbu uninstall --preset <path> [--dry-run] [--json]`)
- *(gui,win32)* Add default-browser web search dispatch with configurable engine override, three-step first-run onboarding, and Startup Manager animated inline toggle switches with balanced columns

### 🚜 Refactor

- *(gui)* Rework the desktop shell into the modern Fluent 4-zone BCU workstation and refresh the Dark and Light captures for v0.6.0

### 🐛 Bug Fixes

- *(gui)* Fix treemap/table hover synchronization, tooltip flicker, grouped-row allocations, and idle repaint overhead

### 📚 Documentation

- *(docs)* Update README feature reference for v0.6.0

### ⚙️ Miscellaneous Tasks

- *(release)* Bump workspace, Cargo.lock, and installer version to 0.6.0

## [0.5.7] - 2026-12-18

### 🐛 Bug Fixes

- *(gui)* Wrap long paths in export modal so CI runner temp paths never clip

### 🧪 Testing

- *(gui)* Include test_support editable-clip helpers for export modal tests
## [0.5.6] - 2026-12-18

### ⚡ Performance

- Optimize release size, core hot paths, and GUI idle/frame performance

### ⚙️ Miscellaneous Tasks

- *(release)* Prepare v0.5.6
## [0.5.5] - 2026-12-17

### 🚀 Features

- *(gui,win32)* Batch startup mutations, add native export picker with KnownFolder Desktop, and unify modal chrome

### 🐛 Bug Fixes

- *(core,win32,cli)* Fix appdata matching, reboot error handling, process leak, CLI portable update, and shared byte formatting
- *(gui,win32)* Prevent stuck worker states, eliminate startup double-load, validate monitors, and fix select-all/F5/history commits
- *(gui)* Stabilize Source filter popup ID and keep filter pills on row 1

### 🚜 Refactor

- *(core,win32,gui)* Unify GUI updater on WinHTTP and share DiscoveryEngine default builder

### ⚙️ Miscellaneous Tasks

- *(release)* Prepare v0.5.5
## [0.5.2] - 2026-12-15

### 🐛 Bug Fixes

- *(gui)* Make Startup Command column flex on resize and remove unused category_pill
- *(core,win32,cli)* Resolve UTF-8 path panic, HRESULT reboot fallback, regedit, startup scope, and CLI JSON errors
- *(gui)* Decode UTF-16 task XML, harden updater, preserve wizard state, and block export modal shortcuts
- *(gui)* Move history/dead-registry I/O off UI thread, make settings save atomic, and reconcile startup confirm

### ⚙️ Miscellaneous Tasks

- *(release)* Prepare v0.5.2
## [0.5.1] - 2026-12-13

### 🚀 Features

- *(gui)* Unify Startup Manager layout, icons, inspector, and shortcuts with Applications

### ⚙️ Miscellaneous Tasks

- Untrack local config and documentation files
- Restore deny.toml
## [0.5.0] - 2026-12-13

### 🚀 Features

- *(gui)* Persist all wizard options and harden settings flush (closes #2)
## [0.4.0] - 2026-12-11

### 🐛 Bug Fixes

- *(core,win32,cli)* Harden Win32 soundness, path safety, and CLI
- *(core,win32)* Sanitize dead-registry backup paths and request KEY_SET_VALUE on delete_tree

### ⚡ Performance

- *(core,gui,assets)* Cut hotpath allocations, frame scans, and icon size

### 🚜 Refactor

- *(gui)* Polish theme contrast, focus rings, UX, and split monoliths

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.4.0
## [0.3.3] - 2026-12-11

### 🚀 Features

- *(gui,win32,core)* Add table keyboard nav, triage actions, UAC updater handoff, and modal audit
- *(core,gui)* Add persistent uninstall history modal with reclaimed-space summary

### 📚 Documentation

- *(assets)* Replace legacy screenshot with Dark and Light v0.3.2 captures

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.3.3
## [0.3.2] - 2026-12-11

### 🚀 Features

- *(gui)* Redesign Fluent surface hierarchy, titlebar, table layout, and badges

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.3.2
## [0.3.1] - 2026-12-10

### 🚀 Features

- *(core,gui)* Add dead-registry removal, hidden apps tab, copy submenu, and saved window placement
- *(gui)* Redesign startup manager with column sorting, filters, and Fluent styling
- *(core,win32,gui)* Add SHA-256 verified in-app updater for installer and portable builds

### 📚 Documentation

- *(readme)* Embed comparison video and update screenshot and icon

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.3.1
## [0.3.0] - 2026-12-09

### 🚀 Features

- *(core,gui,win32)* Add disk footprint treemap, tools menu, new icon, and UI fixes

### 🐛 Bug Fixes

- *(gui)* Use sort_unstable_by_key in treemap to satisfy clippy

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.3.0
## [0.2.3] - 2026-12-09

### ⚡ Performance

- *(core,win32)* Parallelize registry/msi/orphan scans and cache signatures

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.2.3
## [0.2.2] - 2026-12-08

### 🚀 Features

- *(gui)* Preserve state across admin restart and add startup update checker

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.2.2
## [0.2.1] - 2026-12-08

### 🐛 Bug Fixes

- *(installer)* Enforce Inno Setup 6.3+ via ISPP VER guard in rbu.iss
- *(core,gui)* Handle unelevated quiet MSI failures and auto-rescan after uninstall

### 📚 Documentation

- *(readme)* Rewrite README with BCU Rust rewrite overview, logo, and screenshot

### ⚙️ Miscellaneous Tasks

- *(release)* Bump version to 0.2.1
## [0.2.0] - 2026-12-07

### 🐛 Bug Fixes

- *(installer)* Detect Inno Setup version via --version and bump to 0.2.0
- *(installer)* Enforce Inno Setup 6.3+ via ISPP VER guard in rbu.iss

### ⚡ Performance

- *(core,win32)* Add tracing/benches, parallelize heuristics & AppX, index safety paths
## [0.1.0] - 2026-12-07

### 🚀 Features

- Complete phase 1 discovery engine
- Complete phase 2 heuristics and uninstall queue
- Complete phase 3 leftover scanner and safety engine
- Complete phase 5 native egui desktop gui
- Complete phase 6 release hardening, resources, elevation, packaging, and CI
- *(installer)* Add x64 and ARM64 Inno Setup installers to release workflow

### 🐛 Bug Fixes

- Resolve live smoke-test issues across appx, msi, orphans, heuristics, and startup
- *(ci)* Resolve clippy 1.100 lint, workspace metadata, checkout v5, and untrack local agent files
- *(ci)* Replace remaining chunks_exact calls with as_chunks for rust 1.100 clippy
- *(tests)* Make junk integration tests independent of runner temp paths
- *(ci)* Pass --repo to gh release create
- *(installer)* Prefer real ISCC.exe over Chocolatey shim in version check

### 🚜 Refactor

- Rebrand project, crates, CLI, assets, and docs to RBU - Rust Bulk Uninstaller

### 🎨 Styling

- *(gui)* Add DESIGN.md token system, Windows fonts, and egui UI polish
- *(gui)* Integrating the top bar and a UI improvments
- *(gui)* Modernize rbu-gui with Fluent/Linear tokens, dividers, and ghost controls
- *(gui)* Modernize rbu-gui with Fluent/Linear tokens, dividers, and ghost controls

### ⚙️ Miscellaneous Tasks

- Initial bcu-rs setup, skills, and commands
- Exclude generated graph and tooling from github language stats
- Ignore graphify-out and opencode.json

[Unreleased]: https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/compare/v0.9.2...HEAD
[0.9.2]: https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/compare/v0.7.2...v0.8.0
