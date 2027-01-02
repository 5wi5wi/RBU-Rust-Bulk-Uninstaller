//! Narrow, review-only targets. Shared registry roots never become tree candidates.
use super::{JunkCandidate, JunkFailure, JunkKind, JunkReport, JunkScanner, ScanWarningReason};
use std::path::PathBuf;

use crate::model::AppEntry;
use crate::ports::{
    RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryValueKind, RegistryView,
    RegistryWriter,
};
use crate::safety::{
    capabilities_base, capabilities_exclusive, capability_targets, shared_data_name,
    ConfidenceLevel, CuratedRegistryEvidence, CuratedRegistryFamily,
};
use crate::util::{app_name_variants, normalize_name_key, stable_id};

pub trait TaskFolders: Send + Sync {
    fn is_empty(&self, name: &str) -> Result<bool, String>;
    fn remove_empty(&self, name: &str) -> Result<(), String>;
}

const REGISTERED: &str = r"Software\RegisteredApplications";
const URLS: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations";
const PACKAGES: &str = r"software\classes\local settings\software\microsoft\windows\currentversion\appmodel\repository\packages\";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration(Target, String, Option<CuratedValue>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct CuratedValue {
    family: CuratedRegistryFamily,
    exact: bool,
    review: bool,
    reason: String,
    app_registry_key: Option<RegistryKey>,
    install_key: String,
    evidence: CuratedRegistryEvidence,
}

fn still_installed(name: &str, remaining: &[AppEntry]) -> bool {
    let product = normalize_name_key(name);
    remaining.iter().any(|app| {
        // Inventory display names can differ entirely from a Store package
        // identity. Match across versions, architectures and localized labels.
        let package = app
            .id
            .strip_prefix("appx:")
            .and_then(|s| s.split_once('_'))
            .map(|(name, _)| name.to_lowercase());
        package.is_some_and(|id| id == product || id.rsplit('.').next() == Some(&product))
            || app_name_variants(&app.display_name).contains(&product)
            || app
                .publisher
                .as_ref()
                .is_some_and(|p| normalize_name_key(p) == product)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Empty(RegistryKey),
    Stale(RegistryKey, RegistryValue),
    Folder(String),
}

fn key(hive: RegistryHive, path: impl Into<String>) -> RegistryKey {
    RegistryKey::new(hive, RegistryView::Native64, path)
}

fn registry_hive(hive: RegistryHive) -> &'static str {
    match hive {
        RegistryHive::Hklm => "hklm",
        RegistryHive::Hkcu => "hkcu",
    }
}

fn registry_view(view: RegistryView) -> &'static str {
    match view {
        RegistryView::Native64 => "native64",
        RegistryView::Native32 => "native32",
    }
}

fn same_raw_value(left: &RegistryValue, right: &RegistryValue) -> bool {
    left.name.eq_ignore_ascii_case(&right.name)
        && left.raw_type == right.raw_type
        && left.raw_bytes == right.raw_bytes
}

// A user-entered name can only identify a single leaf, never a namespace.
fn specific(name: &str) -> bool {
    let lower = normalize_name_key(name);
    name.chars().filter(|c| c.is_alphanumeric()).count() >= 3
        && name.trim() == name
        && !name.ends_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._+-()".contains(c))
        && !shared_data_name(&lower)
        && !matches!(
            lower.as_str(),
            "registeredapplications"
                | "urlassociations"
                | "classes"
                | "policies"
                | "wow6432node"
                | "clients"
                | "system"
                | "default"
                | "vendors"
                | "tasks"
                | "office"
                | "mozilla"
                | "microsoftedge"
                | "update"
                | "updater"
                | "startup"
                | "applications"
                | "explorer"
        )
}

