use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;

use crate::error::ProviderError;
use crate::model::{
    AppEntry, AppSource, InstallerType, LocalUninstallerCandidate, PortableFolderConfig,
};
use crate::paths::SystemPaths;
use crate::ports::{FileSystem, RegistryHive, RegistryKey, RegistryReader, RegistryView};
use crate::runner::CancellationToken;
use crate::util::{
    exe_path_from_command, expand_env_vars_with, is_non_disk_path, normalize_name_key,
    normalize_path_key, path_is_within, stable_id, strip_win32_namespace_borrowed,
};

const GENERIC_DIRECTORIES: &[&str] = &[
    "chocolatey",
    "common files",
    "dotnet",
    "hyper-v",
    "installshield installation information",
    "internet explorer",
    "microsoft",
    "microsoft gameinput",
    "microsoft shared",
    "microsoft.net",
    "modifiablewindowsapps",
    "msbuild",
    "reference assemblies",
    "scoop",
    "steam",
    "steamlibrary",
    "temp",
    "uninstall information",
    "update",
    "winget",
    "windows mail",
    "windows media player",
    "windows nt",
    "windows photo viewer",
    "windows powershell",
    "windowsapps",
    "wsl",
    "xboxservice",
];

/// Deterministic cap on directory entries inspected per custom portable root.
const MAX_CUSTOM_ROOT_ENTRIES: usize = 2000;
const PORTABLE_SCAN_CANCELLED: &str = "portable folder scan cancelled";

const SKIPPED_WALK_DIRECTORIES: &[&str] = &[
    "$recycle.bin",
    "$winreagent",
    "$windows.~bt",
    "$windows.~ws",
    "config.msi",
    "msocache",
    "node_modules",
    "perflogs",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "system volume information",
    "system32",
    "syswow64",
    "users",
    "windows",
    "windows.old",
    "winnt",
];

const SHARED_CONTAINER_DIRECTORIES: &[&str] = &[
    "app",
    "applications",
    "apps",
    "games",
    "portable",
    "portableapps",
    "program",
    "programs",
    "software",
    "tools",
    "utilities",
];

pub(crate) fn service_folders(
    fs: &dyn FileSystem,
    registry: Option<&dyn RegistryReader>,
    roots: &[String],
) -> Result<HashSet<String>, crate::ports::RegistryError> {
    service_folders_with(fs, registry, roots, |variable| std::env::var_os(variable))
}

