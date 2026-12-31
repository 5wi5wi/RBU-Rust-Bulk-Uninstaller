//! Leftover scanner. Produces candidates only; deletion lives in cleanup.

mod backup;
mod cleanup;
mod curated;
mod model;
mod paths;
mod reboot;
mod registrations;
mod registry;
pub use registrations::{Registration, TaskFolders};
mod selection;
pub use selection::{CleanupChoice, FolderSelection, Mark};

pub use backup::{
    inspect_backup_contents, inspect_backup_directory, is_lowercase_sha256_hex,
    legacy_backup_files, validate_manifest_file_name, verify_backup_directory, BackupEntry,
    BackupHealth, BackupManifest, RegistryBackup, VerifiedBackup, VerifiedBackupFile,
    BACKUP_MANIFEST_FILE, BACKUP_MANIFEST_VERSION, MAX_BACKUP_FILES,
};
pub use cleanup::{
    CleanupEngine, CleanupOptions, CleanupReport, CleanupResult, CleanupStatus, CleanupSummary,
    ScheduledOnRebootSummary,
};
pub use model::{
    JunkCandidate, JunkFailure, JunkKind, JunkReport, JunkScanDepth, ScanWarningReason,
};
pub use reboot::{RebootScheduleFailure, RebootScheduleReport, RebootScheduler};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::model::AppEntry;
use crate::paths::SystemPaths;
use crate::ports::{FileSystem, RegistryReader, ShortcutResolver};
use crate::safety::{CandidateRef, ConfidenceLevel, FolderPreview, SafetyAssessment, SafetyEngine};
use crate::util::{normalize_path_key, stable_id};

pub struct JunkScanner {
    fs: Arc<dyn FileSystem>,
    registry: Arc<dyn RegistryReader>,
    shortcuts: Arc<dyn ShortcutResolver>,
    paths: SystemPaths,
    depth: JunkScanDepth,
}

impl JunkScanner {
    pub fn new(
        fs: Arc<dyn FileSystem>,
        registry: Arc<dyn RegistryReader>,
        shortcuts: Arc<dyn ShortcutResolver>,
        paths: SystemPaths,
    ) -> Self {
        Self {
            fs,
            registry,
            shortcuts,
            paths,
            depth: JunkScanDepth::default(),
        }
    }

    /// Select how broadly leftovers are searched. Defaults to Moderate.
    pub fn with_depth(mut self, depth: JunkScanDepth) -> Self {
        self.depth = depth;
        self
    }

    pub fn depth(&self) -> JunkScanDepth {
        self.depth
    }

    /// An app may have been removed outside RBU. Treat the input as a name,
    /// never a path, publisher, executable or uninstall command. Only direct
    /// children of the user's data roots can be offered for review.
    pub fn scan_removed_data(
        &self,
        input: &str,
        remaining: &[AppEntry],
    ) -> Result<(AppEntry, JunkReport), String> {
        self.scan_named_data(input, remaining, false, None)
    }

    /// Include dedicated launcher directories only when the caller can verify
    /// references from other startup entries, scheduled tasks and services.
    pub fn scan_related_data(
        &self,
        input: &str,
        remaining: &[AppEntry],
        user_sid: Option<&str>,
    ) -> Result<(AppEntry, JunkReport), String> {
        self.scan_named_data(input, remaining, true, user_sid)
    }

