//! Windows startup entries: Run/RunOnce registry values, Startup folders, and
//! logon/boot/registration scheduled tasks.

mod backup;
mod folder;
mod registry;
pub(crate) use registry::expected_startup_key;
mod targets;
mod tasks;

use std::fs;
use std::io::Read as _;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

use rbu_core::junk::VerifiedBackupFile;
use rbu_core::quarantine::{
    validate_windows_absolute_path, CapturedStartupFile, PlatformRestoreError, RestoreErrorReason,
    StartupCapture,
};
use rbu_core::{
    StartupEntry, StartupError, StartupListing, StartupScope, StartupStore, SystemPaths,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_DELETE, FILE_SHARE_READ,
};

pub use folder::startup_file;
use folder::StartupFolders;
use registry::RegistryStartup;
pub use targets::package_family;
pub(crate) use tasks::format_sid;
use tasks::TaskStartup;
pub use tasks::{current_user_sid, task_references, Win32TaskFolders};

fn local_file_exists(path: &Path) -> Option<bool> {
    use crate::local_file::{resolve_local_file, LocalFile};
    Some(resolve_local_file(path, 8)? != LocalFile::Missing)
}

/// Access errors and non-local paths do not prove a startup target is absent.
pub fn confirmed_missing(path: &Path) -> bool {
    local_file_exists(path) == Some(false)
}

pub(crate) const STARTUP_SCOPE_PRIVILEGE_ERROR: &str =
    "Delete machine startup entries as administrator and user entries without elevation.";

fn scope_privilege_matches(scope: StartupScope, elevated: bool) -> bool {
    elevated == (scope == StartupScope::Machine)
}

/// Machine startup entries (HKLM Run keys, common Startup folder and machine
/// tasks) require elevation; user entries must be handled without elevation.
/// Preview and execution both call this check.
pub(crate) fn check_scope_privilege(scope: StartupScope) -> Result<(), String> {
    if scope_privilege_matches(scope, crate::recovery::elevated()) {
        Ok(())
    } else {
        Err(STARTUP_SCOPE_PRIVILEGE_ERROR.into())
    }
}

/// Re-evaluate the target after its startup entry is gone. A new
/// version can have a different path but still register the same family.
pub fn missing_launcher_target(entry: &StartupEntry) -> Option<PathBuf> {
    let launcher = entry.launch_path.as_ref()?.to_str()?;
    if entry.scope != StartupScope::User {
        return None;
    }
    let command = rbu_core::util::expand_env_vars(&entry.command);
    let arguments = command
        .trim_start()
        .trim_start_matches('"')
        .strip_prefix(launcher)?
        .trim_start_matches('"')
        .trim_start();
    let mut check = entry.clone();
    check.launch_path = None;
    check.missing_target = None;
    targets::resolve_task(&mut check, launcher, "", arguments);
    targets::check_package(&mut check, targets::package_installed);
    check.launch_path?;
    check.missing_target
}

pub struct Win32StartupStore {
    backup_root: Option<PathBuf>,
    registry: RegistryStartup,
    folders: StartupFolders,
    tasks: TaskStartup,
}

impl Win32StartupStore {
    pub fn new(paths: &SystemPaths) -> Self {
        Self {
            backup_root: paths
                .local_appdata
                .as_ref()
                .map(|dir| dir.join("rbu").join("startup-backups")),
            registry: RegistryStartup::new(),
            folders: StartupFolders::new(paths),
            tasks: TaskStartup::new(),
        }
    }
}

impl StartupStore for Win32StartupStore {
    fn entries(&self) -> StartupListing {
        let mut listing = merge([
            self.registry.entries(),
            self.folders.entries(),
            self.tasks.entries(),
        ]);
        for entry in &mut listing.entries {
            if matches!(
                entry.source,
                rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce
            ) {
                targets::resolve_command(entry);
                if entry.launch_path.is_some() {
                    entry.missing_target = missing_launcher_target(entry);
                    continue;
                }
            }
            targets::check_package(entry, targets::package_installed);
        }
        listing
    }

    fn set_enabled(&self, entry: &StartupEntry, enabled: bool) -> Result<(), StartupError> {
        match entry.source {
            rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce => {
                self.registry.set_enabled(entry, enabled)
            }
            rbu_core::StartupSource::StartupFolder => self.folders.set_enabled(entry, enabled),
            rbu_core::StartupSource::ScheduledTask => self.tasks.set_enabled(entry, enabled),
        }
    }