fn stale_target(value: &RegistryValue, product: &str) -> bool {
    if value.kind != RegistryValueKind::String
        || value.name.is_empty()
        || value.name.chars().any(char::is_control)
    {
        return false;
    }
    let Some(path) = value.as_str() else {
        return false;
    };
    if path.chars().any(|c| c.is_control() || "[]/:\"".contains(c))
        || path
            .split('\\')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return false;
    }
    let path = path.to_lowercase();
    let Some(base) = path.strip_suffix(r"\capabilities") else {
        return false;
    };
    if let Some(package) = base.strip_prefix(PACKAGES) {
        let Some((id, app)) = package.split_once('\\') else {
            return false;
        };
        let Some((identity, _)) = id.split_once('_') else {
            return false;
        };
        // The publisher alone is never evidence. Require the exact package
        // product and app id, allowing a generic App id for packaged apps.
        return (identity == product || identity.rsplit('.').next() == Some(product))
            && (app == product || app == "app");
    }
    base == format!(r"software\{product}")
        || matches!(base.split('\\').collect::<Vec<_>>().as_slice(),
            ["software", "clients", _, leaf] if *leaf == product)
}

impl Registration {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn curated_value(
        family: CuratedRegistryFamily,
        app: &AppEntry,
        key: RegistryKey,
        value: RegistryValue,
        install_dir: PathBuf,
        install_key: String,
        exact: bool,
        review: bool,
        reason: String,
    ) -> Self {
        let evidence = CuratedRegistryEvidence {
            family,
            install_dir,
            key: key.clone(),
            values: vec![value.clone()],
        };
        Self(
            Target::Stale(key, value),
            app.display_name.clone(),
            Some(CuratedValue {
                family,
                exact,
                review,
                reason,
                app_registry_key: app.registry_key.clone(),
                install_key,
                evidence,
            }),
        )
    }

    pub(super) fn backup(&self) -> Option<(&RegistryKey, Option<&RegistryValue>)> {
        match &self.0 {
            Target::Empty(k) => Some((k, None)),
            Target::Stale(k, v) => Some((k, Some(v))),
            Target::Folder(_) => None,
        }
    }

    pub fn machine_wide(&self) -> bool {
        self.backup()
            .is_some_and(|(k, _)| k.hive == RegistryHive::Hklm)
    }

    pub fn empty_key(&self) -> Option<&RegistryKey> {
        if let Target::Empty(k) = &self.0 {
            Some(k)
        } else {
            None
        }
    }

    fn claimed_by_other(&self, remaining: &[AppEntry]) -> bool {
        match &self.0 {
            Target::Empty(key) => {
                crate::safety::registration_claimed(std::slice::from_ref(key), remaining)
            }
            Target::Stale(_, value) if self.2.is_none() => {
                capabilities_base(value).is_some_and(|base| {
                    crate::safety::registration_claimed(&capability_targets(&base), remaining)
                })
            }
            _ => false,
        }
    }

    pub(super) fn matches(
        &self,
        app: &AppEntry,
        candidate: &JunkCandidate,
        remaining: &[AppEntry],
    ) -> bool {
        let expected = self.candidate(app);
        self.1 == app.display_name
            && !still_installed(&self.1, remaining)
            && !self.claimed_by_other(remaining)
            && candidate.kind == expected.kind
            && candidate.id == expected.id
            && candidate.display == expected.display
            && candidate.app_ids == expected.app_ids
            && candidate.confidence == expected.confidence
            && candidate.exact_auto_select == expected.exact_auto_select
            && candidate.requires_review == expected.requires_review
            && candidate.selected_by_default == expected.selected_by_default
            && candidate.curated == expected.curated
    }

