---
name: win32-rust-safety
description: Safe patterns for Windows API FFI in Rust using the official `windows` crate, RAII handles, UTF-16 encoding, and WOW64 registry access.
---

# Win32 Rust Safety Guidelines

## 1. Isolate `unsafe` in `bcu-win32`
- `bcu-core`, `bcu-cli`, and `bcu-gui` should contain zero `unsafe` blocks.
- Every `unsafe` Win32 call in `bcu-win32` must be wrapped in a safe Rust function returning `Result<T, Win32Error>` with a `// SAFETY:` comment explaining the upheld invariants.

## 2. RAII Handle Management
- Never leave raw `HANDLE`, `HKEY`, `HICON`, or `SC_HANDLE` values unmanaged.
- Wrap raw handles in newtype structs implementing `Drop` (or use `windows::Win32::Foundation::Owned<T>` where supported).
- Always check for both `NULL` and `INVALID_HANDLE_VALUE` (`-1isize`) depending on the specific Win32 API contract.

## 3. UTF-16 Strings
- Use `windows::core::HSTRING` or null-terminated `Vec<u16>` (`OsStr::encode_wide().chain(once(0)).collect()`) when passing `PCWSTR`.
- Never hold a `PCWSTR` pointer past the lifetime of its backing `Vec<u16>`.
- When reading `REG_SZ` or `REG_EXPAND_SZ`, strip trailing null characters (`trim_end_matches('\0')`) and expand environment variables via `ExpandEnvironmentStringsW` for `REG_EXPAND_SZ`.

## 4. Registry 32-bit vs 64-bit Views
- On 64-bit Windows, reading `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall` without explicit flags only reads one view.
- Always explicitly pass `KEY_READ | KEY_WOW64_64KEY` and `KEY_READ | KEY_WOW64_32KEY` in separate passes, tagging each discovered `AppEntry` with its originating view.
- Handle `ERROR_ACCESS_DENIED` gracefully by logging and skipping rather than aborting enumeration.

## 5. Process Tracking via Job Objects
- Many uninstallers (especially Inno Setup and NSIS) copy themselves to `%TEMP%`, spawn a child process, and exit immediately.
- Create a Job Object (`CreateJobObjectW`), assign the spawned uninstaller process to it (`AssignProcessToJobObject`), and wait until the job's active process count drops to 0 (via `JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO` on an I/O Completion Port) or until the user-configured timeout expires.