    fn validate_delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        check_scope_privilege(entry.scope).map_err(|message| StartupError::new(0, message))?;
        match entry.source {
            rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce => {
                self.registry.validate(entry)
            }
            rbu_core::StartupSource::StartupFolder => self.folders.validate(entry),
            rbu_core::StartupSource::ScheduledTask => self.tasks.validate(entry),
        }
    }

    fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        let root = self
            .backup_root
            .as_deref()
            .ok_or_else(|| StartupError::new(0, "Startup backup directory is unavailable."))?;
        match entry.source {
            rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce => {
                self.registry.delete(entry, root)
            }
            rbu_core::StartupSource::StartupFolder => self.folders.delete(entry, root),
            rbu_core::StartupSource::ScheduledTask => self.tasks.delete(entry, root),
        }
    }
}

/// Capture one startup entry into `dest_dir` (an existing empty directory
/// under a quarantine batch's `startup/` folder) using the same recovery
/// formats as `Win32StartupStore::delete`: `entry.reg` / `item.bin` /
/// `task.xml` plus `entry.txt`. The entry itself is not deleted and no saved
/// command or XML is executed.
pub fn capture_startup_artifact(
    paths: &SystemPaths,
    entry: &StartupEntry,
    dest_dir: &Path,
) -> Result<StartupCapture, String> {
    check_scope_privilege(entry.scope)?;
    let metadata = fs::symlink_metadata(dest_dir)
        .map_err(|error| format!("startup capture directory is unavailable: {error}"))?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err("startup capture directory is not a plain directory".into());
    }
    match entry.source {
        rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce => RegistryStartup::new()
            .capture(entry, dest_dir)
            .map_err(|error| error.message)?,
        rbu_core::StartupSource::StartupFolder => StartupFolders::new(paths)
            .capture(entry, dest_dir)
            .map_err(|error| error.message)?,
        rbu_core::StartupSource::ScheduledTask => TaskStartup::new()
            .capture(entry, dest_dir)
            .map_err(|error| error.message)?,
    }
    let original_path = if entry.source == rbu_core::StartupSource::StartupFolder {
        Some(
            startup_file(entry)
                .to_str()
                .ok_or_else(|| "startup item path is not valid Unicode".to_string())?
                .to_string(),
        )
    } else {
        None
    };
    let registry_view = if matches!(
        entry.source,
        rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce
    ) {
        Some(
            registry_view_for(&entry.location)
                .ok_or_else(|| format!("unknown startup registry location: {}", entry.location))?,
        )
    } else {
        None
    };
    let mut files = Vec::new();
    for item in fs::read_dir(dest_dir).map_err(|error| error.to_string())? {
        let item = item.map_err(|error| error.to_string())?;
        let path = item.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err("startup capture produced a non-plain file".into());
        }
        let bytes = fs::read(&path).map_err(|error| error.to_string())?;
        files.push(CapturedStartupFile {
            file: item.file_name().to_string_lossy().into_owned(),
            bytes: bytes.len() as u64,
            sha256: rbu_core::update::sha256_bytes(&bytes),
        });
    }
    files.sort_by(|left, right| left.file.cmp(&right.file));
    Ok(StartupCapture {
        files,
        original_path,
        registry_view,
    })
}

