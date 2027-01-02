//! Process launcher backed by a Windows Job Object.

use std::collections::BTreeMap;
use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use rbu_core::command::CommandSpec;
use rbu_core::runner::{ProcessLauncher, ProcessOutcome, RunnerError, RunningProcess};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, POINT};
use windows::Win32::System::Environment::{FreeEnvironmentStringsW, GetEnvironmentStringsW};
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, OpenProcess,
    QueryFullProcessImageNameW, ResumeThread, TerminateProcess, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetWindowTextW, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
};

use crate::error::Win32Error;
use crate::job::Win32Job;

/// Creates uninstaller processes in a kill-on-close job object.
#[derive(Debug, Clone, Copy, Default)]
pub struct Win32ProcessLauncher;

impl ProcessLauncher for Win32ProcessLauncher {
    fn launch_uninstaller(
        &self,
        command: &CommandSpec,
        origin: Option<rbu_core::RegistryHive>,
    ) -> Result<Box<dyn RunningProcess>, RunnerError> {
        use rbu_core::ports::ElevationService;
        // Check the actual process token even after an automatic UAC restart.
        if origin == Some(rbu_core::RegistryHive::Hkcu)
            && crate::Win32Elevation::new().is_elevated()
        {
            return Err(RunnerError::launch(
                rbu_core::runner::HKCU_ELEVATED_REFUSAL.to_owned(),
            ));
        }
        self.launch(command)
    }

    fn launch(&self, command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
        launch(command).map_err(|error| RunnerError::launch(error.to_string()))
    }
}

fn launch(command: &CommandSpec) -> Result<Box<dyn RunningProcess>, Win32Error> {
    let program = resolve_program(&command.program)?;
    let _image = crate::signature::pin_observed(&program)?;
    let program_wide = wide(&program.to_string_lossy());
    let mut command_line = wide(&command.command_line());
    let current_directory = command
        .working_directory
        .as_deref()
        .filter(|path| path.is_dir())
        .map(|path| wide(&path.to_string_lossy()));
    let current_directory_ptr = current_directory
        .as_ref()
        .map_or(PCWSTR::null(), |path| PCWSTR(path.as_ptr()));
    // An explicit environment replaces the child's whole block, so merge the
    // inherited variables with this command's overrides. Empty overrides keep
    // the legacy behavior (NULL => child inherits our environment).
    let environment_block = (!command.env.is_empty())
        .then(|| build_environment_block(&command.env, inherited_environment()));
    let environment_ptr = environment_block
        .as_ref()
        .map(|block| block.as_ptr().cast::<c_void>());

    // Create the job before spawning so a job failure cannot leak a child.
    let job = Win32Job::create()?;

    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process_info = PROCESS_INFORMATION::default();

    // SAFETY: both UTF-16 buffers are null-terminated and outlive the call. The
    // startup and process-information pointers are valid for the duration of
    // the call and the returned handles are owned below. When present,
    // `environment_ptr` points into `environment_block`, which stays alive
    // until this call returns; the block is a double-NUL-terminated UTF-16
    // buffer built with CREATE_UNICODE_ENVIRONMENT set. The parent environment
    // is only read, never modified.
    unsafe {
        CreateProcessW(
            PCWSTR(program_wide.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
            environment_ptr,
            current_directory_ptr,
            &startup,
            &mut process_info,
        )?;
    }

    let process = OwnedHandle(process_info.hProcess);
    let thread = OwnedHandle(process_info.hThread);
    // Declared after the owned handles so it drops first on error paths,
    // terminating the still-suspended child while `process` is still open.
    let mut guard = SuspendedProcessGuard::new(process.0, |handle| {
        // SAFETY: the handle is live and owned by the caller for the whole
        // guard lifetime; terminating it only ends the suspended child this
        // call created. The guard never closes the handle itself.
        unsafe {
            let _ = TerminateProcess(handle, 1);
        }
    });
    job.assign(process.0)?;

    // SAFETY: the thread handle was returned by CreateProcessW and remains
    // valid until the owned handle is closed.
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        return Err(Win32Error::last());
    }

    guard.disarm();
    Ok(Box::new(Win32RunningProcess {
        process,
        job,
        pid: process_info.dwProcessId,
    }))
}

