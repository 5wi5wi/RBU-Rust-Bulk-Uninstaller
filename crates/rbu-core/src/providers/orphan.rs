use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::ProviderError;
use crate::heuristics::scan_pe_markers;
use crate::model::{AppEntry, AppSource, InstallerType, LocalUninstallerCandidate};
use crate::paths::SystemPaths;
use crate::ports::{FileSystem, RegistryHive, RegistryKey, RegistryReader, RegistryView};
use crate::util::{
    exe_path_from_command, expand_env_vars_with, normalize_name_key, normalize_path_key,
    path_is_within, stable_id, strip_win32_namespace_borrowed,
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

/// Default, minimum, and maximum recursion depth for portable folder scans.
pub const DEFAULT_PORTABLE_SCAN_MAX_DEPTH: u8 = 3;
pub const MIN_PORTABLE_SCAN_MAX_DEPTH: u8 = 1;
pub const MAX_PORTABLE_SCAN_MAX_DEPTH: u8 = 8;

/// Deterministic cap on directory entries inspected per custom portable root.
const MAX_CUSTOM_ROOT_ENTRIES: usize = 2000;
/// Total directories visited across one recursive custom portable root so a
/// huge drive cannot stall discovery indefinitely.
const MAX_RECURSIVE_DIRS_PER_ROOT: usize = 10_000;

/// System, OS, VCS, and redistributable folders skipped during recursive scans.
const RECURSIVE_EXCLUDED_DIRECTORIES: &[&str] = &[
    "$recycle.bin",
    "$windows.~bt",
    "$windows.~ws",
    "_commonredist",
    "__pycache__",
    "amd",
    "boot",
    "config.msi",
    "directx",
    "efi",
    "found.000",
    "intel",
    "msocache",
    "node_modules",
    "nvidia",
    "onedrivetemp",
    "perflogs",
    "prerequisites",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "recycler",
    "redist",
    "redistributables",
    "support",
    "system volume information",
    "users",
    "vcredist",
    "windows",
];

/// Well-known container/library folder names that group multiple apps or games
/// and should be descended into rather than treated as a single application.
const CONTAINER_DIRECTORIES: &[&str] = &[
    "applications",
    "apps",
    "ea games",
    "emulators",
    "epic games",
    "games",
    "gog games",
    "libraries",
    "library",
    "portable",
    "portableapps",
    "programs",
    "riot games",
    "software",
    "tools",
    "ubisoft",
    "utilities",
    "xboxgames",
];

/// Subdirectories that typically hold an application's own binaries rather
/// than independent child applications.
const INTERNAL_APP_SUBDIRS: &[&str] = &[
    "amd64",
    "app",
    "application",
    "arm64",
    "bin",
    "binaries",
    "build",
    "client",
    "content",
    "data",
    "dist",
    "engine",
    "files",
    "game",
    "launcher",
    "plugins",
    "program",
    "release",
    "resources",
    "runtime",
    "win32",
    "win64",
    "x64",
    "x86",
];

/// Subdirectories skipped when looking for a local uninstaller inside an app folder.
const UNINSTALLER_SKIP_SUBDIRS: &[&str] = &[
    "_commonredist",
    "directx",
    "node_modules",
    "prerequisites",
    "redist",
    "redistributables",
    "support",
    "vcredist",
];

fn default_portable_max_depth() -> u8 {
    DEFAULT_PORTABLE_SCAN_MAX_DEPTH
}

/// Configuration for one user-added portable app folder or drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PortableFolderConfig {
    pub path: PathBuf,
    /// When true, descend through container folders (such as `D:\Games`) up to
    /// `max_depth` levels to discover each app or game separately.
    pub include_subfolders: bool,
    /// Maximum directory depth to descend when `include_subfolders` is enabled.
    #[serde(default = "default_portable_max_depth")]
    pub max_depth: u8,
    /// Folder names or paths to skip during scanning (case-insensitive).
    pub exclusions: Vec<String>,
}

impl Default for PortableFolderConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            include_subfolders: false,
            max_depth: DEFAULT_PORTABLE_SCAN_MAX_DEPTH,
            exclusions: Vec::new(),
        }
    }
}

impl PortableFolderConfig {
    pub fn shallow(path: PathBuf) -> Self {
        Self {
            path,
            include_subfolders: false,
            max_depth: DEFAULT_PORTABLE_SCAN_MAX_DEPTH,
            exclusions: Vec::new(),
        }
    }

