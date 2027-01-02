use std::sync::Arc;

use rayon::prelude::*;

use crate::dedupe::dedupe;
use crate::heuristics::InstallerHeuristics;
use crate::model::{DiscoveryReport, PortableFolderConfig, ProviderFailure};
use crate::paths::SystemPaths;
use crate::ports::{
    AppProvider, AppxPackageSource, FileSystem, MsiProductSource, OptionalFeatureSource,
    RegistryReader, SignatureVerifier, WindowsUpdateSource,
};
use crate::providers::{
    AppxAppProvider, ChocolateyAppProvider, EaAppProvider, EpicAppProvider, GogAppProvider,
    MsiAppProvider, OrphanScanner, RegistryAppProvider, ScoopAppProvider, SteamAppProvider,
    UbisoftAppProvider, WindowsFeatureProvider, WindowsUpdateProvider, WingetAppProvider,
};
use crate::runner::CancellationToken;
use crate::signature::SignatureVerification;

/// Controls optional discovery passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryOptions {
    /// Verify uninstaller signatures after merging. Defaults to `true`.
    pub verify_signatures: bool,
    /// Run the orphan scanner after provider discovery. Defaults to `true`.
    pub scan_orphans: bool,
    /// Query Windows Optional Features through WMI (opt-in; slow).
    pub include_windows_features: bool,
    /// Enumerate removable Windows Updates through CBS/registry (opt-in).
    pub include_windows_updates: bool,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            verify_signatures: true,
            scan_orphans: true,
            include_windows_features: false,
            include_windows_updates: false,
        }
    }
}

/// Platform adapters needed to assemble the standard Windows discovery engine.
pub struct DiscoverySources {
    /// File-system access shared by providers, orphan scanning, signature verification and heuristics.
    pub fs: Arc<dyn FileSystem>,
    /// Registry access used by registry-backed providers.
    pub registry: Arc<dyn RegistryReader>,
    /// Windows Installer product source supplied by the platform crate.
    pub msi_products: Arc<dyn MsiProductSource>,
    /// AppX/WinRT package source supplied by the platform crate.
    pub appx_packages: Arc<dyn AppxPackageSource>,
    /// Windows Optional Feature source supplied by the platform crate.
    pub optional_features: Arc<dyn OptionalFeatureSource>,
    /// Installed Windows update source supplied by the platform crate.
    pub windows_updates: Arc<dyn WindowsUpdateSource>,
    /// Authenticode verifier used by the signature-verification pass.
    pub signature_verifier: Arc<dyn SignatureVerifier>,
}

/// Runs providers in parallel, then the optional orphan pass, dedupe and
/// signature verification.
pub struct DiscoveryEngine {
    providers: Vec<Box<dyn AppProvider>>,
    orphan_scanner: Option<OrphanScanner>,
    signature_verification: Option<SignatureVerification>,
    heuristics: Option<InstallerHeuristics>,
    options: DiscoveryOptions,
    cancel: CancellationToken,
}

impl DiscoveryEngine {
    pub fn new(
        providers: Vec<Box<dyn AppProvider>>,
        orphan_scanner: Option<OrphanScanner>,
        signature_verification: Option<SignatureVerification>,
        options: DiscoveryOptions,
    ) -> Self {
        Self {
            providers,
            orphan_scanner,
            signature_verification,
            heuristics: None,
            options,
            cancel: CancellationToken::new(),
        }
    }

    /// Build the standard Windows discovery engine shared by the CLI and GUI.
    /// Registers all 13 providers in canonical order and wires the orphan
    /// scanner, signature verification and installer heuristics.
    pub fn default_windows(
        sources: DiscoverySources,
        paths: &SystemPaths,
        options: DiscoveryOptions,
    ) -> Self {
        Self::default_windows_with_portable(sources, paths, options, Vec::new())
    }

