use rayon::prelude::*;

use crate::dedupe::dedupe;
use crate::heuristics::InstallerHeuristics;
use crate::model::{AppEntry, DiscoveryReport, ProviderFailure};
use crate::ports::AppProvider;
use crate::providers::orphan::OrphanScanner;
use crate::signature::SignatureVerification;

/// Controls optional discovery passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryOptions {
    /// Verify uninstaller signatures after merging. Defaults to `true`.
    pub verify_signatures: bool,
    /// Run the orphan scanner after provider discovery. Defaults to `true`.
    pub scan_orphans: bool,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            verify_signatures: true,
            scan_orphans: true,
        }
    }
}

/// Runs providers in parallel, then the optional orphan pass, dedupe and
/// signature verification.
pub struct DiscoveryEngine {
    providers: Vec<Box<dyn AppProvider>>,
    orphan_scanner: Option<OrphanScanner>,
    signature_verification: Option<SignatureVerification>,
    heuristics: Option<InstallerHeuristics>,
    options: DiscoveryOptions,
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
        }
    }

    pub fn with_heuristics(mut self, heuristics: InstallerHeuristics) -> Self {
        self.heuristics = Some(heuristics);
        self
    }

    pub fn discover(&self) -> DiscoveryReport {
        let results: Vec<Result<Vec<AppEntry>, crate::error::ProviderError>> = self
            .providers
            .par_iter()
            .map(|provider| {
                let _span = tracing::info_span!("provider", name = provider.name()).entered();
                provider.discover()
            })
            .collect();

        let mut apps = Vec::new();
        let mut failures = Vec::new();
        for result in results {
            match result {
                Ok(mut discovered) => apps.append(&mut discovered),
                Err(error) => failures.push(ProviderFailure {
                    provider: error.provider.to_string(),
                    message: error.message,
                }),
            }
        }

        if self.options.scan_orphans {
            if let Some(scanner) = &self.orphan_scanner {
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

        let mut apps = {
            let _span = tracing::info_span!("dedupe").entered();
            dedupe(apps)
        };
        if let Some(heuristics) = &self.heuristics {
            let _span = tracing::info_span!("heuristics").entered();
            heuristics.apply_all(&mut apps);
        }
        if self.options.verify_signatures {
            if let Some(verification) = &self.signature_verification {
                let _span = tracing::info_span!("signature_verification").entered();
                verification.apply(&mut apps);
            }
        }

        apps.sort_by(|left, right| {
            left.display_name
                .to_lowercase()
                .cmp(&right.display_name.to_lowercase())
                .then_with(|| left.id.cmp(&right.id))
        });

        DiscoveryReport { apps, failures }
    }
}