    pub(super) fn candidate(&self, app: &AppEntry) -> JunkCandidate {
        let prefix = |k: &RegistryKey| {
            let hive = if k.hive == RegistryHive::Hkcu {
                "HKCU"
            } else {
                "HKLM"
            };
            format!(r"{hive}\{}", k.path)
        };
        let (kind, display, reason) = match &self.0 {
            Target::Empty(k) => (
                JunkKind::EmptyRegistryKey,
                prefix(k),
                "This key has no values or subkeys.".into(),
            ),
            Target::Stale(k, v) => (
                JunkKind::RegisteredApplication,
                format!(r"{} → {}", prefix(k), v.name),
                {
                    if let Some(curated) = &self.2 {
                        curated.reason.clone()
                    } else {
                        let version = v
                            .as_str()
                            .and_then(|path| path.split('\\').nth_back(2))
                            .and_then(|id| id.split('_').nth(1))
                            .filter(|s| {
                                !s.is_empty()
                                    && s.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
                            })
                            .map(|s| format!(" {s}"))
                            .unwrap_or_default();
                        format!(
                            "Old registration for {}{}. Its target is missing. Only this value will be removed.",
                            app.display_name, version
                        )
                    }
                },
            ),
            Target::Folder(n) => (
                JunkKind::TaskFolder,
                format!(r"Task Scheduler\{n}"),
                "No tasks or subfolders found, including hidden tasks. Removal is permanent."
                    .into(),
            ),
        };
        let id = match &self.0 {
            Target::Stale(key, value) => {
                let key_path = key.path.to_ascii_lowercase();
                let value_name = value.name.to_ascii_lowercase();
                stable_id(
                    "junk",
                    &[
                        kind.tag(),
                        registry_hive(key.hive),
                        registry_view(key.view),
                        &key_path,
                        &value_name,
                    ],
                )
            }
            _ => stable_id("junk", &[kind.tag(), &display.to_lowercase()]),
        };
        let curated = self.2.as_ref();
        JunkCandidate {
            id,
            app_ids: vec![app.id.clone()],
            kind,
            display,
            registration: Some(self.clone()),
            curated: curated.map(|value| value.evidence.clone()),
            registry_key: None,
            path: None,
            target: None,
            size_bytes: None,
            file_count: None,
            contents: None,
            confidence: if curated.is_some_and(|value| value.exact) {
                ConfidenceLevel::Good
            } else {
                ConfidenceLevel::Questionable
            },
            match_reason: reason.clone(),
            exact_auto_select: curated.is_some_and(|value| value.exact),
            hard_blocked: false,
            reasons: vec![reason],
            selected_by_default: curated.is_some_and(|value| value.exact && !value.review),
            requires_review: curated.is_none_or(|value| value.review),
            public_launcher: false,
            manual_only: false,
            reparse_point: false,
        }
    }

