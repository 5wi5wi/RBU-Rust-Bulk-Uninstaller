use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::Date;

use crate::ports::RegistryKey;
use crate::util::{
    exe_path_from_command, expand_env_vars, extract_drive_letter, normalize_path_key,
};

/// Default recursion depth for user-configured portable folders.
pub const PORTABLE_DEFAULT_DEPTH: u8 = 2;
/// Largest accepted recursion depth for user-configured portable folders.
pub const PORTABLE_MAX_DEPTH: u8 = 5;

fn default_portable_depth() -> u8 {
    PORTABLE_DEFAULT_DEPTH
}

/// One user-configured portable folder root.
///
/// Legacy `gui-state.json` stored bare path strings. Deserialization accepts
/// both forms; serialization always writes the object form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PortableFolderConfig {
    pub path: PathBuf,
    pub include_subfolders: bool,
    pub max_depth: u8,
    pub exclusions: Vec<String>,
}

impl PortableFolderConfig {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            include_subfolders: false,
            max_depth: PORTABLE_DEFAULT_DEPTH,
            exclusions: Vec::new(),
        }
    }

    pub fn clamp_depth(mut self) -> Self {
        self.max_depth = self.max_depth.clamp(1, PORTABLE_MAX_DEPTH);
        self
    }
}

impl Default for PortableFolderConfig {
    fn default() -> Self {
        Self::new(PathBuf::new())
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PortableFolderConfigRepr {
    Legacy(PathBuf),
    Config {
        path: PathBuf,
        #[serde(default)]
        include_subfolders: bool,
        #[serde(default = "default_portable_depth")]
        max_depth: u8,
        #[serde(default)]
        exclusions: Vec<String>,
    },
}

impl<'de> Deserialize<'de> for PortableFolderConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(match PortableFolderConfigRepr::deserialize(deserializer)? {
            PortableFolderConfigRepr::Legacy(path) => Self::new(path),
            PortableFolderConfigRepr::Config {
                path,
                include_subfolders,
                max_depth,
                exclusions,
            } => Self {
                path,
                include_subfolders,
                max_depth: max_depth.clamp(1, PORTABLE_MAX_DEPTH),
                exclusions,
            },
        })
    }
}

/// A locally found uninstaller that was never registered with Windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalUninstallerCandidate {
    pub path: PathBuf,
    pub match_reason: String,
    #[serde(default)]
    pub high_confidence: bool,
}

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
    /// Embedded or catalog signature, without a revocation check.
    #[serde(rename = "valid", alias = "valid_offline")]
    Valid,
    #[serde(rename = "valid_with_revocation")]
    ValidWithRevocation,
    Invalid,
    Tampered,
    Unsigned,
    #[default]
    Unchecked,
}

/// Detailed result of checking an executable's Authenticode signature.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignatureInfo {
    pub status: CertificateStatus,
    /// Simple display name of the signing certificate when one was extracted.
    pub signer: Option<String>,
    /// True when verification succeeded through a Windows catalog rather than
    /// an embedded signature.
    pub catalog_signed: bool,
}

impl From<CertificateStatus> for SignatureInfo {
    fn from(status: CertificateStatus) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }
}

impl SignatureInfo {
    /// Drop signer details for statuses that cannot carry them.
    pub fn normalized(mut self) -> Self {
        if matches!(
            self.status,
            CertificateStatus::Unsigned | CertificateStatus::Unchecked
        ) {
            self.signer = None;
            self.catalog_signed = false;
        }
        self
    }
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
    Epic,
    Gog,
    Ea,
    Ubisoft,
    Orphaned,
    WindowsFeature,
    WindowsUpdate,
}

impl AppSource {
    /// Whether this source is a PC game launcher.
    ///
    /// Game entries come from launcher metadata or launcher-owned registry
    /// keys rather than a conventional Windows uninstall entry.
    pub fn is_game(self) -> bool {
        matches!(
            self,
            Self::Steam | Self::Epic | Self::Gog | Self::Ea | Self::Ubisoft
        )
    }

