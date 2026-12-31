//! Composition root for the CLI.

use std::sync::{Arc, OnceLock};

use rbu_core::junk::JunkScanner;
use rbu_core::ports::{
    FileRemover, FileSystem, FileWriter, KnownFolder, KnownFolderError, RealFileWriter,
    RebootDeleter, RegistryReader, RegistryWriter, RestorePointService, ShortcutResolver,
    SignatureVerifier,
};
use rbu_core::runner::{ProcessControl, ProcessLauncher, Sleeper, SystemSleeper};
use rbu_core::{
    CancellationToken, DiscoveryEngine, DiscoveryOptions, DiscoverySources, ElevationService,
    PortableFolderConfig, StartupManager, StartupStore, SystemPaths,
};
use rbu_win32::{
    Win32AppxPackages, Win32AppxRemover, Win32Elevation, Win32KnownFolders, Win32MsiProducts,
    Win32OptionalFeatures, Win32ProcessControl, Win32ProcessLauncher, Win32QuarantineMover,
    Win32QuarantinePlatform, Win32Registry, Win32RegistryWriter, Win32RestorePoint,
    Win32ShortcutResolver, Win32SignatureVerifier, Win32StartupStore, Win32WindowsUpdates,
};

pub struct Context {
    pub paths: SystemPaths,
    pub fs: Arc<dyn FileSystem>,
    pub registry: Arc<dyn RegistryReader>,
    pub shortcuts: Arc<dyn ShortcutResolver>,
    pub registry_writer: Arc<dyn RegistryWriter>,
    pub remover: Arc<dyn FileRemover>,
    pub writer: Arc<dyn FileWriter>,
    discovery: OnceLock<DiscoveryEngine>,
    verify_signatures: bool,
    verify_revocation: bool,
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
    scan_cancel: CancellationToken,
}

impl Context {
    pub fn new(verify_signatures: bool) -> Self {
        let registry = Arc::new(Win32Registry::new());
        let mut paths = SystemPaths::detect_with_registry(registry.as_ref());
        let known_folder_failures = paths.apply_known_folders(&Win32KnownFolders::new());

        let fs: Arc<dyn FileSystem> = Arc::new(rbu_win32::Win32FileSystem);
        let registry: Arc<dyn RegistryReader> = registry;
        let shortcuts: Arc<dyn ShortcutResolver> = Arc::new(Win32ShortcutResolver::new());
        let registry_writer: Arc<dyn RegistryWriter> = Arc::new(Win32RegistryWriter::new());
        let remover: Arc<dyn FileRemover> = Arc::new(rbu_win32::Win32FileRemover::new());
        let writer: Arc<dyn FileWriter> = Arc::new(RealFileWriter);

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

        Self {
            paths,
            fs,
            registry,
            shortcuts,
            registry_writer,
            remover,
            writer,
            discovery: OnceLock::new(),
            verify_signatures,
            verify_revocation: false,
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
            scan_cancel: CancellationToken::new(),
        }
    }

    pub fn with_revocation(mut self, enabled: bool) -> Self {
        self.verify_revocation = enabled;
        self
    }

    /// Opt-in reboot fallback for locked leftovers.
    ///
    /// Built on demand: only a run that passes `--delete-on-reboot` and
    /// hits a locked path ever needs it.
    pub fn reboot_deleter(&self) -> Arc<dyn RebootDeleter> {
        Arc::new(rbu_win32::Win32RebootDeleter::new())
    }

    /// Build the discovery engine on first use.
    ///
    /// Commands that never discover (for example `startup`) now avoid the
    /// provider setup and the signature-cache read entirely.
    pub fn discovery(&self) -> &DiscoveryEngine {
        self.discovery.get_or_init(|| {
            self.build_discovery(
                DiscoveryOptions {
                    verify_signatures: self.verify_signatures,
                    ..DiscoveryOptions::default()
                },
                &[],
            )
        })
    }