fn registry_view_for(location: &str) -> Option<u32> {
    if location.starts_with("HKLM32\\") || location.starts_with("HKCU32\\") {
        Some(32)
    } else if location.starts_with("HKLM64\\") || location.starts_with("HKCU64\\") {
        Some(64)
    } else {
        None
    }
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

fn reject_reparse_ancestors(path: &Path) -> Result<(), PlatformRestoreError> {
    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) => {
                if is_reparse(&metadata) {
                    return Err(PlatformRestoreError::new(
                        RestoreErrorReason::RefusedReparse,
                        format!("refusing reparse ancestor: {}", ancestor.display()),
                    ));
                }
                if !metadata.is_dir() {
                    return Err(PlatformRestoreError::new(
                        RestoreErrorReason::UnsafePath,
                        format!("ancestor is not a directory: {}", ancestor.display()),
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(PlatformRestoreError::new(
                    RestoreErrorReason::SourceMissing,
                    format!("ancestor is missing: {}", ancestor.display()),
                ))
            }
            Err(error) => {
                return Err(PlatformRestoreError::new(
                    RestoreErrorReason::Io,
                    error.to_string(),
                ))
            }
        }
    }
    Ok(())
}

/// Restore a Startup folder artifact to `original_path`, limited to the two
/// Startup roots for this user/machine. Destination creation is `create_new`
/// (no overwrite); parents must be plain, existing directories with no reparse
/// point. A destination already holding identical bytes is a successful no-op.
pub fn restore_startup_folder_artifact(
    paths: &SystemPaths,
    file: &VerifiedBackupFile,
    original_path: &Path,
) -> Result<(), PlatformRestoreError> {
    let allowed: Vec<&Path> = if crate::recovery::elevated() {
        let common = paths.startup_common.as_deref().ok_or_else(|| {
            PlatformRestoreError::new(
                RestoreErrorReason::UnsafePath,
                "machine Startup folder is unavailable",
            )
        })?;
        if !crate::permissions::protected_chain(common) {
            return Err(PlatformRestoreError::new(
                RestoreErrorReason::UnsafePath,
                "machine Startup folder is not protected against untrusted writers",
            ));
        }
        vec![common]
    } else {
        [paths.startup_user.as_deref()]
            .into_iter()
            .flatten()
            .collect()
    };
    restore_startup_folder_in(file, original_path, &allowed)
}

pub(crate) fn restore_startup_folder_in(
    file: &VerifiedBackupFile,
    original_path: &Path,
    allowed_roots: &[&Path],
) -> Result<(), PlatformRestoreError> {
    let Some(parent) = original_path.parent() else {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::UnsafePath,
            "startup path has no parent",
        ));
    };
    let original_str = original_path.to_str().ok_or_else(|| {
        PlatformRestoreError::new(
            RestoreErrorReason::UnsafePath,
            "startup path is not valid Unicode",
        )
    })?;
    validate_windows_absolute_path(original_str).map_err(|error| {
        PlatformRestoreError::new(RestoreErrorReason::UnsafePath, error.to_string())
    })?;
    let allowed = allowed_roots.iter().any(|root| {
        root.to_str()
            .is_some_and(|root| root.eq_ignore_ascii_case(&parent.to_string_lossy()))
    });
    if !allowed {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::UnsafePath,
            "startup file target is outside the known Startup folders",
        ));
    }
    reject_reparse_ancestors(parent)?;

    // Pin the parent directory against rename/replacement BEFORE inspecting or
    // creating the leaf. The leaf creation itself is CREATE_NEW.
    let _parent_pin = fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(parent)
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    let parent_meta = _parent_pin
        .metadata()
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    if !parent_meta.is_dir() || is_reparse(&parent_meta) {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::RefusedReparse,
            "startup parent is not a plain directory",
        ));
    }

    match fs::symlink_metadata(original_path) {
        Ok(metadata) => {
            if metadata.is_file() && !is_reparse(&metadata) {
                let (bytes, sha256) = crate::quarantine::file_digest_for_adapter(original_path)
                    .map_err(|error| {
                        PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string())
                    })?;
                if bytes == file.bytes && sha256 == file.sha256 {
                    return Ok(());
                }
            }
            return Err(PlatformRestoreError::conflict(format!(
                "startup item already exists: {}",
                original_path.display()
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {
            return Err(PlatformRestoreError::new(
                RestoreErrorReason::Io,
                "could not inspect the startup target",
            ));
        }
    }

    let mut source = fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&file.path)
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    let source_meta = source
        .metadata()
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    if !source_meta.is_file() || is_reparse(&source_meta) {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::RefusedReparse,
            "startup artifact is not a plain file",
        ));
    }
    const MAX_STARTUP_FILE_BYTES: u64 = 16 * 1024 * 1024;
    if file.bytes > MAX_STARTUP_FILE_BYTES || source_meta.len() > MAX_STARTUP_FILE_BYTES {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::Corrupt,
            format!("startup artifact exceeds maximum size ({MAX_STARTUP_FILE_BYTES} bytes)"),
        ));
    }
    if source_meta.len() != file.bytes {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::IntegrityMismatch,
            "startup artifact size changed after verification",
        ));
    }
    let mut bytes = Vec::with_capacity((file.bytes as usize).min(64 * 1024));
    (&mut source)
        .take(file.bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    if bytes.len() as u64 != file.bytes || rbu_core::update::sha256_bytes(&bytes) != file.sha256 {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::IntegrityMismatch,
            "startup artifact changed after verification",
        ));
    }
    let mut destination = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(original_path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                PlatformRestoreError::conflict(format!(
                    "startup item already exists: {}",
                    original_path.display()
                ))
            } else {
                PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string())
            }
        })?;
    use std::io::Write as _;
    let write_result = (|| -> std::io::Result<()> {
        destination.write_all(&bytes)?;
        destination.sync_all()
    })();
    drop(destination);
    if let Err(error) = write_result {
        let _ = fs::remove_file(original_path);
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::Io,
            error.to_string(),
        ));
    }
    Ok(())
}

