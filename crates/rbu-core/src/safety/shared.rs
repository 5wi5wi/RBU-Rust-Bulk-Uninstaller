//! Cross-references against applications that are still installed.

use std::path::Path;

use crate::model::AppEntry;
use crate::ports::RegistryKey;
use crate::safety::PathRole;
use crate::util::{normalize_name_key, normalize_path_key, path_is_within, paths_overlap};

pub fn remaining_path_conflict(
    candidate: &str,
    role: &PathRole,
    remaining: &[AppEntry],
) -> Option<String> {
    let leaf = candidate
        .rsplit('\\')
        .next()
        .map(|leaf| leaf.strip_suffix(".lnk").unwrap_or(leaf))
        .map(normalize_name_key)
        .unwrap_or_default();

    for app in remaining {
        if let Some(location) = &app.install_location {
            let location = normalize_path_key(location);
            if paths_overlap(candidate, &location) {
                return Some(format!(
                    "path overlaps still-installed application {}",
                    app.display_name
                ));
            }
        }
        let name = normalize_name_key(&app.display_name);
        let publisher = app
            .publisher
            .as_deref()
            .map(normalize_name_key)
            .unwrap_or_default();
        let publisher_level = matches!(role, PathRole::PublisherDirectory);
        if !leaf.is_empty()
            && (leaf == name || (publisher_level && !publisher.is_empty() && leaf == publisher))
        {
            return Some(format!(
                "path matches still-installed application {}",
                app.display_name
            ));
        }
    }
    None
}

pub fn remaining_registry_conflict(
    candidate: &RegistryKey,
    remaining: &[AppEntry],
) -> Option<String> {
    let key = normalize_path_key(Path::new(&candidate.path));
    for app in remaining {
        let Some(other) = &app.registry_key else {
            continue;
        };
        if other.hive != candidate.hive || other.view != candidate.view {
            continue;
        }
        let other = normalize_path_key(Path::new(&other.path));
        if path_is_within(&key, &other) || path_is_within(&other, &key) {
            return Some(format!(
                "registry key overlaps still-installed application {}",
                app.display_name
            ));
        }
    }
    None
}