/// Terminates a still-suspended child on drop unless [`Self::disarm`]ed.
///
/// The guard does not own or close the process handle: the caller's
/// `OwnedHandle` remains the sole owner. The termination callback is
/// injectable so tests can assert drop/disarm behaviour with a fake instead
/// of a real process; production passes a closure calling `TerminateProcess`.
struct SuspendedProcessGuard<F>
where
    F: FnOnce(HANDLE),
{
    process: HANDLE,
    terminate: Option<F>,
}

impl<F> SuspendedProcessGuard<F>
where
    F: FnOnce(HANDLE),
{
    fn new(process: HANDLE, terminate: F) -> Self {
        Self {
            process,
            terminate: Some(terminate),
        }
    }

    fn disarm(&mut self) {
        self.terminate.take();
    }
}

impl<F> Drop for SuspendedProcessGuard<F>
where
    F: FnOnce(HANDLE),
{
    fn drop(&mut self) {
        if let Some(terminate) = self.terminate.take() {
            terminate(self.process);
        }
    }
}

struct Win32RunningProcess {
    process: OwnedHandle,
    job: Win32Job,
    pid: u32,
}

// SAFETY: both handles are process-wide kernel objects; ownership moves to the
// queue thread, which is the only thread that waits on or terminates them.
unsafe impl Send for Win32RunningProcess {}

impl RunningProcess for Win32RunningProcess {
    fn id(&self) -> u32 {
        self.pid
    }

    fn wait(&mut self, timeout: Duration) -> Result<ProcessOutcome, RunnerError> {
        if !self
            .job
            .wait_until_empty(timeout)
            .map_err(|error| RunnerError::wait(error.to_string()))?
        {
            return Ok(ProcessOutcome::TimedOut);
        }

        let mut code = 0u32;
        // SAFETY: the process handle is owned by this value and remains valid.
        unsafe { GetExitCodeProcess(self.process.0, &mut code) }
            .map_err(|error| RunnerError::wait(error.to_string()))?;
        Ok(ProcessOutcome::Exited(code as i32))
    }

