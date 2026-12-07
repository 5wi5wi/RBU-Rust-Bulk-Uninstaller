//! Process launcher backed by a Windows Job Object.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rbu_core::command::CommandSpec;
use rbu_core::runner::{ProcessLauncher, ProcessOutcome, RunnerError, RunningProcess};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, ResumeThread, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    PROCESS_INFORMATION, STARTUPINFOW,
};

use crate::error::Win32Error;
use crate::job::Win32Job;

/// Creates uninstaller processes in a kill-on-close job object.
#[derive(Debug, Clone, Copy, Default)]
pub struct Win32ProcessLauncher;

impl ProcessLauncher for Win32ProcessLauncher {
    fn launch(&self, command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
        launch(command).map_err(|error| RunnerError::launch(error.to_string()))
    }
}

fn launch(command: &CommandSpec) -> Result<Box<dyn RunningProcess>, Win32Error> {
    let program = resolve_program(&command.program)?;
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

    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process_info = PROCESS_INFORMATION::default();

    // SAFETY: both UTF-16 buffers are null-terminated and outlive the call. The
    // startup and process-information pointers are valid for the duration of
    // the call and the returned handles are owned below.
    unsafe {
        CreateProcessW(
            PCWSTR(program_wide.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
            None,
            current_directory_ptr,
            &startup,
            &mut process_info,
        )?;
    }

    let process = OwnedHandle(process_info.hProcess);
    let thread = OwnedHandle(process_info.hThread);
    let job = Win32Job::create()?;
    job.assign(process.0)?;

    // SAFETY: the thread handle was returned by CreateProcessW and remains
    // valid until the owned handle is closed.
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        return Err(Win32Error::last());
    }

    Ok(Box::new(Win32RunningProcess {
        process,
        job,
        pid: process_info.dwProcessId,
    }))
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
    if program.components().count() > 1 {
        return Ok(program.to_path_buf());
    }

    if let Ok(root) = std::env::var("SystemRoot") {
        let candidate = Path::new(&root).join("System32").join(program);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(program);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    Err(Win32Error::Message(format!(
        "cannot resolve executable '{}'",
        program.display()
    )))
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::command::CommandArgument;

    #[test]
    fn resolves_bare_executable_from_system32() {
        let resolved = resolve_program(Path::new("cmd.exe")).expect("cmd.exe should resolve");
        assert!(resolved.is_file());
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
        };

        let mut process = launcher.launch(&command).expect("process should launch");
        let outcome = process
            .wait(Duration::from_secs(10))
            .expect("process should be waitable");
        assert_eq!(outcome, ProcessOutcome::Exited(7));
    }
}