    /// Windows Optional Features and removable OS updates are managed by
    /// Component Based Servicing, not by ordinary uninstaller files.
    pub fn is_windows_component(self) -> bool {
        matches!(self, Self::WindowsFeature | Self::WindowsUpdate)
    }

    /// These sources run `dism.exe`/`wusa.exe`, which require an elevated token.
    pub fn requires_elevation(self) -> bool {
        self.is_windows_component()
    }

    /// Windows owns their servicing store and registry keys, so RBU must never
    /// scan for or delete filesystem/registry leftovers from these entries.
    pub fn skips_leftovers(self) -> bool {
        self.is_windows_component()
    }
}

/// Read-only metadata for one scan. Shared files do not contribute to
/// the private footprint. Category labels are hints, never deletion rules.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskUsage {
    /// Set on cache hits only. The persistent cache stores the timestamp separately.
    #[serde(skip)]
    pub cached_at: Option<u64>,
    pub program: u64,
    pub cache: u64,
    pub data: u64,
    pub shared: u64,
    pub logical: u64,
    pub files: u64,
    pub partial: bool,
}

impl DiskUsage {
    pub fn private(self) -> u64 {
        self.program
            .saturating_add(self.data)
            .saturating_add(self.cache)
            .min(crate::size::MAX_PLAUSIBLE_BYTES)
    }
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub install_date_estimated: bool,
    pub install_location: Option<PathBuf>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub quiet_support: QuietSupport,
    pub estimated_size_bytes: Option<u64>,
    #[serde(skip)]
    pub disk_usage: Option<DiskUsage>,
    pub installer_type: InstallerType,
    pub architecture: Architecture,
    pub is_system_component: bool,
    /// True when any deduplicated member was an MSI registration. Keeps Force
    /// Uninstall blocked even when a visible Burn bundle wins the merge.
    #[serde(default, skip_serializing_if = "is_false")]
    pub msi_registered: bool,
    pub is_orphaned: bool,
    pub certificate_status: CertificateStatus,
    #[serde(default)]
    pub certificate_signer: Option<String>,
    #[serde(default)]
    pub certificate_catalog_signed: bool,
    pub source: AppSource,
    pub display_icon: Option<String>,
    /// Artwork only. Unlike DisplayIcon, this never claims a folder for cleanup.
    #[serde(skip)]
    pub provider_icon: Option<String>,
    pub registry_key: Option<RegistryKey>,
    pub custom_note: Option<String>,
    /// Original provider rows, before grouping and synthesized quiet commands.
    /// Used for ownership and revalidation only. Never accept these from JSON.
    #[serde(skip)]
    pub(crate) originals: Option<std::sync::Arc<[AppEntry]>>,
    /// The one unambiguous high-confidence local uninstaller selected for the
    /// normal uninstall flow. Ambiguous or low-confidence findings stay unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_uninstaller: Option<LocalUninstallerCandidate>,
    /// Every local uninstaller found in the app folder, for review or ambiguity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_uninstaller_candidates: Vec<LocalUninstallerCandidate>,
}

impl AppEntry {
    /// Measured private allocation when available. Preserve the provider's
    /// estimate separately for comparison and as an immediate fallback.
    pub fn footprint_bytes(&self) -> Option<u64> {
        let estimated = self
            .estimated_size_bytes
            .and_then(crate::size::plausible_bytes);
        match self.disk_usage {
            Some(usage)
                if usage.partial
                    && usage.files == 0
                    && usage.private() == 0
                    && usage.logical == 0 =>
            {
                estimated
            }
            Some(usage) if usage.partial => Some(usage.private().max(estimated.unwrap_or(0))),
            Some(usage) => Some(usage.private()),
            None => estimated,
        }
    }

