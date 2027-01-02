//! Single source of truth for every path and filename RBU owns on disk.
//!
//! Keep these names and locations in sync with `installer/rbu.iss` and the
//! updater helpers in `rbu-win32`. Cleanup only ever targets these exact,
//! app-owned roots or strict updater prefixes inside the user's temp folder.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::ports::{RegistryHive, RegistryKey, RegistryReader, RegistryView, RegistryWriter};

pub const CONTEXT_MENU_KEY_NAME: &str = "RBUUninstall";
/// Per-user `HKCU\Software\Classes` verb subkeys RBU may own and remove.
pub const CONTEXT_MENU_VERB_PATHS: [&str; 3] = [
    r"*\shell\RBUUninstall",
    r"Directory\shell\RBUUninstall",
    r"lnkfile\shell\RBUUninstall",
];

/// Exact quoted command written by RBU's opt-in HKCU context menu.
pub fn context_menu_command(exe: &Path) -> Option<String> {
    let text = exe.to_str()?;
    let file_name = exe.file_name()?.to_str()?;
    if !exe.is_absolute()
        || !file_name.eq_ignore_ascii_case("rbu-gui.exe")
        || text.contains('"')
        || text.chars().any(char::is_control)
        || exe
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return None;
    }
    Some(format!("\"{text}\" --target-path \"%1\""))
}

/// Whether a stored command is in RBU's exact expected HKCU context-menu form.
pub fn is_rbu_context_menu_command(command: &str) -> bool {
    let Some(rest) = command.strip_prefix('"') else {
        return false;
    };
    let Some((exe, suffix)) = rest.split_once("\" --target-path \"%1\"") else {
        return false;
    };
    if !suffix.is_empty() || exe.contains('"') || exe.chars().any(char::is_control) {
        return false;
    }
    let path = Path::new(exe);
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    path.is_absolute()
        && file_name.eq_ignore_ascii_case("rbu-gui.exe")
        && !path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        && context_menu_command(path).as_deref() == Some(command)
}

/// Compare the complete command, including the installation directory.
pub fn owns_context_menu_command(exe: &Path, command: &str) -> bool {
    is_rbu_context_menu_command(command)
        && context_menu_command(exe).is_some_and(|expected| expected.eq_ignore_ascii_case(command))
}

fn other_installation(registry: &dyn RegistryReader, exe: &Path) -> bool {
    let Some(parent) = exe.parent() else {
        return true;
    };
    for hive in [RegistryHive::Hkcu, RegistryHive::Hklm] {
        for (path, name) in [
            (r"Software\RBU", "OwnedPathEntry"),
            (
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7E2A9C4B-3F6D-4A18-9B57-2D8E6F1C0A93}_is1",
                "InstallLocation",
            ),
        ] {
            let key = RegistryKey::new(hive, RegistryView::Native64, path);
            match registry.try_string_value(&key, name) {
                Ok(Some(dir))
                    if !dir.is_empty()
                        && crate::util::normalize_path_key(Path::new(&dir))
                            != crate::util::normalize_path_key(parent) =>
                {
                    return true
                }
                Err(e) if !matches!(e.code, 2 | 3) => return true,
                _ => {}
            }
        }
    }
    CONTEXT_MENU_VERB_PATHS.iter().any(|verb| {
        let Some(key) = context_menu_verb_key(verb) else {
            return true;
        };
        match registry.try_string_value(&key.child("command"), "") {
            Ok(Some(command)) => !owns_context_menu_command(exe, &command),
            Err(e) => !matches!(e.code, 2 | 3),
            _ => false,
        }
    })
}

/// Remove only RBU's three context-menu verbs whose command still matches
/// RBU's exact quoted format. Returns how many verbs were removed.
pub fn remove_rbu_context_menu_verbs(
    exe: &Path,
    registry: &dyn RegistryReader,
    writer: &dyn RegistryWriter,
) -> Result<usize, String> {
    let mut removed = 0;
    for verb in CONTEXT_MENU_VERB_PATHS {
        let Some(verb_key) = context_menu_verb_key(verb) else {
            continue;
        };
        let command = registry
            .try_string_value(&verb_key.child("command"), "")
            .map_err(|error| error.message)?;
        let Some(command) = command else {
            continue;
        };
        if !owns_context_menu_command(exe, &command) {
            continue;
        }
        writer
            .delete_tree(&verb_key)
            .map_err(|error| error.message)?;
        removed += 1;
    }
    Ok(removed)
}

pub fn context_menu_verb_key(verb: &str) -> Option<RegistryKey> {
    CONTEXT_MENU_VERB_PATHS
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(verb))
        .then(|| {
            RegistryKey::new(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                format!(r"Software\Classes\{verb}"),
            )
        })
}

