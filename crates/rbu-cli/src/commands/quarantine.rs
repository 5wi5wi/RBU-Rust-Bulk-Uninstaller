//! `rbu quarantine`: list, restore and purge quarantine batches.

use std::path::Path;

use serde::Serialize;

#[cfg(test)]
use rbu_core::ports::FileRemover;
use rbu_core::quarantine::{
    load_manifest, purge_with_metadata, restore_quarantine_batch, BatchState, PurgeReport,
    QuarantineBatch, QuarantineDisposition, QuarantineError, QuarantineManifest, QuarantineMover,
    QuarantinePlatform, QuarantineStore, RestoreReport,
};

use crate::cli::{QuarantineArgs, QuarantineCommand, QuarantineMutationArgs};
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

/// Manifest summary of one live quarantine batch, for `quarantine list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct QuarantineBatchSummary {
    pub batch_id: String,
    pub directory: std::path::PathBuf,
    pub created_unix: i64,
    pub state: BatchState,
    pub apps: usize,
    pub files_quarantined: usize,
    pub files_recycled: usize,
    pub files_restored: usize,
    pub registry_backups: usize,
    pub startup_backups: usize,
}

impl QuarantineBatchSummary {
    fn from_batch(batch: &QuarantineBatch) -> Self {
        let manifest = batch.manifest();
        Self {
            batch_id: batch.batch_id().to_string(),
            directory: batch.dir().to_path_buf(),
            created_unix: manifest.created_unix,
            state: manifest.computed_state(),
            apps: manifest.apps.len(),
            files_quarantined: manifest
                .files
                .iter()
                .filter(|entry| {
                    !entry.restored && entry.disposition == QuarantineDisposition::Quarantined
                })
                .count(),
            files_recycled: manifest
                .files
                .iter()
                .filter(|entry| entry.disposition == QuarantineDisposition::RecycleBin)
                .count(),
            files_restored: manifest.files.iter().filter(|entry| entry.restored).count(),
            registry_backups: manifest.registry_backups.len(),
            startup_backups: manifest.startup_backups.len(),
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Restore,
    Purge,
}

#[derive(Serialize)]
struct Preview<'a> {
    batch_id: &'a str,
    operation: Operation,
    actions: usize,
    files_quarantined: usize,
    registry_backups: usize,
    startup_backups: usize,
    files_recycled: usize,
    unverified_skipped: usize,
}

impl<'a> Preview<'a> {
    fn new(manifest: &'a QuarantineManifest, operation: Operation) -> Self {
        // Restoring a registry or startup entry keeps its backup on disk.
        // Purge still removes those backups, but never touches a restored file.
        let purge = matches!(operation, Operation::Purge);
        let mut files_quarantined = 0;
        let mut files_recycled = 0;
        let mut unverified_skipped = 0;
        for file in &manifest.files {
            if file.disposition == QuarantineDisposition::RecycleBin {
                files_recycled += 1;
            } else if !file.restored {
                if file.unverified && !purge {
                    unverified_skipped += 1;
                } else {
                    files_quarantined += 1;
                }
            }
        }
        let registry_backups = manifest
            .registry_backups
            .iter()
            .filter(|b| purge || !b.restored)
            .count();
        let startup_backups = manifest
            .startup_backups
            .iter()
            .filter(|b| purge || !b.restored)
            .count();
        Self {
            batch_id: &manifest.batch_id,
            operation,
            actions: files_quarantined + registry_backups + startup_backups,
            files_quarantined,
            registry_backups,
            startup_backups,
            files_recycled,
            unverified_skipped,
        }
    }