    fn terminate(&mut self) -> Result<(), RunnerError> {
        self.job
            .terminate(1)
            .map_err(|error| RunnerError::terminate(error.to_string()))
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is uniquely owned by this value and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn resolve_program(program: &Path) -> Result<PathBuf, Win32Error> {
    if program
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case("msiexec"))
    {
        return system32_executable("msiexec.exe");
    }
    let resolved = rbu_core::command::resolve_native_program(program, &crate::Win32FileSystem)
        .map_err(Win32Error::Message)?;
    if resolved.components().count() == 1 || !resolved.is_file() {
        return Err(Win32Error::Message(format!(
            "cannot resolve executable '{}'",
            program.display()
        )));
    }
    Ok(resolved)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Build a `CreateProcessW` environment block from inherited variables plus
/// per-command overrides (case-insensitive on Windows) as UTF-16 `KEY=VALUE`
/// entries, sorted by key and terminated by a double NUL.
///
/// Hidden per-drive entries (`=C:=C:\...`) supplied by
/// [`inherited_environment`] are preserved. Non-Unicode values, malformed keys
/// and any key/value containing NUL are skipped so the block stays well-formed.
/// The parent environment is never modified.
fn build_environment_block(
    overrides: &BTreeMap<String, String>,
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<u16> {
    // Windows compares variable names case-insensitively. Folding to uppercase
    // also gives the Unicode-order sort key required by CreateProcessW; the
    // value keeps the original key spelling so the child sees familiar names.
    let mut merged: BTreeMap<Vec<u16>, (String, String)> = BTreeMap::new();
    for (key, value) in inherited {
        let (Some(key), Some(value)) = (key.to_str(), value.to_str()) else {
            continue;
        };
        if !valid_inherited_key(key) || value.contains('\0') {
            continue;
        }
        merged.insert(env_key_fold(key), (key.to_owned(), value.to_owned()));
    }
    for (key, value) in overrides {
        if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
            continue;
        }
        merged.insert(env_key_fold(key), (key.clone(), value.clone()));
    }

    let mut block = Vec::new();
    for (original_key, value) in merged.into_values() {
        block.extend(original_key.encode_utf16());
        block.push(b'=' as u16);
        block.extend(value.encode_utf16());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

fn env_key_fold(key: &str) -> Vec<u16> {
    key.to_uppercase().encode_utf16().collect()
}

fn valid_inherited_key(key: &str) -> bool {
    if key.is_empty() || key.contains('\0') {
        return false;
    }
    match key.strip_prefix('=') {
        // Windows' hidden per-drive variables look like `=C:`.
        Some(rest) => !rest.is_empty() && !rest.contains('='),
        None => !key.contains('='),
    }
}

/// Raw process environment straight from Win32 so hidden `=C:=...` entries are
/// not lost by `std::env::vars_os` (which skips names beginning with `=`).
fn inherited_environment() -> Vec<(OsString, OsString)> {
    // SAFETY: GetEnvironmentStringsW takes no arguments and returns either a
    // null pointer or a process-owned, double-NUL-terminated UTF-16 block.
    let block = unsafe { GetEnvironmentStringsW() };
    if block.0.is_null() {
        return Vec::new();
    }
    let block = EnvironmentBlock(block.0);
    let mut length = 0usize;
    loop {
        // SAFETY: Windows guarantees the block ends in two NUL units; scanning
        // stops at that pair and never steps beyond it.
        let unit = unsafe { *block.0.add(length) };
        if unit == 0 {
            // SAFETY: the first NUL of the terminating pair is at `length`,
            // so the second is the next allocated unit in the same block.
            if unsafe { *block.0.add(length + 1) } == 0 {
                break;
            }
        }
        length += 1;
    }
    // SAFETY: `length` counts initialized UTF-16 units before the double NUL
    // in the live environment block owned by `block`.
    let units = unsafe { std::slice::from_raw_parts(block.0, length) };
    parse_environment_units(units)
}

struct EnvironmentBlock(*mut u16);

impl Drop for EnvironmentBlock {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the non-null original pointer returned by
        // GetEnvironmentStringsW and is freed exactly once here.
        let _ = unsafe { FreeEnvironmentStringsW(PCWSTR(self.0)) };
    }
}

fn parse_environment_units(units: &[u16]) -> Vec<(OsString, OsString)> {
    let mut entries = Vec::new();
    let mut start = 0usize;
    while start < units.len() {
        let end = units[start..]
            .iter()
            .position(|&unit| unit == 0)
            .map_or(units.len(), |offset| start + offset);
        if end == start {
            break;
        }
        let entry = &units[start..end];
        let separator = if entry[0] == b'=' as u16 {
            // Hidden per-drive entry: `=C:=C:\Windows`.
            entry[1..]
                .iter()
                .position(|&unit| unit == b'=' as u16)
                .map(|offset| offset + 1)
        } else {
            entry.iter().position(|&unit| unit == b'=' as u16)
        };
        if let Some(separator) = separator {
            entries.push((
                OsString::from_wide(&entry[..separator]),
                OsString::from_wide(&entry[separator + 1..]),
            ));
        }
        start = end + 1;
    }
    entries
}

/// Resolve the Windows System32 directory through `GetSystemDirectoryW` rather
/// than trusting the mutable `SystemRoot` environment variable.
pub(crate) fn system32_dir() -> Result<PathBuf, Win32Error> {
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 260];
    loop {
        // SAFETY: `buffer` is writable for `buffer.len()` UTF-16 code units.
        let written = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        if written == 0 {
            return Err(Win32Error::Message(
                "GetSystemDirectoryW failed to resolve System32".into(),
            ));
        }
        if written < buffer.len() {
            return Ok(PathBuf::from(OsString::from_wide(&buffer[..written])));
        }
        buffer.resize(written + 1, 0);
    }
}

/// Resolve a bare executable name under Windows `System32`.
pub fn system32_executable(name: &str) -> Result<PathBuf, Win32Error> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(Win32Error::Message(format!(
            "invalid System32 executable name '{name}'"
        )));
    }

