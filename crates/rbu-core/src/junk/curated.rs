//! Snapshot-based scanning of the curated deep registry roots.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::{JunkFailure, JunkKind, JunkScanDepth, Registration, ScanWarningReason};
use crate::model::AppEntry;
use crate::paths::SystemPaths;
use crate::ports::{
    RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryView,
};
use crate::safety::{
    capabilities_base, capabilities_correlates, curated_value_path, validate_curated_key,
    validate_exclusive_install_dir, CuratedRegistryEvidence, CuratedRegistryFamily, RemainingIndex,
    CURATED_REGISTRY_ROOTS,
};
use crate::util::normalize_name_key;

pub(super) enum ScannedCurated {
    Value {
        app_index: usize,
        registration: Registration,
    },
    Key {
        app_index: usize,
        key: RegistryKey,
        kind: JunkKind,
        target: Option<PathBuf>,
        requires_review: bool,
        match_reason: String,
        evidence: CuratedRegistryEvidence,
    },
}

struct AppContext<'a> {
    index: usize,
    app: &'a AppEntry,
    install_key: String,
    install_dir: PathBuf,
}

pub(super) fn collect(
    reader: &dyn RegistryReader,
    apps: &[AppEntry],
    remaining: &[AppEntry],
    paths: &SystemPaths,
    failures: &mut Vec<JunkFailure>,
    depth: JunkScanDepth,
) -> Vec<ScannedCurated> {
    if depth == JunkScanDepth::Safe {
        return Vec::new();
    }
    let remaining_index = RemainingIndex::new(remaining);
    let mut contexts = Vec::new();
    for (index, app) in apps.iter().enumerate() {
        let Some(install) = &app.install_location else {
            continue;
        };
        let Ok(install_key) = validate_exclusive_install_dir(install, paths, &remaining_index)
        else {
            continue;
        };
        contexts.push(AppContext {
            index,
            app,
            install_key,
            install_dir: install.clone(),
        });
    }
    let mut found = Vec::new();
    if contexts.is_empty() {
        return found;
    }

    let mut seen_values: BTreeSet<(usize, CuratedRegistryFamily, String, String)> = BTreeSet::new();
    let mut seen_keys: BTreeSet<(usize, CuratedRegistryFamily, String, String)> = BTreeSet::new();
    for root in CURATED_REGISTRY_ROOTS {
        let root_key = RegistryKey::new(root.hive, root.view, root.path);
        let root_identity = format!(
            "{:?}:{:?}:{}",
            root.hive,
            root.view,
            root.path.to_ascii_lowercase()
        );
        if root.family.is_value() {
            let Some(values) = capture_values(reader, &root_key, failures) else {
                continue;
            };
            for value in &values {
                for context in &contexts {
                    let identity = (
                        context.index,
                        root.family,
                        root_identity.clone(),
                        value.name.to_ascii_lowercase(),
                    );
                    if seen_values.contains(&identity) {
                        continue;
                    }
                    if curated_value_path(root.family, &root_key, value, &context.install_key)
                        .is_err()
                    {
                        continue;
                    }
                    let (exact, review) = match root.family {
                        CuratedRegistryFamily::RegisteredApplications => {
                            let Some(base) = capabilities_base(value) else {
                                continue;
                            };
                            let target_exists =
                                match capabilities_target_exists(reader, root.view, &base) {
                                    Ok(exists) => exists,
                                    Err(error) => {
                                        failures.push(failure(root.hive, root.path, &error));
                                        continue;
                                    }
                                };
                            let correlated =
                                capabilities_correlates(context.app.registry_key.as_ref(), &base);
                            if target_exists && !correlated {
                                continue;
                            }
                            (correlated, !correlated)
                        }
                        _ => (true, false),
                    };
                    if root.family == CuratedRegistryFamily::RegisteredApplications
                        && normalize_name_key(&value.name)
                            != normalize_name_key(&context.app.display_name)
                    {
                        continue;
                    }
                    let reason = value_reason(root.family, &value.name, &context.app.display_name);
                    let registration = Registration::curated_value(
                        root.family,
                        context.app,
                        root_key.clone(),
                        value.clone(),
                        context.install_dir.clone(),
                        exact,
                        review,
                        reason,
                    );
                    seen_values.insert(identity);
                    found.push(ScannedCurated::Value {
                        app_index: context.index,
                        registration,
                    });
                }
            }
        } else {
            let Some(leaves) = capture_subkeys(reader, &root_key, failures) else {
                continue;
            };
            for leaf in leaves {
                let leaf_key = root_key.child(&leaf);
                let Some(child_subkeys) = capture_subkeys(reader, &leaf_key, failures) else {
                    continue;
                };
                if !child_subkeys.is_empty() {
                    continue;
                }
                let Some(leaf_values) = capture_values(reader, &leaf_key, failures) else {
                    continue;
                };
                for context in &contexts {
                    let identity = (
                        context.index,
                        root.family,
                        root_identity.clone(),
                        leaf.to_ascii_lowercase(),
                    );
                    if seen_keys.contains(&identity) {
                        continue;
                    }
                    if validate_curated_key(
                        root.family,
                        &leaf_key,
                        &leaf_values,
                        &context.install_key,
                    )
                    .is_err()
                    {
                        continue;
                    }
                    let reason = key_reason(root.family, &leaf, &context.app.display_name);
                    let evidence = CuratedRegistryEvidence {
                        family: root.family,
                        install_dir: context.install_dir.clone(),
                        key: leaf_key.clone(),
                        values: leaf_values.clone(),
                    };
                    seen_keys.insert(identity);
                    found.push(ScannedCurated::Key {
                        app_index: context.index,
                        key: leaf_key.clone(),
                        kind: JunkKind::AppRegistryKey,
                        target: None,
                        requires_review: root.family.requires_review(),
                        match_reason: reason,
                        evidence,
                    });
                }
            }
        }
    }
    found
}

