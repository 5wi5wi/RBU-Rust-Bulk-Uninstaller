//! Filesystem candidate discovery.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::junk::model::{JunkFailure, JunkKind, JunkScanDepth, ScanWarningReason};
use crate::model::AppEntry;
use crate::paths::SystemPaths;
use crate::ports::{FileSystem, ShortcutResolver};
use crate::safety::PathRole;
use crate::util::{
    app_name_variants, decode_text, decode_xml_entities, exe_path_from_command, expand_env_vars,
    is_publisher_name, normalize_name_key, normalize_path_key, path_is_within,
};

pub(super) struct ScannedPath {
    pub app_index: usize,
    pub path: PathBuf,
    pub kind: JunkKind,
    pub role: PathRole,
    pub target: Option<PathBuf>,
    /// Proven by the scanner: only exact, exclusive matches may auto-check.
    pub exact: bool,
    pub match_reason: String,
    /// New locations only offered at the Advanced depth.
    pub advanced: bool,
}

pub(super) fn collect(
    fs: &dyn FileSystem,
    shortcuts: &dyn ShortcutResolver,
    paths: &SystemPaths,
    apps: &[AppEntry],
    failures: &mut Vec<JunkFailure>,
    depth: JunkScanDepth,
) -> Vec<ScannedPath> {
    if depth == JunkScanDepth::Safe {
        return collect_safe(fs, paths, apps);
    }
    // Enumerate the shared system locations once, then match every removed app
    // against that snapshot in memory. Re-reading AppData, Start Menu/Desktop
    // shortcuts, task XML and the four Software roots per app made this scan
    // O(apps x system) in both I/O and COM calls.
    let appdata = AppDataSnapshot::capture(fs, paths, failures);
    let shortcut_snapshot = ShortcutSnapshot::capture(fs, shortcuts, paths);
    let tasks = if apps.iter().any(|app| app.install_location.is_some()) {
        TaskSnapshot::capture(fs, paths)
    } else {
        TaskSnapshot::default()
    };
    let mut appdata_children: HashMap<PathBuf, Vec<(PathBuf, String)>> = HashMap::new();
    let names: Vec<AppNames> = apps.iter().map(AppNames::new).collect();

    let mut found = Vec::new();
    for (app_index, app) in apps.iter().enumerate() {
        if let Some(install) = &app.install_location {
            if crate::safety::checked_local_path(fs, install).is_ok() && fs.is_dir(install) {
                found.push(ScannedPath {
                    app_index,
                    path: install.clone(),
                    kind: JunkKind::InstallDirectory,
                    role: PathRole::InstallDirectory,
                    target: None,
                    exact: true,
                    advanced: false,
                    match_reason: format!("Exact install directory of {}.", app.display_name),
                });
            }
            if let Some(parent) = install.parent() {
                if is_publisher_parent(parent, paths)
                    && fs.is_dir(parent)
                    && fs.read_dir(parent).is_ok_and(|entries| entries.is_empty())
                {
                    found.push(ScannedPath {
                        app_index,
                        path: parent.to_path_buf(),
                        kind: JunkKind::PublisherDirectory,
                        role: PathRole::PublisherDirectory,
                        target: None,
                        exact: false,
                        advanced: false,
                        match_reason: format!(
                            "Empty shared publisher folder left after removing {}; review before deleting.",
                            app.display_name
                        ),
                    });
                }
            }
        }
        collect_appdata(
            &appdata,
            app,
            &names[app_index],
            app_index,
            &mut appdata_children,
            &mut found,
            failures,
        );
        collect_shortcuts(
            &shortcut_snapshot,
            &names[app_index],
            app,
            app_index,
            failures,
            &mut found,
        );
        collect_tasks(&tasks, app, app_index, &mut found);
    }
    if depth == JunkScanDepth::Advanced {
        collect_advanced(fs, shortcuts, paths, apps, &names, failures, &mut found);
    }
    found
}

/// Safe mode: only the exact install directory. Registry exact keys are added
/// by `registry::collect`.
fn collect_safe(fs: &dyn FileSystem, paths: &SystemPaths, apps: &[AppEntry]) -> Vec<ScannedPath> {
    let mut found = Vec::new();
    let local_low = paths.local_low();
    let my_games = paths.my_games();
    let saved_games = paths.saved_games();
    let roots = [
        paths.appdata.as_ref(),
        paths.local_appdata.as_ref(),
        local_low.as_ref(),
        paths.documents.as_ref(),
        paths.desktop_user.as_ref(),
        my_games.as_ref(),
        saved_games.as_ref(),
    ];
    for (app_index, app) in apps.iter().enumerate() {
        let Some(install) = &app.install_location else {
            continue;
        };
        let install_key = normalize_path_key(install);
        if roots
            .iter()
            .flatten()
            .any(|root| path_is_within(&install_key, &normalize_path_key(root)))
        {
            continue;
        }
        if fs.exists(install) && fs.is_dir(install) {
            found.push(ScannedPath {
                app_index,
                path: install.clone(),
                kind: JunkKind::InstallDirectory,
                role: PathRole::InstallDirectory,
                target: None,
                exact: true,
                advanced: false,
                match_reason: format!("Exact install directory of {}.", app.display_name),
            });
        }
    }
    found
}

const ADVANCED_COMMON_DEPTH: usize = 3;
const ADVANCED_START_MENU_DEPTH: usize = 4;
const ADVANCED_DESKTOP_DEPTH: usize = 2;
const ADVANCED_SHELL_DEPTH: usize = 2;
const ADVANCED_LOCAL_LOW_DEPTH: usize = 3;
const ADVANCED_GAMES_DEPTH: usize = 3;
const ADVANCED_ENTRY_BUDGET: usize = 6_000;

struct AdvancedDir {
    path: PathBuf,
    leaf_key: String,
}

struct AdvancedLink {
    path: PathBuf,
    leaf_key: String,
    target: Option<PathBuf>,
}