    fn text(&self) -> String {
        let verb = match self.operation {
            Operation::Restore => "restore",
            Operation::Purge => "permanently delete",
        };
        let mut text = format!(
            "Batch {} would {verb} {} item(s) ({} file/folder, {} registry, {} startup).\n",
            self.batch_id,
            self.actions,
            self.files_quarantined,
            self.registry_backups,
            self.startup_backups
        );
        if matches!(self.operation, Operation::Purge) {
            text.push_str("Purge also removes the batch metadata.\n");
        }
        if self.files_recycled > 0 {
            text.push_str(&format!(
                "Restore {} item(s) separately from the Windows Recycle Bin.\n",
                self.files_recycled
            ));
        }
        if self.unverified_skipped > 0 {
            text.push_str(&format!(
                "Skipped {} unverified item(s).\n",
                self.unverified_skipped
            ));
        }
        text
    }
}

/// Scope and trust checks shared by restore and purge, including previews.
/// A machine recovery batch needs an explicit `--machine` choice in an
/// elevated session and a protected path belonging to this account; user
/// batches are authorized against the current user's quarantine root.
fn preflight(op: &QuarantineMutationArgs, batch: &QuarantineBatch) -> Result<(), CommandError> {
    preflight_with(op, batch, rbu_win32::recovery::elevated(), |directory| {
        rbu_win32::recovery::authorize_restore(directory)
    })
}

fn preflight_with(
    op: &QuarantineMutationArgs,
    batch: &QuarantineBatch,
    elevated: bool,
    authorize: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), CommandError> {
    if op.machine != elevated {
        let message = if elevated {
            "Machine recovery batches require --machine --yes in an elevated session. Add --machine to confirm the selected batch."
        } else {
            "Machine restore or purge requires an elevated session and --machine --yes. For a user batch run without elevation or --machine."
        };
        return Err(CommandError::fatal(message, op.json));
    }
    authorize(batch.dir()).map_err(|error| CommandError::fatal(error, op.json))
}

fn preview(
    batch: &QuarantineBatch,
    operation: Operation,
    json: bool,
) -> Result<ExitStatus, CommandError> {
    if batch.manifest().pending_move {
        return Err(CommandError::fatal(
            "A move is pending recovery. Cannot preview this batch safely.",
            json,
        ));
    }
    let prediction = Preview::new(batch.manifest(), operation);
    if json {
        output::print_json(&prediction, true)?;
    } else {
        output::print_text(&prediction.text())?;
    }
    Ok(ExitStatus::Success)
}

#[derive(Debug, Serialize)]
pub(crate) struct QuarantineRestoreOutcome {
    pub batch_id: String,
    pub report: RestoreReport,
    pub state: BatchState,
}

#[derive(Debug, Serialize)]
pub(crate) struct QuarantinePurgeOutcome {
    pub batch_id: String,
    pub report: PurgeReport,
    /// False only when payload removal reported per-item errors and the batch
    /// metadata was therefore kept so the purge can be retried.
    pub metadata_removed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct QuarantineListError {
    pub batch_id: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct QuarantineList {
    pub batches: Vec<QuarantineBatchSummary>,
    pub skipped: Vec<QuarantineListError>,
}

/// Valid batches under the store root, skipping invalid manifests.
#[cfg(test)]
pub(crate) fn list_batches(
    store: &QuarantineStore,
) -> Result<Vec<QuarantineBatchSummary>, QuarantineError> {
    Ok(list_batches_report(store)?.batches)
}

/// Valid batches plus every invalid manifest that was skipped.
pub(crate) fn list_batches_report(
    store: &QuarantineStore,
) -> Result<QuarantineList, QuarantineError> {
    let ids = store.list_batch_ids()?;
    let mut batches = Vec::new();
    let mut skipped = Vec::new();
    for id in ids {
        match store.inspect_batch(&id) {
            Ok(batch) => batches.push(QuarantineBatchSummary::from_batch(&batch)),
            Err(error) => skipped.push(QuarantineListError {
                batch_id: id,
                error: error.to_string(),
            }),
        }
    }
    Ok(QuarantineList { batches, skipped })
}

pub(crate) fn restore_batch(
    directory: &Path,
    mover: &dyn QuarantineMover,
    platform: &dyn QuarantinePlatform,
) -> Result<RestoreReport, QuarantineError> {
    restore_quarantine_batch(directory, mover, platform)
}

/// Purge a batch's payloads. Only an error-free purge removes the manifest and
/// the now-empty batch directory; a partial purge keeps them for a retry.
#[cfg(test)]
pub(crate) fn purge_batch(
    directory: &Path,
    remover: &dyn FileRemover,
) -> Result<(PurgeReport, bool), QuarantineError> {
    let (report, metadata_removed, _) = purge_batch_report(directory, remover)?;
    Ok((report, metadata_removed))
}

/// Purge payloads and keep a metadata-removal failure as data instead of
/// failing the whole command after payloads were already deleted.
#[cfg(test)]
pub(crate) fn purge_batch_report(
    directory: &Path,
    remover: &dyn FileRemover,
) -> Result<(PurgeReport, bool, Option<String>), QuarantineError> {
    purge_with_metadata(directory, remover, &load_manifest(directory)?.integrity)
}

pub fn run(args: QuarantineArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    let json = match &args.command {
        QuarantineCommand::List(list) => list.json,
        QuarantineCommand::Restore(op) | QuarantineCommand::Purge(op) => op.json,
    };
    let Some(store) = context.quarantine_store.as_ref() else {
        return Err(CommandError::fatal(
            "could not verify the quarantine directory for this session",
            json,
        ));
    };
    match args.command {
        QuarantineCommand::List(list) => {
            let listing = list_batches_report(store).map_err(|error| {
                CommandError::fatal(
                    format!("could not list quarantine batches: {error}"),
                    list.json,
                )
            })?;
            if list.json {
                output::print_json(&listing, true)?;
            } else {
                let mut text = render_list(&listing.batches);
                text.push_str(&render_skipped(&listing.skipped));
                output::print_text(&text)?;
            }
            Ok(ExitStatus::Success)
        }
        QuarantineCommand::Restore(op) => {
            let batch = store.inspect_batch(&op.batch_id).map_err(|error| {
                CommandError::fatal(
                    format!("quarantine batch {}: {error}", op.batch_id),
                    op.json,
                )
            })?;
            preflight(&op, &batch)?;
            if op.dry_run {
                return preview(&batch, Operation::Restore, op.json);
            }
            let report = restore_batch(
                batch.dir(),
                context.quarantine_mover.as_ref(),
                context.quarantine_platform.as_ref(),
            )
            .map_err(|error| {
                CommandError::fatal(
                    format!("restore failed for {}: {error}", op.batch_id),
                    op.json,
                )
            })?;
            let state = load_manifest(batch.dir())
                .map(|manifest| manifest.computed_state())
                .unwrap_or_else(|_| batch.manifest().computed_state());
            if op.json {
                output::print_json(
                    &QuarantineRestoreOutcome {
                        batch_id: op.batch_id.clone(),
                        report: report.clone(),
                        state,
                    },
                    true,
                )?;
            } else {
                output::print_text(&render_restore(&op.batch_id, &report, state))?;
            }
            Ok(restore_status(&report))
        }
        QuarantineCommand::Purge(op) => {
            let batch = store.inspect_batch(&op.batch_id).map_err(|error| {
                CommandError::fatal(
                    format!("quarantine batch {}: {error}", op.batch_id),
                    op.json,
                )
            })?;
            preflight(&op, &batch)?;
            if op.dry_run {
                return preview(&batch, Operation::Purge, op.json);
            }
            let (report, metadata_removed, metadata_error) = purge_with_metadata(
                batch.dir(),
                context.remover.as_ref(),
                &batch.manifest().integrity,
            )
            .map_err(|error| {
                CommandError::fatal(
                    format!("purge failed for {}: {error}", op.batch_id),
                    op.json,
                )
            })?;
            if op.json {
                output::print_json(
                    &QuarantinePurgeOutcome {
                        batch_id: op.batch_id.clone(),
                        report: report.clone(),
                        metadata_removed,
                        metadata_error: metadata_error.clone(),
                    },
                    true,
                )?;
            } else {
                output::print_text(&render_purge(
                    &op.batch_id,
                    &report,
                    metadata_removed,
                    metadata_error.as_deref(),
                ))?;
            }
            Ok(purge_status(
                &report,
                metadata_removed,
                metadata_error.as_deref(),
            ))
        }
    }
}

fn restore_status(report: &RestoreReport) -> ExitStatus {
    let succeeded = report.files_restored + report.registry_restored + report.startup_restored;
    ExitStatus::for_actions(
        succeeded.saturating_sub(report.already_restored),
        report.errors.len(),
    )
}

fn purge_status(
    report: &PurgeReport,
    metadata_removed: bool,
    metadata_error: Option<&str>,
) -> ExitStatus {
    let succeeded = report.files_purged + report.registry_purged + report.startup_purged;
    let metadata_failed =
        metadata_error.is_some() || (report.errors.is_empty() && !metadata_removed);
    let failed = report.errors.len() + usize::from(metadata_failed);
    ExitStatus::for_actions(succeeded.saturating_sub(report.already_absent), failed)
}

fn render_list(batches: &[QuarantineBatchSummary]) -> String {
    if batches.is_empty() {
        return "No quarantine batches.\n".to_string();
    }
    let mut text = String::from(
        "BATCH_ID\tCREATED_UNIX\tSTATE\tFILES\tRECYCLED\tRESTORED\tREGISTRY\tSTARTUP\tAPPS\n",
    );
    for batch in batches {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            output::cell(&batch.batch_id),
            batch.created_unix,
            state_text(batch.state),
            batch.files_quarantined,
            batch.files_recycled,
            batch.files_restored,
            batch.registry_backups,
            batch.startup_backups,
            batch.apps,
        ));
    }
    text
}

fn render_restore(batch_id: &str, report: &RestoreReport, state: BatchState) -> String {
    let conflicts = report
        .errors
        .iter()
        .filter(|error| error.reason == rbu_core::quarantine::RestoreErrorReason::ConflictExists)
        .count();
    let mut text = format!(
        "restored {batch_id}: {} file(s), {} registry backup(s), {} startup backup(s), {} file conflict(s), {} in Recycle Bin\n",
        report.files_restored,
        report.registry_restored,
        report.startup_restored,
        conflicts,
        report.files_in_recycle_bin
    );
    for error in &report.errors {
        text.push_str(&format!(
            "error\t{}\t{}\t{}\t{}\n",
            output::cell(&error.id),
            output::cell(&error.path),
            output::cell(&reason_text(error.reason)),
            output::cell(&error.message)
        ));
    }
    if report.files_in_recycle_bin > 0 {
        text.push_str("Restore recycled items separately from the Windows Recycle Bin.\n");
    }
    text.push_str(&format!("batch state: {}\n", state_text(state)));
    text
}

fn render_purge(
    batch_id: &str,
    report: &PurgeReport,
    metadata_removed: bool,
    metadata_error: Option<&str>,
) -> String {
    let mut text = format!(
        "purged {batch_id}: {} file(s), {} registry backup(s), {} startup backup(s); metadata removed: {metadata_removed}\n",
        report.files_purged, report.registry_purged, report.startup_purged
    );
    if let Some(error) = metadata_error {
        text.push_str(&format!("metadata warning: {error}\n"));
    }
    for error in &report.errors {
        text.push_str(&format!(
            "error\t{}\t{}\t{}\t{}\n",
            output::cell(&error.id),
            output::cell(&error.path),
            output::cell(&reason_text(error.reason)),
            output::cell(&error.message)
        ));
    }
    text
}

fn render_skipped(skipped: &[QuarantineListError]) -> String {
    let mut text = String::new();
    for entry in skipped {
        text.push_str(&format!(
            "skipped\t{}\t{}\n",
            output::cell(&entry.batch_id),
            output::cell(&entry.error)
        ));
    }
    text
}

/// snake_case serialized form of a restore error reason, for text output.
fn reason_text(reason: rbu_core::quarantine::RestoreErrorReason) -> String {
    serde_json::to_value(reason)
        .ok()
        .and_then(|value| value.as_str().map(ToOwned::to_owned))
        .unwrap_or_default()
}

fn state_text(state: BatchState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|value| value.as_str().map(ToOwned::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    use rbu_core::junk::{VerifiedBackup, VerifiedBackupFile};
    use rbu_core::ports::{DeleteMode, RemoveError, RemoveOutcome};
    use rbu_core::quarantine::{
        PlatformRestoreError, QuarantineApp, QuarantineFsError, StartupCapture,
    };
    use rbu_core::startup::StartupEntry;

    /// std-only temp root: rbu-cli has no tempfile dependency.
    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let nonce = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "rbu-cli-quarantine-{}-{nonce}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct RenameMover;

    impl QuarantineMover for RenameMover {
        fn move_no_replace(
            &self,
            source: &Path,
            destination: &Path,
        ) -> Result<rbu_core::quarantine::MoveOutcome, QuarantineFsError> {
            fs::rename(source, destination)
                .map_err(|error| QuarantineFsError::Other(error.to_string()))?;
            Ok(rbu_core::quarantine::MoveOutcome::Moved { identity: None })
        }
    }

    struct TestPlatform;

    impl QuarantinePlatform for TestPlatform {
        fn import_startup_registry(
            &self,
            _file: &VerifiedBackupFile,
            _backup: &rbu_core::quarantine::StartupBackupRef,
        ) -> Result<(), PlatformRestoreError> {
            Err(PlatformRestoreError::platform("unused"))
        }

        fn restore_startup_folder(
            &self,
            _file: &VerifiedBackupFile,
            _original_path: &Path,
        ) -> Result<(), PlatformRestoreError> {
            Err(PlatformRestoreError::platform("unused"))
        }

        fn restore_startup_task(
            &self,
            _file: &VerifiedBackupFile,
            _location: &str,
        ) -> Result<(), PlatformRestoreError> {
            Err(PlatformRestoreError::platform("unused"))
        }

        fn import_registry_backup(&self, _verified: &VerifiedBackup) -> Result<(), String> {
            Ok(())
        }

        fn capture_startup(
            &self,
            _entry: &StartupEntry,
            _dest_dir: &Path,
        ) -> Result<StartupCapture, String> {
            Err("unused".into())
        }
    }

    struct DeleteRemover;

    impl FileRemover for DeleteRemover {
        fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
            let result = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            result.map_err(|error| RemoveError::new(0, error.to_string()))?;
            Ok(match mode {
                DeleteMode::Permanent => RemoveOutcome::PermanentlyDeleted,
                DeleteMode::RecycleBin => RemoveOutcome::Recycled,
            })
        }
    }

    fn batch_with_file(root: &Path) -> (QuarantineStore, PathBuf, PathBuf) {
        let store = QuarantineStore::new(root.join("quarantine"));
        let source_dir = root.join("data");
        fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("payload.bin");
        fs::write(&source, b"payload").unwrap();
        let mut batch = store
            .create_batch(vec![QuarantineApp {
                id: "app-1".into(),
                name: "Demo".into(),
            }])
            .unwrap();
        batch.quarantine_file(&RenameMover, &source).unwrap();
        let directory = batch.dir().to_path_buf();
        (store, directory, source)
    }

    #[test]
    fn r09_preview_counts_actions_in_text_and_json() {
        use rbu_core::quarantine::{RegistryBackupRef, StartupBackupKind, StartupBackupRef};
        let temp = TempRoot::new();
        let (_, dir, _) = batch_with_file(&temp.0);
        let mut manifest = load_manifest(&dir).unwrap();
        manifest.files.clear();
        manifest.registry_backups.push(RegistryBackupRef {
            id: "reg-1".into(),
            rel_path: "registry/reg-1".into(),
            manifest_sha256: "a".repeat(64),
            restored: true,
        });
        manifest.startup_backups.push(StartupBackupRef {
            id: "startup-1".into(),
            rel_path: "startup/startup-1".into(),
            source: StartupBackupKind::ScheduledTask,
            location: "Task".into(),
            name: "Task".into(),
            original_path: None,
            registry_view: None,
            files: vec![],
            restored: false,
        });
        for registry_done in [true, false] {
            manifest.registry_backups[0].restored = registry_done;
            manifest.startup_backups[0].restored = !registry_done;
            let restore = Preview::new(&manifest, Operation::Restore);
            let json = serde_json::to_value(&restore).unwrap();
            assert_eq!(json["actions"], 1);
            assert_eq!(json["registry_backups"], usize::from(!registry_done));
            assert_eq!(json["startup_backups"], usize::from(registry_done));
            assert!(restore.text().contains("would restore 1 item"));
            let purge = Preview::new(&manifest, Operation::Purge);
            assert_eq!(serde_json::to_value(&purge).unwrap()["actions"], 2);
            assert!(purge.text().contains("permanently delete 2 item"));
        }
    }

    #[test]
    fn list_restore_and_purge_round_trip_on_a_temp_store() {
        let temp = TempRoot::new();
        let (store, directory, source) = batch_with_file(&temp.0);
        let listed = list_batches(&store).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].batch_id,
            directory.file_name().unwrap().to_str().unwrap()
        );
        assert_eq!(listed[0].files_quarantined, 1);
        assert_eq!(listed[0].state, BatchState::Active);
        assert!(!source.exists());