    /// Create an entry with neutral defaults. Providers fill in what they know.
    pub fn new(id: impl Into<String>, display_name: impl Into<String>, source: AppSource) -> Self {
        Self {
            id: id.into(),
            display_name: display_name.into(),
            publisher: None,
            version: None,
            install_date: None,
            install_date_estimated: false,
            install_location: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            quiet_support: QuietSupport::Unknown,
            estimated_size_bytes: None,
            disk_usage: None,
            installer_type: InstallerType::Unknown,
            architecture: Architecture::Neutral,
            is_system_component: false,
            msi_registered: false,
            is_orphaned: false,
            certificate_status: CertificateStatus::Unchecked,
            certificate_signer: None,
            certificate_catalog_signed: false,
            source,
            display_icon: None,
            provider_icon: None,
            registry_key: None,
            custom_note: None,
            originals: None,
            local_uninstaller: None,
            local_uninstaller_candidates: Vec::new(),
        }
    }

    /// Record one detailed Authenticode result, clearing signer details that do
    /// not apply to unsigned or unchecked results.
    pub fn apply_signature_info(&mut self, info: SignatureInfo) {
        let info = info.normalized();
        self.certificate_status = info.status;
        self.certificate_signer = info.signer;
        self.certificate_catalog_signed = info.catalog_signed;
    }
    pub(crate) fn owners(&self) -> &[Self] {
        self.originals
            .as_deref()
            .unwrap_or_else(|| std::slice::from_ref(self))
    }

    /// Compare operation identity, ignoring background size, icon and signature updates.
    pub fn same_target(&self, other: &Self) -> bool {
        self.matches_row(other)
            && self.owners().len() == other.owners().len()
            && self.owners().iter().all(|row| {
                other
                    .owners()
                    .iter()
                    .any(|current| row.matches_row(current))
            })
    }

    pub fn matches_row(&self, other: &Self) -> bool {
        self.local_uninstaller == other.local_uninstaller
            && self.local_uninstaller_candidates == other.local_uninstaller_candidates
            && self.id == other.id
            && self.source == other.source
            && self.display_name == other.display_name
            && self.publisher == other.publisher
            && self.version == other.version
            && self.registry_key == other.registry_key
            && self.install_location == other.install_location
            && self.architecture == other.architecture
            && self.uninstall_string == other.uninstall_string
            && self.quiet_uninstall_string == other.quiet_uninstall_string
            && self.installer_type == other.installer_type
            && self.is_system_component == other.is_system_component
            && self.msi_registered == other.msi_registered
    }

    /// The command RBU would actually run, preferring the silent form.
    ///
    /// On-demand checks (signature, uninstaller digest) use this so an app that
    /// only records a `QuietUninstallString` is still verifiable.
    pub fn uninstaller_command(&self) -> Option<&str> {
        let quiet = self
            .quiet_uninstall_string
            .as_deref()
            .filter(|value| !value.trim().is_empty());
        let normal = self
            .uninstall_string
            .as_deref()
            .filter(|value| !value.trim().is_empty());
        match (quiet, normal) {
            // A launcher URI cannot be executed by RBU's process launcher.
            // Prefer a concrete command when a merge recorded both forms.
            (Some(quiet), Some(normal))
                if crate::util::is_launcher_protocol(quiet)
                    && !crate::util::is_launcher_protocol(normal) =>
            {
                Some(normal)
            }
            (Some(quiet), _) => Some(quiet),
            (None, normal) => normal,
        }
    }