/// Never descend into a UNC share or a non-drive path.
fn is_local_drive_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn walk_advanced_dirs(
    fs: &dyn FileSystem,
    root: &Path,
    max_depth: usize,
    budget: &mut usize,
    truncated: &mut bool,
    dirs: &mut Vec<AdvancedDir>,
) {
    if !is_local_drive_path(root) || fs.is_reparse_point(root) || !fs.is_dir(root) {
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    while let Some((parent, depth)) = stack.pop() {
        if depth >= max_depth {
            continue;
        }
        if *budget == 0 {
            *truncated = true;
            return;
        }
        let Ok(entries) = fs.read_dir(&parent) else {
            continue;
        };
        for entry in entries {
            if *budget == 0 {
                *truncated = true;
                return;
            }
            *budget -= 1;
            // Skip reparse entries before descent, never after.
            if fs.is_reparse_point(&entry.path) || !entry.is_dir {
                continue;
            }
            let Some(leaf) = entry.path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            dirs.push(AdvancedDir {
                path: entry.path.clone(),
                leaf_key: normalize_name_key(leaf),
            });
            if depth + 1 < max_depth {
                stack.push((entry.path, depth + 1));
            }
        }
    }
}

fn walk_advanced_links(
    fs: &dyn FileSystem,
    shortcuts: &dyn ShortcutResolver,
    root: &Path,
    max_depth: usize,
    budget: &mut usize,
    truncated: &mut bool,
    links: &mut Vec<AdvancedLink>,
) {
    if !is_local_drive_path(root) || fs.is_reparse_point(root) || !fs.is_dir(root) {
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    while let Some((parent, depth)) = stack.pop() {
        if depth >= max_depth {
            continue;
        }
        if *budget == 0 {
            *truncated = true;
            return;
        }
        let Ok(entries) = fs.read_dir(&parent) else {
            continue;
        };
        for entry in entries {
            if *budget == 0 {
                *truncated = true;
                return;
            }
            *budget -= 1;
            if fs.is_reparse_point(&entry.path) {
                continue;
            }
            if entry.is_dir {
                if depth + 1 < max_depth {
                    stack.push((entry.path, depth + 1));
                }
                continue;
            }
            if !entry
                .path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let leaf_key = entry
                .path
                .file_stem()
                .and_then(|name| name.to_str())
                .map(normalize_name_key)
                .unwrap_or_default();
            links.push(AdvancedLink {
                target: shortcuts.resolve(&entry.path).ok(),
                path: entry.path,
                leaf_key,
            });
        }
    }
}

/// A shell folder may be offered only when everything inside it belongs to the
/// removed app: shortcuts that name it or target its install folder, plus the
/// two Explorer metadata files. A folder with another app's shortcut or an
/// arbitrary file is rejected rather than offered for deletion.
fn shell_folder_is_app_owned(
    fs: &dyn FileSystem,
    shortcuts: &dyn ShortcutResolver,
    folder: &Path,
    app: &AppEntry,
    display_variants: &[String],
) -> bool {
    let Ok(entries) = fs.read_dir(folder) else {
        return false;
    };
    for entry in entries {
        if fs.is_reparse_point(&entry.path) || entry.is_dir {
            return false;
        }
        let is_lnk = entry
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"));
        if is_lnk {
            let leaf_key = entry
                .path
                .file_stem()
                .and_then(|name| name.to_str())
                .map(normalize_name_key)
                .unwrap_or_default();
            let target_inside = shortcuts
                .resolve(&entry.path)
                .ok()
                .is_some_and(|target| target_belongs_to(&target, app));
            if !target_inside && !display_variants.contains(&leaf_key) {
                return false;
            }
            continue;
        }
        let allowed_metadata = entry
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db")
            });
        if !allowed_metadata {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy)]
enum AdvancedBucket {
    Common,
    LocalLow,
    StartMenu,
    Desktop,
    QuickLaunchDir,
    SendToDir,
    QuickLaunchLink,
    SendToLink,
    MyGames,
    SavedGames,
}

fn collect_advanced(
    fs: &dyn FileSystem,
    shortcuts: &dyn ShortcutResolver,
    paths: &SystemPaths,
    apps: &[AppEntry],
    names: &[AppNames],
    failures: &mut Vec<JunkFailure>,
    found: &mut Vec<ScannedPath>,
) {
    let mut walks: Vec<(AdvancedBucket, PathBuf, usize)> = Vec::new();
    let mut push_walk = |bucket: AdvancedBucket, root: PathBuf, max_depth: usize| {
        if is_local_drive_path(&root) && !fs.is_reparse_point(&root) && fs.is_dir(&root) {
            walks.push((bucket, root, max_depth));
        }
    };
    for root in [&paths.common_program_files, &paths.common_program_files_x86]
        .into_iter()
        .flatten()
    {
        push_walk(AdvancedBucket::Common, root.clone(), ADVANCED_COMMON_DEPTH);
    }
    if let Some(root) = paths.local_low() {
        push_walk(AdvancedBucket::LocalLow, root, ADVANCED_LOCAL_LOW_DEPTH);
    }
    for root in [&paths.start_menu_user, &paths.start_menu_common]
        .into_iter()
        .flatten()
    {
        push_walk(
            AdvancedBucket::StartMenu,
            root.clone(),
            ADVANCED_START_MENU_DEPTH,
        );
    }
    for root in [&paths.desktop_user, &paths.desktop_public]
        .into_iter()
        .flatten()
    {
        push_walk(
            AdvancedBucket::Desktop,
            root.clone(),
            ADVANCED_DESKTOP_DEPTH,
        );
    }
    if let Some(root) = paths.quick_launch() {
        push_walk(
            AdvancedBucket::QuickLaunchDir,
            root.clone(),
            ADVANCED_SHELL_DEPTH,
        );
        push_walk(AdvancedBucket::QuickLaunchLink, root, ADVANCED_SHELL_DEPTH);
    }
    if let Some(root) = paths.send_to() {
        push_walk(
            AdvancedBucket::SendToDir,
            root.clone(),
            ADVANCED_SHELL_DEPTH,
        );
        push_walk(AdvancedBucket::SendToLink, root, ADVANCED_SHELL_DEPTH);
    }
    if let Some(root) = paths.my_games() {
        push_walk(AdvancedBucket::MyGames, root, ADVANCED_GAMES_DEPTH);
    }
    if let Some(root) = paths.saved_games() {
        push_walk(AdvancedBucket::SavedGames, root, ADVANCED_GAMES_DEPTH);
    }

    let mut common = Vec::new();
    let mut local_low = Vec::new();
    let mut start_menu = Vec::new();
    let mut desktop = Vec::new();
    let mut quick_launch = Vec::new();
    let mut send_to = Vec::new();
    let mut quick_launch_links = Vec::new();
    let mut send_to_links = Vec::new();
    let mut my_games = Vec::new();
    let mut saved_games = Vec::new();

    // Allocate the shared total budget fairly across active roots so one huge
    // location (such as Start Menu) cannot silently starve later roots like
    // My Games or Saved Games. Unused budget rolls forward to remaining roots.
    let mut remaining_budget = ADVANCED_ENTRY_BUDGET;
    let total_walks = walks.len();
    for (index, (bucket, root, max_depth)) in walks.into_iter().enumerate() {
        let remaining_walks = total_walks - index;
        let share = remaining_budget / remaining_walks;
        let mut root_budget = share;
        let mut truncated = false;
        match bucket {
            AdvancedBucket::Common => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut common,
                );
            }
            AdvancedBucket::LocalLow => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut local_low,
                );
            }
            AdvancedBucket::StartMenu => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut start_menu,
                );
            }
            AdvancedBucket::Desktop => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut desktop,
                );
            }
            AdvancedBucket::QuickLaunchDir => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut quick_launch,
                );
            }
            AdvancedBucket::SendToDir => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut send_to,
                );
            }
            AdvancedBucket::QuickLaunchLink => {
                walk_advanced_links(
                    fs,
                    shortcuts,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut quick_launch_links,
                );
            }
            AdvancedBucket::SendToLink => {
                walk_advanced_links(
                    fs,
                    shortcuts,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut send_to_links,
                );
            }
            AdvancedBucket::MyGames => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut my_games,
                );
            }
            AdvancedBucket::SavedGames => {
                walk_advanced_dirs(
                    fs,
                    &root,
                    max_depth,
                    &mut root_budget,
                    &mut truncated,
                    &mut saved_games,
                );
            }
        }
        let consumed = share.saturating_sub(root_budget);
        remaining_budget = remaining_budget.saturating_sub(consumed);
        if truncated {
            failures.push(JunkFailure::warning(
                "Advanced files",
                root.display().to_string(),
                ScanWarningReason::Other,
                format!(
                    "Advanced scan entry limit ({ADVANCED_ENTRY_BUDGET} total) reached; results for this location may be incomplete."
                ),
            ));
        }
    }

    for (app_index, app) in apps.iter().enumerate() {
        let display_variants = &names[app_index].display_variants;
        let publisher = &names[app_index].publisher;

        // Common Files: exact app-named folder, or an empty shared vendor folder.
        for dir in &common {
            if display_variants.binary_search(&dir.leaf_key).is_ok() {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::CommonFilesDirectory,
                    role: PathRole::CommonFilesApp,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!("Common Files folder named after {}.", app.display_name),
                });
                continue;
            }
            let shared_vendor = publisher
                .as_deref()
                .is_some_and(|publisher| is_publisher_name(&dir.leaf_key, publisher));
            if shared_vendor
                && !fs.is_reparse_point(&dir.path)
                && fs
                    .read_dir(&dir.path)
                    .is_ok_and(|entries| entries.is_empty())
            {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::CommonFilesDirectory,
                    role: PathRole::CommonFilesApp,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Shared vendor folder under Common Files for {}; review before deleting.",
                        app.display_name
                    ),
                });
            }
        }

        // LocalLow: extend the existing Moderate publisher/app coverage deeper.
        for dir in &local_low {
            if display_variants.binary_search(&dir.leaf_key).is_ok() {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::AppDataDirectory,
                    role: PathRole::AppDataDirectory,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "LocalLow data folder named after {}; may contain settings or saves.",
                        app.display_name
                    ),
                });
            }
        }

        // Start Menu / Desktop folders (their shortcuts come from Moderate).
        for dir in &start_menu {
            if display_variants.binary_search(&dir.leaf_key).is_ok()
                && shell_folder_is_app_owned(fs, shortcuts, &dir.path, app, display_variants)
            {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::StartMenuFolder,
                    role: PathRole::StartMenuFolder,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Start Menu folder named after {}; review before deleting.",
                        app.display_name
                    ),
                });
            }
        }
        for dir in &desktop {
            if display_variants.binary_search(&dir.leaf_key).is_ok()
                && shell_folder_is_app_owned(fs, shortcuts, &dir.path, app, display_variants)
            {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::DesktopFolder,
                    role: PathRole::DesktopFolder,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Desktop folder named after {}; review before deleting.",
                        app.display_name
                    ),
                });
            }
        }
        for dir in &quick_launch {
            if display_variants.binary_search(&dir.leaf_key).is_ok()
                && shell_folder_is_app_owned(fs, shortcuts, &dir.path, app, display_variants)
            {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::QuickLaunchFolder,
                    role: PathRole::QuickLaunchFolder,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Quick Launch folder named after {}; review before deleting.",
                        app.display_name
                    ),
                });
            }
        }
        for dir in &send_to {
            if display_variants.binary_search(&dir.leaf_key).is_ok()
                && shell_folder_is_app_owned(fs, shortcuts, &dir.path, app, display_variants)
            {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::SendToFolder,
                    role: PathRole::SendToFolder,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Send To folder named after {}; review before deleting.",
                        app.display_name
                    ),
                });
            }
        }
        for (links, kind, location) in [
            (
                &quick_launch_links,
                JunkKind::QuickLaunchShortcut,
                "Quick Launch",
            ),
            (&send_to_links, JunkKind::SendToShortcut, "Send To"),
        ] {
            for link in links {
                let target_inside = link
                    .target
                    .as_deref()
                    .is_some_and(|target| target_belongs_to(target, app));
                if target_inside || display_variants.binary_search(&link.leaf_key).is_ok() {
                    found.push(ScannedPath {
                        app_index,
                        path: link.path.clone(),
                        kind,
                        role: PathRole::Shortcut {
                            target: link.target.clone(),
                        },
                        target: link.target.clone(),
                        exact: false,
                        advanced: true,
                        match_reason: if target_inside {
                            format!("{location} shortcut targets the removed app's install folder.")
                        } else {
                            format!("{location} shortcut name matches {}.", app.display_name)
                        },
                    });
                }
            }
        }

        // Saved-game locations always require review and cleanup opt-in.
        for dir in &my_games {
            if display_variants.binary_search(&dir.leaf_key).is_ok() {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::GameDataDirectory,
                    role: PathRole::UserGamesData,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Documents\\My Games folder named after {}; saved data requires review and opt-in.",
                        app.display_name
                    ),
                });
            }
        }
        for dir in &saved_games {
            if display_variants.binary_search(&dir.leaf_key).is_ok() {
                found.push(ScannedPath {
                    app_index,
                    path: dir.path.clone(),
                    kind: JunkKind::GameDataDirectory,
                    role: PathRole::UserGamesData,
                    target: None,
                    exact: false,
                    advanced: true,
                    match_reason: format!(
                        "Saved Games folder named after {}; saved data requires review and opt-in.",
                        app.display_name
                    ),
                });
            }
        }
    }
}

