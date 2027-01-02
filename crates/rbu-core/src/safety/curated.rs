//! Strict validation for the small set of curated, removed-app registry roots.

use std::path::{Path, PathBuf};

use super::shared::{ownership_key, registry_identity};
use super::SafetyEngine;
use crate::model::AppEntry;
use crate::ports::{
    FileSystem, RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue,
    RegistryView,
};
use crate::safety::{ConfidenceLevel, PathRole, SafetyAssessment};
use crate::util::{
    expand_env_vars, extract_drive_letter, is_non_disk_path, is_path_child,
    is_specific_install_root, normalize_path_key, path_is_within,
};

const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const APP_PATHS_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths";
const MUI_CACHE: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
const LAYERS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
const LAYERS_WOW: &str =
    r"SOFTWARE\WOW6432Node\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
const COMPAT_STORE: &str =
    r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
const COMPAT_STORE_WOW: &str = r"Software\WOW6432Node\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
const REGISTERED: &str = r"SOFTWARE\RegisteredApplications";
const REGISTERED_WOW: &str = r"SOFTWARE\WOW6432Node\RegisteredApplications";
const FIREWALL_RULES: &str =
    r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
const EVENT_LOG: &str = r"SYSTEM\CurrentControlSet\Services\EventLog\Application";
const MSCONFIG_STARTUPREG: &str = r"SOFTWARE\Microsoft\Shared Tools\MSConfig\startupreg";
const MSCONFIG_STARTUPREG_WOW: &str =
    r"SOFTWARE\WOW6432Node\Microsoft\Shared Tools\MSConfig\startupreg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CuratedRegistryFamily {
    AppPaths,
    MuiCache,
    AppCompatLayers,
    CompatStore,
    RegisteredApplications,
    FirewallRules,
    EventLogApplication,
    MsConfigStartupReg,
}

impl CuratedRegistryFamily {
    pub fn is_key(self) -> bool {
        matches!(
            self,
            Self::AppPaths | Self::EventLogApplication | Self::MsConfigStartupReg
        )
    }

    pub fn is_value(self) -> bool {
        !self.is_key()
    }

