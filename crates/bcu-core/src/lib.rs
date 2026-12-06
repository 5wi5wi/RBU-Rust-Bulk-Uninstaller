//! Engine and domain layer for bcu-rs.
//!
//! This crate contains no platform-specific code. All operating-system access
//! is expressed through the traits in [`ports`] and implemented by `bcu-win32`.

pub mod command;
pub mod dedupe;
pub mod engine;
pub mod error;
pub mod heuristics;
pub mod model;
pub mod paths;
pub mod ports;
pub mod providers;
pub mod runner;
pub mod signature;
pub mod util;

#[cfg(test)]
pub(crate) mod test_support;

pub use command::{parse_command, quote_argument, CommandArgument, CommandSpec, ParsedCommand};
pub use engine::{DiscoveryEngine, DiscoveryOptions};
pub use error::ProviderError;
pub use heuristics::InstallerHeuristics;
pub use model::{
    AppEntry, AppSource, Architecture, CertificateStatus, DiscoveryReport, InstallerType,
    ProviderFailure, QuietSupport,
};
pub use paths::SystemPaths;
pub use ports::{
    AppProvider, AppxPackageInfo, AppxPackageSource, DirEntryInfo, ElevationError,
    ElevationService, FileSystem, MsiProduct, MsiProductSource, RealFileSystem, RegistryData,
    RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryValueKind,
    RegistryView, RestorePointError, RestorePointService, SignatureVerifier,
};
pub use runner::{
    AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, ProcessOutcome, QueueControl,
    QueueEvent, QueueEvents, QueueItemStatus, QueueResult, QueueSummary, RunnerDeps, RunnerError,
    RunningProcess, Sleeper, SystemSleeper, UninstallOptions, UninstallQueue,
};