/// Directory children of the shared AppData roots, captured once per batch scan.
struct AppDataSnapshot<'a> {
    fs: &'a dyn FileSystem,
    dirs: Vec<(PathBuf, String)>,
    by_leaf: HashMap<String, Vec<usize>>,
}

impl<'a> AppDataSnapshot<'a> {
    fn capture(
        fs: &'a dyn FileSystem,
        paths: &SystemPaths,
        failures: &mut Vec<JunkFailure>,
    ) -> Self {
        let roots: Vec<PathBuf> = [
            paths.appdata.as_ref(),
            paths.local_appdata.as_ref(),
            paths.program_data.as_ref(),
        ]
        .into_iter()
        .flatten()
        .cloned()
        .chain(paths.local_low())
        .chain(
            paths
                .local_appdata
                .as_ref()
                .map(|root| root.join("Programs")),
        )
        .collect();
        let mut dirs = Vec::new();
        let mut by_leaf: HashMap<String, Vec<usize>> = HashMap::new();
        for root in roots {
            for (path, leaf) in child_dirs(fs, &root, failures) {
                by_leaf.entry(leaf.clone()).or_default().push(dirs.len());
                dirs.push((path, leaf));
            }
        }
        Self { fs, dirs, by_leaf }
    }
}

/// Direct child directories with their normalized leaf names.
pub(super) fn child_dirs(
    fs: &dyn FileSystem,
    root: &Path,
    failures: &mut Vec<JunkFailure>,
) -> Vec<(PathBuf, String)> {
    if fs.is_reparse_point(root) {
        failures.push(JunkFailure::warning(
            "Files",
            root.display().to_string(),
            ScanWarningReason::ReparsePoint,
            "Skipped a redirected folder.",
        ));
        return Vec::new();
    }
    let entries = match fs.read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                failures.push(JunkFailure::warning(
                    "Files",
                    root.display().to_string(),
                    ScanWarningReason::from_io(&error),
                    error.to_string(),
                ));
            }
            return Vec::new();
        }
    };
    entries
        .into_iter()
        .filter(|entry| entry.is_dir)
        .filter_map(|entry| {
            let leaf = entry.path.file_name()?.to_str()?.to_string();
            Some((entry.path, normalize_name_key(&leaf)))
        })
        .collect()
}

