//! Registry candidate discovery.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::junk::model::{JunkFailure, JunkKind, JunkScanDepth, ScanWarningReason};
use crate::junk::paths::name_variants;
use crate::model::AppEntry;
use crate::ports::{RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryView};
use crate::safety::RegistryRole;
use crate::util::{
    exe_path_from_command, expand_env_vars, is_publisher_name, normalize_name_key,
    normalize_path_key, path_is_within,
};

pub(super) struct ScannedRegistry {
    pub app_index: usize,
    pub key: RegistryKey,
    pub kind: JunkKind,
    pub role: RegistryRole,
    pub target: Option<PathBuf>,
    pub exact: bool,
    pub match_reason: String,
}

pub(super) fn collect(
    reader: &dyn RegistryReader,
    apps: &[AppEntry],
    failures: &mut Vec<JunkFailure>,
    depth: JunkScanDepth,
) -> Vec<ScannedRegistry> {
    // Depth seam: Safe returns only the exact uninstall key and exact direct
    // software key. Curated exact-path roots for Moderate/Advanced hook in here.
    // Read the four Software roots once and match every removed app against
    // that snapshot, instead of enumerating all subkeys once per app.
    let roots = RegistryRootsSnapshot::capture(reader);
    let mut publisher_children: HashMap<(usize, String), Vec<(String, RegistryKey)>> =
        HashMap::new();
    let mut found = Vec::new();
    for (app_index, app) in apps.iter().enumerate() {
        if let Some(key) = &app.registry_key {
            match reader.key_exists(key) {
                Ok(true) => found.push(ScannedRegistry {
                    app_index,
                    key: key.clone(),
                    kind: JunkKind::UninstallRegistryKey,
                    role: RegistryRole::UninstallKey,
                    target: None,
                    exact: true,
                    match_reason: format!("Exact uninstall registry key of {}.", app.display_name),
                }),
                Ok(false) => {}
                Err(error) => failures.push(JunkFailure::warning(
                    registry_scope(key.hive),
                    key.path.clone(),
                    registry_reason(&error),
                    error.to_string(),
                )),
            }
        }
        collect_app_keys(
            reader,
            app,
            app_index,
            &roots,
            &mut publisher_children,
            &mut found,
            depth == JunkScanDepth::Safe,
        );
    }
    found.retain(|scanned| {
        if scanned.kind != JunkKind::AppRegistryKey
            || !crate::safety::is_direct_software_child(&scanned.key.path)
        {
            return true;
        }
        match key_is_empty(reader, &scanned.key) {
            Ok(true) => true,
            Ok(false) => false,
            Err(error) => {
                failures.push(JunkFailure::warning(
                    registry_scope(scanned.key.hive),
                    scanned.key.path.clone(),
                    registry_reason(&error),
                    error.to_string(),
                ));
                false
            }
        }
    });
    found
}

/// A direct `Software\<app>` child can only be removed by `delete_empty_key`,
/// so discovery offers it only while it has no values and no subkeys.
pub(super) fn key_is_empty(
    reader: &dyn RegistryReader,
    key: &RegistryKey,
) -> Result<bool, RegistryError> {
    if !reader.subkeys(key)?.is_empty() {
        return Ok(false);
    }
    Ok(reader.values(key)?.is_empty())
}

struct AppKeyRoot {
    children: Vec<(String, RegistryKey)>,
}

struct RegistryRootsSnapshot {
    roots: Vec<AppKeyRoot>,
}

impl RegistryRootsSnapshot {
    fn capture(reader: &dyn RegistryReader) -> Self {
        let roots = [
            (RegistryHive::Hkcu, r"Software"),
            (RegistryHive::Hklm, r"Software"),
            (RegistryHive::Hklm, r"Software\WOW6432Node"),
            (RegistryHive::Hkcu, r"Software\WOW6432Node"),
        ];
        let roots = roots
            .into_iter()
            .map(|(hive, root)| {
                let root_key = RegistryKey::new(hive, RegistryView::Native64, root);
                let children = reader
                    .subkeys(&root_key)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|child| {
                        let key = root_key.child(&child);
                        (normalize_name_key(&child), key)
                    })
                    .collect();
                AppKeyRoot { children }
            })
            .collect();
        Self { roots }
    }
}

