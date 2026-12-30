//! Measure a GUI process from launch until its first visible window.
//!
//! The child is created suspended inside a `KILL_ON_JOB_CLOSE` Job Object, so
//! a benchmark that fails, panics, or times out still takes the whole process
//! tree down with it. Every unsafe Win32 call lives in this module; callers
//! only see plain Rust types.

use std::ffi::c_void;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    CreateProcessW, GetProcessTimes, ResumeThread, TerminateProcess, WaitForInputIdle,
    WaitForSingleObject, CREATE_SUSPENDED, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};

/// How a GUI process should be launched and sampled.
#[derive(Debug, Clone)]
pub struct ProbeConfig {
    /// Executable to launch.
    pub exe: PathBuf,
    /// Arguments appended to the child's command line.
    pub args: Vec<String>,
    /// Sample window after the first visible window appears (memory and CPU).
    pub idle: Duration,
    /// Deadline for the first visible window, measured from just before launch.
    pub timeout: Duration,
}

/// Measurements for one GUI launch.
#[derive(Debug, Clone, Copy)]
pub struct GuiProbe {
    /// Milliseconds from just before `CreateProcessW` until `WaitForInputIdle`
    /// returned and a visible top-level window of the child existed.
    pub first_window_ms: f64,
    /// `PROCESS_MEMORY_COUNTERS_EX.WorkingSetSize` after the idle window.
    pub working_set_bytes: u64,
    /// `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage` after the idle window.
    pub private_bytes: u64,
    /// Kernel + user CPU time consumed over the idle window, in milliseconds.
    pub idle_cpu_ms: f64,
    /// Actual elapsed sample window in milliseconds.
    pub idle_window_ms: f64,
}

