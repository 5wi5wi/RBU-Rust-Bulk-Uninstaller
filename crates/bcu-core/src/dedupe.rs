use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path};

use crate::model::{
    AppEntry, AppSource, Architecture, CertificateStatus, InstallerType, QuietSupport,
};
use crate::util::{normalize_name_key, normalize_path_key};

/// Merge applications that describe the same installation.
///
/// Entries are grouped by MSI product code, a specific install location, or
/// the `(name, publisher, version)` triplet. The entry with the highest source
/// priority becomes canonical and missing fields are filled from the others.
pub fn dedupe(apps: Vec<AppEntry>) -> Vec<AppEntry> {
    if apps.len() < 2 {
        return apps;
    }

    let mut groups = UnionFind::new(apps.len());
    let mut product_codes: HashMap<String, usize> = HashMap::new();
    let mut locations: HashMap<String, usize> = HashMap::new();
    let mut identities: HashMap<(String, String, String), usize> = HashMap::new();

    for (index, app) in apps.iter().enumerate() {
        if let Some(code) = msi_product_code(app) {
            match product_codes.entry(code) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    groups.union(index, *entry.get());
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(index);
                }
            }
        }

        if let Some(location) = app.install_location.as_deref().and_then(mergeable_location) {
            match locations.entry(location) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    groups.union(index, *entry.get());
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(index);
                }
            }
        }

        let name = normalize_name_key(&app.display_name);
        let publisher = normalize_name_key(app.publisher.as_deref().unwrap_or_default());
        let version = app
            .version
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if !name.is_empty() && !publisher.is_empty() && !version.is_empty() {
            match identities.entry((name, publisher, version)) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    groups.union(index, *entry.get());
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(index);
                }
            }
        }
    }

    let mut buckets: BTreeMap<usize, Vec<AppEntry>> = BTreeMap::new();
    for (index, app) in apps.into_iter().enumerate() {
        buckets.entry(groups.find(index)).or_default().push(app);
    }
    buckets.into_values().map(merge_group).collect()
}

fn merge_group(mut group: Vec<AppEntry>) -> AppEntry {
    group.sort_by(|a, b| {
        source_priority(b.source)
            .cmp(&source_priority(a.source))
            .then_with(|| a.id.cmp(&b.id))
    });

    let all_orphaned = group.iter().all(|app| app.is_orphaned);
    let mut merged = group[0].clone();

    for other in group.iter().skip(1) {
        fill(&mut merged.publisher, &other.publisher);
        fill(&mut merged.version, &other.version);
        fill(&mut merged.install_date, &other.install_date);
        fill(&mut merged.install_location, &other.install_location);
        fill(&mut merged.uninstall_string, &other.uninstall_string);
        fill(
            &mut merged.quiet_uninstall_string,
            &other.quiet_uninstall_string,
        );
        merge_quiet_support(&mut merged.quiet_support, other.quiet_support);
        fill(&mut merged.display_icon, &other.display_icon);
        fill(&mut merged.registry_key, &other.registry_key);
        fill(&mut merged.custom_note, &other.custom_note);

        merged.estimated_size_bytes =
            match (merged.estimated_size_bytes, other.estimated_size_bytes) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (None, size) | (size, None) => size,
            };
        merged.is_system_component |= other.is_system_component;

        if installer_priority(other.installer_type) > installer_priority(merged.installer_type) {
            merged.installer_type = other.installer_type;
        }
        if merged.architecture == Architecture::Neutral
            && other.architecture != Architecture::Neutral
        {
            merged.architecture = other.architecture;
        }
        if merged.certificate_status == CertificateStatus::Unchecked {
            merged.certificate_status = other.certificate_status;
        }
    }

    merged.is_orphaned = all_orphaned;
    merged
}

fn fill<T: Clone>(target: &mut Option<T>, source: &Option<T>) {
    if target.is_none() {
        *target = source.clone();
    }
}

fn source_priority(source: AppSource) -> u8 {
    match source {
        AppSource::Msi => 8,
        AppSource::AppX => 7,
        AppSource::Registry => 6,
        AppSource::Winget => 5,
        AppSource::Chocolatey => 4,
        AppSource::Scoop => 3,
        AppSource::Steam => 2,
        AppSource::Orphaned => 1,
    }
}

fn merge_quiet_support(current: &mut QuietSupport, candidate: QuietSupport) {
    if quiet_support_rank(candidate) > quiet_support_rank(*current) {
        *current = candidate;
    }
}

fn quiet_support_rank(support: QuietSupport) -> u8 {
    match support {
        QuietSupport::Supported => 3,
        QuietSupport::Uncertain => 2,
        QuietSupport::Unsupported => 1,
        QuietSupport::Unknown => 0,
    }
}

fn installer_priority(installer: InstallerType) -> u8 {
    match installer {
        InstallerType::Msi => 12,
        InstallerType::Burn => 11,
        InstallerType::InnoSetup => 10,
        InstallerType::Nsis => 9,
        InstallerType::InstallShield => 8,
        InstallerType::Squirrel => 7,
        InstallerType::AppX => 6,
        InstallerType::Winget => 5,
        InstallerType::Chocolatey => 4,
        InstallerType::Scoop => 3,
        InstallerType::Steam => 2,
        InstallerType::Portable => 1,
        InstallerType::Unknown => 0,
    }
}

fn mergeable_location(path: &Path) -> Option<String> {
    let key = normalize_path_key(path);
    let generic = [
        r"c:\windows",
        r"c:\programdata",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\users",
        r"c:\users\public",
    ];
    if generic.contains(&key.as_str()) {
        return None;
    }
    let named_components = path
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .count();
    (named_components >= 2).then_some(key)
}