    pub(super) fn current(
        &self,
        reader: &dyn RegistryReader,
        tasks: Option<&dyn TaskFolders>,
    ) -> Result<bool, String> {
        let exists = |k: &RegistryKey| reader.key_exists(k).map_err(|e| e.to_string());
        match &self.0 {
            Target::Folder(name) => tasks.ok_or("Task Scheduler unavailable")?.is_empty(name),
            Target::Empty(k) => {
                if !exists(k)? {
                    return Ok(false);
                }
                if let Some(scheme) = k.path.strip_prefix(&format!("{URLS}\\")) {
                    for hive in [RegistryHive::Hkcu, RegistryHive::Hklm] {
                        if exists(&key(hive, format!(r"Software\Classes\{scheme}")))? {
                            return Ok(false);
                        }
                    }
                }
                Ok(reader.subkeys(k).map_err(|e| e.to_string())?.is_empty()
                    && reader.values(k).map_err(|e| e.to_string())?.is_empty())
            }
            Target::Stale(k, v) => {
                if let Some(curated) = &self.2 {
                    let present = match reader.values(k) {
                        Ok(values) => values.iter().any(|value| same_raw_value(value, v)),
                        Err(error) if error.is_not_found() => false,
                        Err(error) => return Err(error.to_string()),
                    };
                    if !present {
                        return Ok(false);
                    }
                    if curated.family == CuratedRegistryFamily::RegisteredApplications {
                        let base = capabilities_base(v).ok_or("Invalid registration")?;
                        return capabilities_exclusive(
                            reader,
                            curated.app_registry_key.as_ref(),
                            &base,
                            Some(&curated.install_key),
                        )
                        .map_err(|error| error.to_string());
                    }
                    return Ok(true);
                }
                let path = v.as_str().ok_or("Invalid registration")?;
                for target in capability_targets(path) {
                    if exists(&target)? {
                        return Ok(false);
                    }
                }
                match reader.values(k) {
                    Ok(values) => Ok(values.iter().any(|value| same_raw_value(value, v))),
                    Err(error) if error.is_not_found() => Ok(false),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
    }

    pub(super) fn remove(
        &self,
        reader: &dyn RegistryReader,
        writer: &dyn RegistryWriter,
        tasks: Option<&dyn TaskFolders>,
        remaining: &[AppEntry],
    ) -> Result<(), String> {
        if still_installed(&self.1, remaining) || self.claimed_by_other(remaining) {
            return Err("Application is installed again. Scan again.".into());
        }
        match self.current(reader, tasks) {
            Ok(true) => {}
            Ok(false) => {
                if self.already_absent(reader)? {
                    return Ok(());
                }
                return Err("Registration changed. Scan again.".into());
            }
            Err(message) => {
                return Err(message);
            }
        }
        match &self.0 {
            Target::Empty(k) => writer.delete_empty_key(k),
            Target::Stale(k, v) => writer.delete_matching_value(k, v),
            Target::Folder(name) => {
                return tasks
                    .ok_or("Task Scheduler unavailable")?
                    .remove_empty(name)
            }
        }
        .map_err(|e| e.to_string())
    }

    pub(super) fn already_absent(&self, reader: &dyn RegistryReader) -> Result<bool, String> {
        match &self.0 {
            Target::Folder(_) => Ok(false),
            Target::Empty(key) => match reader.key_exists(key) {
                Ok(exists) => Ok(!exists),
                Err(error) => Err(error.to_string()),
            },
            Target::Stale(key, value) => match reader.values(key) {
                Ok(values) => {
                    if self.2.is_some() {
                        // A changed value with the same name is not "already
                        // absent": leave it alone and ask for a new scan.
                        Ok(!values
                            .iter()
                            .any(|actual| actual.name.eq_ignore_ascii_case(&value.name)))
                    } else {
                        Ok(!values.iter().any(|actual| same_raw_value(actual, value)))
                    }
                }
                Err(error) if error.is_not_found() => Ok(true),
                Err(error) => Err(error.to_string()),
            },
        }
    }
}

impl JunkScanner {
    /// A removed task proves which folder to check, independently of its
    /// executable. This alone never authorizes registry or file discovery.
    pub fn scan_task_folder(
        &self,
        app: &AppEntry,
        remaining: &[AppEntry],
        tasks: &dyn TaskFolders,
        report: &mut JunkReport,
    ) {
        if self.depth == crate::junk::JunkScanDepth::Safe {
            return;
        }
        let name = &app.display_name;
        if specific(name) && !still_installed(name, remaining) {
            let registration = Registration(Target::Folder(name.clone()), name.clone(), None);
            self.offer_registration(registration, tasks, app, report);
        }
    }

    fn offer_registration(
        &self,
        registration: Registration,
        tasks: &dyn TaskFolders,
        app: &AppEntry,
        report: &mut JunkReport,
    ) {
        let candidate = registration.candidate(app);
        if report
            .candidates
            .iter()
            .any(|existing| existing.id == candidate.id)
        {
            return;
        }
        match registration.current(self.registry.as_ref(), Some(tasks)) {
            Ok(true) => report.candidates.push(candidate),
            Ok(false) => (),
            Err(message) => report.failures.push(JunkFailure::warning(
                "Startup registrations",
                registration.candidate(app).display,
                ScanWarningReason::Other,
                message,
            )),
        }
    }

    /// Only call following an ownership check for this exact removed name.
    pub fn scan_registrations(
        &self,
        app: &AppEntry,
        remaining: &[AppEntry],
        tasks: &dyn TaskFolders,
        report: &mut JunkReport,
    ) {
        if self.depth == crate::junk::JunkScanDepth::Safe {
            return;
        }
        let name = app.display_name.as_str();
        if !specific(name) || still_installed(name, remaining) {
            return;
        }
        let product = name.to_lowercase();
        let mut targets = vec![Target::Folder(name.into())];
        for hive in [RegistryHive::Hkcu, RegistryHive::Hklm] {
            for leaf in [name.to_owned(), format!("{name}-Production")] {
                if leaf == name || !still_installed(&leaf, remaining) {
                    targets.push(Target::Empty(key(hive, format!(r"Software\{leaf}"))));
                }
            }
            let root = key(hive, REGISTERED);
            match self.registry.values(&root) {
                Ok(values) => targets.extend(
                    values
                        .into_iter()
                        .filter(|v| stale_target(v, &product))
                        .map(|v| Target::Stale(root.clone(), v)),
                ),
                Err(e) if matches!(e.code, 2 | 3) => (),
                Err(e) => report.failures.push(JunkFailure::warning(
                    if hive == RegistryHive::Hklm {
                        "Registry (Machine)"
                    } else {
                        "Registry (User)"
                    },
                    REGISTERED,
                    if e.is_access_denied() {
                        ScanWarningReason::AccessDenied
                    } else {
                        ScanWarningReason::IoError
                    },
                    e.to_string(),
                )),
            }
        }
        if product
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        {
            for scheme in [product.clone(), format!("com.{product}")] {
                targets.push(Target::Empty(key(
                    RegistryHive::Hkcu,
                    format!(r"{URLS}\{scheme}"),
                )));
            }
        }
        for target in targets {
            let registration = Registration(target, name.to_owned(), None);
            if registration.claimed_by_other(remaining) {
                continue;
            }
            self.offer_registration(registration, tasks, app, report);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use crate::ports::{RegistryData, RegistryError};

    struct EmptyRegistry;
    impl RegistryReader for EmptyRegistry {
        fn subkeys(&self, _: &RegistryKey) -> Result<Vec<String>, RegistryError> {
            Ok(Vec::new())
        }
        fn values(&self, _: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
            Ok(Vec::new())
        }
    }

    struct NoWriter;
    impl RegistryWriter for NoWriter {
        fn delete_tree(&self, _: &RegistryKey) -> Result<(), RegistryError> {
            panic!("a reinstalled application must be refused before any delete")
        }
    }

    struct NoTasks;
    impl TaskFolders for NoTasks {
        fn is_empty(&self, _: &str) -> Result<bool, String> {
            panic!("a reinstalled application must be refused before any task check")
        }
        fn remove_empty(&self, _: &str) -> Result<(), String> {
            panic!("a reinstalled application must be refused before any task delete")
        }
    }

    #[test]
    fn remove_refuses_a_reinstalled_application() {
        let registration = Registration(Target::Folder("Demo".into()), "Demo".into(), None);
        let app = AppEntry::new("id", "Demo", AppSource::Orphaned);
        let error = registration
            .remove(&EmptyRegistry, &NoWriter, Some(&NoTasks), &[app])
            .unwrap_err();
        assert!(error.contains("installed again"), "{error}");
    }

    #[test]
    fn r12_legacy_registration_is_kept_for_a_differently_named_owner() {
        let mut owner = AppEntry::new("other", "Reader", AppSource::Registry);
        owner.registry_key = Some(RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"Software\Demo\Plugin",
        ));
        let target = Target::Stale(
            key(RegistryHive::Hkcu, REGISTERED),
            crate::test_support::string_value("Demo", r"Software\Demo\Capabilities"),
        );
        let registration = Registration(target, "Demo".into(), None);
        assert!(registration.claimed_by_other(&[owner]));
    }

    #[test]
    fn stale_value_error_from_the_other_hive_is_not_reconciled() {
        struct DeniedHive;
        impl RegistryReader for DeniedHive {
            fn subkeys(&self, _: &RegistryKey) -> Result<Vec<String>, RegistryError> {
                Ok(Vec::new())
            }
            fn values(&self, _: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
                Ok(Vec::new())
            }
            fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
                if key.path == r"Software\Denied" {
                    Err(RegistryError::new(5, "access is denied"))
                } else {
                    Ok(false)
                }
            }
        }
        let value = RegistryValue::new(
            "Demo",
            RegistryValueKind::String,
            RegistryData::String(r"Software\Denied".into()),
        );
        let registration = Registration(
            Target::Stale(
                key(RegistryHive::Hkcu, r"Software\RegisteredApplications"),
                value,
            ),
            "Demo".into(),
            None,
        );
        let error = registration
            .remove(&DeniedHive, &NoWriter, Some(&NoTasks), &[])
            .unwrap_err();
        assert!(error.contains("access is denied"), "{error}");
    }
}
