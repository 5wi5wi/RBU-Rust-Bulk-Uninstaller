#![forbid(unsafe_code)]

//! Engine and domain layer for rbu.
//!
//! This crate contains no platform-specific code. All operating-system access
//! is expressed through the traits in [`ports`] and implemented by `rbu-win32`.

pub mod command;
pub mod dead_registry;
pub mod dedupe;
pub mod engine;
pub mod error;
pub mod heuristics;
pub mod junk;
pub mod model;
pub mod paths;
pub mod ports;
pub mod program_files;
pub mod providers;
pub mod runner;
pub mod safety;
pub mod signature;
pub mod startup;
pub mod update;
pub mod util;

#[cfg(test)]
pub(crate) mod test_support;

pub use command::{
    parse_command, quote_argument, resolve_executable, uninstaller_executable, CommandArgument,
    CommandSpec, ParsedCommand,
};
pub use dead_registry::{
    is_dead_registry_entry, remove_dead_registry_entries, requires_elevation,
    DeadRegistryRemovalResult,
};
pub use engine::{DiscoveryEngine, DiscoveryOptions};
pub use error::ProviderError;
pub use heuristics::InstallerHeuristics;
pub use junk::{
    CleanupEngine, CleanupOptions, CleanupReport, CleanupResult, CleanupStatus, JunkCandidate,
    JunkFailure, JunkKind, JunkReport, JunkScanner,
};
pub use model::{
    AppEntry, AppSource, Architecture, CertificateStatus, DiscoveryReport, InstallerType,
    ProviderFailure, QuietSupport,
};
pub use paths::SystemPaths;
pub use ports::{
    AppProvider, AppxPackageInfo, AppxPackageSource, DeleteMode, DirEntryInfo, DirEntryMeta,
    ElevationError, ElevationService, FileRemover, FileSystem, FileWriter, KnownFolder,
    KnownFolderError, KnownFolders, MsiProduct, MsiProductSource, RealFileSystem, RealFileWriter,
    RegistryData, RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue,
    RegistryValueKind, RegistryView, RegistryWriter, RemoveError, RemoveOutcome, RestorePointError,
    RestorePointService, ShortcutError, ShortcutResolver, SignatureVerifier,
};
pub use program_files::{
    ProgramFilesCandidate, ProgramFilesFailure, ProgramFilesReport, ProgramFilesScanner,
};
pub use runner::{
    AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, ProcessOutcome, QueueControl,
    QueueEvent, QueueEvents, QueueItemStatus, QueueResult, QueueSummary, RunnerDeps, RunnerError,
    RunningProcess, Sleeper, SystemSleeper, UninstallOptions, UninstallQueue,
};
pub use safety::{
    CandidateRef, ConfidenceLevel, PathRole, RegistryRole, SafetyAssessment, SafetyEngine,
};
pub use startup::{
    StartupEntry, StartupError, StartupFailure, StartupListing, StartupManager, StartupScope,
    StartupSource, StartupStore,
};