    pub fn recursive(path: PathBuf) -> Self {
        Self {
            path,
            include_subfolders: true,
            max_depth: DEFAULT_PORTABLE_SCAN_MAX_DEPTH,
            exclusions: Vec::new(),
        }
    }

    pub fn clamped_depth(&self) -> u8 {
        self.max_depth
            .clamp(MIN_PORTABLE_SCAN_MAX_DEPTH, MAX_PORTABLE_SCAN_MAX_DEPTH)
    }
}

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
                let Some(child) = tail.split('\\').next().filter(|part| !part.is_empty()) else {
                    break;
                };
                if fs.may_exist(&executable) && !fs.is_dir(&executable) {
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
    /// Extra user-configured portable application folders (already validated).
    custom_roots: Vec<PortableFolderConfig>,
    services: Option<Arc<dyn RegistryReader>>,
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
            custom_roots: Vec::new(),
            services: None,
        }
    }

    pub fn with_roots(fs: Arc<dyn FileSystem>, roots: Vec<PathBuf>) -> Self {
        Self {
            fs,
            roots,
            custom_roots: Vec::new(),
            services: None,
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
        let configs: Vec<PortableFolderConfig> = custom_dirs
            .into_iter()
            .map(PortableFolderConfig::shallow)
            .collect();
        Self::new_with_portable_configs(fs, paths, configs)
    }

    /// Build a scanner with full per-folder portable scan options (recursion,
    /// depth limit, and exclusions).
    pub fn new_with_portable_configs(
        fs: Arc<dyn FileSystem>,
        paths: &SystemPaths,
        configs: Vec<PortableFolderConfig>,
    ) -> Self {
        let mut scanner = Self::new(fs.clone(), paths);
        scanner.custom_roots = scanner.validated_custom_roots(&configs);
        scanner
    }

    /// Builder form of [`Self::new_with_custom_dirs`] for callers that already
    /// have a scanner (e.g. built with [`Self::with_roots`]).
    pub fn with_custom_dirs(mut self, custom_dirs: Vec<PathBuf>) -> Self {
        let configs: Vec<PortableFolderConfig> = custom_dirs
            .into_iter()
            .map(PortableFolderConfig::shallow)
            .collect();
        self.custom_roots = self.validated_custom_roots(&configs);
        self
    }

    /// Builder form of [`Self::new_with_portable_configs`].
    pub fn with_portable_configs(mut self, configs: Vec<PortableFolderConfig>) -> Self {
        self.custom_roots = self.validated_custom_roots(&configs);
        self
    }

    fn validated_custom_roots(
        &self,
        custom_dirs: &[PortableFolderConfig],
    ) -> Vec<PortableFolderConfig> {
        let default_keys: std::collections::HashSet<String> = self
            .roots
            .iter()
            .map(|root| normalize_path_key(root))
            .collect();
        let mut seen = default_keys;
        let mut validated = Vec::new();
        for config in custom_dirs {
            let dir = &config.path;
            let key = normalize_path_key(dir);
            if key.is_empty() || !seen.insert(key) {
                continue;
            }
            if !self.fs.is_dir(dir) || self.fs.is_reparse_point(dir) {
                tracing::warn!(path = %dir.display(), "ignoring invalid custom portable folder");
                continue;
            }
            let mut clean = config.clone();
            clean.max_depth = clean.clamped_depth();
            validated.push(clean);
        }
        validated
    }

    pub fn with_services(mut self, registry: Arc<dyn RegistryReader>) -> Self {
        self.services = Some(registry);
        self
    }

    /// Scan after the provider pass so claimed install locations can be excluded.
    pub fn discover(&self, known: &[AppEntry]) -> Result<Vec<AppEntry>, ProviderError> {
        self.discover_cancellable(known, None)
    }

    /// Cancellable variant of [`Self::discover`]. When `cancel` flips to `true`,
    /// recursive scans abort early and return an error so callers can surface
    /// cancellation cleanly.
    pub fn discover_cancellable(
        &self,
        known: &[AppEntry],
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<AppEntry>, ProviderError> {
        let mut normalized_roots: Vec<String> = self
            .roots
            .iter()
            .chain(self.custom_roots.iter().map(|config| &config.path))
            .map(|root| normalize_path_key(root))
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
            self.claim_command_parent(&mut claimed, &normalized_roots, app.display_icon.as_deref());
        }

        claimed.extend(
            service_folders(
                self.fs.as_ref(),
                self.services.as_deref(),
                &normalized_roots,
            )
            .map_err(|error| ProviderError::new("services", error))?,
        );
        let known_names = KnownNameIndex::new(known);
        let claimed_set: HashSet<String> = claimed.into_iter().collect();
        let mut claimed_sorted: Vec<String> = claimed_set.iter().cloned().collect();
        claimed_sorted.sort_unstable();

        let mut candidates: Vec<(PathBuf, String, String)> = self
            .roots
            .iter()
            .filter(|root| self.fs.is_dir(root))
            .flat_map(|root| self.read_candidate_entries(root, None))
            .collect();

        let mut recursive_candidates: Vec<(PathBuf, String, String)> = Vec::new();
        for config in &self.custom_roots {
            if is_cancelled(cancel) {
                return Err(ProviderError::new(
                    "orphan",
                    "Portable folder scan cancelled",
                ));
            }
            if config.include_subfolders {
                let exclusions = CompiledExclusions::new(&config.path, &config.exclusions);
                let mut budget = MAX_RECURSIVE_DIRS_PER_ROOT;
                let mut found = Vec::new();
                self.collect_recursive_candidates(
                    &config.path,
                    1,
                    config.clamped_depth(),
                    &exclusions,
                    &known_names,
                    &claimed_set,
                    &claimed_sorted,
                    cancel,
                    &mut budget,
                    &mut found,
                );
                if is_cancelled(cancel) {
                    return Err(ProviderError::new(
                        "orphan",
                        "Portable folder scan cancelled",
                    ));
                }
                recursive_candidates.extend(found);
            } else {
                let exclusions = CompiledExclusions::new(&config.path, &config.exclusions);
                for entry in
                    self.read_candidate_entries(&config.path, Some(MAX_CUSTOM_ROOT_ENTRIES))
                {
                    if !exclusions.matches(&entry.1, &entry.2) {
                        candidates.push(entry);
                    }
                }
            }
        }

        candidates.retain(|(path, name, candidate)| {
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
        });

        let mut seen_keys: HashSet<String> =
            candidates.iter().map(|(_, _, key)| key.clone()).collect();
        for item in recursive_candidates {
            if seen_keys.insert(item.2.clone()) {
                candidates.push(item);
            }
        }

        let orphans: Vec<AppEntry> = candidates
            .into_par_iter()
            .filter_map(|(path, name, candidate)| {
                if is_cancelled(cancel) {
                    return None;
                }
                if !self.contains_executable(&path, 2) {
                    return None;
                }
                let mut app = AppEntry::new(
                    stable_id("orphan", &[&candidate]),
                    name,
                    AppSource::Orphaned,
                );
                app.install_location = Some(path.clone());
                app.is_orphaned = true;
                app.installer_type = InstallerType::Unknown;
                apply_detected_local_uninstallers(self.fs.as_ref(), &path, &mut app);
                Some(app)
            })
            .collect();

        if is_cancelled(cancel) {
            return Err(ProviderError::new(
                "orphan",
                "Portable folder scan cancelled",
            ));
        }

        Ok(orphans)
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_recursive_candidates(
        &self,
        parent: &Path,
        depth: u8,
        max_depth: u8,
        exclusions: &CompiledExclusions,
        known_names: &KnownNameIndex,
        claimed_set: &HashSet<String>,
        claimed_sorted: &[String],
        cancel: Option<&AtomicBool>,
        budget: &mut usize,
        out: &mut Vec<(PathBuf, String, String)>,
    ) -> usize {
        if depth > max_depth || *budget == 0 || is_cancelled(cancel) {
            return 0;
        }
        let entries = match self.fs.read_dir_meta(parent) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(path = %parent.display(), error = %error, "failed to scan recursive portable folder");
                return 0;
            }
        };

        let mut emitted = 0usize;
        let mut inspected = 0usize;
        for entry in entries {
            if is_cancelled(cancel) || *budget == 0 {
                break;
            }
            if !entry.is_dir || entry.is_reparse_point {
                continue;
            }
            if inspected >= MAX_CUSTOM_ROOT_ENTRIES {
                tracing::warn!(
                    path = %parent.display(),
                    cap = MAX_CUSTOM_ROOT_ENTRIES,
                    "portable folder entry cap reached; truncating scan"
                );
                break;
            }
            inspected += 1;
            *budget = budget.saturating_sub(1);

            let Some(name) = entry
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            if name.starts_with('.') || name.starts_with('$') {
                continue;
            }
            if is_generic_directory(&name) || is_recursive_excluded_directory(&name) {
                continue;
            }
            let key = normalize_path_key(&entry.path);
            if key.is_empty() || exclusions.matches(&name, &key) {
                continue;
            }
            // Owned by an already-registered app (or inside one): skip entire subtree.
            if has_claimed_ancestor_or_self(&key, claimed_set) {
                continue;
            }
            let has_claimed_child = has_claimed_descendant(&key, claimed_sorted);
            let is_container = is_container_directory(&name);

            // Container folders (e.g. `D:\Games` or a folder containing registered
            // apps) are never emitted as a single app — always descend instead.
            if has_claimed_child || is_container {
                if depth < max_depth {
                    emitted += self.collect_recursive_candidates(
                        &entry.path,
                        depth + 1,
                        max_depth,
                        exclusions,
                        known_names,
                        claimed_set,
                        claimed_sorted,
                        cancel,
                        budget,
                        out,
                    );
                }
                continue;
            }

            let Ok(child_entries) = self.fs.read_dir_meta(&entry.path) else {
                continue;
            };
            let has_direct_exe = child_entries
                .iter()
                .any(|child| child.is_file && !child.is_reparse_point && is_exe_path(&child.path));

            if has_direct_exe {
                if !matches_known_name(&name, known_names) {
                    out.push((entry.path, name, key));
                    emitted += 1;
                }
                continue;
            }

            // No direct `.exe` in this folder. If we can still descend, check
            // whether its children are independent apps or internal subdirs
            // (like `bin/` or `Binaries/`).
            if depth < max_depth {
                let mut has_internal_subdir = false;
                let mut has_other_subdir = false;
                for child in &child_entries {
                    if !child.is_dir || child.is_reparse_point {
                        continue;
                    }
                    let Some(child_name) = child.path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if child_name.starts_with('.')
                        || child_name.starts_with('$')
                        || is_generic_directory(child_name)
                        || is_recursive_excluded_directory(child_name)
                    {
                        continue;
                    }
                    if is_internal_app_subdir(child_name) {
                        has_internal_subdir = true;
                    } else {
                        has_other_subdir = true;
                    }
                }

                if has_other_subdir {
                    let before = out.len();
                    let sub_emitted = self.collect_recursive_candidates(
                        &entry.path,
                        depth + 1,
                        max_depth,
                        exclusions,
                        known_names,
                        claimed_set,
                        claimed_sorted,
                        cancel,
                        budget,
                        out,
                    );
                    if sub_emitted > 0 || out.len() > before {
                        emitted += sub_emitted;
                        continue;
                    }
                }

                if has_internal_subdir
                    && !matches_known_name(&name, known_names)
                    && self.contains_executable(&entry.path, 2)
                {
                    out.push((entry.path, name, key));
                    emitted += 1;
                }
            } else if !matches_known_name(&name, known_names)
                && self.contains_executable(&entry.path, 2)
            {
                out.push((entry.path, name, key));
                emitted += 1;
            }
        }
        emitted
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

    fn contains_executable(&self, directory: &Path, depth: u8) -> bool {
        if depth == 0 || self.fs.is_reparse_point(directory) {
            return false;
        }
        let Ok(entries) = self.fs.read_dir_meta(directory) else {
            return false;
        };
        if entries.iter().any(|entry| {
            entry.is_file
                && !entry.is_reparse_point
                && entry
                    .path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        }) {
            return true;
        }
        entries
            .iter()
            .filter(|entry| entry.is_dir && !entry.is_reparse_point)
            .any(|entry| self.contains_executable(&entry.path, depth - 1))
    }
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn is_exe_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

fn is_generic_directory(name: &str) -> bool {
    let normalized = name.trim().to_lowercase();
    normalized.starts_with("windows defender") || GENERIC_DIRECTORIES.contains(&normalized.as_str())
}

fn is_recursive_excluded_directory(name: &str) -> bool {
    let normalized = name.trim().to_lowercase();
    RECURSIVE_EXCLUDED_DIRECTORIES.contains(&normalized.as_str())
}

fn is_container_directory(name: &str) -> bool {
    let normalized = name.trim().to_lowercase();
    CONTAINER_DIRECTORIES.contains(&normalized.as_str())
}

fn is_internal_app_subdir(name: &str) -> bool {
    let normalized = name.trim().to_lowercase();
    INTERNAL_APP_SUBDIRS.contains(&normalized.as_str())
}

/// Pre-normalized exclusion rules for one custom portable root.
struct CompiledExclusions {
    names: HashSet<String>,
    paths: Vec<String>,
}

impl CompiledExclusions {
    fn new(root: &Path, raw: &[String]) -> Self {
        let mut names = HashSet::new();
        let mut paths = Vec::new();
        for entry in raw {
            let trimmed = entry.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.contains('\\') || trimmed.contains('/') || trimmed.contains(':') {
                let candidate = Path::new(trimmed);
                let resolved = if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    root.join(candidate)
                };
                let key = normalize_path_key(&resolved);
                if !key.is_empty() {
                    paths.push(key);
                }
            } else {
                names.insert(trimmed.to_lowercase());
            }
        }
        Self { names, paths }
    }

    fn matches(&self, dir_name: &str, normalized_path: &str) -> bool {
        if !self.names.is_empty() && self.names.contains(&dir_name.trim().to_lowercase()) {
            return true;
        }
        self.paths
            .iter()
            .any(|excluded| path_is_within(normalized_path, excluded))
    }
}

