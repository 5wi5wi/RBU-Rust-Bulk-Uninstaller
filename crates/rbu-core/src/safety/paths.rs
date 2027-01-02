//! Path denylist and junction guards.

use std::path::{Path, PathBuf};

use crate::paths::SystemPaths;
use crate::ports::FileSystem;
use crate::safety::PathRole;
use crate::util::{is_path_child, normalize_path_key, path_is_within};

const SHARED_RUNTIME_SEGMENTS: &[&str] = &[
    ".net",
    "dotnet",
    "microsoft.net",
    "reference assemblies",
    "webview2",
    "edgewebview",
    "visual c++ redistributable",
    "vc_redist",
    "vcredist",
    "microsoft visual c++",
];

const USER_DATA_FOLDERS: &[&str] = &[
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "videos",
    "music",
];

const PROTECTED_PROGRAM_CHILDREN: &[&str] = &[
    "adobe",
    "apple",
    "common files",
    "electronic arts",
    "epic games",
    "gog galaxy",
    "google",
    "internet explorer",
    "microsoft",
    "microsoft office",
    "microsoft shared",
    "modifiablewindowsapps",
    "mozilla",
    "msbuild",
    "nvidia",
    "reference assemblies",
    "steam",
    "ubisoft",
    "uninstall information",
    "windows defender",
    "windows mail",
    "windows media player",
    "windows multimedia platform",
    "windows nt",
    "windows photo viewer",
    "windows portable devices",
    "windows powershell",
    "windows security",
    "windowsapps",
];

pub(crate) fn shared_data_name(name: &str) -> bool {
    const SHARED_DATA: &[&str] = &[
        "packages",
        "programs",
        "microsoft",
        "temp",
        "application data",
        "common files",
        "windows",
        "cache",
        "local",
        "roaming",
        "locallow",
        "appdata",
        "virtualstore",
        "connecteddevicesplatform",
        "crashdumps",
        "nvidia",
        "google",
        "apple",
        "mozilla",
        "adobe",
        "intel",
        "amd",
        "shared",
        "publishers",
        "comms",
        "d3dscache",
        "peerdistrepub",
        "placeholdertilelogofolder",
        "wsl",
        "npm",
        "npm-cache",
        "nuget",
        "pip",
        "apple computer",
    ];
    SHARED_DATA.contains(&name)
}