        let report = restore_batch(&directory, &RenameMover, &TestPlatform).unwrap();
        assert_eq!(report.files_restored, 1);
        assert!(report.errors.is_empty());
        assert_eq!(fs::read(&source).unwrap(), b"payload");
        assert_eq!(list_batches(&store).unwrap()[0].state, BatchState::Restored);

        let purge_temp = TempRoot::new();
        let (purge_store, purge_dir, _source) = batch_with_file(&purge_temp.0);
        let (report, metadata_removed) = purge_batch(&purge_dir, &DeleteRemover).unwrap();
        assert_eq!(report.files_purged, 1);
        assert!(report.errors.is_empty());
        assert!(metadata_removed);
        assert!(!purge_dir.join("manifest.json").exists());
        assert!(!purge_dir.exists());
        assert!(list_batches(&purge_store).unwrap().is_empty());
    }

    #[test]
    fn list_skips_batches_with_invalid_manifests() {
        let temp = TempRoot::new();
        let store = QuarantineStore::new(temp.0.join("quarantine"));
        let _batch = batch_with_file(&temp.0);
        let corrupt = store.root().join("20261230T155021Z-0123456789abcdef");
        fs::create_dir_all(&corrupt).unwrap();
        fs::write(corrupt.join("manifest.json"), b"{not json").unwrap();
        assert_eq!(list_batches(&store).unwrap().len(), 1);
        let report = list_batches_report(&store).unwrap();
        assert_eq!(report.batches.len(), 1);
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(
            report.skipped[0].batch_id,
            "20261230T155021Z-0123456789abcdef"
        );
        assert!(!report.skipped[0].error.is_empty());
    }

    #[test]
    fn failed_purge_keeps_metadata_for_retry() {
        struct RefusingRemover;
        impl FileRemover for RefusingRemover {
            fn remove(
                &self,
                _path: &Path,
                _mode: DeleteMode,
            ) -> Result<RemoveOutcome, RemoveError> {
                Err(RemoveError::new(32, "in use"))
            }
        }
        let temp = TempRoot::new();
        let (store, directory, _source) = batch_with_file(&temp.0);
        let (report, metadata_removed) = purge_batch(&directory, &RefusingRemover).unwrap();
        assert!(report.has_failures());
        assert!(!metadata_removed);
        assert!(directory.join("manifest.json").is_file());
        assert_eq!(list_batches(&store).unwrap().len(), 1);
    }

    #[test]
    #[cfg(windows)]
    fn metadata_failure_after_payload_purge_reports_truthful_counts() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = TempRoot::new();
        let (_store, directory, _source) = batch_with_file(&temp.0);
        let manifest = directory.join("manifest.json");
        let _held_without_delete_share = fs::OpenOptions::new()
            .read(true)
            .share_mode(1) // FILE_SHARE_READ only: deletes must fail while held.
            .open(&manifest)
            .unwrap();

        let (report, metadata_removed, metadata_error) =
            purge_batch_report(&directory, &DeleteRemover).unwrap();
        assert_eq!(report.files_purged, 1);
        assert!(report.errors.is_empty());
        assert!(!metadata_removed);
        assert!(metadata_error.is_some());
        assert!(manifest.is_file());
    }

    #[test]
    fn quarantine_outcomes_report_total_failure_partial_and_success() {
        let item_error = || rbu_core::quarantine::RestoreItemError {
            category: rbu_core::quarantine::RestoreCategory::File,
            id: "item-1".into(),
            path: r"c:\demo\file.txt".into(),
            reason: rbu_core::quarantine::RestoreErrorReason::ConflictExists,
            message: "conflict".into(),
        };
        let mut restore = RestoreReport::default();
        assert_eq!(restore_status(&restore), ExitStatus::Success);
        restore.errors.push(item_error());
        assert_eq!(restore_status(&restore), ExitStatus::Failure);
        restore.files_restored = 1;
        assert_eq!(restore_status(&restore), ExitStatus::Partial);
        restore.already_restored = 1;
        assert_eq!(restore_status(&restore), ExitStatus::Failure);
        restore.errors.clear();
        assert_eq!(restore_status(&restore), ExitStatus::Success);
        assert_eq!(
            restore_status(&RestoreReport {
                files_in_recycle_bin: 2,
                ..RestoreReport::default()
            }),
            ExitStatus::Success,
            "Recycle Bin items are skipped, not failures"
        );

        let mut purge = PurgeReport::default();
        assert_eq!(purge_status(&purge, true, None), ExitStatus::Success);
        purge.errors.push(item_error());
        assert_eq!(purge_status(&purge, false, None), ExitStatus::Failure);
        purge.files_purged = 1;
        assert_eq!(purge_status(&purge, false, None), ExitStatus::Partial);
        purge.already_absent = 1;
        assert_eq!(purge_status(&purge, false, None), ExitStatus::Failure);
        purge.already_absent = 0;
        purge.errors.clear();
        assert_eq!(
            purge_status(&purge, false, Some("metadata locked")),
            ExitStatus::Partial
        );
        let empty = PurgeReport::default();
        assert_eq!(
            purge_status(&empty, false, Some("metadata locked")),
            ExitStatus::Failure
        );
    }

    #[test]
    fn purge_preflight_requires_machine_choice_trust_and_leaves_batches_intact() {
        let temp = TempRoot::new();
        let (store, selected_dir, selected_source) = batch_with_file(&temp.0);
        let other_temp = TempRoot::new();
        let (other_store, other_dir, other_source) = batch_with_file(&other_temp.0);
        let id = selected_dir.file_name().unwrap().to_str().unwrap();
        let batch = store.inspect_batch(id).unwrap();
        let op = |machine: bool| QuarantineMutationArgs {
            machine,
            batch_id: id.to_string(),
            yes: true,
            dry_run: false,
            json: true,
        };

        for (machine, elevated, authorize_ok) in [
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            let error = preflight_with(&op(machine), &batch, elevated, |_| {
                if authorize_ok {
                    Ok(())
                } else {
                    Err("untrusted machine recovery path".to_string())
                }
            })
            .unwrap_err();
            assert!(error.json, "error keeps JSON mode");
            assert!(selected_dir.join("manifest.json").is_file());
            assert!(!selected_source.exists() && !other_source.exists());
            assert!(store.inspect_batch(id).is_ok());
            assert!(load_manifest(&other_dir).is_ok());
        }

        // With the explicit mode and trusted path, only the selected batch is
        // purged; a sibling batch remains intact and restorable.
        preflight_with(&op(true), &batch, true, |_| Ok(())).unwrap();
        let (report, metadata_removed) = purge_batch(&selected_dir, &DeleteRemover).unwrap();
        assert!(report.errors.is_empty());
        assert!(metadata_removed);
        assert!(!selected_dir.exists());
        assert!(load_manifest(&other_dir).is_ok());
        assert_eq!(other_store.list_batch_ids().unwrap().len(), 1);
    }
}