pub(crate) fn service_folders_with(
    fs: &dyn FileSystem,
    registry: Option<&dyn RegistryReader>,
    roots: &[String],
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<HashSet<String>, crate::ports::RegistryError> {
    service_folders_scoped(fs, registry, roots, &HashSet::new(), lookup)
}

fn service_folders_scoped(
    fs: &dyn FileSystem,
    registry: Option<&dyn RegistryReader>,
    roots: &[String],
    recursive_roots: &HashSet<String>,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<HashSet<String>, crate::ports::RegistryError> {
    let Some(registry) = registry else {
        return Ok(HashSet::new());
    };
    let services = RegistryKey::new(
        RegistryHive::Hklm,
        RegistryView::Native64,
        r"SYSTEM\CurrentControlSet\Services",
    );
    let mut claimed = HashSet::new();
    let names = registry.subkeys(&services)?;
    let images: Vec<_> = names
        .par_iter()
        .map(|name| registry.try_string_value(&services.child(name), "ImagePath"))
        .collect();
    for image in images {
        let Some(command) = image? else {
            continue;
        };
        for executable in service_image_candidates(&command, &lookup) {
            if !fs.may_exist(&executable) || fs.is_dir(&executable) {
                continue;
            }
            let executable_key = normalize_path_key(&executable);
            let Some(directory) = Path::new(&executable_key).parent() else {
                continue;
            };
            let directory = directory.to_string_lossy();
            for root in roots {
                let root = root.trim_end_matches('\\');
                if root.is_empty() {
                    continue;
                }
                let Some(tail) = directory
                    .strip_prefix(root)
                    .and_then(|tail| tail.strip_prefix('\\'))
                else {
                    continue;
                };
                if recursive_roots.contains(root) {
                    // A recursive custom root is a container: claim each service
                    // ancestor below it, but never the shared container itself.
                    let mut prefix = root.to_string();
                    for part in tail.split('\\').filter(|part| !part.is_empty()) {
                        prefix.push('\\');
                        prefix.push_str(part);
                        if !is_container_directory(part) {
                            claimed.insert(prefix.clone());
                        }
                    }
                } else if let Some(child) = tail.split('\\').next().filter(|part| !part.is_empty())
                {
                    claimed.insert(format!("{root}\\{child}"));
                }
                break;
            }
        }
    }
    Ok(claimed)
}

/// Extract candidate executable or driver paths from a service `ImagePath`.
///
/// Service commands may be quoted or unquoted, carry arguments, use `\??\`
/// or Win32 namespace prefixes, contain forward slashes, and reference
/// `%VAR%` values even when stored as `REG_SZ`. Unquoted commands produce
/// every `.exe`/`.sys` boundary (switch-preferred first) so callers can pick
/// the one that exists instead of misparsing directory segments or positional
/// arguments.
fn service_image_candidates(
    command: &str,
    lookup: &impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let trimmed_command = command.trim();
    let expanded = if trimmed_command.contains('%') {
        std::borrow::Cow::Owned(expand_env_vars_with(trimmed_command, lookup))
    } else {
        std::borrow::Cow::Borrowed(trimmed_command)
    };
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut raws = Vec::new();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        let raw = rest[..end].trim();
        if !raw.is_empty() {
            raws.push(raw);
        }
    } else {
        let mut preferred = Vec::new();
        let mut fallback = Vec::new();
        let bytes = trimmed.as_bytes();
        for index in 0..bytes.len() {
            let suffix_len = if bytes[index] == b'.' && index + 4 <= bytes.len() {
                let suffix = &bytes[index + 1..index + 4];
                if suffix.eq_ignore_ascii_case(b"exe") || suffix.eq_ignore_ascii_case(b"sys") {
                    4
                } else {
                    continue;
                }
            } else {
                continue;
            };
            let end = index + suffix_len;
            let boundary = trimmed[end..]
                .chars()
                .next()
                .is_none_or(|character| character.is_whitespace() || character == '"');
            if !boundary {
                continue;
            }
            let rest = trimmed[end..].trim_start();
            if rest.is_empty() || rest.starts_with('-') || rest.starts_with('/') {
                preferred.push(end);
            } else {
                fallback.push(end);
            }
        }
        for end in preferred.into_iter().chain(fallback) {
            let raw = trimmed[..end].trim();
            if !raw.is_empty() && !raws.contains(&raw) {
                raws.push(raw);
            }
        }
    }
    raws.into_iter()
        .filter_map(|raw| {
            let raw = raw.trim_end_matches('\0').trim();
            if raw.is_empty() {
                return None;
            }
            let path = if raw.contains('/') {
                std::borrow::Cow::Owned(raw.replace('/', "\\"))
            } else {
                std::borrow::Cow::Borrowed(raw)
            };
            let path = strip_win32_namespace_borrowed(&path);
            let path = path.trim();
            (!path.is_empty()).then(|| PathBuf::from(path))
        })
        .collect()
}

/// Finds install directories that no provider claimed as installed software.
pub struct OrphanScanner {
    fs: Arc<dyn FileSystem>,
    roots: Vec<PathBuf>,
    /// Extra user-configured portable roots (already validated).
    custom_folders: Vec<PortableFolderConfig>,
    services: Option<Arc<dyn RegistryReader>>,
    cancel: Option<CancellationToken>,
}

impl OrphanScanner {
    pub fn new(fs: Arc<dyn FileSystem>, paths: &SystemPaths) -> Self {
        let default_roots: Vec<PathBuf> = [
            paths.program_files.clone(),
            paths.program_files_x86.clone(),
            paths
                .local_appdata
                .as_ref()
                .map(|root| root.join("Programs")),
        ]
        .into_iter()
        .flatten()
        .collect();
        Self {
            fs,
            roots: default_roots,
            custom_folders: Vec::new(),
            services: None,
            cancel: None,
        }
    }

    pub fn with_roots(fs: Arc<dyn FileSystem>, roots: Vec<PathBuf>) -> Self {
        Self {
            fs,
            roots,
            custom_folders: Vec::new(),
            services: None,
            cancel: None,
        }
    }

    /// Build a scanner that also scans user-configured portable folders.
    ///
    /// Invalid entries (missing, not a directory, or reparse points) and
    /// folders already among the default roots are ignored. Custom roots are
    /// scanned with a bounded entry count so a huge folder cannot block
    /// discovery.
    pub fn new_with_custom_dirs(
        fs: Arc<dyn FileSystem>,
        paths: &SystemPaths,
        custom_dirs: Vec<PathBuf>,
    ) -> Self {
        let folders = custom_dirs
            .into_iter()
            .map(PortableFolderConfig::new)
            .collect();
        Self::new_with_custom_folders(fs, paths, folders)
    }

    /// Build a scanner for structured portable folder configuration.
    pub fn new_with_custom_folders(
        fs: Arc<dyn FileSystem>,
        paths: &SystemPaths,
        custom_folders: Vec<PortableFolderConfig>,
    ) -> Self {
        let mut scanner = Self::new(fs, paths);
        scanner.custom_folders = scanner.validated_custom_folders(&custom_folders);
        scanner
    }

    /// Builder form of [`Self::new_with_custom_dirs`] for callers that already
    /// have a scanner (e.g. built with [`Self::with_roots`]).
    pub fn with_custom_dirs(self, custom_dirs: Vec<PathBuf>) -> Self {
        let folders = custom_dirs
            .into_iter()
            .map(PortableFolderConfig::new)
            .collect();
        self.with_custom_folders(folders)
    }

    /// Builder form of [`Self::new_with_custom_folders`].
    pub fn with_custom_folders(mut self, custom_folders: Vec<PortableFolderConfig>) -> Self {
        self.custom_folders = self.validated_custom_folders(&custom_folders);
        self
    }

    /// Attach cooperative cancellation to the next `discover` call.
    pub fn with_cancel_token(mut self, token: CancellationToken) -> Self {
        self.cancel = Some(token);
        self
    }

    fn validated_custom_folders(
        &self,
        custom_folders: &[PortableFolderConfig],
    ) -> Vec<PortableFolderConfig> {
        let default_keys: std::collections::HashSet<String> = self
            .roots
            .iter()
            .map(|root| normalize_path_key(root))
            .collect();
        let mut seen = default_keys;
        let mut validated = Vec::new();
        for folder in custom_folders {
            let dir = &folder.path;
            let key = normalize_path_key(dir);
            if key.is_empty() || !seen.insert(key) {
                continue;
            }
            if is_unsafe_custom_root(dir) || !self.fs.is_dir(dir) || self.fs.is_reparse_point(dir) {
                tracing::warn!(path = %dir.display(), "ignoring invalid custom portable folder");
                continue;
            }
            validated.push(folder.clone().clamp_depth());
        }
        validated
    }

    pub fn with_services(mut self, registry: Arc<dyn RegistryReader>) -> Self {
        self.services = Some(registry);
        self
    }

    fn check_cancelled(&self) -> Result<(), ProviderError> {
        if self
            .cancel
            .as_ref()
            .is_some_and(CancellationToken::is_aborted)
        {
            Err(ProviderError::new("orphans", PORTABLE_SCAN_CANCELLED))
        } else {
            Ok(())
        }
    }

    /// Scan after the provider pass so claimed install locations can be excluded.
    pub fn discover(&self, known: &[AppEntry]) -> Result<Vec<AppEntry>, ProviderError> {
        self.check_cancelled()?;
        let recursive_roots: HashSet<String> = self
            .custom_folders
            .iter()
            .filter(|folder| folder.include_subfolders)
            .map(|folder| normalize_path_key(&folder.path))
            .collect();
        let mut normalized_roots: Vec<String> = self
            .roots
            .iter()
            .map(PathBuf::as_path)
            .chain(
                self.custom_folders
                    .iter()
                    .map(|folder| folder.path.as_path()),
            )
            .map(normalize_path_key)
            .filter(|root| !root.is_empty())
            .collect();
        normalized_roots.sort_unstable();
        normalized_roots.dedup();
        let mut claimed: Vec<String> = known
            .iter()
            .filter_map(|app| app.install_location.as_deref())
            .map(normalize_path_key)
            .collect();
        for app in known {
            self.claim_command_parent(
                &mut claimed,
                &normalized_roots,
                app.uninstall_string.as_deref(),
            );
            self.claim_command_parent(
                &mut claimed,
                &normalized_roots,
                app.quiet_uninstall_string.as_deref(),
            );
            self.claim_command_parent(&mut claimed, &normalized_roots, app.display_icon.as_deref());
        }

        claimed.extend(
            service_folders_scoped(
                self.fs.as_ref(),
                self.services.as_deref(),
                &normalized_roots,
                &recursive_roots,
                |variable| std::env::var_os(variable),
            )
            .map_err(|error| ProviderError::new("services", error))?,
        );
        let known_names = KnownNameIndex::new(known);
        let claimed_set: HashSet<String> = claimed.into_iter().collect();
        let mut claimed_sorted: Vec<String> = claimed_set.iter().cloned().collect();
        claimed_sorted.sort_unstable();

        self.check_cancelled()?;
        let mut candidates: Vec<(PathBuf, String, String)> = Vec::new();
        for root in &self.roots {
            self.check_cancelled()?;
            if self.fs.is_dir(root) {
                candidates.extend(self.read_candidate_entries(root, None));
            }
        }
        candidates.extend(self.scan_custom_folders(&claimed_set, &claimed_sorted, &known_names)?);

        let eligible = |(path, name, candidate): &(PathBuf, String, String)| {
            if !self.fs.is_dir(path) || self.fs.is_reparse_point(path) {
                return false;
            }
            if name.starts_with('.') || is_generic_directory(name) {
                return false;
            }
            if matches_known_name(name, &known_names) {
                return false;
            }
            !is_claimed_path(candidate, &claimed_set, &claimed_sorted)
        };
        candidates.retain(eligible);
        let mut roots: Vec<_> = candidates
            .into_par_iter()
            .flat_map_iter(|parent| {
                let Ok(entries) = self.fs.read_dir_meta(&parent.0) else {
                    return Vec::new();
                };
                let parent_has_exe = entries.iter().any(is_executable);
                let mut product_children = Vec::new();
                let mut any_child_has_exe = false;
                for entry in entries.iter().filter(|e| e.is_dir && !e.is_reparse_point) {
                    let Ok(files) = self.fs.read_dir_meta(&entry.path) else {
                        tracing::debug!(path = %entry.path.display(), "skipping unreadable subfolder during orphan scan");
                        continue;
                    };
                    if files.iter().any(is_executable) {
                        any_child_has_exe = true;
                        let Some(name) = entry.path.file_name().and_then(|n| n.to_str()) else {
                            continue;
                        };
                        if !is_app_helper_subfolder(name) {
                            product_children.push((
                                entry.path.clone(),
                                name.to_owned(),
                                normalize_path_key(&entry.path),
                            ));
                        }
                    }
                }
                // A folder with its own root executable or only helper subfolders
                // (e.g. bin/ and tools/) is a single portable app, not a vendor
                // container. Only split when 2+ distinct product subfolders exist.
                if !parent_has_exe && product_children.len() > 1 {
                    product_children.retain(eligible);
                    product_children
                } else if parent_has_exe || any_child_has_exe {
                    vec![parent]
                } else {
                    Vec::new()
                }
            })
            .collect();
        let mut seen = HashSet::new();
        roots.retain(|(_, _, key)| seen.insert(key.clone()));
        let orphans = roots
            .into_iter()
            .map(|(path, name, candidate)| {
                let mut app = AppEntry::new(
                    stable_id("orphan", &[&candidate]),
                    name,
                    AppSource::Orphaned,
                );
                app.install_location = Some(path);
                app.is_orphaned = true;
                app.installer_type = InstallerType::Unknown;
                detect_local_uninstaller(self.fs.as_ref(), &mut app);
                app
            })
            .collect();

        Ok(orphans)
    }

    fn contains_executable(&self, directory: &Path, depth: u8) -> bool {
        let mut budget = MAX_EXE_PROBE_ENTRIES;
        self.contains_executable_bounded(directory, depth, &mut budget)
    }

    fn contains_executable_bounded(&self, directory: &Path, depth: u8, budget: &mut usize) -> bool {
        if depth == 0
            || *budget == 0
            || self.check_cancelled().is_err()
            || self.fs.is_reparse_point(directory)
        {
            return false;
        }
        let Ok(entries) = self.fs.read_dir_meta(directory) else {
            return false;
        };
        let mut subdirs = Vec::new();
        for entry in entries {
            if *budget == 0 || self.check_cancelled().is_err() {
                return false;
            }
            *budget -= 1;
            if is_executable(&entry) {
                return true;
            }
            if entry.is_dir && !entry.is_reparse_point {
                subdirs.push(entry.path);
            }
        }
        subdirs
            .into_iter()
            .any(|subdir| self.contains_executable_bounded(&subdir, depth - 1, budget))
    }

    fn scan_custom_folders(
        &self,
        claimed_set: &HashSet<String>,
        claimed_sorted: &[String],
        known_names: &KnownNameIndex,
    ) -> Result<Vec<(PathBuf, String, String)>, ProviderError> {
        let mut candidates = Vec::new();
        let mut visited = HashSet::new();
        let mut emitted = HashSet::new();
        for config in &self.custom_folders {
            self.check_cancelled()?;
            let mut walk = PortableWalk {
                config,
                claimed_set,
                claimed_sorted,
                known_names,
                visited: &mut visited,
                emitted: &mut emitted,
                candidates: &mut candidates,
                inspected: 0,
            };
            if config.include_subfolders {
                self.walk_portable_directory(&mut walk, &config.path, 1)?;
            } else {
                self.read_portable_direct(&mut walk)?;
            }
        }
        Ok(candidates)
    }

    fn read_portable_direct(&self, walk: &mut PortableWalk<'_>) -> Result<(), ProviderError> {
        let root_key = normalize_path_key(&walk.config.path);
        if !walk.visited.insert(root_key) {
            return Ok(());
        }
        let entries = match self.fs.read_dir_meta(&walk.config.path) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(path = %walk.config.path.display(), error = %error, "failed to scan portable root");
                return Ok(());
            }
        };
        for entry in entries {
            self.check_cancelled()?;
            if !entry.is_dir || entry.is_reparse_point {
                continue;
            }
            if walk.inspected >= MAX_CUSTOM_ROOT_ENTRIES {
                tracing::warn!(
                    path = %walk.config.path.display(),
                    cap = MAX_CUSTOM_ROOT_ENTRIES,
                    "custom portable root entry cap reached; truncating scan"
                );
                break;
            }
            walk.inspected += 1;
            let Some(name) = file_name(&entry.path) else {
                continue;
            };
            if is_skipped_walk_directory(&name)
                || is_container_directory(&name)
                || is_excluded_directory(&name, &name, &walk.config.exclusions)
            {
                continue;
            }
            let key = normalize_path_key(&entry.path);
            if walk.emitted.insert(key.clone()) {
                walk.candidates.push((entry.path, name, key));
            }
        }
        Ok(())
    }

    fn walk_portable_directory(
        &self,
        walk: &mut PortableWalk<'_>,
        directory: &Path,
        depth: u8,
    ) -> Result<(), ProviderError> {
        if depth > walk.config.max_depth {
            return Ok(());
        }
        let key = normalize_path_key(directory);
        if !walk.visited.insert(key) {
            return Ok(());
        }
        let entries = match self.fs.read_dir_meta(directory) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(path = %directory.display(), error = %error, "failed to scan portable folder");
                return Ok(());
            }
        };
        for entry in entries {
            self.check_cancelled()?;
            if !entry.is_dir || entry.is_reparse_point {
                continue;
            }
            if walk.inspected >= MAX_CUSTOM_ROOT_ENTRIES {
                tracing::warn!(
                    path = %walk.config.path.display(),
                    cap = MAX_CUSTOM_ROOT_ENTRIES,
                    "custom portable root entry cap reached; truncating scan"
                );
                break;
            }
            walk.inspected += 1;
            let Some(name) = file_name(&entry.path) else {
                continue;
            };
            let relative = relative_directory_name(&walk.config.path, &entry.path);
            if is_skipped_walk_directory(&name)
                || is_excluded_directory(&name, &relative, &walk.config.exclusions)
            {
                continue;
            }
            if is_container_directory(&name) {
                if depth < walk.config.max_depth {
                    self.walk_portable_directory(walk, &entry.path, depth + 1)?;
                }
                continue;
            }
            let candidate_key = normalize_path_key(&entry.path);
            if is_claimed_path(&candidate_key, walk.claimed_set, walk.claimed_sorted)
                || matches_known_name(&name, walk.known_names)
            {
                continue;
            }
            if self.contains_executable(&entry.path, 2) {
                self.check_cancelled()?;
                if walk.emitted.insert(candidate_key.clone()) {
                    walk.candidates.push((entry.path, name, candidate_key));
                }
                continue;
            }
            self.check_cancelled()?;
            if depth < walk.config.max_depth {
                self.walk_portable_directory(walk, &entry.path, depth + 1)?;
            }
        }
        Ok(())
    }

    fn claim_command_parent(
        &self,
        claimed: &mut Vec<String>,
        normalized_roots: &[String],
        command: Option<&str>,
    ) {
        let Some(executable) = command.and_then(exe_path_from_command) else {
            return;
        };
        let Some(parent) = executable.parent() else {
            return;
        };
        let parent = normalize_path_key(parent);
        if parent.is_empty() {
            return;
        }
        let inside_root = normalized_roots
            .iter()
            .any(|root| parent != *root && path_is_within(&parent, root));
        if inside_root {
            claimed.push(parent);
        }
    }

    /// List immediate child directories of a root as candidate entries.
    ///
    /// `cap` bounds custom roots (default roots keep their historical unbounded
    /// behavior). Entries that are reparse points are skipped so a junction or
    /// symlink cannot escape the root or form a traversal loop.
    fn read_candidate_entries(
        &self,
        root: &Path,
        cap: Option<usize>,
    ) -> Vec<(PathBuf, String, String)> {
        let entries = match self.fs.read_dir_meta(root) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(path = %root.display(), error = %error, "failed to scan orphan root");
                return Vec::new();
            }
        };
        let mut candidates = Vec::new();
        let mut scanned = 0usize;
        for entry in entries {
            if !entry.is_dir || entry.is_reparse_point {
                continue;
            }
            if let Some(cap) = cap {
                if scanned >= cap {
                    tracing::warn!(
                        path = %root.display(),
                        cap,
                        "custom portable root entry cap reached; truncating scan"
                    );
                    break;
                }
                scanned += 1;
            }
            let key = normalize_path_key(&entry.path);
            let name = entry
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string);
            let Some(name) = name else {
                continue;
            };
            candidates.push((entry.path, name, key));
        }
        candidates
    }
}