struct DetectedCandidate {
    candidate: LocalUninstallerCandidate,
    high_confidence: bool,
    rank: u8,
}

/// Passive, read-only local uninstaller detection inside an unregistered app's
/// folder. Never executes any binary during discovery.
///
/// Only a single unambiguous high-confidence match is pre-selected; multiple
/// candidates or low-confidence matches stay unselected for user review.
fn apply_detected_local_uninstallers(fs: &dyn FileSystem, app_dir: &Path, app: &mut AppEntry) {
    let mut detected = detect_local_uninstallers(fs, app_dir);
    if detected.is_empty() {
        return;
    }
    detected.sort_by(|left, right| {
        left.rank
            .cmp(&right.rank)
            .then_with(|| left.candidate.path.cmp(&right.candidate.path))
    });

    let auto_select = detected.len() == 1 && detected[0].high_confidence;
    if auto_select {
        detected[0].candidate.selected = true;
        let path = &detected[0].candidate.path;
        app.uninstall_string = Some(crate::command::quote_argument(&path.to_string_lossy()));
        app.installer_type = detected[0].candidate.installer_type;
    }

    app.local_uninstallers = detected.into_iter().map(|item| item.candidate).collect();
}

fn detect_local_uninstallers(fs: &dyn FileSystem, app_dir: &Path) -> Vec<DetectedCandidate> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    scan_dir_for_uninstallers(fs, app_dir, true, &mut seen, &mut found);

    // Also inspect immediate non-redist subdirectories (e.g. `Uninstall\`)
    // without descending deeper or following reparse points.
    if let Ok(entries) = fs.read_dir_meta(app_dir) {
        for entry in entries {
            if !entry.is_dir || entry.is_reparse_point {
                continue;
            }
            let Some(name) = entry.path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            if lower.starts_with('.')
                || lower.starts_with('$')
                || UNINSTALLER_SKIP_SUBDIRS.contains(&lower.as_str())
            {
                continue;
            }
            scan_dir_for_uninstallers(fs, &entry.path, false, &mut seen, &mut found);
        }
    }

    found
}