    /// Standard Windows discovery plus structured custom portable roots.
    pub fn default_windows_with_portable(
        sources: DiscoverySources,
        paths: &SystemPaths,
        options: DiscoveryOptions,
        portable_folders: Vec<PortableFolderConfig>,
    ) -> Self {
        let mut providers: Vec<Box<dyn AppProvider>> = vec![
            Box::new(RegistryAppProvider::new(sources.registry.clone())),
            Box::new(MsiAppProvider::new(sources.msi_products)),
            Box::new(AppxAppProvider::new(sources.appx_packages)),
            Box::new(WingetAppProvider::new(
                sources.fs.clone(),
                paths.winget_packages.clone(),
            )),
            Box::new(ScoopAppProvider::new(
                sources.fs.clone(),
                paths.scoop_root.clone(),
            )),
            Box::new(ChocolateyAppProvider::new(
                sources.fs.clone(),
                paths.chocolatey_lib.clone(),
            )),
            Box::new(SteamAppProvider::new(
                sources.fs.clone(),
                paths.steam_root.clone(),
            )),
            Box::new(EpicAppProvider::new(
                sources.fs.clone(),
                paths.epic_manifests.clone(),
            )),
            Box::new(GogAppProvider::new(sources.registry.clone())),
            Box::new(EaAppProvider::new(sources.registry.clone())),
            Box::new(UbisoftAppProvider::new(sources.registry.clone())),
        ];
        if options.include_windows_features {
            providers.push(Box::new(WindowsFeatureProvider::new(
                sources.optional_features,
                paths.windows_dir.clone(),
            )));
        }
        if options.include_windows_updates {
            providers.push(Box::new(WindowsUpdateProvider::new(
                sources.windows_updates,
                paths.windows_dir.clone(),
            )));
        }

        let orphan = OrphanScanner::new(sources.fs.clone(), paths)
            .with_custom_folders(portable_folders)
            .with_services(sources.registry);
        let signatures = SignatureVerification::new(sources.fs.clone(), sources.signature_verifier);
        let heuristics = InstallerHeuristics::new(sources.fs);
        Self::new(providers, Some(orphan), Some(signatures), options).with_heuristics(heuristics)
    }

    pub fn with_heuristics(mut self, heuristics: InstallerHeuristics) -> Self {
        self.heuristics = Some(heuristics);
        self
    }

    /// Wire cooperative cancellation across provider enumeration, orphan scan,
    /// heuristics, and signature verification.
    pub fn with_cancel_token(mut self, token: CancellationToken) -> Self {
        self.cancel = token.clone();
        if let Some(scanner) = self.orphan_scanner.take() {
            self.orphan_scanner = Some(scanner.with_cancel_token(token));
        }
        self
    }

