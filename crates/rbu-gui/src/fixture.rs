//! Deterministic in-memory data for `--fixture` and the headless screen
//! renderer. Nothing here reads the host: no registry, filesystem, process,
//! icon, worker, or update-thread access.

use std::path::PathBuf;

use rbu_core::{
    AppEntry, AppSource, Architecture, CertificateStatus, ConfidenceLevel, InstallerType,
    JunkCandidate, JunkFailure, JunkKind, QueueItemStatus, QueueResult, QuietSupport, RegistryHive,
    RegistryKey, RegistryView, ScanWarningReason, StartupEntry, StartupListing, StartupScope,
    StartupSource,
};

use crate::i18n::UiLanguage;
use crate::state::settings::{PersistedState, Tab, ThemeSetting};
use crate::state::view_model::AppListModel;
use crate::state::wizard::{WizardState, WizardStep};
use crate::ui::startup::StartupUiState;

pub const CATALOG_APP_ID: &str = "fixture:catalog";
pub const TAMPERED_APP_ID: &str = "fixture:tampered";
pub const CONTOSO_APP_ID: &str = "fixture:contoso";
pub const MSI_APP_ID: &str = "fixture:msi";
pub const STORE_APP_ID: &str = "fixture:store";
pub const STEAM_APP_ID: &str = "fixture:steam";
pub const ORPHANED_APP_ID: &str = "fixture:orphaned";
pub const PROTECTED_APP_ID: &str = "fixture:protected";
pub const UNCHECKED_APP_ID: &str = "fixture:unchecked";

pub const STARTUP_MISSING_ID: &str = "fixture:startup:missing";

/// Location label of the scan-warning row the renderer expands.
pub const LEFTOVER_WARNING_LABEL: &str = "Task Scheduler";

/// The six screens `--render-screens` emits, in output order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    AppsMain,
    AppsInspector,
    Startup,
    WizardProgress,
    WizardLeftovers,
    Settings,
}

impl Screen {
    pub const ALL: [Self; 6] = [
        Self::AppsMain,
        Self::AppsInspector,
        Self::Startup,
        Self::WizardProgress,
        Self::WizardLeftovers,
        Self::Settings,
    ];

    /// File-name stem used as `{stem}-{theme}.png`.
    pub fn file_stem(self) -> &'static str {
        match self {
            Self::AppsMain => "apps-main",
            Self::AppsInspector => "apps-inspector",
            Self::Startup => "startup",
            Self::WizardProgress => "wizard-progress",
            Self::WizardLeftovers => "wizard-leftovers",
            Self::Settings => "settings",
        }
    }
}

/// Persisted UI state for a fixture launch: dark, onboarding already done, and
/// the treemap open only where the screen needs it.
pub fn persisted_state(screen: Screen) -> PersistedState {
    PersistedState {
        theme: ThemeSetting::Dark,
        onboarding_completed: true,
        show_treemap: matches!(screen, Screen::AppsMain),
        last_tab: if matches!(screen, Screen::Startup) {
            Tab::Startup
        } else {
            Tab::Applications
        },
        ..PersistedState::default()
    }
}