    let dir = system32_dir()?;
    let candidate = dir.join(name);
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(Win32Error::Message(format!(
            "{} was not found under {}",
            name,
            dir.display()
        )))
    }
}

/// Start Disk Cleanup detached; does not wait for it to exit.
pub fn launch_disk_cleanup() -> Result<PathBuf, Win32Error> {
    let exe = system32_executable("cleanmgr.exe")?;
    std::process::Command::new(&exe).spawn()?;
    Ok(exe)
}

/// `DETACHED_PROCESS`: no inherited console; `CREATE_NO_WINDOW`: no console at
/// all; `CREATE_NEW_PROCESS_GROUP`: Ctrl+C in the parent never reaches it.
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Start `program` so it outlives this process, and return its id.
///
/// The updater replaces the running binaries, so it must survive RBU exiting and
/// must never inherit RBU's console.
pub fn spawn_detached(program: &Path, arguments: &[&std::ffi::OsStr]) -> Result<u32, Win32Error> {
    use std::os::windows::process::CommandExt;

    let mut command = std::process::Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    Ok(command.spawn()?.id())
}

/// A visible top-level-ish window resolved from a screen point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowTarget {
    pub pid: u32,
    pub exe_path: PathBuf,
    pub title: String,
}

/// Failure resolving the window under a screen point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowTargetError {
    NoWindow,
    OwnProcess,
    AccessDenied,
    QueryPathFailed(u32),
    Win32(u32),
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: `ProcessHandle` owns a live process handle returned by
        // `OpenProcess`; dropping it closes the handle exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Worker-thread only. Resolves the top-level window under the current cursor.
///
/// Uses `GetCursorPos -> WindowFromPoint -> GetAncestor(GA_ROOT) ->
/// GetWindowThreadProcessId -> QueryFullProcessImageNameW`.
pub fn window_target_under_cursor() -> Result<WindowTarget, WindowTargetError> {
    let mut point = POINT::default();
    // SAFETY: `point` is a valid writable POINT for the duration of the call.
    unsafe { GetCursorPos(&mut point) }.map_err(win32_last_error)?;
    window_target_at((point.x, point.y))
}

/// Resolve the window at explicit physical screen coordinates (physical pixels).
pub fn window_target_at(point: (i32, i32)) -> Result<WindowTarget, WindowTargetError> {
    let hwnd = top_level_window(window_from_physical_point(point));
    if hwnd.0.is_null() {
        return Err(WindowTargetError::NoWindow);
    }
    let mut pid = 0u32;
    // SAFETY: `hwnd` is a non-null top-level handle derived from
    // `WindowFromPoint` (possibly invalid by the time we use it; Windows
    // validates the handle and we check the returned thread/PID), and `pid`
    // points to a writable u32 for the call.
    let thread_id = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let pid = window_pid(thread_id, pid, current_process_id())?;

    let handle = open_process_query_limited(pid)?;
    let exe_path = query_process_image_path(handle.0)?;
    let title = window_text(hwnd);
    Ok(WindowTarget {
        pid,
        exe_path,
        title,
    })
}

fn window_pid(thread_id: u32, pid: u32, current_pid: u32) -> Result<u32, WindowTargetError> {
    if thread_id == 0 || pid == 0 {
        return Err(WindowTargetError::NoWindow);
    }
    if pid == current_pid {
        return Err(WindowTargetError::OwnProcess);
    }
    Ok(pid)
}

fn window_from_physical_point(point: (i32, i32)) -> HWND {
    let (x, y) = point;
    // SAFETY: `WindowFromPoint` reads the POINT value and returns an HWND (or
    // null) without retaining pointers.
    unsafe { WindowFromPoint(POINT { x, y }) }
}

/// Resolve a child window hit by `WindowFromPoint` to its top-level root so the
/// title and process come from the app window, not an inner control.
fn top_level_window(hwnd: HWND) -> HWND {
    if hwnd.0.is_null() {
        return hwnd;
    }
    // SAFETY: `hwnd` is a window handle returned by `WindowFromPoint`;
    // `GetAncestor` only reads it and returns null when the root is unavailable.
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.0.is_null() {
        hwnd
    } else {
        root
    }
}