/// Directory name RBU owns under `%APPDATA%`, `%LOCALAPPDATA%`, and `%TEMP%`.
pub const APP_DIR_NAME: &str = "rbu";
pub const GUI_STATE_FILE: &str = "gui-state.json";
pub const GUI_STATE_TEMP_FILE: &str = "gui-state.json.tmp";
pub const UNINSTALL_HISTORY_FILE: &str = "uninstall-history.json";
pub const UNINSTALL_HISTORY_TEMP_FILE: &str = "uninstall-history.json.tmp";
pub const SIGNATURE_CACHE_FILE: &str = "sig-cache.v2";
pub const STORAGE_CACHE_FILE: &str = "storage-cache.json";
pub const STORAGE_CACHE_TEMP_FILE: &str = "storage-cache.json.tmp";
pub const STAGING_DIR_NAME: &str = "staging";
pub const BACKUPS_DIR_NAME: &str = "backups";
/// `%LOCALAPPDATA%\rbu\quarantine`: unified quarantine batches. Cache-only
/// cleanup never touches it; `All` removes it with the rest of `rbu\` like
/// backups and history.
pub const QUARANTINE_DIR_NAME: &str = "quarantine";
/// `%ProgramData%\RBU-Recovery-v1`: administrator-only recovery storage.
/// It is outside both `self-clean --all` and the per-user `/PURGEDATA` scope;
/// remove a selected machine batch explicitly with
/// `rbu quarantine purge BATCH_ID --machine --yes`.
pub const MACHINE_RECOVERY_DIR_NAME: &str = "RBU-Recovery-v1";
pub const UPDATE_TEMP_PREFIX: &str = "rbu-update-";
pub const UPDATE_APPLY_PREFIX: &str = "apply-";
pub const RESTART_HANDOFF_PREFIX: &str = "restart-";

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// The base `%LOCALAPPDATA%` directory, with the same fallback as `SystemPaths`.
pub fn local_appdata_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(|profile| PathBuf::from(profile).join("AppData").join("Local"))
        })
}

/// The base `%APPDATA%` directory, with the same fallback as `SystemPaths`.
pub fn roaming_appdata_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(|profile| PathBuf::from(profile).join("AppData").join("Roaming"))
        })
}

/// `%TEMP%` as Windows resolves it: `TMP`, then `TEMP`, then `%LOCALAPPDATA%\Temp`.
pub fn temp_dir() -> Option<PathBuf> {
    std::env::var_os("TMP")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("TEMP").filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .or_else(|| local_appdata_dir().map(|base| base.join("Temp")))
}

/// `<base>\rbu` for any `%LOCALAPPDATA%`-style base.
pub fn local_root_in(local_appdata: &Path) -> PathBuf {
    local_appdata.join(APP_DIR_NAME)
}

/// `<base>\rbu` for any `%APPDATA%`-style base.
pub fn roaming_root_in(appdata: &Path) -> PathBuf {
    appdata.join(APP_DIR_NAME)
}

/// `%LOCALAPPDATA%\rbu`, the only per-user root RBU stages files under.
pub fn rbu_local_dir() -> Option<PathBuf> {
    local_appdata_dir().map(|base| local_root_in(&base))
}

/// `%APPDATA%\rbu`, where GUI settings and uninstall history live.
pub fn rbu_roaming_dir() -> Option<PathBuf> {
    roaming_appdata_dir().map(|base| roaming_root_in(&base))
}

/// `%APPDATA%\rbu\gui-state.json`, with the GUI's Local AppData/temp fallback.
pub fn gui_state_path() -> PathBuf {
    roaming_appdata_dir()
        .or_else(local_appdata_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR_NAME)
        .join(GUI_STATE_FILE)
}

/// The uninstall history beside `gui-state.json`.
pub fn uninstall_history_path() -> PathBuf {
    gui_state_path().with_file_name(UNINSTALL_HISTORY_FILE)
}

/// `%APPDATA%\rbu\gui-state.json` for an explicit `%APPDATA%` base.
pub fn gui_state_path_in(appdata: &Path) -> PathBuf {
    roaming_root_in(appdata).join(GUI_STATE_FILE)
}

/// `%APPDATA%\rbu\uninstall-history.json` for an explicit `%APPDATA%` base.
pub fn uninstall_history_path_in(appdata: &Path) -> PathBuf {
    roaming_root_in(appdata).join(UNINSTALL_HISTORY_FILE)
}

/// `%LOCALAPPDATA%\rbu\staging` for an explicit `%LOCALAPPDATA%` base.
pub fn staging_root_in(local_appdata: &Path) -> PathBuf {
    local_root_in(local_appdata).join(STAGING_DIR_NAME)
}

/// `%LOCALAPPDATA%\rbu\staging`, private to this user.
pub fn staging_root() -> Option<PathBuf> {
    rbu_local_dir().map(|root| root.join(STAGING_DIR_NAME))
}

/// `%LOCALAPPDATA%\rbu\backups` for an explicit `%LOCALAPPDATA%` base.
pub fn backups_root_in(local_appdata: &Path) -> PathBuf {
    local_root_in(local_appdata).join(BACKUPS_DIR_NAME)
}

/// `%LOCALAPPDATA%\rbu\quarantine` for an explicit `%LOCALAPPDATA%` base.
pub fn quarantine_root_in(local_appdata: &Path) -> PathBuf {
    local_root_in(local_appdata).join(QUARANTINE_DIR_NAME)
}

/// `%LOCALAPPDATA%\rbu\quarantine`, home of unified quarantine batches.
pub fn quarantine_root() -> Option<PathBuf> {
    rbu_local_dir().map(|root| root.join(QUARANTINE_DIR_NAME))
}

/// `%ProgramData%\RBU-Recovery-v1` for an explicit ProgramData base.
pub fn machine_recovery_root_in(program_data: &Path) -> PathBuf {
    program_data.join(MACHINE_RECOVERY_DIR_NAME)
}

/// `%ProgramData%\RBU-Recovery-v1\<SID>` for an explicit ProgramData base.
pub fn machine_recovery_sid_root_in(program_data: &Path, sid: &str) -> PathBuf {
    machine_recovery_root_in(program_data).join(sid)
}

/// `%LOCALAPPDATA%\rbu\sig-cache.v2` for an explicit `%LOCALAPPDATA%` base.
pub fn signature_cache_path_in(local_appdata: &Path) -> PathBuf {
    local_root_in(local_appdata).join(SIGNATURE_CACHE_FILE)
}

