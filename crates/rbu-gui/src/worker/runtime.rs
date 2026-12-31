//! GUI composition root. Mirrors the CLI context so both frontends build the
//! same engine graph from the real Win32 adapters.

use std::path::PathBuf;
use std::sync::Arc;

use rbu_core::junk::{JunkScanDepth, JunkScanner};
use rbu_core::ports::{
    ElevationService, FileRemover, FileSystem, FileWriter, KnownFolder, KnownFolderError,
    RealFileWriter, RebootDeleter, RegistryReader, RegistryWriter, RestorePointService,
    ShortcutResolver, SignatureVerifier,
};
use rbu_core::providers::{
    AppxAppProvider, ChocolateyAppProvider, EaAppProvider, EpicAppProvider, GogAppProvider,
    MsiAppProvider, OrphanScanner, RegistryAppProvider, ScoopAppProvider, SteamAppProvider,
    UbisoftAppProvider, WindowsFeatureProvider, WindowsUpdateProvider, WingetAppProvider,
};
use rbu_core::runner::{ProcessControl, ProcessLauncher, Sleeper, SystemSleeper};
use rbu_core::signature::SignatureVerification;
use rbu_core::{
    AppProvider, AppSource, CancellationToken, CleanupEngine, CleanupOptions, DiscoveryEngine,
    DiscoveryOptions, InstallerHeuristics, PortableFolderConfig, StartupManager, StartupStore,
    SystemPaths,
};
use rbu_win32::{
    Win32AppxPackages, Win32AppxRemover, Win32Elevation, Win32KnownFolders, Win32MsiProducts,
    Win32OptionalFeatures, Win32ProcessControl, Win32ProcessLauncher, Win32QuarantineMover,
    Win32QuarantinePlatform, Win32Registry, Win32RegistryWriter, Win32RestorePoint,
    Win32ShortcutResolver, Win32SignatureVerifier, Win32StartupStore, Win32WindowsUpdates,
};

pub struct GuiRuntime {
    pub paths: SystemPaths,
    pub fs: Arc<dyn FileSystem>,
    pub registry: Arc<dyn RegistryReader>,
    pub shortcuts: Arc<dyn ShortcutResolver>,
    pub registry_writer: Arc<dyn RegistryWriter>,
    pub remover: Arc<dyn FileRemover>,
    pub writer: Arc<dyn FileWriter>,
    pub discovery: Arc<DiscoveryEngine>,
    scan_cancel: CancellationToken,
    custom_portable_folders: Vec<PortableFolderConfig>,
    junk_scan_depth: JunkScanDepth,
    include_windows_features: bool,
    include_windows_updates: bool,
    pub startup: StartupManager,
    pub known_folder_failures: Vec<(KnownFolder, KnownFolderError)>,
    pub launcher: Arc<dyn ProcessLauncher>,
    pub restore_points: Arc<dyn RestorePointService>,
    pub process_control: Arc<dyn ProcessControl>,
    pub appx_remover: Arc<dyn rbu_core::AppxRemover>,
    pub sleeper: Arc<dyn Sleeper>,
    pub quarantine_mover: Arc<dyn rbu_core::quarantine::QuarantineMover>,
    pub quarantine_platform: Arc<dyn rbu_core::quarantine::QuarantinePlatform>,
    pub quarantine_store: Option<rbu_core::quarantine::QuarantineStore>,
    pub elevation: Arc<dyn ElevationService>,
    /// Kept alongside [`DiscoveryEngine`] so a single row can be verified
    /// on demand without re-running discovery.
    pub signature_verifier: Arc<dyn SignatureVerifier>,
    pub elevated: bool,
}