    fn scan_named_data(
        &self,
        input: &str,
        remaining: &[AppEntry],
        include_shared: bool,
        launcher_user: Option<&str>,
    ) -> Result<(AppEntry, JunkReport), String> {
        use crate::util::{app_name_variants, normalize_name_key};
        let name = input.trim();
        if self.depth == JunkScanDepth::Safe {
            return Err(
                "Safe leftover depth does not scan application data. Choose Moderate or Advanced."
                    .into(),
            );
        }
        let key = normalize_name_key(name);
        if name.is_empty()
            || name.len() > 255
            || name.ends_with('.')
            || name
                .chars()
                .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
        {
            return Err("Enter only the app's folder name, without a path or wildcard.".into());
        }
        let compact = |s: &str| {
            s.chars()
                .filter(|ch| ch.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let search = compact(name);
        if search.is_empty() || crate::safety::shared_data_name(&key) {
            return Err("This is a shared folder name. Choose a specific removed app.".into());
        }
        if remaining.iter().any(|app| {
            app_name_variants(&app.display_name)
                .iter()
                .any(|v| compact(v) == search)
                || app.publisher.as_ref().is_some_and(|p| compact(p) == search)
                || app
                    .install_location
                    .as_deref()
                    .and_then(Path::file_name)
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| compact(n) == search)
                || app
                    .display_icon
                    .as_deref()
                    .and_then(crate::util::exe_path_from_command)
                    .as_deref()
                    .and_then(Path::file_stem)
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| compact(n) == search)
                || (search == "code" && compact(&app.display_name).contains("visualstudiocode"))
        }) {
            return Err(
                "This name matches an installed app or its publisher. Check Applications first."
                    .into(),
            );
        }
        let app = AppEntry::new(
            stable_id("removed-data", &[&key]),
            name,
            crate::model::AppSource::Orphaned,
        );
        let safety = SafetyEngine::new(self.fs.as_ref(), &self.paths, remaining);
        let mut report = JunkReport::default();
        let mut seen = std::collections::BTreeSet::new();
        let folded = name.to_lowercase();
        let roots = [
            (self.paths.appdata.clone(), false),
            (self.paths.local_appdata.clone(), false),
            (self.paths.local_low(), false),
            (self.paths.program_data.clone(), true),
            (self.paths.public_root.clone(), true),
        ];
        for (root, shared) in roots {
            let Some(root) = root else {
                continue;
            };
            if shared && (!include_shared || search.len() < 3) {
                continue;
            }
            for (path, _) in paths::child_dirs(self.fs.as_ref(), &root, &mut report.failures) {
                let Some(leaf) = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_lowercase)
                else {
                    continue;
                };
                let matches = if shared {
                    launcher_directory(&leaf, &folded, launcher_user)
                } else {
                    leaf == folded
                        || (search.len() >= 3
                            && (backup_product(&leaf) == Some(&folded)
                                || leaf == format!("{folded} app.exe")
                                || leaf == format!("{folded}.exe")))
                };
                if !matches
                    || path.parent() != Some(root.as_path())
                    || !seen.insert(normalize_path_key(&path))
                {
                    continue;
                }
                let mut contents = crate::safety::FolderPreview::default();
                let assessment = safety.assess_with_preview(
                    &app,
                    &path,
                    &crate::safety::PathRole::AppDataDirectory,
                    Some(&mut contents),
                );
                let mut candidate = self.path_candidate(
                    &app,
                    JunkKind::AppDataDirectory,
                    path,
                    None,
                    assessment,
                    &contents,
                    false,
                    format!("Named data folder matching your search for {}.", name),
                    false,
                );
                if candidate.file_count.is_some() && !candidate.hard_blocked {
                    candidate.contents = Some(Arc::new(contents));
                }
                if shared {
                    candidate.public_launcher = self.paths.public_root.as_ref() == Some(&root);
                    let preview = candidate.contents.as_deref();
                    if !preview.is_some_and(|tree| {
                        dedicated_launcher(tree, &folded)
                            && candidate.file_count == Some(tree.entries.len() as u64)
                    }) {
                        if leaf != folded
                            || preview.is_some_and(|tree| {
                                tree.entries.iter().any(|item| {
                                    launcher_product(&item.name).as_deref() == Some(&folded)
                                })
                            })
                        {
                            report.failures.push(JunkFailure::warning(
                                "Files",
                                candidate.display,
                                ScanWarningReason::Changed,
                                "Folder kept. It contains other items or its contents could not be verified.",
                            ));
                        }
                        continue;
                    }
                }
                report.candidates.push(candidate);
            }
        }
        Ok((app, report))
    }

    /// Scan leftovers from `uninstalled`, protecting anything referenced by
    /// `remaining`.
    pub fn scan(&self, uninstalled: &[AppEntry], remaining: &[AppEntry]) -> JunkReport {
        let _span = tracing::info_span!("junk_scan").entered();
        let mut report = JunkReport::default();
        let mut candidates: BTreeMap<String, JunkCandidate> = BTreeMap::new();
        let safety = SafetyEngine::new(self.fs.as_ref(), &self.paths, remaining);
        for app in uninstalled
            .iter()
            .filter(|app| app.source.skips_leftovers())
        {
            report.failures.push(JunkFailure::warning(
                "Leftovers",
                app.display_name.clone(),
                ScanWarningReason::Other,
                "leftover scan skipped: Windows features and updates are managed by Component Based Servicing",
            ));
        }
        let filtered_storage;
        let scannable = if uninstalled.iter().any(|app| app.source.skips_leftovers()) {
            filtered_storage = uninstalled
                .iter()
                .filter(|app| !app.source.skips_leftovers())
                .cloned()
                .collect::<Vec<_>>();
            filtered_storage.as_slice()
        } else {
            uninstalled
        };
        if scannable.is_empty() {
            return report;
        }

        for scanned in paths::collect(
            self.fs.as_ref(),
            self.shortcuts.as_ref(),
            &self.paths,
            scannable,
            &mut report.failures,
            self.depth,
        ) {
            let app = &scannable[scanned.app_index];
            let mut contents = crate::safety::FolderPreview::default();
            let role = if scanned.kind == JunkKind::AppDataDirectory
                && app.install_location.as_ref().is_some_and(|path| {
                    normalize_path_key(path) == normalize_path_key(&scanned.path)
                }) {
                crate::safety::PathRole::InstallDirectory
            } else {
                scanned.role
            };
            let assessment =
                safety.assess_with_preview(app, &scanned.path, &role, Some(&mut contents));
            let mut candidate = self.path_candidate(
                app,
                scanned.kind,
                scanned.path,
                scanned.target,
                assessment,
                &contents,
                scanned.exact,
                scanned.match_reason,
                scanned.advanced,
            );
            if candidate.file_count.is_some() && !candidate.hard_blocked {
                candidate.contents = Some(Arc::new(contents));
            }
            merge(&mut candidates, candidate);
        }

        let mut registry_scanned = registry::collect(
            self.registry.as_ref(),
            scannable,
            &mut report.failures,
            self.depth,
        );
        if self.depth != JunkScanDepth::Safe {
            registry_scanned.extend(registry::collect_services(
                self.registry.as_ref(),
                scannable,
                &mut report.failures,
            ));
        }
        for scanned in registry_scanned {
            let app = &scannable[scanned.app_index];
            let assessment = safety.assess_registry(app, &scanned.key, scanned.role);
            let mut candidate = registry_candidate(
                app,
                scanned.kind,
                scanned.key,
                scanned.target,
                assessment,
                scanned.exact,
                scanned.match_reason,
            );
            candidate.manual_only = scanned.kind.is_manual_only();
            merge(&mut candidates, candidate);
        }
        if self.depth != JunkScanDepth::Safe {
            for scanned in curated::collect(
                self.registry.as_ref(),
                scannable,
                remaining,
                &self.paths,
                &mut report.failures,
                self.depth,
            ) {
                match scanned {
                    curated::ScannedCurated::Value {
                        app_index,
                        registration,
                    } => {
                        let app = &scannable[app_index];
                        merge(&mut candidates, registration.candidate(app));
                    }
                    curated::ScannedCurated::Key {
                        app_index,
                        key,
                        kind,
                        target,
                        requires_review,
                        match_reason,
                        evidence,
                    } => {
                        let app = &scannable[app_index];
                        let assessment = safety.assess_curated_registry(app, &key, &evidence);
                        let mut candidate = registry_candidate(
                            app,
                            kind,
                            key,
                            target,
                            assessment,
                            true,
                            match_reason,
                        );
                        candidate.curated = Some(evidence);
                        candidate.requires_review = requires_review;
                        candidate.manual_only = kind.is_manual_only();
                        candidate.selected_by_default = candidate.exact_auto_select
                            && !candidate.requires_review
                            && !candidate.hard_blocked
                            && !candidate.manual_only
                            && candidate.confidence >= ConfidenceLevel::Good;
                        merge(&mut candidates, candidate);
                    }
                }
            }
        }

        report.candidates = candidates.into_values().collect();
        report.candidates.sort_by_cached_key(|candidate| {
            (
                std::cmp::Reverse(candidate.confidence),
                candidate.display.to_lowercase(),
            )
        });
        report
    }

    #[allow(clippy::too_many_arguments)]
    fn path_candidate(
        &self,
        app: &AppEntry,
        kind: JunkKind,
        path: PathBuf,
        target: Option<PathBuf>,
        assessment: SafetyAssessment,
        preview: &FolderPreview,
        exact_auto_select: bool,
        match_reason: String,
        advanced: bool,
    ) -> JunkCandidate {
        // The safety pass already walked this tree; reuse its counts instead of
        // traversing the directory a second time. The fallback only runs for
        // paths whose walk could not produce a complete count.
        let size_bytes = match assessment.stats {
            Some((bytes, _)) => Some(bytes),
            None if !assessment.hard_blocked && assessment.level >= ConfidenceLevel::Good => {
                directory_size(self.fs.as_ref(), &path)
            }
            None => None,
        };
        let display = display_for(&path);
        let reparse_point = !assessment.hard_blocked && self.fs.is_reparse_point(&path);
        let manual_only = kind.is_manual_only();
        let launcher = matches!(
            kind,
            JunkKind::StartMenuShortcut
                | JunkKind::DesktopShortcut
                | JunkKind::QuickLaunchShortcut
                | JunkKind::SendToShortcut
        );
        let review_data = !launcher
            && (kind == JunkKind::AppDataDirectory
                || self.paths.local_low().is_some_and(|root| {
                    crate::util::path_is_within(
                        &normalize_path_key(&path),
                        &normalize_path_key(&root),
                    )
                })
                || [
                    self.paths.appdata.as_ref(),
                    self.paths.local_appdata.as_ref(),
                    self.paths.documents.as_ref(),
                    self.paths.desktop_user.as_ref(),
                    self.paths.my_games().as_ref(),
                    self.paths.saved_games().as_ref(),
                ]
                .into_iter()
                .flatten()
                .any(|root| {
                    crate::util::path_is_within(
                        &normalize_path_key(&path),
                        &normalize_path_key(root),
                    )
                }));
        let mut candidate = finalize(
            app,
            kind,
            Some(path.clone()),
            None,
            target,
            display,
            size_bytes,
            assessment,
            manual_only,
            reparse_point,
            CandidateRef::Path(path),
            exact_auto_select,
            match_reason,
        );
        if advanced {
            candidate.confidence = candidate.confidence.min(ConfidenceLevel::Questionable);
            candidate.requires_review = true;
            candidate.selected_by_default = false;
            let reason = "Located by the Advanced scan depth; review before deleting.".to_string();
            if !candidate.reasons.contains(&reason) {
                candidate.reasons.push(reason);
            }
        }
        if review_data {
            candidate.requires_review = true;
            candidate.selected_by_default = false;
            candidate.exact_auto_select = false;
            candidate
                .reasons
                .push("May contain settings or personal data.".into());
        }
        if let Some(reason) = personal_data_finding(preview) {
            candidate.requires_review = true;
            candidate.selected_by_default = false;
            candidate.exact_auto_select = false;
            if !candidate.reasons.contains(&reason) {
                candidate.reasons.push(reason);
            }
        }
        candidate
    }
}