/// `%LOCALAPPDATA%\rbu\sig-cache.v2`, the optional signature cache.
pub fn signature_cache_path() -> Option<PathBuf> {
    rbu_local_dir().map(|root| root.join(SIGNATURE_CACHE_FILE))
}

/// `%LOCALAPPDATA%\rbu\storage-cache.json` for an explicit `%LOCALAPPDATA%` base.
pub fn storage_cache_path_in(local_appdata: &Path) -> PathBuf {
    local_root_in(local_appdata).join(STORAGE_CACHE_FILE)
}

/// `%LOCALAPPDATA%\rbu\storage-cache.json` for the active user.
pub fn storage_cache_path() -> Option<PathBuf> {
    rbu_local_dir().map(|root| root.join(STORAGE_CACHE_FILE))
}

/// Same-directory temp path used by the atomic storage-cache replace.
pub fn storage_cache_temp_path_in(local_appdata: &Path) -> PathBuf {
    local_root_in(local_appdata).join(STORAGE_CACHE_TEMP_FILE)
}

fn has_nonempty_prefix(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|rest| !rest.is_empty() && !rest.contains(['/', '\\']))
}

/// Whether a direct child of RBU's private staging folder is updater-owned.
///
/// Strict prefix match: `rbu-update-old` and `apply-1-abc.ps1` match,
/// `rbu-update`, `apply-`, and `xrbu-update-1` do not.
pub fn is_update_temp_entry(name: &str) -> bool {
    has_nonempty_prefix(name, UPDATE_TEMP_PREFIX) || has_nonempty_prefix(name, UPDATE_APPLY_PREFIX)
}

/// Whether a direct child of the user's temp folder has RBU's legacy updater prefix.
///
/// Only the RBU-specific `rbu-update-` prefix is accepted here. The generic
/// `apply-` prefix is touched only inside RBU's private staging directory.
pub fn is_legacy_update_temp_entry(name: &str) -> bool {
    has_nonempty_prefix(name, UPDATE_TEMP_PREFIX)
}

/// The root pair a cleanup run may inspect, expressed as the two user bases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupRoots {
    pub appdata: PathBuf,
    pub local_appdata: PathBuf,
    pub temp: PathBuf,
}

/// What kind of RBU-owned data a cleanup target represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FootprintCategory {
    RuntimeCache,
    TempUpdater,
    UserData,
}

/// Which lifecycle cleanup the caller requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupMode {
    CacheOnly,
    All,
}

impl CleanupMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::CacheOnly => "cache-only",
            Self::All => "all",
        }
    }
}

/// The outcome for one owned path (or one matching legacy temp entry).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CleanupEntry {
    pub path: PathBuf,
    pub category: FootprintCategory,
    pub existed: bool,
    pub removed: bool,
    pub error: Option<String>,
}

/// Summary of a cleanup run, including a dry-run preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SelfCleanReport {
    pub mode: CleanupMode,
    pub dry_run: bool,
    pub entries: Vec<CleanupEntry>,
    pub removed: usize,
    pub failed: usize,
}

impl SelfCleanReport {
    pub fn has_failures(&self) -> bool {
        self.failed > 0
    }
}

impl CleanupRoots {
    /// Resolve cleanup roots from the current process environment.
    pub fn detect() -> Option<Self> {
        Some(Self {
            appdata: roaming_appdata_dir()?,
            local_appdata: local_appdata_dir()?,
            temp: temp_dir()?,
        })
    }

    /// Remove RBU's runtime caches/temp files, or all of RBU's owned paths.
    ///
    /// A dry run previews the same target list without changing the filesystem.
    pub fn cleanup(&self, mode: CleanupMode, dry_run: bool) -> SelfCleanReport {
        self.cleanup_with_registry(Path::new(""), mode, dry_run, None, None)
    }