fn scan_dir_for_uninstallers(
    fs: &dyn FileSystem,
    dir: &Path,
    is_root: bool,
    seen: &mut HashSet<String>,
    out: &mut Vec<DetectedCandidate>,
) {
    let Ok(entries) = fs.read_dir_meta(dir) else {
        return;
    };
    let mut dat_stems: HashSet<String> = HashSet::new();
    for entry in &entries {
        if !entry.is_file || entry.is_reparse_point {
            continue;
        }
        let is_dat = entry
            .path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dat"));
        if is_dat {
            if let Some(stem) = entry.path.file_stem().and_then(|s| s.to_str()) {
                dat_stems.insert(stem.to_ascii_lowercase());
            }
        }
    }

    for entry in &entries {
        if !entry.is_file || entry.is_reparse_point || !is_exe_path(&entry.path) {
            continue;
        }
        let Some(file_name) = entry.path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stem) = entry.path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let stem_lower = stem.to_ascii_lowercase();
        if !looks_like_uninstaller_stem(&stem_lower) {
            continue;
        }
        let key = normalize_path_key(&entry.path);
        if !seen.insert(key) {
            continue;
        }

        let detected = classify_local_uninstaller(
            fs,
            &entry.path,
            file_name,
            &stem_lower,
            dat_stems.contains(&stem_lower),
            is_root,
        );
        out.push(detected);
    }
}

