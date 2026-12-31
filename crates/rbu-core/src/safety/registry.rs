//! Registry denylist with one narrow exception for uninstall keys.

use crate::model::AppEntry;
use crate::ports::{RegistryHive, RegistryKey};
use crate::safety::RegistryRole;
use crate::util::{app_name_variants, is_publisher_name, normalize_name_key};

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
    r"software\registeredapplications",
    r"software\wow6432node\registeredapplications",
    r"software\policies",
    r"software\microsoft\windows\currentversion\run",
    r"software\clients",
    r"software\wow6432node\microsoft",
    r"software\wow6432node\microsoft\windows",
    r"software\wow6432node\microsoft\windows nt",
    r"software\wow6432node\classes",
    r"software\wow6432node\policies",
    r"software\wow6432node\clients",
];

/// Reason a registry key must not be touched.
pub fn protected_registry_reason(
    key: &RegistryKey,
    app: &AppEntry,
    role: RegistryRole,
) -> Option<String> {
    if let Some(reason) = invalid_registry_path_reason(&key.path) {
        return Some(reason);
    }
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
    if !path.starts_with(r"software\") {
        return Some("registry key is outside the Software subtree".into());
    }

    if role == RegistryRole::AppKey {
        let leaf = normalize_name_key(path.rsplit('\\').next().unwrap_or_default());
        if leaf.is_empty() {
            return Some("registry key has no application component".into());
        }
        // Match the same display-name variants discovery proposes, never a bare
        // publisher name: "7-Zip 24.08 (x64)" owns "Software\7-Zip". A nested
        // app key such as "Software\StreamRift\StreamRift" is still owned by
        // the app even when its leaf matches the publisher prefix.
        let app_key = app_name_variants(&app.display_name).contains(&leaf);
        let publisher_like = app
            .publisher
            .as_deref()
            .is_some_and(|publisher| is_publisher_name(&leaf, publisher));
        let nested = path
            .strip_prefix(r"software\wow6432node\")
            .or_else(|| path.strip_prefix(r"software\"))
            .is_some_and(|relative| relative.contains('\\'));
        if !app_key || (publisher_like && !nested) {
            return Some("registry key name does not match the removed application".into());
        }
    }

    None
}

fn normalize_registry_path(path: &str) -> String {
    path.replace('/', "\\").trim_matches('\\').to_lowercase()
}

fn invalid_registry_path_reason(path: &str) -> Option<String> {
    if path.is_empty() || path.starts_with('\\') || path.ends_with('\\') || path.contains("\\\\") {
        return Some("registry key path is empty or malformed".into());
    }
    if path.contains('/') || path.chars().any(char::is_control) {
        return Some("registry key path contains invalid separators or control characters".into());
    }
    for segment in path.split('\\') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.ends_with(['.', ' '])
            || segment.contains([':', '"', '*', '?'])
        {
            return Some("registry key path has an unsafe segment".into());
        }
    }
    let normalized = path.to_lowercase();
    let first = normalized.split('\\').next().unwrap_or_default();
    if matches!(
        first,
        "hkey_local_machine"
            | "hklm"
            | "hkey_current_user"
            | "hkcu"
            | "hkey_classes_root"
            | "hkcr"
            | "hkey_users"
            | "hku"
            | "hkey_current_config"
            | "hkcc"
    ) {
        return Some("registry key path is a hive root or hive-qualified".into());
    }
    None
}

/// Whether a whole key tree may be removed through the shared writer.
///
/// Direct children of the Windows Uninstall roots are the one protected-tree
/// exception; deletion always removes that specific child, never the shared
/// Uninstall root or any parent above it.
pub fn registry_tree_removal_allowed(hive: RegistryHive, path: &str) -> bool {
    // RBU's own per-user Explorer verbs are the one Software\Classes exception;
    // only the exact three HKCU RBUUninstall subkeys are allowed, never HKLM or
    // their parents. Checked before generic validation because `*` is otherwise
    // an unsafe segment.
    if hive == RegistryHive::Hkcu
        && crate::footprint::CONTEXT_MENU_VERB_PATHS
            .iter()
            .any(|verb| path.eq_ignore_ascii_case(&format!("Software\\Classes\\{verb}")))
    {
        return true;
    }
    if invalid_registry_path_reason(path).is_some() {
        return false;
    }
    let path = normalize_registry_path(path);
    // Curated leaves are only reached after their owning candidate has passed
    // the evidence revalidation in the cleanup engine. The shared containers
    // and every other subtree remain protected.
    if super::curated::curated_leaf_allowed(hive, &path) {
        return true;
    }
    if path.is_empty() || path == "software" || path == "software\\wow6432node" {
        return false;
    }
    if is_direct_software_child(&path) {
        return false;
    }
    for root in [
        r"software\microsoft\windows\currentversion\uninstall",
        r"software\wow6432node\microsoft\windows\currentversion\uninstall",
    ] {
        if let Some(leaf) = path.strip_prefix(&format!("{root}\\")) {
            return !leaf.is_empty() && !leaf.contains('\\');
        }
    }
    for prefix in PROTECTED_PREFIXES {
        if path == *prefix || path.starts_with(&format!("{prefix}\\")) {
            return false;
        }
    }
    // Strict allowlist: only nested application trees under Software\ or
    // Software\WOW6432Node\ may be recursively deleted.
    let relative = path
        .strip_prefix(r"software\wow6432node\")
        .or_else(|| path.strip_prefix(r"software\"));
    relative.is_some_and(|rest| rest.contains('\\'))
}

/// True for `Software\<leaf>` or `Software\WOW6432Node\<leaf>`: a whole-tree
/// delete there could erase a shared vendor root. Such keys may only be
/// removed when provably empty through `empty_key_removal_allowed`.
pub fn is_direct_software_child(path: &str) -> bool {
    if invalid_registry_path_reason(path).is_some() {
        return false;
    }
    let path = normalize_registry_path(path);
    let leaf = path
        .strip_prefix(r"software\wow6432node\")
        .or_else(|| path.strip_prefix(r"software\"))
        .unwrap_or_default();
    !leaf.is_empty() && !leaf.contains('\\') && leaf != "wow6432node"
}

/// Whether a reviewed, empty key may be removed without risking a shared root.
///
/// Empty-key cleanup only targets a direct `Software\<app>` child or one
/// scheme under `UrlAssociations`. Everything else, including protected
/// subtrees and registry roots, is refused.
pub fn empty_key_removal_allowed(path: &str) -> bool {
    let path = normalize_registry_path(path);
    let clean_leaf = |leaf: &str| {
        !leaf.is_empty()
            && leaf != "."
            && leaf != ".."
            && !leaf.ends_with(['.', ' '])
            && !leaf.contains(['\\', '/', ':', '\0'])
            && !leaf.chars().any(char::is_control)
    };
    if let Some(leaf) = path.strip_prefix(r"software\") {
        if !leaf.contains('\\') {
            return clean_leaf(leaf)
                && !matches!(
                    leaf,
                    "microsoft"
                        | "windows"
                        | "classes"
                        | "registeredapplications"
                        | "policies"
                        | "wow6432node"
                        | "clients"
                );
        }
    }
    path.strip_prefix(r"software\microsoft\windows\shell\associations\urlassociations\")
        .is_some_and(|scheme| clean_leaf(scheme) && !scheme.contains('\\'))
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
    fn empty_key_removal_only_allows_reviewed_leaves() {
        for allowed in [
            r"Software\Demo",
            r"Software\Demo-Production",
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\demo",
            r"SOFTWARE\Microsoft\Windows\Shell\Associations\UrlAssociations\com.demo+app",
        ] {
            assert!(
                empty_key_removal_allowed(allowed),
                "{allowed} must be allowed"
            );
        }
        for refused in [
            "",
            r"Software",
            r"Software\",
            r"Software\Microsoft",
            r"Software\Windows",
            r"Software\Classes",
            r"Software\Policies",
            r"Software\RegisteredApplications",
            r"Software\WOW6432Node",
            r"Software\Clients",
            r"Software\Demo\Nested",
            r"System\CurrentControlSet",
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations",
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\..\demo",
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\a\b",
            r"Software\Demo.",
            r"Software\Demo ",
        ] {
            assert!(
                !empty_key_removal_allowed(refused),
                "{refused} must be refused"
            );
        }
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

    fn app_key(path: &str) -> RegistryKey {
        RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, path)
    }

    #[test]
    fn versioned_display_name_allows_its_plain_app_key() {
        // The uninstaller writes "7-Zip 24.08 (x64)" but the settings key is
        // just "7-Zip"; discovery proposes it, so safety must not hard-block it.
        let mut app = app();
        app.display_name = "7-Zip 24.08 (x64)".into();
        app.publisher = Some("Igor Pavlov".into());
        for path in [r"Software\7-Zip", r"Software\7-zip"] {
            assert!(
                protected_registry_reason(&app_key(path), &app, RegistryRole::AppKey).is_none(),
                "{path} belongs to the removed application"
            );
        }
        assert!(
            protected_registry_reason(
                &app_key(r"Software\Igor Pavlov"),
                &app,
                RegistryRole::AppKey
            )
            .is_some(),
            "a bare publisher folder must stay blocked"
        );
        assert!(
            protected_registry_reason(&app_key(r"Software\Other"), &app, RegistryRole::AppKey)
                .is_some(),
            "an unrelated vendor key must stay blocked"
        );
    }

    #[test]
    fn punctuated_display_name_allows_its_app_key() {
        let mut app = app();
        app.display_name = "Notepad++ (64-bit x64)".into();
        app.publisher = Some("Don Ho".into());
        assert!(protected_registry_reason(
            &app_key(r"Software\Notepad++"),
            &app,
            RegistryRole::AppKey
        )
        .is_none());
    }

    #[test]
    fn version_stripped_name_never_becomes_the_publisher_root() {
        // "Acme 2024" strips to "acme", which is the leading word of the
        // publisher "Acme Inc": that must stay a bare-publisher block.
        let mut app = app();
        app.display_name = "Acme 2024".into();
        app.publisher = Some("Acme Inc".into());
        assert!(
            protected_registry_reason(&app_key(r"Software\Acme"), &app, RegistryRole::AppKey)
                .is_some(),
            "a publisher root is never enough evidence"
        );
        assert!(protected_registry_reason(
            &app_key(r"Software\Acme 2024"),
            &app,
            RegistryRole::AppKey
        )
        .is_none());
    }

    #[test]
    fn nested_app_key_matching_the_publisher_name_is_allowed() {
        let mut app = app();
        app.display_name = "StreamRift".into();
        app.publisher = Some("StreamRift".into());
        assert!(protected_registry_reason(
            &app_key(r"Software\streamrift\StreamRift"),
            &app,
            RegistryRole::AppKey
        )
        .is_none());
        assert!(
            protected_registry_reason(&app_key(r"Software\StreamRift"), &app, RegistryRole::AppKey)
                .is_some(),
            "a top-level publisher root remains blocked"
        );
    }

    #[test]
    fn context_menu_allowlist_is_hkcu_only_and_allows_star_verb() {
        for verb in crate::footprint::CONTEXT_MENU_VERB_PATHS {
            let path = format!(r"Software\Classes\{verb}");
            assert!(
                registry_tree_removal_allowed(RegistryHive::Hkcu, &path),
                "HKCU {path} must be removable"
            );
            assert!(
                !registry_tree_removal_allowed(RegistryHive::Hklm, &path),
                "HKLM {path} must be refused"
            );
        }
        assert!(registry_tree_removal_allowed(
            RegistryHive::Hkcu,
            r"Software\Classes\*\shell\RBUUninstall"
        ));
        assert!(!registry_tree_removal_allowed(
            RegistryHive::Hkcu,
            r"Software/Classes/*/shell/RBUUninstall"
        ));
        assert!(!registry_tree_removal_allowed(
            RegistryHive::Hkcu,
            r"Software\Classes\*\shell\RBUUninstall\child"
        ));
        for critical in [
            r"BCD00000000\Objects",
            r"COMPONENTS\DerivedData",
            r"HARDWARE\DESCRIPTION",
            r"DRIVERS\DriverDatabase",
            r"Environment",
            r"Control Panel\Desktop",
            r"Software\Clients\StartMenuInternet",
            r"Software\WOW6432Node\Clients\StartMenuInternet",
        ] {
            assert!(
                !registry_tree_removal_allowed(RegistryHive::Hklm, critical),
                "{critical} must be refused"
            );
            let key = RegistryKey::new(RegistryHive::Hklm, RegistryView::Native64, critical);
            assert!(
                protected_registry_reason(&key, &app(), RegistryRole::Other).is_some(),
                "{critical} must be protected"
            );
        }
    }
}