    /// Like [`Self::cleanup`], also removing RBU's opt-in HKCU context-menu
    /// verbs in `--all` mode when they still carry RBU's exact command format.
    pub fn cleanup_with_registry(
        &self,
        exe: &Path,
        mode: CleanupMode,
        dry_run: bool,
        registry: Option<&dyn RegistryReader>,
        writer: Option<&dyn RegistryWriter>,
    ) -> SelfCleanReport {
        let roaming_root = roaming_root_in(&self.appdata);
        let local_root = local_root_in(&self.local_appdata);
        let mut entries = Vec::new();

        let shared = registry.is_some_and(|r| other_installation(r, exe));
        match mode {
            mode if shared => {
                entries.push(CleanupEntry {
                    path: local_root,
                    category: FootprintCategory::UserData,
                    existed: true,
                    removed: false,
                    error: Some(
                        "Shared RBU data preserved. Another installation may own it.".into(),
                    ),
                });
                if mode == CleanupMode::All {
                    if let (Some(registry), Some(writer)) = (registry, writer) {
                        clean_context_menu_verbs(exe, registry, writer, dry_run, &mut entries);
                    }
                }
            }
            CleanupMode::CacheOnly => {
                clean_file(
                    &local_root.join("sig-cache.v1"),
                    &local_root,
                    FootprintCategory::RuntimeCache,
                    dry_run,
                    &mut entries,
                );
                clean_file(
                    &signature_cache_path_in(&self.local_appdata),
                    &local_root,
                    FootprintCategory::RuntimeCache,
                    dry_run,
                    &mut entries,
                );
                clean_file(
                    &storage_cache_path_in(&self.local_appdata),
                    &local_root,
                    FootprintCategory::RuntimeCache,
                    dry_run,
                    &mut entries,
                );
                clean_file(
                    &storage_cache_temp_path_in(&self.local_appdata),
                    &local_root,
                    FootprintCategory::RuntimeCache,
                    dry_run,
                    &mut entries,
                );
                clean_file(
                    &roaming_root.join(GUI_STATE_TEMP_FILE),
                    &roaming_root,
                    FootprintCategory::RuntimeCache,
                    dry_run,
                    &mut entries,
                );
                clean_file(
                    &roaming_root.join(UNINSTALL_HISTORY_TEMP_FILE),
                    &roaming_root,
                    FootprintCategory::RuntimeCache,
                    dry_run,
                    &mut entries,
                );
                if !dry_run {
                    // Remove only empty RBU-owned directories; never touch parents.
                    remove_dir_if_empty(&local_root);
                    remove_dir_if_empty(&roaming_root);
                }
            }
            CleanupMode::All => {
                clean_tree(
                    &roaming_root,
                    &roaming_root,
                    FootprintCategory::UserData,
                    dry_run,
                    &mut entries,
                );
                clean_tree(
                    &local_root,
                    &local_root,
                    FootprintCategory::UserData,
                    dry_run,
                    &mut entries,
                );
                if let (Some(registry), Some(writer)) = (registry, writer) {
                    clean_context_menu_verbs(exe, registry, writer, dry_run, &mut entries);
                }
            }
        }

        let removed = entries.iter().filter(|entry| entry.removed).count();
        let failed = entries.iter().filter(|entry| entry.error.is_some()).count();
        SelfCleanReport {
            mode,
            dry_run,
            entries,
            removed,
            failed,
        }
    }
}

/// Remove only exact RBU-owned context-menu verbs whose command still matches
/// RBU's expected quoted format. Parent `shell`, `*`, `Directory`, `lnkfile`
/// and unrelated subkeys are never touched.
fn clean_context_menu_verbs(
    exe: &Path,
    registry: &dyn RegistryReader,
    writer: &dyn RegistryWriter,
    dry_run: bool,
    entries: &mut Vec<CleanupEntry>,
) {
    for verb in CONTEXT_MENU_VERB_PATHS {
        let Some(verb_key) = context_menu_verb_key(verb) else {
            continue;
        };
        let command_key = verb_key.child("command");
        let command = match registry.try_string_value(&command_key, "") {
            Ok(Some(command)) => command,
            Ok(None) => continue,
            Err(_) => continue,
        };
        if !owns_context_menu_command(exe, &command) {
            continue;
        }
        let display = PathBuf::from(format!(r"HKCU\Software\Classes\{verb}"));
        let result = if dry_run {
            Ok(())
        } else {
            writer.delete_tree(&verb_key).map_err(|error| error.message)
        };
        entries.push(CleanupEntry {
            path: display,
            category: FootprintCategory::UserData,
            existed: true,
            removed: !dry_run && result.is_ok(),
            error: result.err(),
        });
    }
}

fn clean_file(
    path: &Path,
    owner_root: &Path,
    category: FootprintCategory,
    dry_run: bool,
    entries: &mut Vec<CleanupEntry>,
) {
    if !is_within_owned(path, owner_root) {
        entries.push(CleanupEntry {
            path: path.to_path_buf(),
            category,
            existed: false,
            removed: false,
            error: Some("refusing a path outside RBU's owned directory".into()),
        });
        return;
    }
    if !owner_root_is_plain(owner_root) {
        entries.push(CleanupEntry {
            path: path.to_path_buf(),
            category,
            existed: false,
            removed: false,
            error: Some("refusing cleanup through a reparse point".into()),
        });
        return;
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            entries.push(CleanupEntry {
                path: path.to_path_buf(),
                category,
                existed: false,
                removed: false,
                error: None,
            });
        }
        Err(error) => {
            entries.push(CleanupEntry {
                path: path.to_path_buf(),
                category,
                existed: true,
                removed: false,
                error: Some(error.to_string()),
            });
        }
        Ok(metadata) => {
            if metadata.is_dir() || is_reparse_point(&metadata) {
                entries.push(CleanupEntry {
                    path: path.to_path_buf(),
                    category,
                    existed: true,
                    removed: false,
                    error: Some("refusing a directory or reparse point at a file path".into()),
                });
                return;
            }
            let result = if dry_run {
                Ok(())
            } else {
                fs::remove_file(path)
            };
            entries.push(CleanupEntry {
                path: path.to_path_buf(),
                category,
                existed: true,
                removed: !dry_run && result.is_ok(),
                error: result.err().map(|error| error.to_string()),
            });
        }
    }
}

fn clean_tree(
    path: &Path,
    owner_root: &Path,
    category: FootprintCategory,
    dry_run: bool,
    entries: &mut Vec<CleanupEntry>,
) {
    if !is_within_owned(path, owner_root) {
        entries.push(CleanupEntry {
            path: path.to_path_buf(),
            category,
            existed: false,
            removed: false,
            error: Some("refusing a path outside RBU's owned directory".into()),
        });
        return;
    }
    if !owner_root_is_plain(owner_root) {
        entries.push(CleanupEntry {
            path: path.to_path_buf(),
            category,
            existed: false,
            removed: false,
            error: Some("refusing cleanup through a reparse point".into()),
        });
        return;
    }
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            entries.push(CleanupEntry {
                path: path.to_path_buf(),
                category,
                existed: false,
                removed: false,
                error: None,
            });
        }
        Err(error) => {
            entries.push(CleanupEntry {
                path: path.to_path_buf(),
                category,
                existed: true,
                removed: false,
                error: Some(error.to_string()),
            });
        }
        Ok(metadata) => {
            if !metadata.is_dir() || is_reparse_point(&metadata) {
                entries.push(CleanupEntry {
                    path: path.to_path_buf(),
                    category,
                    existed: true,
                    removed: false,
                    error: Some("refusing a non-directory or reparse point at a tree path".into()),
                });
                return;
            }
            let result = if dry_run { Ok(()) } else { remove_tree(path) };
            entries.push(CleanupEntry {
                path: path.to_path_buf(),
                category,
                existed: true,
                removed: !dry_run && result.is_ok(),
                error: result.err().map(|error| error.to_string()),
            });
        }
    }
}