    /// Normalized drive letter the app is installed on.
    ///
    /// `install_location` is authoritative when non-empty. Otherwise falls back
    /// to the display icon and then the uninstaller executable, skipping system
    /// binaries such as `msiexec.exe` and `C:\Windows\System32\...` so an
    /// unknown location is never misattributed to the Windows drive.
    pub fn install_drive(&self) -> Option<char> {
        if let Some(location) = self.install_location.as_deref() {
            let raw = location.to_string_lossy();
            if !raw.trim().is_empty() {
                return extract_drive_letter(&raw);
            }
        }
        if let Some(icon) = self.display_icon.as_deref() {
            if let Some(drive) = display_icon_path(icon).as_deref().and_then(app_path_drive) {
                return Some(drive);
            }
        }
        self.uninstaller_command()
            .and_then(exe_path_from_command)
            .as_deref()
            .and_then(app_path_drive)
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn display_icon_path(icon: &str) -> Option<std::path::PathBuf> {
    let trimmed = icon.trim();
    if trimmed.is_empty() {
        return None;
    }
    let trimmed = trimmed.strip_prefix('@').unwrap_or(trimmed).trim();
    let expanded = expand_env_vars(trimmed);
    if let Some(rest) = expanded.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        let path = rest[..end].trim();
        return (!path.is_empty()).then(|| std::path::PathBuf::from(path));
    }
    let path = match expanded.rsplit_once(',') {
        Some((path, index)) if index.trim().parse::<i32>().is_ok() => path.trim(),
        _ => expanded.trim(),
    };
    (!path.is_empty()).then(|| std::path::PathBuf::from(path))
}

fn app_path_drive(path: &std::path::Path) -> Option<char> {
    let raw = path.to_string_lossy();
    let key = normalize_path_key(path);
    let file_name = key.rsplit('\\').next().unwrap_or_default();
    let is_system_binary = file_name == "msiexec.exe"
        || key.contains("\\windows\\system32\\")
        || key.ends_with("\\windows\\system32")
        || key.contains("\\windows\\syswow64\\")
        || key.ends_with("\\windows\\syswow64");
    (!is_system_binary)
        .then(|| extract_drive_letter(&raw))
        .flatten()
}

pub const DISCOVERY_CANCELLED_PROVIDER: &str = "discovery";
pub const DISCOVERY_CANCELLED_MESSAGE: &str = "Discovery scan cancelled.";

/// Result of a full discovery run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryReport {
    pub apps: Vec<AppEntry>,
    pub failures: Vec<ProviderFailure>,
}

impl DiscoveryReport {
    pub fn cancelled() -> Self {
        Self {
            apps: Vec::new(),
            failures: vec![ProviderFailure {
                provider: DISCOVERY_CANCELLED_PROVIDER.into(),
                message: DISCOVERY_CANCELLED_MESSAGE.into(),
            }],
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.failures.iter().any(|failure| {
            failure.provider == DISCOVERY_CANCELLED_PROVIDER
                && failure.message == DISCOVERY_CANCELLED_MESSAGE
        })
    }

    pub fn check_registry(&self) -> Result<(), String> {
        if self.is_cancelled() {
            return Err(
                "Application scan was cancelled. Rescan Applications before removing entries."
                    .into(),
            );
        }
        if self
            .failures
            .iter()
            .any(|failure| failure.provider == "registry")
        {
            return Err(
                "Registry scan incomplete. Rescan Applications before removing entries.".into(),
            );
        }
        Ok(())
    }

    /// Optional OS components have no application-directory ownership. Treat
    /// unknown sources conservatively and keep the readable rows for display.
    pub fn check_owners(&self) -> Result<(), String> {
        if self.is_cancelled() {
            return Err(
                "Application scan was cancelled. Rescan Applications before cleanup.".into(),
            );
        }
        let missing: Vec<_> = self
            .failures
            .iter()
            .filter(|f| !matches!(f.provider.as_str(), "windows-feature" | "windows-update"))
            .map(|f| f.provider.as_str())
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "Incomplete application inventory ({}). Rescan Applications before cleanup.",
                missing.join(", ")
            ));
        }
        if self.apps.is_empty() {
            return Err(
                "No installed applications could be verified. Rescan Applications before cleanup."
                    .into(),
            );
        }
        Ok(())
    }

    pub fn into_owners(self) -> Result<Vec<AppEntry>, String> {
        self.check_owners()?;
        Ok(self.apps)
    }
}