const PERSONAL_FILE_KINDS: &[(&str, &str)] = &[
    ("pdf", "PDF document"),
    ("doc", "Word document"),
    ("docx", "Word document"),
    ("xls", "Excel spreadsheet"),
    ("xlsx", "Excel spreadsheet"),
    ("ppt", "PowerPoint presentation"),
    ("pptx", "PowerPoint presentation"),
    ("odt", "OpenDocument text"),
    ("ods", "OpenDocument spreadsheet"),
    ("odp", "OpenDocument presentation"),
    ("psd", "Photoshop document"),
    ("kdbx", "password database"),
    ("key", "private key"),
    ("pem", "credential key"),
    ("p12", "key store"),
    ("pfx", "key store"),
    ("sav", "save file"),
    ("save", "save file"),
    ("sqlite", "SQLite database"),
    ("sqlite3", "SQLite database"),
    ("db", "database file"),
    ("mp3", "audio file"),
    ("wav", "audio file"),
    ("flac", "audio file"),
    ("m4a", "audio file"),
    ("ogg", "audio file"),
    ("mp4", "video file"),
    ("mkv", "video file"),
    ("mov", "video file"),
    ("avi", "video file"),
    ("webm", "video file"),
    ("wmv", "video file"),
    ("zip", "archive"),
    ("rar", "archive"),
    ("7z", "archive"),
    ("tar", "archive"),
    ("gz", "archive"),
];

