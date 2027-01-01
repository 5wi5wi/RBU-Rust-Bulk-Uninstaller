use std::collections::{BTreeMap, HashMap};
#[cfg(test)]
use std::path::Path;

use crate::model::{AppEntry, AppSource, Architecture, InstallerType};
use crate::ports::{RegistryHive, RegistryKey};
use crate::util::{
    exe_path_from_command, is_launcher_protocol, normalize_name_key, normalize_path_key,
};

type RegistrationIdentity = (RegistryHive, Option<crate::ports::RegistryView>, String);

/// Merge applications that describe the same installation.
///
/// Entries are grouped by MSI product code, a specific install location, or
/// the `(name, publisher, version)` triplet. The entry with the highest source
/// priority supplies one execution record. Only presentation metadata is combined.
pub fn dedupe(apps: Vec<AppEntry>) -> Vec<AppEntry> {
    if apps.len() < 2 {
        return apps;
    }

    let has_game = apps.iter().any(|app| app.source.is_game());
    let keys: Vec<(String, String, String)> = apps
        .iter()
        .map(|app| {
            (
                normalize_name_key(&app.display_name),
                normalize_name_key(app.publisher.as_deref().unwrap_or_default()),
                app.version
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase(),
            )
        })
        .collect();
    let location_keys: Vec<Option<String>> = apps
        .iter()
        .map(|app| app.install_location.as_deref().map(normalize_path_key))
        .collect();
    let mergeable_locations: Vec<Option<&str>> = location_keys
        .iter()
        .map(|key| key.as_deref().and_then(mergeable_location_key))
        .collect();
    let product_codes: Vec<Option<String>> = apps.iter().map(msi_product_code).collect();
    let registrations: Vec<Option<RegistrationIdentity>> = apps
        .iter()
        .map(|app| {
            app.registry_key
                .as_ref()
                .map(RegistryKey::registration_identity)
        })
        .collect();

    let mut groups = {
        let mut groups = UnionFind::new(apps.len());
        let mut product_code_index: HashMap<&str, usize> = HashMap::with_capacity(apps.len());
        let mut locations: HashMap<(&str, &str), usize> = HashMap::with_capacity(apps.len());
        let mut identities: HashMap<(&str, &str, &str), usize> = HashMap::with_capacity(apps.len());
        let mut uninstallers: HashMap<(&str, String), usize> = HashMap::with_capacity(apps.len());
        let mut name_versions: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
        let mut registration_index: HashMap<&RegistrationIdentity, usize> =
            HashMap::with_capacity(apps.len());

        for (index, app) in apps.iter().enumerate() {
            // Windows Features and updates are identified by their own Windows
            // IDs. Never merge them with ordinary uninstall entries (or each
            // other), or leftover/force metadata could leak onto them.
            if app.source.is_windows_component() {
                continue;
            }
            if let Some(registration) = registrations[index].as_ref() {
                match registration_index.entry(registration) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        groups.union(index, *entry.get());
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(index);
                    }
                }
            }
            if let Some(code) = product_codes[index].as_deref() {
                match product_code_index.entry(code) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        groups.union(index, *entry.get());
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(index);
                    }
                }
            }

            if let Some(location) = mergeable_locations[index] {
                match locations.entry((location, keys[index].0.as_str())) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        groups.union(index, *entry.get());
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(index);
                    }
                }
            }

            let (name, publisher, version) = &keys[index];
            if !name.is_empty() && !publisher.is_empty() && !version.is_empty() {
                match identities.entry((name.as_str(), publisher.as_str(), version.as_str())) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        groups.union(index, *entry.get());
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(index);
                    }
                }
            }
            if let (false, Some(path)) = (name.is_empty(), uninstaller_identity(app)) {
                match uninstallers.entry((name.as_str(), path)) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        groups.union(index, *entry.get());
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(index);
                    }
                }
            }
            if has_game && !name.is_empty() && !version.is_empty() {
                name_versions
                    .entry((name.as_str(), version.as_str()))
                    .or_default()
                    .push(index);
            }
        }

        // Launcher metadata and the Uninstall registry sometimes describe the same
        // installation while one side lacks a publisher. When a game provider is
        // involved, match on normalized name and version, but never across two
        // different concrete install locations.
        for indexes in name_versions.values() {
            if indexes.len() < 2 || !indexes.iter().any(|&index| apps[index].source.is_game()) {
                continue;
            }
            for (position, &left) in indexes.iter().enumerate() {
                for &right in &indexes[position + 1..] {
                    if (apps[left].source.is_game() || apps[right].source.is_game())
                        && locations_compatible(
                            mergeable_locations[left],
                            mergeable_locations[right],
                        )
                    {
                        groups.union(left, right);
                    }
                }
            }
        }
        groups
    };

    let mut buckets: BTreeMap<usize, Vec<(usize, AppEntry)>> = BTreeMap::new();
    for (index, app) in apps.into_iter().enumerate() {
        buckets
            .entry(groups.find(index))
            .or_default()
            .push((index, app));
    }
    // Check whole components, not just the two rows that produced an edge.
    // A row with unknown architecture/path must not bridge incompatible installs.
    let mut result = Vec::new();
    for rows in buckets.into_values() {
        if rows.len() == 1
            || !compatible_group(&rows, &location_keys, &product_codes, &registrations)
        {
            result.extend(rows.into_iter().map(|(_, app)| app));
        } else {
            let same_msi = rows
                .iter()
                .all(|(index, _)| product_codes[*index].is_some());
            let group = rows.into_iter().map(|(_, app)| app).collect();
            result.push(merge_group(group, same_msi));
        }
    }
    result
}