fn collect_app_keys(
    reader: &dyn RegistryReader,
    app: &AppEntry,
    app_index: usize,
    roots: &RegistryRootsSnapshot,
    publisher_children: &mut HashMap<(usize, String), Vec<(String, RegistryKey)>>,
    found: &mut Vec<ScannedRegistry>,
    exact_only: bool,
) {
    let variants = name_variants(app);
    let publisher = app.publisher.as_deref().map(normalize_name_key);
    let exact_name = normalize_name_key(&app.display_name);
    for (root_index, root) in roots.roots.iter().enumerate() {
        for (child_name, child_key) in &root.children {
            if exact_only {
                if child_name == &exact_name {
                    found.push(ScannedRegistry {
                        app_index,
                        key: child_key.clone(),
                        kind: JunkKind::AppRegistryKey,
                        role: RegistryRole::AppKey,
                        target: None,
                        exact: true,
                        match_reason: format!(
                            "Exact software registry key named after {}.",
                            app.display_name
                        ),
                    });
                }
                continue;
            }
            if publisher
                .as_deref()
                .is_some_and(|publisher| is_publisher_name(child_name, publisher))
            {
                // Expand a publisher key once even when several apps share it.
                let grandchildren = publisher_children
                    .entry((root_index, child_name.clone()))
                    .or_insert_with(|| {
                        reader
                            .subkeys(child_key)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|grandchild| {
                                let key = child_key.child(&grandchild);
                                (normalize_name_key(&grandchild), key)
                            })
                            .collect()
                    });
                for (grandchild_name, grandchild_key) in grandchildren.iter() {
                    if variants.contains(grandchild_name) {
                        found.push(ScannedRegistry {
                            app_index,
                            key: grandchild_key.clone(),
                            kind: JunkKind::AppRegistryKey,
                            role: RegistryRole::AppKey,
                            target: None,
                            exact: false,
                            match_reason: format!(
                                "Registry key under publisher {} matches {}.",
                                app.publisher.as_deref().unwrap_or_default(),
                                app.display_name
                            ),
                        });
                    }
                }
                continue;
            }
            if variants.contains(child_name) {
                let exact = child_name == &exact_name;
                found.push(ScannedRegistry {
                    app_index,
                    key: child_key.clone(),
                    kind: JunkKind::AppRegistryKey,
                    role: RegistryRole::AppKey,
                    target: None,
                    exact,
                    match_reason: if exact {
                        format!(
                            "Exact software registry key named after {}.",
                            app.display_name
                        )
                    } else {
                        format!("Software registry key name matches {}.", app.display_name)
                    },
                });
            }
        }
    }
}

pub(super) fn collect_services(
    reader: &dyn RegistryReader,
    apps: &[AppEntry],
    failures: &mut Vec<JunkFailure>,
) -> Vec<ScannedRegistry> {
    let root = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SYSTEM\CurrentControlSet\Services",
    );
    let services = match reader.subkeys(&root) {
        Ok(services) => services,
        Err(error) if error.is_access_denied() => Vec::new(),
        Err(error) => {
            failures.push(JunkFailure::warning(
                registry_scope(RegistryHive::Hklm),
                "services",
                registry_reason(&error),
                error.to_string(),
            ));
            Vec::new()
        }
    };
    let mut found = Vec::new();
    for service in services {
        let key = root.child(&service);
        let Ok(values) = reader.values(&key) else {
            continue;
        };
        let Some(image) = values
            .iter()
            .find(|value| value.name.eq_ignore_ascii_case("ImagePath"))
            .and_then(|value| value.as_str())
        else {
            continue;
        };
        let expanded = expand_env_vars(image.trim());
        let Some(exe) = exe_path_from_command(&expanded) else {
            continue;
        };
        let target = exe;
        for (app_index, app) in apps.iter().enumerate() {
            let Some(install) = &app.install_location else {
                continue;
            };
            if path_is_within(&normalize_path_key(&target), &normalize_path_key(install)) {
                found.push(ScannedRegistry {
                    app_index,
                    key: key.clone(),
                    kind: JunkKind::Service,
                    role: RegistryRole::Other,
                    target: Some(target.clone()),
                    exact: false,
                    match_reason: format!(
                        "Service image path is inside {}'s install folder.",
                        app.display_name
                    ),
                });
                break;
            }
        }
    }
    found
}

