//! Cross-references against applications that are still installed.

use std::collections::HashMap;
use std::path::Path;

use crate::model::AppEntry;
use crate::ports::{FileSystem, RegistryHive, RegistryKey, RegistryView};
use crate::safety::PathRole;
use crate::util::{
    exe_path_from_command, is_specific_install_root, normalize_name_key, normalize_path_key,
};

/// Ownership comparisons must match the view actually used to open the key.
/// HKCU Software is shared. An explicit HKLM WOW node names the 32-bit view.
pub(super) fn registry_identity(key: &RegistryKey) -> (RegistryView, String) {
    let path = key
        .path
        .replace('/', "\\")
        .trim_matches('\\')
        .to_lowercase();
    if key.hive == RegistryHive::Hklm {
        if let Some(tail) = path.strip_prefix("software\\wow6432node\\") {
            let view = if tail.starts_with("classes\\") {
                RegistryView::Native64
            } else {
                RegistryView::Native32
            };
            return (view, format!("software\\{tail}"));
        }
        if path.starts_with("software\\") && !path.starts_with("software\\classes\\") {
            return (key.view, path);
        }
    }
    (RegistryView::Native64, path)
}

/// The legacy registration scanner also handles empty keys without a
/// SafetyEngine. Compare those directly to the inventory using the same view rules.
pub(crate) fn registration_claimed(targets: &[RegistryKey], remaining: &[AppEntry]) -> bool {
    remaining
        .iter()
        .flat_map(AppEntry::owners)
        .filter_map(|app| app.registry_key.as_ref())
        .any(|owner| {
            let (view, key) = registry_identity(owner);
            targets
                .iter()
                .filter(|target| target.hive == owner.hive)
                .any(|target| {
                    let (other, path) = registry_identity(target);
                    view == other
                        && (crate::util::path_is_within(&path, &key)
                            || crate::util::is_path_child(&key, &path))
                })
        })
}

/// Resolve DOS aliases before comparing a removed path to a surviving owner.
/// The leaf can already be gone. Resolve through the last short component
/// and append only the ordinary suffix. Never probe a network or device path.
pub(super) fn ownership_key(fs: &dyn FileSystem, path: &Path) -> Option<String> {
    let raw = path.to_str()?;
    if !raw.contains('~') {
        return Some(normalize_path_key(path));
    }
    if super::lexical_path_syntax_reason(path).is_some() {
        return None;
    }
    let alias = path.ancestors().find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().contains('~'))
    })?;
    if !fs.local_tree(alias) {
        return None;
    }
    let expanded = fs.canonicalize(alias).ok()?;
    let key = normalize_path_key(&expanded.join(path.strip_prefix(alias).ok()?));
    (!key.contains('~')).then_some(key)
}

/// Pre-normalized view of the apps that stay installed. Built once per engine.
pub struct RemainingIndex {
    install_exact: HashMap<String, String>,
    install_ancestors: HashMap<String, String>,
    names: HashMap<String, String>,
    publishers: HashMap<String, String>,
    registry_by_bucket: HashMap<(RegistryHive, RegistryView), RegistryPrefixIndex>,
}

#[derive(Default)]
struct RegistryPrefixIndex {
    exact: HashMap<String, String>,
    ancestors: HashMap<String, String>,
}

impl RemainingIndex {
    #[cfg(test)]
    fn new(remaining: &[AppEntry]) -> Self {
        Self::with_fs(&crate::ports::RealFileSystem, remaining)
    }