fn msi_product_code(app: &AppEntry) -> Option<String> {
    if let Some(code) = app.id.strip_prefix("msi:") {
        let code = code.trim();
        let code = code
            .strip_prefix('{')
            .and_then(|code| code.strip_suffix('}'))
            .unwrap_or(code);
        if is_braced_guid(code) {
            return Some(format!("{{{}}}", code.to_ascii_uppercase()));
        }
    }
    app.uninstall_string
        .iter()
        .chain(app.quiet_uninstall_string.iter())
        .find_map(|command| find_braced_guid(command))
}

fn find_braced_guid(value: &str) -> Option<String> {
    let start = value.find('{')?;
    let rest = &value[start + 1..];
    let end = rest.find('}')?;
    let candidate = &rest[..end];
    is_braced_guid(candidate).then(|| format!("{{{}}}", candidate.to_ascii_uppercase()))
}

fn is_braced_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => *byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    })
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(len: usize) -> Self {
        Self {
            parent: (0..len).collect(),
        }
    }

    fn find(&mut self, index: usize) -> usize {
        let mut root = index;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut current = index;
        while self.parent[current] != root {
            let next = self.parent[current];
            self.parent[current] = root;
            current = next;
        }
        root
    }

    fn union(&mut self, left: usize, right: usize) {
        let left = self.find(left);
        let right = self.find(right);
        if left != right {
            self.parent[right] = left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, source: AppSource) -> AppEntry {
        AppEntry::new(id, name, source)
    }

    #[test]
    fn merges_msi_code_from_registry_command() {
        let mut registry = app("reg:1", "Demo App", AppSource::Registry);
        registry.uninstall_string = Some(format!(
            r"MsiExec.exe /X{{{}}}",
            "11111111-2222-3333-4444-555555555555"
        ));
        let mut msi = app(
            "msi:{11111111-2222-3333-4444-555555555555}",
            "Demo App",
            AppSource::Msi,
        );
        msi.installer_type = InstallerType::Msi;

        let merged = dedupe(vec![registry, msi]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "msi:{11111111-2222-3333-4444-555555555555}");
        assert_eq!(merged[0].installer_type, InstallerType::Msi);
    }

    #[test]
    fn merges_same_install_location_and_fills_fields() {
        let mut registry = app("reg:1", "Demo App", AppSource::Registry);
        registry.install_location = Some(r"C:\Program Files\Demo".into());
        registry.uninstall_string = Some(r#""C:\Program Files\Demo\uninstall.exe""#.into());
        registry.publisher = Some("Demo Corp".into());
        registry.is_system_component = true;

        let mut steam = app("steam:10", "Demo App", AppSource::Steam);
        steam.install_location = Some(r"c:\program files\demo\".into());
        steam.version = Some("1.2.3".into());
        steam.estimated_size_bytes = Some(1024);

        let merged = dedupe(vec![steam, registry]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, "reg:1");
        assert_eq!(merged[0].publisher.as_deref(), Some("Demo Corp"));
        assert_eq!(merged[0].version.as_deref(), Some("1.2.3"));
        assert_eq!(merged[0].estimated_size_bytes, Some(1024));
        assert!(merged[0].is_system_component);
    }

    #[test]
    fn identity_merge_requires_publisher_and_version() {
        let mut first = app("winget:a", "Demo", AppSource::Winget);
        first.publisher = Some("Corp".into());
        first.version = Some("2.0".into());
        let mut second = app("scoop:demo", "demo", AppSource::Scoop);
        second.publisher = Some("corp".into());
        second.version = Some("2.0".into());
        assert_eq!(dedupe(vec![first, second]).len(), 1);

        let mut nameless_meta = app("winget:b", "Demo", AppSource::Winget);
        nameless_meta.publisher = None;
        nameless_meta.version = None;
        let mut other = app("scoop:other", "Demo", AppSource::Scoop);
        other.publisher = None;
        other.version = None;
        assert_eq!(dedupe(vec![nameless_meta, other]).len(), 2);
    }

    #[test]
    fn does_not_merge_different_publishers() {
        let mut first = app(
            "msi:{aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa}",
            "Tool",
            AppSource::Msi,
        );
        first.publisher = Some("One".into());
        first.version = Some("1.0".into());
        first.install_location = Some(r"C:\Program Files\Tool".into());
        let mut second = app("reg:2", "Tool", AppSource::Registry);
        second.publisher = Some("Two".into());
        second.version = Some("1.0".into());
        second.install_location = Some(r"C:\Program Files\Tool2".into());
        assert_eq!(dedupe(vec![first, second]).len(), 2);
    }

    #[test]
    fn orphan_flag_survives_only_when_all_entries_are_orphans() {
        let mut orphan = app("orphan:1", "Solo", AppSource::Orphaned);
        orphan.is_orphaned = true;
        orphan.install_location = Some(r"C:\Program Files\Solo".into());
        let mut registry = app("reg:9", "Solo", AppSource::Registry);
        registry.install_location = Some(r"C:\Program Files\Solo".into());
        let merged = dedupe(vec![orphan, registry]);
        assert_eq!(merged.len(), 1);
        assert!(!merged[0].is_orphaned);
    }

    #[test]
    fn rejects_generic_install_locations() {
        assert!(mergeable_location(Path::new(r"C:\Program Files")).is_none());
        assert!(mergeable_location(Path::new(r"C:\Program Files\Demo")).is_some());
    }
}