fn decode_task_xml(bytes: &[u8]) -> Result<String, String> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (chunks, remainder) = rest.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err("task.xml has an odd UTF-16 length".into());
        }
        let units: Vec<u16> = chunks
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16(&units).map_err(|error| error.to_string())
    } else if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8(rest.to_vec()).map_err(|error| error.to_string())
    } else {
        String::from_utf8(bytes.to_vec()).map_err(|error| error.to_string())
    }
}

/// Register a captured task XML through Task Scheduler COM. The artifact is
/// re-verified (no-follow pinned read) before being passed to COM as data.
pub fn restore_startup_task_artifact(
    file: &VerifiedBackupFile,
    location: &str,
) -> Result<(), PlatformRestoreError> {
    let Some(parent) = file.path.parent() else {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::UnsafePath,
            "task artifact has no parent",
        ));
    };
    reject_reparse_ancestors(parent)?;
    let mut source = fs::File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&file.path)
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    let metadata = source
        .metadata()
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    if !metadata.is_file() || is_reparse(&metadata) {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::RefusedReparse,
            "task artifact is not a plain file",
        ));
    }
    const MAX_TASK_XML_BYTES: u64 = 4 * 1024 * 1024;
    if file.bytes > MAX_TASK_XML_BYTES || metadata.len() > MAX_TASK_XML_BYTES {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::Corrupt,
            format!("task artifact exceeds maximum size ({MAX_TASK_XML_BYTES} bytes)"),
        ));
    }
    if metadata.len() != file.bytes {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::IntegrityMismatch,
            "task artifact size changed after verification",
        ));
    }
    let mut bytes = Vec::with_capacity((file.bytes as usize).min(64 * 1024));
    (&mut source)
        .take(file.bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| PlatformRestoreError::new(RestoreErrorReason::Io, error.to_string()))?;
    if bytes.len() as u64 != file.bytes || rbu_core::update::sha256_bytes(&bytes) != file.sha256 {
        return Err(PlatformRestoreError::new(
            RestoreErrorReason::IntegrityMismatch,
            "task artifact changed after verification",
        ));
    }
    let xml = decode_task_xml(&bytes)
        .map_err(|message| PlatformRestoreError::new(RestoreErrorReason::Corrupt, message))?;
    tasks::restore_task(location, &xml).map_err(|error| {
        let reason = if error.message.contains("already exists") {
            RestoreErrorReason::ConflictExists
        } else {
            RestoreErrorReason::Platform
        };
        PlatformRestoreError::new(reason, error.message)
    })
}

fn merge<const N: usize>(listings: [StartupListing; N]) -> StartupListing {
    let mut merged = StartupListing::default();
    for listing in listings {
        merged.entries.extend(listing.entries);
        merged.failures.extend(listing.failures);
    }
    merged
}

/// Startup scope a task definition file declares.
///
/// The leftover scanner reports scheduled tasks by the XML file under
/// `%SystemRoot%\System32\Tasks`, so the caller has the definition long before
/// it has a Task Scheduler COM object. This reuses the exact principal rules
/// the startup listing applies, so both surfaces agree on "machine".
pub fn scheduled_task_scope(xml: &str) -> StartupScope {
    tasks::task_scope(xml)
}

/// Task Scheduler path (`\Vendor\Updater`) for a definition file under
/// `tasks_root`.
///
/// `None` when the file is not inside the tasks root or the relative path
/// contains a `.`/`..` component, so a crafted path can never address a folder
/// outside the task tree.
pub fn scheduled_task_location(tasks_root: &Path, task_file: &Path) -> Option<String> {
    let relative = strip_prefix_ignore_case(task_file, tasks_root)?;
    let mut parts: Vec<String> = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!("\\{}", parts.join("\\")))
}