fn collect_appdata(
    snapshot: &AppDataSnapshot<'_>,
    app: &AppEntry,
    names: &AppNames,
    app_index: usize,
    publisher_children: &mut HashMap<PathBuf, Vec<(PathBuf, String)>>,
    found: &mut Vec<ScannedPath>,
    failures: &mut Vec<JunkFailure>,
) {
    let mut matched = Vec::new();
    for variant in &names.variants {
        if let Some(indexes) = snapshot.by_leaf.get(variant) {
            matched.extend_from_slice(indexes);
        }
    }
    matched.sort_unstable();
    matched.dedup();

    for index in matched {
        let (path, leaf_key) = &snapshot.dirs[index];
        if names.display_variants.binary_search(leaf_key).is_ok() {
            found.push(ScannedPath {
                app_index,
                path: path.clone(),
                kind: JunkKind::AppDataDirectory,
                role: PathRole::AppDataDirectory,
                target: None,
                exact: false,
                advanced: false,
                match_reason: format!("AppData folder named after {}.", app.display_name),
            });
            continue;
        }
        let is_publisher = names.publisher.as_deref() == Some(leaf_key.as_str());
        if is_publisher {
            // Publisher folders are only expanded for actual publisher
            // matches, and only once even when several apps share it.
            let children = publisher_children
                .entry(path.clone())
                .or_insert_with(|| child_dirs(snapshot.fs, path, failures));
            // Empty means no entries at all: loose files count too, and
            // an unreadable folder is treated as not empty.
            let is_empty = !snapshot.fs.is_reparse_point(path)
                && snapshot
                    .fs
                    .read_dir(path)
                    .is_ok_and(|entries| entries.is_empty());
            if is_empty {
                found.push(ScannedPath {
                    app_index,
                    path: path.clone(),
                    kind: JunkKind::PublisherDirectory,
                    role: PathRole::PublisherDirectory,
                    target: None,
                    exact: false,
                    advanced: false,
                    match_reason: format!(
                        "Empty shared publisher folder under AppData for {}; review before deleting.",
                        app.display_name
                    ),
                });
                continue;
            }
            for (child_path, child_key) in children.iter() {
                if names.variants.binary_search(child_key).is_ok() {
                    found.push(ScannedPath {
                        app_index,
                        path: child_path.clone(),
                        kind: JunkKind::AppDataDirectory,
                        role: PathRole::AppDataDirectory,
                        target: None,
                        exact: false,
                        advanced: false,
                        match_reason: format!(
                            "AppData folder under publisher {} for {}.",
                            app.publisher.as_deref().unwrap_or_default(),
                            app.display_name
                        ),
                    });
                }
            }
            continue;
        }
        found.push(ScannedPath {
            app_index,
            path: path.clone(),
            kind: JunkKind::AppDataDirectory,
            role: PathRole::AppDataDirectory,
            target: None,
            exact: false,
            advanced: false,
            match_reason: format!("AppData folder name matches {}.", app.display_name),
        });
    }
}

