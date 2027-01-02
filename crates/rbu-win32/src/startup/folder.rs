//! Startup-folder entries and their reversible rename convention.

use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use rbu_core::ports::ShortcutResolver;
use rbu_core::{
    junk::ScanWarningReason, StartupEntry, StartupError, StartupFailure, StartupListing,
    StartupScope, StartupSource,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use crate::shortcut::Win32ShortcutResolver;

const DISABLED_SUFFIX: &str = ".rbu-disabled";

/// Display path for the file removed by a Startup folder deletion.
pub fn startup_file(entry: &StartupEntry) -> PathBuf {
    let suffix = if entry.enabled { "" } else { DISABLED_SUFFIX };
    PathBuf::from(&entry.location).join(format!("{}{suffix}", entry.name))
}

#[derive(Debug, Clone)]
pub(super) struct StartupFolders {
    user: Option<PathBuf>,
    common: Option<PathBuf>,
}

impl StartupFolders {
    pub(super) fn new(paths: &rbu_core::SystemPaths) -> Self {
        Self {
            user: paths.startup_user.clone(),
            common: paths.startup_common.clone(),
        }
    }

    pub(super) fn entries(&self) -> StartupListing {
        let mut listing = StartupListing::default();
        for (root, scope) in self.roots() {
            let Some(root) = root else {
                continue;
            };
            let directory = match fs::read_dir(root) {
                Ok(directory) => directory,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    listing.failures.push(StartupFailure::warning(
                        StartupSource::StartupFolder,
                        scope,
                        root.display().to_string(),
                        io_reason(&error),
                        format!("{}: {error}", root.display()),
                    ));
                    continue;
                }
            };

            for item in directory {
                let item = match item {
                    Ok(item) => item,
                    Err(error) => {
                        listing.failures.push(StartupFailure::warning(
                            StartupSource::StartupFolder,
                            scope,
                            root.display().to_string(),
                            io_reason(&error),
                            format!("{}: {error}", root.display()),
                        ));
                        continue;
                    }
                };
                let file_type = match item.file_type() {
                    Ok(file_type) => file_type,
                    Err(error) => {
                        listing.failures.push(StartupFailure::warning(
                            StartupSource::StartupFolder,
                            scope,
                            item.path().display().to_string(),
                            io_reason(&error),
                            format!("{}: {error}", item.path().display()),
                        ));
                        continue;
                    }
                };
                if !file_type.is_file() {
                    continue;
                }

                let file_name = item.file_name().to_string_lossy().into_owned();
                if file_name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let (name, enabled) = split_disabled_name(&file_name);
                let original_path = root.join(&name);
                let command = if enabled {
                    command_for(&original_path)
                } else {
                    original_path.to_string_lossy().into_owned()
                };

                let mut entry = StartupEntry::new(
                    name,
                    command,
                    StartupSource::StartupFolder,
                    scope,
                    enabled,
                    root.to_string_lossy().into_owned(),
                );
                if !enabled {
                    // The registration keeps its original name across toggles.
                    // Inspect the renamed file, never the now-absent original.
                    let actual = item.path();
                    let target = if original_path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                    {
                        Win32ShortcutResolver::new().resolve(&actual).ok()
                    } else {
                        Some(actual)
                    };
                    if let Some(target) = target {
                        super::targets::resolve_folder_target(&mut entry, target);
                    }
                } else {
                    let target = PathBuf::from(&entry.command);
                    super::targets::resolve_folder_target(&mut entry, target);
                }
                listing.entries.push(entry);
            }
        }
        listing
    }

    pub(super) fn set_enabled(
        &self,
        entry: &StartupEntry,
        enabled: bool,
    ) -> Result<(), StartupError> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, MOVE_FILE_FLAGS,
        };

        let root = self.root_for(entry)?;
        let name = validate_name(&entry.name)?;
        let original = root.join(name);
        let disabled = root.join(format!("{name}{DISABLED_SUFFIX}"));

        let (from, to) = if enabled {
            (&disabled, &original)
        } else {
            (&original, &disabled)
        };

        // Pin the Startup root directory without following reparse points so
        // the directory cannot be swapped to a junction during the rename.
        let root_pin = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0)
            .open(&root)
            .map_err(io_error)?;
        let root_meta = root_pin.metadata().map_err(io_error)?;
        if !root_meta.is_dir() || root_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        {
            return Err(StartupError::new(
                5,
                format!("refusing redirected startup folder: {}", root.display()),
            ));
        }

        // Verify source is a plain file without following symlinks/reparse points.
        let source_handle = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(from)
            .map_err(io_error)?;
        let source_meta = source_handle.metadata().map_err(io_error)?;
        if source_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(StartupError::new(
                5,
                format!("refusing reparse point startup item: {}", from.display()),
            ));
        }
        if !source_meta.is_file() {
            return Err(StartupError::new(
                -1,
                format!("startup folder item is not a file: {}", from.display()),
            ));
        }
        drop(source_handle);

        // MoveFileExW without MOVEFILE_REPLACE_EXISTING atomically fails with
        // ERROR_ALREADY_EXISTS (183) if `to` already exists, never overwriting it.
        let from_wide: Vec<u16> = from
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let to_wide: Vec<u16> = to
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: both buffers are NUL-terminated UTF-16 paths valid for the call.
        unsafe {
            MoveFileExW(
                PCWSTR(from_wide.as_ptr()),
                PCWSTR(to_wide.as_ptr()),
                MOVE_FILE_FLAGS(0),
            )
        }
        .map_err(|error| StartupError::new(error.code().0, error.to_string()))?;
        drop(root_pin);
        Ok(())
    }

    pub(super) fn validate(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        self.open_capture_source(entry).map(|_| ())
    }

    fn open_capture_source(&self, entry: &StartupEntry) -> Result<fs::File, StartupError> {
        let root = self.root_for(entry)?;
        let name = validate_name(&entry.name)?;
        let path = if entry.enabled {
            root.join(name)
        } else {
            root.join(format!("{name}{DISABLED_SUFFIX}"))
        };
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Foundation::GENERIC_READ;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        };
        let file = fs::File::options()
            .access_mode(GENERIC_READ.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&path)
            .map_err(io_error)?;
        let meta = file.metadata().map_err(io_error)?;
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(StartupError::new(
                0,
                "Cannot back up a redirected Startup item.",
            ));
        }
        Ok(file)
    }

    /// Capture a plain Startup item into `dir/item.bin` without deleting it.
    pub(super) fn capture(
        &self,
        entry: &StartupEntry,
        dir: &std::path::Path,
    ) -> Result<(), StartupError> {
        let file = self.open_capture_source(entry)?;
        super::backup::save_to(dir, entry, "item.bin", &file).map_err(io_error)
    }

    pub(super) fn delete(
        &self,
        entry: &StartupEntry,
        backup_root: &std::path::Path,
    ) -> Result<(), StartupError> {
        let root = self.root_for(entry)?;
        let name = validate_name(&entry.name)?;
        let path = if entry.enabled {
            root.join(name)
        } else {
            root.join(format!("{name}{DISABLED_SUFFIX}"))
        };
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
        use windows::Win32::Storage::FileSystem::{
            FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        };
        let file = fs::File::options()
            .access_mode(GENERIC_READ.0 | DELETE.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&path)
            .map_err(io_error)?;
        let meta = file.metadata().map_err(io_error)?;
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(StartupError::new(
                0,
                "Cannot back up a redirected Startup item.",
            ));
        }
        super::backup::save(backup_root, entry, "item.bin", &file).map_err(io_error)?;
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: `file` is an open handle with DELETE access and the disposition
        // lives through this call. Marking it for deletion on close removes the
        // exact file object that was just backed up, not a later path occupant.
        unsafe {
            SetFileInformationByHandle(
                HANDLE(file.as_raw_handle()),
                FileDispositionInfo,
                &disposition as *const FILE_DISPOSITION_INFO as *const std::ffi::c_void,
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        }
        .map_err(|error| StartupError::new(error.code().0, format!("startup folder: {error}")))?;
        drop(file);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error(error)),
            Ok(_) => Err(StartupError::new(
                0,
                "Windows still reports this Startup file.",
            )),
        }
    }

    fn roots(&self) -> [(Option<&Path>, StartupScope); 2] {
        [
            (self.user.as_deref(), StartupScope::User),
            (self.common.as_deref(), StartupScope::Machine),
        ]
    }

    fn root_for(&self, entry: &StartupEntry) -> Result<PathBuf, StartupError> {
        let root = match entry.scope {
            StartupScope::User => self.user.clone(),
            StartupScope::Machine => self.common.clone(),
        }
        .ok_or_else(|| {
            StartupError::new(
                -1,
                format!("no startup folder for scope {}", entry.scope.label()),
            )
        })?;
        if root.to_string_lossy() != entry.location {
            return Err(StartupError::new(
                -1,
                format!("startup folder location mismatch: {}", entry.location),
            ));
        }
        // shortcut: this root/ancestor check is path-based, so a same-user swap
        // between the check and the later open is not closed; use handle-relative
        // opens if untrusted AppData writers are in scope.
        for ancestor in root.ancestors() {
            let meta = fs::symlink_metadata(ancestor).map_err(io_error)?;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(StartupError::new(
                    0,
                    "Cannot use a redirected Startup folder.",
                ));
            }
        }
        Ok(root)
    }
}