pub(crate) fn personal_extension(extension: &str) -> bool {
    PERSONAL_FILE_KINDS
        .iter()
        .any(|(known, _)| *known == extension)
}

pub(crate) fn personal_data_finding(preview: &FolderPreview) -> Option<String> {
    for entry in &preview.entries {
        if entry.bytes.is_none() {
            continue;
        }
        let Some(extension) = Path::new(&entry.name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
        else {
            continue;
        };
        let Some((_, label)) = PERSONAL_FILE_KINDS
            .iter()
            .find(|(known, _)| *known == extension)
        else {
            continue;
        };
        return Some(format!(
            "Contains a personal {label} (.{extension}): {}. Review before deleting.",
            entry.name
        ));
    }
    None
}

fn backup_product(leaf: &str) -> Option<&str> {
    let name = leaf.strip_prefix('.').unwrap_or(leaf);
    ["backups", "backup"].iter().find_map(|suffix| {
        let base = name.strip_suffix(suffix)?;
        base.strip_suffix(['.', '-', '_', ' '])
    })
}

impl JunkCandidate {
    pub fn separate_selection(&self) -> bool {
        self.public_launcher || self.is_backup_folder()
    }

    pub fn is_backup_folder(&self) -> bool {
        self.kind == JunkKind::AppDataDirectory
            && self
                .path
                .as_deref()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                .is_some_and(|name| backup_product(&name.to_lowercase()).is_some())
    }
}

/// Only interpret known launcher suffixes. Never strip an arbitrary word.
pub fn launcher_product(file: &str) -> Option<String> {
    let lower = file.to_lowercase();
    let stem = lower.strip_suffix(".exe")?;
    [
        "startuplauncher",
        "loginlauncher",
        "startuphelper",
        "loginhelper",
        "launcher",
        "autostart",
        "startup",
    ]
    .iter()
    .find_map(|suffix| {
        let product = stem
            .strip_suffix(suffix)?
            .trim_end_matches(['.', '-', '_', ' ']);
        (product.chars().filter(|c| c.is_alphanumeric()).count() >= 3).then(|| product.to_owned())
    })
}

pub fn launcher_directory(leaf: &str, product: &str, sid: Option<&str>) -> bool {
    if leaf.contains("-s-1-")
        && !sid.is_some_and(|s| leaf.ends_with(&format!("-{}", s.to_lowercase())))
    {
        return false;
    }
    if leaf == product {
        return true;
    }
    let Some(suffix) = leaf
        .strip_prefix(product)
        .and_then(|rest| rest.strip_prefix(['.', '-', '_', ' ']))
    else {
        return false;
    };
    matches!(
        suffix.split(['.', '-', '_', ' ']).next(),
        Some("startup" | "launcher" | "autostart" | "loginhelper")
    )
}

fn dedicated_launcher(tree: &crate::safety::FolderPreview, product: &str) -> bool {
    if tree.subfolders != 0 || tree.entries.is_empty() || tree.entries.len() > 3 {
        return false;
    }
    let Some(exe) = tree
        .entries
        .iter()
        .find(|f| launcher_product(&f.name).as_deref() == Some(product))
    else {
        return false;
    };
    let name = exe.name.to_lowercase();
    let log = format!("{}.log", name.trim_end_matches(".exe"));
    let exe_log = format!("{name}.log");
    tree.entries.iter().all(|f| {
        f.depth == 0
            && f.bytes.is_some()
            && [&name, &log, &exe_log]
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(&f.name))
    })
}