fn compatible_group(
    rows: &[(usize, AppEntry)],
    location_keys: &[Option<String>],
    product_codes: &[Option<String>],
    registrations: &[Option<RegistrationIdentity>],
) -> bool {
    fn consistent<T: PartialEq>(mut values: impl Iterator<Item = T>) -> bool {
        let Some(first) = values.next() else {
            return true;
        };
        values.all(|other| other == first)
    }
    if !consistent(
        rows.iter()
            .filter_map(|(index, _)| location_keys[*index].as_deref()),
    ) || !consistent(
        rows.iter()
            .map(|(_, app)| app)
            .map(registration_architecture)
            .filter(|a| *a != Architecture::Neutral),
    ) || !consistent(
        rows.iter()
            .filter_map(|(index, _)| product_codes[*index].as_deref()),
    ) {
        return false;
    }
    // Hidden MSI records may describe the payload of a visible Burn bundle.
    // They can restrict safety but never supply its commands or registration.
    let visible = rows.iter().filter(|(_, a)| !a.is_system_component);
    if !consistent_registrations(
        visible
            .clone()
            .filter_map(|(index, _)| registrations[*index].as_ref()),
    ) || !consistent_registrations(
        rows.iter()
            .filter(|(_, a)| a.is_system_component)
            .filter_map(|(index, _)| registrations[*index].as_ref()),
    ) {
        return false;
    }
    let defined = |s: &str| !s.trim().is_empty();
    if !consistent(
        visible
            .clone()
            .filter_map(|(_, app)| app.publisher.as_deref())
            .filter(|s| defined(s))
            .map(normalize_name_key),
    ) || !consistent(
        visible
            .clone()
            .filter_map(|(_, app)| app.version.as_deref())
            .filter(|s| defined(s))
            .map(str::trim),
    ) {
        return false;
    }
    if rows
        .iter()
        .all(|(index, _)| product_codes[*index].is_some())
    {
        return true;
    }
    let executable = visible.filter(|(_, app)| {
        app.uninstaller_command()
            .is_some_and(|s| !crate::util::is_launcher_protocol(s))
    });
    consistent(executable.map(|(_, app)| (&app.uninstall_string, &app.quiet_uninstall_string)))
}