/// Applications covering every source family the sidebar exposes, every
/// certificate state the table and Inspector show, and one protected app.
pub fn apps() -> Vec<AppEntry> {
    let mut apps = Vec::new();

    let mut catalog = AppEntry::new(CATALOG_APP_ID, "Adventure Works Planner", AppSource::Msi);
    catalog.publisher = Some("Adventure Works Software".into());
    catalog.version = Some("4.8.2".into());
    catalog.install_date = rbu_core::util::parse_install_date("2025-02-18");
    catalog.install_location = Some(PathBuf::from(r"C:\Program Files\Adventure Works\Planner"));
    catalog.uninstall_string =
        Some(r#""C:\Program Files\Adventure Works\Planner\PlannerSetup.exe" /uninstall"#.into());
    catalog.quiet_uninstall_string = Some(
        r#""C:\Program Files\Adventure Works\Planner\PlannerSetup.exe" /uninstall /quiet /norestart"#
            .into(),
    );
    catalog.quiet_support = QuietSupport::Supported;
    catalog.estimated_size_bytes = Some(486_539_264);
    catalog.installer_type = InstallerType::Msi;
    catalog.architecture = Architecture::X64;
    catalog.msi_registered = true;
    catalog.certificate_status = CertificateStatus::Valid;
    catalog.certificate_signer = Some("Microsoft Windows".into());
    catalog.certificate_catalog_signed = true;
    apps.push(catalog);

    let mut tampered = AppEntry::new(
        TAMPERED_APP_ID,
        "Apex CleanBoost Toolbar",
        AppSource::Registry,
    );
    tampered.publisher = Some("Apex Utilities".into());
    tampered.version = Some("3.1.0.7".into());
    tampered.install_date = rbu_core::util::parse_install_date("2024-11-02");
    tampered.install_location = Some(PathBuf::from(r"C:\Program Files (x86)\Apex\CleanBoost"));
    tampered.uninstall_string =
        Some(r#""C:\Program Files (x86)\Apex\CleanBoost\uninstall.exe""#.into());
    tampered.quiet_support = QuietSupport::Unsupported;
    tampered.estimated_size_bytes = Some(48_234_496);
    tampered.installer_type = InstallerType::Unknown;
    tampered.architecture = Architecture::X86;
    tampered.certificate_status = CertificateStatus::Tampered;
    tampered.certificate_signer = Some("Apex Utilities".into());
    apps.push(tampered);

    let mut contoso = AppEntry::new(CONTOSO_APP_ID, "Contoso Studio 2026", AppSource::Registry);
    contoso.publisher = Some("Contoso Software Ltd.".into());
    contoso.version = Some("2026.1.4".into());
    contoso.install_date = rbu_core::util::parse_install_date("2026-01-12");
    contoso.install_location = Some(PathBuf::from(
        r"C:\Program Files\Contoso\Contoso Studio 2026\Components\Studio\bin",
    ));
    contoso.uninstall_string =
        Some(r#""C:\Program Files\Contoso\Contoso Studio 2026\uninstall.exe" /S"#.into());
    contoso.quiet_uninstall_string = Some(
        r#""C:\Program Files\Contoso\Contoso Studio 2026\uninstall.exe" /S /norestart"#.into(),
    );
    contoso.quiet_support = QuietSupport::Supported;
    contoso.estimated_size_bytes = Some(1_204_321_024);
    contoso.installer_type = InstallerType::InnoSetup;
    contoso.architecture = Architecture::X64;
    contoso.certificate_status = CertificateStatus::Valid;
    contoso.certificate_signer = Some("Contoso Software Ltd.".into());
    apps.push(contoso);

    let mut msi = AppEntry::new(MSI_APP_ID, "Fabrikam Office Suite 2024", AppSource::Msi);
    msi.publisher = Some("Fabrikam Corporation".into());
    msi.version = Some("2024.16.3".into());
    msi.install_date = rbu_core::util::parse_install_date("2024-09-30");
    msi.install_location = Some(PathBuf::from(
        r"C:\Program Files\Fabrikam\Office Suite 2024\Program Files\Office",
    ));
    msi.uninstall_string = Some(r#"MsiExec.exe /X{8F3B2C1A-7D44-4E0B-9A2E-6C5D4B3A2910}"#.into());
    msi.quiet_uninstall_string =
        Some(r#"MsiExec.exe /X{8F3B2C1A-7D44-4E0B-9A2E-6C5D4B3A2910} /qn"#.into());
    msi.quiet_support = QuietSupport::Supported;
    msi.estimated_size_bytes = Some(812_646_400);
    msi.installer_type = InstallerType::Msi;
    msi.architecture = Architecture::X64;
    msi.msi_registered = true;
    msi.certificate_status = CertificateStatus::Valid;
    msi.certificate_signer = Some("Fabrikam Corporation".into());
    apps.push(msi);

    let mut unchecked = AppEntry::new(UNCHECKED_APP_ID, "Fabrikam Notes", AppSource::Registry);
    unchecked.publisher = Some("Fabrikam Corporation".into());
    unchecked.version = Some("2.3.1".into());
    unchecked.install_location = Some(PathBuf::from(r"C:\Program Files\Fabrikam\Notes"));
    unchecked.uninstall_string =
        Some(r#""C:\Program Files\Fabrikam\Notes\uninstall.exe" /uninstall"#.into());
    unchecked.quiet_support = QuietSupport::Uncertain;
    unchecked.estimated_size_bytes = Some(73_400_320);
    unchecked.installer_type = InstallerType::Nsis;
    unchecked.architecture = Architecture::X64;
    unchecked.certificate_status = CertificateStatus::Unchecked;
    apps.push(unchecked);

    let mut orphaned = AppEntry::new(ORPHANED_APP_ID, "Legacy Helper 3.2", AppSource::Orphaned);
    orphaned.publisher = Some("Legacy Tools".into());
    orphaned.version = Some("3.2.0".into());
    orphaned.install_location = Some(PathBuf::from(r"C:\Program Files (x86)\Legacy Helper"));
    orphaned.uninstall_string =
        Some(r#""C:\Program Files (x86)\Legacy Helper\uninstall.exe""#.into());
    orphaned.quiet_support = QuietSupport::Unsupported;
    orphaned.estimated_size_bytes = Some(12_582_912);
    orphaned.installer_type = InstallerType::Unknown;
    orphaned.architecture = Architecture::X86;
    orphaned.is_orphaned = true;
    orphaned.certificate_status = CertificateStatus::Unsigned;
    apps.push(orphaned);

    let mut store = AppEntry::new(STORE_APP_ID, "Northwind Weather", AppSource::AppX);
    store.publisher = Some("Northwind Software".into());
    store.version = Some("2.1.0.0".into());
    store.install_location = Some(PathBuf::from(
        r"C:\Program Files\WindowsApps\Northwind.Weather_2.1.0.0_x64__8wekyb3d8bbwe",
    ));
    store.quiet_support = QuietSupport::Unsupported;
    store.estimated_size_bytes = Some(84_934_656);
    store.installer_type = InstallerType::AppX;
    store.architecture = Architecture::X64;
    store.certificate_status = CertificateStatus::Valid;
    store.certificate_signer = Some("Northwind Software".into());
    apps.push(store);

    let mut steam = AppEntry::new(STEAM_APP_ID, "Pixel Forge", AppSource::Steam);
    steam.publisher = Some("Pixel Forge Studio".into());
    steam.version = Some("1.9.4".into());
    steam.install_location = Some(PathBuf::from(
        r"C:\Program Files (x86)\Steam\steamapps\common\Pixel Forge",
    ));
    steam.uninstall_string =
        Some(r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/224400"#.into());
    steam.quiet_support = QuietSupport::Unsupported;
    steam.estimated_size_bytes = Some(3_198_976_000);
    steam.installer_type = InstallerType::Steam;
    steam.architecture = Architecture::X64;
    steam.certificate_status = CertificateStatus::Unsigned;
    apps.push(steam);

    let mut protected = AppEntry::new(
        PROTECTED_APP_ID,
        "Windows Media Feature Pack",
        AppSource::WindowsFeature,
    );
    protected.publisher = Some("Microsoft Corporation".into());
    protected.version = Some("10.0.26100.1".into());
    protected.quiet_support = QuietSupport::Unsupported;
    protected.estimated_size_bytes = Some(146_800_640);
    protected.installer_type = InstallerType::Unknown;
    protected.architecture = Architecture::X64;
    protected.is_system_component = true;
    protected.certificate_status = CertificateStatus::Valid;
    protected.certificate_signer = Some("Microsoft Windows".into());
    apps.push(protected);

    apps
}

/// The Applications screen model: fixture apps plus the protected app mark.
pub fn apps_model() -> AppListModel {
    let mut model = AppListModel::default();
    model.set_apps(apps(), UiLanguage::En);
    let mut protected = std::collections::BTreeSet::new();
    protected.insert(PROTECTED_APP_ID.to_owned());
    model.set_protected(protected, UiLanguage::En);
    // Windows features are opt-in in the sidebar; the fixture opts in so the
    // protected system app is visible alongside the ordinary rows.
    model.filters.show_windows_features = true;
    model.recompute(UiLanguage::En);
    model
}

#[allow(clippy::too_many_arguments)]
fn startup_entry(
    id: &str,
    name: &str,
    command: &str,
    launch_path: &str,
    missing: bool,
    source: StartupSource,
    scope: StartupScope,
    enabled: bool,
    location: &str,
) -> StartupEntry {
    StartupEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        command: command.to_owned(),
        launch_path: Some(PathBuf::from(launch_path)),
        missing_target: missing.then(|| PathBuf::from(launch_path)),
        task_xml_sha256: None,
        source,
        scope,
        enabled,
        location: location.to_owned(),
    }
}

/// Startup entries with both scopes, all four sources, mixed enabled state and
/// one missing target. Every entry carries a local `launch_path` so warning
/// classification never probes the host filesystem.
pub fn startup_listing() -> StartupListing {
    let entries = vec![
        startup_entry(
            "fixture:startup:contoso",
            "Contoso Studio Sync",
            r#""C:\Program Files\Contoso\Contoso Studio 2026\StudioSync.exe" --background"#,
            r"C:\Program Files\Contoso\Contoso Studio 2026\StudioSync.exe",
            false,
            StartupSource::Run,
            StartupScope::User,
            true,
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        startup_entry(
            "fixture:startup:fabrikam",
            "Fabrikam Updater",
            r#""C:\Program Files\Fabrikam\Office Suite 2024\updater.exe" /silent"#,
            r"C:\Program Files\Fabrikam\Office Suite 2024\updater.exe",
            false,
            StartupSource::Run,
            StartupScope::Machine,
            true,
            r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        startup_entry(
            "fixture:startup:notes",
            "Fabrikam Notes Quick Start",
            r#""C:\Program Files\Fabrikam\Notes\notes.exe" /tray"#,
            r"C:\Program Files\Fabrikam\Notes\notes.exe",
            false,
            StartupSource::StartupFolder,
            StartupScope::User,
            false,
            r"C:\Users\Ada\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Fabrikam Notes.lnk",
        ),
        startup_entry(
            "fixture:startup:updater",
            "Northwind Weather Update Check",
            r#""C:\Program Files\WindowsApps\Northwind.Weather_2.1.0.0_x64__8wekyb3d8bbwe\WeatherUpdate.exe" --logon"#,
            r"C:\Program Files\WindowsApps\Northwind.Weather_2.1.0.0_x64__8wekyb3d8bbwe\WeatherUpdate.exe",
            false,
            StartupSource::RunOnce,
            StartupScope::User,
            false,
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
        startup_entry(
            STARTUP_MISSING_ID,
            "Legacy Helper Agent",
            r#""C:\Program Files (x86)\Legacy Helper\helper.exe" --startup"#,
            r"C:\Program Files (x86)\Legacy Helper\helper.exe",
            true,
            StartupSource::Run,
            StartupScope::Machine,
            true,
            r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        ),
        startup_entry(
            "fixture:startup:task",
            "Contoso License Refresh",
            r#""C:\Program Files\Contoso\Contoso Studio 2026\LicenseRefresh.exe" --scheduled"#,
            r"C:\Program Files\Contoso\Contoso Studio 2026\LicenseRefresh.exe",
            false,
            StartupSource::ScheduledTask,
            StartupScope::Machine,
            false,
            r"\Contoso\License Refresh",
        ),
    ];
    StartupListing {
        entries,
        failures: Vec::new(),
    }
}

/// Ready-to-paint Startup view with the missing-target entry focused.
pub fn startup() -> StartupUiState {
    let mut state = StartupUiState::default();
    state.set_listing(startup_listing());
    state.focused = Some(STARTUP_MISSING_ID.to_owned());
    state
}

/// A 260-character skipped path used to prove result rows stay width-bounded.
pub fn skipped_path() -> String {
    let mut path = String::from(r"C:\Program Files\Contoso\Contoso Studio 2026\Plugins\");
    let segment = "LegacyComponentModule\\";
    path.reserve(260 - path.len());
    while path.len() + segment.len() <= 260 {
        path.push_str(segment);
    }
    while path.len() < 260 {
        path.push('x');
    }
    debug_assert_eq!(path.len(), 260);
    path
}

/// Progress step with Succeeded, Skipped, Failed, and RebootRequired results
/// and a finished queue.
pub fn wizard_progress() -> WizardState {
    let selected = [CONTOSO_APP_ID, MSI_APP_ID, STORE_APP_ID, STEAM_APP_ID];
    let mut wizard = WizardState::default();
    wizard.open = true;
    wizard.step = WizardStep::Running;
    wizard.apps = apps()
        .into_iter()
        .filter(|app| selected.contains(&app.id.as_str()))
        .collect();
    wizard.total = selected.len();
    wizard.finished = selected.len();
    wizard.did_execute_apps = true;
    wizard.log.clear();
    for message in [
        "Preparing 4 applications".into(),
        "[1/4] Contoso Studio 2026 — running the vendor uninstaller".into(),
        "[2/4] Fabrikam Office Suite 2024 — running msiexec /x".into(),
        "[3/4] Northwind Weather — removing the app package".into(),
        "[4/4] Pixel Forge — running steam://uninstall/224400".into(),
        "Queue finished. Review the results below.".into(),
    ] {
        wizard.log.push(message);
    }

    let mut succeeded = QueueResult::new(
        CONTOSO_APP_ID,
        "Contoso Studio 2026",
        InstallerType::InnoSetup,
        QueueItemStatus::Succeeded,
    );
    succeeded.exit_code = Some(0);
    succeeded.attempts = 1;

    let mut skipped = QueueResult::new(
        STEAM_APP_ID,
        skipped_path(),
        InstallerType::Unknown,
        QueueItemStatus::Skipped,
    );
    skipped.attempts = 1;
    skipped.message = Some("Skipped: another uninstall is already in progress.".into());

    let mut failed = QueueResult::new(
        STORE_APP_ID,
        "Northwind Weather",
        InstallerType::AppX,
        QueueItemStatus::Failed,
    );
    failed.exit_code = Some(1603);
    failed.attempts = 2;
    failed.message = Some("A fatal error occurred during removal. (0x643)".into());

    let mut reboot = QueueResult::new(
        MSI_APP_ID,
        "Fabrikam Office Suite 2024",
        InstallerType::Msi,
        QueueItemStatus::RebootRequired,
    );
    reboot.exit_code = Some(3010);
    reboot.attempts = 1;
    reboot.message = Some("A restart is required to finish removing files.".into());
    wizard.results = vec![succeeded, skipped, failed, reboot];
    wizard
}

#[allow(clippy::too_many_arguments)]
fn leftover(
    id: &str,
    kind: JunkKind,
    path: Option<&str>,
    registry_key: Option<RegistryKey>,
    size_bytes: Option<u64>,
    file_count: Option<u64>,
    confidence: ConfidenceLevel,
    hard_blocked: bool,
    requires_review: bool,
    selected_by_default: bool,
    reasons: &[&str],
) -> JunkCandidate {
    let display = if let Some(path) = path {
        path.to_owned()
    } else if let Some(key) = &registry_key {
        let hive = match key.hive {
            RegistryHive::Hklm => "HKLM",
            RegistryHive::Hkcu => "HKCU",
        };
        format!(r"{hive}\{}", key.path)
    } else {
        String::new()
    };
    JunkCandidate {
        id: id.to_owned(),
        app_ids: vec![CONTOSO_APP_ID.to_owned()],
        kind,
        path: path.map(PathBuf::from),
        registration: None,
        curated: None,
        registry_key,
        target: None,
        display,
        size_bytes,
        file_count,
        contents: None,
        confidence,
        match_reason: reasons
            .first()
            .map(|reason| (*reason).to_owned())
            .unwrap_or_else(|| format!("Matched {}.", kind.label())),
        exact_auto_select: selected_by_default,
        hard_blocked,
        reasons: reasons.iter().map(|reason| (*reason).to_owned()).collect(),
        selected_by_default,
        requires_review,
        public_launcher: false,
        manual_only: false,
        reparse_point: false,
    }
}

fn leftover_failures() -> Vec<JunkFailure> {
    vec![JunkFailure::warning(
        "Machine",
        LEFTOVER_WARNING_LABEL,
        ScanWarningReason::RequiresAdministrator,
        "Access is denied.",
    )]
}

/// Leftovers step, idle, with a selectable candidate and a hard-blocked one
/// plus scan failures whose expandable details the renderer opens. Keeping the
/// list short leaves the warning card inside the 1280×800 scroll viewport.
pub fn wizard_leftovers() -> WizardState {
    let selected = [CONTOSO_APP_ID, MSI_APP_ID];
    let mut wizard = WizardState::default();
    wizard.open = true;
    wizard.apps = apps()
        .into_iter()
        .filter(|app| selected.contains(&app.id.as_str()))
        .collect();
    wizard.total = selected.len();
    wizard.finished = selected.len();
    wizard.did_execute_apps = true;

    let mut contoso = QueueResult::new(
        CONTOSO_APP_ID,
        "Contoso Studio 2026",
        InstallerType::InnoSetup,
        QueueItemStatus::Succeeded,
    );
    contoso.exit_code = Some(0);
    contoso.attempts = 1;
    let mut msi = QueueResult::new(
        MSI_APP_ID,
        "Fabrikam Office Suite 2024",
        InstallerType::Msi,
        QueueItemStatus::Succeeded,
    );
    msi.exit_code = Some(0);
    msi.attempts = 1;
    wizard.results = vec![contoso, msi];

    let candidates = vec![
        leftover(
            "fixture:leftover:install",
            JunkKind::InstallDirectory,
            Some(r"C:\Program Files\Contoso\Contoso Studio 2026"),
            None,
            Some(184_320_000),
            Some(412),
            ConfidenceLevel::Good,
            false,
            false,
            true,
            &["Folder name matches the removed application."],
        ),
        leftover(
            "fixture:leftover:blocked",
            JunkKind::AppRegistryKey,
            None,
            Some(RegistryKey::new(
                RegistryHive::Hklm,
                RegistryView::Native64,
                r"Software\Contoso\Shared Runtime",
            )),
            None,
            None,
            ConfidenceLevel::Bad,
            true,
            false,
            false,
            &["Inside a protected shared registration; review manually before removing."],
        ),
    ];
    wizard.on_leftovers(candidates, leftover_failures());
    // The scan failures above are warning rows, not failed results. on_leftovers
    // still advances the step for a failure-free run, and the explicit set keeps
    // this fixture pinned to Leftovers regardless of future step heuristics.
    wizard.step = WizardStep::Leftovers;
    wizard
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn apps_cover_sources_signatures_and_protection() {
        let model = apps_model();
        for source in [
            AppSource::Registry,
            AppSource::Msi,
            AppSource::AppX,
            AppSource::Steam,
            AppSource::Orphaned,
            AppSource::WindowsFeature,
        ] {
            assert!(
                model.apps.iter().any(|app| app.source == source),
                "missing source {source:?}"
            );
        }
        let protected = model.app(PROTECTED_APP_ID).expect("protected app");
        assert!(protected.is_system_component);
        assert!(model.is_protected(PROTECTED_APP_ID));
        assert!(model
            .apps
            .iter()
            .any(|app| app.source == AppSource::WindowsFeature));
        for status in [
            CertificateStatus::Valid,
            CertificateStatus::Unsigned,
            CertificateStatus::Tampered,
            CertificateStatus::Unchecked,
        ] {
            assert!(
                model
                    .apps
                    .iter()
                    .any(|app| app.certificate_status == status),
                "missing certificate state {status:?}"
            );
        }
        let catalog = model.app(CATALOG_APP_ID).expect("catalog app");
        assert!(catalog.certificate_catalog_signed);
        assert_eq!(
            catalog.certificate_signer.as_deref(),
            Some("Microsoft Windows")
        );
        assert_eq!(
            model
                .app(TAMPERED_APP_ID)
                .expect("tampered app")
                .certificate_status,
            CertificateStatus::Tampered
        );
        let long_paths = model
            .apps
            .iter()
            .filter(|app| {
                app.install_location
                    .as_ref()
                    .is_some_and(|path| path.as_os_str().len() > 55)
            })
            .count();
        assert!(
            long_paths >= 3,
            "expected long install paths, got {long_paths}"
        );
        assert!(model.apps.iter().all(|app| app.display_icon.is_none()));
        assert!(model.apps.iter().all(|app| app.provider_icon.is_none()));
    }

    #[test]
    fn startup_has_mixed_sources_scopes_and_a_missing_target() {
        let listing = startup_listing();
        let sources: BTreeSet<StartupSource> =
            listing.entries.iter().map(|entry| entry.source).collect();
        assert_eq!(
            sources,
            BTreeSet::from([
                StartupSource::Run,
                StartupSource::RunOnce,
                StartupSource::StartupFolder,
                StartupSource::ScheduledTask,
            ])
        );
        let scopes: BTreeSet<StartupScope> =
            listing.entries.iter().map(|entry| entry.scope).collect();
        assert_eq!(
            scopes,
            BTreeSet::from([StartupScope::User, StartupScope::Machine])
        );
        assert!(listing.entries.iter().any(|entry| entry.enabled));
        assert!(listing.entries.iter().any(|entry| !entry.enabled));
        assert_eq!(
            listing
                .entries
                .iter()
                .filter(|entry| entry.missing_target.is_some())
                .count(),
            1
        );
        assert!(listing
            .entries
            .iter()
            .any(|entry| entry.id == STARTUP_MISSING_ID && entry.missing_target.is_some()));
        // launch_path keeps warning classification off the host filesystem.
        assert!(listing
            .entries
            .iter()
            .all(|entry| entry.launch_path.is_some()));

        let state = startup();
        assert_eq!(state.warning_count(), 1);
        assert_eq!(state.focused.as_deref(), Some(STARTUP_MISSING_ID));
        assert!(!state.loading);
        assert!(!state.busy);
    }

    #[test]
    fn wizard_progress_has_every_outcome_and_a_260_char_skipped_path() {
        let wizard = wizard_progress();
        assert!(wizard.open);
        assert_eq!(wizard.step, WizardStep::Running);
        assert!(wizard.queue_finished());
        assert!(!wizard.is_busy());
        for status in [
            QueueItemStatus::Succeeded,
            QueueItemStatus::Skipped,
            QueueItemStatus::Failed,
            QueueItemStatus::RebootRequired,
        ] {
            assert!(
                wizard.results.iter().any(|result| result.status == status),
                "missing result {status:?}"
            );
        }
        let skipped = wizard
            .results
            .iter()
            .find(|result| result.status == QueueItemStatus::Skipped)
            .expect("skipped result");
        assert_eq!(skipped.display_name.len(), 260);
        assert_eq!(skipped.display_name.chars().count(), 260);
        assert_eq!(skipped.display_name, skipped_path());
        assert_eq!(wizard.apps.len(), wizard.total);
        assert_eq!(wizard.results.len(), wizard.total);
    }

    #[test]
    fn wizard_leftovers_are_idle_with_structured_warnings() {
        let wizard = wizard_leftovers();
        assert!(wizard.open);
        assert_eq!(wizard.step, WizardStep::Leftovers);
        assert!(!wizard.leftover_scanning);
        assert!(!wizard.is_busy());
        assert_eq!(wizard.leftovers.len(), 2);
        assert!(wizard.leftovers.iter().all(|c| !c.reasons.is_empty()));
        assert!(wizard
            .leftovers
            .iter()
            .all(|c| !c.match_reason.trim().is_empty()));
        assert!(wizard
            .leftovers
            .iter()
            .any(|c| c.hard_blocked && c.confidence == ConfidenceLevel::Bad));
        assert_eq!(wizard.leftover_failures.len(), 1);
        assert!(wizard
            .leftover_failures
            .iter()
            .all(|failure| failure.reason.is_some()));
        assert!(wizard
            .leftovers
            .iter()
            .any(|c| c.kind.is_registry() && c.registry_key.is_some()));
        assert!(wizard
            .leftover_selected
            .contains("fixture:leftover:install"));
        assert!(wizard.trees_open);
    }

    #[test]
    fn screen_names_and_persisted_defaults_are_stable() {
        let stems: Vec<&str> = Screen::ALL
            .iter()
            .map(|screen| screen.file_stem())
            .collect();
        assert_eq!(
            stems,
            [
                "apps-main",
                "apps-inspector",
                "startup",
                "wizard-progress",
                "wizard-leftovers",
                "settings"
            ]
        );
        let state = persisted_state(Screen::AppsMain);
        assert_eq!(state.theme, ThemeSetting::Dark);
        assert!(state.onboarding_completed);
        assert!(state.show_treemap);
        let startup = persisted_state(Screen::Startup);
        assert_eq!(startup.last_tab, Tab::Startup);
        assert!(!startup.show_treemap);
    }
}
