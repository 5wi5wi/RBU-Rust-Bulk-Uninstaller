//! Evidence scoring and content caps.

use std::path::Path;

use crate::model::AppEntry;
use crate::ports::{FileSystem, RegistryKey};
use crate::safety::{ConfidenceLevel, PathRole, RegistryRole, SafetyAssessment};
use crate::util::{normalize_name_key, normalize_path_key, path_is_within};

const USER_DATA_EXTENSIONS: &[&str] = &[
    "doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf", "sqlite", "sqlite3", "db", "save", "json",
    "psd", "odt", "ods", "odp",
];

pub fn score_path(
    app: &AppEntry,
    path: &Path,
    role: &PathRole,
    _remaining: &[AppEntry],
) -> SafetyAssessment {
    let key = normalize_path_key(path);
    let install = app
        .install_location
        .as_deref()
        .map(normalize_path_key)
        .unwrap_or_default();
    let leaf = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(normalize_name_key)
        .unwrap_or_default();
    let app_name = normalize_name_key(&app.display_name);
    let publisher = app
        .publisher
        .as_deref()
        .map(normalize_name_key)
        .unwrap_or_default();

    let (level, reason) = match role {
        PathRole::InstallDirectory => {
            if !install.is_empty() && key == install {
                (
                    ConfidenceLevel::VeryGood,
                    "exact install location of removed app",
                )
            } else {
                (
                    ConfidenceLevel::Questionable,
                    "install directory does not exactly match the removed app",
                )
            }
        }
        PathRole::PublisherDirectory => (
            ConfidenceLevel::Good,
            "empty publisher folder after removing the app subfolder",
        ),
        PathRole::AppDataDirectory => {
            if leaf == app_name || (!publisher.is_empty() && leaf == publisher) {
                (
                    ConfidenceLevel::Good,
                    "app data folder name matches the removed app or publisher",
                )
            } else {
                (
                    ConfidenceLevel::Questionable,
                    "app data folder name only partially matches the removed app",
                )
            }
        }
        PathRole::Shortcut { target } => {
            let inside_install = target
                .as_deref()
                .map(normalize_path_key)
                .zip((!install.is_empty()).then_some(install.clone()))
                .is_some_and(|(target, install)| path_is_within(&target, &install));
            if inside_install {
                (
                    ConfidenceLevel::Good,
                    "shortcut target is inside the removed install location",
                )
            } else {
                (
                    ConfidenceLevel::Questionable,
                    "shortcut target is not provably inside the removed install location",
                )
            }
        }
        PathRole::Other => (ConfidenceLevel::Questionable, "path requires manual review"),
    };

    SafetyAssessment {
        level,
        hard_blocked: false,
        reasons: vec![reason.into()],
    }
}

pub fn score_registry(app: &AppEntry, key: &RegistryKey, role: RegistryRole) -> SafetyAssessment {
    let (level, reason) = match role {
        RegistryRole::UninstallKey if app.registry_key.as_ref() == Some(key) => (
            ConfidenceLevel::VeryGood,
            "exact uninstall registry key of removed app",
        ),
        RegistryRole::UninstallKey => (
            ConfidenceLevel::Questionable,
            "uninstall key does not exactly match the removed app",
        ),
        RegistryRole::AppKey => (
            ConfidenceLevel::Good,
            "registry key name matches the removed app",
        ),
        RegistryRole::Other => (
            ConfidenceLevel::Questionable,
            "registry key requires manual review",
        ),
    };
    SafetyAssessment {
        level,
        hard_blocked: false,
        reasons: vec![reason.into()],
    }
}

/// Cap trust when a candidate contains user data or foreign binaries.
pub fn content_risk(
    fs: &dyn FileSystem,
    path: &Path,
    role: &PathRole,
) -> Option<(ConfidenceLevel, String)> {
    let mut risk = ContentRisk::default();
    inspect(fs, path, role, 0, &mut risk);
    if risk.foreign_binary {
        return Some((
            ConfidenceLevel::Bad,
            "tree contains .dll or .sys outside the app's own install directory".into(),
        ));
    }
    if risk.user_data {
        return Some((
            ConfidenceLevel::Questionable,
            "tree contains likely user-created data files".into(),
        ));
    }
    None
}

#[derive(Default)]
struct ContentRisk {
    user_data: bool,
    foreign_binary: bool,
}

fn inspect(
    fs: &dyn FileSystem,
    path: &Path,
    role: &PathRole,
    depth: usize,
    risk: &mut ContentRisk,
) {
    if depth >= 8 || risk.foreign_binary {
        return;
    }
    if !fs.is_dir(path) {
        inspect_entry(path, role, risk);
        return;
    }

    let Ok(entries) = fs.read_dir(path) else {
        return;
    };
    if entries.len() > 10_000 {
        risk.foreign_binary = true;
        return;
    }
    for entry in entries {
        if fs.is_reparse_point(&entry.path) {
            continue;
        }
        if entry.is_dir {
            inspect(fs, &entry.path, role, depth + 1, risk);
        } else {
            inspect_entry(&entry.path, role, risk);
        }
    }
}

fn inspect_entry(path: &Path, role: &PathRole, risk: &mut ContentRisk) {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if USER_DATA_EXTENSIONS.contains(&extension.as_str())
        && !matches!(role, PathRole::Shortcut { .. })
    {
        risk.user_data = true;
    }
    if matches!(extension.as_str(), "dll" | "sys") && !matches!(role, PathRole::InstallDirectory) {
        risk.foreign_binary = true;
    }
}
