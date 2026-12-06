use std::sync::Arc;

use rayon::prelude::*;

use crate::model::AppEntry;
use crate::ports::{FileSystem, SignatureVerifier};
use crate::util::exe_path_from_command;

/// Fills [`AppEntry::certificate_status`] from the uninstaller executable.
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
        apps.par_iter_mut().for_each(|app| {
            let Some(command) = app.uninstall_string.as_deref() else {
                return;
            };
            let Some(path) = exe_path_from_command(command) else {
                return;
            };
            if !self.fs.exists(&path) {
                return;
            }
            app.certificate_status = self.verifier.verify(&path);
        });
    }
}