fn is_inno_unins_stem(stem_lower: &str) -> bool {
    stem_lower
        .strip_prefix("unins")
        .is_some_and(|digits| digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn is_canonical_uninstaller_stem(stem_lower: &str) -> bool {
    matches!(
        stem_lower,
        "uninstall" | "uninst" | "uninstaller" | "unwise" | "unwise32" | "unsetup"
    )
}

fn looks_like_uninstaller_stem(stem_lower: &str) -> bool {
    is_inno_unins_stem(stem_lower)
        || is_canonical_uninstaller_stem(stem_lower)
        || stem_lower.contains("uninstall")
        || stem_lower.starts_with("uninst")
        || stem_lower.ends_with("uninst")
}

fn classify_local_uninstaller(
    fs: &dyn FileSystem,
    path: &Path,
    file_name: &str,
    stem_lower: &str,
    has_sibling_dat: bool,
    is_root: bool,
) -> DetectedCandidate {
    let base_rank = if is_root { 0 } else { 10 };

    // 1. Inno Setup `uninsNNN.exe` + matching `uninsNNN.dat` pair.
    if is_inno_unins_stem(stem_lower) && has_sibling_dat {
        return DetectedCandidate {
            candidate: LocalUninstallerCandidate {
                path: path.to_path_buf(),
                installer_type: InstallerType::InnoSetup,
                match_reason: format!("Matched Inno Setup pair ({file_name} + {stem_lower}.dat)"),
                selected: false,
            },
            high_confidence: true,
            rank: base_rank,
        };
    }

    // 2. Read-only PE marker inspection for known installer stubs.
    let markers = scan_pe_markers(fs, path);
    if markers.contains(&"Inno Setup") {
        let reason = if is_inno_unins_stem(stem_lower) {
            format!("Matched Inno Setup PE marker in {file_name} (.dat pair missing)")
        } else {
            format!("Matched Inno Setup PE marker in {file_name}")
        };
        return DetectedCandidate {
            candidate: LocalUninstallerCandidate {
                path: path.to_path_buf(),
                installer_type: InstallerType::InnoSetup,
                match_reason: reason,
                selected: false,
            },
            high_confidence: is_root,
            rank: base_rank + 1,
        };
    }
    if markers.contains(&"NullsoftInst") {
        return DetectedCandidate {
            candidate: LocalUninstallerCandidate {
                path: path.to_path_buf(),
                installer_type: InstallerType::Nsis,
                match_reason: format!(
                    "Matched NSIS uninstaller (NullsoftInst PE marker in {file_name})"
                ),
                selected: false,
            },
            high_confidence: is_root,
            rank: base_rank + 1,
        };
    }
    if markers.contains(&"InstallShield") || markers.contains(&"ISSetup") {
        return DetectedCandidate {
            candidate: LocalUninstallerCandidate {
                path: path.to_path_buf(),
                installer_type: InstallerType::InstallShield,
                match_reason: format!("Matched InstallShield PE marker in {file_name}"),
                selected: false,
            },
            high_confidence: is_root,
            rank: base_rank + 2,
        };
    }
    if markers.contains(&"WixBundle") {
        return DetectedCandidate {
            candidate: LocalUninstallerCandidate {
                path: path.to_path_buf(),
                installer_type: InstallerType::Burn,
                match_reason: format!("Matched WiX Burn PE marker in {file_name}"),
                selected: false,
            },
            high_confidence: is_root,
            rank: base_rank + 2,
        };
    }

    // 3. Exact canonical uninstaller filename at app root (e.g. `uninstall.exe`).
    if is_canonical_uninstaller_stem(stem_lower) {
        return DetectedCandidate {
            candidate: LocalUninstallerCandidate {
                path: path.to_path_buf(),
                installer_type: InstallerType::Unknown,
                match_reason: if is_root {
                    format!("Matched standard uninstaller filename ({file_name})")
                } else {
                    format!("Matched standard uninstaller filename in subfolder ({file_name})")
                },
                selected: false,
            },
            high_confidence: is_root,
            rank: base_rank + 3,
        };
    }

    // 4. Lower-confidence filename match: always left unselected for manual review.
    let reason = if is_inno_unins_stem(stem_lower) {
        format!("Inno Setup filename ({file_name}) without matching .dat file — review before selecting")
    } else {
        format!("Possible uninstaller filename ({file_name}) — review before selecting")
    };
    DetectedCandidate {
        candidate: LocalUninstallerCandidate {
            path: path.to_path_buf(),
            installer_type: InstallerType::Unknown,
            match_reason: reason,
            selected: false,
        },
        high_confidence: false,
        rank: base_rank + 4,
    }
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

fn has_claimed_ancestor_or_self(candidate: &str, claimed: &HashSet<String>) -> bool {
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
    false
}

fn has_claimed_descendant(candidate: &str, claimed_sorted: &[String]) -> bool {
    let mut position = claimed_sorted.partition_point(|path| path.as_str() < candidate);
    if claimed_sorted
        .get(position)
        .is_some_and(|path| path == candidate)
    {
        position += 1;
    }
    claimed_sorted.get(position).is_some_and(|path| {
        path.len() > candidate.len()
            && path.starts_with(candidate)
            && path.as_bytes()[candidate.len()] == b'\\'
    })
}

fn is_claimed_path(candidate: &str, claimed: &HashSet<String>, claimed_sorted: &[String]) -> bool {
    has_claimed_ancestor_or_self(candidate, claimed)
        || has_claimed_descendant(candidate, claimed_sorted)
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
    fn recursive_scan_separates_games_under_container_and_respects_claimed_siblings() {
        use crate::test_support::InMemoryFileSystem;

        let root = PathBuf::from(r"D:\");
        let fs = InMemoryFileSystem::new()
            .with_dir(&root)
            .with_file(r"D:\Games\Example Game\game.exe", b"MZ")
            .with_file(r"D:\Games\Example Game\unins000.exe", b"MZ....Inno Setup")
            .with_file(r"D:\Games\Example Game\unins000.dat", b"inno dat")
            .with_file(r"D:\Games\Another Game\another.exe", b"MZ")
            .with_file(r"D:\Games\Steam Game\steamgame.exe", b"MZ")
            .with_file(r"D:\Games\Nested Tool\bin\tool.exe", b"MZ")
            .with_file(r"D:\$RECYCLE.BIN\S-1-5\deleted.exe", b"MZ")
            .with_file(r"D:\System Volume Information\meta.exe", b"MZ");

        let mut claimed_game = AppEntry::new("steam:1", "Steam Game", AppSource::Steam);
        claimed_game.install_location = Some(PathBuf::from(r"D:\Games\Steam Game"));

        let scanner = OrphanScanner::with_roots(Arc::new(fs), Vec::new())
            .with_portable_configs(vec![PortableFolderConfig::recursive(root)]);
        let orphans = scanner.discover(&[claimed_game]).unwrap();

        let names: HashSet<&str> = orphans
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        assert_eq!(
            names,
            HashSet::from(["Example Game", "Another Game", "Nested Tool"]),
            "Games container and claimed Steam Game must not be emitted as apps"
        );

        let example = orphans
            .iter()
            .find(|app| app.display_name == "Example Game")
            .unwrap();
        assert_eq!(example.installer_type, InstallerType::InnoSetup);
        assert_eq!(
            example.uninstall_string.as_deref(),
            Some(r#""D:\Games\Example Game\unins000.exe""#)
        );
        assert_eq!(example.local_uninstallers.len(), 1);
        assert!(example.local_uninstallers[0].selected);
        assert!(example.local_uninstallers[0]
            .match_reason
            .contains("unins000.exe"));
        assert!(example.local_uninstallers[0]
            .match_reason
            .contains("unins000.dat"));
    }

    #[test]
    fn recursive_scan_respects_depth_limit_exclusions_and_cancellation() {
        use crate::test_support::InMemoryFileSystem;

        let root = PathBuf::from(r"D:\");
        let fs = Arc::new(
            InMemoryFileSystem::new()
                .with_dir(&root)
                .with_file(r"D:\Games\Shallow\app.exe", b"MZ")
                .with_file(r"D:\Games\Deep\Sub\TooDeep\app.exe", b"MZ")
                .with_file(r"D:\Backups\OldApp\old.exe", b"MZ")
                .with_file(r"D:\Games\Skipped\skip.exe", b"MZ"),
        );

        let config = PortableFolderConfig {
            path: root.clone(),
            include_subfolders: true,
            max_depth: 2,
            exclusions: vec!["Backups".to_owned(), r"Games\Skipped".to_owned()],
        };
        let scanner = OrphanScanner::with_roots(fs.clone(), Vec::new())
            .with_portable_configs(vec![config.clone()]);
        let orphans = scanner.discover(&[]).unwrap();
        let names: Vec<&str> = orphans
            .iter()
            .map(|app| app.display_name.as_str())
            .collect();
        assert_eq!(names, vec!["Shallow"]);

        let cancel = AtomicBool::new(true);
        let cancelled = scanner.discover_cancellable(&[], Some(&cancel));
        assert!(cancelled.is_err());
    }

    #[test]
    fn local_uninstaller_leaves_ambiguous_and_weak_matches_unselected() {
        use crate::heuristics::InstallerHeuristics;
        use crate::test_support::InMemoryFileSystem;

        let root = PathBuf::from(r"D:\Portable");
        let fs = Arc::new(
            InMemoryFileSystem::new()
                .with_dir(&root)
                // Ambiguous: two Inno pairs in the same app folder.
                .with_file(r"D:\Portable\Ambiguous\app.exe", b"MZ")
                .with_file(r"D:\Portable\Ambiguous\unins000.exe", b"MZ....Inno Setup")
                .with_file(r"D:\Portable\Ambiguous\unins000.dat", b"dat0")
                .with_file(r"D:\Portable\Ambiguous\unins001.exe", b"MZ....Inno Setup")
                .with_file(r"D:\Portable\Ambiguous\unins001.dat", b"dat1")
                // Weak fuzzy filename without PE marker.
                .with_file(r"D:\Portable\WeakName\app.exe", b"MZ")
                .with_file(r"D:\Portable\WeakName\custom_uninstaller_helper.exe", b"MZ")
                // Clean single NSIS PE match.
                .with_file(r"D:\Portable\NsisApp\app.exe", b"MZ")
                .with_file(r"D:\Portable\NsisApp\uninstall.exe", b"MZ....NullsoftInst"),
        );

        let scanner = OrphanScanner::with_roots(fs.clone(), Vec::new())
            .with_portable_configs(vec![PortableFolderConfig::shallow(root)]);
        let mut orphans = scanner.discover(&[]).unwrap();
        InstallerHeuristics::new(fs).apply_all(&mut orphans);

        let ambiguous = orphans
            .iter_mut()
            .find(|app| app.display_name == "Ambiguous")
            .unwrap();
        assert_eq!(ambiguous.local_uninstallers.len(), 2);
        assert!(ambiguous.local_uninstallers.iter().all(|c| !c.selected));
        assert!(ambiguous.uninstall_string.is_none());

        // User reviews and selects one candidate manually.
        let chosen = PathBuf::from(r"D:\Portable\Ambiguous\unins001.exe");
        assert!(ambiguous.select_local_uninstaller(Some(&chosen)));
        assert_eq!(
            ambiguous.uninstall_string.as_deref(),
            Some(r"D:\Portable\Ambiguous\unins001.exe")
        );
        assert!(ambiguous
            .local_uninstallers
            .iter()
            .any(|c| c.path == chosen && c.selected));

        // Clearing selection returns it to unselected.
        assert!(ambiguous.select_local_uninstaller(None));
        assert!(ambiguous.uninstall_string.is_none());

        let weak = orphans
            .iter()
            .find(|app| app.display_name == "WeakName")
            .unwrap();
        assert_eq!(weak.local_uninstallers.len(), 1);
        assert!(!weak.local_uninstallers[0].selected);
        assert!(weak.uninstall_string.is_none());

        let nsis = orphans
            .iter()
            .find(|app| app.display_name == "NsisApp")
            .unwrap();
        assert_eq!(nsis.installer_type, InstallerType::Nsis);
        assert_eq!(nsis.local_uninstallers.len(), 1);
        assert!(nsis.local_uninstallers[0].selected);
        assert_eq!(
            nsis.uninstall_string.as_deref(),
            Some(r"D:\Portable\NsisApp\uninstall.exe")
        );
        assert!(nsis
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|cmd| cmd.contains("/S")));
    }
}