    pub fn with_fs(fs: &dyn FileSystem, remaining: &[AppEntry]) -> Self {
        let mut install_exact = HashMap::new();
        let mut install_ancestors = HashMap::new();
        let mut names = HashMap::new();
        let mut publishers = HashMap::new();
        let mut registry_by_bucket: HashMap<(RegistryHive, RegistryView), RegistryPrefixIndex> =
            HashMap::new();

        for app in remaining.iter().flat_map(AppEntry::owners) {
            if let Some(location) = app.install_location.as_deref() {
                let normalized =
                    ownership_key(fs, location).unwrap_or_else(|| normalize_path_key(location));
                if is_specific_install_root(&normalized) {
                    install_exact
                        .entry(normalized.clone())
                        .or_insert_with(|| app.display_name.clone());
                    for ancestor in proper_ancestors(&normalized) {
                        install_ancestors
                            .entry(ancestor.to_owned())
                            .or_insert_with(|| app.display_name.clone());
                    }
                }
            }

            for command in [
                app.uninstall_string.as_deref(),
                app.quiet_uninstall_string.as_deref(),
                app.display_icon.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                let Some(parent) = exe_path_from_command(command)
                    .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
                else {
                    continue;
                };
                let normalized =
                    ownership_key(fs, &parent).unwrap_or_else(|| normalize_path_key(&parent));
                if !is_specific_install_root(&normalized) {
                    continue;
                }
                install_exact
                    .entry(normalized.clone())
                    .or_insert_with(|| app.display_name.clone());
                for ancestor in proper_ancestors(&normalized) {
                    install_ancestors
                        .entry(ancestor.to_owned())
                        .or_insert_with(|| app.display_name.clone());
                }
            }

            let name = normalize_name_key(&app.display_name);
            if !name.is_empty() {
                names
                    .entry(name)
                    .or_insert_with(|| app.display_name.clone());
            }

            if let Some(publisher) = app.publisher.as_deref() {
                let pub_key = normalize_name_key(publisher);
                if !pub_key.is_empty() {
                    publishers
                        .entry(pub_key)
                        .or_insert_with(|| app.display_name.clone());
                }
            }

            if let Some(key) = app.registry_key.as_ref() {
                let (view, normalized) = registry_identity(key);
                if !normalized.is_empty() {
                    let bucket = registry_by_bucket.entry((key.hive, view)).or_default();
                    bucket
                        .exact
                        .entry(normalized.clone())
                        .or_insert_with(|| app.display_name.clone());
                    for ancestor in proper_ancestors(&normalized) {
                        bucket
                            .ancestors
                            .entry(ancestor.to_owned())
                            .or_insert_with(|| app.display_name.clone());
                    }
                }
            }
        }

        Self {
            install_exact,
            install_ancestors,
            names,
            publishers,
            registry_by_bucket,
        }
    }

    pub fn path_conflict(&self, candidate: &str, role: &PathRole) -> Option<String> {
        if let Some(display_name) = self.install_exact.get(candidate) {
            return Some(format!(
                "path overlaps still-installed application {display_name}"
            ));
        }
        for ancestor in proper_ancestors(candidate) {
            if let Some(display_name) = self.install_exact.get(ancestor) {
                return Some(format!(
                    "path overlaps still-installed application {display_name}"
                ));
            }
        }
        if let Some(display_name) = self.install_ancestors.get(candidate) {
            return Some(format!(
                "path overlaps still-installed application {display_name}"
            ));
        }

        let leaf = candidate
            .rsplit('\\')
            .next()
            .map(|leaf| leaf.strip_suffix(".lnk").unwrap_or(leaf))
            .map(normalize_name_key)
            .unwrap_or_default();
        if !leaf.is_empty() {
            if let Some(display_name) = self.names.get(&leaf) {
                return Some(format!(
                    "path matches still-installed application {display_name}"
                ));
            }
            if matches!(role, PathRole::PublisherDirectory) {
                if let Some(display_name) = self.publishers.get(&leaf) {
                    return Some(format!(
                        "path matches still-installed application {display_name}"
                    ));
                }
            }
        }
        None
    }

    pub fn registry_conflict(&self, candidate: &RegistryKey) -> Option<String> {
        let (view, key) = registry_identity(candidate);
        let bucket = self.registry_by_bucket.get(&(candidate.hive, view))?;
        if let Some(display_name) = bucket.exact.get(&key) {
            return Some(format!(
                "registry key overlaps still-installed application {display_name}"
            ));
        }
        for ancestor in proper_ancestors(&key) {
            if let Some(display_name) = bucket.exact.get(ancestor) {
                return Some(format!(
                    "registry key overlaps still-installed application {display_name}"
                ));
            }
        }
        if let Some(display_name) = bucket.ancestors.get(&key) {
            return Some(format!(
                "registry key overlaps still-installed application {display_name}"
            ));
        }
        None
    }
}

