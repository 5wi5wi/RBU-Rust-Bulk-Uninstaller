//! Process execution ports used by the uninstall queue.
//!
//! All operating-system work lives behind these traits so the queue can be
//! tested without spawning anything.

use std::path::Path;
use std::time::Duration;

use crate::command::CommandSpec;

/// Failure from the process layer.
#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    #[error("{0}")]
    Message(String),
    #[error("process launch failed: {0}")]
    Launch(String),
    #[error("process wait failed: {0}")]
    Wait(String),
    #[error("process termination failed: {0}")]
    Terminate(String),
    #[error("locking process scan failed: {0}")]
    Locks(String),
    #[error("restore point failed: {0}")]
    Restore(String),
    #[error("AppX removal failed: {0}")]
    Appx(String),
}

impl RunnerError {
    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn launch(message: impl Into<String>) -> Self {
        Self::Launch(message.into())
    }

    pub fn wait(message: impl Into<String>) -> Self {
        Self::Wait(message.into())
    }

    pub fn terminate(message: impl Into<String>) -> Self {
        Self::Terminate(message.into())
    }

    pub fn locks(message: impl Into<String>) -> Self {
        Self::Locks(message.into())
    }

    pub fn restore(message: impl Into<String>) -> Self {
        Self::Restore(message.into())
    }

    pub fn appx(message: impl Into<String>) -> Self {
        Self::Appx(message.into())
    }
}

/// Outcome of waiting for a launched process and its job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessOutcome {
    Exited(i32),
    TimedOut,
}

/// A process that has been launched and assigned to a job object.
pub trait RunningProcess: Send {
    fn id(&self) -> u32;
    fn wait(&mut self, timeout: Duration) -> Result<ProcessOutcome, RunnerError>;
    fn terminate(&mut self) -> Result<(), RunnerError>;
}

/// Launches a command with its children tracked as one unit.
pub trait ProcessLauncher: Send + Sync {
    fn launch(&self, command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError>;
}

/// A process holding files in an installation directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockingProcess {
    pub pid: u32,
    pub name: String,
}

/// Finds and terminates processes that lock an installation directory.
pub trait ProcessControl: Send + Sync {
    fn find_locking(&self, path: &Path) -> Result<Vec<LockingProcess>, RunnerError>;
    fn terminate(&self, pid: u32) -> Result<(), RunnerError>;
}

/// Delay abstraction so retry timing is deterministic in tests.
pub trait Sleeper: Send + Sync {
    fn sleep(&self, duration: Duration);
}

/// Real thread sleep used by the CLI and GUI.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemSleeper;

impl Sleeper for SystemSleeper {
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// Removes an AppX/MSIX package by full package name.
pub trait AppxRemover: Send + Sync {
    fn remove(&self, package_full_name: &str) -> Result<(), RunnerError>;
}