    pub fn requires_review(self) -> bool {
        self == Self::EventLogApplication
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CuratedRegistryRoot {
    pub family: CuratedRegistryFamily,
    pub hive: RegistryHive,
    pub view: RegistryView,
    pub path: &'static str,
}

/// The complete allowlist of curated roots. Nothing shared, personal or
/// broad-CLSID related may be added here.
pub const CURATED_REGISTRY_ROOTS: &[CuratedRegistryRoot] = &[
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppPaths,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: APP_PATHS,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppPaths,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: r"Software\Microsoft\Windows\CurrentVersion\App Paths",
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppPaths,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: APP_PATHS_WOW,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppPaths,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::MuiCache,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: MUI_CACHE,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppCompatLayers,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: LAYERS,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppCompatLayers,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppCompatLayers,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: LAYERS_WOW,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::AppCompatLayers,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: r"Software\WOW6432Node\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::CompatStore,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: COMPAT_STORE,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::CompatStore,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: COMPAT_STORE_WOW,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::RegisteredApplications,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: REGISTERED,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::RegisteredApplications,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: r"Software\RegisteredApplications",
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::RegisteredApplications,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: REGISTERED_WOW,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::RegisteredApplications,
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        path: r"Software\WOW6432Node\RegisteredApplications",
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::FirewallRules,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: FIREWALL_RULES,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::EventLogApplication,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: EVENT_LOG,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::MsConfigStartupReg,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: MSCONFIG_STARTUPREG,
    },
    CuratedRegistryRoot {
        family: CuratedRegistryFamily::MsConfigStartupReg,
        hive: RegistryHive::Hklm,
        view: RegistryView::Native64,
        path: MSCONFIG_STARTUPREG_WOW,
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuratedRegistryEvidence {
    pub family: CuratedRegistryFamily,
    pub install_dir: PathBuf,
    /// For key candidates this is the exact leaf key; for value candidates the
    /// shared parent key. Wrappers must never be passed as a key candidate.
    pub key: RegistryKey,
    /// Full raw value snapshot of a leaf key, or the single expected value.
    pub values: Vec<RegistryValue>,
}

pub(crate) fn curated_leaf_allowed(hive: RegistryHive, path: &str) -> bool {
    curated_leaf_family(hive, path).is_some()
}

fn curated_leaf_family(hive: RegistryHive, path: &str) -> Option<CuratedRegistryFamily> {
    let lower = path.replace('/', "\\").to_ascii_lowercase();
    if invalid_path_shape(path) {
        return None;
    }
    for root in CURATED_REGISTRY_ROOTS
        .iter()
        .filter(|root| root.family.is_key() && root.hive == hive)
    {
        let prefix = format!("{}\\", root.path.to_ascii_lowercase());
        let Some(leaf) = lower.strip_prefix(&prefix) else {
            continue;
        };
        if leaf.is_empty() || leaf.contains('\\') {
            continue;
        }
        if root.family == CuratedRegistryFamily::AppPaths
            && (!leaf.ends_with(".exe") || leaf.len() <= 4)
        {
            continue;
        }
        return Some(root.family);
    }
    None
}

fn invalid_path_shape(path: &str) -> bool {
    if path.is_empty()
        || path.starts_with('\\')
        || path.ends_with('\\')
        || path.contains("\\\\")
        || path.contains('/')
        || path.chars().any(char::is_control)
    {
        return true;
    }
    path.split('\\').any(|segment| {
        segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.ends_with(['.', ' '])
            || segment.contains([':', '"', '*', '?', '<', '>', '|'])
    })
}

fn safe_leaf(leaf: &str) -> bool {
    !leaf.is_empty()
        && leaf != "."
        && leaf != ".."
        && !leaf.ends_with(['.', ' '])
        && !leaf.chars().any(char::is_control)
        && !leaf.contains(['\\', '/', ':', '"', '*', '?', '<', '>', '|'])
}

fn curated_key_root(family: CuratedRegistryFamily, key: &RegistryKey) -> bool {
    CURATED_REGISTRY_ROOTS.iter().any(|root| {
        root.family == family
            && root.hive == key.hive
            && root.view == key.view
            && root.path.eq_ignore_ascii_case(&key.path)
    })
}

pub(crate) fn curated_key_leaf(family: CuratedRegistryFamily, key: &RegistryKey) -> Option<String> {
    if !family.is_key() {
        return None;
    }
    let lower = key.path.replace('/', "\\").to_ascii_lowercase();
    for root in CURATED_REGISTRY_ROOTS.iter().filter(|root| {
        root.family == family
            && root.hive == key.hive
            && root.view == key.view
            && root.family.is_key()
    }) {
        let prefix = format!("{}\\", root.path.to_ascii_lowercase());
        let Some(rest) = lower.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() || rest.contains('\\') {
            continue;
        }
        let leaf = key.path.rsplit('\\').next().unwrap_or_default();
        if !safe_leaf(leaf) {
            continue;
        }
        if family == CuratedRegistryFamily::AppPaths && (!rest.ends_with(".exe") || rest.len() <= 4)
        {
            continue;
        }
        return Some(leaf.to_string());
    }
    None
}

pub(crate) fn curated_value_root_ok(family: CuratedRegistryFamily, key: &RegistryKey) -> bool {
    family.is_value() && curated_key_root(family, key)
}

fn command_executable_text(raw: &str) -> Option<String> {
    let text = raw.trim();
    if let Some(rest) = text.strip_prefix('"') {
        let end = rest.find('"')?;
        let after = &rest[end + 1..];
        if !after.is_empty() && !after.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        return Some(rest[..end].trim().to_string());
    }
    let lower = text.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(offset) = lower[search_from..].find(".exe") {
        let position = search_from + offset;
        let end = position + 4;
        let next = text[end..].chars().next();
        match next {
            None => return Some(text[..end].trim().to_string()),
            Some(next) if next.is_whitespace() => return Some(text[..end].trim().to_string()),
            Some('"') => {
                let after = &text[end + 1..];
                if after.is_empty() || after.chars().next().is_some_and(char::is_whitespace) {
                    return Some(text[..end].trim().to_string());
                }
                return None;
            }
            Some(_) => {}
        }
        search_from = end;
    }
    Some(text.to_string())
}

fn path_only_text(raw: &str) -> Option<String> {
    let text = raw.trim();
    if let Some(rest) = text.strip_prefix('"') {
        let end = rest.find('"')?;
        if !rest[end + 1..].trim().is_empty() {
            return None;
        }
        return Some(rest[..end].trim().to_string());
    }
    if text.contains('"') {
        return None;
    }
    Some(text.to_string())
}

pub(crate) struct InstallKey<'a> {
    key: String,
    fs: &'a dyn FileSystem,
}

impl InstallKey<'_> {
    pub(crate) fn key(&self) -> &str {
        &self.key
    }
}

fn parse_evidence_path(raw: &str, command: bool, install_key: &InstallKey<'_>) -> Option<String> {
    let text = if command {
        command_executable_text(raw)?
    } else {
        path_only_text(raw)?
    };
    let expanded = expand_env_vars(text.trim());
    if expanded.is_empty()
        || expanded.contains('%')
        || expanded.contains(['"', ';'])
        || expanded.chars().any(char::is_control)
    {
        return None;
    }
    if expanded
        .replace('/', "\\")
        .split('\\')
        .any(|segment| segment == "..")
    {
        return None;
    }
    let path = Path::new(expanded.trim());
    if extract_drive_letter(expanded.trim()).is_none() || is_non_disk_path(path) {
        return None;
    }
    if super::lexical_path_syntax_reason(path).is_some() {
        return None;
    }
    let key = ownership_key(install_key.fs, path)?;
    if key.contains('%') || !is_path_child(&key, &install_key.key) {
        return None;
    }
    Some(key)
}

fn looks_like_path(raw: &str) -> bool {
    let text = raw.trim();
    let unquoted = text.strip_prefix('"').unwrap_or(text);
    extract_drive_letter(unquoted).is_some()
        || unquoted.starts_with('%')
        || unquoted.contains('\\')
        || unquoted.contains('/')
        || unquoted.to_ascii_lowercase().ends_with(".exe")
}

fn mui_cache_name(name: &str) -> &str {
    let mut text = name.trim();
    if let Some(inner) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        text = inner.trim();
    }
    let lower = text.to_ascii_lowercase();
    for suffix in [
        ".friendlyappname",
        ".applicationdescription",
        ".applicationcompany",
        ".friendlytypename",
    ] {
        if lower.ends_with(suffix) {
            return &text[..text.len() - suffix.len()];
        }
    }
    text
}