fn registry_candidate(
    app: &AppEntry,
    kind: JunkKind,
    key: crate::ports::RegistryKey,
    target: Option<PathBuf>,
    assessment: SafetyAssessment,
    exact_auto_select: bool,
    match_reason: String,
) -> JunkCandidate {
    let display = format!("{}\\{}", hive_display(key.hive), key.path);
    let reference = CandidateRef::Registry(key.clone());
    finalize(
        app,
        kind,
        None,
        Some(key),
        target,
        display,
        None,
        assessment,
        kind.is_manual_only(),
        false,
        reference,
        exact_auto_select,
        match_reason,
    )
}

#[allow(clippy::too_many_arguments)]
fn finalize(
    app: &AppEntry,
    kind: JunkKind,
    path: Option<PathBuf>,
    registry_key: Option<crate::ports::RegistryKey>,
    target: Option<PathBuf>,
    display: String,
    size_bytes: Option<u64>,
    assessment: SafetyAssessment,
    manual_only: bool,
    reparse_point: bool,
    reference: CandidateRef,
    exact_auto_select: bool,
    match_reason: String,
) -> JunkCandidate {
    let id = stable_id("junk", &[kind.tag(), &reference_key(&reference)]);
    JunkCandidate {
        id,
        app_ids: vec![app.id.clone()],
        kind,
        path,
        registry_key,
        target,
        display,
        size_bytes,
        contents: None,
        file_count: assessment.stats.map(|(_, count)| count),
        confidence: assessment.level,
        match_reason,
        exact_auto_select,
        hard_blocked: assessment.hard_blocked,
        reasons: assessment.reasons,
        requires_review: false,
        public_launcher: false,
        registration: None,
        curated: None,
        selected_by_default: exact_auto_select
            && !manual_only
            && !assessment.hard_blocked
            && assessment.level >= ConfidenceLevel::Good,
        manual_only,
        reparse_point,
    }
}