const MAX_EXE_PROBE_ENTRIES: usize = 512;

fn is_app_helper_subfolder(name: &str) -> bool {
    is_generic_directory(name)
        || matches!(
            name.trim().to_ascii_lowercase().as_str(),
            "bin"
                | "tools"
                | "tool"
                | "utils"
                | "util"
                | "plugins"
                | "plugin"
                | "scripts"
                | "helpers"
                | "helper"
                | "resources"
                | "runtime"
                | "x64"
                | "x86"
                | "win64"
                | "win32"
                | "amd64"
                | "arm64"
                | "lib"
                | "libexec"
                | "support"
                | "redist"
                | "updater"
        )
}

fn is_executable(entry: &crate::ports::DirEntryMeta) -> bool {
    entry.is_file
        && !entry.is_reparse_point
        && entry
            .path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

struct PortableWalk<'a> {
    config: &'a PortableFolderConfig,
    claimed_set: &'a HashSet<String>,
    claimed_sorted: &'a [String],
    known_names: &'a KnownNameIndex,
    visited: &'a mut HashSet<String>,
    emitted: &'a mut HashSet<String>,
    candidates: &'a mut Vec<(PathBuf, String, String)>,
    inspected: usize,
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
}

fn relative_directory_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('/', "\\")
}

fn is_container_directory(name: &str) -> bool {
    SHARED_CONTAINER_DIRECTORIES.contains(&name.trim().to_lowercase().as_str())
}

fn is_skipped_walk_directory(name: &str) -> bool {
    if name.starts_with('.') || is_generic_directory(name) {
        return true;
    }
    SKIPPED_WALK_DIRECTORIES.contains(&name.trim().to_lowercase().as_str())
}

fn normalize_exclusion(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .trim_matches('\\')
        .to_lowercase()
}

fn is_excluded_directory(name: &str, relative: &str, exclusions: &[String]) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    let name = name.trim().to_lowercase();
    let relative = relative.replace('/', "\\").to_lowercase();
    exclusions.iter().any(|raw| {
        let exclusion = normalize_exclusion(raw);
        !exclusion.is_empty() && (exclusion == name || exclusion == relative)
    })
}

fn is_unsafe_custom_root(path: &Path) -> bool {
    if is_non_disk_path(path) {
        return true;
    }
    let key = normalize_path_key(path);
    let mut parts = key.split('\\').filter(|part| !part.is_empty());
    let Some(drive) = parts.next() else {
        return true;
    };
    if drive.len() != 2 || !drive.ends_with(':') || !drive.as_bytes()[0].is_ascii_alphabetic() {
        return true;
    }
    let rest: Vec<&str> = parts.collect();
    match rest.as_slice() {
        // Local drive roots are explicit scan containers; traversal filters
        // Windows and other protected system children before descending.
        [] => false,
        ["windows", ..]
        | ["winnt", ..]
        | ["program files", ..]
        | ["program files (x86)", ..]
        | ["programdata", ..]
        | ["common files", ..]
        | ["system32", ..]
        | ["syswow64", ..]
        | ["$recycle.bin", ..]
        | ["system volume information", ..] => true,
        ["users"] | ["users", _] => true,
        _ => false,
    }
}