    /// Names of the providers this engine will run, for diagnostics and tests.
    pub fn provider_names(&self) -> Vec<&'static str> {
        self.providers
            .iter()
            .map(|provider| provider.name())
            .collect()
    }

    /// Options this engine was built with.
    pub fn options(&self) -> DiscoveryOptions {
        self.options
    }

    pub fn discover(&self) -> DiscoveryReport {
        if self.cancel.is_aborted() {
            return DiscoveryReport::cancelled();
        }
        let results: Vec<DiscoveryReport> = self
            .providers
            .par_iter()
            .map(|provider| {
                if self.cancel.is_aborted() {
                    return DiscoveryReport::cancelled();
                }
                let _span = tracing::info_span!("provider", name = provider.name()).entered();
                provider.discover_report_cancellable(&self.cancel)
            })
            .collect();
        if self.cancel.is_aborted() {
            return DiscoveryReport::cancelled();
        }

        let mut apps = Vec::new();
        let mut failures = Vec::new();
        for result in results {
            if result.is_cancelled() {
                return DiscoveryReport::cancelled();
            }
            apps.extend(result.apps);
            failures.extend(result.failures);
        }

        if self.options.scan_orphans {
            if let Some(scanner) = &self.orphan_scanner {
                if self.cancel.is_aborted() {
                    return DiscoveryReport::cancelled();
                }
                let _span = tracing::info_span!("provider", name = "orphan").entered();
                match scanner.discover(&apps) {
                    Ok(mut orphans) => apps.append(&mut orphans),
                    Err(error) => failures.push(ProviderFailure {
                        provider: error.provider.to_string(),
                        message: error.message,
                    }),
                }
            }
        }
        if self.cancel.is_aborted() {
            return DiscoveryReport::cancelled();
        }

        let mut apps = {
            let _span = tracing::info_span!("dedupe").entered();
            dedupe(apps)
        };
        if self.cancel.is_aborted() {
            return DiscoveryReport::cancelled();
        }
        // Preserve the raw registration for a later compare-before-delete even
        // when there was no grouping. Heuristics may synthesize a quiet command.
        for app in &mut apps {
            if app.registry_key.is_some() && app.originals.is_none() {
                app.originals = Some(Arc::from([app.clone()]));
            }
        }
        if let Some(heuristics) = &self.heuristics {
            if self.cancel.is_aborted() {
                return DiscoveryReport::cancelled();
            }
            let _span = tracing::info_span!("heuristics").entered();
            heuristics.apply_all_cancellable(&mut apps, &self.cancel);
        }
        if self.cancel.is_aborted() {
            return DiscoveryReport::cancelled();
        }
        if self.options.verify_signatures {
            if let Some(verification) = &self.signature_verification {
                let _span = tracing::info_span!("signature_verification").entered();
                verification.apply_cancellable(&mut apps, &self.cancel);
            }
        }
        if self.cancel.is_aborted() {
            return DiscoveryReport::cancelled();
        }

        apps.sort_by(|left, right| {
            crate::util::cmp_ignore_case(&left.display_name, &right.display_name)
                .then_with(|| left.id.cmp(&right.id))
        });

        DiscoveryReport { apps, failures }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::error::ProviderError;
    use crate::model::{AppEntry, CertificateStatus};
    use crate::ports::{AppxPackageInfo, MsiProduct, OptionalFeatureInfo, WindowsUpdateInfo};
    use crate::test_support::{dword_value, string_value, InMemoryFileSystem, MockRegistry};

    struct StubMsiProducts;

    impl MsiProductSource for StubMsiProducts {
        fn products(&self) -> Result<Vec<MsiProduct>, ProviderError> {
            Ok(Vec::new())
        }
    }

    struct StubAppxPackages;

    impl AppxPackageSource for StubAppxPackages {
        fn packages(&self) -> Result<Vec<AppxPackageInfo>, ProviderError> {
            Ok(Vec::new())
        }
    }

    struct StubOptionalFeatures(Arc<AtomicUsize>);

    impl OptionalFeatureSource for StubOptionalFeatures {
        fn features(&self) -> Result<Vec<OptionalFeatureInfo>, ProviderError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![OptionalFeatureInfo {
                name: "NetFx3".into(),
                caption: Some(".NET Framework 3.5".into()),
                enabled: true,
            }])
        }
    }

    struct StubWindowsUpdates(Arc<AtomicUsize>);

    impl WindowsUpdateSource for StubWindowsUpdates {
        fn updates(&self) -> Result<Vec<WindowsUpdateInfo>, ProviderError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![WindowsUpdateInfo {
                kb: "KB5043076".into(),
                title: Some("Security Update".into()),
                classification: Some("Security".into()),
                install_date: None,
                removable: true,
            }])
        }
    }

    struct StubSignatureVerifier;

    impl SignatureVerifier for StubSignatureVerifier {
        fn verify(&self, _path: &Path) -> CertificateStatus {
            CertificateStatus::Unchecked
        }
    }

    #[test]
    fn default_windows_registers_all_providers_in_canonical_order() {
        let engine = window_engine(
            DiscoveryOptions {
                include_windows_features: true,
                include_windows_updates: true,
                ..DiscoveryOptions::default()
            },
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        );

        assert_eq!(
            engine
                .providers
                .iter()
                .map(|provider| provider.name())
                .collect::<Vec<_>>(),
            [
                "registry",
                "msi",
                "appx",
                "winget",
                "scoop",
                "chocolatey",
                "steam",
                "epic",
                "gog",
                "ea",
                "ubisoft",
                "windows-feature",
                "windows-update"
            ]
        );
    }

    fn window_engine(
        options: DiscoveryOptions,
        feature_calls: Arc<AtomicUsize>,
        update_calls: Arc<AtomicUsize>,
    ) -> DiscoveryEngine {
        let paths = SystemPaths {
            windows_dir: Some(PathBuf::from(r"C:\Windows")),
            ..SystemPaths::default()
        };
        DiscoveryEngine::default_windows(
            DiscoverySources {
                fs: Arc::new(InMemoryFileSystem::new()),
                registry: Arc::new(MockRegistry::new()),
                msi_products: Arc::new(StubMsiProducts),
                appx_packages: Arc::new(StubAppxPackages),
                optional_features: Arc::new(StubOptionalFeatures(feature_calls)),
                windows_updates: Arc::new(StubWindowsUpdates(update_calls)),
                signature_verifier: Arc::new(StubSignatureVerifier),
            },
            &paths,
            options,
        )
    }

    #[test]
    fn default_scan_never_invokes_windows_component_sources() {
        let features = Arc::new(AtomicUsize::new(0));
        let updates = Arc::new(AtomicUsize::new(0));
        let engine = window_engine(
            DiscoveryOptions {
                verify_signatures: false,
                scan_orphans: false,
                ..DiscoveryOptions::default()
            },
            features.clone(),
            updates.clone(),
        );
        assert_eq!(
            engine
                .providers
                .iter()
                .map(|provider| provider.name())
                .collect::<Vec<_>>(),
            [
                "registry",
                "msi",
                "appx",
                "winget",
                "scoop",
                "chocolatey",
                "steam",
                "epic",
                "gog",
                "ea",
                "ubisoft"
            ]
        );
        let report = engine.discover();
        assert_eq!(features.load(Ordering::SeqCst), 0);
        assert_eq!(updates.load(Ordering::SeqCst), 0);
        assert!(report
            .apps
            .iter()
            .all(|app| !app.source.is_windows_component()));
    }

    #[test]
    fn opting_in_invokes_only_the_requested_component_source() {
        let features = Arc::new(AtomicUsize::new(0));
        let updates = Arc::new(AtomicUsize::new(0));
        let engine = window_engine(
            DiscoveryOptions {
                verify_signatures: false,
                scan_orphans: false,
                include_windows_features: true,
                include_windows_updates: false,
            },
            features.clone(),
            updates.clone(),
        );
        let report = engine.discover();
        assert_eq!(features.load(Ordering::SeqCst), 1);
        assert_eq!(updates.load(Ordering::SeqCst), 0);
        let feature = report
            .apps
            .iter()
            .find(|app| app.source == crate::model::AppSource::WindowsFeature)
            .expect("opted-in feature is discovered");
        assert_eq!(feature.id, "winfeature:NetFx3");
        assert!(feature
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|command| {
                command.contains(r"\System32\dism.exe") && command.contains("/FeatureName:NetFx3")
            }));
        assert!(report
            .apps
            .iter()
            .all(|app| app.source != crate::model::AppSource::WindowsUpdate));
    }

    #[test]
    fn windows_component_entries_keep_force_leftover_and_system_root_guards() {
        let engine = window_engine(
            DiscoveryOptions {
                verify_signatures: false,
                scan_orphans: false,
                include_windows_features: true,
                include_windows_updates: true,
            },
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        );
        let report = engine.discover();
        let feature = report
            .apps
            .iter()
            .find(|app| app.source == crate::model::AppSource::WindowsFeature)
            .unwrap();
        let update = report
            .apps
            .iter()
            .find(|app| app.source == crate::model::AppSource::WindowsUpdate)
            .unwrap();
        assert_eq!(
            crate::force::force_eligibility(feature, false),
            Err(crate::force::ForceIneligibility::WindowsComponent)
        );
        assert_eq!(
            crate::force::force_eligibility(update, false),
            Err(crate::force::ForceIneligibility::WindowsComponent)
        );
        assert!(feature.source.skips_leftovers());
        assert!(update.source.skips_leftovers());
        assert!(feature
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|c| { c.contains(r"\System32\dism.exe") }));
        assert!(update
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|c| { c.contains(r"\System32\wusa.exe") }));
    }

    struct FixtureMsiProducts(Vec<MsiProduct>);

    impl MsiProductSource for FixtureMsiProducts {
        fn products(&self) -> Result<Vec<MsiProduct>, ProviderError> {
            Ok(self.0.clone())
        }
    }

    fn issue16_registry() -> MockRegistry {
        let hklm_key = crate::ports::RegistryKey::new(
            crate::ports::RegistryHive::Hklm,
            crate::ports::RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{E33E268B-6001-3A58-AECE-9C28D330C361}",
        );
        let hkcu_key = crate::ports::RegistryKey::new(
            crate::ports::RegistryHive::Hkcu,
            crate::ports::RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{30059be3-c3e7-498c-86cb-425573924f5b}",
        );
        MockRegistry::new()
            .with_key(
                hklm_key,
                vec![
                    string_value("DisplayName", "Acme"),
                    string_value("Publisher", "Acme Corp"),
                    string_value("DisplayVersion", "1.11.1055"),
                    string_value("InstallLocation", r"C:\Users\alice\AppData\Local\Acme\"),
                    string_value(
                        "UninstallString",
                        r"MsiExec.exe /I{E33E268B-6001-3A58-AECE-9C28D330C361}",
                    ),
                    dword_value("SystemComponent", 1),
                ],
            )
            .with_key(
                hkcu_key,
                vec![
                    string_value("DisplayName", "Acme"),
                    string_value("Publisher", "Acme Corp"),
                    string_value("DisplayVersion", "1.11.1055"),
                    string_value(
                        "UninstallString",
                        r#""C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe" /uninstall"#,
                    ),
                ],
            )
    }

    fn issue16_orphan_msi_products() -> Vec<MsiProduct> {
        vec![
            MsiProduct {
                product_code: "{E33E268B-6001-3A58-AECE-9C28D330C361}".into(),
                name: Some("Acme".into()),
                publisher: Some("Acme Corp".into()),
                version: Some("17301534".into()),
                install_location: None,
                install_date: None,
                display_icon: None,
                state: Some(crate::ports::MSI_INSTALLSTATE_ADVERTISED),
                local_package: None,
                is_system_component: true,
            },
            MsiProduct {
                product_code: "{11111111-2222-3333-4444-555555555555}".into(),
                name: Some("Acme".into()),
                publisher: Some("Acme Corp".into()),
                version: Some("17433618".into()),
                install_location: None,
                install_date: None,
                display_icon: None,
                state: Some(crate::ports::MSI_INSTALLSTATE_ADVERTISED),
                local_package: None,
                is_system_component: false,
            },
            MsiProduct {
                product_code: "{66666666-7777-8888-9999-AAAAAAAAAAAA}".into(),
                name: Some("Acme".into()),
                publisher: Some("Acme Corp".into()),
                version: Some("17433611".into()),
                install_location: None,
                install_date: None,
                display_icon: None,
                state: Some(crate::ports::MSI_INSTALLSTATE_ADVERTISED),
                local_package: None,
                is_system_component: false,
            },
        ]
    }

    #[test]
    fn issue16_advertised_msi_entries_do_not_hide_visible_hkcu_burn_app() {
        const BURN_COMMAND: &str = r#""C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe" /uninstall"#;

        for reverse in [false, true] {
            let mut orphans = issue16_orphan_msi_products();
            if reverse {
                orphans.reverse();
            }
            let registry = Arc::new(issue16_registry());
            let msi = Arc::new(FixtureMsiProducts(orphans));
            let registry_provider: Box<dyn AppProvider> =
                Box::new(crate::providers::RegistryAppProvider::new(registry));
            let msi_provider: Box<dyn AppProvider> =
                Box::new(crate::providers::MsiAppProvider::new(msi));
            let providers = if reverse {
                vec![msi_provider, registry_provider]
            } else {
                vec![registry_provider, msi_provider]
            };
            let engine = DiscoveryEngine::new(
                providers,
                None,
                None,
                DiscoveryOptions {
                    verify_signatures: false,
                    scan_orphans: false,
                    ..DiscoveryOptions::default()
                },
            );
            let report = engine.discover();
            assert!(report.failures.is_empty());
            assert_eq!(report.apps.len(), 1);
            let app = &report.apps[0];
            assert!(!app.is_system_component);
            assert_eq!(app.uninstall_string.as_deref(), Some(BURN_COMMAND));
            assert_eq!(app.uninstaller_command(), Some(BURN_COMMAND));
            assert_eq!(
                app.install_location.as_deref(),
                Some(Path::new(r"C:\Users\alice\AppData\Local\Acme\"))
            );
            assert_eq!(
                crate::force::force_eligibility(app, false),
                Err(crate::force::ForceIneligibility::MsiRegistration)
            );
        }
    }

    #[test]
    fn issue16_standalone_system_component_registry_entry_stays_hidden() {
        let hklm_key = crate::ports::RegistryKey::new(
            crate::ports::RegistryHive::Hklm,
            crate::ports::RegistryView::Native64,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{E33E268B-6001-3A58-AECE-9C28D330C361}",
        );
        let registry = Arc::new(MockRegistry::new().with_key(
            hklm_key,
            vec![
                string_value("DisplayName", "Acme"),
                string_value("Publisher", "Acme Corp"),
                string_value("DisplayVersion", "1.11.1055"),
                string_value(
                    "UninstallString",
                    r"MsiExec.exe /I{E33E268B-6001-3A58-AECE-9C28D330C361}",
                ),
                dword_value("SystemComponent", 1),
            ],
        ));
        let engine = DiscoveryEngine::new(
            vec![Box::new(crate::providers::RegistryAppProvider::new(
                registry,
            ))],
            None,
            None,
            DiscoveryOptions {
                verify_signatures: false,
                scan_orphans: false,
                ..DiscoveryOptions::default()
            },
        );
        let report = engine.discover();
        assert_eq!(report.apps.len(), 1);
        assert!(report.apps[0].is_system_component);
        assert_eq!(
            report.apps[0].uninstall_string.as_deref(),
            Some(r"MsiExec.exe /I{E33E268B-6001-3A58-AECE-9C28D330C361}")
        );
        assert_eq!(
            crate::force::force_eligibility(&report.apps[0], false),
            Err(crate::force::ForceIneligibility::SystemComponent)
        );
    }

    #[test]
    fn issue16_real_installed_msi_still_collapses_to_one_visible_entry() {
        for reverse in [false, true] {
            let mut products = issue16_orphan_msi_products();
            products[0].state = Some(crate::ports::MSI_INSTALLSTATE_DEFAULT);
            products[0].local_package = Some(PathBuf::from(r"C:\Windows\Installer\acme.msi"));
            if reverse {
                products.reverse();
            }
            let registry = Arc::new(issue16_registry());
            let msi = Arc::new(FixtureMsiProducts(products));
            let mut providers: Vec<Box<dyn AppProvider>> = vec![
                Box::new(crate::providers::RegistryAppProvider::new(registry)),
                Box::new(crate::providers::MsiAppProvider::new(msi)),
            ];
            if reverse {
                providers.reverse();
            }
            let engine = DiscoveryEngine::new(
                providers,
                None,
                None,
                DiscoveryOptions {
                    verify_signatures: false,
                    scan_orphans: false,
                    ..DiscoveryOptions::default()
                },
            );
            let report = engine.discover();
            assert_eq!(report.apps.len(), 1);
            assert!(!report.apps[0].is_system_component);
            assert_eq!(
                report.apps[0].uninstall_string.as_deref(),
                Some(
                    r#""C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe" /uninstall"#
                )
            );
            assert_eq!(
                report.apps[0].install_location.as_deref(),
                Some(Path::new(r"C:\Users\alice\AppData\Local\Acme\"))
            );
            assert_eq!(
                crate::force::force_eligibility(&report.apps[0], false),
                Err(crate::force::ForceIneligibility::MsiRegistration)
            );
        }
    }

    #[test]
    fn issue16_burn_bundle_keeps_burn_quiet_flags_and_force_block() {
        let bundle = r"C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe";
        let fs = Arc::new(InMemoryFileSystem::new().with_file(bundle, b"MZ....WixBundle".to_vec()));
        let registry = Arc::new(issue16_registry());
        let msi = Arc::new(FixtureMsiProducts(issue16_orphan_msi_products()));
        let engine = DiscoveryEngine::new(
            vec![
                Box::new(crate::providers::RegistryAppProvider::new(registry)),
                Box::new(crate::providers::MsiAppProvider::new(msi)),
            ],
            None,
            None,
            DiscoveryOptions {
                verify_signatures: false,
                scan_orphans: false,
                ..DiscoveryOptions::default()
            },
        )
        .with_heuristics(InstallerHeuristics::new(fs));

        let report = engine.discover();
        assert_eq!(report.apps.len(), 1);
        let app = &report.apps[0];
        assert!(!app.is_system_component);
        assert_eq!(app.installer_type, crate::model::InstallerType::Burn);
        assert_eq!(
            app.uninstall_string.as_deref(),
            Some(
                r#""C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe" /uninstall"#
            )
        );
        let quiet = app.quiet_uninstall_string.as_deref().unwrap();
        assert!(quiet.contains("/uninstall"));
        assert!(quiet.contains("/quiet"));
        assert!(quiet.contains("/norestart"));
        assert!(!quiet.contains("/qn"));
        assert!(!quiet.to_ascii_lowercase().contains("msiexec"));
        assert_eq!(
            crate::force::force_eligibility(app, false),
            Err(crate::force::ForceIneligibility::MsiRegistration)
        );
    }

    struct StaticProvider;

    impl AppProvider for StaticProvider {
        fn name(&self) -> &'static str {
            "static"
        }

        fn discover(&self) -> Result<Vec<AppEntry>, ProviderError> {
            Ok(vec![AppEntry::new(
                "static:1",
                "Normal App",
                crate::model::AppSource::Registry,
            )])
        }
    }

    #[test]
    fn orphan_service_failure_preserves_normal_provider_apps() {
        use crate::ports::{RegistryError, RegistryHive, RegistryKey, RegistryView};

        let services_key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SYSTEM\CurrentControlSet\Services",
        );
        let registry = Arc::new(
            MockRegistry::new().with_failure(services_key, RegistryError::new(5, "access denied")),
        );
        let fs = Arc::new(InMemoryFileSystem::new());
        let orphan = OrphanScanner::with_roots(fs, vec![PathBuf::from(r"C:\Program Files")])
            .with_services(registry);
        let engine = DiscoveryEngine::new(
            vec![Box::new(StaticProvider)],
            Some(orphan),
            None,
            DiscoveryOptions {
                verify_signatures: false,
                scan_orphans: true,
                ..DiscoveryOptions::default()
            },
        );

        let report = engine.discover();
        assert_eq!(report.apps.len(), 1);
        assert_eq!(report.apps[0].display_name, "Normal App");
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].provider, "services");
        assert!(report.failures[0].message.contains("access denied"));
    }

    #[test]
    fn v22_pre_cancelled_discovery_starts_no_providers_or_downstream_passes() {
        struct CountingProvider(Arc<AtomicUsize>);
        impl AppProvider for CountingProvider {
            fn name(&self) -> &'static str {
                "counting"
            }
            fn discover(&self) -> Result<Vec<AppEntry>, ProviderError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(vec![AppEntry::new(
                    "counting:1",
                    "Should Not Run",
                    crate::model::AppSource::Registry,
                )])
            }
        }
        struct CountingVerifier(Arc<AtomicUsize>);
        impl SignatureVerifier for CountingVerifier {
            fn verify(&self, _path: &Path) -> CertificateStatus {
                self.0.fetch_add(1, Ordering::SeqCst);
                CertificateStatus::Valid
            }
        }

        let provider_calls = Arc::new(AtomicUsize::new(0));
        let verifier_calls = Arc::new(AtomicUsize::new(0));
        let token = CancellationToken::new();
        token.abort();

        let fs = Arc::new(InMemoryFileSystem::new());
        let engine = DiscoveryEngine::new(
            vec![Box::new(CountingProvider(provider_calls.clone()))],
            Some(OrphanScanner::with_roots(
                fs.clone(),
                vec![PathBuf::from(r"C:\Program Files")],
            )),
            Some(SignatureVerification::new(
                fs,
                Arc::new(CountingVerifier(verifier_calls.clone())),
            )),
            DiscoveryOptions {
                verify_signatures: true,
                scan_orphans: true,
                ..DiscoveryOptions::default()
            },
        )
        .with_cancel_token(token);

        let report = engine.discover();
        assert!(report.is_cancelled());
        assert!(
            report.apps.is_empty(),
            "cancelled discovery must not emit a partial app list"
        );
        assert!(report.check_owners().is_err());
        assert!(report.check_registry().is_err());
        assert_eq!(provider_calls.load(Ordering::SeqCst), 0);
        assert_eq!(verifier_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn v22_mid_enumeration_cancellation_stops_remaining_items_and_returns_no_partial_list() {
        struct CancellingProvider {
            token: CancellationToken,
            visited: Arc<AtomicUsize>,
        }
        impl AppProvider for CancellingProvider {
            fn name(&self) -> &'static str {
                "cancelling"
            }
            fn discover(&self) -> Result<Vec<AppEntry>, ProviderError> {
                self.discover_cancellable(&CancellationToken::new())
            }
            fn discover_cancellable(
                &self,
                cancel: &CancellationToken,
            ) -> Result<Vec<AppEntry>, ProviderError> {
                let mut apps = Vec::new();
                for idx in 0..10 {
                    if cancel.is_aborted() {
                        break;
                    }
                    self.visited.fetch_add(1, Ordering::SeqCst);
                    apps.push(AppEntry::new(
                        format!("c:{idx}"),
                        format!("App {idx}"),
                        crate::model::AppSource::Registry,
                    ));
                    if idx == 1 {
                        self.token.abort();
                    }
                }
                Ok(apps)
            }
        }
        struct CountingVerifier(Arc<AtomicUsize>);
        impl SignatureVerifier for CountingVerifier {
            fn verify(&self, _path: &Path) -> CertificateStatus {
                self.0.fetch_add(1, Ordering::SeqCst);
                CertificateStatus::Valid
            }
        }

        let token = CancellationToken::new();
        let visited = Arc::new(AtomicUsize::new(0));
        let verifier_calls = Arc::new(AtomicUsize::new(0));
        let fs = Arc::new(InMemoryFileSystem::new());
        let engine = DiscoveryEngine::new(
            vec![Box::new(CancellingProvider {
                token: token.clone(),
                visited: visited.clone(),
            })],
            None,
            Some(SignatureVerification::new(
                fs,
                Arc::new(CountingVerifier(verifier_calls.clone())),
            )),
            DiscoveryOptions {
                verify_signatures: true,
                scan_orphans: false,
                ..DiscoveryOptions::default()
            },
        )
        .with_cancel_token(token);

        let report = engine.discover();
        assert!(report.is_cancelled());
        assert!(
            report.apps.is_empty(),
            "partial cancelled results must not be presented as a complete list"
        );
        assert_eq!(
            visited.load(Ordering::SeqCst),
            2,
            "enumeration must stop immediately after cancellation"
        );
        assert_eq!(
            verifier_calls.load(Ordering::SeqCst),
            0,
            "downstream signature pass must not start after cancellation"
        );
    }
}