fn current_process_id() -> u32 {
    // SAFETY: `GetCurrentProcessId` has no preconditions.
    unsafe { GetCurrentProcessId() }
}

fn open_process_query_limited(pid: u32) -> Result<ProcessHandle, WindowTargetError> {
    // SAFETY: requesting limited query access for another process is valid for
    // any PID; on failure Windows returns an error and no handle is leaked.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .map_err(|error| map_open_process_error(error.code().0))?;
    Ok(ProcessHandle(handle))
}

pub(crate) fn query_process_image_path(handle: HANDLE) -> Result<PathBuf, WindowTargetError> {
    let mut buffer = vec![0u16; 32_768];
    let mut len = buffer.len() as u32;
    // SAFETY: `handle` is a valid process handle owned by `ProcessHandle`;
    // `buffer` is writable for `len` UTF-16 code units and `len` points to a
    // writable u32 initialized with that capacity.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
    }
    .map_err(|error| {
        WindowTargetError::QueryPathFailed(normalize_win32_code(error.code().0) as u32)
    })?;
    known_image_path(&buffer, len)
}

fn known_image_path(buffer: &[u16], len: u32) -> Result<PathBuf, WindowTargetError> {
    let len = len as usize;
    if len == 0 || len > buffer.len() {
        return Err(WindowTargetError::QueryPathFailed(0));
    }
    let text = utf16_to_string_lossy(buffer, len);
    if text.is_empty() {
        return Err(WindowTargetError::QueryPathFailed(0));
    }
    Ok(PathBuf::from(text))
}

fn window_text(hwnd: HWND) -> String {
    let mut buffer = vec![0u16; 512];
    // SAFETY: `hwnd` is an HWND value; `buffer` is writable for its length and
    // the call writes at most `buffer.len()` UTF-16 code units including NUL.
    let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    if copied <= 0 {
        return String::new();
    }
    utf16_to_string_lossy(&buffer, copied as usize)
}

