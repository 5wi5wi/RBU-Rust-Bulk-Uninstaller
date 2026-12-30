//! Process-backed AppX/MSIX package removal.
//!
//! `Remove-AppxPackage` runs inside a kill-on-close Job Object so Abort and
//! Terminate Hung can tear down the whole PowerShell child tree instead of
//! blocking on an uncancellable WinRT call.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rbu_core::command::{CommandArgument, CommandSpec};
use rbu_core::runner::{
    AppxRemover, CancelSignal, CancellationToken, ProcessLauncher, ProcessOutcome, RunnerError,
};

use crate::process::Win32ProcessLauncher;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Removes AppX packages through a job-owned `Remove-AppxPackage` process.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32AppxRemover;

impl Win32AppxRemover {
    pub fn new() -> Self {
        Self
    }

    fn removal_command(package_full_name: &str) -> Result<CommandSpec, RunnerError> {
        if !is_valid_package_full_name(package_full_name) {
            return Err(RunnerError::appx("invalid AppX package full name"));
        }
        let program = crate::process::system32_dir()
            .map(|dir| {
                dir.join("WindowsPowerShell")
                    .join("v1.0")
                    .join("powershell.exe")
            })
            .map_err(|error| RunnerError::appx(error.to_string()))?;
        if !program.is_file() {
            return Err(RunnerError::appx(
                "Windows PowerShell executable was not found in System32",
            ));
        }
        let mut env = BTreeMap::new();
        env.insert("RBU_APPX_PACKAGE".into(), package_full_name.to_owned());
        Ok(CommandSpec {
            program,
            arguments: vec![
                CommandArgument::Raw("-NoLogo".into()),
                CommandArgument::Raw("-NoProfile".into()),
                CommandArgument::Raw("-NonInteractive".into()),
                CommandArgument::Raw("-ExecutionPolicy".into()),
                CommandArgument::Raw("Bypass".into()),
                CommandArgument::Raw("-Command".into()),
                CommandArgument::Quoted(
                    "$ErrorActionPreference = 'Stop'; Remove-AppxPackage -Package $env:RBU_APPX_PACKAGE"
                        .into(),
                ),
            ],
            working_directory: None,
            env,
        })
    }
}

fn is_valid_package_full_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-'))
}

impl AppxRemover for Win32AppxRemover {
    fn remove(&self, package_full_name: &str) -> Result<(), RunnerError> {
        self.remove_with_cancel(
            package_full_name,
            DEFAULT_TIMEOUT,
            &CancellationToken::new(),
            &|| {},
        )
    }

    fn remove_with_cancel(
        &self,
        package_full_name: &str,
        timeout: Duration,
        cancel: &CancellationToken,
        poll: &dyn Fn(),
    ) -> Result<(), RunnerError> {
        let spec = Self::removal_command(package_full_name)?;
        let mut process = Win32ProcessLauncher.launch(&spec)?;
        let started = Instant::now();
        loop {
            poll();
            match cancel.signal() {
                CancelSignal::Aborted => {
                    let _ = process.terminate();
                    return Err(RunnerError::aborted());
                }
                CancelSignal::Terminated => {
                    let _ = process.terminate();
                    return Err(RunnerError::terminated());
                }
                CancelSignal::None => {}
            }
            let elapsed = started.elapsed();
            if elapsed >= timeout {
                let _ = process.terminate();
                return Err(RunnerError::timed_out());
            }
            let slice = POLL_INTERVAL.min(timeout - elapsed);
            match process.wait(slice) {
                Ok(ProcessOutcome::Exited(0)) => {
                    poll();
                    if cancel.is_aborted() {
                        return Err(RunnerError::aborted());
                    }
                    return Ok(());
                }
                Ok(ProcessOutcome::Exited(code)) => {
                    poll();
                    if cancel.is_aborted() {
                        return Err(RunnerError::aborted());
                    }
                    return Err(RunnerError::appx(format!(
                        "Remove-AppxPackage exited with code {code}"
                    )));
                }
                Ok(ProcessOutcome::TimedOut) => {}
                Err(error) => {
                    let _ = process.terminate();
                    return Err(error);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_command_uses_env_var_and_rejects_injection() {
        let cmd = Win32AppxRemover::removal_command("Contoso.App_1.0.0.0_x64__8wekyb3d8bbwe")
            .expect("valid package full name");
        assert_eq!(
            cmd.env.get("RBU_APPX_PACKAGE").map(String::as_str),
            Some("Contoso.App_1.0.0.0_x64__8wekyb3d8bbwe")
        );
        assert!(cmd.command_line().contains("$env:RBU_APPX_PACKAGE"));
        assert!(!cmd.command_line().contains("Contoso.App_1.0.0.0"));

        for bad in [
            "",
            "Pkg\u{2019}; calc.exe #",
            "Pkg'; calc.exe #",
            "Pkg with spaces",
            "Pkg\r\ncalc",
        ] {
            assert!(
                Win32AppxRemover::removal_command(bad).is_err(),
                "{bad:?} must be rejected"
            );
        }
    }
}
