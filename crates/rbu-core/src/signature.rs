use std::sync::Arc;

use rayon::prelude::*;

use crate::command::resolve_executable;
use crate::model::AppEntry;
use crate::ports::{FileSystem, SignatureVerifier};

/// Fills the certificate fields from the uninstaller executable.
pub struct SignatureVerification {
    fs: Arc<dyn FileSystem>,
    verifier: Arc<dyn SignatureVerifier>,
}

impl SignatureVerification {
    pub fn new(fs: Arc<dyn FileSystem>, verifier: Arc<dyn SignatureVerifier>) -> Self {
        Self { fs, verifier }
    }

    /// Verify every entry in parallel. Entries without a resolvable, existing
    /// executable stay `Unchecked`.
    pub fn apply(&self, apps: &mut [AppEntry]) {
        self.apply_cancellable(apps, &crate::runner::CancellationToken::new());
    }

    /// Verify entries in parallel while observing cooperative cancellation.
    pub fn apply_cancellable(
        &self,
        apps: &mut [AppEntry],
        cancel: &crate::runner::CancellationToken,
    ) {
        apps.par_iter_mut().for_each(|app| {
            if cancel.is_aborted() {
                return;
            }
            let Some(command) = app.uninstaller_command() else {
                return;
            };
            let Some(path) = resolve_executable(command, self.fs.as_ref()) else {
                return;
            };
            if cancel.is_aborted() {
                return;
            }
            app.apply_signature_info(self.verifier.verify_detailed(&path));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CertificateStatus, SignatureInfo};
    use crate::test_support::InMemoryFileSystem;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingVerifier {
        seen: Mutex<Vec<PathBuf>>,
    }

    impl SignatureVerifier for RecordingVerifier {
        fn verify(&self, path: &Path) -> CertificateStatus {
            self.verify_detailed(path).status
        }

        fn verify_detailed(&self, path: &Path) -> SignatureInfo {
            self.seen.lock().unwrap().push(path.to_path_buf());
            SignatureInfo {
                status: CertificateStatus::Valid,
                signer: Some("Contoso Ltd".to_owned()),
                catalog_signed: true,
            }
        }
    }

    #[test]
    fn verifies_a_quiet_only_uninstaller() {
        let fs = Arc::new(InMemoryFileSystem::new().with_file(r"C:\Apps\quiet.exe", b"MZ"));
        let verifier = Arc::new(RecordingVerifier::default());
        let mut apps = vec![{
            let mut app = AppEntry::new("demo", "Demo", crate::model::AppSource::Registry);
            app.quiet_uninstall_string = Some(r#""C:\Apps\quiet.exe" /S"#.into());
            app
        }];

        SignatureVerification::new(fs, verifier.clone()).apply(&mut apps);

        assert_eq!(apps[0].certificate_status, CertificateStatus::Valid);
        assert_eq!(apps[0].certificate_signer.as_deref(), Some("Contoso Ltd"));
        assert!(apps[0].certificate_catalog_signed);
        assert_eq!(
            verifier.seen.lock().unwrap().as_slice(),
            &[PathBuf::from(r"C:\Apps\quiet.exe")]
        );
    }
}
