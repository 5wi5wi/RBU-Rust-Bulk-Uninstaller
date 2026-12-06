---
name: windows-installer-heuristics
description: Rules for identifying Windows installer frameworks, parsing malformed uninstall strings, and synthesizing silent uninstall switches.
---

# Windows Installer Heuristics & Command Parsing

## 1. Parsing Malformed `UninstallString` Values
Windows registry `UninstallString` values frequently violate standard quoting rules (e.g., `C:\Program Files\Foo App\unins000.exe /SILENT` with unquoted spaces).
- **Algorithm:**
  1. If the string starts with `"`, extract up to the matching closing `"` as the executable and the remainder as arguments.
  2. Otherwise, check if the full string is an existing file path.
  3. Otherwise, split progressively on whitespace from right to left (or match `.exe` / `.bat` / `.cmd` / `.msi` boundaries) until the prefix resolves to an existing file on disk.
  4. Never naively split on spaces without checking the filesystem first.

## 2. Installer Identification & Silent Switch Synthesis
If `QuietUninstallString` exists and is valid, prefer it. Otherwise, classify the installer and append switches:

| Installer Type | Detection Heuristics | Silent Uninstall Command / Switches |
| :--- | :--- | :--- |
| **MSI** | `msiexec` in string, or `WindowsInstaller == 1`, or GUID `{XXXXXXXX-...}` | `msiexec.exe /x {GUID} /qn /norestart` (convert `/I` to `/x`) |
| **Inno Setup** | `unins000.exe` (or `uninsNNN.exe`), or registry key ends in `_is1`, or PE string `"Inno Setup"` | `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` |
| **NSIS** | `Uninstall.exe` / `uninst.exe` with PE section/header marker `"NullsoftInst"` | `/S` (case-sensitive; must be uppercase `/S`; if specifying `_?=<dir>`, it must be the last argument without quotes) |
| **InstallShield** | `InstallShield` in path/publisher, or `setup.exe` with `ISSetup` | `/s /v"/qn /norestart"` (note: some legacy InstallShield requires `.iss` response file; mark quiet support as `Uncertain`) |
| **Squirrel / Velopack** | `Update.exe --uninstall` in `%LOCALAPPDATA%` | `Update.exe --uninstall -s` |
| **WiX Burn** | PE metadata contains `WixBundle` or `Burn` | `/uninstall /quiet /norestart` |
| **AppX / MSIX** | Discovered via `PackageManager` | WinRT `PackageManager::RemovePackageAsync(package_full_name)` |
| **Winget** | Discovered via Winget database/CLI | `winget uninstall --id <id> --silent --accept-source-agreements` |
| **Scoop** | Discovered in `scoop/apps/` | `scoop uninstall <app_name>` |
| **Chocolatey** | Discovered in `ProgramData\chocolatey\lib\` | `choco uninstall <pkg> -y --no-progress` |
| **Steam** | Discovered via `appmanifest_<appid>.acf` | `steam://uninstall/<appid>` (interactive; mark quiet support as `Unsupported`) |

## 3. Concurrency Rules
- **MSI mutex:** Windows Installer only allows one MSI transaction at a time (`ERROR_INSTALL_ALREADY_RUNNING = 1618`). The uninstall queue MUST serialize all MSI uninstalls and retry on exit code `1618` with backoff.
- **Exit codes:** Treat `0`, `3010` (`ERROR_SUCCESS_REBOOT_REQUIRED`), and `1641` (`ERROR_SUCCESS_REBOOT_INITIATED`) as success, flagging a reboot-needed indicator in the UI.