//! Restart Manager based detection and termination of processes locking an
//! application's install directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rbu_core::runner::{LockingProcess, LockingProcessKind, ProcessControl, RunnerError};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, ERROR_SUCCESS, HANDLE, WAIT_EVENT,
    WAIT_OBJECT_0, WAIT_TIMEOUT, WIN32_ERROR,
};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
    RM_PROCESS_INFO,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

use crate::error::Win32Error;

const MAX_FILES: usize = 64;
const MAX_DEPTH: usize = 2;
/// How many sizing/fill cycles `RmGetList` gets when the process list grows
/// between the two calls.
const RM_GET_LIST_ATTEMPTS: usize = 3;
/// How long a terminated process gets to release its file handles before the
/// caller proceeds anyway.
const TERMINATE_WAIT_MS: u32 = 4_000;

/// Win32 implementation backed by the Restart Manager API.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32ProcessControl;

impl Win32ProcessControl {
    pub fn new() -> Self {
        Self
    }
}

impl ProcessControl for Win32ProcessControl {
    fn find_locking(&self, path: &Path) -> Result<Vec<LockingProcess>, RunnerError> {
        let Ok(local) = rbu_core::safety::checked_local_path(&crate::Win32FileSystem, path) else {
            return Ok(Vec::new());
        };
        let files = collect_lock_candidates(&local);
        if files.is_empty() {
            return Ok(Vec::new());
        }

        let wide: Vec<Vec<u16>> = files
            .iter()
            .map(|file| {
                file.as_os_str()
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect()
            })
            .collect();
        let refs: Vec<PCWSTR> = wide.iter().map(|file| PCWSTR(file.as_ptr())).collect();

        let session = RmSession::start()?;
        // SAFETY: the session is live and every PCWSTR points at a NUL-terminated
        // UTF-16 buffer that outlives this call.
        let status = unsafe { RmRegisterResources(session.0, Some(&refs), None, None) };
        if status != ERROR_SUCCESS {
            return Err(RunnerError::locks(format!(
                "RmRegisterResources failed: {}",
                Win32Error::windows(status.0 as i32)
            )));
        }

        let (infos, _reboot_reasons) = fill_rm_infos(
            |count_out, buffer_size, buffer, reboot_reasons| match buffer {
                Some(buffer) => {
                    *buffer_size = buffer.len() as u32;
                    // SAFETY: `buffer` has `buffer_size` initialized entries and
                    // outlives the call; every out-pointer is valid for the call.
                    unsafe {
                        RmGetList(
                            session.0,
                            count_out,
                            buffer_size,
                            Some(buffer.as_mut_ptr()),
                            reboot_reasons,
                        )
                    }
                }
                None => {
                    *buffer_size = 0;
                    // SAFETY: a null array asks the API for the required size only.
                    unsafe { RmGetList(session.0, count_out, buffer_size, None, reboot_reasons) }
                }
            },
        )?;

        let mut seen = HashMap::new();
        let mut processes: Vec<LockingProcess> = Vec::new();
        for info in infos {
            let pid = info.Process.dwProcessId;
            let kind = classify_locker(&info);
            let started_at = filetime(info.Process.ProcessStartTime);
            let index = *seen.entry(pid).or_insert(processes.len());
            if let Some(previous) = processes.get_mut(index) {
                // Inconsistent rows (including a service sharing a PID) must
                // never let the first, less restrictive record win.
                if previous.kind != kind || previous.started_at != started_at {
                    previous.kind = LockingProcessKind::Unknown;
                }
                continue;
            }
            let name = String::from_utf16_lossy(&info.strAppName)
                .trim_end_matches('\0')
                .to_owned();
            processes.push(LockingProcess {
                pid,
                kind,
                name,
                started_at,
            });
        }
        Ok(processes)
    }