fn local_uninstaller_files(
    fs: &dyn FileSystem,
    directory: &Path,
    found: &mut Vec<LocalUninstallerCandidate>,
) {
    if fs.is_reparse_point(directory) {
        return;
    }
    let entries = match fs.read_dir_meta(directory) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(path = %directory.display(), error = %error, "failed to inspect app folder for local uninstallers");
            return;
        }
    };
    let mut data_files: HashMap<String, String> = HashMap::new();
    for entry in &entries {
        if entry.is_file && !entry.is_reparse_point {
            if let Some(name) = file_name(&entry.path) {
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".dat") {
                    data_files.insert(lower, name);
                }
            }
        }
    }
    for entry in &entries {
        if !entry.is_file || entry.is_reparse_point {
            continue;
        }
        let Some(name) = file_name(&entry.path) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let Some(stem) = lower.strip_suffix(".exe") else {
            continue;
        };
        let inno_stem = stem
            .strip_prefix("unins")
            .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
        if inno_stem {
            let data_key = format!("{stem}.dat");
            if let Some(data_name) = data_files.get(&data_key) {
                found.push(LocalUninstallerCandidate {
                    path: entry.path.clone(),
                    match_reason: format!("Matched Inno Setup pair: {name} + {data_name}"),
                    high_confidence: true,
                });
            } else {
                found.push(LocalUninstallerCandidate {
                    path: entry.path.clone(),
                    match_reason: format!(
                        "Unpaired Inno Setup uninstaller: {name} (missing matching .dat); review before running"
                    ),
                    high_confidence: false,
                });
            }
        } else if matches!(stem, "uninstall" | "uninst" | "uninstaller") {
            found.push(LocalUninstallerCandidate {
                path: entry.path.clone(),
                match_reason: format!(
                    "Standard local uninstaller name: {name}; review before running"
                ),
                high_confidence: false,
            });
        }
    }
}

fn detect_local_uninstaller(fs: &dyn FileSystem, app: &mut AppEntry) {
    if app
        .uninstall_string
        .as_deref()
        .is_some_and(|command| !command.trim().is_empty())
        || app
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|command| !command.trim().is_empty())
    {
        return;
    }
    let Some(root) = app.install_location.as_deref() else {
        return;
    };
    let mut found = Vec::new();
    local_uninstaller_files(fs, root, &mut found);
    if let Ok(entries) = fs.read_dir_meta(root) {
        for entry in entries {
            if entry.is_dir && !entry.is_reparse_point {
                local_uninstaller_files(fs, &entry.path, &mut found);
            }
        }
    }
    found.sort_by(|left, right| {
        normalize_path_key(&left.path).cmp(&normalize_path_key(&right.path))
    });
    found.dedup_by(|left, right| normalize_path_key(&left.path) == normalize_path_key(&right.path));
    if found.is_empty() {
        return;
    }
    let selected = (found.len() == 1 && found[0].high_confidence).then(|| found[0].clone());
    if let Some(candidate) = &selected {
        app.uninstall_string = Some(format!("\"{}\"", candidate.path.display()));
        app.installer_type = InstallerType::InnoSetup;
    }
    app.local_uninstaller = selected;
    app.local_uninstaller_candidates = found;
}

fn is_generic_directory(name: &str) -> bool {
    let normalized = name.trim().to_lowercase();
    normalized.starts_with("windows defender") || GENERIC_DIRECTORIES.contains(&normalized.as_str())
}