struct ShortcutLink {
    path: PathBuf,
    leaf_key: String,
    kind: JunkKind,
    target: Result<PathBuf, String>,
}

struct ShortcutSnapshot {
    links: Vec<ShortcutLink>,
}

impl ShortcutSnapshot {
    fn capture(fs: &dyn FileSystem, shortcuts: &dyn ShortcutResolver, paths: &SystemPaths) -> Self {
        let mut roots = Vec::new();
        if let Some(root) = &paths.start_menu_user {
            roots.push((root.clone(), JunkKind::StartMenuShortcut, 5));
        }
        if let Some(root) = &paths.start_menu_common {
            roots.push((root.clone(), JunkKind::StartMenuShortcut, 5));
        }
        if let Some(root) = &paths.desktop_user {
            roots.push((root.clone(), JunkKind::DesktopShortcut, 1));
        }
        if let Some(root) = &paths.desktop_public {
            roots.push((root.clone(), JunkKind::DesktopShortcut, 1));
        }

        let mut links = Vec::new();
        for (root, kind, max_depth) in roots {
            let mut walked = Vec::new();
            walk_links(fs, &root, max_depth, &mut walked);
            for path in walked {
                let leaf_key = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .map(normalize_name_key)
                    .unwrap_or_default();
                // Resolve each shortcut once per batch instead of once per app.
                let target = shortcuts.resolve(&path).map_err(|error| error.to_string());
                links.push(ShortcutLink {
                    path,
                    leaf_key,
                    kind,
                    target,
                });
            }
        }
        Self { links }
    }
}

fn collect_shortcuts(
    snapshot: &ShortcutSnapshot,
    names: &AppNames,
    app: &AppEntry,
    app_index: usize,
    failures: &mut Vec<JunkFailure>,
    found: &mut Vec<ScannedPath>,
) {
    let variants = &names.variants;
    for link in &snapshot.links {
        let target = match &link.target {
            Ok(target) => Some(target.clone()),
            Err(message) => {
                if variants.contains(&link.leaf_key) {
                    failures.push(JunkFailure::warning(
                        "Shortcuts",
                        link.path.display().to_string(),
                        ScanWarningReason::IoError,
                        message.clone(),
                    ));
                }
                None
            }
        };
        let target_inside = target
            .as_deref()
            .is_some_and(|target| target_belongs_to(target, app));
        if target_inside || variants.contains(&link.leaf_key) {
            let location = match link.kind {
                JunkKind::StartMenuShortcut => "Start Menu",
                JunkKind::DesktopShortcut => "Desktop",
                _ => "Shell",
            };
            let match_reason = if target_inside {
                format!("{location} shortcut targets the removed app's install folder.")
            } else {
                format!("{location} shortcut name matches {}.", app.display_name)
            };
            found.push(ScannedPath {
                app_index,
                path: link.path.clone(),
                kind: link.kind,
                role: PathRole::Shortcut {
                    target: target.clone(),
                },
                target,
                exact: target_inside,
                advanced: false,
                match_reason,
            });
        }
    }
}

fn walk_links(fs: &dyn FileSystem, root: &Path, max_depth: usize, links: &mut Vec<PathBuf>) {
    if links.len() >= 3_000 || max_depth == 0 || !fs.is_dir(root) {
        return;
    }
    let Ok(entries) = fs.read_dir(root) else {
        return;
    };
    for entry in entries {
        if fs.is_reparse_point(&entry.path) {
            continue;
        }
        if entry.is_dir {
            walk_links(fs, &entry.path, max_depth - 1, links);
        } else if entry
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        {
            links.push(entry.path);
        }
    }
}

#[derive(Default)]
struct TaskSnapshot {
    files: Vec<TaskFile>,
}

struct TaskFile {
    path: PathBuf,
    target: PathBuf,
    target_key: String,
}

impl TaskSnapshot {
    fn capture(fs: &dyn FileSystem, paths: &SystemPaths) -> Self {
        let Some(tasks_root) = paths
            .windows_dir
            .as_ref()
            .map(|root| root.join(r"System32\Tasks"))
        else {
            return Self::default();
        };
        let mut walked = Vec::new();
        walk_files(fs, &tasks_root, 4, &mut walked);
        // Parse each task's XML once; the old code re-read every task for
        // every removed application.
        let files = walked
            .into_iter()
            .filter_map(|path| {
                let text = read_task_xml(fs, &path)?;
                let command = xml_tag(&text, "Command")?;
                let command = expand_env_vars(command.trim_matches('"').trim());
                let target = exe_path_from_command(&command)?;
                let target_key = normalize_path_key(&target);
                Some(TaskFile {
                    path,
                    target,
                    target_key,
                })
            })
            .collect();
        Self { files }
    }
}

fn collect_tasks(
    snapshot: &TaskSnapshot,
    app: &AppEntry,
    app_index: usize,
    found: &mut Vec<ScannedPath>,
) {
    let Some(install) = &app.install_location else {
        return;
    };
    let install_key = normalize_path_key(install);
    for task in &snapshot.files {
        if path_is_within(&task.target_key, &install_key) {
            found.push(ScannedPath {
                app_index,
                path: task.path.clone(),
                kind: JunkKind::ScheduledTask,
                role: PathRole::Other,
                target: Some(task.target.clone()),
                exact: false,
                advanced: false,
                match_reason: format!(
                    "Scheduled task runs an executable inside {}'s install folder.",
                    app.display_name
                ),
            });
        }
    }
}

