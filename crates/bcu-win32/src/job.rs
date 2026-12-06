//! RAII wrapper around a Windows Job Object.
//!
//! The job is created with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so a dropped
//! queue cannot leave an uninstaller tree running. Children spawned by a
//! bootstrapper remain in the job, so waiting for the active process count to
//! reach zero waits for the whole tree.

use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

use crate::error::Win32Error;

/// Owned Job Object handle.
pub(crate) struct Win32Job {
    handle: HANDLE,
}

impl Win32Job {
    pub(crate) fn create() -> Result<Self, Win32Error> {
        // SAFETY: no security attributes are supplied and the name is null;
        // the returned handle is owned by the wrapper.
        let handle = unsafe { CreateJobObjectW(None, PCWSTR::null())? };
        let job = Self { handle };

        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `limits` is a valid, fully initialized structure and the
        // length matches its size.
        unsafe {
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )?;
        }
        Ok(job)
    }

    pub(crate) fn assign(&self, process: HANDLE) -> Result<(), Win32Error> {
        // SAFETY: both handles are valid for the duration of the call.
        unsafe { AssignProcessToJobObject(self.handle, process)? };
        Ok(())
    }

    pub(crate) fn active_processes(&self) -> Result<u32, Win32Error> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: `info` is valid for writes of the stated size.
        unsafe {
            QueryInformationJobObject(
                Some(self.handle),
                JobObjectBasicAccountingInformation,
                &mut info as *mut _ as *mut core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                None,
            )?;
        }
        Ok(info.ActiveProcesses)
    }

    /// Returns `true` when every process in the job has exited before the
    /// deadline, `false` when the timeout expired.
    pub(crate) fn wait_until_empty(&self, timeout: Duration) -> Result<bool, Win32Error> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.active_processes()? == 0 {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub(crate) fn terminate(&self, code: u32) -> Result<(), Win32Error> {
        // SAFETY: the job handle is valid.
        unsafe { TerminateJobObject(self.handle, code)? };
        Ok(())
    }
}

impl Drop for Win32Job {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this wrapper and closed once.
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_job_has_no_active_processes() {
        let job = Win32Job::create().expect("create job");
        assert_eq!(job.active_processes().unwrap(), 0);
        assert!(job.wait_until_empty(Duration::from_millis(10)).unwrap());
    }
}
