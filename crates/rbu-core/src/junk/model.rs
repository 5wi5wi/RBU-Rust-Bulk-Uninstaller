//! Leftover candidate model.

use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::ports::RegistryKey;
use crate::safety::ConfidenceLevel;

/// How broadly the leftover scanner looks for removed-app traces.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum JunkScanDepth {
    /// Exact install directory and exact uninstall/software registry keys only.
    Safe,
    /// The existing RBU coverage: AppData, shortcuts, tasks, publisher folders.
    #[default]
    Moderate,
    /// Moderate plus Common Files, shell folders and saved-game locations.
    Advanced,
}

impl JunkScanDepth {
    pub fn label(self) -> &'static str {
        match self {
            Self::Safe => "Safe",
            Self::Moderate => "Moderate",
            Self::Advanced => "Advanced",
        }
    }
}

impl std::fmt::Display for JunkScanDepth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Safe => "safe",
            Self::Moderate => "moderate",
            Self::Advanced => "advanced",
        })
    }
}

impl FromStr for JunkScanDepth {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "safe" => Ok(Self::Safe),
            "moderate" => Ok(Self::Moderate),
            "advanced" => Ok(Self::Advanced),
            _ => Err(format!(
                "unknown junk scan depth '{value}'; expected safe, moderate, or advanced"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JunkKind {
    InstallDirectory,
    PublisherDirectory,
    AppDataDirectory,
    StartMenuShortcut,
    DesktopShortcut,
    UninstallRegistryKey,
    AppRegistryKey,
    EmptyRegistryKey,
    RegisteredApplication,
    TaskFolder,
    ScheduledTask,
    Service,
    CommonFilesDirectory,
    StartMenuFolder,
    DesktopFolder,
    QuickLaunchFolder,
    SendToFolder,
    QuickLaunchShortcut,
    SendToShortcut,
    GameDataDirectory,
}

impl JunkKind {
    pub fn tag(self) -> &'static str {
        match self {
            Self::InstallDirectory => "install",
            Self::PublisherDirectory => "publisher",
            Self::AppDataDirectory => "appdata",
            Self::StartMenuShortcut => "start-menu",
            Self::DesktopShortcut => "desktop",
            Self::UninstallRegistryKey => "uninstall-key",
            Self::AppRegistryKey => "app-key",
            Self::EmptyRegistryKey => "empty-key",
            Self::RegisteredApplication => "registered-app",
            Self::TaskFolder => "task-folder",
            Self::ScheduledTask => "task",
            Self::Service => "service",
            Self::CommonFilesDirectory => "common-files",
            Self::StartMenuFolder => "start-menu-folder",
            Self::DesktopFolder => "desktop-folder",
            Self::QuickLaunchFolder => "quick-launch-folder",
            Self::SendToFolder => "send-to-folder",
            Self::QuickLaunchShortcut => "quick-launch-shortcut",
            Self::SendToShortcut => "send-to-shortcut",
            Self::GameDataDirectory => "game-data",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::InstallDirectory => "install directory",
            Self::PublisherDirectory => "publisher folder",
            Self::AppDataDirectory => "application data",
            Self::StartMenuShortcut => "Start Menu shortcut",
            Self::DesktopShortcut => "desktop shortcut",
            Self::UninstallRegistryKey => "uninstall registry key",
            Self::AppRegistryKey => "application registry key",
            Self::EmptyRegistryKey => "empty registry key",
            Self::RegisteredApplication => "stale registry value",
            Self::TaskFolder => "empty Task Scheduler folder",
            Self::ScheduledTask => "scheduled task",
            Self::Service => "Windows service",
            Self::CommonFilesDirectory => "Common Files folder",
            Self::StartMenuFolder => "Start Menu folder",
            Self::DesktopFolder => "desktop folder",
            Self::QuickLaunchFolder => "Quick Launch folder",
            Self::SendToFolder => "Send To folder",
            Self::QuickLaunchShortcut => "Quick Launch shortcut",
            Self::SendToShortcut => "Send To shortcut",
            Self::GameDataDirectory => "saved-game data",
        }
    }

    pub fn is_registry(self) -> bool {
        matches!(
            self,
            Self::UninstallRegistryKey
                | Self::AppRegistryKey
                | Self::EmptyRegistryKey
                | Self::RegisteredApplication
        )
    }

    pub fn is_manual_only(self) -> bool {
        matches!(self, Self::ScheduledTask | Self::Service)
    }

    pub fn is_advanced_only(self) -> bool {
        matches!(
            self,
            Self::CommonFilesDirectory
                | Self::StartMenuFolder
                | Self::DesktopFolder
                | Self::QuickLaunchFolder
                | Self::SendToFolder
                | Self::QuickLaunchShortcut
                | Self::SendToShortcut
                | Self::GameDataDirectory
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JunkCandidate {
    pub id: String,
    pub app_ids: Vec<String>,
    pub kind: JunkKind,
    pub path: Option<PathBuf>,
    /// Live review evidence only. Never treat a shared registration as a tree.
    #[serde(skip)]
    pub registration: Option<super::Registration>,
    /// Strict curated-registry provenance for leaf keys and value roots.
    #[serde(skip)]
    pub curated: Option<crate::safety::CuratedRegistryEvidence>,
    pub registry_key: Option<RegistryKey>,
    pub target: Option<PathBuf>,
    pub display: String,
    pub size_bytes: Option<u64>,
    /// Absent when a safety limit prevented a complete walk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<u64>,
    /// In-memory scan snapshot only. Never serialize personal filenames or use them for deletion.
    #[serde(skip)]
    pub contents: Option<std::sync::Arc<crate::safety::FolderPreview>>,
    pub confidence: ConfidenceLevel,
    /// The concrete evidence that tied this candidate to the removed app.
    /// Always serialized, including empty strings for legacy fixtures.
    #[serde(default)]
    pub match_reason: String,
    /// Exact provenance proven by the scanner. Only an exact, exclusive match
    /// may be checked automatically; confidence alone is never enough.
    #[serde(default)]
    pub exact_auto_select: bool,
    /// The safety engine rejected the path/key itself (system/shared/protected),
    /// not merely its content confidence. Hard-blocked candidates are never
    /// selectable, even after the user unlocks risky items.
    #[serde(default)]
    pub hard_blocked: bool,
    pub reasons: Vec<String>,
    pub selected_by_default: bool,
    /// Settings and saved data require explicit selection in the review UI.
    #[serde(default)]
    pub requires_review: bool,
    /// Public launchers can be used by other Windows accounts.
    #[serde(skip)]
    pub public_launcher: bool,
    pub manual_only: bool,
    pub reparse_point: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JunkFailure {
    pub label: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ScanWarningReason>,
}

impl JunkFailure {
    pub fn new(label: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            message: message.into(),
            scope: None,
            reason: None,
        }
    }

    pub fn warning(
        scope: impl Into<String>,
        location: impl Into<String>,
        reason: ScanWarningReason,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            label: location.into(),
            message: detail.into(),
            scope: Some(scope.into()),
            reason: Some(reason),
        }
    }

    pub fn requires_administrator(&self) -> bool {
        matches!(self.reason, Some(ScanWarningReason::RequiresAdministrator))
            || (matches!(self.reason, Some(ScanWarningReason::AccessDenied))
                && self
                    .scope
                    .as_deref()
                    .is_some_and(|scope| scope.contains("Machine")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanWarningReason {
    RequiresAdministrator,
    AccessDenied,
    IoError,
    Timeout,
    ReparsePoint,
    Changed,
    Other,
}

impl ScanWarningReason {
    pub fn from_io(error: &std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::PermissionDenied => Self::AccessDenied,
            std::io::ErrorKind::TimedOut => Self::Timeout,
            _ => Self::IoError,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RequiresAdministrator => "requires administrator",
            Self::AccessDenied => "access denied",
            Self::IoError => "I/O error",
            Self::Timeout => "timed out",
            Self::ReparsePoint => "redirected folder skipped",
            Self::Changed => "changed during scan",
            Self::Other => "scan failed",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JunkReport {
    pub candidates: Vec<JunkCandidate>,
    pub failures: Vec<JunkFailure>,
}
