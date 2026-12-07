# Bulk Crap Uninstaller (Rust)

`bcu-rs` is a memory-safe, single-binary Rust rewrite of Bulk Crap Uninstaller for Windows 10 and 11 (x64 and ARM64). It discovers installed software across registry, MSI, MSIX/AppX, package managers, and game launchers; runs bulk uninstalls; finds leftover files and registry keys; and manages startup entries. Both a native egui desktop app and a scriptable CLI are included.

[![CI](https://github.com/5wi5wi/FBCU/actions/workflows/ci.yml/badge.svg)](https://github.com/5wi5wi/FBCU/actions/workflows/ci.yml)

## Features

- Discovery from registry uninstall keys (HKLM/HKCU, 64-bit and 32-bit views), MSI, MSIX/AppX, Winget, Scoop, Chocolatey, Steam, and orphaned program folders.
- Installer heuristics with quiet-uninstall argument synthesis.
- Bulk uninstall queue with sequential MSI handling, optional parallel non-MSI runs, job-object process tracking, per-app timeouts, and structured progress events.
- Leftover scanner with confidence levels (`very-good`, `good`, `questionable`, `bad`) for files, registry keys, shortcuts, services, and scheduled tasks.
- Startup manager for Run/RunOnce keys, Startup folder items, and scheduled tasks.
- Native desktop UI with virtualized table, filters, bulk wizard, leftover review, and startup tab.
- Headless CLI with JSON output, dry-run support, and stable exit codes.

## Safety guarantees

Destructive operations pass through mandatory guards:

- Hardcoded denylist blocks Windows system directories and critical registry hives.
- Shared-leftover protection cross-checks candidates against every remaining installed app, so shared runtimes and publisher folders are never flagged.
- Generic-name guard refuses matches such as `Updater`, `Setup`, `Common`, `Bin`, `App`, and `Microsoft`.
- Registry changes can be exported to timestamped `.reg` backups before deletion.
- Files are moved to the Recycle Bin by default, not permanently deleted.
- `--dry-run` reports actions without changing the system.
- `--restore-point` creates a Windows System Restore point before a bulk run (requires elevation).
- The GUI runs with `asInvoker`; use **Restart as admin** for machine-wide changes. CLI users should start an elevated terminal for machine-wide startup or restore-point operations.

## CLI

```text
bcu-cli list [--source <registry|msi|appx|winget|scoop|chocolatey|steam|orphaned>]
             [--filter <query>] [--all|--include-system] [--json]

bcu-cli uninstall <app-id-or-list-file>... [--quiet]
             [--remove-junk <bad|questionable|good|very-good>]
             [--restore-point] [--dry-run] [--json]

bcu-cli scan-junk <app-id> [--min-confidence <bad|questionable|good|very-good>] [--json]

bcu-cli startup list [--json]
bcu-cli startup <disable|enable|delete> <entry-id>... [--dry-run] [--json]

bcu-cli export <path.json|path.csv>
```

Examples:

```powershell
bcu-cli list
bcu-cli list --source msi --filter visual --json
bcu-cli uninstall <app-id> --quiet --remove-junk good --restore-point --dry-run
bcu-cli scan-junk <app-id> --min-confidence questionable
bcu-cli startup list --json
bcu-cli startup disable <entry-id> --dry-run
bcu-cli export apps.csv
```

## Build

Requirements:

- Rust 1.92 or newer with the `x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc` target.
- Visual Studio Build Tools with the MSVC toolchain and a Windows SDK (`rc.exe` is used to embed the icon, version metadata, and manifest).

```powershell
cargo build --release
```

Release builds use fat LTO, one codegen unit, symbol stripping, and the static C runtime. The resulting executables have no VC++ redistributable dependency.

Build a portable zip:

```powershell
pwsh scripts/package.ps1 -Target x86_64-pc-windows-msvc
```

The archive contains `bcu-gui.exe`, `bcu-cli.exe`, this README, both license files, and `SHA256SUMS.txt`. Verify with:

```powershell
Get-FileHash .\bcu-gui.exe -Algorithm SHA256
Get-FileHash .\bcu-cli.exe -Algorithm SHA256
```

## Portable use

Extract the zip anywhere and run `bcu-gui.exe` or `bcu-cli.exe`. No installer, service, or external runtime is required. GUI settings live in `%APPDATA%\bcu-rs\gui-state.json`; registry backups default to `%LOCALAPPDATA%\bcu-rs\backups`.

The binaries are currently unsigned. Windows SmartScreen may show a warning on first launch.

## License

Licensed under either of:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