fn registry_scope(hive: RegistryHive) -> String {
    match hive {
        RegistryHive::Hklm => "Registry (Machine)".into(),
        RegistryHive::Hkcu => "Registry (User)".into(),
    }
}

fn registry_reason(error: &crate::ports::RegistryError) -> ScanWarningReason {
    if error.is_access_denied() {
        ScanWarningReason::AccessDenied
    } else {
        ScanWarningReason::IoError
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use crate::ports::{RegistryValue, RegistryValueKind};
    use crate::test_support::{string_value, MockRegistry};

    fn app() -> AppEntry {
        let mut app = AppEntry::new("a", "Acme Editor", AppSource::Registry);
        app.publisher = Some("Acme".into());
        app.registry_key = Some(RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AcmeEditor",
        ));
        app
    }

    #[test]
    fn finds_exact_uninstall_and_publisher_app_keys() {
        let app = app();
        let uninstall = app.registry_key.clone().unwrap();
        let publisher =
            RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let app_key = publisher.child("Acme Editor");
        let registry = MockRegistry::new()
            .with_key(app_key.clone(), vec![])
            .with_key(uninstall.clone(), vec![])
            .with_key(publisher, vec![]);
        let mut failures = Vec::new();
        let found = collect(&registry, &[app], &mut failures, JunkScanDepth::Moderate);
        let keys: Vec<_> = found
            .iter()
            .map(|candidate| candidate.key.clone())
            .collect();
        assert!(keys.contains(&uninstall));
        assert!(keys.contains(&app_key));
        assert!(failures.is_empty());
    }

    #[test]
    fn direct_software_child_candidates_must_be_empty() {
        let mut app = AppEntry::new("a", "Acme Editor", AppSource::Registry);
        app.publisher = None;
        let key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Acme Editor",
        );
        let empty = MockRegistry::new().with_key(key.clone(), vec![]);
        let mut failures = Vec::new();
        let found = collect(
            &empty,
            std::slice::from_ref(&app),
            &mut failures,
            JunkScanDepth::Moderate,
        );
        assert!(failures.is_empty());
        assert!(found.iter().any(|candidate| candidate.key == key));

        let with_value =
            MockRegistry::new().with_key(key.clone(), vec![string_value("Setting", "1")]);
        let found = collect(
            &with_value,
            std::slice::from_ref(&app),
            &mut Vec::new(),
            JunkScanDepth::Moderate,
        );
        assert!(
            !found.iter().any(|candidate| candidate.key == key),
            "a direct Software key with values must not be offered"
        );

        let with_child = MockRegistry::new()
            .with_key(key.clone(), vec![])
            .with_key(key.child("Child"), vec![]);
        let found = collect(
            &with_child,
            std::slice::from_ref(&app),
            &mut Vec::new(),
            JunkScanDepth::Moderate,
        );
        assert!(
            !found.iter().any(|candidate| candidate.key == key),
            "a direct Software key with subkeys must not be offered"
        );
    }

    #[test]
    fn finds_services_pointing_inside_install_location() {
        let temp = tempfile::TempDir::new().unwrap();
        let install = temp.path().join(r"Program Files\Acme");
        let mut app = AppEntry::new("a", "Acme", AppSource::Registry);
        app.install_location = Some(install.clone());
        let root = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SYSTEM\CurrentControlSet\Services",
        );
        let service = root.child("AcmeSvc");
        let registry = MockRegistry::new()
            .with_key(
                service.clone(),
                vec![RegistryValue::new(
                    "ImagePath",
                    RegistryValueKind::ExpandString,
                    crate::ports::RegistryData::String(format!(
                        "\"{}\\acme.exe\" /service",
                        install.display()
                    )),
                )],
            )
            .with_key(root, vec![]);
        let mut failures = Vec::new();
        let found = collect_services(&registry, &[app], &mut failures);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, service);
    }

    #[test]
    fn helper_string_value_is_available() {
        let value = string_value("DisplayName", "Acme");
        assert_eq!(
            value.data,
            crate::ports::RegistryData::String("Acme".into())
        );
    }
}
