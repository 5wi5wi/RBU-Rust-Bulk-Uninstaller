//! Cross-references against applications that are still installed.

use std::path::Path;

use crate::model::AppEntry;
use crate::ports::{RegistryHive, RegistryKey, RegistryView};
use crate::safety::PathRole;
use crate::util::{normalize_name_key, normalize_path_key};

/// Pre-normalized view of the apps that stay installed. Built once per engine.
pub struct RemainingIndex {
    apps: Vec<IndexedApp>,
}

struct IndexedApp {
    display_name: String,
    install: Option<String>,
    name: String,
    publisher: String,
    registry: Option<IndexedRegistry>,
}

struct IndexedRegistry {
    hive: RegistryHive,
    view: RegistryView,
    key: String,
}

impl RemainingIndex {
    pub fn new(remaining: &[AppEntry]) -> Self {
        let apps = remaining
            .iter()
            .map(|app| IndexedApp {
                display_name: app.display_name.clone(),
                install: app.install_location.as_deref().map(normalize_path_key),
                name: normalize_name_key(&app.display_name),
                publisher: app
                    .publisher
                    .as_deref()
                    .map(normalize_name_key)
                    .unwrap_or_default(),
                registry: app.registry_key.as_ref().map(|key| IndexedRegistry {
                    hive: key.hive,
                    view: key.view,
                    key: normalize_path_key(Path::new(&key.path)),
                }),
            })
            .collect();
        Self { apps }
    }

    pub fn path_conflict(&self, candidate: &str, role: &PathRole) -> Option<String> {
        let leaf = candidate
            .rsplit('\\')
            .next()
            .map(|leaf| leaf.strip_suffix(".lnk").unwrap_or(leaf))
            .map(normalize_name_key)
            .unwrap_or_default();
        let publisher_level = matches!(role, PathRole::PublisherDirectory);
        for app in &self.apps {
            if let Some(location) = &app.install {
                if overlaps(candidate, location) {
                    return Some(format!(
                        "path overlaps still-installed application {}",
                        app.display_name
                    ));
                }
            }
            if !leaf.is_empty()
                && (leaf == app.name
                    || (publisher_level && !app.publisher.is_empty() && leaf == app.publisher))
            {
                return Some(format!(
                    "path matches still-installed application {}",
                    app.display_name
                ));
            }
        }
        None
    }

    pub fn registry_conflict(&self, candidate: &RegistryKey) -> Option<String> {
        let key = normalize_path_key(Path::new(&candidate.path));
        for app in &self.apps {
            let Some(other) = &app.registry else {
                continue;
            };
            if other.hive != candidate.hive || other.view != candidate.view {
                continue;
            }
            if within(&key, &other.key) || within(&other.key, &key) {
                return Some(format!(
                    "registry key overlaps still-installed application {}",
                    app.display_name
                ));
            }
        }
        None
    }
}

fn overlaps(left: &str, right: &str) -> bool {
    left == right
        || left
            .strip_prefix(right)
            .is_some_and(|rest| rest.starts_with('\\'))
        || right
            .strip_prefix(left)
            .is_some_and(|rest| rest.starts_with('\\'))
}

fn within(path: &str, parent: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('\\'))
}
