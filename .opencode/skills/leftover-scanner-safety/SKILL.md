---
name: leftover-scanner-safety
description: Safety invariants, protected path denylists, confidence scoring, and backup requirements for leftover file and registry cleanup.
---

# Leftover Scanner Safety Protocol

A bug in a leftover cleaner can brick a Windows installation. Every candidate file, folder, or registry key MUST pass through this pipeline before being presented to the user or deleted.

## 1. Hard-Coded Protected Denylist (Never Match, Never Delete)
Normalize all paths (resolve symlinks/junctions, canonicalize case, strip `\\?\` prefix) and reject any candidate that equals or is an ancestor of:
- Drive roots (`C:\`, `D:\`, etc.)
- `%SystemRoot%` (`C:\Windows`), `System32`, `SysWOW64`, `WinSxS`, `Boot`, `Recovery`
- `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%ProgramData%`, `%CommonProgramFiles%` (exact root folders)
- `%SystemDrive%\Users`, `%USERPROFILE%`, `%APPDATA%`, `%LOCALAPPDATA%`, `Desktop`, `Documents`, `Downloads`, `Pictures`, `Videos`, `Music`
- Critical registry roots: `HKLM\SYSTEM`, `HKLM\SAM`, `HKLM\SECURITY`, `HKLM\SOFTWARE\Microsoft\Windows`, `HKLM\SOFTWARE\Microsoft\Windows NT`, `HKLM\SOFTWARE\Classes` (unless tied to a verified app-specific ProgID).
- Active runtimes: Do not flag shared `.NET`, `Visual C++ Redistributable`, or `WebView2` directories.

## 2. Shared Resource & Generic Name Guards
- **Cross-Reference Active Apps:** Before scoring a candidate, check all *still-installed* `AppEntry` records. If any remaining app references the same install location, publisher folder, or registry key, immediately discard the candidate.
- **Generic Token Ban:** Never match folders or registry keys solely because they match generic words (`Setup`, `Install`, `Uninstall`, `Updater`, `Update`, `Common`, `Shared`, `Bin`, `Data`, `Temp`, `Cache`, `Logs`, `Microsoft`, `Windows`, `Adobe`, `Google`, `App`). Publisher-level folders may only be deleted if they are completely empty after removing the specific app subfolder.

## 3. Confidence Scoring Rubric
Every surviving `JunkItem` must be assigned a `ConfidenceLevel` and a list of `ConfidenceReason` explanations:
- **VeryGood:** Exact `install_location` of the uninstalled app (verified non-shared), or its exact `Uninstall` registry key.
- **Good:** Subfolder in `%APPDATA%`/`%LOCALAPPDATA%`/`%PROGRAMDATA%` matching `<Publisher>\<AppName>`, or a broken Start Menu shortcut whose target path is inside the removed `install_location`.
- **Questionable:** Registry key or folder matching only `AppName` with fuzzy similarity, or a folder containing user-created data files (`.docx`, `.sqlite`, `.json`, saves).
- **Bad:** Broad publisher match, non-empty parent directory, or any item containing `.dll`/`.sys` files outside the app's own install directory.

Default UI selection: Pre-check **only** `VeryGood` and `Good`. Never auto-delete `Questionable` or `Bad` in automated/CLI mode unless explicitly forced by the user.

## 4. Backup & Reversible Deletion
- **Registry:** Before deleting any registry key, serialize the key and its subkeys to a valid UTF-16 `.reg` file in `%LOCALAPPDATA%\bcu-rs\backups\<timestamp>\`.
- **Filesystem:** Default to moving deleted files to the Windows Recycle Bin (`IFileOperation` with `FOF_ALLOWUNDO | FOF_NOCONFIRMATION`). Only permanently delete when the user explicitly selects "Permanent Delete" or Recycle Bin fails on long paths.
- **Symlinks / Junctions:** Never recursively follow directory junctions or symlinks during scanning or deletion—delete the reparse point itself if owned, never its target.