/// Windows paths compare case-insensitively, and the tasks root is read from a
/// different place than the scanned file, so the prefix match must not be
/// byte-exact. The returned path keeps the file's own casing, because the Task
/// Scheduler path is case-sensitive in the task's display name.
fn strip_prefix_ignore_case(path: &Path, prefix: &Path) -> Option<PathBuf> {
    if let Ok(relative) = path.strip_prefix(prefix) {
        return Some(relative.to_path_buf());
    }
    let text = path.to_string_lossy();
    let lowered_text = text.to_ascii_lowercase();
    let lowered_prefix = prefix.to_string_lossy().to_ascii_lowercase();
    if !lowered_text.starts_with(&lowered_prefix) {
        return None;
    }
    // Slice the original string so the caller keeps the real casing.
    let remainder = &text[lowered_prefix.len().min(text.len())..];
    // A string prefix is not a path prefix: `...\TasksOther\...` must not
    // match the `...\Tasks` root. Require a separator boundary on one side.
    let prefix_ends_with_separator =
        lowered_prefix.ends_with('\\') || lowered_prefix.ends_with('/');
    let remainder_starts_with_separator = remainder.starts_with('\\') || remainder.starts_with('/');
    if !prefix_ends_with_separator && !remainder_starts_with_separator {
        return None;
    }
    let remainder = remainder.trim_start_matches(['\\', '/']);
    if remainder.is_empty() {
        return None;
    }
    Some(PathBuf::from(remainder))
}

#[cfg(test)]
mod tests {
    use super::{scheduled_task_location, scheduled_task_scope};
    use rbu_core::StartupScope;
    use std::path::Path;

    const MACHINE_TASK: &str = r#"<?xml version="1.0"?>
<Task><Principals><Principal id="Author"><UserId>S-1-5-18</UserId></Principal></Principals></Task>"#;
    const USER_TASK: &str = r#"<?xml version="1.0"?>
<Task><Principals><Principal id="Author"><UserId>DOMAIN\azizm</UserId></Principal></Principals></Task>"#;

    #[test]
    fn scope_privilege_requires_elevation_for_machine_and_none_for_user() {
        use super::scope_privilege_matches;
        assert!(scope_privilege_matches(StartupScope::User, false));
        assert!(!scope_privilege_matches(StartupScope::User, true));
        assert!(scope_privilege_matches(StartupScope::Machine, true));
        assert!(!scope_privilege_matches(StartupScope::Machine, false));
    }

    #[test]
    fn scope_reuses_the_startup_listing_principal_rules() {
        assert_eq!(scheduled_task_scope(MACHINE_TASK), StartupScope::Machine);
        // The signed-in account classifies as user-scoped for its own tasks.
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "someone".into());
        let xml = USER_TASK.replace("azizm", &user);
        assert_eq!(scheduled_task_scope(&xml), StartupScope::User);
        // A definition with no principal cannot be proven user-scoped.
        assert_eq!(scheduled_task_scope("<Task/>"), StartupScope::Machine);
    }

    #[test]
    fn location_is_relative_to_the_tasks_root() {
        let root = Path::new(r"C:\Windows\System32\Tasks");
        assert_eq!(
            scheduled_task_location(root, Path::new(r"C:\Windows\System32\Tasks\Vendor\Updater")),
            Some(r"\Vendor\Updater".to_owned())
        );
        // Case differences must not break the match.
        assert_eq!(
            scheduled_task_location(root, Path::new(r"c:\windows\system32\tasks\Plain")),
            Some(r"\Plain".to_owned())
        );
        // A root carrying its own trailing separator, and forward slashes,
        // are still inside the root.
        assert_eq!(
            scheduled_task_location(
                Path::new(r"C:\Windows\System32\Tasks\"),
                Path::new(r"C:\Windows\System32\Tasks\Vendor\Updater")
            ),
            Some(r"\Vendor\Updater".to_owned())
        );
        assert_eq!(
            scheduled_task_location(root, Path::new("C:/Windows/System32/Tasks/Vendor/Updater")),
            Some(r"\Vendor\Updater".to_owned())
        );
    }

    #[test]
    fn location_refuses_files_outside_the_tasks_root() {
        let root = Path::new(r"C:\Windows\System32\Tasks");
        // A sibling whose name merely starts with the root name is outside it.
        assert_eq!(
            scheduled_task_location(root, Path::new(r"C:\Windows\System32\TasksOther\Updater")),
            None
        );
        assert_eq!(
            scheduled_task_location(root, Path::new(r"c:\windows\system32\tasks2\Updater")),
            None
        );
        assert_eq!(
            scheduled_task_location(root, Path::new(r"C:\Windows\System32\drivers\etc\hosts")),
            None
        );
        assert_eq!(
            scheduled_task_location(root, Path::new(r"C:\Windows\System32\Tasks")),
            None
        );
    }
}