fn capture_values(
    reader: &dyn RegistryReader,
    key: &RegistryKey,
    failures: &mut Vec<JunkFailure>,
) -> Option<Vec<RegistryValue>> {
    match reader.values(key) {
        Ok(values) => Some(values),
        Err(error) if error.is_not_found() => Some(Vec::new()),
        Err(error) => {
            failures.push(failure(key.hive, &key.path, &error));
            None
        }
    }
}

fn capture_subkeys(
    reader: &dyn RegistryReader,
    key: &RegistryKey,
    failures: &mut Vec<JunkFailure>,
) -> Option<Vec<String>> {
    match reader.subkeys(key) {
        Ok(subkeys) => Some(subkeys),
        Err(error) if error.is_not_found() => Some(Vec::new()),
        Err(error) => {
            failures.push(failure(key.hive, &key.path, &error));
            None
        }
    }
}

fn failure(hive: RegistryHive, location: &str, error: &RegistryError) -> JunkFailure {
    JunkFailure::warning(
        match hive {
            RegistryHive::Hklm => "Registry (Machine)",
            RegistryHive::Hkcu => "Registry (User)",
        },
        location,
        if error.is_access_denied() {
            ScanWarningReason::AccessDenied
        } else {
            ScanWarningReason::IoError
        },
        error.to_string(),
    )
}

fn capabilities_target_exists(
    reader: &dyn RegistryReader,
    view: RegistryView,
    base: &str,
) -> Result<bool, RegistryError> {
    for hive in [RegistryHive::Hkcu, RegistryHive::Hklm] {
        let key = RegistryKey::new(hive, view, base);
        if reader.key_exists(&key)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn value_reason(family: CuratedRegistryFamily, value_name: &str, app: &str) -> String {
    match family {
        CuratedRegistryFamily::MuiCache => format!(
            "MuiCache value {} points inside {}'s exclusive install folder. Only this value will be removed.",
            value_name, app
        ),
        CuratedRegistryFamily::AppCompatLayers => format!(
            "Compatibility layer {} points inside {}'s exclusive install folder. Only this value will be removed.",
            value_name, app
        ),
        CuratedRegistryFamily::CompatStore => format!(
            "Compatibility Assistant entry {} points inside {}'s exclusive install folder. Only this value will be removed.",
            value_name, app
        ),
        CuratedRegistryFamily::RegisteredApplications => format!(
            "Registered application {} matches {} and points to a deleted or matching capabilities key. Only this value will be removed.",
            value_name, app
        ),
        CuratedRegistryFamily::FirewallRules => format!(
            "Firewall rule {} has an App field inside {}'s exclusive install folder. Only this value will be removed.",
            value_name, app
        ),
        _ => format!(
            "Curated registry value {} matches {}.",
            value_name, app
        ),
    }
}

fn key_reason(family: CuratedRegistryFamily, leaf: &str, app: &str) -> String {
    match family {
        CuratedRegistryFamily::AppPaths => format!(
            "App Paths entry {} points inside {}'s exclusive install folder. Only this leaf key will be removed.",
            leaf, app
        ),
        CuratedRegistryFamily::EventLogApplication => format!(
            "Event log source {} references message files inside {}'s exclusive install folder. Review before removing this leaf key.",
            leaf, app
        ),
        CuratedRegistryFamily::MsConfigStartupReg => format!(
            "MSConfig startup entry {} points inside {}'s exclusive install folder. Only this leaf key will be removed.",
            leaf, app
        ),
        _ => format!("Curated registry key {} matches {}.", leaf, app),
    }
}
