//! Process launcher backed by a Windows Job Object.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rbu_core::command::CommandSpec;
use rbu_core::runner::{ProcessLauncher, ProcessOutcome, RunnerError, RunningProcess};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, ResumeThread, TerminateProcess, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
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
    if let Err(error) = job.assign(process.0) {
        // The child was created suspended and is not in the job yet, so nothing
        // else will terminate it once these handles close.
        // SAFETY: the handle is live and owned here; terminating it only ends
        // the suspended child this call created.
        unsafe {
            let _ = TerminateProcess(process.0, 1);
        }
        return Err(error);
    }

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

/// Resolve a bare executable name under `%SystemRoot%\System32`.
pub fn system32_executable(name: &str) -> Result<PathBuf, Win32Error> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(Win32Error::Message(format!(
            "invalid System32 executable name '{name}'"
        )));
    }

    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let candidate = Path::new(&root).join("System32").join(name);
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(Win32Error::Message(format!(
            "{} was not found under {}",
            name,
            candidate.parent().unwrap_or(Path::new("")).display()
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
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Start `program` so it outlives this process, and return its id.
///
/// The updater replaces the running binaries, so it must survive RBU exiting and
/// must never inherit RBU's console.
pub fn spawn_detached(program: &Path, arguments: &[&std::ffi::OsStr]) -> Result<u32, Win32Error> {
    use std::os::windows::process::CommandExt;

    let mut command = std::process::Command::new(program);
    command
        .args(arguments)
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    Ok(command.spawn()?.id())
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
    fn system32_executable_stays_under_system32() {
        let resolved = system32_executable("cmd.exe").expect("cmd.exe should resolve");
        let root = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32");
        assert!(resolved.starts_with(&root));
        assert!(resolved.is_file());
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