fn is_within_owned(path: &Path, owner_root: &Path) -> bool {
    path.is_absolute()
        && owner_root.is_absolute()
        && path.starts_with(owner_root)
        && !path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
}

fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// Refuse cleanup when the owned root or any existing ancestor is a reparse
/// point, so a junctioned `rbu` directory cannot redirect deletion elsewhere.
fn owner_root_is_plain(owner_root: &Path) -> bool {
    owner_root.ancestors().all(|candidate| {
        if candidate.as_os_str().is_empty() {
            return true;
        }
        match fs::symlink_metadata(candidate) {
            Ok(metadata) => metadata.is_dir() && !is_reparse_point(&metadata),
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            Err(_) => false,
        }
    })
}

/// Recursively remove `path`, refusing to descend into symlinks or junctions.
fn remove_tree(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if is_reparse_point(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing to traverse a symlink or junction",
        ));
    }
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a directory",
        ));
    }
    // Only the updater can establish that a session was abandoned.
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(is_update_temp_entry)
    {
        return Err(io::Error::other("update staging reserved for the updater"));
    }
    let mut reserved_updater_entry = false;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        if child
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_update_temp_entry)
        {
            reserved_updater_entry = true;
            continue;
        }
        let child_metadata = fs::symlink_metadata(&child)?;
        if is_reparse_point(&child_metadata) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("refusing to traverse a reparse point: {}", child.display()),
            ));
        }
        if child_metadata.is_dir() {
            match remove_tree(&child) {
                Ok(()) => {}
                Err(error) if error.to_string().contains("update staging reserved") => {
                    reserved_updater_entry = true;
                }
                Err(error) => return Err(error),
            }
        } else if child_metadata.is_file() {
            fs::remove_file(&child)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsupported filesystem entry",
            ));
        }
    }
    if reserved_updater_entry {
        return Err(io::Error::other("update staging reserved for the updater"));
    }
    fs::remove_dir(path)
}