fn firewall_app_fields(data: &str) -> Option<Vec<&str>> {
    let mut apps = Vec::new();
    for field in data.split('|') {
        let Some((name, value)) = field.split_once('=') else {
            continue;
        };
        if name.eq_ignore_ascii_case("App") {
            apps.push(value);
        }
    }
    (!apps.is_empty()).then_some(apps)
}

pub(crate) fn valid_registry_data_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('\\')
        && !path.ends_with('\\')
        && !path.contains("\\\\")
        && !path.contains('/')
        && !path.contains('%')
        && !path.chars().any(char::is_control)
        && path.split('\\').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && !segment.ends_with(['.', ' '])
                && !segment.contains([':', '"', '*', '?', '<', '>', '|'])
        })
}

pub(crate) fn capabilities_base(value: &RegistryValue) -> Option<String> {
    let raw = value.as_str()?.trim();
    if raw.is_empty() || !valid_registry_data_path(raw) {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.starts_with("software\\") || !lower.ends_with("\\capabilities") {
        return None;
    }
    let base = &raw[..raw.len() - "\\capabilities".len()];
    (base.contains('\\') && valid_registry_data_path(base)).then(|| base.to_string())
}

fn unambiguous_base(base: &str) -> bool {
    let parts: Vec<&str> = base.split('\\').collect();
    if parts.len() < 2 {
        return false;
    }
    let last = parts.last().copied().unwrap_or_default();
    if matches!(
        last,
        "software"
            | "microsoft"
            | "windows"
            | "classes"
            | "policies"
            | "registeredapplications"
            | "clients"
            | "wow6432node"
            | "currentversion"
            | "uninstall"
            | "shell"
            | "shared tools"
    ) {
        return false;
    }
    !base.starts_with("software\\microsoft\\windows\\currentversion\\uninstall")
}

/// Probe both logical views and the explicit spelling used by inventory
/// providers. A different live owner or an unreadable target vetoes removal.
pub(crate) fn capability_targets(base: &str) -> Vec<RegistryKey> {
    let mut keys = Vec::new();
    for hive in [RegistryHive::Hkcu, RegistryHive::Hklm] {
        for view in [RegistryView::Native64, RegistryView::Native32] {
            keys.push(RegistryKey::new(hive, view, base));
        }
        if let Some((head, tail)) = base.split_once('\\') {
            if head.eq_ignore_ascii_case("software")
                && !tail.to_ascii_lowercase().starts_with("wow6432node\\")
            {
                keys.push(RegistryKey::new(
                    hive,
                    RegistryView::Native64,
                    format!(r"Software\WOW6432Node\{tail}"),
                ));
            }
        }
    }
    keys
}

fn is_uninstall_key(key: &str) -> bool {
    const PREFIXES: [&str; 2] = [
        r"software\microsoft\windows\currentversion\uninstall\",
        r"software\wow6432node\microsoft\windows\currentversion\uninstall\",
    ];
    PREFIXES.iter().any(|prefix| {
        key.strip_prefix(prefix)
            .is_some_and(|leaf| !leaf.is_empty() && !leaf.contains('\\'))
    })
}

fn uninstall_base_matches_install(base: &str, install_key: &str) -> bool {
    let lower = base.replace('/', "\\").to_ascii_lowercase();
    let Some(relative) = lower.strip_prefix(r"software\") else {
        return false;
    };
    let base_parts: Vec<String> = relative
        .split('\\')
        .filter(|part| !part.is_empty())
        .map(crate::util::normalize_name_key)
        .collect();
    if base_parts.is_empty() {
        return false;
    }
    let install_parts: Vec<String> = install_key
        .split('\\')
        .filter(|part| !part.is_empty())
        .map(crate::util::normalize_name_key)
        .collect();
    // A vendor folder alone, or a subsequence of unrelated ancestors,
    // is not evidence that the leaf product owns this registration.
    base_parts.iter().all(|part| !part.is_empty()) && install_parts.ends_with(&base_parts)
}

fn correlated_owner(app: &RegistryKey, target: &RegistryKey, install_key: Option<&str>) -> bool {
    let (view, key) = registry_identity(app);
    let (other, base) = registry_identity(target);
    app.hive == target.hive
        && view == other
        && unambiguous_base(&base)
        && (base == key
            || is_path_child(&key, &base)
            || (unambiguous_base(&key) && is_path_child(&base, &key))
            || (is_uninstall_key(&key)
                && install_key
                    .is_some_and(|install| uninstall_base_matches_install(&base, install))))
}

pub(crate) fn capabilities_exclusive(
    reader: &dyn RegistryReader,
    app: Option<&RegistryKey>,
    base: &str,
    install_key: Option<&str>,
) -> Result<bool, RegistryError> {
    let Some(app) = app else { return Ok(false) };
    let targets = capability_targets(base);
    if !targets
        .iter()
        .any(|target| correlated_owner(app, target, install_key))
    {
        return Ok(false);
    }
    for target in targets {
        if reader.key_exists(&target.child("Capabilities"))?
            || (reader.key_exists(&target)? && !correlated_owner(app, &target, install_key))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn capabilities_conflict(safety: &SafetyEngine<'_>, base: &str) -> bool {
    capability_targets(base)
        .iter()
        .any(|key| safety.shared.registry_conflict(key).is_some())
}

pub(crate) fn curated_value_path(
    family: CuratedRegistryFamily,
    key: &RegistryKey,
    value: &RegistryValue,
    install_key: &InstallKey<'_>,
) -> Result<(), String> {
    if !curated_value_root_ok(family, key) {
        return Err("registry value is not under its curated root".into());
    }
    match family {
        CuratedRegistryFamily::MuiCache => {
            let raw = mui_cache_name(&value.name);
            parse_evidence_path(raw, false, install_key)
                .map(|_| ())
                .ok_or_else(|| "MuiCache value path is outside the install folder".into())
        }
        CuratedRegistryFamily::AppCompatLayers => {
            parse_evidence_path(&value.name, false, install_key)
                .map(|_| ())
                .ok_or_else(|| "compatibility layer path is outside the install folder".into())
        }
        CuratedRegistryFamily::CompatStore => parse_evidence_path(&value.name, false, install_key)
            .map(|_| ())
            .ok_or_else(|| "compatibility store path is outside the install folder".into()),
        CuratedRegistryFamily::FirewallRules => {
            let data = value
                .as_str()
                .ok_or_else(|| "firewall rule value is not a string".to_string())?;
            let apps = firewall_app_fields(data)
                .ok_or_else(|| "firewall rule has no App field".to_string())?;
            for app in apps {
                parse_evidence_path(app, false, install_key).ok_or_else(|| {
                    "firewall rule App path is outside the install folder".to_string()
                })?;
            }
            Ok(())
        }
        CuratedRegistryFamily::RegisteredApplications => capabilities_base(value)
            .map(|_| ())
            .ok_or_else(|| "registered application does not point to capabilities".into()),
        _ => Err("not a curated value family".into()),
    }
}

pub(crate) fn validate_curated_key(
    family: CuratedRegistryFamily,
    key: &RegistryKey,
    values: &[RegistryValue],
    install_key: &InstallKey<'_>,
) -> Result<(), String> {
    if !family.is_key() || curated_key_leaf(family, key).is_none() {
        return Err("registry key is not a curated leaf".into());
    }
    match family {
        CuratedRegistryFamily::AppPaths => {
            let default = values.iter().find(|value| value.name.is_empty());
            let path = values
                .iter()
                .find(|value| value.name.eq_ignore_ascii_case("Path"));
            if default.is_none() && path.is_none() {
                return Err("App Paths leaf has no default or Path value".into());
            }
            for value in [default, path].into_iter().flatten() {
                let raw = value
                    .as_str()
                    .ok_or_else(|| "App Paths value is not a string".to_string())?;
                // Path is a directory list. An empty component has no provable owner.
                let expanded = expand_env_vars(raw);
                if value.name.is_empty() && expanded.contains(';') {
                    return Err("App Paths default must be one executable".into());
                }
                for part in expanded.split(';') {
                    parse_evidence_path(part, false, install_key).ok_or_else(|| {
                        "App Paths value is outside the install folder".to_string()
                    })?;
                }
            }
            Ok(())
        }
        CuratedRegistryFamily::EventLogApplication => {
            let mut has_message_file = false;
            for name in [
                "EventMessageFile",
                "CategoryMessageFile",
                "ParameterMessageFile",
            ] {
                let Some(value) = values
                    .iter()
                    .find(|value| value.name.eq_ignore_ascii_case(name))
                else {
                    if name == "EventMessageFile" {
                        return Err("event log source has no EventMessageFile".into());
                    }
                    continue;
                };
                if name == "EventMessageFile" {
                    has_message_file = true;
                }
                let raw = value
                    .as_str()
                    .ok_or_else(|| "event log message file is not a string".to_string())?;
                let mut any = false;
                for part in raw.split(';') {
                    let part = part.trim();
                    if part.is_empty() {
                        continue;
                    }
                    any = true;
                    parse_evidence_path(part, false, install_key).ok_or_else(|| {
                        "event log message file is outside the install folder".to_string()
                    })?;
                }
                if !any {
                    return Err("event log message file is empty".into());
                }
            }
            if !has_message_file {
                return Err("event log source has no EventMessageFile".into());
            }
            Ok(())
        }
        CuratedRegistryFamily::MsConfigStartupReg => {
            let command = values
                .iter()
                .find(|value| value.name.eq_ignore_ascii_case("command"))
                .ok_or_else(|| "MSConfig entry has no command".to_string())?;
            let command = command
                .as_str()
                .ok_or_else(|| "MSConfig command is not a string".to_string())?;
            parse_evidence_path(command, true, install_key)
                .ok_or_else(|| "MSConfig command is outside the install folder".to_string())?;
            if let Some(item) = values
                .iter()
                .find(|value| value.name.eq_ignore_ascii_case("item"))
            {
                let raw = item
                    .as_str()
                    .ok_or_else(|| "MSConfig item is not a string".to_string())?;
                if looks_like_path(raw) && parse_evidence_path(raw, false, install_key).is_none() {
                    return Err("MSConfig item is outside the install folder".into());
                }
            }
            Ok(())
        }
        _ => Err("not a curated key family".into()),
    }
}

pub(crate) fn value_matches(expected: &RegistryValue, actual: &RegistryValue) -> bool {
    expected.name.eq_ignore_ascii_case(&actual.name)
        && expected.raw_type == actual.raw_type
        && expected.raw_bytes == actual.raw_bytes
}

pub(crate) fn value_sets_match(expected: &[RegistryValue], actual: &[RegistryValue]) -> bool {
    if expected.len() != actual.len() {
        return false;
    }
    let mut remaining: Vec<&RegistryValue> = actual.iter().collect();
    for value in expected {
        let Some(index) = remaining
            .iter()
            .position(|candidate| value_matches(value, candidate))
        else {
            return false;
        };
        remaining.swap_remove(index);
    }
    remaining.is_empty()
}

pub(crate) fn verify_curated_key_live(
    reader: &dyn RegistryReader,
    evidence: &CuratedRegistryEvidence,
    install_key: &InstallKey<'_>,
) -> Result<(), String> {
    if !evidence.family.is_key() {
        return Err("not a curated key family".into());
    }
    let subkeys = reader
        .subkeys(&evidence.key)
        .map_err(|error| format!("curated registry key could not be verified: {error}"))?;
    if !subkeys.is_empty() {
        return Err("curated registry key gained a subkey".into());
    }
    let values = reader
        .values(&evidence.key)
        .map_err(|error| format!("curated registry key could not be verified: {error}"))?;
    if !value_sets_match(&evidence.values, &values) {
        return Err("curated registry key values changed".into());
    }
    validate_curated_key(evidence.family, &evidence.key, &values, install_key)
}

pub(crate) fn validate_exclusive_install_dir<'a>(
    install: &Path,
    safety: &SafetyEngine<'a>,
) -> Result<InstallKey<'a>, String> {
    let raw = install.to_string_lossy();
    if raw.trim().is_empty() {
        return Err("install folder is empty".into());
    }
    if extract_drive_letter(&raw).is_none() || is_non_disk_path(install) {
        return Err("install folder is not a local drive path".into());
    }
    let paths = safety.paths;
    if let Some(reason) = super::lexical_path_syntax_reason(install) {
        return Err(reason);
    }
    let key = ownership_key(safety.fs, install).ok_or("cannot resolve install folder alias")?;
    if key.contains('%') {
        return Err("install folder contains an unresolved environment variable".into());
    }
    if !is_specific_install_root(&key) {
        return Err("install folder is a generic or drive root".into());
    }
    let lower = key.to_ascii_lowercase();
    let segments: Vec<&str> = lower.split('\\').collect();
    if segments.contains(&"common files") {
        return Err("install folder is inside shared Common Files".into());
    }
    if segments
        .windows(2)
        .any(|pair| pair[0] == "windows" && pair[1] == "system32")
    {
        return Err("install folder is a Windows system directory".into());
    }
    let normalized = |path: &Path| normalize_path_key(&super::normalized_path(safety.fs, path));
    if let Some(windows) = &paths.windows_dir {
        if path_is_within(&lower, &normalized(windows)) {
            return Err("install folder is inside Windows".into());
        }
    }
    for root in [&paths.common_program_files, &paths.common_program_files_x86]
        .into_iter()
        .flatten()
    {
        if path_is_within(&lower, &normalized(root)) {
            return Err("install folder is inside shared Common Files".into());
        }
    }
    for (label, root) in [
        ("Program Files", &paths.program_files),
        ("Program Files (x86)", &paths.program_files_x86),
        ("ProgramData", &paths.program_data),
        ("user profile", &paths.user_profile),
        ("AppData", &paths.appdata),
        ("LocalAppData", &paths.local_appdata),
        ("Public", &paths.public_root),
    ] {
        let Some(root) = root else { continue };
        let root = normalized(root);
        if lower == root || path_is_within(&root, &lower) {
            return Err(format!("install folder is a protected {label} root"));
        }
    }
    if let Some(reason) =
        safety
            .protection
            .reason_with_key(&key, install, &PathRole::InstallDirectory)
    {
        return Err(reason);
    }
    if let Some(conflict) = safety
        .shared
        .path_conflict(&key, &PathRole::InstallDirectory)
    {
        return Err(conflict);
    }
    Ok(InstallKey { key, fs: safety.fs })
}

pub(crate) fn curated_install_key<'a>(
    app: &AppEntry,
    evidence: &CuratedRegistryEvidence,
    safety: &SafetyEngine<'a>,
) -> Result<InstallKey<'a>, String> {
    let Some(current) = &app.install_location else {
        return Err("removed application has no install folder".into());
    };
    if ownership_key(safety.fs, current) != ownership_key(safety.fs, &evidence.install_dir) {
        return Err("removed application install folder changed".into());
    }
    validate_exclusive_install_dir(&evidence.install_dir, safety)
}