impl GuiRuntime {
    pub fn new() -> Self {
        let registry = Arc::new(Win32Registry::new());
        let mut paths = SystemPaths::detect_with_registry(registry.as_ref());
        let known_folder_failures = paths.apply_known_folders(&Win32KnownFolders::new());

        let fs: Arc<dyn FileSystem> = Arc::new(rbu_win32::Win32FileSystem);
        let registry: Arc<dyn RegistryReader> = registry;
        let shortcuts: Arc<dyn ShortcutResolver> = Arc::new(Win32ShortcutResolver::new());
        let registry_writer: Arc<dyn RegistryWriter> = Arc::new(Win32RegistryWriter::new());
        let remover: Arc<dyn FileRemover> = Arc::new(rbu_win32::Win32FileRemover::new());
        let writer: Arc<dyn FileWriter> = Arc::new(RealFileWriter);

        let verifier: Arc<dyn SignatureVerifier> = Arc::new(Win32SignatureVerifier::new());
        let scan_cancel = CancellationToken::new();
        let discovery = build_discovery_engine(
            &fs,
            &registry,
            &verifier,
            &paths,
            &[],
            false,
            false,
            scan_cancel.clone(),
        );

        let store: Arc<dyn StartupStore> = Arc::new(Win32StartupStore::new(&paths));
        let startup = StartupManager::new(store);
        let quarantine_mover: Arc<dyn rbu_core::quarantine::QuarantineMover> =
            Arc::new(Win32QuarantineMover::new());
        let quarantine_platform: Arc<dyn rbu_core::quarantine::QuarantinePlatform> =
            Arc::new(Win32QuarantinePlatform::new(&paths));
        let quarantine_store = paths
            .local_appdata
            .as_deref()
            .map(rbu_core::quarantine::QuarantineStore::from_local_appdata);

        let elevation: Arc<dyn ElevationService> = Arc::new(Win32Elevation::new());
        let elevated = elevation.is_elevated();

        Self {
            paths,
            fs,
            registry,
            shortcuts,
            registry_writer,
            remover,
            writer,
            discovery: Arc::new(discovery),
            scan_cancel,
            custom_portable_folders: Vec::new(),
            junk_scan_depth: JunkScanDepth::Moderate,
            include_windows_features: false,
            include_windows_updates: false,
            startup,
            known_folder_failures,
            launcher: Arc::new(Win32ProcessLauncher),
            restore_points: Arc::new(Win32RestorePoint::new()),
            process_control: Arc::new(Win32ProcessControl::new()),
            appx_remover: Arc::new(Win32AppxRemover::new()),
            sleeper: Arc::new(SystemSleeper),
            quarantine_mover,
            quarantine_platform,
            quarantine_store,
            elevation,
            signature_verifier: verifier,
            elevated,
        }
    }

    pub fn runner_deps(&self) -> rbu_core::RunnerDeps {
        rbu_core::RunnerDeps {
            launcher: self.launcher.clone(),
            restore_points: self.restore_points.clone(),
            process_control: self.process_control.clone(),
            appx_remover: self.appx_remover.clone(),
            registry: self.registry.clone(),
            fs: self.fs.clone(),
            sleeper: self.sleeper.clone(),
            elevated: self.elevated,
        }
    }

    /// Rebuild discovery with a new set of custom portable folders. The next
    /// scan (driven by the worker) then includes them in the orphan pass.
    pub fn set_portable_folders(&mut self, folders: &[PortableFolderConfig]) {
        self.custom_portable_folders = folders.to_vec();
        self.rebuild_discovery();
    }

    /// Update which optional Windows component providers the next full scan
    /// includes. Unchanged flags keep the existing engine untouched.
    pub fn set_windows_component_filters(&mut self, include_features: bool, include_updates: bool) {
        if self.include_windows_features == include_features
            && self.include_windows_updates == include_updates
        {
            return;
        }
        self.include_windows_features = include_features;
        self.include_windows_updates = include_updates;
        self.rebuild_discovery();
    }

    fn rebuild_discovery(&mut self) {
        self.discovery = Arc::new(build_discovery_engine(
            &self.fs,
            &self.registry,
            &self.signature_verifier,
            &self.paths,
            &self.custom_portable_folders,
            self.include_windows_features,
            self.include_windows_updates,
            self.scan_cancel.clone(),
        ));
    }

    pub fn set_scan_cancel(&mut self, token: CancellationToken) {
        self.scan_cancel = token;
        self.rebuild_discovery();
    }

    pub fn new_scan_cancel(&mut self) -> CancellationToken {
        let token = CancellationToken::new();
        self.set_scan_cancel(token.clone());
        token
    }

    pub fn current_scan_cancel(&self) -> CancellationToken {
        self.scan_cancel.clone()
    }