fn proper_ancestors(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('\\')
        .filter_map(|(idx, _)| (idx > 0).then_some(&path[..idx]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use std::path::PathBuf;

    #[test]
    fn detects_exact_parent_child_and_publisher_conflicts() {
        let mut app = AppEntry::new("reg:1", "Widget Pro", AppSource::Registry);
        app.publisher = Some("Acme Corp".into());
        app.install_location = Some(PathBuf::from(r"C:\Program Files\Acme Corp\Widget Pro"));
        app.registry_key = Some(RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Acme Corp\Widget Pro",
        ));

        let index = RemainingIndex::new(&[app]);

        // Exact, child, and parent install location overlaps.
        assert!(index
            .path_conflict(
                r"c:\program files\acme corp\widget pro",
                &PathRole::AppDataDirectory
            )
            .is_some());
        assert!(index
            .path_conflict(
                r"c:\program files\acme corp\widget pro\bin",
                &PathRole::AppDataDirectory
            )
            .is_some());
        assert!(index
            .path_conflict(r"c:\program files\acme corp", &PathRole::PublisherDirectory)
            .is_some());
        // Name and publisher leaf matches.
        assert!(index
            .path_conflict(
                r"c:\users\a\appdata\roaming\widget pro",
                &PathRole::AppDataDirectory
            )
            .is_some());
        assert!(index
            .path_conflict(
                r"c:\users\a\appdata\roaming\acme corp",
                &PathRole::PublisherDirectory
            )
            .is_some());
        // Unrelated path is clean.
        assert!(index
            .path_conflict(
                r"c:\users\a\appdata\roaming\other app",
                &PathRole::AppDataDirectory
            )
            .is_none());

        // Registry overlaps (exact, child, parent, different view).
        assert!(index
            .registry_conflict(&RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                r"Software\Acme Corp\Widget Pro\Settings",
            ))
            .is_some());
        assert!(index
            .registry_conflict(&RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                r"Software\Acme Corp",
            ))
            .is_some());
        assert!(index
            .registry_conflict(&RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native32,
                r"Software\Acme Corp\Widget Pro",
            ))
            .is_some());
    }

    #[test]
    fn r12_registry_view_aliases_protect_only_the_same_owner() {
        let mut app = AppEntry::new("other", "Other", AppSource::Registry);
        app.registry_key = Some(RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"Software\Vendor\Other",
        ));
        let index = RemainingIndex::new(&[app]);
        let conflict = |path: &str| {
            index
                .registry_conflict(&RegistryKey::new(
                    RegistryHive::Hklm,
                    RegistryView::Native64,
                    path,
                ))
                .is_some()
        };
        assert!(conflict(r"SOFTWARE\Wow6432Node\Vendor\Other\Settings"));
        assert!(conflict(r"Software\WOW6432Node\Vendor"));
        assert!(!conflict(r"Software\WOW6432Node\Vendor\Private"));
        assert!(!conflict(r"Software\Vendor\Other"));
    }

    #[test]
    fn non_queued_app_keeps_shared_publisher_folders_protected() {
        // `Widget Pro` is removed while `Widget Reader` was never queued but is
        // still installed. Its install path puts the shared publisher folder in
        // the ancestor index, so leftover cleanup must not offer the folder.
        let mut remaining = AppEntry::new("reg:2", "Widget Reader", AppSource::Registry);
        remaining.publisher = Some("Acme Corp".into());
        remaining.install_location =
            Some(PathBuf::from(r"C:\Program Files\Acme Corp\Widget Reader"));

        let populated = RemainingIndex::new(&[remaining]);
        for (candidate, role) in [
            (r"c:\program files\acme corp", PathRole::PublisherDirectory),
            (
                r"c:\users\a\appdata\roaming\acme corp",
                PathRole::PublisherDirectory,
            ),
            (
                r"c:\program files\acme corp\widget reader",
                PathRole::AppDataDirectory,
            ),
        ] {
            assert!(
                populated.path_conflict(candidate, &role).is_some(),
                "{candidate} is shared with a still-installed app"
            );
        }

        // The same candidates are unprotected when the remaining set is empty,
        // which is exactly what a queued-only slice produces.
        let empty = RemainingIndex::new(&[]);
        assert!(empty
            .path_conflict(r"c:\program files\acme corp", &PathRole::PublisherDirectory)
            .is_none());
    }

    #[test]
    fn generic_install_location_does_not_block_cleanup_underneath() {
        // An app reporting the shared `Program Files` container as its install
        // location must not hard-block every candidate underneath it.
        let mut app = AppEntry::new("reg:unrelated", "Unrelated Reader", AppSource::Registry);
        app.install_location = Some(PathBuf::from(r"C:\Program Files"));

        let index = RemainingIndex::new(&[app]);
        assert!(index
            .path_conflict(
                r"c:\program files\unrelated app",
                &PathRole::AppDataDirectory
            )
            .is_none());
    }

    #[test]
    fn generic_exe_parent_does_not_block_cleanup_underneath() {
        // Same problem class via the uninstall command: an exe directly in
        // `Program Files` must not poison the index for everything below it.
        let mut app = AppEntry::new("reg:unrelated", "Unrelated Reader", AppSource::Registry);
        app.uninstall_string = Some(r"C:\Program Files\uninstall.exe".into());

        let index = RemainingIndex::new(&[app]);
        assert!(index
            .path_conflict(
                r"c:\program files\unrelated app",
                &PathRole::AppDataDirectory
            )
            .is_none());
    }

    #[test]
    fn hidden_owner_quiet_command_still_claims_its_folder() {
        let mut visible = AppEntry::new("one", "Acme", AppSource::Registry);
        let mut hidden = AppEntry::new("two", "Acme", AppSource::Registry);
        hidden.quiet_uninstall_string = Some("C:/Program Files/AcmeTools/unins.exe /S".into());
        hidden.is_system_component = true;
        visible.originals = Some(std::sync::Arc::from([visible.clone(), hidden]));
        let index = RemainingIndex::new(&[visible]);
        assert!(index
            .path_conflict(r"c:\program files\acmetools", &PathRole::InstallDirectory)
            .is_some());
    }
}