fn consistent_registrations<'a>(
    mut registrations: impl Iterator<Item = &'a RegistrationIdentity>,
) -> bool {
    let Some(first) = registrations.next() else {
        return true;
    };
    registrations.all(|registration| registration == first)
}

/// HKCU registrations share one physical key across WOW64 views, so a
/// view-derived architecture cannot distinguish two installations.
fn registration_architecture(app: &AppEntry) -> Architecture {
    if app
        .registry_key
        .as_ref()
        .is_some_and(|key| key.hive == RegistryHive::Hkcu)
    {
        Architecture::Neutral
    } else {
        app.architecture
    }
}

fn merge_group(mut group: Vec<AppEntry>, same_msi: bool) -> AppEntry {
    group.sort_by(|a, b| {
        // A visible, user-facing entry is the app's primary identity. Hidden
        // SystemComponent/update registrations only enrich it with metadata.
        a.is_system_component
            .cmp(&b.is_system_component)
            .then_with(|| {
                let concrete = |a: &AppEntry| {
                    a.uninstaller_command()
                        .is_some_and(|s| !crate::util::is_launcher_protocol(s))
                };
                if same_msi {
                    std::cmp::Ordering::Equal
                } else {
                    concrete(b).cmp(&concrete(a))
                }
            })
            .then_with(|| source_priority(b.source).cmp(&source_priority(a.source)))
            .then_with(|| a.id.cmp(&b.id))
    });

    let all_orphaned = group.iter().all(|app| app.is_orphaned);
    let all_system_components = group.iter().all(|app| app.is_system_component);
    let group_has_msi_registration = group.iter().any(|app| {
        app.msi_registered
            || app.source == AppSource::Msi
            || app.installer_type == InstallerType::Msi
    });
    let mut merged = group[0].clone();
    // The MSI provider falls back to the raw `{GUID}` product code when the
    // Windows Installer API reports no name; another member of the group (a
    // Registry entry) usually carries the human-readable DisplayName.
    if is_raw_guid_name(&merged.display_name) {
        if let Some(name) = group
            .iter()
            .map(|app| app.display_name.as_str())
            .find(|name| !is_raw_guid_name(name))
        {
            merged.display_name = name.to_string();
        }
    }

    for other in group.iter().skip(1) {
        fill(&mut merged.publisher, &other.publisher);
        fill(&mut merged.version, &other.version);
        if other.install_date.is_some()
            && (merged.install_date.is_none()
                || (merged.install_date_estimated && !other.install_date_estimated))
        {
            merged.install_date = other.install_date;
            merged.install_date_estimated = other.install_date_estimated;
        }
        // Preserve the established visible Burn / hidden MSI display, which
        // is always ineligible for Force. Do not infer a directory for other commands.
        if group_has_msi_registration && other.is_system_component && !merged.is_system_component {
            fill(&mut merged.install_location, &other.install_location);
        }
        fill(&mut merged.display_icon, &other.display_icon);
        fill(&mut merged.provider_icon, &other.provider_icon);
        fill(&mut merged.custom_note, &other.custom_note);

        merged.estimated_size_bytes =
            match (merged.estimated_size_bytes, other.estimated_size_bytes) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (None, size) | (size, None) => size,
            };
    }

    merged.is_system_component = all_system_components;
    merged.msi_registered = group_has_msi_registration;
    merged.is_orphaned = all_orphaned;

    // Keep the launcher identity when a game provider also discovered this
    // installation. The canonical entry still supplies the stable id, the
    // human-readable name, the uninstall registry key and the real command.
    if let Some(game) = group.iter().find(|app| app.source.is_game()) {
        merged.source = game.source;
    }

    merged.originals = Some(group.into());
    merged
}

