//! Restart Manager based detection and termination of processes locking an
//! application's install directory.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bcu_core::runner::{LockingProcess, ProcessControl, RunnerError};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
    RM_PROCESS_INFO,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

use crate::error::Win32Error;

const MAX_FILES: usize = 64;
const MAX_DEPTH: usize = 2;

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
        let files = collect_lock_candidates(path);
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

        let mut needed = 0u32;
        let mut count = 0u32;
        let mut reboot_reasons = 0u32;
        // SAFETY: session is live; the API writes only the out-params and sets needed/count.
        let status = unsafe {
            RmGetList(
                session.0,
                &mut needed,
                &mut count,
                None,
                &mut reboot_reasons,
            )
        };
        if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
            return Err(RunnerError::locks(format!(
                "RmGetList failed: {}",
                Win32Error::windows(status.0 as i32)
            )));
        }
        if needed == 0 {
            return Ok(Vec::new());
        }

        let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize];
        count = needed;
        // SAFETY: infos has `needed` initialized entries and count equals its length.
        let status = unsafe {
            RmGetList(
                session.0,
                &mut needed,
                &mut count,
                Some(infos.as_mut_ptr()),
                &mut reboot_reasons,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(RunnerError::locks(format!(
                "RmGetList failed: {}",
                Win32Error::windows(status.0 as i32)
            )));
        }

        let mut seen = HashSet::new();
        let mut processes = Vec::new();
        for info in infos.into_iter().take(count as usize) {
            let pid = info.Process.dwProcessId;
            if !seen.insert(pid) {
                continue;
            }
            let name = String::from_utf16_lossy(&info.strAppName)
                .trim_end_matches('\0')
                .to_string();
            processes.push(LockingProcess { pid, name });
        }
        Ok(processes)
    }

    fn terminate(&self, pid: u32) -> Result<(), RunnerError> {
        // SAFETY: pid is caller-supplied; OpenProcess validates it and returns a
        // handle that is checked before use.
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }
            .map_err(|error| RunnerError::terminate(Win32Error::from(error).to_string()))?;
        // SAFETY: handle comes from OpenProcess above and stays open until the
        // CloseHandle call below.
        let result = unsafe { TerminateProcess(handle, 1) };
        // SAFETY: handle is owned here, was opened successfully, and is closed
        // exactly once.
        unsafe {
            let _ = CloseHandle(handle);
        }
        result.map_err(|error| RunnerError::terminate(Win32Error::from(error).to_string()))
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
        if path.is_dir() {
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

    #[test]
    fn missing_path_has_no_locking_processes() {
        let control = Win32ProcessControl::new();
        let path = std::env::temp_dir().join("bcu-rs-missing-lock-path");
        assert!(control.find_locking(&path).unwrap().is_empty());
    }

    #[test]
    fn terminating_invalid_pid_returns_error() {
        let control = Win32ProcessControl::new();
        assert!(control.terminate(u32::MAX).is_err());
    }
}