fn merge(candidates: &mut BTreeMap<String, JunkCandidate>, candidate: JunkCandidate) {
    let key = candidate
        .registry_key
        .as_ref()
        .map(|key| {
            format!(
                "reg:{}:{:?}:{}",
                hive(key.hive),
                key.view,
                normalize_path_key(Path::new(&key.path))
            )
        })
        .or_else(|| {
            candidate
                .path
                .as_ref()
                .map(|path| format!("path:{}", normalize_path_key(path)))
        })
        .unwrap_or_else(|| format!("id:{}", candidate.id));

    match candidates.get_mut(&key) {
        Some(existing) => {
            let incoming_registration = candidate.registration.clone();
            let incoming_curated = candidate.curated.clone();
            for app_id in candidate.app_ids {
                if !existing.app_ids.contains(&app_id) {
                    existing.app_ids.push(app_id);
                }
            }
            for reason in candidate.reasons {
                if !existing.reasons.contains(&reason) {
                    existing.reasons.push(reason);
                }
            }
            if !candidate.match_reason.is_empty()
                && !existing.match_reason.contains(&candidate.match_reason)
            {
                if existing.match_reason.is_empty() {
                    existing.match_reason = candidate.match_reason;
                } else {
                    existing.match_reason.push(' ');
                    existing.match_reason.push_str(&candidate.match_reason);
                }
            }
            // A second match must never bypass a safety cap on the same path.
            existing.confidence = existing.confidence.min(candidate.confidence);
            existing.requires_review |= candidate.requires_review;
            existing.exact_auto_select &= candidate.exact_auto_select;
            if candidate.contents != existing.contents {
                existing.contents = None;
                existing.file_count = None;
                existing.size_bytes = None;
            }
            existing.manual_only = existing.manual_only || candidate.manual_only;
            existing.hard_blocked = existing.hard_blocked || candidate.hard_blocked;
            existing.reparse_point = existing.reparse_point || candidate.reparse_point;
            if existing.registration.is_none() {
                existing.registration = incoming_registration;
            }
            if existing.curated.is_none() {
                existing.curated = incoming_curated;
            } else if incoming_curated.is_some() && existing.curated != incoming_curated {
                existing.hard_blocked = true;
                existing.exact_auto_select = false;
                if !existing
                    .reasons
                    .iter()
                    .any(|reason| reason == "conflicting curated registry evidence")
                {
                    existing
                        .reasons
                        .push("conflicting curated registry evidence".into());
                }
            }
            existing.selected_by_default = existing.exact_auto_select
                && !existing.requires_review
                && !existing.hard_blocked
                && !existing.manual_only
                && existing.selected_by_default
                && candidate.selected_by_default;
            if existing.hard_blocked {
                existing.contents = None;
            }
        }
        None => {
            candidates.insert(key, candidate);
        }
    }
}