    /// Lazily discover one opted-in Windows component provider without
    /// re-running the application providers or paying for the other component.
    pub fn discover_windows_component(
        &mut self,
        source: AppSource,
    ) -> Option<rbu_core::DiscoveryReport> {
        let provider = windows_component_provider(source, &self.registry, &self.paths)?;
        let include_features = self.include_windows_features || source == AppSource::WindowsFeature;
        let include_updates = self.include_windows_updates || source == AppSource::WindowsUpdate;
        self.set_windows_component_filters(include_features, include_updates);
        let options = DiscoveryOptions {
            verify_signatures: false,
            scan_orphans: false,
            include_windows_features: false,
            include_windows_updates: false,
        };
        Some(
            DiscoveryEngine::new(vec![provider], None, None, options)
                .with_heuristics(InstallerHeuristics::new(self.fs.clone()))
                .discover(),
        )
    }

    pub fn junk_scanner(&self) -> JunkScanner {
        self.junk_scanner_with_depth(self.junk_scan_depth)
    }

    pub fn junk_scanner_with_depth(&self, depth: JunkScanDepth) -> JunkScanner {
        JunkScanner::new(
            self.fs.clone(),
            self.registry.clone(),
            self.shortcuts.clone(),
            self.paths.clone(),
        )
        .with_depth(depth)
    }

    pub fn junk_scan_depth(&self) -> JunkScanDepth {
        self.junk_scan_depth
    }

    pub fn set_junk_scan_depth(&mut self, depth: JunkScanDepth) {
        self.junk_scan_depth = depth;
    }

    pub fn cleanup_engine(&self, options: CleanupOptions, quarantine: bool) -> CleanupEngine {
        let deleter: Arc<dyn RebootDeleter> = Arc::new(rbu_win32::Win32RebootDeleter::new());
        let engine = CleanupEngine::new(
            self.fs.clone(),
            self.registry.clone(),
            self.registry_writer.clone(),
            self.remover.clone(),
            self.writer.clone(),
            self.paths.clone(),
            options,
        )
        // The engine only consults it when the caller opted in, so a default
        // run still never touches the reboot path.
        .with_reboot_deleter(deleter)
        .with_task_folders(Arc::new(rbu_win32::startup::Win32TaskFolders));
        if quarantine {
            engine.with_quarantine(
                self.quarantine_mover.clone(),
                self.quarantine_platform.clone(),
            )
        } else {
            engine
        }
    }

    pub fn backup_root(&self) -> Option<PathBuf> {
        self.paths.local_appdata.clone().map(|root| {
            rbu_core::footprint::backups_root_in(&root)
                .join(format!("gui-uninstall-{}", now_seconds()))
        })
    }

    pub fn dead_registry_backup_root(&self) -> Option<PathBuf> {
        self.paths
            .local_appdata
            .as_ref()
            .map(|root| rbu_core::dead_registry_backup_directory(root, now_seconds()))
    }

    pub fn warnings(&self) -> Vec<String> {
        self.known_folder_failures
            .iter()
            .map(|(folder, error)| format!("Known folder {folder:?}: {error}"))
            .collect()
    }
}