/// A provider that failed without aborting the rest of discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderFailure {
    pub provider: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_a_real_command_over_a_quiet_launcher_uri() {
        let mut app = AppEntry::new("steam:1", "Game", AppSource::Steam);
        app.quiet_uninstall_string = Some("steam://uninstall/1".into());
        app.uninstall_string = Some(r#""C:\Games\Game\uninstall.exe""#.into());

        assert_eq!(
            app.uninstaller_command(),
            Some(r#""C:\Games\Game\uninstall.exe""#)
        );
    }

    #[test]
    fn keeps_the_quiet_command_when_both_forms_are_real() {
        let mut app = AppEntry::new("reg:1", "Game", AppSource::Registry);
        app.quiet_uninstall_string = Some(r#""C:\Games\Game\uninstall.exe" /S"#.into());
        app.uninstall_string = Some(r#""C:\Games\Game\uninstall.exe""#.into());

        assert_eq!(
            app.uninstaller_command(),
            Some(r#""C:\Games\Game\uninstall.exe" /S"#)
        );
    }

    #[test]
    fn falls_back_to_the_normal_command() {
        let mut app = AppEntry::new("epic:1", "Game", AppSource::Epic);
        app.uninstall_string = Some("com.epicgames.launcher://apps/Game?action=uninstall".into());

        assert_eq!(
            app.uninstaller_command(),
            Some("com.epicgames.launcher://apps/Game?action=uninstall")
        );
    }

    #[test]
    fn identifies_launcher_game_sources() {
        for source in [
            AppSource::Steam,
            AppSource::Epic,
            AppSource::Gog,
            AppSource::Ea,
            AppSource::Ubisoft,
        ] {
            assert!(source.is_game(), "{source:?}");
        }
        assert!(!AppSource::Registry.is_game());
        assert!(!AppSource::Orphaned.is_game());
    }

    #[test]
    fn install_drive_prefers_install_location() {
        let mut app = AppEntry::new("app", "App", AppSource::Registry);
        app.install_location = Some(r"d:\Games\App".into());
        app.uninstall_string = Some(r#""C:\Windows\System32\msiexec.exe" /x {1}"#.into());
        assert_eq!(app.install_drive(), Some('D'));
    }

    #[test]
    fn install_drive_falls_back_to_display_icon_and_uninstaller() {
        let mut icon_app = AppEntry::new("icon", "Icon", AppSource::Registry);
        icon_app.display_icon = Some(r#""E:\Apps\Icon\icon.exe",0"#.into());
        assert_eq!(icon_app.install_drive(), Some('E'));

        let mut resource_icon = AppEntry::new("resource", "Resource", AppSource::Registry);
        resource_icon.display_icon = Some(r"F:\Apps\Resource\app.dll,-101".into());
        assert_eq!(resource_icon.install_drive(), Some('F'));

        let mut uninstaller = AppEntry::new("uninstall", "Uninstall", AppSource::Registry);
        uninstaller.uninstall_string = Some(r#""D:\Apps\Tool\unins000.exe" /S"#.into());
        assert_eq!(uninstaller.install_drive(), Some('D'));

        let mut quoted_icon = AppEntry::new("at-icon", "At icon", AppSource::Registry);
        quoted_icon.display_icon = Some(r#"@G:\Apps\At\app.ico,-3"#.into());
        assert_eq!(quoted_icon.install_drive(), Some('G'));
    }

    #[test]
    fn install_drive_ignores_msiexec_and_system_binary_fallbacks() {
        for command in [
            r"msiexec.exe /x {11111111-1111-1111-1111-111111111111}",
            r"C:\Windows\System32\msiexec.exe /x {11111111-1111-1111-1111-111111111111}",
            r#""C:\Windows\System32\msiexec.exe" /x {11111111-1111-1111-1111-111111111111}"#,
            r"C:\Windows\SysWOW64\rundll32.exe foo.dll,Entry",
        ] {
            let mut app = AppEntry::new("sys", "System", AppSource::Registry);
            app.uninstall_string = Some(command.into());
            assert_eq!(app.install_drive(), None, "{command}");
        }

        let mut icon = AppEntry::new("shell-icon", "Shell icon", AppSource::Registry);
        icon.display_icon = Some(r"C:\Windows\System32\shell32.dll,0".into());
        assert_eq!(icon.install_drive(), None);

        let mut empty = AppEntry::new("empty", "Empty", AppSource::Registry);
        empty.install_location = Some(PathBuf::new());
        empty.display_icon = Some("  ".into());
        empty.uninstall_string = Some("  ".into());
        assert_eq!(empty.install_drive(), None);
    }

    #[test]
    fn install_drive_returns_none_for_unc_and_relative_install_locations() {
        let mut unc = AppEntry::new("unc", "UNC", AppSource::Registry);
        unc.install_location = Some(r"\\server\share\app".into());
        unc.uninstall_string = Some(r"C:\Windows\System32\msiexec.exe".into());
        assert_eq!(unc.install_drive(), None);

        let mut relative = AppEntry::new("relative", "Relative", AppSource::Registry);
        relative.install_location = Some(r"Apps\Local".into());
        assert_eq!(relative.install_drive(), None);
    }

    #[test]
    fn implausible_sizes_never_poison_app_footprints() {
        const CORRUPT: u64 = 3_900_244_274_592_532_899;
        const CEILING: u64 = crate::size::MAX_PLAUSIBLE_BYTES;

        let mut app = AppEntry::new("reg:bo3", "Call of Duty: Black Ops III", AppSource::Steam);
        app.estimated_size_bytes = Some(CORRUPT);
        assert_eq!(app.footprint_bytes(), None);

        app.estimated_size_bytes = Some(CEILING);
        assert_eq!(app.footprint_bytes(), Some(CEILING));

        app.disk_usage = Some(DiskUsage {
            program: CORRUPT,
            ..DiskUsage::default()
        });
        assert_eq!(app.disk_usage.unwrap().private(), CEILING);
        assert_eq!(app.footprint_bytes(), Some(CEILING));

        app.disk_usage = Some(DiskUsage {
            program: 120,
            cache: 80,
            data: 100,
            partial: true,
            ..DiskUsage::default()
        });
        app.estimated_size_bytes = Some(CORRUPT);
        assert_eq!(app.footprint_bytes(), Some(300));
    }

    #[test]
    fn measured_disk_usage_stays_out_of_serialized_json() {
        let mut app = AppEntry::new("reg:bo3", "Call of Duty: Black Ops III", AppSource::Steam);
        app.estimated_size_bytes = Some(120_202_633_974);
        app.disk_usage = Some(DiskUsage {
            program: 3_900_244_274_592_532_899,
            ..DiskUsage::default()
        });

        let value = serde_json::to_value(&app).unwrap();
        assert!(value.get("disk_usage").is_none());
        assert_eq!(value["estimated_size_bytes"], 120_202_633_974u64);
    }

    #[test]
    fn ownership_requires_application_sources_and_original_rows() {
        let mut row = AppEntry::new("a", "Example", AppSource::Registry);
        let mut changed = row.clone();
        changed.quiet_uninstall_string = Some("new.exe /S".into());
        let mut current = row.clone();
        current.originals = Some(std::sync::Arc::from([changed]));
        row.originals = Some(std::sync::Arc::from([row.clone()]));
        assert!(!row.same_target(&current));
        let mut report = DiscoveryReport {
            apps: vec![row],
            failures: vec![ProviderFailure {
                provider: "windows-update".into(),
                message: "offline".into(),
            }],
        };
        assert!(report.check_owners().is_ok());
        assert!(report.check_registry().is_ok());
        report.failures[0].provider = "registry".into();
        assert!(report.check_registry().is_err());
        assert!(report.into_owners().is_err());
    }

    #[test]
    fn signature_details_are_serialized_and_cleared_for_unsigned() {
        let mut app = AppEntry::new("reg:1", "Demo", AppSource::Registry);
        app.apply_signature_info(SignatureInfo {
            status: CertificateStatus::Tampered,
            signer: Some("Contoso Ltd".to_owned()),
            catalog_signed: false,
        });
        let value = serde_json::to_value(&app).unwrap();
        assert_eq!(value["certificate_status"], "tampered");
        assert_eq!(value["certificate_signer"], "Contoso Ltd");
        assert_eq!(value["certificate_catalog_signed"], false);

        app.apply_signature_info(SignatureInfo {
            status: CertificateStatus::Unsigned,
            signer: Some("stale".to_owned()),
            catalog_signed: true,
        });
        let value = serde_json::to_value(&app).unwrap();
        assert_eq!(value["certificate_status"], "unsigned");
        assert!(value["certificate_signer"].is_null());
        assert_eq!(value["certificate_catalog_signed"], false);
    }

    #[test]
    fn portable_folder_config_accepts_legacy_strings_and_defaults_objects() {
        let configs: Vec<PortableFolderConfig> = serde_json::from_str(
            r#"[
                "D:\\Portable",
                {"path":"E:\\Tools\\Portable","include_subfolders":true,"max_depth":9,"exclusions":["Old","Games/Skip"]},
                {"path":"F:\\Apps"},
                {"path":"G:\\Deep","max_depth":0}
            ]"#,
        )
        .unwrap();
        assert_eq!(configs[0].path, PathBuf::from(r"D:\Portable"));
        assert!(!configs[0].include_subfolders);
        assert_eq!(configs[0].max_depth, 2);
        assert!(configs[0].exclusions.is_empty());
        assert!(configs[1].include_subfolders);
        assert_eq!(configs[1].max_depth, 5);
        assert_eq!(configs[1].exclusions, vec!["Old", "Games/Skip"]);
        assert_eq!(configs[2].max_depth, 2);
        assert_eq!(configs[3].max_depth, 1);

        let serialized = serde_json::to_value(&configs[1]).unwrap();
        assert!(serialized.is_object(), "{serialized}");
        assert_eq!(serialized["path"], r"E:\Tools\Portable");
        assert_eq!(serialized["include_subfolders"], true);
        assert_eq!(serialized["max_depth"], 5);
        assert_eq!(serialized["exclusions"][0], "Old");
    }

    #[test]
    fn local_uninstaller_candidate_fields_are_additive_and_optional() {
        let mut app = AppEntry::new("orphan:1", "Portable", AppSource::Orphaned);
        let plain = serde_json::to_value(&app).unwrap();
        assert!(plain.get("local_uninstaller").is_none());
        assert!(plain.get("local_uninstaller_candidates").is_none());
        let roundtrip: AppEntry = serde_json::from_value(plain).unwrap();
        assert_eq!(roundtrip, app);

        let candidate = LocalUninstallerCandidate {
            path: PathBuf::from(r"D:\Portable\App\unins000.exe"),
            match_reason: "Matched Inno Setup pair: unins000.exe + unins000.dat".into(),
            high_confidence: true,
        };
        app.local_uninstaller = Some(candidate.clone());
        app.local_uninstaller_candidates = vec![candidate.clone()];
        let value = serde_json::to_value(&app).unwrap();
        assert_eq!(
            value["local_uninstaller"]["path"],
            r"D:\Portable\App\unins000.exe"
        );
        assert_eq!(value["local_uninstaller"]["high_confidence"], true);
        assert_eq!(
            value["local_uninstaller_candidates"][0]["match_reason"],
            "Matched Inno Setup pair: unins000.exe + unins000.dat"
        );
        let roundtrip: AppEntry = serde_json::from_value(value).unwrap();
        assert_eq!(roundtrip.local_uninstaller, Some(candidate));
    }
}