/// Pre-normalized deny list. Built once per `SafetyEngine`.
pub struct PathProtection {
    critical: Vec<(PathBuf, String)>,
    app_data_roots: Vec<String>,
    program_roots: Vec<String>,
    /// `<program root>\<protected child>` for every pair, built once so a scan
    /// does not allocate a temporary string per candidate.
    program_children: Vec<String>,
    windows: Option<String>,
    common_files: Vec<String>,
    user_data: Vec<(&'static str, String)>,
    shortcut_roots: Vec<String>,
    start_menu_roots: Vec<String>,
    desktop_roots: Vec<String>,
    quick_launch_roots: Vec<String>,
    send_to_roots: Vec<String>,
    game_saves_roots: Vec<String>,
}

impl PathProtection {
    pub fn new(fs: &dyn FileSystem, paths: &SystemPaths) -> Self {
        // A protected folder may be created after the snapshot. Resolve the
        // existing prefix now so an 8.3 profile alias still matches later.
        let root_key = |path: &Path| {
            for ancestor in path.ancestors() {
                if fs.exists(ancestor) {
                    let mut resolved = super::normalized_path(fs, ancestor);
                    if let Ok(tail) = path.strip_prefix(ancestor) {
                        resolved.push(tail);
                    }
                    return normalize_path_key(&resolved);
                }
            }
            normalize_path_key(path)
        };
        // Keep both the shell's current paths and the conventional profile
        // directories: a redirection can leave personal data in either place.
        let personal = [
            ("desktop", paths.desktop_user.as_ref()),
            ("documents", paths.documents.as_ref()),
            ("downloads", paths.downloads.as_ref()),
            ("pictures", paths.pictures.as_ref()),
            ("videos", paths.videos.as_ref()),
            ("music", paths.music.as_ref()),
        ];
        let mut critical_paths: Vec<PathBuf> = [
            paths.program_files.clone(),
            paths.program_files_x86.clone(),
            paths.common_program_files.clone(),
            paths.common_program_files_x86.clone(),
            paths.program_data.clone(),
            paths.local_appdata.clone(),
            paths.local_low(),
            paths.appdata.clone(),
            paths.user_profile.clone(),
            paths.public_root.clone(),
            paths.start_menu_user.clone(),
            paths.start_menu_common.clone(),
            paths.startup_user.clone(),
            paths.startup_common.clone(),
            paths.desktop_public.clone(),
            paths.windows_dir.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        critical_paths.extend(personal.iter().filter_map(|(_, path)| path.cloned()));
        if let Some(windows) = &paths.windows_dir {
            for relative in [
                "System32",
                "SysWOW64",
                "WinSxS",
                "Boot",
                "Recovery",
                "System32\\config",
            ] {
                critical_paths.push(windows.join(relative));
            }
        }
        if let Some(profile) = &paths.user_profile {
            for folder in USER_DATA_FOLDERS {
                critical_paths.push(profile.join(folder));
            }
        }
        if let Some(users) = paths.public_root.as_ref().and_then(|root| root.parent()) {
            critical_paths.push(users.to_path_buf());
        }
        let critical = critical_paths
            .into_iter()
            .map(|root| {
                let key = root_key(&root);
                (root, key)
            })
            .collect();

        let windows = paths.windows_dir.as_ref().map(|path| root_key(path));
        let mut program_roots: Vec<String> = [
            paths.program_files.as_ref(),
            paths.program_files_x86.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|path| root_key(path))
        .collect();
        program_roots.sort();
        program_roots.dedup();
        let program_children: Vec<String> = program_roots
            .iter()
            .flat_map(|root| {
                PROTECTED_PROGRAM_CHILDREN
                    .iter()
                    .map(move |child| format!("{root}\\{child}"))
            })
            .collect();
        let common_files = [
            paths.common_program_files.as_ref(),
            paths.common_program_files_x86.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|path| root_key(path))
        .collect();

        let mut user_data: Vec<(&'static str, String)> = Vec::new();
        for (label, path) in personal {
            if let Some(root) = path {
                user_data.push((label, root_key(root)));
            }
        }
        if let Some(profile) = &paths.user_profile {
            for folder in USER_DATA_FOLDERS {
                user_data.push((folder, root_key(&profile.join(folder))));
            }
        }

        let shortcut_roots = [
            paths.start_menu_user.as_ref(),
            paths.start_menu_common.as_ref(),
            paths.desktop_user.as_ref(),
            paths.desktop_public.as_ref(),
            paths.quick_launch().as_ref(),
            paths.send_to().as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|root| root_key(root))
        .collect();
        let root_list = |roots: &[Option<PathBuf>]| {
            roots
                .iter()
                .flatten()
                .map(|root| root_key(root))
                .collect::<Vec<_>>()
        };
        let start_menu_roots = root_list(&[
            paths.start_menu_user.clone(),
            paths.start_menu_common.clone(),
        ]);
        let desktop_roots = root_list(&[paths.desktop_user.clone(), paths.desktop_public.clone()]);
        let quick_launch_roots = root_list(&[paths.quick_launch()]);
        let send_to_roots = root_list(&[paths.send_to()]);
        let game_saves_roots = root_list(&[paths.my_games(), paths.saved_games()]);

        Self {
            critical,
            app_data_roots: [
                paths.appdata.as_ref(),
                paths.local_appdata.as_ref(),
                paths.local_low().as_ref(),
            ]
            .into_iter()
            .flatten()
            .map(|p| root_key(p))
            .collect(),
            program_roots,
            program_children,
            windows,
            common_files,
            user_data,
            shortcut_roots,
            start_menu_roots,
            desktop_roots,
            quick_launch_roots,
            send_to_roots,
            game_saves_roots,
        }
    }

    /// Whether an advanced role proves its own narrow root. The scanner assigns
    /// these roles; the safety layer re-checks containment so a mislabeled path
    /// never receives the exception.
    fn role_root_allows(&self, role: &PathRole, key: &str) -> bool {
        let under = |roots: &[String]| roots.iter().any(|root| is_path_child(key, root));
        match role {
            PathRole::CommonFilesApp => under(&self.common_files),
            PathRole::StartMenuFolder => under(&self.start_menu_roots),
            PathRole::DesktopFolder => under(&self.desktop_roots),
            PathRole::QuickLaunchFolder => under(&self.quick_launch_roots),
            PathRole::SendToFolder => under(&self.send_to_roots),
            PathRole::UserGamesData => under(&self.game_saves_roots),
            _ => true,
        }
    }

    /// Why a path is protected, or `None` when it is a legitimate candidate.
    ///
    /// `key` must be the caller's [`normalize_path_key`] of `candidate`; the
    /// safety engine already normalizes every candidate, so passing the key in
    /// avoids normalizing the same path twice per assessment.
    pub fn reason_with_key(&self, key: &str, candidate: &Path, role: &PathRole) -> Option<String> {
        if matches!(role, PathRole::Shortcut { .. }) {
            return self.shortcut_reason(candidate);
        }
        if role.is_advanced_location() && !self.role_root_allows(role, key) {
            return Some("advanced candidate is outside its allowed root".into());
        }

        if key.starts_with(r"\\?\") || key.starts_with(r"\\.\") {
            return Some(
                "candidate is a device-namespace path without a normal-path equivalent".into(),
            );
        }
        if is_drive_root(key) {
            return Some("candidate is a drive, volume, or share root".into());
        }

        for (root, root_key) in &self.critical {
            if key == root_key.as_str() || (!key.is_empty() && is_path_child(root_key, key)) {
                return Some(format!(
                    "candidate is a protected Windows or user root: {}",
                    root.display()
                ));
            }
        }

        if let Some((parent, child)) = key.rsplit_once('\\') {
            if self.app_data_roots.iter().any(|root| root == parent) && shared_data_name(child) {
                return Some(
                    "Shared AppData folder used by Windows or multiple applications.".into(),
                );
            }
            if self.program_roots.iter().any(|root| root == parent)
                && PROTECTED_PROGRAM_CHILDREN.contains(&child)
            {
                return Some("candidate is a protected Program Files system folder".into());
            }
        }
        let common_files_app = matches!(role, PathRole::CommonFilesApp);
        for protected in &self.program_children {
            if common_files_app && self.common_files.contains(protected) {
                continue;
            }
            if path_is_within(key, protected) {
                return Some("candidate is inside a protected Program Files system folder".into());
            }
        }

        if let Some(windows) = &self.windows {
            if path_is_within(key, windows) {
                return Some("candidate is inside the Windows directory".into());
            }
        }
        for shared in &self.common_files {
            if !path_is_within(key, shared) {
                continue;
            }
            if !common_files_app {
                return Some("candidate is inside shared Common Files".into());
            }
            let branch = key[shared.len()..]
                .trim_start_matches('\\')
                .split('\\')
                .next()
                .unwrap_or_default();
            if matches!(
                branch,
                "" | "system" | "services" | "speechengines" | "microsoft shared"
            ) || PROTECTED_PROGRAM_CHILDREN.contains(&branch)
            {
                return Some("candidate is inside a protected Common Files branch".into());
            }
        }
        let user_data_exception = matches!(role, PathRole::DesktopFolder | PathRole::UserGamesData);
        if !user_data_exception {
            for (label, root) in &self.user_data {
                if path_is_within(key, root) {
                    return Some(format!("candidate is inside protected user data: {label}"));
                }
            }
        }
        if let Some(segment) = shared_runtime_segment(key) {
            return Some(format!(
                "candidate is a shared runtime directory: {segment}"
            ));
        }
        None
    }

    fn shortcut_reason(&self, candidate: &Path) -> Option<String> {
        let is_lnk = candidate
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"));
        if !is_lnk {
            return Some("shortcut candidate is not a .lnk file".into());
        }
        let key = normalize_path_key(candidate);
        let parent = candidate.parent().map(normalize_path_key);
        for root in &self.shortcut_roots {
            if parent.as_deref() == Some(root.as_str()) {
                return None;
            }
            if is_path_child(&key, root) {
                return None;
            }
        }
        Some("shortcut is outside the known Start Menu and Desktop roots".into())
    }
}

fn shared_runtime_segment(key: &str) -> Option<String> {
    let is_shared = key
        .split('\\')
        .any(|segment| SHARED_RUNTIME_SEGMENTS.contains(&segment));
    if is_shared {
        return key
            .split('\\')
            .find(|segment| SHARED_RUNTIME_SEGMENTS.contains(segment))
            .map(str::to_string);
    }
    None
}

fn is_drive_root(key: &str) -> bool {
    let bytes = key.as_bytes();
    (bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || (bytes.len() == 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\')
        || key == "\\"
        || is_share_root(key)
}

/// Whether `key` is a UNC root: `\\server` or `\\server\share`.
fn is_share_root(key: &str) -> bool {
    let Some(rest) = key.strip_prefix(r"\\") else {
        return false;
    };
    let mut parts = rest.split('\\').filter(|part| !part.is_empty());
    let _server = parts.next();
    let _share = parts.next();
    parts.next().is_none()
}

/// Lexical deny checks that do not depend on the host's system paths.
///
/// Every destructive path is checked with this before the safety engine
/// canonicalizes or probes it, so device aliases, ADS, short names, traversal,
/// and well-known Windows roots are refused even without a populated
/// [`crate::paths::SystemPaths`].
pub(crate) fn lexical_path_reason(path: &Path) -> Option<String> {
    lexical_path_reason_inner(path, false)
}

/// Role-aware lexical check. Known shortcut roots and the narrow advanced
/// provenance roles skip only the generic protected-root block; device,
/// traversal, reserved-name and component checks still run.
pub(crate) fn lexical_path_reason_for_role(path: &Path, role: &PathRole) -> Option<String> {
    let allow_protected_roots =
        matches!(role, PathRole::Shortcut { .. }) || role.is_advanced_location();
    lexical_path_reason_inner(path, allow_protected_roots)
}

/// Lexical syntax checks (drive root, device namespace, UNC, traversal, ADS,
/// reserved device names) without directory-root blocks. Shared between
/// shortcut validation and full directory lexical validation.
pub(crate) fn lexical_path_syntax_reason(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .all(|character| matches!(character, '"' | '\'' | '`'))
    {
        return Some("candidate path is empty or only quoting".into());
    }
    if raw.chars().any(char::is_control) || raw.contains('"') {
        return Some("candidate path contains control characters or quotes".into());
    }
    let normalized_separators = raw.replace('/', "\\");
    if normalized_separators.starts_with(r"\\?\")
        || normalized_separators.starts_with(r"\\.\")
        || normalized_separators.starts_with(r"\??\")
    {
        return Some("candidate path is a device-namespace path".into());
    }
    if normalized_separators.starts_with(r"\\") {
        return Some("UNC paths are not local drive paths".into());
    }
    if normalized_separators.starts_with('\\') {
        return Some("candidate path is root-relative".into());
    }
    let bytes = normalized_separators.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return Some("candidate path is not an absolute local drive path".into());
    }
    for component in normalized_separators[2..].split('\\') {
        if component.is_empty() {
            continue;
        }
        if let Some(reason) = unsafe_path_component_reason(component) {
            return Some(reason.into());
        }
    }
    let key = crate::util::normalize_path_key(Path::new(&normalized_separators));
    if key
        .split('\\')
        .filter(|segment| !segment.is_empty())
        .nth(1)
        .is_none()
    {
        return Some("candidate is a drive root".into());
    }
    None
}

/// Lexical deny checks that do not depend on the host's system paths.
///
/// Every destructive path is checked with this before the safety engine
/// canonicalizes or probes it, so device aliases, ADS, short names, traversal,
/// and well-known Windows roots are refused even without a populated
/// [`crate::paths::SystemPaths`].
fn lexical_path_reason_inner(path: &Path, allow_protected_roots: bool) -> Option<String> {
    if let Some(reason) = lexical_path_syntax_reason(path) {
        return Some(reason);
    }
    let normalized_separators = path.to_string_lossy().replace('/', "\\");
    let key = crate::util::normalize_path_key(Path::new(&normalized_separators));
    let mapped_segments: Vec<&str> = key
        .split('\\')
        .filter(|segment| !segment.is_empty())
        .skip(1)
        .map(|segment| match segment {
            "progra~1" => "program files",
            "progra~2" => "program files (x86)",
            "progra~3" => "programdata",
            "docume~1" => "documents",
            "appdat~1" => "appdata",
            "system~1" => "system volume information",
            _ => segment,
        })
        .collect();
    let segments = mapped_segments;
    if allow_protected_roots {
        return None;
    }
    let Some(first) = segments.first().copied() else {
        return Some("candidate is a drive root".into());
    };
    if matches!(
        first,
        "windows"
            | "boot"
            | "recovery"
            | "$recycle.bin"
            | "system volume information"
            | "efi"
            | "bootmgr"
            | "bootnxt"
            | "bootsqm.dat"
            | "ntldr"
            | "boot.ini"
            | "documents"
            | "desktop"
            | "downloads"
            | "pictures"
            | "videos"
            | "music"
    ) {
        return Some(format!("candidate is inside the protected root {first}"));
    }
    match first {
        "program files" | "program files (x86)" => match segments.get(1).copied() {
            None => return Some("candidate is a Program Files root".into()),
            Some("common files") => return Some("candidate is in shared Common Files".into()),
            Some("windowsapps") => return Some("candidate is inside WindowsApps".into()),
            Some("microsoft") => {
                return Some("candidate is inside protected Microsoft folder".into())
            }
            Some(
                "epic games" | "steam" | "gog galaxy" | "ubisoft" | "electronic arts" | "google"
                | "mozilla" | "adobe" | "nvidia" | "apple",
            ) if segments.len() == 2 => {
                return Some("candidate is a shared Program Files vendor root".into());
            }
            _ => {}
        },
        "programdata" => {
            if segments.len() == 1 {
                return Some("candidate is the ProgramData root".into());
            }
            if segments.get(1).is_some_and(|child| {
                matches!(
                    *child,
                    "microsoft"
                        | "package cache"
                        | "chocolatey"
                        | "scoop"
                        | "winget"
                        | "usoshared"
                        | "usoprivate"
                )
            }) {
                return Some("candidate is a shared ProgramData child".into());
            }
            if segments.len() == 2
                && segments.get(1).is_some_and(|child| {
                    matches!(
                        *child,
                        "epic" | "apple" | "google" | "mozilla" | "nvidia" | "adobe" | "steam"
                    )
                })
            {
                return Some("candidate is a shared ProgramData child".into());
            }
        }
        "users" => {
            if segments.len() <= 2 {
                return Some("candidate is the Users or a user profile root".into());
            }
            if segments[1] == "public"
                && matches!(
                    segments[2],
                    "documents" | "desktop" | "downloads" | "pictures" | "videos" | "music"
                )
            {
                return Some("candidate is inside protected public user data".into());
            }
            if segments.len() == 3
                && matches!(segments[2], "ntuser.dat" | "ntuser.ini" | "ntuser.pol")
            {
                return Some("candidate is a protected user profile file".into());
            }
            let user_subfolder = segments[2];
            if matches!(
                user_subfolder,
                "documents" | "desktop" | "downloads" | "pictures" | "videos" | "music"
            ) {
                return Some(format!(
                    "candidate is inside protected user data: {user_subfolder}"
                ));
            }
            if user_subfolder == "appdata"
                && (segments.len() == 3
                    || (segments.len() == 4
                        && matches!(segments[3], "local" | "locallow" | "roaming")))
            {
                return Some("candidate is an AppData root".into());
            }
            if user_subfolder == "appdata"
                && segments.len() >= 5
                && matches!(segments[3], "local" | "locallow" | "roaming")
            {
                match (segments[4], segments.len()) {
                    ("microsoft" | "packages" | "windows", _) => {
                        return Some("candidate is a shared AppData child".into());
                    }
                    ("google" | "mozilla" | "adobe" | "nvidia" | "steam", 5) => {
                        return Some("candidate is a shared AppData child".into());
                    }
                    ("programs", 5) => {
                        return Some("candidate is the shared Programs root".into());
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    if segments.len() >= 2
        && segments[segments.len() - 2] == "steamapps"
        && segments[segments.len() - 1] == "common"
    {
        return Some("candidate is the shared steamapps\\common root".into());
    }
    if segments
        .last()
        .is_some_and(|leaf| matches!(*leaf, "steam" | "steamlibrary" | "steamapps"))
    {
        return Some("candidate is a shared Steam launcher or library root".into());
    }
    None
}

fn unsafe_path_component_reason(component: &str) -> Option<&'static str> {
    if component == "." || component == ".." {
        return Some("candidate path contains a traversal component");
    }
    if component.contains(':') {
        return Some("candidate path contains an alternate data stream");
    }
    if component.ends_with(['.', ' ']) {
        return Some("candidate path has a trailing dot or space");
    }
    if component
        .chars()
        .any(|character| matches!(character, '<' | '>' | '|' | '?' | '*'))
    {
        return Some("candidate path contains a wildcard or invalid character");
    }
    if is_reserved_device_name(component) {
        return Some("candidate path names a reserved DOS device");
    }
    None
}

fn is_reserved_device_name(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches([' ', '.']);
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CLOCK$"
            | "CONIN$"
            | "CONOUT$"
            | "COM¹"
            | "COM²"
            | "COM³"
            | "LPT¹"
            | "LPT²"
            | "LPT³"
    ) {
        return true;
    }
    let bytes = upper.as_bytes();
    bytes.len() == 4 && matches!(&bytes[..3], b"COM" | b"LPT") && matches!(bytes[3], b'1'..=b'9')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppEntry, AppSource};
    use crate::safety::SafetyEngine;
    use crate::test_support::InMemoryFileSystem;

    #[test]
    fn r12_short_appdata_and_common_files_branches() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = SystemPaths::for_test(dir.path());
        let real = dir.path().join("Application Data");
        let alias = dir.path().join("APPLIC~1");
        paths.appdata = Some(alias.clone());
        let fs = InMemoryFileSystem::new()
            .with_canonical_alias(&alias, &real)
            .with_file(real.join(r"Microsoft\file"), b"fixture");
        let protection = PathProtection::new(&fs, &paths);
        let blocked = |p: PathBuf, role: PathRole| {
            protection
                .reason_with_key(&normalize_path_key(&p), &p, &role)
                .is_some()
        };
        assert!(blocked(real.join("Microsoft"), PathRole::AppDataDirectory));
        for root in [&paths.common_program_files, &paths.common_program_files_x86]
            .into_iter()
            .flatten()
        {
            for name in ["Microsoft Shared", "System", "Services", "SpeechEngines"] {
                assert!(blocked(
                    root.join(name).join("Demo"),
                    PathRole::CommonFilesApp
                ));
            }
            assert!(!blocked(root.join("Demo Editor"), PathRole::CommonFilesApp));
        }
    }

    #[test]
    fn blocks_system_roots_and_allows_app_subfolder() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let fs = InMemoryFileSystem::new();
        let remaining = [];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        let app = AppEntry::new("a", "Demo", AppSource::Registry);

        let root = paths.program_files.clone().unwrap();
        assert!(
            safety
                .assess_path(&app, &root, &PathRole::Other)
                .hard_blocked
        );
        assert!(
            safety
                .assess_path(&app, Path::new(r"C:\"), &PathRole::Other)
                .hard_blocked
        );
        let app_path = root.join("Demo");
        assert!(
            !safety
                .assess_path(&app, &app_path, &PathRole::InstallDirectory)
                .hard_blocked
        );
    }

    #[test]
    fn protects_redirected_documents_and_desktop() {
        let temp = tempfile::TempDir::new().unwrap();
        let mut paths = SystemPaths::for_test(temp.path());
        paths.desktop_user = Some(temp.path().join(r"OneDrive\Desktop"));
        paths.documents = Some(temp.path().join(r"OneDrive\Documents"));
        let fs = InMemoryFileSystem::new();
        let remaining = [];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        let app = AppEntry::new("a", "Demo", AppSource::Registry);

        for path in [
            paths.documents.as_ref().unwrap().join("AppData"),
            paths.desktop_user.as_ref().unwrap().join("AppData"),
        ] {
            assert!(
                safety
                    .assess_path(&app, &path, &PathRole::AppDataDirectory)
                    .hard_blocked,
                "{} should be blocked",
                path.display()
            );
        }

        let shortcut = paths.desktop_user.as_ref().unwrap().join("Demo.lnk");
        assert!(
            !safety
                .assess_path(
                    &app,
                    &shortcut,
                    &PathRole::Shortcut {
                        target: Some(paths.program_files.as_ref().unwrap().join("Demo")),
                    },
                )
                .hard_blocked
        );
    }

    #[test]
    fn protects_shared_runtimes_up_through_the_leaf() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let fs = InMemoryFileSystem::new();
        let remaining = [];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        let app = AppEntry::new("a", "Demo", AppSource::Registry);
        let program_files = paths.program_files.clone().unwrap();

        for relative in [
            r"dotnet\shared",
            r"Microsoft.NET\Framework64",
            r"Visual C++ Redistributable\14.0",
            r"Microsoft\EdgeWebView\Application",
            r"Shared\WebView2",
        ] {
            let path = program_files.join(relative);
            assert!(
                safety
                    .assess_path(&app, &path, &PathRole::Other)
                    .hard_blocked,
                "{} should be blocked",
                path.display()
            );
        }
    }

    #[test]
    fn blocks_descendants_of_protected_program_files_children() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let fs = InMemoryFileSystem::new();
        let remaining = [];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        let app = AppEntry::new("a", "Demo", AppSource::Registry);
        let program_files = paths.program_files.clone().unwrap();

        for relative in [
            r"WindowsApps\Microsoft.WindowsCalculator_11.0_x64__8wekyb3d8bbwe",
            r"Microsoft\Edge\Application",
            r"Windows Defender\Platform",
            r"Windows NT\Accessories",
        ] {
            let path = program_files.join(relative);
            assert!(
                safety
                    .assess_path(&app, &path, &PathRole::InstallDirectory)
                    .hard_blocked,
                "{} should be blocked",
                path.display()
            );
        }

        assert!(
            !safety
                .assess_path(
                    &app,
                    &program_files.join("Demo"),
                    &PathRole::InstallDirectory
                )
                .hard_blocked
        );
    }

    #[cfg(windows)]
    #[test]
    fn blocks_share_roots_and_device_namespace_paths() {
        let paths = SystemPaths::for_test(Path::new(r"C:\Fixture"));
        let fs = InMemoryFileSystem::new();
        let remaining = [];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        let app = AppEntry::new("a", "Demo", AppSource::Registry);

        // A network share root is as destructive to remove as a drive root.
        for path in [
            Path::new(r"\\server\share"),
            Path::new(r"\\server\share\"),
            Path::new(r"\\server"),
        ] {
            assert!(
                safety
                    .assess_path(&app, path, &PathRole::Other)
                    .hard_blocked,
                "{} should be blocked",
                path.display()
            );
        }

        // Exercise Windows syntax independently of the host temp directory.
        let system32 = Path::new(r"C:\Windows\System32");
        let verbatim = PathBuf::from(format!(r"\\?\{}", system32.display()));
        let device = PathBuf::from(format!(r"\\.\{}", system32.display()));
        for path in [
            verbatim,
            device,
            PathBuf::from(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\"),
        ] {
            assert!(
                safety
                    .assess_path(&app, &path, &PathRole::Other)
                    .hard_blocked,
                "{} should be blocked",
                path.display()
            );
        }

        // A share can also resolve back to this machine under another name.
        assert!(
            safety
                .assess_path(
                    &app,
                    Path::new(r"\\server\share\Demo"),
                    &PathRole::InstallDirectory
                )
                .hard_blocked
        );
    }

    #[test]
    fn rejects_reparse_trees() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let install = paths.program_files.as_ref().unwrap().join("Demo");
        let fs = InMemoryFileSystem::new()
            .with_file(install.join("app.exe"), b"exe")
            .with_reparse_point(install.join("link"));
        let mut app = AppEntry::new("a", "Demo", AppSource::Registry);
        app.install_location = Some(install.clone());
        let remaining = [];
        let safety = SafetyEngine::new(&fs, &paths, &remaining);
        let report = safety.assess_path(&app, &install, &PathRole::InstallDirectory);
        assert!(report.hard_blocked);
    }

    #[cfg(windows)]
    #[test]
    fn real_windows_shortcuts_are_allowed_while_vendor_roots_stay_depth_scoped() {
        let mut paths = SystemPaths::for_test(Path::new(r"C:\Fixture"));
        paths.desktop_user = Some(PathBuf::from(r"C:\Users\alice\Desktop"));
        paths.desktop_public = Some(PathBuf::from(r"C:\Users\Public\Desktop"));
        paths.start_menu_user = Some(PathBuf::from(
            r"C:\Users\alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
        ));
        paths.start_menu_common = Some(PathBuf::from(
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
        ));
        let fs = InMemoryFileSystem::new();
        let safety = SafetyEngine::new(&fs, &paths, &[]);
        let app = AppEntry::new("a", "Demo", AppSource::Registry);

        for shortcut in [
            r"C:\Users\alice\Desktop\Demo.lnk",
            r"C:\Users\Public\Desktop\Demo.lnk",
            r"C:\Users\alice\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Demo.lnk",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Demo.lnk",
        ] {
            assert!(
                !safety
                    .assess_path(
                        &app,
                        Path::new(shortcut),
                        &PathRole::Shortcut {
                            target: Some(PathBuf::from(r"C:\Program Files\Demo\demo.exe")),
                        },
                    )
                    .hard_blocked,
                "{shortcut} should be allowed as a Shortcut"
            );
            assert!(
                safety
                    .assess_path(&app, Path::new(shortcut), &PathRole::Other)
                    .hard_blocked,
                "{shortcut} must stay blocked for non-Shortcut roles"
            );
        }

        // Vendor root itself stays blocked, while a child app folder is allowed.
        assert!(
            safety
                .assess_path(
                    &app,
                    Path::new(r"C:\Program Files\Google"),
                    &PathRole::InstallDirectory
                )
                .hard_blocked
        );
        assert!(
            !safety
                .assess_path(
                    &app,
                    Path::new(r"C:\Program Files\Google\Chrome"),
                    &PathRole::InstallDirectory,
                )
                .hard_blocked
        );
        assert!(
            safety
                .assess_path(
                    &app,
                    Path::new(r"C:\Users\Public\Documents"),
                    &PathRole::Other
                )
                .hard_blocked
        );
    }
}