pub(crate) fn curated_key_assessment(
    app: &AppEntry,
    key: &RegistryKey,
    evidence: &CuratedRegistryEvidence,
    safety: &SafetyEngine<'_>,
) -> SafetyAssessment {
    let blocked = |reason: String| SafetyAssessment {
        level: ConfidenceLevel::Bad,
        hard_blocked: true,
        reasons: vec![reason],
        stats: None,
    };
    if !evidence.family.is_key() || evidence.key != *key {
        return blocked("curated registry evidence does not match the key".into());
    }
    let install_key = match curated_install_key(app, evidence, safety) {
        Ok(key) => key,
        Err(reason) => return blocked(reason),
    };
    if let Some(reason) = safety.shared.registry_conflict(key) {
        return blocked(reason);
    }
    if let Err(reason) = validate_curated_key(evidence.family, key, &evidence.values, &install_key)
    {
        return blocked(reason);
    }
    SafetyAssessment {
        level: ConfidenceLevel::Good,
        hard_blocked: false,
        reasons: vec!["curated registry leaf matched the removed application".into()],
        stats: None,
    }
}

pub(crate) fn curated_value_assessment(
    app: &AppEntry,
    evidence: &CuratedRegistryEvidence,
    safety: &SafetyEngine<'_>,
) -> Result<(), String> {
    if !evidence.family.is_value() || evidence.values.len() != 1 {
        return Err("curated registry evidence is not a single value".into());
    }
    let install_key = curated_install_key(app, evidence, safety)?;
    if evidence.family == CuratedRegistryFamily::RegisteredApplications {
        let base = capabilities_base(&evidence.values[0]).ok_or("invalid capabilities path")?;
        if capabilities_conflict(safety, &base)
            || !app.registry_key.as_ref().is_some_and(|app_key| {
                capability_targets(&base)
                    .iter()
                    .any(|key| correlated_owner(app_key, key, Some(install_key.key())))
            })
        {
            return Err("registration has no exclusive owner".into());
        }
    }
    curated_value_path(
        evidence.family,
        &evidence.key,
        &evidence.values[0],
        &install_key,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r12_short_paths_resolve_before_owner_checks() {
        #[cfg(windows)]
        {
            let short = Path::new(r"C:\PROGRA~1");
            if short.is_dir() {
                let canonical = std::fs::canonicalize(short).unwrap();
                if !canonical.to_string_lossy().contains('~') {
                    assert_eq!(
                        ownership_key(&crate::ports::RealFileSystem, short),
                        Some(normalize_path_key(&canonical))
                    );
                }
            }
        }
        use crate::test_support::InMemoryFileSystem;
        let root = Path::new(r"C:\Fixture");
        let paths = crate::paths::SystemPaths::for_test(root);
        let long = root.join(r"Program Files\Demo Editor");
        let short = root.join(r"PROGRA~1\DEMOED~1");
        let fs = InMemoryFileSystem::new()
            .with_canonical_alias(&short, &long)
            .with_file(long.join("app.exe"), b"app");
        let safety = SafetyEngine::new(&fs, &paths, &[]);
        let key = validate_exclusive_install_dir(&short, &safety).unwrap();
        assert_eq!(key.key, normalize_path_key(&long));
        assert!(
            parse_evidence_path(&short.join("gone.exe").to_string_lossy(), false, &key).is_some()
        );
        assert!(parse_evidence_path(r"C:\Fixture\UNKNOWN~1\gone.exe", false, &key).is_none());
        let mut owner = AppEntry::new("other", "Remaining", crate::model::AppSource::Registry);
        owner.install_location = Some(short);
        let remaining = [owner];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        assert!(validate_exclusive_install_dir(&long, &safety).is_err());
    }

    #[test]
    fn curated_roots_exclude_shared_and_broad_sources() {
        for root in CURATED_REGISTRY_ROOTS {
            let path = root.path.to_ascii_lowercase();
            for forbidden in ["shareddlls", "userassist", r"installer\folders", "\\clsid"] {
                assert!(
                    !path.contains(forbidden),
                    "{} must not contain {forbidden}",
                    root.path
                );
            }
        }
        let families: std::collections::BTreeSet<_> = CURATED_REGISTRY_ROOTS
            .iter()
            .map(|root| root.family)
            .collect();
        assert_eq!(families.len(), 8);
    }

    #[test]
    fn leaf_allowlist_is_narrow() {
        assert!(curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\app.exe"
        ));
        assert!(!curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"
        ));
        assert!(!curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\app.txt"
        ));
        assert!(!curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\app.exe\child"
        ));
        assert!(curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application\Source"
        ));
        assert!(!curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application"
        ));
        assert!(curated_leaf_allowed(
            RegistryHive::Hklm,
            r"SOFTWARE\Microsoft\Shared Tools\MSConfig\startupreg\Entry"
        ));
    }
}