    fn terminate(&self, process: &LockingProcess) -> Result<(), RunnerError> {
        process.check_termination()?;
        let pid = process.pid;
        let Some(handle) = OwnedProcessHandle::open(pid)? else {
            // The process exited between RmGetList and OpenProcess.
            return Ok(());
        };
        if handle.started_at()? != process.started_at {
            return Err(RunnerError::terminate(
                "process identity changed".to_owned(),
            ));
        }
        if handle.has_exited() {
            return Ok(());
        }
        let image = crate::process::query_process_image_path(handle.0)
            .map_err(|_| RunnerError::terminate(format!("cannot verify image of PID {pid}")))?;
        let mut critical = windows::core::BOOL::default();
        // SAFETY: the same open handle pins identity from GetProcessTimes
        // through TerminateProcess. The output BOOL lives through this call.
        unsafe { windows::Win32::System::Threading::IsProcessCritical(handle.0, &mut critical) }
            .map_err(|e| {
                RunnerError::terminate(format!("cannot verify critical status of PID {pid}: {e}"))
            })?;
        check_image(&image, critical.as_bool())?;
        terminate_handle(pid, &handle)
    }
}

fn classify_locker(info: &RM_PROCESS_INFO) -> LockingProcessKind {
    use windows::Win32::System::RestartManager as rm;
    let kind = info.ApplicationType;
    if kind == rm::RmCritical {
        LockingProcessKind::Critical
    } else if kind == rm::RmService || info.strServiceShortName[0] != 0 {
        LockingProcessKind::Service
    } else if kind == rm::RmExplorer {
        LockingProcessKind::Explorer
    } else if kind == rm::RmMainWindow {
        LockingProcessKind::MainWindow
    } else if kind == rm::RmOtherWindow {
        LockingProcessKind::OtherWindow
    } else if kind == rm::RmConsole {
        LockingProcessKind::Console
    } else {
        LockingProcessKind::Unknown
    }
}

fn check_image(image: &Path, critical: bool) -> Result<(), RunnerError> {
    if critical {
        return Err(RunnerError::terminate("critical process"));
    }
    let name = image
        .file_name()
        .ok_or_else(|| RunnerError::terminate("unknown process image"))?;
    if [
        "explorer.exe",
        "rbu.exe",
        "rbu-gui.exe",
        "services.exe",
        "svchost.exe",
    ]
    .iter()
    .any(|blocked| name.eq_ignore_ascii_case(blocked))
    {
        return Err(RunnerError::terminate(format!(
            "protected process image {}",
            image.display()
        )));
    }
    Ok(())
}

/// Run `RmGetList` until the process list fits the buffer.
///
/// Another process can open a handle between the sizing call and the fill call,
/// so the fill can return `ERROR_MORE_DATA` again with a larger `needed`. Three
/// attempts bound the work; a list that keeps growing is reported, not looped on.
fn fill_rm_infos<F>(mut call: F) -> Result<(Vec<RM_PROCESS_INFO>, u32), RunnerError>
where
    F: FnMut(&mut u32, &mut u32, Option<&mut [RM_PROCESS_INFO]>, &mut u32) -> WIN32_ERROR,
{
    let mut needed = 0u32;
    let mut reboot_reasons = 0u32;
    for _ in 0..RM_GET_LIST_ATTEMPTS {
        let mut count = 0u32;
        let status = call(&mut needed, &mut count, None, &mut reboot_reasons);
        if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
            return Err(rm_get_list_error(status));
        }
        if needed == 0 {
            return Ok((Vec::new(), reboot_reasons));
        }
        const MAX_RM_PROCESSES: u32 = 4_096;
        if needed > MAX_RM_PROCESSES {
            return Err(RunnerError::locks(format!(
                "RmGetList reported {needed} processes, exceeding the {MAX_RM_PROCESSES} cap"
            )));
        }

        let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize];
        let mut count = needed;
        let status = call(
            &mut needed,
            &mut count,
            Some(infos.as_mut_slice()),
            &mut reboot_reasons,
        );
        if status == ERROR_SUCCESS {
            // `needed` carries the returned count after a successful fill;
            // `count` only ever held the supplied capacity.
            infos.truncate((needed as usize).min(infos.len()));
            return Ok((infos, reboot_reasons));
        }
        if status != ERROR_MORE_DATA {
            return Err(rm_get_list_error(status));
        }
        // `needed` now describes the grown list; size again and retry.
    }
    Err(rm_get_list_error(ERROR_MORE_DATA))
}

fn rm_get_list_error(status: WIN32_ERROR) -> RunnerError {
    RunnerError::locks(format!(
        "RmGetList failed: {}",
        Win32Error::windows(status.0 as i32)
    ))
}