fn walk_files(fs: &dyn FileSystem, root: &Path, max_depth: usize, files: &mut Vec<PathBuf>) {
    if files.len() >= 2_000 || max_depth == 0 || !fs.is_dir(root) {
        return;
    }
    let Ok(entries) = fs.read_dir(root) else {
        return;
    };
    for entry in entries {
        if fs.is_reparse_point(&entry.path) {
            continue;
        }
        if entry.is_dir {
            walk_files(fs, &entry.path, max_depth - 1, files);
        } else {
            files.push(entry.path);
        }
    }
}

/// Task XML is tiny metadata; cap the read so a corrupt path cannot balloon it.
const TASK_XML_LIMIT: usize = 256 * 1024;

/// Read a scheduled-task XML as text. Task Scheduler stores UTF-16 LE, which
/// `read_to_string` rejects as invalid UTF-8, so decode the raw bytes instead.
fn read_task_xml(fs: &dyn FileSystem, path: &Path) -> Option<String> {
    let bytes = fs.read_prefix(path, TASK_XML_LIMIT).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(decode_text(&bytes))
}

fn xml_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(decode_xml_entities(text[start..end].trim()))
}

struct AppNames {
    variants: Vec<String>,
    display_variants: Vec<String>,
    publisher: Option<String>,
}

impl AppNames {
    fn new(app: &AppEntry) -> Self {
        let display_variants = app_name_variants(&app.display_name);
        debug_assert!(display_variants.windows(2).all(|pair| pair[0] <= pair[1]));
        let mut variants = display_variants.clone();
        let publisher = app.publisher.as_deref().map(normalize_name_key);
        if let Some(publisher) = &publisher {
            if !publisher.is_empty() {
                variants.push(publisher.clone());
                variants.push(normalize_name_key(&format!(
                    "{} {}",
                    app.display_name, publisher
                )));
            }
        }
        variants.retain(|variant| !variant.is_empty());
        variants.sort();
        variants.dedup();
        Self {
            variants,
            display_variants,
            publisher,
        }
    }
}

pub(super) fn name_variants(app: &AppEntry) -> Vec<String> {
    AppNames::new(app).variants
}

fn target_belongs_to(target: &Path, app: &AppEntry) -> bool {
    app.install_location.as_deref().is_some_and(|install| {
        path_is_within(&normalize_path_key(target), &normalize_path_key(install))
    })
}

