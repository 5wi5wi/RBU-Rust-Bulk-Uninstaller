//! Registry denylist with one narrow exception for uninstall keys.

use crate::model::AppEntry;
use crate::ports::RegistryKey;
use crate::safety::RegistryRole;
use crate::util::normalize_name_key;

const UNINSTALL_ROOTS: &[&str] = &[
    r"software\microsoft\windows\currentversion\uninstall",
    r"software\wow6432node\microsoft\windows\currentversion\uninstall",
];

const PROTECTED_PREFIXES: &[&str] = &[
    r"system",
    r"sam",
    r"security",
    r"software\microsoft",
    r"software\microsoft\windows",
    r"software\microsoft\windows nt",
    r"software\classes",
    r"software\policies",
    r"software\microsoft\windows\currentversion\run",
    r"software\wow6432node\microsoft",
    r"software\wow6432node\microsoft\windows",
    r"software\wow6432node\microsoft\windows nt",
    r"software\wow6432node\classes",
    r"software\wow6432node\policies",
];

/// Reason a registry key must not be touched.
pub fn protected_registry_reason(
    key: &RegistryKey,
    app: &AppEntry,
    role: RegistryRole,
) -> Option<String> {
    let path = normalize_registry_path(&key.path);

    if role == RegistryRole::UninstallKey {
        let remainder = path
            .strip_prefix(&format!("{}\\", UNINSTALL_ROOTS[0]))
            .or_else(|| path.strip_prefix(&format!("{}\\", UNINSTALL_ROOTS[1])));
        if remainder.is_none_or(|leaf| leaf.is_empty() || leaf.contains('\\')) {
            return Some("uninstall key is not a direct child of the uninstall root".into());
        }
        if app.registry_key.as_ref() != Some(key) {
            return Some("uninstall key does not belong to the removed application".into());
        }
        return None;
    }

    for prefix in PROTECTED_PREFIXES {
        if path == *prefix || path.starts_with(&format!("{prefix}\\")) {
            return Some(format!("registry key is inside protected subtree {prefix}"));
        }
    }

    if path == "software" || path == "software\\wow6432node" {
        return Some("registry key is a registry root".into());
    }

    if role == RegistryRole::AppKey {
        let leaf = path.rsplit('\\').next().unwrap_or_default();
        if leaf.is_empty() {
            return Some("registry key has no application component".into());
        }
        let app_name = normalize_name_key(&app.display_name);
        if leaf != app_name {
            return Some("registry key name does not match the removed application".into());
        }
    }

    None
}

fn normalize_registry_path(path: &str) -> String {
    path.replace('/', "\\").trim_matches('\\').to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use crate::ports::{RegistryHive, RegistryView};

    fn app() -> AppEntry {
        let mut app = AppEntry::new("a", "Demo", AppSource::Registry);
        app.registry_key = Some(RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{11111111-1111-1111-1111-111111111111}",
        ));
        app
    }

    #[test]
    fn allows_only_the_exact_uninstall_key() {
        let app = app();
        let key = app.registry_key.clone().unwrap();
        assert!(protected_registry_reason(&key, &app, RegistryRole::UninstallKey).is_none());
        let sibling = RegistryKey::new(
            key.hive,
            key.view,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Other",
        );
        assert!(protected_registry_reason(&sibling, &app, RegistryRole::UninstallKey).is_some());
    }

    #[test]
    fn publisher_only_app_key_is_blocked() {
        let mut app = app();
        app.publisher = Some("Acme".into());
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        assert!(protected_registry_reason(&key, &app, RegistryRole::AppKey).is_some());
        let app_key = key.child("Demo");
        assert!(protected_registry_reason(&app_key, &app, RegistryRole::AppKey).is_none());
    }

    #[test]
    fn blocks_vendor_subtrees_under_software_microsoft() {
        // An application literally named "Office" must not unlock Microsoft's
        // shared user-settings subtree.
        let mut app = app();
        app.display_name = "Office".into();
        app.publisher = Some("Microsoft".into());
        for path in [
            r"Software\Microsoft\Office",
            r"Software\Microsoft\Office\16.0",
            r"Software\WOW6432Node\Microsoft\Office",
        ] {
            let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, path);
            assert!(
                protected_registry_reason(&key, &app, RegistryRole::AppKey).is_some(),
                "{path} should be blocked"
            );
        }
    }

    #[test]
    fn blocks_critical_hives_and_windows_subtrees() {
        let app = app();
        for path in [
            r"SYSTEM\CurrentControlSet\Services",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion",
            r"SOFTWARE\Classes\CLSID",
            r"SOFTWARE\Policies\Microsoft",
        ] {
            let key = RegistryKey::new(RegistryHive::Hklm, RegistryView::Native64, path);
            assert!(
                protected_registry_reason(&key, &app, RegistryRole::Other).is_some(),
                "{path} should be blocked"
            );
        }
    }
}