/// Terminate an already-opened process, tolerating one that exited first.
///
/// Kept separate from `terminate` so the post-`OpenProcess` race window can be
/// exercised with a handle that outlives the child it refers to.
fn terminate_handle(pid: u32, handle: &OwnedProcessHandle) -> Result<(), RunnerError> {
    // SAFETY: the handle is live and was opened with PROCESS_TERMINATE.
    if let Err(error) = unsafe { TerminateProcess(handle.0, 1) } {
        // A process that beat us to exiting is already in the state callers
        // want. The zero-timeout wait needs only SYNCHRONIZE, which this handle
        // has; GetExitCodeProcess would need QUERY_INFORMATION and be denied.
        if handle.has_exited() {
            return Ok(());
        }
        return Err(RunnerError::terminate(Win32Error::from(error).to_string()));
    }

    // TerminateProcess only requests termination. Wait until the kernel has
    // actually reaped the process so its file handles are released before
    // the uninstaller starts touching the same files.
    let outcome = handle.wait_for_exit(TERMINATE_WAIT_MS)?;
    match wait_failure_message(outcome, pid) {
        Some(message) => Err(RunnerError::terminate(message)),
        None => Ok(()),
    }
}

/// Outcome of waiting on a process handle after `TerminateProcess`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExitWait {
    Exited,
    TimedOut,
    Failed,
}

fn classify_exit_wait(wait: WAIT_EVENT) -> ExitWait {
    if wait == WAIT_OBJECT_0 {
        ExitWait::Exited
    } else if wait == WAIT_TIMEOUT {
        ExitWait::TimedOut
    } else {
        ExitWait::Failed
    }
}

fn is_gone_status(hr: i32) -> bool {
    (hr as u32 & 0xFFFF) == ERROR_INVALID_PARAMETER.0
}

fn wait_failure_message(outcome: ExitWait, pid: u32) -> Option<String> {
    match outcome {
        ExitWait::Exited => None,
        ExitWait::TimedOut => Some(format!(
            "process {pid} is still running {TERMINATE_WAIT_MS} ms after TerminateProcess; its files may still be locked"
        )),
        ExitWait::Failed => Some(format!(
            "WaitForSingleObject failed while waiting for process {pid}"
        )),
    }
}