/// `remove_dir` only succeeds when the directory is empty.
fn remove_dir_if_empty(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if metadata.is_dir() && !is_reparse_point(&metadata) {
        let _ = fs::remove_dir(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Roots {
        _dir: tempfile::TempDir,
        roots: CleanupRoots,
    }

    fn roots() -> Roots {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        let roots = CleanupRoots {
            appdata: base.join("Roaming"),
            local_appdata: base.join("Local"),
            temp: base.join("Temp"),
        };
        fs::create_dir_all(&roots.appdata).unwrap();
        fs::create_dir_all(&roots.local_appdata).unwrap();
        fs::create_dir_all(&roots.temp).unwrap();
        Roots { _dir: dir, roots }
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn entry_for<'a>(report: &'a SelfCleanReport, path: &Path) -> &'a CleanupEntry {
        report
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .unwrap_or_else(|| panic!("missing entry for {}", path.display()))
    }

    #[test]
    fn owned_paths_match_the_installer_contract() {
        let appdata = Path::new(r"C:\Users\ana\AppData\Roaming");
        let local = Path::new(r"C:\Users\ana\AppData\Local");
        assert_eq!(
            gui_state_path_in(appdata),
            Path::new(r"C:\Users\ana\AppData\Roaming\rbu\gui-state.json")
        );
        assert_eq!(
            uninstall_history_path_in(appdata),
            Path::new(r"C:\Users\ana\AppData\Roaming\rbu\uninstall-history.json")
        );
        assert_eq!(
            staging_root_in(local),
            Path::new(r"C:\Users\ana\AppData\Local\rbu\staging")
        );
        assert_eq!(
            backups_root_in(local),
            Path::new(r"C:\Users\ana\AppData\Local\rbu\backups")
        );
        assert_eq!(
            quarantine_root_in(local),
            Path::new(r"C:\Users\ana\AppData\Local\rbu\quarantine")
        );
        assert_eq!(
            signature_cache_path_in(local),
            Path::new(r"C:\Users\ana\AppData\Local\rbu\sig-cache.v2")
        );
        assert_eq!(
            storage_cache_path_in(local),
            Path::new(r"C:\Users\ana\AppData\Local\rbu\storage-cache.json")
        );
        assert_eq!(
            storage_cache_temp_path_in(local),
            Path::new(r"C:\Users\ana\AppData\Local\rbu\storage-cache.json.tmp")
        );
    }

    #[test]
    fn updater_prefixes_are_strict() {
        for name in [
            "rbu-update-0.4.0",
            "rbu-update-apply-1234.ps1",
            "apply-1234-abcd.ps1",
        ] {
            assert!(is_update_temp_entry(name), "rejected {name:?}");
        }
        for name in [
            "rbu-update-",
            "rbu-update",
            "xrbu-update-1",
            "apply-",
            "rbu-restart-1.json",
            "unrelated.tmp",
            "",
        ] {
            assert!(!is_update_temp_entry(name), "accepted {name:?}");
        }
        assert!(is_legacy_update_temp_entry("rbu-update-old"));
        assert!(!is_legacy_update_temp_entry("apply-1234-abcd.ps1"));
        assert!(!is_legacy_update_temp_entry("rbu-update-"));
    }

    #[test]
    fn machine_recovery_root_stays_outside_per_user_self_clean_scope() {
        let program_data = Path::new(r"C:\ProgramData");
        assert_eq!(
            machine_recovery_root_in(program_data),
            Path::new(r"C:\ProgramData\RBU-Recovery-v1")
        );
        assert_eq!(
            machine_recovery_sid_root_in(program_data, "S-1-5-21-1"),
            Path::new(r"C:\ProgramData\RBU-Recovery-v1\S-1-5-21-1")
        );
        let roots = roots();
        let report = roots.roots.cleanup(CleanupMode::All, true);
        assert!(
            report
                .entries
                .iter()
                .all(|entry| !entry.path.to_string_lossy().contains("RBU-Recovery")),
            "per-user self-clean must never target the machine recovery store"
        );
    }

    #[test]
    fn cache_only_cleanup_keeps_user_data_and_unrelated_files() {
        let roots = roots();
        let local_rbu = local_root_in(&roots.roots.local_appdata);
        let roaming_rbu = roaming_root_in(&roots.roots.appdata);
        let staging = staging_root_in(&roots.roots.local_appdata);
        let sig_cache = signature_cache_path_in(&roots.roots.local_appdata);
        let storage_cache = storage_cache_path_in(&roots.roots.local_appdata);
        let storage_cache_tmp = storage_cache_temp_path_in(&roots.roots.local_appdata);
        let backup = backups_root_in(&roots.roots.local_appdata)
            .join("dead-1")
            .join("key.reg");
        let startup_backup = local_root_in(&roots.roots.local_appdata)
            .join("startup-backups")
            .join("startup.reg");
        let state = gui_state_path_in(&roots.roots.appdata);
        let history = uninstall_history_path_in(&roots.roots.appdata);
        let state_tmp = roaming_rbu.join(GUI_STATE_TEMP_FILE);
        let history_tmp = roaming_rbu.join(UNINSTALL_HISTORY_TEMP_FILE);
        let legacy = roots.roots.temp.join("rbu-update-old");
        let helper = staging.join("apply-1-abc.ps1");
        let staged = staging.join("rbu-update-1").join("payload.exe");
        let unrelated_temp = roots.roots.temp.join("keep.txt");
        let unrelated_local = roots.roots.local_appdata.join("keep.txt");

        write(&sig_cache, "cache");
        write(&storage_cache, "{}");
        write(&storage_cache_tmp, "tmp");
        write(&helper, "helper");
        write(&staged, "payload");
        write(&backup, "backup");
        write(&startup_backup, "startup backup");
        write(&state, "state");
        write(&history, "history");
        write(&state_tmp, "tmp");
        write(&history_tmp, "tmp");
        write(&legacy.join("payload"), "payload");
        write(&unrelated_temp, "keep");
        write(&unrelated_local, "keep");

        let report = roots.roots.cleanup(CleanupMode::CacheOnly, false);

        assert_eq!(report.failed, 0, "{report:?}");
        assert!(!sig_cache.exists());
        assert!(!storage_cache.exists());
        assert!(!storage_cache_tmp.exists());
        assert!(helper.exists() && staged.exists());
        assert!(legacy.exists());
        assert!(!state_tmp.exists());
        assert!(!history_tmp.exists());
        assert!(backup.exists(), "backups are user data");
        assert!(startup_backup.exists(), "startup backups are user data");
        assert!(state.exists(), "settings are user data");
        assert!(history.exists(), "history is user data");
        assert!(unrelated_temp.exists());
        assert!(unrelated_local.exists());
        assert!(roots.roots.temp.exists());
        assert!(roots.roots.local_appdata.exists());
        assert!(roots.roots.appdata.exists());
        assert!(local_rbu.exists(), "backups keep the local root alive");
        assert!(roaming_rbu.exists(), "config keeps the roaming root alive");
    }

    #[test]
    fn cache_only_cleanup_removes_empty_owned_roots_but_never_parents() {
        let roots = roots();
        let local_rbu = local_root_in(&roots.roots.local_appdata);
        let roaming_rbu = roaming_root_in(&roots.roots.appdata);
        write(
            &signature_cache_path_in(&roots.roots.local_appdata),
            "cache",
        );
        write(&storage_cache_path_in(&roots.roots.local_appdata), "{}");
        write(&roaming_rbu.join(GUI_STATE_TEMP_FILE), "tmp");

        let report = roots.roots.cleanup(CleanupMode::CacheOnly, false);

        assert_eq!(report.failed, 0, "{report:?}");
        assert!(!local_rbu.exists());
        assert!(!roaming_rbu.exists());
        assert!(roots.roots.local_appdata.exists(), "parent must survive");
        assert!(roots.roots.appdata.exists(), "parent must survive");
    }

    #[test]
    fn all_cleanup_preserves_unverified_temp_entries() {
        let roots = roots();
        let roaming_rbu = roaming_root_in(&roots.roots.appdata);
        let local_rbu = local_root_in(&roots.roots.local_appdata);
        let roaming_keep = roots.roots.appdata.join("keep.txt");
        let local_keep = roots.roots.local_appdata.join("keep.txt");
        let temp_keep = roots.roots.temp.join("keep.txt");
        let temp_rbu_keep = roots.roots.temp.join("rbu");
        write(&gui_state_path_in(&roots.roots.appdata), "state");
        write(&uninstall_history_path_in(&roots.roots.appdata), "history");
        write(
            &backups_root_in(&roots.roots.local_appdata).join("a.reg"),
            "reg",
        );
        write(
            &staging_root_in(&roots.roots.local_appdata).join("restart-1.json"),
            "{}",
        );
        write(
            &quarantine_root_in(&roots.roots.local_appdata)
                .join("20261230T155021Z-0123456789abcdef")
                .join("files")
                .join("file-0001-item.bin"),
            "payload",
        );
        write(&storage_cache_path_in(&roots.roots.local_appdata), "{}");
        write(
            &roots.roots.temp.join("rbu-update-1").join("payload.exe"),
            "payload",
        );
        write(
            &roots.roots.temp.join("rbu-update-").join("empty-suffix"),
            "keep",
        );
        write(&roots.roots.temp.join("apply-1-abc.ps1"), "keep");
        write(&temp_rbu_keep.join("keep.txt"), "keep");
        write(&roaming_keep, "keep");
        write(&local_keep, "keep");
        write(&temp_keep, "keep");

        let report = roots.roots.cleanup(CleanupMode::All, false);

        assert_eq!(report.failed, 0, "{report:?}");
        assert!(!roaming_rbu.exists());
        assert!(!local_rbu.exists());
        assert!(!quarantine_root_in(&roots.roots.local_appdata).exists());
        assert!(roots.roots.temp.join("rbu-update-1").exists());
        assert!(roots.roots.temp.join("rbu-update-").exists());
        assert!(roots.roots.temp.join("apply-1-abc.ps1").exists());
        assert!(roaming_keep.exists());
        assert!(local_keep.exists());
        assert!(temp_keep.exists());
        assert!(temp_rbu_keep.exists());
        assert!(roots.roots.appdata.exists(), "parent must survive");
        assert!(roots.roots.local_appdata.exists(), "parent must survive");
        assert!(roots.roots.temp.exists(), "parent must survive");
    }

    #[test]
    fn cache_only_cleanup_never_removes_quarantine_batches() {
        let roots = roots();
        let payload = quarantine_root_in(&roots.roots.local_appdata)
            .join("20261230T155021Z-0123456789abcdef")
            .join("files")
            .join("file-0001-item.bin");
        write(&payload, "payload");

        let dry_run = roots.roots.cleanup(CleanupMode::CacheOnly, true);
        assert_eq!(dry_run.failed, 0, "{dry_run:?}");
        assert!(dry_run.entries.iter().all(|entry| !entry
            .path
            .starts_with(quarantine_root_in(&roots.roots.local_appdata))));
        assert!(payload.exists());

        let report = roots.roots.cleanup(CleanupMode::CacheOnly, false);
        assert_eq!(report.failed, 0, "{report:?}");
        assert!(payload.exists(), "cache-only cleanup must keep quarantine");
    }

    #[test]
    fn all_cleanup_dry_run_previews_the_quarantine_root() {
        let roots = roots();
        let local_rbu = local_root_in(&roots.roots.local_appdata);
        let payload = quarantine_root_in(&roots.roots.local_appdata)
            .join("20261230T155021Z-0123456789abcdef")
            .join("files")
            .join("file-0001-item.bin");
        write(&payload, "payload");

        let report = roots.roots.cleanup(CleanupMode::All, true);
        assert_eq!(report.failed, 0, "{report:?}");
        assert!(entry_for(&report, &local_rbu).existed);
        assert!(!entry_for(&report, &local_rbu).removed);
        assert!(payload.exists(), "dry run must not delete anything");
    }

    #[cfg(windows)]
    #[test]
    fn cleanup_refuses_a_junctioned_rbu_root() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("Local");
        let appdata = dir.path().join("Roaming");
        let temp = dir.path().join("Temp");
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&appdata).unwrap();
        fs::create_dir_all(&temp).unwrap();
        let target = dir.path().join("Outside");
        fs::create_dir_all(&target).unwrap();
        let cache = target.join(STORAGE_CACHE_FILE);
        write(&cache, "{}");
        let rbu = local.join(APP_DIR_NAME);
        let status = std::process::Command::new("cmd")
            .current_dir(&local)
            .args(["/D", "/C", "mklink", "/J", "rbu", target.to_str().unwrap()])
            .status()
            .unwrap();
        assert!(status.success(), "junction creation failed");
        assert!(rbu.exists());
        let roots = CleanupRoots {
            appdata,
            local_appdata: local,
            temp,
        };
        let report = roots.cleanup(CleanupMode::CacheOnly, false);
        assert!(report.failed > 0, "cache cleanup must refuse the junction");
        assert!(cache.exists(), "the junction target must be untouched");
    }

    #[test]
    fn dry_run_lists_existing_targets_without_deleting_anything() {
        let roots = roots();
        let state = gui_state_path_in(&roots.roots.appdata);
        let cache = signature_cache_path_in(&roots.roots.local_appdata);
        let legacy = roots.roots.temp.join("rbu-update-old");
        write(&state, "state");
        write(&cache, "cache");
        write(&legacy.join("payload"), "payload");

        let report = roots.roots.cleanup(CleanupMode::All, true);

        assert!(report.dry_run);
        assert_eq!(report.removed, 0);
        assert_eq!(report.failed, 0);
        assert!(entry_for(&report, &roaming_root_in(&roots.roots.appdata)).existed);
        assert!(entry_for(&report, &local_root_in(&roots.roots.local_appdata)).existed);
        assert!(!report.entries.iter().any(|e| e.path == legacy));
        assert!(state.exists());
        assert!(cache.exists());
        assert!(legacy.exists());
    }

    #[test]
    fn containment_rejects_parents_siblings_and_parent_components() {
        let root = Path::new(r"C:\Users\ana\AppData\Roaming\rbu");
        assert!(is_within_owned(root, root));
        assert!(is_within_owned(&root.join("gui-state.json"), root));
        assert!(!is_within_owned(
            Path::new(r"C:\Users\ana\AppData\Roaming"),
            root
        ));
        assert!(!is_within_owned(
            Path::new(r"C:\Users\ana\AppData\Roaming\rbu-evil"),
            root
        ));
        assert!(!is_within_owned(&root.join("..").join("keep.txt"), root));
        assert!(!is_within_owned(
            Path::new(r"relative\gui-state.json"),
            root
        ));
    }

    #[test]
    fn cleanup_refuses_an_out_of_tree_target() {
        let dir = tempfile::tempdir().unwrap();
        let owned = dir.path().join("rbu");
        let outside = dir.path().join("outside.txt");
        fs::create_dir_all(&owned).unwrap();
        fs::write(&outside, "keep").unwrap();
        let mut entries = Vec::new();

        clean_file(
            &outside,
            &owned,
            FootprintCategory::UserData,
            false,
            &mut entries,
        );

        assert_eq!(entries.len(), 1);
        assert!(entries[0].error.is_some());
        assert!(outside.exists());
    }

    #[test]
    fn context_menu_command_requires_quoted_absolute_rbu_gui() {
        let exe = Path::new(r"C:\Program Files\RBU\rbu-gui.exe");
        let command = context_menu_command(exe).unwrap();
        assert_eq!(
            command,
            r#""C:\Program Files\RBU\rbu-gui.exe" --target-path "%1""#
        );
        assert!(is_rbu_context_menu_command(&command));
        assert!(context_menu_command(Path::new("rbu-gui.exe")).is_none());
        assert!(context_menu_command(Path::new(r"C:\RBU\other.exe")).is_none());
        assert!(context_menu_command(Path::new(r"C:\RBU\a\..\rbu-gui.exe")).is_none());
        assert!(!is_rbu_context_menu_command("cmd.exe /c calc"));
        assert!(!is_rbu_context_menu_command(r#""C:\RBU\rbu-gui.exe" %1"#));
    }

    #[test]
    fn self_clean_all_removes_only_rbu_owned_context_menu_verbs() {
        use crate::ports::{RegistryError, RegistryWriter};
        use crate::test_support::{string_value, MockRegistry};

        #[derive(Default)]
        struct RecordingWriter(std::sync::Mutex<Vec<RegistryKey>>);
        impl RegistryWriter for RecordingWriter {
            fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
                self.0.lock().unwrap().push(key.clone());
                Ok(())
            }
        }

        let owned = r"C:\RBU\rbu-gui.exe";
        let owned_command = format!("\"{owned}\" --target-path \"%1\"");
        let owned_key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Classes\*\shell\RBUUninstall\command",
        );
        let mismatched_key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Classes\Directory\shell\RBUUninstall\command",
        );
        let unrelated_key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Other\RBUUninstall\command",
        );
        let registry = MockRegistry::new()
            .with_key(owned_key, vec![string_value("", &owned_command)])
            .with_key(
                mismatched_key.clone(),
                vec![string_value(
                    "",
                    r#""C:\Other\rbu-gui.exe" --target-path "%1""#,
                )],
            )
            .with_key(unrelated_key, vec![string_value("", &owned_command)]);
        let roots = roots();
        let writer = RecordingWriter::default();
        let saved = gui_state_path_in(&roots.roots.appdata);
        let backup = backups_root_in(&roots.roots.local_appdata).join("other.reg");
        write(&saved, "other");
        write(&backup, "backup");
        let dry = roots.roots.cleanup_with_registry(
            Path::new(owned),
            CleanupMode::All,
            true,
            Some(&registry),
            Some(&writer),
        );
        assert!(
            writer.0.lock().unwrap().is_empty(),
            "dry run must not delete"
        );
        assert!(dry.entries.iter().any(|entry| {
            entry.existed
                && !entry.removed
                && entry
                    .path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(r"HKCU\Software\Classes\*\shell\RBUUninstall")
        }));

        let report = roots.roots.cleanup_with_registry(
            Path::new(owned),
            CleanupMode::All,
            false,
            Some(&registry),
            Some(&writer),
        );
        assert!(saved.exists() && backup.exists());
        assert!(report.has_failures());
        let deleted = writer.0.lock().unwrap();
        assert_eq!(
            deleted.len(),
            1,
            "only the RBU-owned verb may be deleted: {deleted:?}"
        );
        assert_eq!(deleted[0].path, r"Software\Classes\*\shell\RBUUninstall");
        assert!(deleted[0].path.ends_with("RBUUninstall"));
        assert!(!deleted[0].path.to_lowercase().ends_with("\\shell"));
        assert!(!deleted[0].path.to_lowercase().ends_with("\\*"));
        let removed_entry = report
            .entries
            .iter()
            .find(|entry| {
                entry
                    .path
                    .to_string_lossy()
                    .contains(r"Software\Classes\*\shell\RBUUninstall")
            })
            .expect("owned context menu entry reported");
        assert!(removed_entry.removed);
    }
}
