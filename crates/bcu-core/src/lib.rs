//! Engine and domain layer for bcu-rs.
//!
//! This crate contains no platform-specific code. All operating-system access
//! is expressed through the traits in [`ports`] and implemented by `bcu-win32`.

pub mod dedupe;
pub mod engine;
pub mod error;
pub mod model;
pub mod paths;
pub mod ports;
pub mod providers;
pub mod signature;
pub mod util;

#[cfg(test)]
pub(crate) mod test_support;

pub use engine::{DiscoveryEngine, DiscoveryOptions};
pub use error::ProviderError;
pub use model::{
    AppEntry, AppSource, Architecture, CertificateStatus, DiscoveryReport, InstallerType,
    ProviderFailure,
};
pub use paths::SystemPaths;
pub use ports::{
    AppProvider, AppxPackageInfo, AppxPackageSource, DirEntryInfo, ElevationError,
    ElevationService, FileSystem, MsiProduct, MsiProductSource, RealFileSystem, RegistryData,
    RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryValueKind,
    RegistryView, RestorePointError, RestorePointService, SignatureVerifier,
};