/// Why a probe did not produce a full measurement.
#[derive(Debug)]
pub enum ProbeError {
    /// Validation or launch failure (missing executable, `CreateProcessW`).
    Launch(String),
    /// The deadline passed before a visible window appeared.
    Timeout(String),
    /// The child exited before it could be measured.
    Exited(String),
    /// A Win32 query failed.
    Windows(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Launch(message)
            | Self::Timeout(message)
            | Self::Exited(message)
            | Self::Windows(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ProbeError {}

struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn get(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the handle and closes it exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Owns the child process, its job, and (until resumed) its main thread.
struct ProbeProcess {
    job: OwnedHandle,
    process: OwnedHandle,
    thread: Option<OwnedHandle>,
    assigned: bool,
}

impl ProbeProcess {
    fn resume(&mut self) -> Result<(), ProbeError> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        // SAFETY: `thread` is the suspended main thread of `process`, owned by
        // this guard and not yet closed.
        let previous = unsafe { ResumeThread(thread.get()) };
        if previous == u32::MAX {
            return Err(ProbeError::Launch(format!(
                "ResumeThread failed: {}",
                win32_code()
            )));
        }
        Ok(())
    }
}

impl Drop for ProbeProcess {
    fn drop(&mut self) {
        // SAFETY: both handles are valid for the lifetime of this guard. The
        // job was configured with KILL_ON_JOB_CLOSE, so terminating it takes
        // the child tree down; when assignment never happened we terminate the
        // still-suspended process directly instead. The bounded wait keeps a
        // hung child from blocking the benchmark teardown forever.
        unsafe {
            if self.assigned {
                let _ = TerminateJobObject(self.job.get(), 1);
            } else {
                let _ = TerminateProcess(self.process.get(), 1);
            }
            let _ = WaitForSingleObject(self.process.get(), 5_000);
        }
    }
}

/// Launches `config.exe` suspended, assigns it to a kill-on-close Job Object,
/// resumes it, then measures time-to-first-window, memory, and idle CPU.
///
/// The child is terminated through its job when this function returns or
/// fails, so the GUI never survives the probe.
pub fn measure_gui_startup(config: &ProbeConfig) -> Result<GuiProbe, ProbeError> {
    if !config.exe.is_file() {
        return Err(ProbeError::Launch(format!(
            "executable not found: {}",
            config.exe.display()
        )));
    }
    let application = config.exe.to_string_lossy();
    let command_line = build_command_line(&config.exe, &config.args);
    let application_wide = wide(&application);
    let mut command_line_wide = wide(&command_line);

    // SAFETY: no security attributes or name are supplied; the returned handle
    // is owned by the `OwnedHandle` wrapper below.
    let job = OwnedHandle(
        unsafe { CreateJobObjectW(None, PCWSTR::null()) }
            .map_err(|error| ProbeError::Launch(format!("CreateJobObjectW failed: {error}")))?,
    );
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `limits` is a fully initialized JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    // and the size argument matches its layout; `job` is a live job handle.
    unsafe {
        SetInformationJobObject(
            job.get(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(|error| ProbeError::Launch(format!("SetInformationJobObject failed: {error}")))?;

    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process_info = PROCESS_INFORMATION::default();

    // The measured clock starts immediately before the process is created.
    let started = Instant::now();
    // SAFETY: both UTF-16 buffers are NUL-terminated and outlive the call;
    // `command_line_wide` is mutable for CreateProcessW's in/out command-line
    // contract, and `startup`/`process_info` are valid locals initialized above.
    // The child is created suspended and without handle inheritance.
    unsafe {
        CreateProcessW(
            PCWSTR(application_wide.as_ptr()),
            Some(PWSTR(command_line_wide.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED,
            None,
            PCWSTR::null(),
            &startup,
            &mut process_info,
        )
    }
    .map_err(|error| ProbeError::Launch(format!("CreateProcessW failed: {error}")))?;

    let mut child = ProbeProcess {
        job,
        process: OwnedHandle(process_info.hProcess),
        thread: Some(OwnedHandle(process_info.hThread)),
        assigned: false,
    };

    // Assigning the suspended process before resuming it closes the window in
    // which a crashing child could spawn outside the job.
    // SAFETY: both `job` and `process` are live handles owned by `child`.
    unsafe { AssignProcessToJobObject(child.job.get(), child.process.get()) }
        .map_err(|error| ProbeError::Launch(format!("AssignProcessToJobObject failed: {error}")))?;
    child.assigned = true;
    child.resume()?;
    // `resume` drops the thread handle; the process and job stay owned until
    // this function returns.

    let process = child.process.get();
    let deadline = started + config.timeout;

    let idle_timeout_ms = remaining_ms(deadline);
    // SAFETY: `process` is a live GUI process handle and the timeout is a plain
    // millisecond count.
    let idle_result = unsafe { WaitForInputIdle(process, idle_timeout_ms) };
    if idle_result == WAIT_TIMEOUT.0 {
        return Err(ProbeError::Timeout(format!(
            "WaitForInputIdle timed out after {} ms",
            config.timeout.as_millis()
        )));
    }
    if idle_result != WAIT_OBJECT_0.0 {
        return Err(ProbeError::Windows(format!(
            "WaitForInputIdle failed: {}",
            win32_code()
        )));
    }

    loop {
        if process_exited(process) {
            return Err(ProbeError::Exited(
                "process exited before showing a visible window".to_owned(),
            ));
        }
        if has_visible_window(process_info.dwProcessId) {
            break;
        }
        if Instant::now() >= deadline {
            return Err(ProbeError::Timeout(format!(
                "no visible top-level window within {} ms",
                config.timeout.as_millis()
            )));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let first_window_ms = started.elapsed().as_secs_f64() * 1_000.0;

    let (kernel_before, user_before) = process_times(process)?;
    let idle_started = Instant::now();
    std::thread::sleep(config.idle);
    let idle_window_ms = idle_started.elapsed().as_secs_f64() * 1_000.0;
    let (kernel_after, user_after) = process_times(process)?;
    let idle_cpu_ms = cpu_delta_ms(kernel_before, user_before, kernel_after, user_after);

    if process_exited(process) {
        return Err(ProbeError::Exited(format!(
            "process exited during the {idle_window_ms:.1} ms idle window"
        )));
    }
    let (working_set_bytes, private_bytes) = process_memory(process)?;

    Ok(GuiProbe {
        first_window_ms,
        working_set_bytes,
        private_bytes,
        idle_cpu_ms,
        idle_window_ms,
    })
}

/// Last Win32 error code from the calling thread, e.g. after WAIT_FAILED.
fn win32_code() -> u32 {
    // SAFETY: GetLastError only reads the calling thread's last error code.
    unsafe { GetLastError() }.0
}

fn remaining_ms(deadline: Instant) -> u32 {
    let remaining = deadline.saturating_duration_since(Instant::now());
    u32::try_from(remaining.as_millis()).unwrap_or(u32::MAX)
}

fn process_exited(process: HANDLE) -> bool {
    // SAFETY: `process` is a live handle owned by the caller; a zero timeout
    // only observes whether it has been signaled.
    unsafe { WaitForSingleObject(process, 0) == WAIT_OBJECT_0 }
}

fn process_times(process: HANDLE) -> Result<(u64, u64), ProbeError> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: all four pointers are valid locals and `process` is a live
    // process handle returned by CreateProcessW.
    unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) }
        .map_err(|error| ProbeError::Windows(format!("GetProcessTimes failed: {error}")))?;
    Ok((filetime_ticks(kernel), filetime_ticks(user)))
}

/// Total kernel + user CPU milliseconds between two samples. FILETIME ticks
/// are 100 ns, so the delta is divided by 10 000.
fn cpu_delta_ms(kernel_before: u64, user_before: u64, kernel_after: u64, user_after: u64) -> f64 {
    let kernel = kernel_after.saturating_sub(kernel_before);
    let user = user_after.saturating_sub(user_before);
    kernel.saturating_add(user) as f64 / 10_000.0
}

fn filetime_ticks(value: FILETIME) -> u64 {
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

fn process_memory(process: HANDLE) -> Result<(u64, u64), ProbeError> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: `process` is a live handle with query rights. The API accepts a
    // PROCESS_MEMORY_COUNTERS_EX through the base pointer when `cb` matches the
    // larger structure, which it does here.
    unsafe {
        GetProcessMemoryInfo(
            process,
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    }
    .map_err(|error| ProbeError::Windows(format!("GetProcessMemoryInfo failed: {error}")))?;
    Ok((counters.WorkingSetSize as u64, counters.PrivateUsage as u64))
}

struct WindowSearch {
    pid: u32,
    found: bool,
}

/// # Safety
///
/// Called only by `EnumWindows`: the OS supplies a valid window handle, and
/// `lparam` must point to a live, exclusively borrowed `WindowSearch` that
/// outlives the synchronous enumeration.
// SAFETY: `hwnd` is an OS-owned window handle valid for this callback, and
// `lparam` is the `&mut WindowSearch` passed by `has_visible_window`, which
// outlives the synchronous `EnumWindows` call.
unsafe extern "system" fn enum_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is a valid, exclusively borrowed `&mut WindowSearch`
    // for the duration of this callback.
    let search = unsafe { &mut *(lparam.0 as *mut WindowSearch) };
    let mut pid = 0u32;
    // SAFETY: `hwnd` is provided by EnumWindows and `pid` is a valid local.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    // SAFETY: `hwnd` is provided by EnumWindows.
    if pid == search.pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
        search.found = true;
        return BOOL(0);
    }
    BOOL(1)
}

fn has_visible_window(pid: u32) -> bool {
    let mut search = WindowSearch { pid, found: false };
    // SAFETY: the callback receives a pointer to `search`, a live local that
    // outlives this synchronous call. Returning FALSE stops enumeration, which
    // makes EnumWindows report failure; `search.found` is the real result.
    unsafe {
        let _ = EnumWindows(
            Some(enum_window),
            LPARAM(&mut search as *mut WindowSearch as isize),
        );
    }
    search.found
}

/// Quotes one argument following the MSVC command-line parsing rules so the
/// child receives exactly `arg` as a single argv element.
fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                quoted.push(ch);
            }
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

fn build_command_line(exe: &Path, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(quote_arg(&exe.to_string_lossy()));
    parts.extend(args.iter().map(|arg| quote_arg(arg)));
    parts.join(" ")
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_arguments_are_not_quoted() {
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(
            quote_arg("C:\\Program Files\\RBU"),
            "\"C:\\Program Files\\RBU\""
        );
    }

    #[test]
    fn embedded_quotes_and_trailing_backslashes_follow_msvc_rules() {
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_arg("trailing\\"), "trailing\\");
        assert_eq!(quote_arg("with space\\"), "\"with space\\\\\"");
        assert_eq!(quote_arg("a\\\\\"b"), "\"a\\\\\\\\\\\"b\"");
    }

    #[test]
    fn command_line_quotes_the_executable_and_every_argument() {
        let line = build_command_line(
            Path::new(r"C:\Program Files\RBU\rbu-gui.exe"),
            &[
                "--open".to_owned(),
                "some path.txt".to_owned(),
                "plain".to_owned(),
            ],
        );
        assert_eq!(
            line,
            r#""C:\Program Files\RBU\rbu-gui.exe" --open "some path.txt" plain"#
        );
    }

    #[test]
    fn cpu_delta_converts_100ns_ticks_to_milliseconds() {
        assert_eq!(cpu_delta_ms(1_000, 2_000, 11_000, 12_000), 2.0);
        assert_eq!(cpu_delta_ms(10, 10, 5, 3), 0.0);
    }

    #[test]
    fn filetime_ticks_joins_high_and_low_words() {
        let value = FILETIME {
            dwLowDateTime: 0x89AB_CDEF,
            dwHighDateTime: 0x0123_4567,
        };
        assert_eq!(filetime_ticks(value), 0x0123_4567_89AB_CDEF);
    }

    #[test]
    fn missing_executable_is_rejected_before_launch() {
        let config = ProbeConfig {
            exe: PathBuf::from(r"C:\definitely\missing\rbu-gui.exe"),
            args: Vec::new(),
            idle: Duration::from_millis(1),
            timeout: Duration::from_millis(1),
        };
        match measure_gui_startup(&config) {
            Err(ProbeError::Launch(message)) => assert!(message.contains("executable not found")),
            other => panic!("expected Launch error, got {other:?}"),
        }
    }
}