impl Default for GuiRuntime {
    fn default() -> Self {
        Self::new()
    }
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[allow(clippy::too_many_arguments)]
fn build_discovery_engine(
    fs: &Arc<dyn FileSystem>,
    registry: &Arc<dyn RegistryReader>,
    signature_verifier: &Arc<dyn SignatureVerifier>,
    paths: &SystemPaths,
    custom_folders: &[PortableFolderConfig],
    include_windows_features: bool,
    include_windows_updates: bool,
    scan_cancel: CancellationToken,
) -> DiscoveryEngine {
    let mut providers: Vec<Box<dyn AppProvider>> = vec![
        Box::new(RegistryAppProvider::new(registry.clone())),
        Box::new(MsiAppProvider::new(Arc::new(Win32MsiProducts::new()))),
        Box::new(AppxAppProvider::new(Arc::new(Win32AppxPackages::new()))),
        Box::new(WingetAppProvider::new(
            fs.clone(),
            paths.winget_packages.clone(),
        )),
        Box::new(ScoopAppProvider::new(fs.clone(), paths.scoop_root.clone())),
        Box::new(ChocolateyAppProvider::new(
            fs.clone(),
            paths.chocolatey_lib.clone(),
        )),
        Box::new(SteamAppProvider::new(fs.clone(), paths.steam_root.clone())),
        Box::new(EpicAppProvider::new(
            fs.clone(),
            paths.epic_manifests.clone(),
        )),
        Box::new(GogAppProvider::new(registry.clone())),
        Box::new(EaAppProvider::new(registry.clone())),
        Box::new(UbisoftAppProvider::new(registry.clone())),
    ];
    let options = DiscoveryOptions {
        // The background enrichment pool verifies signatures off the UI path.
        verify_signatures: false,
        scan_orphans: true,
        include_windows_features,
        include_windows_updates,
    };
    if include_windows_features {
        providers.push(Box::new(WindowsFeatureProvider::new(
            Arc::new(Win32OptionalFeatures::new()),
            paths.windows_dir.clone(),
        )));
    }
    if include_windows_updates {
        providers.push(Box::new(WindowsUpdateProvider::new(
            Arc::new(Win32WindowsUpdates::new(registry.clone())),
            paths.windows_dir.clone(),
        )));
    }
    let orphan = OrphanScanner::new_with_custom_folders(fs.clone(), paths, custom_folders.to_vec())
        .with_services(registry.clone());
    let signatures = SignatureVerification::new(fs.clone(), signature_verifier.clone());
    let heuristics = InstallerHeuristics::new(fs.clone());
    DiscoveryEngine::new(providers, Some(orphan), Some(signatures), options)
        .with_heuristics(heuristics)
        .with_cancel_token(scan_cancel)
}

fn windows_component_provider(
    source: AppSource,
    registry: &Arc<dyn RegistryReader>,
    paths: &SystemPaths,
) -> Option<Box<dyn AppProvider>> {
    match source {
        AppSource::WindowsFeature => Some(Box::new(WindowsFeatureProvider::new(
            Arc::new(Win32OptionalFeatures::new()),
            paths.windows_dir.clone(),
        ))),
        AppSource::WindowsUpdate => Some(Box::new(WindowsUpdateProvider::new(
            Arc::new(Win32WindowsUpdates::new(registry.clone())),
            paths.windows_dir.clone(),
        ))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_engine_skips_components_unless_requested() {
        let paths = SystemPaths::default();
        let registry: Arc<dyn RegistryReader> = Arc::new(Win32Registry::new());
        let fs: Arc<dyn FileSystem> = Arc::new(rbu_win32::Win32FileSystem);
        let verifier: Arc<dyn SignatureVerifier> = Arc::new(Win32SignatureVerifier::new());
        let off = build_discovery_engine(
            &fs,
            &registry,
            &verifier,
            &paths,
            &[],
            false,
            false,
            CancellationToken::new(),
        );
        let names = off.provider_names();
        assert!(!names.contains(&"windows-feature"));
        assert!(!names.contains(&"windows-update"));
        assert!(!off.options().verify_signatures);
        assert_eq!(
            windows_component_provider(AppSource::WindowsFeature, &registry, &paths)
                .map(|p| p.name()),
            Some("windows-feature")
        );
        assert_eq!(
            windows_component_provider(AppSource::WindowsUpdate, &registry, &paths)
                .map(|p| p.name()),
            Some("windows-update")
        );
        assert!(windows_component_provider(AppSource::Registry, &registry, &paths).is_none());
    }

    #[test]
    fn opting_in_builds_only_the_requested_component_provider() {
        let paths = SystemPaths::default();
        let registry: Arc<dyn RegistryReader> = Arc::new(Win32Registry::new());
        let fs: Arc<dyn FileSystem> = Arc::new(rbu_win32::Win32FileSystem);
        let verifier: Arc<dyn SignatureVerifier> = Arc::new(Win32SignatureVerifier::new());
        let features = build_discovery_engine(
            &fs,
            &registry,
            &verifier,
            &paths,
            &[],
            true,
            false,
            CancellationToken::new(),
        );
        let names = features.provider_names();
        assert!(names.contains(&"windows-feature"));
        assert!(!names.contains(&"windows-update"));
        let options = features.options();
        assert!(
            !options.verify_signatures,
            "signatures stay off the startup sync path"
        );
    }
}