/// True for a bare `{GUID}` display name: the fallback the MSI provider uses
/// when the Windows Installer API cannot report a product name.
fn is_raw_guid_name(name: &str) -> bool {
    let Some(inner) = name
        .trim()
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    inner.len() == 36
        && inner
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-')
}

fn fill<T: Clone>(target: &mut Option<T>, source: &Option<T>) {
    if target.is_none() {
        *target = source.clone();
    }
}

/// Two locations can describe one install when at least one side records none,
/// but two different concrete locations always describe different installs.
fn locations_compatible(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    }
}

fn source_priority(source: AppSource) -> u8 {
    match source {
        AppSource::WindowsFeature | AppSource::WindowsUpdate => 9,
        AppSource::Msi => 8,
        AppSource::AppX => 7,
        AppSource::Registry => 6,
        AppSource::Winget => 5,
        AppSource::Chocolatey => 4,
        AppSource::Scoop => 3,
        AppSource::Steam
        | AppSource::Epic
        | AppSource::Gog
        | AppSource::Ea
        | AppSource::Ubisoft => 2,
        AppSource::Orphaned => 1,
    }
}

#[cfg(test)]
fn mergeable_location(path: &Path) -> Option<String> {
    let key = normalize_path_key(path);
    mergeable_location_key(&key).map(str::to_owned)
}

fn mergeable_location_key(key: &str) -> Option<&str> {
    const GENERIC_LOCATIONS: [&str; 6] = [
        r"c:\windows",
        r"c:\programdata",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\users",
        r"c:\users\public",
    ];
    if GENERIC_LOCATIONS.contains(&key) {
        return None;
    }
    let named_components = key
        .split('\\')
        .filter(|part| !part.is_empty() && !part.ends_with(':'))
        .count();
    (named_components >= 2).then_some(key)
}

fn uninstaller_identity(app: &AppEntry) -> Option<String> {
    let command = app.uninstaller_command()?;
    if contains_ascii_case_insensitive(command, "msiexec") || is_launcher_protocol(command) {
        return None;
    }
    let path = exe_path_from_command(command)?;
    if !path.is_absolute()
        || path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("msiexec.exe"))
    {
        return None;
    }
    Some(normalize_path_key(&path))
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
        .filter(|command| contains_ascii_case_insensitive(command, "msiexec"))
        .find_map(|command| find_braced_guid(command))
}