fn utf16_to_string_lossy(buffer: &[u16], len: usize) -> String {
    let bounded = len.min(buffer.len());
    let slice = &buffer[..bounded];
    let end = slice.iter().position(|ch| *ch == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

fn map_open_process_error(code: i32) -> WindowTargetError {
    let code = normalize_win32_code(code);
    if code == ERROR_ACCESS_DENIED.0 as i32 {
        WindowTargetError::AccessDenied
    } else {
        WindowTargetError::Win32(code as u32)
    }
}

fn win32_last_error(error: windows::core::Error) -> WindowTargetError {
    let code = normalize_win32_code(error.code().0);
    if code == 0 {
        WindowTargetError::NoWindow
    } else {
        WindowTargetError::Win32(code as u32)
    }
}

fn normalize_win32_code(raw: i32) -> i32 {
    let unsigned = raw as u32;
    if (unsigned & 0xFFFF_0000) == 0x8007_0000 {
        (unsigned & 0xFFFF) as i32
    } else {
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::command::CommandArgument;

    #[test]
    fn maps_access_denied_to_access_denied_error() {
        assert_eq!(
            map_open_process_error(0x8007_0005_u32 as i32),
            WindowTargetError::AccessDenied
        );
        assert_eq!(map_open_process_error(5), WindowTargetError::AccessDenied);
    }

    #[test]
    fn maps_other_open_errors_to_win32_code() {
        assert_eq!(
            map_open_process_error(0x8007_0002_u32 as i32),
            WindowTargetError::Win32(2)
        );
        assert_eq!(map_open_process_error(87), WindowTargetError::Win32(87));
    }

    #[test]
    fn normalizes_facility_win32_hresult_codes() {
        assert_eq!(normalize_win32_code(0x8007_0005_u32 as i32), 5);
        assert_eq!(normalize_win32_code(2), 2);
    }

    #[test]
    fn window_pid_rejects_missing_windows_and_own_process() {
        assert_eq!(window_pid(0, 42, 7), Err(WindowTargetError::NoWindow));
        assert_eq!(window_pid(3, 0, 7), Err(WindowTargetError::NoWindow));
        assert_eq!(window_pid(3, 7, 7), Err(WindowTargetError::OwnProcess));
        assert_eq!(window_pid(3, 42, 7), Ok(42));
    }

    #[test]
    fn image_path_rejects_empty_or_out_of_range_results() {
        let buffer = [b'C' as u16, b':' as u16, b'\\' as u16];
        assert_eq!(
            known_image_path(&buffer, 0),
            Err(WindowTargetError::QueryPathFailed(0))
        );
        assert_eq!(
            known_image_path(&buffer, 4),
            Err(WindowTargetError::QueryPathFailed(0))
        );
        assert_eq!(known_image_path(&buffer, 3), Ok(PathBuf::from(r"C:\")));
        assert_eq!(
            known_image_path(&[], 0),
            Err(WindowTargetError::QueryPathFailed(0))
        );
    }

    #[test]
    fn target_lookup_has_no_hooks_or_polling_loop() {
        let source = include_str!("process.rs");
        let start = source
            .find("pub fn window_target_under_cursor")
            .expect("target lookup entry point");
        let end = source
            .find("fn current_process_id")
            .expect("target lookup boundary");
        let lookup = &source[start..end];
        for forbidden in ["loop", "sleep", "SetWindowsHookEx", "WH_MOUSE_LL"] {
            assert!(
                !lookup.contains(forbidden),
                "target lookup must stay single-shot; found {forbidden}"
            );
        }
        let manifest = include_str!("../../../assets/rbu.exe.manifest");
        assert!(
            manifest.contains("permonitorv2"),
            "the GUI must declare per-monitor DPI awareness for physical-pixel lookup"
        );
    }

    #[test]
    fn truncates_utf16_at_nul_and_len() {
        let buf = [b'H' as u16, b'i' as u16, 0, b'!' as u16];
        assert_eq!(utf16_to_string_lossy(&buf, 8), "Hi");
        assert_eq!(utf16_to_string_lossy(&buf, 2), "Hi");
        assert_eq!(utf16_to_string_lossy(&buf, 1), "H");
        assert_eq!(utf16_to_string_lossy(&buf, 0), "");
    }

    #[test]
    fn window_target_types_are_debug_clone_eq() {
        let target = WindowTarget {
            pid: 42,
            exe_path: std::path::PathBuf::from(r"C:\Windows\System32\notepad.exe"),
            title: "Untitled".to_owned(),
        };
        let cloned = target.clone();
        assert_eq!(target, cloned);
        assert!(format!("{target:?}").contains("notepad.exe"));
        assert_eq!(WindowTargetError::NoWindow, WindowTargetError::NoWindow);
        assert_eq!(
            WindowTargetError::QueryPathFailed(5),
            WindowTargetError::QueryPathFailed(5)
        );
    }

    #[test]
    fn null_window_has_no_top_level_root() {
        assert!(top_level_window(HWND::default()).0.is_null());
    }

    #[test]
    fn resolves_bare_executable_from_system32() {
        let resolved = resolve_program(Path::new("cmd.exe")).expect("cmd.exe should resolve");
        assert!(resolved.is_file());
    }

    #[test]
    fn resolves_bare_name_as_exe() {
        // Synthesized WinGet/Scoop/Chocolatey commands carry no extension.
        let resolved = resolve_program(Path::new("cmd")).expect("should resolve cmd.exe");
        assert!(resolved.is_file());
        assert!(
            resolved
                .file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("cmd.exe"),
            "resolved {}",
            resolved.display()
        );
    }

    #[test]
    fn rejects_script_shims_even_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("scoop.cmd");
        std::fs::write(&shim, b"").unwrap();
        assert!(resolve_program(&shim).is_err());
        assert!(resolve_program(&dir.path().join("scoop")).is_err());
    }

    #[test]
    fn system32_executable_stays_under_system32() {
        let resolved = system32_executable("cmd.exe").expect("cmd.exe should resolve");
        let root = system32_dir().expect("System32 should resolve");
        assert!(resolved.starts_with(&root));
        assert!(resolved.is_file());
    }

    #[test]
    fn msiexec_resolution_ignores_a_supplied_directory_or_path() {
        let resolved =
            resolve_program(Path::new(r"C:\Temp\msiexec.exe")).expect("msiexec should resolve");
        assert!(resolved.starts_with(system32_dir().unwrap()));
        assert_eq!(
            resolved
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap()
                .to_ascii_lowercase(),
            "msiexec.exe"
        );
    }

    #[test]
    fn system32_executable_rejects_path_components() {
        for name in [
            "",
            "..\\cmd.exe",
            "sub/cmd.exe",
            "sub\\cmd.exe",
            "../cmd.exe",
        ] {
            assert!(
                system32_executable(name).is_err(),
                "{name} should be rejected"
            );
        }
    }

    #[test]
    fn suspended_guard_terminates_on_drop_without_disarm() {
        use std::cell::Cell;
        use std::rc::Rc;

        let terminated = Rc::new(Cell::new(0usize));
        let seen = Rc::clone(&terminated);
        let fake = HANDLE(0x1234usize as *mut std::ffi::c_void);
        {
            let _guard = SuspendedProcessGuard::new(fake, move |handle| {
                seen.set(handle.0 as usize);
            });
        }
        assert_eq!(terminated.get(), 0x1234, "guard should terminate on drop");
    }

    #[test]
    fn suspended_guard_does_not_terminate_after_disarm() {
        use std::cell::Cell;
        use std::rc::Rc;

        let terminated = Rc::new(Cell::new(false));
        let seen = Rc::clone(&terminated);
        let fake = HANDLE(0x5678usize as *mut std::ffi::c_void);
        {
            let mut guard = SuspendedProcessGuard::new(fake, move |_handle| {
                seen.set(true);
            });
            guard.disarm();
        }
        assert!(
            !terminated.get(),
            "disarmed guard must not terminate on drop"
        );
    }

    #[test]
    #[ignore = "requires an elevated Windows test session"]
    fn f06_elevated_launcher_refuses_real_hkcu_registration() {
        use rbu_core::ports::{ElevationService, RegistryReader, RegistryWriter};
        use rbu_core::{RegistryHive, RegistryKey, RegistryView};
        let launcher = Win32ProcessLauncher;
        assert!(crate::Win32Elevation::new().is_elevated());
        let temp = tempfile::tempdir().unwrap();
        let key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            format!(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RBU-Test-{}",
                temp.path().file_name().unwrap().to_string_lossy()
            ),
        );
        let registry = crate::Win32Registry::new();
        assert!(!registry.key_exists(&key).unwrap());
        let program = system32_executable("whoami.exe").unwrap();
        let raw = format!("\"{}\"", program.display());
        let bytes: Vec<_> = raw
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        crate::registry::write_raw_value(
            key.hive,
            key.view,
            &key.path,
            "UninstallString",
            windows::Win32::System::Registry::REG_SZ,
            &bytes,
        )
        .unwrap();
        let value = registry.string_value(&key, "UninstallString");
        crate::Win32RegistryWriter::new().delete_tree(&key).unwrap();
        let parsed = rbu_core::command::validate_uninstall_command(
            &value.unwrap(),
            &rbu_core::RealFileSystem,
        )
        .unwrap();
        let command = CommandSpec::from_parsed(&parsed);
        for _ in 0..2 {
            let error = launcher
                .launch_uninstaller(&command, Some(key.hive))
                .err()
                .expect("HKCU command must not launch");
            assert!(error.to_string().contains("HKCU"));
        }
    }

    #[test]
    fn runs_process_and_reports_exit_code() {
        let launcher = Win32ProcessLauncher;
        let command = CommandSpec {
            program: PathBuf::from("cmd.exe"),
            arguments: vec![
                CommandArgument::Quoted("/C".to_string()),
                CommandArgument::Quoted("exit 7".to_string()),
            ],
            working_directory: None,
            env: Default::default(),
        };

        let mut process = launcher
            .launch_uninstaller(&command, Some(rbu_core::RegistryHive::Hklm))
            .expect("process should launch");
        let outcome = process
            .wait(Duration::from_secs(10))
            .expect("process should be waitable");
        assert_eq!(outcome, ProcessOutcome::Exited(7));
    }

    #[test]
    fn environment_block_merges_and_overrides_case_insensitively() {
        let inherited = [
            (OsString::from("PATH"), OsString::from(r"C:\base")),
            (OsString::from("RBU_X"), OsString::from("old")),
        ];
        let overrides = BTreeMap::from([
            ("rbu_x".to_string(), "new".to_string()),
            ("RBU_NEW".to_string(), "7".to_string()),
        ]);
        let block = build_environment_block(&overrides, inherited);
        let text = String::from_utf16(&block).expect("valid UTF-16");
        assert!(text.contains("PATH=C:\\base\0"));
        assert!(
            text.contains("rbu_x=new\0"),
            "override should replace inherited"
        );
        assert!(!text.contains("RBU_X=old"));
        assert!(text.contains("RBU_NEW=7\0"));
        assert!(text.ends_with("\0\0"), "double-NUL terminated");
    }

    #[test]
    fn environment_block_skips_malformed_entries() {
        let inherited = [
            (OsString::from("BAD=KEY"), OsString::from("x")),
            (OsString::from("HAS\0NUL"), OsString::from("x")),
            (OsString::from("VAL"), OsString::from("a\0b")),
            (OsString::from(""), OsString::from("x")),
        ];
        let overrides = BTreeMap::from([("GOOD".to_string(), "yes".to_string())]);
        let block = build_environment_block(&overrides, inherited);
        let mut expected = wide("GOOD=yes");
        expected.push(0);
        assert_eq!(block, expected);
    }

    #[test]
    fn environment_block_preserves_hidden_drive_entries_and_sorts_case_insensitively() {
        let raw: Vec<u16> = "B=2\0=C:=C:\\Users\\alpha\0A=1\0".encode_utf16().collect();
        let inherited = parse_environment_units(&raw);
        assert_eq!(inherited[1].0, OsString::from("=C:"));
        assert_eq!(inherited[1].1, OsString::from(r"C:\Users\alpha"));

        let overrides = BTreeMap::from([("a".to_string(), "override".to_string())]);
        let block = build_environment_block(&overrides, inherited);
        let text = String::from_utf16(&block).expect("valid UTF-16");
        assert!(
            text.contains("=C:=C:\\Users\\alpha\0"),
            "hidden per-drive entry was lost: {text:?}"
        );
        assert!(
            text.starts_with("=C:=C:\\Users\\alpha\0a=override\0B=2\0"),
            "keys are not in Windows case-insensitive order: {text:?}"
        );
        assert!(text.ends_with("\0\0"), "double-NUL terminated");
    }

    #[test]
    fn environment_block_with_no_valid_entries_is_still_double_nul_terminated() {
        let overrides = BTreeMap::from([("BAD=KEY".to_string(), "x".to_string())]);
        let block = build_environment_block(&overrides, std::iter::empty());
        assert_eq!(block, vec![0, 0]);
    }

    #[test]
    fn invalid_override_does_not_remove_a_valid_inherited_value() {
        let inherited = [(
            OsString::from("PATH"),
            OsString::from(r"C:\Windows\System32"),
        )];
        let overrides = BTreeMap::from([("path".to_string(), "bad\0value".to_string())]);
        let block = build_environment_block(&overrides, inherited);
        let text = String::from_utf16(&block).expect("valid UTF-16");
        assert_eq!(text, "PATH=C:\\Windows\\System32\0\0");
    }

    #[test]
    fn runs_process_with_overridden_environment() {
        let launcher = Win32ProcessLauncher;
        let command = CommandSpec {
            program: PathBuf::from("cmd.exe"),
            arguments: vec![
                CommandArgument::Quoted("/C".to_string()),
                CommandArgument::Quoted("exit %RBU_ENV_TEST%".to_string()),
            ],
            working_directory: None,
            env: BTreeMap::from([("RBU_ENV_TEST".to_string(), "7".to_string())]),
        };

        let mut process = launcher
            .launch_uninstaller(&command, Some(rbu_core::RegistryHive::Hklm))
            .expect("process should launch");
        let outcome = process
            .wait(Duration::from_secs(10))
            .expect("process should be waitable");
        assert_eq!(outcome, ProcessOutcome::Exited(7));
    }
}