fn compact_name(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn name_tokens(name: &str) -> Vec<String> {
    name.split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.len() >= 2)
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

fn is_generic_name_token(token: &str) -> bool {
    matches!(
        token,
        "microsoft" | "windows" | "common" | "visual" | "program" | "software" | "app" | "apps"
    )
}

/// Known-name match keys built once per scan. Exact and prefix checks use
/// sorted key lists and a first-token set, so each candidate costs
/// O(log n) instead of scanning every installed app.
#[derive(Default)]
struct KnownNameIndex {
    first_tokens: HashSet<String>,
    compact_sorted: Vec<String>,
    normalized_sorted: Vec<String>,
}

impl KnownNameIndex {
    fn new(known: &[AppEntry]) -> Self {
        let mut index = Self::default();
        for app in known {
            let compact = compact_name(&app.display_name);
            if compact.is_empty() {
                continue;
            }
            let normalized = normalize_name_key(&app.display_name);
            let mut tokens = name_tokens(&normalized);
            if tokens.len() >= 2 {
                index.first_tokens.insert(tokens.swap_remove(0));
            }
            index.compact_sorted.push(compact);
            index.normalized_sorted.push(normalized);
        }
        index.compact_sorted.sort_unstable();
        index.normalized_sorted.sort_unstable();
        index.compact_sorted.dedup();
        index.normalized_sorted.dedup();
        index
    }
}

fn prefix_exists(sorted: &[String], prefix: &str) -> bool {
    let position = sorted.partition_point(|known| known.as_str() < prefix);
    sorted
        .get(position)
        .is_some_and(|known| known.starts_with(prefix))
}

fn exact_exists(sorted: &[String], needle: &str) -> bool {
    sorted
        .binary_search_by(|known| known.as_str().cmp(needle))
        .is_ok()
}

fn matches_known_name(name: &str, known_names: &KnownNameIndex) -> bool {
    let candidate = compact_name(name);
    if candidate.is_empty() {
        return false;
    }
    let normalized = normalize_name_key(name);
    let candidate_tokens = name_tokens(name);
    let candidate_first = candidate_tokens.first().filter(|token| {
        candidate_tokens.len() >= 2 && token.len() >= 3 && !is_generic_name_token(token)
    });
    candidate_first.is_some_and(|token| known_names.first_tokens.contains(token))
        || (if candidate.len() >= 4 {
            prefix_exists(&known_names.compact_sorted, &candidate)
        } else {
            exact_exists(&known_names.compact_sorted, &candidate)
        })
        || exact_exists(&known_names.normalized_sorted, &normalized)
        || (normalized.len() >= 2 && {
            let mut prefix = String::with_capacity(normalized.len() + 1);
            prefix.push_str(&normalized);
            prefix.push(' ');
            prefix_exists(&known_names.normalized_sorted, &prefix)
        })
}

fn is_claimed_path(candidate: &str, claimed: &HashSet<String>, claimed_sorted: &[String]) -> bool {
    let mut current = candidate;
    loop {
        if claimed.contains(current) {
            return true;
        }
        let Some(separator) = current.rfind('\\') else {
            break;
        };
        if separator == 0 {
            break;
        }
        if separator == 2 && current.as_bytes().get(1) == Some(&b':') {
            if claimed.contains(&current[..3]) {
                return true;
            }
            break;
        }
        current = &current[..separator];
    }
    let descendant_prefix = format!("{candidate}\\");
    let position =
        claimed_sorted.partition_point(|path| path.as_str() < descendant_prefix.as_str());
    claimed_sorted
        .get(position)
        .is_some_and(|path| path.starts_with(&descendant_prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RealFileSystem;
    use crate::test_support::{string_value, InMemoryFileSystem, MockRegistry};
    use tempfile::TempDir;

    fn touch_exe(root: &Path, relative: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fake exe").unwrap();
    }

    fn scanner(root: &Path) -> OrphanScanner {
        OrphanScanner::with_roots(Arc::new(RealFileSystem), vec![root.join("Program Files")])
    }

    fn touch_file(root: &Path, relative: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fixture").unwrap();
    }

    fn folder(path: PathBuf, recursive: bool, max_depth: u8) -> PortableFolderConfig {
        let mut folder = PortableFolderConfig::new(path);
        folder.include_subfolders = recursive;
        folder.max_depth = max_depth;
        folder.clamp_depth()
    }

    fn folder_scanner(root: &Path, folders: Vec<PortableFolderConfig>) -> OrphanScanner {
        OrphanScanner::new_with_custom_folders(Arc::new(RealFileSystem), &paths(root), folders)
    }

    fn service_registry(entries: &[(&str, crate::ports::RegistryValue)]) -> MockRegistry {
        let mut registry = MockRegistry::new();
        for (name, value) in entries {
            let key = RegistryKey::new(
                RegistryHive::Hklm,
                RegistryView::Native64,
                format!(r"SYSTEM\CurrentControlSet\Services\{name}"),
            );
            registry = registry.with_key(key, vec![value.clone()]);
        }
        registry
    }

    fn program_files_key() -> String {
        normalize_path_key(Path::new(r"C:\Program Files"))
    }

    fn utf16_bytes(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for unit in text.encode_utf16().chain(std::iter::once(0)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn image_path_variants_under_program_files_are_protected() {
        let fs = InMemoryFileSystem::new()
            .with_file(r"C:\Program Files\Vendor Quoted Sys\drv.sys", b"x")
            .with_file(r"C:\Program Files\Vendor Quoted Sys\tool.exe", b"x")
            .with_file(r"C:\Program Files\Vendor Unquoted Sys\drv.sys", b"x")
            .with_file(r"C:\Program Files\Vendor Unquoted Sys\tool.exe", b"x")
            .with_file(r"C:\Program Files\Vendor Sys Args\drv.sys", b"x")
            .with_file(r"C:\Program Files\Vendor Sys Args\tool.exe", b"x")
            .with_file(r"C:\Program Files\Vendor App\bin\svc.exe", b"x")
            .with_file(r"C:\Program Files\Vendor App\svc.exe", b"x")
            .with_file(r"C:\Program Files\Vendor App\tool.exe", b"x")
            .with_file(r"C:\Program Files\Foo.exe Suite\service.exe", b"x")
            .with_file(r"C:\Program Files\Foo.exe Suite\tool.exe", b"x")
            .with_file(r"C:\Program Files\Vendor Args\svc.exe", b"x")
            .with_file(r"C:\Program Files\Vendor Args\helper.exe", b"x")
            .with_file(r"C:\Program Files\Vendor Neighbor\app.exe", b"x");
        let registry = service_registry(&[
            (
                "QuotedSys",
                string_value(
                    "ImagePath",
                    r#""\??\C:\Program Files\Vendor Quoted Sys\drv.sys""#,
                ),
            ),
            (
                "UnquotedSys",
                string_value(
                    "ImagePath",
                    r"\??\C:\Program Files\Vendor Unquoted Sys\drv.sys",
                ),
            ),
            (
                "UnquotedSysArgs",
                string_value(
                    "ImagePath",
                    r"C:\Program Files\Vendor Sys Args\drv.sys --flag",
                ),
            ),
            (
                "QuotedExeArgs",
                string_value(
                    "ImagePath",
                    r#""C:\Program Files\Vendor App\bin\svc.exe" --service"#,
                ),
            ),
            (
                "PrefixedExeArgs",
                string_value(
                    "ImagePath",
                    r#""\??\C:\Program Files\Vendor App\bin\svc.exe" --service"#,
                ),
            ),
            (
                "UnquotedExeArgs",
                string_value(
                    "ImagePath",
                    r"C:\Program Files\Vendor App\svc.exe -k netsvcs",
                ),
            ),
            (
                "DotExeDirectory",
                string_value(
                    "ImagePath",
                    r"C:\Program Files\Foo.exe Suite\service.exe -arg",
                ),
            ),
            (
                "PositionalExeArgument",
                string_value(
                    "ImagePath",
                    r"C:\Program Files\Vendor Args\svc.exe helper.exe",
                ),
            ),
            (
                "Missing",
                string_value("ImagePath", r"C:\Program Files\Missing Vendor\gone.sys"),
            ),
        ]);

        let claimed = service_folders_with(&fs, Some(&registry), &[program_files_key()], |_| None)
            .expect("read service folders");
        assert_eq!(
            claimed,
            HashSet::from([
                r"c:\program files\vendor quoted sys".to_string(),
                r"c:\program files\vendor unquoted sys".to_string(),
                r"c:\program files\vendor sys args".to_string(),
                r"c:\program files\vendor app".to_string(),
                r"c:\program files\foo.exe suite".to_string(),
                r"c:\program files\vendor args".to_string(),
            ])
        );

        let scanner =
            OrphanScanner::with_roots(Arc::new(fs), vec![PathBuf::from(r"C:\Program Files")])
                .with_services(Arc::new(registry));
        let orphans = scanner.discover(&[]).expect("discover orphans");
        let names: HashSet<&str> = orphans
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        assert_eq!(names, HashSet::from(["Vendor Neighbor"]));
    }

    #[test]
    fn unreadable_child_service_key_fails_closed() {
        use crate::ports::RegistryError;

        let fs =
            InMemoryFileSystem::new().with_file(r"C:\Program Files\Vendor Protected\svc.exe", b"x");
        let root = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SYSTEM\CurrentControlSet\Services",
        );
        let child = root.child("Broken");
        let registry = MockRegistry::new()
            .with_key(child.clone(), Vec::new())
            .with_failure(child, RegistryError::new(5, "access denied"));

        let result = service_folders_with(&fs, Some(&registry), &[program_files_key()], |_| None);
        assert!(result.is_err());
    }

    #[test]
    fn env_var_image_paths_are_protected_without_process_env() {
        use crate::ports::{RegistryValue, REG_EXPAND_SZ};

        let fs = InMemoryFileSystem::new()
            .with_file(r"C:\Program Files\Vendor Expand\svc.exe", b"x")
            .with_file(r"C:\Program Files\Vendor Plain\svc.exe", b"x");
        let lookup = |variable: &str| {
            (variable == "RBU_TEST_PROGRAM_FILES")
                .then(|| std::ffi::OsString::from(r"C:\Program Files"))
        };
        let expand_raw = utf16_bytes(r"%RBU_TEST_PROGRAM_FILES%\Vendor Expand\svc.exe");
        let expand_value =
            RegistryValue::from_raw_with("ImagePath", REG_EXPAND_SZ, &expand_raw, lookup);
        assert_eq!(
            expand_value.as_str(),
            Some(r"C:\Program Files\Vendor Expand\svc.exe")
        );
        assert_eq!(expand_value.raw_bytes, expand_raw);
        let registry = service_registry(&[
            ("ExpandSz", expand_value),
            (
                "PlainSz",
                string_value(
                    "ImagePath",
                    r#""%RBU_TEST_PROGRAM_FILES%\Vendor Plain\svc.exe" --arg"#,
                ),
            ),
        ]);

        let claimed = service_folders_with(&fs, Some(&registry), &[program_files_key()], lookup)
            .expect("read service folders");
        assert_eq!(
            claimed,
            HashSet::from([
                r"c:\program files\vendor expand".to_string(),
                r"c:\program files\vendor plain".to_string(),
            ])
        );
    }

    #[test]
    fn case_and_separator_variants_are_normalized_for_service_protection() {
        let fs = InMemoryFileSystem::new()
            .with_file(r"C:\Program Files\Vendor Slash\svc.exe", b"x")
            .with_canonical_alias(
                r"C:\PROGRAM FILES\Vendor Slash\SVC.EXE",
                r"C:\Program Files\Vendor Slash\svc.exe",
            );
        let registry = service_registry(&[
            (
                "Slash",
                string_value(
                    "ImagePath",
                    r"C:/PROGRAM FILES/Vendor Slash/SVC.EXE --service",
                ),
            ),
            (
                "QuotedSlash",
                string_value(
                    "ImagePath",
                    r#""C:/PROGRAM FILES/Vendor Slash/SVC.EXE" --service"#,
                ),
            ),
        ]);

        let claimed = service_folders_with(&fs, Some(&registry), &[program_files_key()], |_| None)
            .expect("read service folders");
        assert_eq!(
            claimed,
            HashSet::from([r"c:\program files\vendor slash".to_string()])
        );
    }

    #[test]
    fn service_folder_protection_respects_component_boundaries() {
        let fs = InMemoryFileSystem::new()
            .with_file(r"C:\Program Files\Example Privileged\app.exe", b"x")
            .with_file(r"C:\Program Files\Example Privileged Old\app.exe", b"x")
            .with_file(r"C:\Program Files (x86)\Example Privileged\app.exe", b"x")
            .with_file(
                r"C:\Program Files (x86)\Example Privileged\bin\svc.exe",
                b"x",
            );
        let registry = service_registry(&[(
            "ExamplePrivileged",
            string_value(
                "ImagePath",
                r"C:\Program Files (x86)\Example Privileged\bin\svc.exe",
            ),
        )]);
        let roots = vec![
            normalize_path_key(Path::new(r"C:\Program Files")),
            normalize_path_key(Path::new(r"C:\Program Files (x86)")),
        ];
        let claimed = service_folders_with(&fs, Some(&registry), &roots, |_| None)
            .expect("read service folders");
        assert_eq!(
            claimed,
            HashSet::from([r"c:\program files (x86)\example privileged".to_string()])
        );

        let scanner = OrphanScanner::with_roots(
            Arc::new(fs),
            vec![
                PathBuf::from(r"C:\Program Files"),
                PathBuf::from(r"C:\Program Files (x86)"),
            ],
        )
        .with_services(Arc::new(registry));
        let orphans = scanner.discover(&[]).expect("discover orphans");
        let locations: HashSet<String> = orphans
            .iter()
            .filter_map(|app| app.install_location.as_ref())
            .map(|path| normalize_path_key(path))
            .collect();
        assert_eq!(
            locations,
            HashSet::from([
                r"c:\program files\example privileged".to_string(),
                r"c:\program files\example privileged old".to_string(),
            ])
        );
    }

    #[test]
    fn custom_root_service_folders_are_protected() {
        let fs = InMemoryFileSystem::new()
            .with_file(r"C:\Portable\Portable Service\svc.exe", b"x")
            .with_file(r"C:\Portable\Loose Exe\app.exe", b"x");
        let registry = service_registry(&[(
            "PortableService",
            string_value("ImagePath", r"C:\Portable\Portable Service\svc.exe"),
        )]);
        let scanner = OrphanScanner::new_with_custom_dirs(
            Arc::new(fs),
            &SystemPaths::default(),
            vec![PathBuf::from(r"C:\Portable")],
        )
        .with_services(Arc::new(registry));

        let orphans = scanner.discover(&[]).expect("discover orphans");
        let names: HashSet<&str> = orphans
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        assert_eq!(names, HashSet::from(["Loose Exe"]));
    }

    #[test]
    fn registered_service_folder_is_not_an_orphan_but_its_neighbor_is() {
        use crate::test_support::{string_value, MockRegistry};
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("Program Files");
        touch_exe(&root, r"Example Privileged\bin\helper.exe");
        touch_exe(&root, r"Example Privileged Old\app.exe");
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SYSTEM\CurrentControlSet\Services\Example",
        );
        let command = format!(
            r#""{}\Example Privileged\bin\helper.exe" --service"#,
            root.display()
        );
        let missing = format!(r"{}\Example Privileged Old\gone.exe", root.display());
        let mut stale = key.clone();
        stale.path.push_str("Old");
        let registry = MockRegistry::new()
            .with_key(key, vec![string_value("ImagePath", &command)])
            .with_key(stale, vec![string_value("ImagePath", &missing)]);
        let apps = scanner(temp.path())
            .with_services(Arc::new(registry))
            .discover(&[])
            .unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].display_name, "Example Privileged Old");
    }

    #[test]
    fn reports_unclaimed_directories_with_executables() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Orphan\orphan.exe");
        std::fs::create_dir_all(root.join(r"Program Files\NoExe\data")).unwrap();

        let orphans = scanner(root).discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "Orphan");
        assert!(orphans[0].is_orphaned);
        assert_eq!(orphans[0].source, AppSource::Orphaned);
    }

    #[test]
    fn skips_claimed_paths_and_their_children() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Claimed\claimed.exe");
        touch_exe(&root.join("Program Files"), r"Claimed\sub\helper.exe");

        let mut known = AppEntry::new("reg:1", "Claimed", AppSource::Registry);
        known.install_location = Some(root.join(r"Program Files\Claimed"));
        let orphans = scanner(root).discover(&[known]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_generic_directories() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Common Files\tool.exe");
        touch_exe(&root.join("Program Files"), r"Microsoft\thing.exe");
        touch_exe(
            &root.join("Program Files"),
            r"Windows Defender Advanced Threat Protection\MsMpEng.exe",
        );
        let orphans = scanner(root).discover(&[]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_windows_old_and_winreagent_directories() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("windows.old"), r"OldApp\oldapp.exe");
        touch_exe(&root.join("$WinREAgent"), r"RecoveryApp\recovery.exe");
        let orphans = scanner(root).discover(&[]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_parent_of_uninstall_executable() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let install = root.join("Program Files").join("ViaUninstall");
        touch_exe(&root.join("Program Files"), r"ViaUninstall\uninstall.exe");

        let mut known = AppEntry::new("reg:2", "Different Name", AppSource::Registry);
        known.uninstall_string = Some(format!(
            "\"{}\" /S",
            install.join("uninstall.exe").display()
        ));

        let orphans = scanner(root).discover(&[known]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_directories_matching_known_application_names() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Rayburst\rayburst.exe");
        touch_exe(&root.join("Program Files"), r"OBS Studio\obs64.exe");
        touch_exe(&root.join("Program Files"), r"Go\go.exe");
        touch_exe(&root.join("Program Files"), r"vlc-win64\vlc.exe");
        touch_exe(
            &root.join("Program Files"),
            r"Rust stable MSVC 1.93\rustc.exe",
        );

        let mut rayburst = AppEntry::new("reg:3", "Rayburst Renderer", AppSource::Registry);
        rayburst.install_location = None;
        let mut obs = AppEntry::new("reg:4", "obs-studio", AppSource::Registry);
        obs.install_location = None;
        let go = AppEntry::new(
            "msi:go",
            "Go Programming Language amd64 go1.27.0",
            AppSource::Msi,
        );
        let vlc = AppEntry::new("reg:5", "VLC media player", AppSource::Registry);
        let rust = AppEntry::new("msi:rust", "Rust 1.93 (MSVC 64-bit)", AppSource::Msi);

        let orphans = scanner(root)
            .discover(&[rayburst, obs, go, vlc, rust])
            .expect("scan orphans");
        assert!(orphans.is_empty());
    }

    #[test]
    fn only_scans_two_levels_for_executables() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(
            &root.join("Program Files"),
            r"Deep\level1\level2\buried.exe",
        );
        let orphans = scanner(root).discover(&[]).unwrap();
        assert!(orphans.is_empty());
    }

    fn paths(root: &Path) -> SystemPaths {
        SystemPaths {
            program_files: Some(root.join("Program Files")),
            program_files_x86: Some(root.join("Program Files (x86)")),
            local_appdata: Some(root.join(r"AppData\Local")),
            ..SystemPaths::default()
        }
    }

    fn custom_scanner(root: &Path, custom_dirs: Vec<PathBuf>) -> OrphanScanner {
        OrphanScanner::new_with_custom_dirs(Arc::new(RealFileSystem), &paths(root), custom_dirs)
    }

    #[test]
    fn custom_portable_folder_is_discovered() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"PortableTool\PortableTool.exe");

        let orphans = custom_scanner(root, vec![custom]).discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "PortableTool");
    }

    #[test]
    fn missing_and_file_custom_dirs_are_ignored() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let missing = root.join("DoesNotExist");
        let file = root.join("afile.txt");
        std::fs::write(&file, b"not a dir").unwrap();

        let orphans = custom_scanner(root, vec![missing, file])
            .discover(&[])
            .unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn custom_dir_equal_to_default_root_is_deduped() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let program_files = root.join("Program Files");
        touch_exe(&program_files, r"UniquePortable\tool.exe");

        let orphans = custom_scanner(root, vec![program_files.clone()])
            .discover(&[])
            .unwrap();
        // Without dedupe this would be discovered twice.
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "UniquePortable");
    }

    #[test]
    fn claimed_install_location_in_custom_dir_is_excluded() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        let install = custom.join("ClaimedPortable");
        touch_exe(&custom, r"ClaimedPortable\tool.exe");

        let mut known = AppEntry::new("reg:custom", "Claimed Portable", AppSource::Registry);
        known.install_location = Some(install);
        let orphans = custom_scanner(root, vec![custom])
            .discover(&[known])
            .unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn custom_root_entry_cap_bounds_scan() {
        use crate::test_support::InMemoryFileSystem;

        let root = PathBuf::from(r"C:\Root");
        let custom = root.join("Portable");
        let mut fs = InMemoryFileSystem::new().with_dir(&custom);
        for index in 0..(MAX_CUSTOM_ROOT_ENTRIES + 5) {
            let name = format!("App{index:04}");
            let dir = custom.join(&name);
            fs = fs.with_file(dir.join(format!("{name}.exe")), b"exe");
        }

        let scanner =
            OrphanScanner::new_with_custom_dirs(Arc::new(fs), &paths(&root), vec![custom]);
        let orphans = scanner.discover(&[]).unwrap();
        assert_eq!(orphans.len(), MAX_CUSTOM_ROOT_ENTRIES);
    }

    #[test]
    fn reparse_points_are_not_scanned() {
        use crate::test_support::InMemoryFileSystem;

        let root = PathBuf::from(r"C:\Root");
        let custom = root.join("Portable");
        let junction = custom.join("JunctionApp");
        let normal = custom.join("NormalApp");
        let fs = InMemoryFileSystem::new()
            .with_dir(&custom)
            .with_reparse_point(&junction)
            .with_file(junction.join("junction.exe"), b"exe")
            .with_file(normal.join("normal.exe"), b"exe");

        let scanner =
            OrphanScanner::new_with_custom_dirs(Arc::new(fs), &paths(&root), vec![custom]);
        let orphans = scanner.discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "NormalApp");
    }

    #[test]
    fn claimed_path_index_preserves_overlap_and_sibling_boundaries() {
        let claimed: HashSet<String> =
            [r"c:\program files\vendor\app", r"c:\program files\old\sub"]
                .into_iter()
                .map(str::to_owned)
                .collect();
        let mut sorted: Vec<String> = claimed.iter().cloned().collect();
        sorted.sort_unstable();

        assert!(is_claimed_path(
            r"c:\program files\vendor\app",
            &claimed,
            &sorted
        ));
        assert!(is_claimed_path(
            r"c:\program files\vendor\app\bin",
            &claimed,
            &sorted
        ));
        assert!(is_claimed_path(r"c:\program files\old", &claimed, &sorted));
        assert!(!is_claimed_path(
            r"c:\program files\vendor\application",
            &claimed,
            &sorted
        ));
    }

    #[test]
    fn claimed_child_is_not_shadowed_by_similar_sibling_and_sibling_does_not_block() {
        let claimed: HashSet<String> = [r"c:\program files\app-old", r"c:\program files\app\child"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let mut sorted: Vec<String> = claimed.iter().cloned().collect();
        sorted.sort_unstable();
        assert!(
            is_claimed_path(r"c:\program files\app", &claimed, &sorted),
            "a claimed App\\Child must keep App occupied even with App-Old present"
        );

        let claimed_only_old: HashSet<String> = [r"c:\program files\app-old".to_owned()]
            .into_iter()
            .collect();
        let mut sorted_only_old: Vec<String> = claimed_only_old.iter().cloned().collect();
        sorted_only_old.sort_unstable();
        assert!(
            !is_claimed_path(r"c:\program files\app", &claimed_only_old, &sorted_only_old),
            "App-Old alone must not block App"
        );
    }

    #[test]
    fn claimed_child_keeps_parent_occupied_while_similar_sibling_remains_orphan() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"App\tool.exe");
        touch_exe(&root.join("Program Files"), r"App\Child\child.exe");
        touch_exe(&root.join("Program Files"), r"App-Old\old.exe");

        let mut known = AppEntry::new("reg:child", "Studio Core", AppSource::Registry);
        known.install_location = Some(root.join(r"Program Files\App\Child"));
        let orphans = scanner(root).discover(&[known]).unwrap();
        let names: HashSet<&str> = orphans
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        assert_eq!(
            names,
            HashSet::from(["App-Old"]),
            "App stays claimed through App\\Child while App-Old is independent"
        );

        let mut old_known = AppEntry::new("reg:old", "Legacy Suite", AppSource::Registry);
        old_known.install_location = Some(root.join(r"Program Files\App-Old"));
        let orphans = scanner(temp.path()).discover(&[old_known]).unwrap();
        let names: HashSet<&str> = orphans
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        assert!(
            names.contains("App"),
            "claiming App-Old must not hide the unrelated App folder: {names:?}"
        );
    }

    #[test]
    fn astra_orphan_group() {
        let dir = TempDir::new().unwrap();
        let base = dir.path().join("Portable");
        for name in [
            "AcmeSuite/Editor/unins000.exe",
            "AcmeSuite/Viewer/uninstall.exe",
            "Other/level1/level2/uninstall.exe",
        ] {
            let path = base.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"MZ").unwrap();
        }
        let apps = custom_scanner(dir.path(), vec![base.clone()])
            .discover(&[])
            .unwrap();
        assert_eq!(apps.len(), 2);
        for child in ["Editor", "Viewer"] {
            assert!(apps
                .iter()
                .any(|app| app.install_location == Some(base.join("AcmeSuite").join(child))));
        }
    }

    #[test]
    fn recursive_scan_descends_shared_containers_and_respects_depth() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_file(&custom, "root.exe");
        touch_exe(&custom, r"Games\Games.exe");
        touch_exe(&custom, r"Games\GameA\GameA.exe");
        touch_exe(&custom, r"Apps\Tools\AppB\AppB.exe");
        touch_exe(&custom, r"Portable\GameC\GameC.exe");

        let shallow = folder_scanner(root, vec![folder(custom.clone(), true, 2)])
            .discover(&[])
            .unwrap();
        let mut names: Vec<&str> = shallow
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, vec!["GameA", "GameC"]);

        let deep = folder_scanner(root, vec![folder(custom, true, 3)])
            .discover(&[])
            .unwrap();
        let mut names: Vec<&str> = deep.iter().map(|app| app.display_name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, vec!["AppB", "GameA", "GameC"]);
        assert!(!names.iter().any(|name| *name == "Games" || *name == "Apps"));
    }

    #[test]
    fn recursive_scan_applies_folder_name_and_subpath_exclusions() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"SkipByName\Off.exe");
        touch_exe(&custom, r"Games\SkipSub\Off.exe");
        touch_exe(&custom, r"Games\KeepApp\KeepApp.exe");
        let mut config = folder(custom, true, 3);
        config.exclusions = vec!["skipbyname".into(), r"games/SkipSub".into()];

        let orphans = folder_scanner(root, vec![config]).discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "KeepApp");
    }

    #[test]
    fn recursive_scan_skips_reparse_entries_and_reparse_roots() {
        let root = PathBuf::from(r"C:\Root");
        let custom = root.join("Portable");
        let reparse_root = root.join("ReparseRoot");
        let junction = custom.join("Junction");
        let normal = custom.join("Normal");
        let fs = InMemoryFileSystem::new()
            .with_dir(&custom)
            .with_reparse_point(&junction)
            .with_file(junction.join("junction.exe"), b"exe")
            .with_file(normal.join("normal.exe"), b"exe")
            .with_reparse_point(&reparse_root)
            .with_file(reparse_root.join("hidden.exe"), b"exe");
        let scanner = OrphanScanner::new_with_custom_folders(
            Arc::new(fs),
            &paths(&root),
            vec![folder(custom, true, 2), folder(reparse_root, true, 2)],
        );
        let orphans = scanner.discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "Normal");
    }

    #[test]
    fn unsafe_custom_root_check_refuses_unc_devices_and_system_roots() {
        for unsafe_root in [
            r"\\server\share\apps",
            r"//server/share/apps",
            r"\\?\C:\Apps",
            r"C:\Windows",
            r"C:\Windows\System32",
            r"C:\Program Files",
            r"D:\Program Files (x86)",
            r"C:\ProgramData",
            r"C:\Common Files",
            r"C:\Users",
            r"C:\Users\x",
            r"relative\apps",
        ] {
            assert!(
                is_unsafe_custom_root(Path::new(unsafe_root)),
                "{unsafe_root} must be refused"
            );
        }
        for allowed in [
            r"D:\",
            r"C:\Users\x\Portable",
            r"D:\Games",
            r"D:\PortableApps",
        ] {
            assert!(
                !is_unsafe_custom_root(Path::new(allowed)),
                "{allowed} must be allowed"
            );
        }
    }

    #[test]
    fn duplicate_and_nested_portable_roots_are_deduplicated() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"Games\GameA\GameA.exe");
        let nested = custom.join("Games");
        let orphans = folder_scanner(
            root,
            vec![
                folder(custom.clone(), true, 3),
                folder(custom, true, 3),
                folder(nested, true, 3),
            ],
        )
        .discover(&[])
        .unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "GameA");
    }

    #[test]
    fn recursive_scan_dedupes_registered_apps_and_claimed_commands() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        let registered = custom.join("Games").join("Registered");
        let claimed = custom.join("Games").join("Claimed");
        touch_exe(&custom, r"Games\Registered\Registered.exe");
        touch_exe(&custom, r"Games\Claimed\Claimed.exe");
        touch_exe(&custom, r"Games\Sibling\Sibling.exe");

        let mut known_registered = AppEntry::new(
            "reg:registered",
            "Different Display Name",
            AppSource::Registry,
        );
        known_registered.install_location = Some(registered);
        let mut known_claimed =
            AppEntry::new("reg:claimed", "Other Display Name", AppSource::Registry);
        known_claimed.uninstall_string =
            Some(format!("\"{}\"", claimed.join("unins000.exe").display()));
        let orphans = folder_scanner(root, vec![folder(custom, true, 3)])
            .discover(&[known_registered, known_claimed])
            .unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "Sibling");
    }

    #[test]
    fn recursive_nested_service_folder_is_protected() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("Games");
        let service = custom.join("Protected").join("bin").join("svc.exe");
        touch_exe(&custom, r"Protected\Protected.exe");
        touch_file(&custom, r"Protected\bin\svc.exe");
        touch_exe(&custom, r"Sibling\Sibling.exe");
        let image = service.to_string_lossy().into_owned();
        let registry = service_registry(&[("NestedService", string_value("ImagePath", &image))]);
        let scanner =
            folder_scanner(root, vec![folder(custom, true, 3)]).with_services(Arc::new(registry));
        let orphans = scanner.discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "Sibling");
    }

    #[test]
    fn recursive_custom_root_entry_cap_bounds_scan() {
        let root = PathBuf::from(r"C:\Root");
        let custom = root.join("Portable");
        let mut fs = InMemoryFileSystem::new().with_dir(&custom);
        for index in 0..(MAX_CUSTOM_ROOT_ENTRIES + 5) {
            let name = format!("App{index:04}");
            fs = fs.with_file(custom.join(&name).join(format!("{name}.exe")), b"exe");
        }
        let scanner = OrphanScanner::new_with_custom_folders(
            Arc::new(fs),
            &paths(&root),
            vec![folder(custom, true, 2)],
        );
        assert_eq!(
            scanner.discover(&[]).unwrap().len(),
            MAX_CUSTOM_ROOT_ENTRIES
        );
    }

    #[test]
    fn cancelled_scan_returns_error_before_walking() {
        let token = CancellationToken::new();
        token.abort();
        let root = PathBuf::from(r"C:\Root");
        let scanner = OrphanScanner::with_roots(
            Arc::new(InMemoryFileSystem::new()),
            vec![root.join("Program Files")],
        )
        .with_cancel_token(token);
        let error = scanner.discover(&[]).unwrap_err();
        assert_eq!(error.provider, "orphans");
        assert!(error.message.contains("cancelled"), "{}", error.message);
    }

    struct CancelOnReadDir {
        inner: InMemoryFileSystem,
        token: CancellationToken,
        reads: std::sync::atomic::AtomicUsize,
        abort_on: usize,
    }

    impl FileSystem for CancelOnReadDir {
        fn read_dir(&self, path: &Path) -> std::io::Result<Vec<crate::ports::DirEntryInfo>> {
            if self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 == self.abort_on {
                self.token.abort();
            }
            self.inner.read_dir(path)
        }

        fn read_to_string(&self, path: &Path) -> std::io::Result<String> {
            self.inner.read_to_string(path)
        }

        fn read_prefix(&self, path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
            self.inner.read_prefix(path, limit)
        }

        fn exists(&self, path: &Path) -> bool {
            self.inner.exists(path)
        }

        fn is_dir(&self, path: &Path) -> bool {
            self.inner.is_dir(path)
        }

        fn file_size(&self, path: &Path) -> Option<u64> {
            self.inner.file_size(path)
        }

        fn is_reparse_point(&self, path: &Path) -> bool {
            self.inner.is_reparse_point(path)
        }
    }

    #[test]
    fn cancelled_mid_walk_returns_error_without_partial_candidates() {
        let root = PathBuf::from(r"C:\Root");
        let custom = root.join("Portable");
        let mut fs = InMemoryFileSystem::new().with_dir(&custom);
        for index in 0..3 {
            let name = format!("App{index}");
            fs = fs.with_file(custom.join(&name).join(format!("{name}.exe")), b"exe");
        }
        let token = CancellationToken::new();
        let fs = Arc::new(CancelOnReadDir {
            inner: fs,
            token: token.clone(),
            reads: std::sync::atomic::AtomicUsize::new(0),
            abort_on: 2,
        });
        let scanner = OrphanScanner::new_with_custom_folders(
            fs,
            &paths(&root),
            vec![folder(custom, true, 2)],
        )
        .with_cancel_token(token);
        let error = scanner.discover(&[]).unwrap_err();
        assert!(error.message.contains("cancelled"), "{}", error.message);
    }

    #[test]
    fn inno_pair_is_selected_for_normal_uninstall() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"Games\InnoApp\InnoApp.exe");
        touch_file(&custom, r"Games\InnoApp\unins000.exe");
        touch_file(&custom, r"Games\InnoApp\unins000.dat");
        let orphans = folder_scanner(root, vec![folder(custom, true, 3)])
            .discover(&[])
            .unwrap();
        assert_eq!(orphans.len(), 1);
        let app = &orphans[0];
        let expected = root
            .join("PortableApps")
            .join("Games")
            .join("InnoApp")
            .join("unins000.exe");
        assert_eq!(
            app.uninstall_string.as_deref(),
            Some(format!("\"{}\"", expected.display()).as_str())
        );
        assert_eq!(app.quiet_uninstall_string, None);
        assert_eq!(app.installer_type, InstallerType::InnoSetup);
        assert_eq!(
            app.install_location.as_deref(),
            Some(expected.parent().unwrap())
        );
        let candidate = app.local_uninstaller.as_ref().expect("selected candidate");
        assert!(candidate.high_confidence);
        assert_eq!(candidate.path, expected);
        assert!(candidate.match_reason.contains("Inno Setup pair"));
        assert!(candidate.match_reason.contains("unins000.exe"));
        assert!(candidate.match_reason.contains("unins000.dat"));
        assert_eq!(app.local_uninstaller_candidates.len(), 1);
    }

    #[test]
    fn standard_uninstaller_is_recorded_for_review_but_not_selected() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"StandardApp\StandardApp.exe");
        touch_file(&custom, r"StandardApp\uninstall.exe");
        let orphans = folder_scanner(root, vec![folder(custom, true, 2)])
            .discover(&[])
            .unwrap();
        assert_eq!(orphans.len(), 1);
        let app = &orphans[0];
        assert_eq!(app.uninstall_string, None);
        assert_eq!(app.local_uninstaller, None);
        assert_eq!(app.local_uninstaller_candidates.len(), 1);
        assert!(!app.local_uninstaller_candidates[0].high_confidence);
        assert!(app.local_uninstaller_candidates[0]
            .match_reason
            .contains("review before running"));
    }

    #[test]
    fn unpaired_inno_and_multiple_candidates_remain_ambiguous() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"Unpaired\Unpaired.exe");
        touch_file(&custom, r"Unpaired\unins000.exe");
        let unpaired = folder_scanner(root, vec![folder(custom.clone(), true, 2)])
            .discover(&[])
            .unwrap();
        assert_eq!(unpaired.len(), 1);
        assert_eq!(unpaired[0].uninstall_string, None);
        assert_eq!(unpaired[0].local_uninstaller, None);
        assert_eq!(unpaired[0].local_uninstaller_candidates.len(), 1);
        assert!(!unpaired[0].local_uninstaller_candidates[0].high_confidence);
        assert!(unpaired[0].local_uninstaller_candidates[0]
            .match_reason
            .contains("Unpaired Inno Setup"));

        touch_exe(&custom, r"Ambiguous\Ambiguous.exe");
        touch_file(&custom, r"Ambiguous\uninstall.exe");
        touch_file(&custom, r"Ambiguous\bin\unins000.exe");
        touch_file(&custom, r"Ambiguous\bin\unins000.dat");
        let ambiguous = folder_scanner(root, vec![folder(custom, true, 2)])
            .discover(&[])
            .unwrap();
        let app = ambiguous
            .iter()
            .find(|app| app.display_name == "Ambiguous")
            .expect("ambiguous app");
        assert_eq!(app.uninstall_string, None);
        assert_eq!(app.local_uninstaller, None);
        assert_eq!(app.local_uninstaller_candidates.len(), 2);
        assert_eq!(
            app.local_uninstaller_candidates
                .iter()
                .filter(|candidate| candidate.high_confidence)
                .count(),
            1
        );
    }

    #[test]
    fn setup_generic_and_outside_files_are_not_candidates() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let custom = root.join("PortableApps");
        touch_exe(&custom, r"Generic\Generic.exe");
        touch_file(&custom, r"Generic\setup.exe");
        touch_file(&custom, r"Generic\uninstaller_helper.exe");
        touch_file(&custom, r".outside\uninstall.exe");
        let orphans = folder_scanner(root, vec![folder(custom, true, 2)])
            .discover(&[])
            .unwrap();
        assert_eq!(orphans.len(), 1);
        let app = &orphans[0];
        assert_eq!(app.display_name, "Generic");
        assert!(app.local_uninstaller_candidates.is_empty());
        assert_eq!(app.uninstall_string, None);
    }

    #[test]
    fn local_detection_skips_reparse_files_and_never_inspects_siblings() {
        let app_root = PathBuf::from(r"C:\Apps\App");
        let sibling = PathBuf::from(r"C:\Apps\Sibling");
        let deep = app_root.join("bin").join("deep");
        let fs = InMemoryFileSystem::new()
            .with_dir(&app_root)
            .with_file(app_root.join("unins000.exe"), b"exe")
            .with_reparse_point(app_root.join("unins000.exe"))
            .with_file(app_root.join("unins000.dat"), b"dat")
            .with_file(sibling.join("uninstall.exe"), b"exe")
            .with_file(deep.join("unins001.exe"), b"exe")
            .with_file(deep.join("unins001.dat"), b"dat");
        let mut app = AppEntry::new("orphan:test", "App", AppSource::Orphaned);
        app.install_location = Some(app_root);
        detect_local_uninstaller(&fs, &mut app);
        assert!(app.local_uninstaller.is_none());
        assert!(app.local_uninstaller_candidates.is_empty());
        assert_eq!(app.uninstall_string, None);
    }

    #[test]
    fn r16_orphan_keeps_bin_tools_as_one_app_and_respects_cancel_and_width() {
        let root = PathBuf::from(r"C:\PortableApps");
        let solo = root.join("SoloTool");
        let vendor = root.join("VendorPack");
        let fs = InMemoryFileSystem::new()
            .with_dir(&root)
            .with_file(solo.join("bin").join("solo.exe"), b"exe")
            .with_file(solo.join("tools").join("cli.exe"), b"exe")
            .with_file(vendor.join("Alpha").join("alpha.exe"), b"exe")
            .with_file(vendor.join("Beta").join("beta.exe"), b"exe");
        let provider = OrphanScanner::with_roots(Arc::new(fs), vec![root.clone()]);
        let orphans = provider.discover(&[]).unwrap();
        let names: Vec<_> = orphans.iter().map(|a| a.display_name.as_str()).collect();
        assert!(names.contains(&"SoloTool"), "{names:?}");
        assert!(names.contains(&"Alpha"), "{names:?}");
        assert!(names.contains(&"Beta"), "{names:?}");
        assert!(
            !names.contains(&"bin") && !names.contains(&"tools"),
            "{names:?}"
        );

        let token = CancellationToken::new();
        token.abort();
        let cancelled_provider = OrphanScanner::with_roots(
            Arc::new(InMemoryFileSystem::new().with_file(solo.join("solo.exe"), b"exe")),
            vec![root],
        )
        .with_cancel_token(token);
        assert!(!cancelled_provider.contains_executable(&solo, 2));
    }
}