fn directory_size(fs: &dyn FileSystem, path: &Path) -> Option<u64> {
    directory_stats(fs, path).map(|(bytes, _)| bytes)
}

pub(crate) fn directory_stats(fs: &dyn FileSystem, path: &Path) -> Option<(u64, u64)> {
    if !fs.is_dir(path) {
        return fs.file_size(path).map(|size| (size, 1));
    }
    let mut total = 0_u64;
    let mut files = 0_u64;
    let mut budget = 20_000_usize;
    walk_stats(fs, path, 0, &mut total, &mut files, &mut budget)?;
    Some((total, files))
}

fn walk_stats(
    fs: &dyn FileSystem,
    path: &Path,
    depth: usize,
    total: &mut u64,
    files: &mut u64,
    budget: &mut usize,
) -> Option<()> {
    if depth >= 16 || *budget == 0 {
        return None;
    }
    for entry in fs.read_dir_meta(path).ok()? {
        *budget -= 1;
        if *budget == 0 {
            return None;
        }
        if entry.is_reparse_point {
            continue;
        }
        if entry.is_dir {
            walk_stats(fs, &entry.path, depth + 1, total, files, budget)?;
        } else {
            *total = total.saturating_add(entry.file_size);
            *files = files.saturating_add(1);
        }
    }
    Some(())
}

fn display_for(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn hive(hive: crate::ports::RegistryHive) -> &'static str {
    match hive {
        crate::ports::RegistryHive::Hklm => "hklm",
        crate::ports::RegistryHive::Hkcu => "hkcu",
    }
}

fn hive_display(hive: crate::ports::RegistryHive) -> &'static str {
    match hive {
        crate::ports::RegistryHive::Hklm => "HKLM",
        crate::ports::RegistryHive::Hkcu => "HKCU",
    }
}

fn reference_key(reference: &CandidateRef) -> String {
    match reference {
        CandidateRef::Path(path) => normalize_path_key(path),
        CandidateRef::Registry(key) => format!(
            "{}:{:?}:{}",
            hive(key.hive),
            key.view,
            normalize_path_key(Path::new(&key.path))
        ),
    }
}