    /// Build discovery with command-scoped portable folder configuration.
    pub fn discovery_with_portable(
        &self,
        portable_folders: &[PortableFolderConfig],
        include_windows_features: bool,
        include_windows_updates: bool,
    ) -> DiscoveryEngine {
        self.build_discovery(
            DiscoveryOptions {
                verify_signatures: self.verify_signatures,
                include_windows_features,
                include_windows_updates,
                ..DiscoveryOptions::default()
            },
            portable_folders,
        )
    }

    fn build_discovery(
        &self,
        options: DiscoveryOptions,
        portable_folders: &[PortableFolderConfig],
    ) -> DiscoveryEngine {
        let verifier: Arc<dyn SignatureVerifier> =
            Arc::new(Win32SignatureVerifier::new().with_revocation(self.verify_revocation));
        DiscoveryEngine::default_windows_with_portable(
            DiscoverySources {
                fs: self.fs.clone(),
                registry: self.registry.clone(),
                msi_products: Arc::new(Win32MsiProducts::new()),
                appx_packages: Arc::new(Win32AppxPackages::new()),
                optional_features: Arc::new(Win32OptionalFeatures::new()),
                windows_updates: Arc::new(Win32WindowsUpdates::new(self.registry.clone())),
                signature_verifier: verifier,
            },
            &self.paths,
            options,
            portable_folders.to_vec(),
        )
        .with_cancel_token(self.scan_cancel.clone())
    }

    /// Whether the lazily built engine has been created.
    #[cfg(test)]
    pub(crate) fn discovery_initialized(&self) -> bool {
        self.discovery.get().is_some()
    }

    /// Whether discovery verifies uninstaller signatures.
    ///
    /// `--unsigned-only` needs this to refuse a filter it could not answer.
    pub fn verifies_signatures(&self) -> bool {
        self.verify_signatures
    }

    pub fn scan_cancel(&self) -> CancellationToken {
        self.scan_cancel.clone()
    }

    pub fn scan_cancelled(&self) -> bool {
        self.scan_cancel.is_aborted()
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
            elevated: Win32Elevation::new().is_elevated(),
        }
    }

    pub fn junk_scanner(&self, depth: rbu_core::JunkScanDepth) -> JunkScanner {
        JunkScanner::new(
            self.fs.clone(),
            self.registry.clone(),
            self.shortcuts.clone(),
            self.paths.clone(),
        )
        .with_depth(depth)
    }
}

pub(crate) fn watch_lines_for_cancel(reader: impl std::io::BufRead, token: CancellationToken) {
    for line in reader.lines() {
        match line {
            Ok(line) if cancel_trigger(&line) => {
                token.abort();
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
}

fn cancel_trigger(line: &str) -> bool {
    let text = line.trim();
    text.is_empty() || text.eq_ignore_ascii_case("q") || text.eq_ignore_ascii_case("quit")
}

impl Default for Context {
    fn default() -> Self {
        Self::new(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_engine_is_lazy_until_requested() {
        let context = Context::new(false);
        assert!(
            !context.discovery_initialized(),
            "constructing the CLI context must not build the discovery engine"
        );
        let _ = context.discovery();
        assert!(context.discovery_initialized());
        // The second call reuses the same engine.
        assert!(std::ptr::eq(context.discovery(), context.discovery()));
    }

    #[test]
    fn interactive_cancel_lines_abort_the_scan_token() {
        for input in ["\n", "q\n", "quit\n", "skip\nq\n"] {
            let token = CancellationToken::new();
            watch_lines_for_cancel(std::io::Cursor::new(input), token.clone());
            assert!(token.is_aborted(), "{input:?} should cancel");
        }
        let token = CancellationToken::new();
        watch_lines_for_cancel(std::io::Cursor::new("keep scanning\n"), token.clone());
        assert!(!token.is_aborted());
    }

    #[test]
    fn aborting_the_context_scan_token_marks_the_scan_cancelled() {
        let context = Context::new(false);
        assert!(!context.scan_cancelled());
        context.scan_cancel().abort();
        assert!(context.scan_cancelled());
    }
}