fn io_reason(error: &std::io::Error) -> ScanWarningReason {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied => ScanWarningReason::AccessDenied,
        std::io::ErrorKind::TimedOut => ScanWarningReason::Timeout,
        _ => ScanWarningReason::IoError,
    }
}

fn command_for(path: &Path) -> String {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
    {
        if let Ok(target) = Win32ShortcutResolver::new().resolve(path) {
            return target.to_string_lossy().into_owned();
        }
    }
    path.to_string_lossy().into_owned()
}

fn split_disabled_name(file_name: &str) -> (String, bool) {
    let suffix_len = DISABLED_SUFFIX.len();
    if let Some(index) = file_name.len().checked_sub(suffix_len) {
        if index > 0 {
            if let Some(suffix) = file_name.get(index..) {
                if suffix.eq_ignore_ascii_case(DISABLED_SUFFIX) {
                    return (file_name[..index].to_string(), false);
                }
            }
        }
    }
    (file_name.to_string(), true)
}

fn validate_name(name: &str) -> Result<&str, StartupError> {
    let mut components = Path::new(name).components();
    let valid = matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && crate::local_file::is_safe_component(name);
    if !valid {
        return Err(StartupError::new(
            -1,
            format!("invalid startup folder name: {name}"),
        ));
    }
    Ok(name)
}