fn is_publisher_parent(parent: &Path, paths: &SystemPaths) -> bool {
    let key = normalize_path_key(parent);
    let roots = [
        paths.program_files.as_ref(),
        paths.program_files_x86.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|root| normalize_path_key(root));
    for root in roots {
        if key == root || !path_is_within(&key, &root) {
            continue;
        }
        let parent_key = parent.parent().map(normalize_path_key).unwrap_or_default();
        return parent_key == root;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::junk::model::JunkKind;
    use crate::model::AppSource;
    use crate::ports::ShortcutError;
    use crate::test_support::InMemoryFileSystem;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn app() -> AppEntry {
        let mut app = AppEntry::new("a", "Acme Editor", AppSource::Registry);
        app.publisher = Some("Acme".into());
        app
    }

    struct NoShortcuts;

    impl ShortcutResolver for NoShortcuts {
        fn resolve(&self, _shortcut: &Path) -> Result<PathBuf, ShortcutError> {
            Err(ShortcutError::new(0, "shortcuts disabled"))
        }
    }

    #[derive(Default)]
    struct CountingShortcuts {
        calls: AtomicUsize,
    }

    impl CountingShortcuts {
        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl ShortcutResolver for CountingShortcuts {
        fn resolve(&self, shortcut: &Path) -> Result<PathBuf, ShortcutError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(shortcut.with_extension("exe"))
        }
    }

    #[test]
    fn variants_include_publisher_and_truncated_name() {
        let variants = name_variants(&app());
        assert!(variants.contains(&"acme editor".into()));
        assert!(variants.contains(&"acme".into()));
    }

    #[test]
    fn variants_strip_marketing_and_version_suffixes() {
        let mut app = app();
        app.display_name = "7-Zip 24.08 (x64)".into();
        let variants = name_variants(&app);
        assert!(
            variants.contains(&"7-zip".to_string()),
            "version suffix must not hide the app name: {variants:?}"
        );
    }

    #[test]
    fn appdata_candidates_match_app_and_publisher_children() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let app = app();
        let appdata = paths.appdata.clone().unwrap();
        let fs = InMemoryFileSystem::new()
            .with_file(appdata.join("Acme Editor").join("config.json"), b"{}")
            .with_file(
                appdata.join("Acme").join("Acme Editor").join("cache.bin"),
                b"x",
            );
        let snapshot = AppDataSnapshot::capture(&fs, &paths, &mut Vec::new());
        let mut children = HashMap::new();
        let mut found = Vec::new();
        collect_appdata(
            &snapshot,
            &app,
            &AppNames::new(&app),
            0,
            &mut children,
            &mut found,
            &mut Vec::new(),
        );
        let names: Vec<_> = found
            .iter()
            .map(|candidate| {
                candidate
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        assert!(names.contains(&"Acme Editor".to_string()));
    }

    #[test]
    fn file_only_publisher_directory_is_not_emitted_as_publisher_directory() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let app = app();
        let appdata = paths.appdata.clone().unwrap();
        let publisher_dir = appdata.join("Acme");
        let fs = InMemoryFileSystem::new().with_file(publisher_dir.join("loose.txt"), b"x");
        let snapshot = AppDataSnapshot::capture(&fs, &paths, &mut Vec::new());
        let mut children = HashMap::new();
        let mut found = Vec::new();
        collect_appdata(
            &snapshot,
            &app,
            &AppNames::new(&app),
            0,
            &mut children,
            &mut found,
            &mut Vec::new(),
        );
        assert!(
            !found.iter().any(|candidate| {
                candidate.path == publisher_dir && candidate.kind == JunkKind::PublisherDirectory
            }),
            "a publisher folder holding loose files is not empty: {found:?}",
            found = found
                .iter()
                .map(|candidate| (&candidate.path, candidate.kind))
                .collect::<Vec<_>>()
        );
        assert!(
            !found
                .iter()
                .any(|candidate| candidate.path == publisher_dir),
            "a file-only publisher folder must not be emitted at all: {found:?}",
            found = found
                .iter()
                .map(|candidate| (&candidate.path, candidate.kind))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn app_named_after_its_publisher_is_emitted_as_appdata_directory() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let mut named = AppEntry::new("spotify", "Spotify", AppSource::Registry);
        named.publisher = Some("Spotify".into());
        let appdata = paths.appdata.clone().unwrap();
        let app_dir = appdata.join("Spotify");
        let fs = InMemoryFileSystem::new().with_file(app_dir.join("data.bin"), b"x");
        let snapshot = AppDataSnapshot::capture(&fs, &paths, &mut Vec::new());
        let mut children = HashMap::new();
        let mut found = Vec::new();
        collect_appdata(
            &snapshot,
            &named,
            &AppNames::new(&named),
            0,
            &mut children,
            &mut found,
            &mut Vec::new(),
        );
        assert!(
            found.iter().any(|candidate| {
                candidate.path == app_dir && candidate.kind == JunkKind::AppDataDirectory
            }),
            "display_name == publisher must not be skipped as a container: {found:?}",
            found = found
                .iter()
                .map(|candidate| (&candidate.path, candidate.kind))
                .collect::<Vec<_>>()
        );
        assert!(
            !found.iter().any(|candidate| {
                candidate.path == app_dir && candidate.kind == JunkKind::PublisherDirectory
            }),
            "the app folder itself is not an empty publisher folder: {found:?}",
            found = found
                .iter()
                .map(|candidate| (&candidate.path, candidate.kind))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn publisher_container_with_matching_child_is_expanded_not_emitted_as_appdata() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let app = app();
        let appdata = paths.appdata.clone().unwrap();
        let container = appdata.join("Acme");
        let child = container.join("Acme Editor");
        let fs = InMemoryFileSystem::new().with_file(child.join("cache.bin"), b"x");
        let snapshot = AppDataSnapshot::capture(&fs, &paths, &mut Vec::new());
        let mut children = HashMap::new();
        let mut found = Vec::new();
        collect_appdata(
            &snapshot,
            &app,
            &AppNames::new(&app),
            0,
            &mut children,
            &mut found,
            &mut Vec::new(),
        );
        assert!(
            !found.iter().any(|candidate| candidate.path == container),
            "a publisher container must not be emitted itself: {found:?}",
            found = found
                .iter()
                .map(|candidate| (&candidate.path, candidate.kind))
                .collect::<Vec<_>>()
        );
        assert!(
            found
                .iter()
                .any(|candidate| candidate.path == child
                    && candidate.kind == JunkKind::AppDataDirectory),
            "the matching app child inside the publisher container must still be emitted: {found:?}",
            found = found
                .iter()
                .map(|candidate| (&candidate.path, candidate.kind))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn local_appdata_programs_is_scanned() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let app = app();
        let programs = paths.local_appdata.as_ref().unwrap().join("Programs");
        let fs = InMemoryFileSystem::new()
            .with_file(programs.join("Acme Editor").join("app.exe"), b"exe");
        let snapshot = AppDataSnapshot::capture(&fs, &paths, &mut Vec::new());
        let mut children = HashMap::new();
        let mut found = Vec::new();
        collect_appdata(
            &snapshot,
            &app,
            &AppNames::new(&app),
            0,
            &mut children,
            &mut found,
            &mut Vec::new(),
        );
        assert!(found
            .iter()
            .any(|candidate| candidate.path == programs.join("Acme Editor")));
    }

    #[test]
    fn bulk_scan_matches_every_app_against_one_snapshot() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let appdata = paths.appdata.clone().unwrap();

        let mut acme = app();
        acme.install_location = Some(paths.program_files.clone().unwrap().join("Acme Editor"));
        let mut other = AppEntry::new("b", "Other Tool", AppSource::Registry);
        other.publisher = Some("Other Corp".into());
        other.install_location = Some(paths.program_files.clone().unwrap().join("Other Tool"));

        let fs = InMemoryFileSystem::new()
            .with_file(appdata.join("Acme Editor").join("config.json"), b"{}")
            .with_file(
                appdata.join("Acme").join("Acme Editor").join("cache.bin"),
                b"x",
            )
            .with_file(
                appdata
                    .join("Other Corp")
                    .join("Other Tool")
                    .join("data.bin"),
                b"y",
            );
        let apps = vec![acme, other];
        let found = collect(
            &fs,
            &NoShortcuts,
            &paths,
            &apps,
            &mut Vec::new(),
            JunkScanDepth::Moderate,
        );

        let for_app = |index: usize| {
            found
                .iter()
                .filter(|candidate| candidate.app_index == index)
                .map(|candidate| candidate.path.clone())
                .collect::<Vec<_>>()
        };
        assert!(for_app(0).contains(&appdata.join("Acme Editor")));
        assert!(for_app(0).contains(&appdata.join(r"Acme\Acme Editor")));
        assert!(for_app(1).contains(&appdata.join(r"Other Corp\Other Tool")));
    }

    #[test]
    fn shortcuts_are_resolved_once_per_batch_not_per_app() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let link = paths.desktop_user.as_ref().unwrap().join("Acme Editor.lnk");
        let fs = InMemoryFileSystem::new().with_file(&link, b"lnk");
        let shortcut = CountingShortcuts::default();
        let apps = vec![app(), app()];
        let mut failures = Vec::new();

        let found = collect(
            &fs,
            &shortcut,
            &paths,
            &apps,
            &mut failures,
            JunkScanDepth::Moderate,
        );

        assert_eq!(
            shortcut.calls(),
            1,
            "a batch scan must resolve each .lnk once, not once per app"
        );
        assert_eq!(found.len(), 2, "both apps should see the matching shortcut");
        assert!(failures.is_empty());
    }

    fn task_path(paths: &SystemPaths, name: &str) -> PathBuf {
        paths
            .windows_dir
            .as_ref()
            .unwrap()
            .join("System32")
            .join("Tasks")
            .join(name)
    }

    fn utf16le_with_bom(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    fn task_xml(command: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task><Actions><Exec><Command>{command}</Command></Exec></Actions></Task>"#
        )
    }

    #[test]
    fn utf16le_task_xml_with_entities_finds_the_installer() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let install = paths.program_files.as_ref().unwrap().join("Acme Editor");
        let mut app = app();
        app.install_location = Some(install.clone());
        let exe = install.join("acme.exe");
        let xml = task_xml(&format!("&quot;{}&quot; /background", exe.display()));
        let path = task_path(&paths, "Acme Editor");
        let fs = InMemoryFileSystem::new().with_file(path.clone(), utf16le_with_bom(&xml));

        let snapshot = TaskSnapshot::capture(&fs, &paths);
        let mut found = Vec::new();
        collect_tasks(&snapshot, &app, 0, &mut found);

        assert_eq!(found.len(), 1, "the UTF-16 task XML must be readable");
        assert_eq!(found[0].kind, JunkKind::ScheduledTask);
        assert_eq!(found[0].path, path);
        assert_eq!(found[0].target.as_deref(), Some(exe.as_path()));
    }

    #[test]
    fn utf8_task_xml_entities_are_decoded() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let install = paths.program_files.as_ref().unwrap().join("Acme & Co");
        let mut app = app();
        app.install_location = Some(install.clone());
        let exe = install.join("acme.exe");
        // Task Scheduler escapes the ampersand as `&amp;`.
        let xml = task_xml(&format!("&quot;{}&quot;", exe.display())).replace('&', "&amp;");
        let xml = xml.replace("&amp;quot;", "&quot;");
        let path = task_path(&paths, "Acme & Co");
        let fs = InMemoryFileSystem::new().with_file(path, xml.as_bytes());

        let snapshot = TaskSnapshot::capture(&fs, &paths);
        let mut found = Vec::new();
        collect_tasks(&snapshot, &app, 0, &mut found);

        assert_eq!(
            found.len(),
            1,
            "`&amp;` must decode to `&` for path matching"
        );
        assert_eq!(found[0].target.as_deref(), Some(exe.as_path()));
    }

    #[test]
    fn advanced_scan_skips_reparse_entries_before_descent() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let common = paths.common_program_files.as_ref().unwrap();
        let junction = common.join("Junction");
        let hidden = junction.join("Acme Editor");
        let fs = InMemoryFileSystem::new()
            .with_dir(&hidden)
            .with_reparse_point(&junction);
        let apps = vec![app()];

        let found = collect(
            &fs,
            &NoShortcuts,
            &paths,
            &apps,
            &mut Vec::new(),
            JunkScanDepth::Advanced,
        );

        assert!(
            !found
                .iter()
                .any(|candidate| candidate.path.starts_with(&junction)),
            "a reparse directory must never be descended into: {found:?}",
            found = found
                .iter()
                .map(|candidate| &candidate.path)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn advanced_scan_enforces_the_desktop_depth_cap() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let desktop = paths.desktop_user.as_ref().unwrap();
        let deep = desktop.join("Container").join("Nested").join("Acme Editor");
        let shallow = desktop.join("Acme Editor");
        let fs = InMemoryFileSystem::new().with_dir(&deep).with_dir(&shallow);
        let apps = vec![app()];

        let found = collect(
            &fs,
            &NoShortcuts,
            &paths,
            &apps,
            &mut Vec::new(),
            JunkScanDepth::Advanced,
        );

        assert!(!found.iter().any(|candidate| candidate.path == deep));
        assert!(found.iter().any(
            |candidate| candidate.kind == JunkKind::DesktopFolder && candidate.path == shallow
        ));
    }

    #[test]
    fn v23_large_start_menu_keeps_budget_bound_scans_game_roots_and_reports_incomplete() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let start_menu = paths.start_menu_user.as_ref().unwrap();
        let my_games = paths.my_games().unwrap();
        let saved_games = paths.saved_games().unwrap();

        let mut fs = InMemoryFileSystem::new()
            .with_dir(start_menu)
            .with_dir(&my_games)
            .with_dir(&saved_games);
        for index in 0..(ADVANCED_ENTRY_BUDGET + 250) {
            fs = fs.with_dir(start_menu.join(format!("Filler-{index:05}")));
        }
        let my_games_target = my_games.join("Acme Editor");
        let saved_games_target = saved_games.join("Acme Editor");
        fs = fs.with_dir(&my_games_target).with_dir(&saved_games_target);

        let apps = vec![app()];
        let mut failures = Vec::new();
        let found = collect(
            &fs,
            &NoShortcuts,
            &paths,
            &apps,
            &mut failures,
            JunkScanDepth::Advanced,
        );

        assert!(
            found.iter().any(|candidate| {
                candidate.kind == JunkKind::GameDataDirectory && candidate.path == my_games_target
            }),
            "My Games must still be scanned when Start Menu exceeds its share"
        );
        assert!(
            found.iter().any(|candidate| {
                candidate.kind == JunkKind::GameDataDirectory
                    && candidate.path == saved_games_target
            }),
            "Saved Games must still be scanned when Start Menu exceeds its share"
        );
        assert!(
            failures.iter().any(|failure| {
                failure.label == start_menu.display().to_string()
                    && failure.message.contains("incomplete")
            }),
            "truncated Start Menu must record an incomplete-scan warning: {failures:?}"
        );
        assert!(
            !failures.iter().any(|failure| {
                failure.label == my_games.display().to_string()
                    || failure.label == saved_games.display().to_string()
            }),
            "fully scanned game roots must not be marked incomplete: {failures:?}"
        );
    }
}