fn contains_ascii_case_insensitive(value: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    !needle.is_empty()
        && value
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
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
    fn declared_install_date_wins_over_estimate_in_either_order() {
        let mut declared = AppEntry::new("a", "Example", AppSource::Registry);
        declared.install_date = crate::util::parse_install_date("20241001");
        let mut estimated = AppEntry::new("b", "Example", AppSource::Msi);
        estimated.install_date = crate::util::parse_install_date("20250101");
        estimated.install_date_estimated = true;
        for (a, b) in [
            (declared.clone(), estimated.clone()),
            (estimated, declared.clone()),
        ] {
            let merged = super::merge_group(vec![a, b], false);
            assert_eq!(merged.install_date, declared.install_date);
            assert!(!merged.install_date_estimated);
        }
    }

    #[test]
    fn merges_provider_icon_metadata() {
        let first = app("reg:1", "Example", AppSource::Registry);
        let mut second = app("msi:1", "Example", AppSource::Msi);
        second.provider_icon = Some(r"C:\Windows\Installer\example.ico".into());

        let merged = super::merge_group(vec![first, second], false);

        assert_eq!(
            merged.provider_icon.as_deref(),
            Some(r"C:\Windows\Installer\example.ico")
        );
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
        assert_eq!(merged[0].id, "steam:10");
        assert_eq!(merged[0].publisher.as_deref(), Some("Demo Corp"));
        assert_eq!(merged[0].version.as_deref(), Some("1.2.3"));
        assert_eq!(merged[0].estimated_size_bytes, Some(1024));
        assert!(!merged[0].is_system_component);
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
    fn same_name_same_uninstaller_merges_missing_identity_fields() {
        let path = r"C:\Users\demo\AppData\Local\Programs\OpenHands\uninstall.exe";
        let mut user = app(
            "reg:hkcu-openhands",
            "OpenHands Agent Canvas",
            AppSource::Registry,
        );
        user.uninstall_string = Some(format!(r#""{path}" /S"#));
        user.version = Some("1.60.0".into());
        let mut machine = app(
            "reg:hklm-openhands",
            "OpenHands Agent Canvas",
            AppSource::Registry,
        );
        machine.uninstall_string = Some(format!(r#""{path}" /S"#));
        machine.publisher = Some("All Hands AI".into());
        assert_eq!(dedupe(vec![user, machine]).len(), 1);

        let mut other_name = app("reg:other", "Other App", AppSource::Registry);
        other_name.uninstall_string = Some(format!(r#""{path}" /S"#));
        let mut same_name = app("reg:same", "OpenHands Agent Canvas", AppSource::Registry);
        same_name.uninstall_string = Some(format!(r#""{path}" /S"#));
        assert_eq!(
            dedupe(vec![same_name, other_name]).len(),
            2,
            "a shared uninstaller path must not merge differently named apps"
        );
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
    fn prefers_a_readable_registry_name_over_an_msi_guid() {
        let code = "{11111111-2222-3333-4444-555555555555}";
        let mut msi = app(&format!("msi:{code}"), code, AppSource::Msi);
        msi.installer_type = InstallerType::Msi;
        msi.uninstall_string = Some(format!("msiexec.exe /x {code}"));
        let mut registry = app("reg:1", "Demo Suite", AppSource::Registry);
        registry.uninstall_string = Some(format!("MsiExec.exe /X{code}"));

        let merged = dedupe(vec![registry, msi]);

        assert_eq!(merged.len(), 1);
        assert_eq!(
            merged[0].display_name, "Demo Suite",
            "the canonical MSI entry must borrow the Registry DisplayName"
        );
    }

    #[test]
    fn keeps_the_guid_fallback_when_no_group_member_is_readable() {
        let code = "{11111111-2222-3333-4444-555555555555}";
        let mut msi = app(&format!("msi:{code}"), code, AppSource::Msi);
        msi.installer_type = InstallerType::Msi;
        msi.uninstall_string = Some(format!("msiexec.exe /x {code}"));

        let merged = dedupe(vec![msi]);

        assert_eq!(merged[0].display_name, code);
    }

    #[test]
    fn merges_each_game_provider_with_registry_and_keeps_game_identity() {
        for source in [
            AppSource::Epic,
            AppSource::Gog,
            AppSource::Ea,
            AppSource::Ubisoft,
        ] {
            let uninstall_key = crate::ports::RegistryKey::new(
                crate::ports::RegistryHive::Hklm,
                crate::ports::RegistryView::Native32,
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Game",
            );
            let mut registry = app("reg:1", "Game", AppSource::Registry);
            registry.install_location = Some(r"C:\Games\Game".into());
            registry.uninstall_string = Some(r#""C:\Games\Game\uninstall.exe""#.into());
            registry.registry_key = Some(uninstall_key.clone());

            let mut game = app("game:1", "Game", source);
            game.install_location = Some(r"c:\games\game\".into());
            game.uninstall_string =
                Some("com.epicgames.launcher://apps/Game?action=uninstall".into());
            game.version = Some("1.0".into());
            game.estimated_size_bytes = Some(42);

            let merged = dedupe(vec![registry, game]);
            assert_eq!(merged.len(), 1, "{source:?}");
            assert_eq!(merged[0].display_name, "Game");
            assert_eq!(merged[0].source, source, "game identity is preserved");
            assert_eq!(
                merged[0].uninstall_string.as_deref(),
                Some(r#""C:\Games\Game\uninstall.exe""#),
                "the real registry uninstaller wins"
            );
            assert_eq!(merged[0].registry_key.as_ref(), Some(&uninstall_key));
            assert_eq!(merged[0].version.as_deref(), Some("1.0"));
            assert_eq!(merged[0].estimated_size_bytes, Some(42));
        }
    }

    #[test]
    fn merges_game_entries_with_registry_by_name_and_version_without_location() {
        let mut game = app("gog:120", "Cyberpunk 2077", AppSource::Gog);
        game.version = Some("2.1".into());
        game.install_location = Some(r"D:\Games\Cyberpunk 2077".into());
        let mut registry = app("reg:1", "cyberpunk 2077", AppSource::Registry);
        registry.version = Some("2.1".into());

        let merged = dedupe(vec![game, registry]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].source, AppSource::Gog);
    }

    #[test]
    fn does_not_merge_game_and_registry_entries_at_different_locations() {
        let mut game = app("ea:1", "Battlefield", AppSource::Ea);
        game.version = Some("1.0".into());
        game.install_location = Some(r"D:\Games\Battlefield".into());
        let mut registry = app("reg:1", "Battlefield", AppSource::Registry);
        registry.version = Some("1.0".into());
        registry.install_location = Some(r"C:\Program Files\EA Games\Battlefield".into());

        assert_eq!(dedupe(vec![game, registry]).len(), 2);
    }

    #[test]
    fn prefers_a_real_uninstaller_over_a_launcher_protocol() {
        let mut registry = app("reg:1", "Game", AppSource::Registry);
        registry.install_location = Some(r"C:\Games\Game".into());
        registry.uninstall_string = Some("steam://uninstall/1".into());

        let mut steam = app("steam:1", "Game", AppSource::Steam);
        steam.install_location = Some(r"C:\Games\Game".into());
        steam.uninstall_string = Some(r#""C:\Games\Game\uninstall.exe""#.into());

        let merged = dedupe(vec![registry, steam]);
        assert_eq!(
            merged[0].uninstall_string.as_deref(),
            Some(r#""C:\Games\Game\uninstall.exe""#)
        );
    }

    #[test]
    fn rejects_generic_install_locations() {
        assert!(mergeable_location(Path::new(r"C:\Program Files")).is_none());
        assert!(mergeable_location(Path::new(r"C:\Program Files\Demo")).is_some());
    }

    const BURN_COMMAND: &str = r#""C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe" /uninstall"#;
    const SYSTEM_COMMAND: &str = r"MsiExec.exe /I{E33E268B-6001-3A58-AECE-9C28D330C361}";

    fn visible_burn_app() -> AppEntry {
        let mut visible = app("reg:hkcu-burn", "Acme", AppSource::Registry);
        visible.publisher = Some("Acme Corp".into());
        visible.version = Some("1.11.1055".into());
        visible.uninstall_string = Some(BURN_COMMAND.into());
        visible.installer_type = InstallerType::Burn;
        visible.registry_key = Some(crate::ports::RegistryKey::new(
            crate::ports::RegistryHive::Hkcu,
            crate::ports::RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{30059be3-c3e7-498c-86cb-425573924f5b}",
        ));
        visible
    }

    fn hidden_system_component_app() -> AppEntry {
        let mut hidden = app("reg:hklm-system", "Acme", AppSource::Registry);
        hidden.publisher = Some("Acme Corp".into());
        hidden.version = Some("1.11.1055".into());
        hidden.install_location = Some(r"C:\Users\alice\AppData\Local\Acme\".into());
        hidden.uninstall_string = Some(SYSTEM_COMMAND.into());
        hidden.estimated_size_bytes = Some(4096);
        hidden.display_icon = Some(r"C:\Users\alice\AppData\Local\Acme\acme.exe,0".into());
        hidden.installer_type = InstallerType::Msi;
        hidden.is_system_component = true;
        hidden.registry_key = Some(crate::ports::RegistryKey::new(
            crate::ports::RegistryHive::Hklm,
            crate::ports::RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{E33E268B-6001-3A58-AECE-9C28D330C361}",
        ));
        hidden
    }

    #[test]
    fn visible_entry_wins_and_is_enriched_for_both_input_orders() {
        let visible = visible_burn_app();
        let hidden = hidden_system_component_app();
        for input in [
            vec![visible.clone(), hidden.clone()],
            vec![hidden.clone(), visible.clone()],
        ] {
            let merged = dedupe(input);
            assert_eq!(merged.len(), 1);
            let app = &merged[0];
            assert_eq!(app.id, "reg:hkcu-burn");
            assert!(!app.is_system_component);
            assert_eq!(app.uninstall_string.as_deref(), Some(BURN_COMMAND));
            assert_eq!(app.quiet_uninstall_string, None);
            assert_eq!(app.installer_type, InstallerType::Burn);
            assert_eq!(
                app.install_location.as_deref(),
                Some(Path::new(r"C:\Users\alice\AppData\Local\Acme\"))
            );
            assert_eq!(app.publisher.as_deref(), Some("Acme Corp"));
            assert_eq!(app.estimated_size_bytes, Some(4096));
            assert_eq!(
                app.display_icon.as_deref(),
                Some(r"C:\Users\alice\AppData\Local\Acme\acme.exe,0")
            );
            assert_eq!(app.registry_key, visible.registry_key);
            assert_eq!(
                crate::force::force_eligibility(app, false),
                Err(crate::force::ForceIneligibility::MsiRegistration)
            );
        }
    }

    #[test]
    fn standalone_system_component_stays_hidden() {
        let merged = dedupe(vec![hidden_system_component_app()]);
        assert_eq!(merged.len(), 1);
        assert!(merged[0].is_system_component);
        assert_eq!(merged[0].uninstall_string.as_deref(), Some(SYSTEM_COMMAND));
        assert_eq!(
            crate::force::force_eligibility(&merged[0], false),
            Err(crate::force::ForceIneligibility::SystemComponent)
        );
    }

    #[test]
    fn installed_system_msi_does_not_replace_visible_burn_command() {
        let visible = visible_burn_app();
        let hidden = hidden_system_component_app();
        let mut msi = app(
            "msi:{E33E268B-6001-3A58-AECE-9C28D330C361}",
            "{E33E268B-6001-3A58-AECE-9C28D330C361}",
            AppSource::Msi,
        );
        msi.uninstall_string = Some("msiexec.exe /x {E33E268B-6001-3A58-AECE-9C28D330C361}".into());
        msi.quiet_uninstall_string =
            Some("msiexec.exe /x {E33E268B-6001-3A58-AECE-9C28D330C361} /qn /norestart".into());
        msi.installer_type = InstallerType::Msi;
        msi.is_system_component = true;

        for input in [
            vec![msi.clone(), visible.clone(), hidden.clone()],
            vec![hidden.clone(), msi.clone(), visible.clone()],
        ] {
            let merged = dedupe(input);
            assert_eq!(merged.len(), 1);
            assert!(!merged[0].is_system_component);
            assert_eq!(merged[0].id, "reg:hkcu-burn");
            assert_eq!(merged[0].uninstall_string.as_deref(), Some(BURN_COMMAND));
            assert_eq!(
                merged[0].install_location.as_deref(),
                Some(Path::new(r"C:\Users\alice\AppData\Local\Acme\"))
            );
            assert_eq!(
                crate::force::force_eligibility(&merged[0], false),
                Err(crate::force::ForceIneligibility::MsiRegistration)
            );
        }
    }

    #[test]
    fn package_cache_guid_is_not_treated_as_an_msi_product_code() {
        let visible = visible_burn_app();
        let mut msi = app(
            "msi:{30059BE3-C3E7-498C-86CB-425573924F5B}",
            "Unrelated MSI",
            AppSource::Msi,
        );
        msi.publisher = Some("Other".into());
        msi.version = Some("9.9".into());
        msi.uninstall_string = Some("msiexec.exe /x {30059BE3-C3E7-498C-86CB-425573924F5B}".into());

        let merged = dedupe(vec![visible, msi]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn astra_two_architectures() {
        let mut a = AppEntry::new("a", "Demo", AppSource::Registry);
        a.version = Some("1.0".into());
        a.publisher = Some("Publisher".into());
        let mut b = a.clone();
        b.id = "b".into();
        a.architecture = Architecture::X64;
        b.architecture = Architecture::X86;
        a.install_location = Some("C:/Program Files/Demo".into());
        b.install_location = Some("C:/Program Files (x86)/Demo".into());
        a.uninstall_string = Some("a.exe".into());
        b.quiet_uninstall_string = Some("b.exe /S".into());
        let mut bridge = a.clone();
        bridge.id = "bridge".into();
        bridge.architecture = Architecture::Neutral;
        bridge.install_location = None;
        bridge.uninstall_string = None;
        for input in [
            vec![a.clone(), b.clone()],
            vec![b.clone(), a.clone()],
            vec![bridge.clone(), b.clone(), a.clone()],
            vec![a.clone(), bridge, b.clone()],
        ] {
            let list = dedupe(input);
            assert!(list.contains(&a));
            assert!(list.contains(&b));
        }
    }

    #[test]
    fn astra_two_shared_products() {
        let mut a = AppEntry::new("a", "Editor", AppSource::Registry);
        let mut b = AppEntry::new("b", "Viewer", AppSource::Registry);
        a.install_location = Some("C:/Program Files/AcmeSuite".into());
        b.install_location = a.install_location.clone();
        a.uninstall_string = Some("editor.exe".into());
        b.uninstall_string = Some("viewer.exe".into());
        assert_eq!(dedupe(vec![a, b]).len(), 2);
    }

    #[test]
    fn collapses_hkcu_views_of_the_same_registration() {
        let path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Same App";
        let mut native64 = app("reg:hkcu-64", "Same App", AppSource::Registry);
        native64.architecture = Architecture::X64;
        native64.registry_key = Some(RegistryKey::new(
            RegistryHive::Hkcu,
            crate::ports::RegistryView::Native64,
            path,
        ));
        let mut native32 = app("reg:hkcu-32", "Same App", AppSource::Registry);
        native32.architecture = Architecture::X86;
        native32.registry_key = Some(RegistryKey::new(
            RegistryHive::Hkcu,
            crate::ports::RegistryView::Native32,
            path.to_ascii_lowercase(),
        ));

        let merged = dedupe(vec![native64, native32]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].owners().len(), 2);
    }

    #[test]
    fn keeps_hklm_native_views_separate() {
        let path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Same App";
        let mut native64 = app("reg:hklm-64", "Same App", AppSource::Registry);
        native64.architecture = Architecture::X64;
        native64.install_location = Some(r"C:\Program Files\Same App".into());
        native64.registry_key = Some(RegistryKey::new(
            RegistryHive::Hklm,
            crate::ports::RegistryView::Native64,
            path,
        ));
        let mut native32 = app("reg:hklm-32", "Same App", AppSource::Registry);
        native32.architecture = Architecture::X86;
        native32.install_location = Some(r"C:\Program Files\Same App".into());
        native32.registry_key = Some(RegistryKey::new(
            RegistryHive::Hklm,
            crate::ports::RegistryView::Native32,
            path,
        ));

        let apps = dedupe(vec![native64, native32]);
        assert_eq!(apps.len(), 2);
        assert_ne!(apps[0].id, apps[1].id);
        let views: std::collections::HashSet<_> = apps
            .iter()
            .map(|app| app.registry_key.as_ref().unwrap().view)
            .collect();
        assert!(views.contains(&crate::ports::RegistryView::Native64));
        assert!(views.contains(&crate::ports::RegistryView::Native32));
    }
}