fn io_error(error: std::io::Error) -> StartupError {
    StartupError::new(
        error.raw_os_error().unwrap_or(-1),
        format!("startup folder: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(root: &Path) -> StartupFolders {
        StartupFolders {
            user: Some(root.to_path_buf()),
            common: None,
        }
    }

    #[test]
    fn splits_disabled_names_without_byte_slicing_panics() {
        let suffix = DISABLED_SUFFIX;
        assert_eq!(
            split_disabled_name(&format!("Demo.lnk{suffix}")),
            ("Demo.lnk".to_string(), false)
        );
        assert_eq!(
            split_disabled_name(&format!("Demo.lnk{}", suffix.to_ascii_uppercase())),
            ("Demo.lnk".to_string(), false)
        );
        assert_eq!(split_disabled_name("a.lnk"), ("a.lnk".to_string(), true));
        // The window that starts the suffix can fall inside a multi-byte
        // character; slicing at that byte index must not panic.
        for name in ["日本語版x.lnk", "és-ünïcode.exe", "日本語版"] {
            assert_eq!(split_disabled_name(name), (name.to_string(), true));
            assert_eq!(
                split_disabled_name(&format!("{name}{suffix}")),
                (name.to_string(), false)
            );
        }
    }

    #[test]
    fn lists_enabled_and_disabled_files() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("alpha.exe"), b"").unwrap();
        std::fs::write(temp.path().join("beta.exe.rbu-disabled"), b"").unwrap();
        std::fs::write(temp.path().join("desktop.ini"), b"").unwrap();

        let listing = folders(temp.path()).entries();
        assert_eq!(listing.entries.len(), 2);
        let alpha = listing
            .entries
            .iter()
            .find(|entry| entry.name == "alpha.exe")
            .unwrap();
        assert!(alpha.enabled);
        let beta = listing
            .entries
            .iter()
            .find(|entry| entry.name == "beta.exe")
            .unwrap();
        assert!(!beta.enabled);
    }

    #[test]
    fn disabled_files_do_not_probe_the_absent_original_name() {
        for name in ["Example.exe", "Example.bat", "Unreadable.lnk"] {
            let temp = tempfile::tempdir().unwrap();
            let store = folders(temp.path());
            let original = temp.path().join(name);
            std::fs::write(&original, b"").unwrap();
            let initial = store.entries().entries.remove(0);
            store.set_enabled(&initial, false).unwrap();
            let disabled = store.entries().entries.remove(0);
            assert!(!disabled.enabled);
            assert_eq!(initial.id, disabled.id);
            assert_eq!(disabled.command, original.to_string_lossy());
            assert_eq!(disabled.missing_target, None);
            if name.ends_with(".lnk") {
                assert_eq!(disabled.launch_path, None);
            } else {
                assert_eq!(
                    disabled.launch_path,
                    Some(temp.path().join(format!("{name}{DISABLED_SUFFIX}")))
                );
            }
        }
    }

    #[test]
    fn disable_enable_and_delete_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("alpha.exe");
        std::fs::write(&path, b"").unwrap();
        let store = folders(temp.path());
        let entry = StartupEntry::new(
            "alpha.exe",
            path.to_string_lossy(),
            StartupSource::StartupFolder,
            StartupScope::User,
            true,
            temp.path().to_string_lossy(),
        );

        store.set_enabled(&entry, false).unwrap();
        assert!(!path.exists());
        assert!(temp.path().join("alpha.exe.rbu-disabled").exists());

        store.set_enabled(&entry, true).unwrap();
        assert!(path.exists());
        assert!(!temp.path().join("alpha.exe.rbu-disabled").exists());

        assert!(store.delete(&entry, &path).is_err());
        assert!(path.exists());
        let backups = temp.path().join("backups");
        let bytes = fs::read(&path).unwrap();
        store.delete(&entry, &backups).unwrap();
        let saved = fs::read_dir(backups)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read(saved.join("item.bin")).unwrap(), bytes);
        assert!(!path.exists());
    }

    #[test]
    fn validate_accepts_the_capture_source_and_rejects_missing_items() {
        let temp = tempfile::tempdir().unwrap();
        let store = folders(temp.path());
        let path = temp.path().join("alpha.exe");
        fs::write(&path, b"bytes").unwrap();
        let entry = StartupEntry::new(
            "alpha.exe",
            path.to_string_lossy(),
            StartupSource::StartupFolder,
            StartupScope::User,
            true,
            temp.path().to_string_lossy(),
        );
        store.validate(&entry).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(store.validate(&entry).is_err());
    }

    #[test]
    fn rejects_path_traversal() {
        let temp = tempfile::tempdir().unwrap();
        let store = folders(temp.path());
        let entry = StartupEntry::new(
            r"..\outside.exe",
            "",
            StartupSource::StartupFolder,
            StartupScope::User,
            true,
            temp.path().to_string_lossy(),
        );
        assert!(store.delete(&entry, temp.path()).is_err());
    }

    #[test]
    fn rejects_reserved_device_names() {
        let temp = tempfile::tempdir().unwrap();
        let store = folders(temp.path());
        for name in ["CON", "con.txt", "LPT1", "COM¹.png", "NUL"] {
            let entry = StartupEntry::new(
                name,
                "",
                StartupSource::StartupFolder,
                StartupScope::User,
                true,
                temp.path().to_string_lossy(),
            );
            assert!(
                store.delete(&entry, temp.path()).is_err(),
                "{name} must be rejected"
            );
        }
    }

    #[test]
    fn r21_set_enabled_refuses_to_overwrite_existing_target_file() {
        let temp = tempfile::tempdir().unwrap();
        let store = folders(temp.path());
        let active = temp.path().join("demo.lnk");
        let disabled = temp.path().join(format!("demo.lnk{DISABLED_SUFFIX}"));
        fs::write(&active, b"original").unwrap();
        fs::write(&disabled, b"preexisting").unwrap();

        let entry = StartupEntry::new(
            "demo.lnk",
            "",
            StartupSource::StartupFolder,
            StartupScope::User,
            true,
            temp.path().to_string_lossy(),
        );
        assert!(store.set_enabled(&entry, false).is_err());
        assert_eq!(fs::read(&active).unwrap(), b"original");
        assert_eq!(fs::read(&disabled).unwrap(), b"preexisting");
    }
}
