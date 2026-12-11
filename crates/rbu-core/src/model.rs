use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::Date;

use crate::ports::RegistryKey;

/// How an application is installed and therefore how it should be uninstalled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallerType {
    Msi,
    InnoSetup,
    Nsis,
    InstallShield,
    Squirrel,
    Burn,
    AppX,
    Steam,
    Scoop,
    Chocolatey,
    Winget,
    Portable,
    #[default]
    Unknown,
}

/// Processor architecture an application is built for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Architecture {
    X64,
    X86,
    Arm64,
    #[default]
    Neutral,
}

/// Result of checking the digital signature of an uninstaller executable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CertificateStatus {
    Valid,
    Invalid,
    Unsigned,
    #[default]
    Unchecked,
}

/// Whether an application can be uninstalled without user interaction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuietSupport {
    Supported,
    Uncertain,
    Unsupported,
    #[default]
    Unknown,
}

/// Provider that discovered an application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppSource {
    Registry,
    Msi,
    AppX,
    Winget,
    Scoop,
    Chocolatey,
    Steam,
    Orphaned,
}

/// A single installed application discovered from one or more sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    /// Stable identifier derived from the owning provider, e.g. `msi:{GUID}`.
    pub id: String,
    pub display_name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_date: Option<Date>,
    pub install_location: Option<PathBuf>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub quiet_support: QuietSupport,
    pub estimated_size_bytes: Option<u64>,
    pub installer_type: InstallerType,
    pub architecture: Architecture,
    pub is_system_component: bool,
    pub is_orphaned: bool,
    pub certificate_status: CertificateStatus,
    pub source: AppSource,
    pub display_icon: Option<String>,
    pub registry_key: Option<RegistryKey>,
    pub custom_note: Option<String>,
}

impl AppEntry {
    /// Create an entry with neutral defaults. Providers fill in what they know.
    pub fn new(id: impl Into<String>, display_name: impl Into<String>, source: AppSource) -> Self {
        Self {
            id: id.into(),
            display_name: display_name.into(),
            publisher: None,
            version: None,
            install_date: None,
            install_location: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            quiet_support: QuietSupport::Unknown,
            estimated_size_bytes: None,
            installer_type: InstallerType::Unknown,
            architecture: Architecture::Neutral,
            is_system_component: false,
            is_orphaned: false,
            certificate_status: CertificateStatus::Unchecked,
            source,
            display_icon: None,
            registry_key: None,
            custom_note: None,
        }
    }

    /// The command RBU would actually run, preferring the silent form.
    ///
    /// On-demand checks (signature, uninstaller digest) use this so an app that
    /// only records a `QuietUninstallString` is still verifiable.
    pub fn uninstaller_command(&self) -> Option<&str> {
        self.quiet_uninstall_string
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                self.uninstall_string
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
            })
    }
}

/// Result of a full discovery run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryReport {
    pub apps: Vec<AppEntry>,
    pub failures: Vec<ProviderFailure>,
}

/// A provider that failed without aborting the rest of discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderFailure {
    pub provider: String,
    pub message: String,
}