fn filetime(time: windows::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Owned process handle; closes exactly once.
struct OwnedProcessHandle(HANDLE);

impl OwnedProcessHandle {
    fn open(pid: u32) -> Result<Option<Self>, RunnerError> {
        // SAFETY: `pid` is caller-supplied; OpenProcess validates it and the
        // returned handle is owned by the wrapper.
        match unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
        } {
            Ok(handle) => Ok(Some(Self(handle))),
            Err(error) if is_gone_status(error.code().0) => Ok(None),
            Err(error) => Err(RunnerError::terminate(Win32Error::from(error).to_string())),
        }
    }

    fn started_at(&self) -> Result<u64, RunnerError> {
        use windows::Win32::Foundation::FILETIME;
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: all outputs are writable and the same handle stays open through termination.
        unsafe { GetProcessTimes(self.0, &mut start, &mut end, &mut kernel, &mut user) }
            .map_err(|e| RunnerError::terminate(e.to_string()))?;
        Ok(filetime(start))
    }

    fn has_exited(&self) -> bool {
        // SAFETY: the handle is owned and open; no pointers are involved.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }

    fn wait_for_exit(&self, timeout_ms: u32) -> Result<ExitWait, RunnerError> {
        // SAFETY: the handle is owned and open; no pointers are involved.
        let wait = unsafe { WaitForSingleObject(self.0, timeout_ms) };
        match classify_exit_wait(wait) {
            ExitWait::Failed => Err(RunnerError::terminate(Win32Error::last().to_string())),
            outcome => Ok(outcome),
        }
    }
}

impl Drop for OwnedProcessHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by OpenProcess and is closed exactly
        // once when this owner is dropped.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct RmSession(u32);

impl RmSession {
    fn start() -> Result<Self, RunnerError> {
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        // SAFETY: key points at a writable CCH_RM_SESSION_KEY+1 buffer and session
        // is a valid local variable for the API to initialize.
        let status = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
        if status != ERROR_SUCCESS {
            return Err(RunnerError::locks(format!(
                "RmStartSession failed: {}",
                Win32Error::windows(status.0 as i32)
            )));
        }
        Ok(Self(session))
    }
}

impl Drop for RmSession {
    fn drop(&mut self) {
        // SAFETY: self.0 was returned by RmStartSession and has not been ended.
        unsafe {
            let _ = RmEndSession(self.0);
        }
    }
}

fn collect_lock_candidates(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    if !path.is_dir() {
        return Vec::new();
    }

    let mut files = Vec::new();
    collect_dir(path, 0, &mut files);
    files
}

fn collect_dir(path: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || files.len() >= MAX_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= MAX_FILES {
            return;
        }
        let path = entry.path();
        use std::os::windows::fs::MetadataExt;
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.file_attributes() & 0x400 != 0 {
            continue;
        }
        if meta.is_dir() {
            collect_dir(&path, depth + 1, files);
        } else if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll")
            })
        {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HRESULT;
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, WAIT_EVENT, WAIT_FAILED, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };

    #[test]
    fn missing_path_has_no_locking_processes() {
        let control = Win32ProcessControl::new();
        let path = std::env::temp_dir().join("rbu-missing-lock-path");
        assert!(control.find_locking(&path).unwrap().is_empty());
    }

    #[test]
    fn terminating_a_missing_pid_is_not_an_error() {
        // The process may exit between RmGetList and OpenProcess; that is success.
        let control = Win32ProcessControl::new();
        assert!(control
            .terminate(&LockingProcess {
                kind: LockingProcessKind::Console,
                pid: u32::MAX,
                started_at: 1,
                name: String::new()
            })
            .is_ok());
    }

    #[test]
    fn classifies_wait_results() {
        assert_eq!(classify_exit_wait(WAIT_OBJECT_0), ExitWait::Exited);
        assert_eq!(classify_exit_wait(WAIT_TIMEOUT), ExitWait::TimedOut);
        assert_eq!(classify_exit_wait(WAIT_FAILED), ExitWait::Failed);
        assert_eq!(classify_exit_wait(WAIT_EVENT(0x1234)), ExitWait::Failed);
    }

    #[test]
    fn wait_failures_are_described() {
        assert!(wait_failure_message(ExitWait::Exited, 7).is_none());
        let timeout = wait_failure_message(ExitWait::TimedOut, 42).expect("timeout message");
        assert!(timeout.contains("42"), "{timeout}");
        assert!(
            timeout.contains(&TERMINATE_WAIT_MS.to_string()),
            "{timeout}"
        );
        let failed = wait_failure_message(ExitWait::Failed, 42).expect("failed message");
        assert!(failed.contains("WaitForSingleObject"), "{failed}");
    }

    #[test]
    fn open_failure_for_a_missing_pid_means_already_gone() {
        let gone = HRESULT::from_win32(ERROR_INVALID_PARAMETER.0);
        assert!(is_gone_status(gone.0));
        let denied = HRESULT::from_win32(ERROR_ACCESS_DENIED.0);
        assert!(!is_gone_status(denied.0));
    }

    struct ChildGuard(std::process::Child);

    impl ChildGuard {
        fn spawn() -> Self {
            let child = std::process::Command::new("ping.exe")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("spawn a disposable child process");
            Self(child)
        }

        fn pid(&self) -> u32 {
            self.0.id()
        }

        /// Let the child exit while its process object stays referenced by an
        /// already-open handle, so the PID cannot be reused.
        fn kill_and_wait(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            self.kill_and_wait();
        }
    }

    #[test]
    fn already_exited_handle_terminates_cleanly() {
        let mut child = ChildGuard::spawn();
        let pid = child.pid();

        // Open while the child is alive: this is the handle a real call gets.
        let handle = OwnedProcessHandle::open(pid)
            .expect("open a live child")
            .expect("the child must still exist");

        child.kill_and_wait();

        let result = terminate_handle(pid, &handle);
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn f11_restart_manager_categories_fail_closed() {
        use windows::Win32::System::RestartManager as rm;
        use LockingProcessKind::*;
        for (ty, expected) in [
            (rm::RmCritical, Critical),
            (rm::RmExplorer, Explorer),
            (rm::RmService, Service),
            (rm::RmUnknownApp, Unknown),
            (rm::RM_APP_TYPE(999), Unknown),
            (rm::RmConsole, Console),
            (rm::RmMainWindow, MainWindow),
            (rm::RmOtherWindow, OtherWindow),
        ] {
            let info = RM_PROCESS_INFO {
                ApplicationType: ty,
                ..Default::default()
            };
            assert_eq!(classify_locker(&info), expected);
        }
        let mut info = RM_PROCESS_INFO {
            ApplicationType: rm::RmMainWindow,
            ..Default::default()
        };
        info.strServiceShortName[0] = 65;
        assert_eq!(classify_locker(&info), Service);
    }

    #[test]
    fn f11_pinned_image_and_critical_flag_override_app_category() {
        for file in [
            "Explorer.EXE",
            "svchost.exe",
            "services.exe",
            "rbu.exe",
            "rbu-gui.exe",
        ] {
            assert!(check_image(Path::new(file), false).is_err());
        }
        assert!(check_image(Path::new("demo.exe"), true).is_err());
        assert!(check_image(Path::new("demo.exe"), false).is_ok());
    }

    #[test]
    fn terminates_a_dedicated_child_and_waits_for_exit() {
        let control = Win32ProcessControl::new();
        let mut child = ChildGuard::spawn();
        let pid = child.pid();

        let handle = OwnedProcessHandle::open(pid).unwrap().unwrap();
        let started_at = handle.started_at().unwrap();
        let mut process = LockingProcess {
            kind: LockingProcessKind::Console,
            pid,
            name: String::new(),
            started_at: started_at + 1,
        };
        assert!(control.terminate(&process).is_err());
        assert!(!handle.has_exited());
        process.started_at = started_at;
        let result = control.terminate(&process);
        assert!(result.is_ok(), "{result:?}");

        let status = child
            .0
            .try_wait()
            .expect("query the disposable child")
            .expect("terminate must wait until the child has exited");
        assert!(
            !status.success(),
            "a terminated child must not exit cleanly"
        );
    }

    #[test]
    fn rm_get_list_retries_when_the_process_list_grows() {
        let mut sizings = 0;
        let mut fills = 0;
        let (infos, _) = fill_rm_infos(|count_out, _buffer_size, buffer, _reboot| match buffer {
            None => {
                sizings += 1;
                // The list grows once, between the first sizing and fill.
                *count_out = if sizings == 1 { 1 } else { 2 };
                ERROR_MORE_DATA
            }
            Some(buffer) => {
                fills += 1;
                *count_out = 2;
                if buffer.len() == 1 {
                    // A handle opened between sizing and filling.
                    ERROR_MORE_DATA
                } else {
                    ERROR_SUCCESS
                }
            }
        })
        .expect("the retry must converge");

        assert_eq!(fills, 2, "the undersized fill must be retried");
        assert_eq!(infos.len(), 2);
    }

    #[test]
    fn rm_get_list_reports_a_list_that_never_fits() {
        let error = fill_rm_infos(|count_out, _buffer_size, _buffer, _reboot| {
            *count_out = 3;
            ERROR_MORE_DATA
        })
        .expect_err("a list that keeps growing must be reported");
        assert!(error.to_string().contains("RmGetList"), "{error}");
    }

    #[test]
    fn rm_get_list_returns_empty_without_locking_processes() {
        let (infos, _) = fill_rm_infos(|count_out, _buffer_size, _buffer, _reboot| {
            *count_out = 0;
            ERROR_SUCCESS
        })
        .expect("no locking processes");
        assert!(infos.is_empty());
    }

    #[test]
    fn rm_get_list_truncates_to_the_reported_count() {
        let (infos, _) = fill_rm_infos(|count_out, _buffer_size, buffer, _reboot| {
            if buffer.is_none() {
                *count_out = 4;
                ERROR_MORE_DATA
            } else {
                *count_out = 2;
                ERROR_SUCCESS
            }
        })
        .expect("filled");
        assert_eq!(infos.len(), 2);
    }
}
