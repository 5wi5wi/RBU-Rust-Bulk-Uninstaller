//! Hardened same-volume quarantine move and Win32 restore adapter.
//!
//! `MoveFileExW` is called with `MOVEFILE_WRITE_THROUGH` only. Copy-allowed and
//! replace-existing are never set; a different volume is reported as
//! `QuarantineFsError::CrossVolume` and never falls back to a copy or
//! `std::fs::rename`. Source and destination ancestor directories are pinned
//! with no-follow handles, reparse points (including nested ones in a moved
//! tree) are refused, and the moved object's volume serial + file id must match
//! at the destination after the rename. The destination leaf is checked absent
//! before and the API itself does not replace an existing object.
//!
//! Residual race (honest limit): `MoveFileExW` is name-based. A same-user
//! process can still rename a source leaf after our source handle is opened and
//! before the API resolves the path; the post-move identity check detects that
//! and reports `IdentityChanged`, but cannot undo a rename another process won.
//! Same-user tampering with manifest payload/digests is likewise outside what
//! an unkeyed digest can prevent.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf};

use rbu_core::junk::{VerifiedBackup, VerifiedBackupFile};
use rbu_core::quarantine::{
    validate_windows_absolute_path, FileIdentity, MoveOutcome, PlatformRestoreError,
    QuarantineFsError, QuarantineMover, QuarantinePlatform, RestoreErrorReason, StartupCapture,
};
use rbu_core::update::Sha256Digest;
use rbu_core::{StartupEntry, SystemPaths};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, GetDriveTypeW, GetFileInformationByHandle, MoveFileExW,
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE,
};

/// Windows `ERROR_NOT_SAME_DEVICE`.
pub const ERROR_NOT_SAME_DEVICE_CODE: u32 = 17;

const MUTABLE_SHARE: u32 = FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0;

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32QuarantineMover;

impl Win32QuarantineMover {
    pub fn new() -> Self {
        Self
    }

    fn move_with_parents(
        &self,
        source: &Path,
        destination: &Path,
        create_destination_parents: bool,
    ) -> Result<MoveOutcome, QuarantineFsError> {
        let source_str = source.to_str().ok_or_else(|| {
            QuarantineFsError::UnsafePath("source path is not valid Unicode".into())
        })?;
        let destination_str = destination.to_str().ok_or_else(|| {
            QuarantineFsError::UnsafePath("destination path is not valid Unicode".into())
        })?;
        validate_windows_absolute_path(source_str)
            .map_err(|error| QuarantineFsError::UnsafePath(error.to_string()))?;
        validate_windows_absolute_path(destination_str)
            .map_err(|error| QuarantineFsError::UnsafePath(error.to_string()))?;
        if source_str.eq_ignore_ascii_case(destination_str) {
            return Err(QuarantineFsError::UnsafePath(
                "source and destination are the same path".into(),
            ));
        }
        let source_path = PathBuf::from(source_str);
        let destination_path = PathBuf::from(destination_str);
        let (source_drive, source_parts) = split_drive_parts(&source_path)?;
        let (destination_drive, destination_parts) = split_drive_parts(&destination_path)?;
        check_local_drive(source_drive)?;
        check_local_drive(destination_drive)?;

        let destination_ext = extended_path(destination_drive, &destination_parts);
        match fs::symlink_metadata(&destination_ext) {
            Ok(_) => {
                return Err(QuarantineFsError::ConflictExists(destination_path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(&destination_path, error)),
        }

        let _destination_pins = pin_destination_ancestors(
            destination_drive,
            &destination_parts,
            &destination_parts,
            create_destination_parents,
        )?;
        let _source_pins = pin_ancestors(source_drive, &source_parts, &source_parts, true)?;
        let source_ext = extended_path(source_drive, &source_parts);
        let source_handle = open_no_follow(
            &source_ext,
            FILE_READ_ATTRIBUTES.0,
            MUTABLE_SHARE | FILE_SHARE_DELETE.0,
            &source_path,
        )?;
        let source_metadata = source_handle
            .metadata()
            .map_err(|error| io_error(&source_path, error))?;
        if source_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(QuarantineFsError::RefusedReparse(source_path));
        }
        let is_directory = source_metadata.is_dir();
        if !is_directory && !source_metadata.is_file() {
            return Err(QuarantineFsError::UnsafePath(format!(
                "unsupported source type: {}",
                source_path.display()
            )));
        }
        if is_directory {
            ensure_tree_no_reparse(&source_ext, &source_path)?;
        }
        let before = identity_of(&source_handle)?;

        let source_wide = wide(&source_ext);
        let destination_wide = wide(&destination_ext);
        // SAFETY: both pointers reference NUL-terminated UTF-16 buffers that
        // outlive the call. The flags value is exactly MOVEFILE_WRITE_THROUGH:
        // no copy-allowed, no replace-existing, no delay/hardlink flags.
        // Source/destination paths were lexically validated as local drive
        // paths; every existing ancestor and the source leaf are pinned with
        // no-follow handles and reparse points were refused before this call.
        let moved = unsafe {
            MoveFileExW(
                PCWSTR(source_wide.as_ptr()),
                PCWSTR(destination_wide.as_ptr()),
                MOVEFILE_WRITE_THROUGH,
            )
        };
        if let Err(error) = moved {
            let code = crate::error::Win32Error::from(error).code() as u32;
            let mut mapped = classify_move_error(code, &source_path, &destination_path);
            if fs::symlink_metadata(&destination_ext).is_ok()
                && fs::symlink_metadata(&source_ext).is_ok()
                && !matches!(mapped, QuarantineFsError::CrossVolume { .. })
            {
                mapped = QuarantineFsError::ConflictExists(destination_path.clone());
            }
            return Err(mapped);
        }

        // The rename already happened. Never turn a post-move inspection
        // failure into a plain Err: callers would treat the payload as
        // untracked. Report it as moved but unverified instead.
        let verification = (|| -> Result<FileIdentity, QuarantineFsError> {
            let destination_handle = open_no_follow(
                &destination_ext,
                FILE_READ_ATTRIBUTES.0,
                MUTABLE_SHARE | FILE_SHARE_DELETE.0,
                &destination_path,
            )?;
            let destination_metadata = destination_handle
                .metadata()
                .map_err(|error| io_error(&destination_path, error))?;
            if destination_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(QuarantineFsError::RefusedReparse(destination_path));
            }
            if destination_metadata.is_dir() != is_directory {
                return Err(QuarantineFsError::IdentityChanged(destination_path));
            }
            let after = identity_of(&destination_handle)?;
            if after != before {
                return Err(QuarantineFsError::IdentityChanged(destination_path));
            }
            Ok(after)
        })();
        match verification {
            Ok(identity) => Ok(MoveOutcome::Moved {
                identity: Some(identity),
            }),
            Err(error) => Ok(MoveOutcome::MovedUnverified {
                message: format!(
                    "the move completed but destination identity could not be verified: {error}"
                ),
            }),
        }
    }
}

/// Classify a raw Win32 error code from the move call. `17` is the literal
/// `ERROR_NOT_SAME_DEVICE` returned for a cross-volume rename.
pub fn classify_move_error(code: u32, source: &Path, destination: &Path) -> QuarantineFsError {
    match code {
        ERROR_NOT_SAME_DEVICE_CODE => QuarantineFsError::CrossVolume {
            from: source.to_path_buf(),
            to: destination.to_path_buf(),
        },
        183 | 80 => QuarantineFsError::ConflictExists(destination.to_path_buf()),
        2 | 3 => QuarantineFsError::SourceMissing(source.to_path_buf()),
        32 | 33 => QuarantineFsError::Locked(source.to_path_buf()),
        5 => QuarantineFsError::AccessDenied(source.to_path_buf()),
        4390 | 4393 => QuarantineFsError::RefusedReparse(source.to_path_buf()),
        123 => QuarantineFsError::UnsafePath(format!(
            "Windows rejected the path: {}",
            source.display()
        )),
        other => QuarantineFsError::Other(format!("MoveFileExW failed with Windows error {other}")),
    }
}

fn split_drive_parts(path: &Path) -> Result<(char, Vec<OsString>), QuarantineFsError> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(QuarantineFsError::UnsafePath(format!(
            "path has no drive prefix: {}",
            path.display()
        )));
    };
    let drive = match prefix.kind() {
        std::path::Prefix::Disk(letter) if letter.is_ascii_alphabetic() => letter as char,
        _ => {
            return Err(QuarantineFsError::UnsafePath(format!(
                "path is not a local drive path: {}",
                path.display()
            )))
        }
    };
    if components.next() != Some(Component::RootDir) {
        return Err(QuarantineFsError::UnsafePath(format!(
            "path is not rooted: {}",
            path.display()
        )));
    }
    let mut parts: Vec<OsString> = Vec::new();
    for component in components {
        match component {
            Component::Normal(name) => parts.push(name.to_os_string()),
            _ => {
                return Err(QuarantineFsError::UnsafePath(format!(
                    "path has a non-normal component: {}",
                    path.display()
                )))
            }
        }
    }
    if parts.is_empty() {
        return Err(QuarantineFsError::UnsafePath(format!(
            "drive root is not an item path: {}",
            path.display()
        )));
    }
    Ok((drive, parts))
}

fn extended_root(drive: char) -> PathBuf {
    PathBuf::from(format!(r"\\?\{drive}:\"))
}

fn extended_path(drive: char, parts: &[OsString]) -> PathBuf {
    let mut path = extended_root(drive);
    for part in parts {
        path.push(part);
    }
    path
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn check_local_drive(drive: char) -> Result<(), QuarantineFsError> {
    let root = format!("{drive}:\\");
    let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated root path that outlives this call;
    // GetDriveTypeW only reads it and touches no other memory.
    let kind = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
    match kind {
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK | DRIVE_CDROM => Ok(()),
        _ => Err(QuarantineFsError::UnsafePath(format!(
            "refusing a network or unknown drive: {drive}:\\"
        ))),
    }
}

fn io_error(path: &Path, error: std::io::Error) -> QuarantineFsError {
    match error.kind() {
        std::io::ErrorKind::NotFound => QuarantineFsError::SourceMissing(path.to_path_buf()),
        std::io::ErrorKind::PermissionDenied => QuarantineFsError::AccessDenied(path.to_path_buf()),
        _ => QuarantineFsError::Other(format!("{}: {error}", path.display())),
    }
}

fn open_no_follow(
    path: &Path,
    access: u32,
    share: u32,
    original: &Path,
) -> Result<File, QuarantineFsError> {
    File::options()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .map_err(|error| io_error(original, error))
}

fn require_plain_dir(file: &File, original: &Path) -> Result<(), QuarantineFsError> {
    let metadata = file.metadata().map_err(|error| io_error(original, error))?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(QuarantineFsError::RefusedReparse(original.to_path_buf()));
    }
    if !metadata.is_dir() {
        return Err(QuarantineFsError::UnsafePath(format!(
            "ancestor is not a directory: {}",
            original.display()
        )));
    }
    Ok(())
}

fn pin_ancestors(
    drive: char,
    parts: &[OsString],
    original_parts: &[OsString],
    missing_is_source: bool,
) -> Result<Vec<File>, QuarantineFsError> {
    let root_path = PathBuf::from(format!(r"{drive}:\"));
    let root_ext = extended_root(drive);
    let mut pins = Vec::with_capacity(parts.len());
    let root = open_no_follow(
        &root_ext,
        FILE_READ_ATTRIBUTES.0,
        MUTABLE_SHARE | FILE_SHARE_DELETE.0,
        &root_path,
    )?;
    require_plain_dir(&root, &root_path)?;
    pins.push(root);
    let mut current_ext = root_ext;
    let mut current_original = root_path;
    for index in 0..parts.len().saturating_sub(1) {
        current_ext.push(&parts[index]);
        current_original.push(&original_parts[index]);
        match open_no_follow(
            &current_ext,
            FILE_READ_ATTRIBUTES.0,
            MUTABLE_SHARE,
            &current_original,
        ) {
            Ok(file) => {
                require_plain_dir(&file, &current_original)?;
                pins.push(file);
            }
            Err(_) => {
                if missing_is_source {
                    return Err(QuarantineFsError::SourceMissing(current_original));
                }
                return Err(QuarantineFsError::Other(format!(
                    "destination parent is missing or redirected: {}",
                    current_original.display()
                )));
            }
        }
    }
    Ok(pins)
}

fn pin_destination_ancestors(
    drive: char,
    parts: &[OsString],
    original_parts: &[OsString],
    create_missing: bool,
) -> Result<Vec<File>, QuarantineFsError> {
    if !create_missing {
        return pin_ancestors(drive, parts, original_parts, false);
    }
    let root_path = PathBuf::from(format!(r"{drive}:\"));
    let root_ext = extended_root(drive);
    let mut pins = Vec::with_capacity(parts.len());
    let root = open_no_follow(
        &root_ext,
        FILE_READ_ATTRIBUTES.0,
        MUTABLE_SHARE | FILE_SHARE_DELETE.0,
        &root_path,
    )?;
    require_plain_dir(&root, &root_path)?;
    pins.push(root);
    let mut current_ext = root_ext;
    let mut current_original = root_path;
    for index in 0..parts.len().saturating_sub(1) {
        current_ext.push(&parts[index]);
        current_original.push(&original_parts[index]);
        let file = match open_no_follow(
            &current_ext,
            FILE_READ_ATTRIBUTES.0,
            MUTABLE_SHARE,
            &current_original,
        ) {
            Ok(file) => file,
            Err(QuarantineFsError::SourceMissing(_)) => {
                let wide = wide(&current_ext);
                // SAFETY: the extended path is NUL-terminated and lives for
                // the call; the parent handle is pinned without SHARE_DELETE
                // so the name cannot be redirected through a swapped parent.
                match unsafe { CreateDirectoryW(PCWSTR(wide.as_ptr()), None) } {
                    Ok(()) => {}
                    Err(error)
                        if error.code()
                            == windows::Win32::Foundation::ERROR_ALREADY_EXISTS.to_hresult() => {}
                    Err(error) => {
                        let code = crate::error::Win32Error::from(error).code();
                        return Err(io_error(
                            &current_original,
                            std::io::Error::from_raw_os_error(code),
                        ));
                    }
                }
                open_no_follow(
                    &current_ext,
                    FILE_READ_ATTRIBUTES.0,
                    MUTABLE_SHARE,
                    &current_original,
                )?
            }
            Err(error) => return Err(error),
        };
        require_plain_dir(&file, &current_original)?;
        pins.push(file);
    }
    Ok(pins)
}

pub(crate) fn identity_of(file: &File) -> Result<FileIdentity, QuarantineFsError> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` owns a live handle for the duration of the call, and
    // `info` is a valid, aligned out pointer for BY_HANDLE_FILE_INFORMATION.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.map_err(
        |error| QuarantineFsError::Other(format!("file identity query failed: {error}")),
    )?;
    Ok(FileIdentity {
        volume_serial: info.dwVolumeSerialNumber,
        file_id: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    })
}

fn ensure_tree_no_reparse(path: &Path, original_root: &Path) -> Result<(), QuarantineFsError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| io_error(original_root, error))?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(QuarantineFsError::RefusedReparse(
            original_root.to_path_buf(),
        ));
    }
    if metadata.is_dir() {
        let entries = fs::read_dir(path).map_err(|error| io_error(original_root, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| io_error(original_root, error))?;
            let child = entry.path();
            let child_metadata =
                fs::symlink_metadata(&child).map_err(|error| io_error(original_root, error))?;
            if child_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(QuarantineFsError::RefusedReparse(
                    original_root.to_path_buf(),
                ));
            }
            if child_metadata.is_dir() {
                ensure_tree_no_reparse(&child, original_root)?;
            } else if !child_metadata.is_file() {
                return Err(QuarantineFsError::UnsafePath(format!(
                    "unsupported entry in directory tree: {}",
                    original_root.display()
                )));
            }
        }
    } else if !metadata.is_file() {
        return Err(QuarantineFsError::UnsafePath(format!(
            "unsupported source type: {}",
            original_root.display()
        )));
    }
    Ok(())
}

impl QuarantineMover for Win32QuarantineMover {
    fn move_no_replace(
        &self,
        source: &Path,
        destination: &Path,
    ) -> Result<MoveOutcome, QuarantineFsError> {
        self.move_with_parents(source, destination, false)
    }

    fn move_no_replace_restore(
        &self,
        source: &Path,
        destination: &Path,
    ) -> Result<MoveOutcome, QuarantineFsError> {
        self.move_with_parents(source, destination, true)
    }
}

/// Stream a plain file's size and SHA-256 through a no-follow handle. Used by
/// the startup adapter for idempotent same-content recognition.
pub(crate) fn file_digest_for_adapter(path: &Path) -> std::io::Result<(u64, String)> {
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a plain file",
        ));
    }
    let mut hasher = Sha256Digest::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hasher.update(&buffer[..read]);
    }
    Ok((total, hasher.finish_hex()))
}

// A v1 manifest has no independent machine-trusted provenance. Never use
// elevated authority to replay its paths, even after a successful hash check.
pub(crate) fn require_user_owner(path: &Path) -> Result<(), String> {
    let elevated =
        rbu_core::ports::ElevationService::is_elevated(&crate::elevation::Win32Elevation::new());
    let sid = crate::startup::current_user_sid();
    let owner = crate::permissions::owner_sid(path);
    check_restore_owner(elevated, sid.as_deref(), owner.as_deref())
}

fn check_restore_owner(
    elevated: bool,
    sid: Option<&str>,
    owner: Option<&str>,
) -> Result<(), String> {
    if elevated {
        return Err(
            "User backups cannot be restored as administrator. Restart RBU without elevation."
                .into(),
        );
    }
    if sid.is_none() || sid != owner {
        return Err("The backup owner could not be verified as the current user.".into());
    }
    Ok(())
}

pub fn authorize_user_restore(batch: &Path) -> Result<(), String> {
    let local =
        crate::known_folders::known_folder_path(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
            .map_err(|e| e.to_string())?;
    let root = rbu_core::footprint::quarantine_root_in(&local);
    if batch.parent() != Some(root.as_path()) {
        return Err("Restore is restricted to the current user's quarantine.".into());
    }
    require_user_owner(batch)?;
    require_user_owner(&batch.join(rbu_core::quarantine::QUARANTINE_MANIFEST_FILE))
}

#[test]
fn r05_user_backup_authority() {
    let me = Some("S-1-5-21-1");
    assert!(check_restore_owner(false, me, me).is_ok());
    assert!(check_restore_owner(true, me, me).is_err());
    assert!(check_restore_owner(false, None, None).is_err());
    assert!(check_restore_owner(false, me, Some("S-1-5-21-2")).is_err());
    assert!(authorize_user_restore(&std::env::temp_dir()).is_err());
}

/// Win32 implementation of the core restore platform hooks. Registry startup
/// files use a transaction with an explicit registry view, v2 registry
/// backups use `import_verified_backup`, Startup folder items use `create_new`
/// under a pinned no-follow parent, and tasks are registered only through Task
/// Scheduler COM.
pub struct Win32QuarantinePlatform {
    paths: SystemPaths,
}

impl Win32QuarantinePlatform {
    pub fn new(paths: &SystemPaths) -> Self {
        Self {
            paths: paths.clone(),
        }
    }

    pub fn from_environment() -> Self {
        Self::new(&SystemPaths::detect())
    }

    /// Restore a verified v2 backup using the same transactions as batch recovery.
    pub fn verify_and_import_registry_backup(&self, directory: &Path) -> Result<(), String> {
        let verified = rbu_core::junk::verify_backup_directory(directory)?;
        QuarantinePlatform::import_registry_backup(self, &verified)
    }
}

impl QuarantinePlatform for Win32QuarantinePlatform {
    fn quarantine_store(&self, _: &Path) -> Result<rbu_core::quarantine::QuarantineStore, String> {
        crate::recovery::session_store()
    }

    fn import_startup_registry(
        &self,
        file: &VerifiedBackupFile,
        backup: &rbu_core::quarantine::StartupBackupRef,
    ) -> Result<(), PlatformRestoreError> {
        let root = file.path.parent().ok_or_else(|| {
            PlatformRestoreError::new(
                RestoreErrorReason::UnsafePath,
                "startup registry artifact has no parent",
            )
        })?;
        crate::regedit::import_verified_registry_backup_with_view(root, file, backup)
            .map_err(PlatformRestoreError::platform)
    }

    fn restore_startup_folder(
        &self,
        file: &VerifiedBackupFile,
        original_path: &Path,
    ) -> Result<(), PlatformRestoreError> {
        if crate::recovery::elevated() {
            crate::recovery::machine_artifact(&file.path, true)
                .map_err(PlatformRestoreError::platform)?;
        } else {
            require_user_owner(&file.path).map_err(PlatformRestoreError::platform)?;
        }
        crate::startup::restore_startup_folder_artifact(&self.paths, file, original_path)
    }

    fn restore_startup_task(
        &self,
        file: &VerifiedBackupFile,
        location: &str,
    ) -> Result<(), PlatformRestoreError> {
        if crate::recovery::elevated() {
            crate::recovery::machine_artifact(&file.path, true)
                .map_err(PlatformRestoreError::platform)?;
        } else {
            require_user_owner(&file.path).map_err(PlatformRestoreError::platform)?;
        }
        crate::startup::restore_startup_task_artifact(file, location)
    }

    fn import_registry_backup(&self, verified: &VerifiedBackup) -> Result<(), String> {
        let report = crate::regedit::import_verified_backup(verified);
        if report.failures.is_empty() && report.imported == verified.files.len() {
            return Ok(());
        }
        let detail = report
            .failures
            .iter()
            .map(|failure| format!("{}: {}", failure.path.display(), failure.message))
            .collect::<Vec<_>>()
            .join("; ");
        Err(format!(
            "imported {}/{} registry backup files{}",
            report.imported,
            verified.files.len(),
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        ))
    }

    fn capture_startup(
        &self,
        entry: &StartupEntry,
        dest_dir: &Path,
    ) -> Result<StartupCapture, String> {
        crate::startup::check_scope_privilege(entry.scope)?;
        if entry.scope == rbu_core::startup::StartupScope::Machine {
            crate::recovery::machine_startup_capture_dir(dest_dir)?;
        }
        crate::startup::capture_startup_artifact(&self.paths, entry, dest_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::update::sha256_bytes;

    fn temp_base() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let canonical = fs::canonicalize(dir.path()).unwrap();
        let text = canonical.to_string_lossy();
        // canonicalize() yields a verbatim path; quarantine accepts only the
        // same drive-absolute path a user sees, so strip the \\?\ prefix here.
        let stripped = text.strip_prefix(r"\\?\").unwrap_or(&text);
        (dir, PathBuf::from(stripped.to_string()))
    }

    /// Stop a separate process at a known boundary around the real Win32 rename.
    struct PausedMove {
        base: PathBuf,
        before: bool,
    }

    impl PausedMove {
        fn pause(&self) {
            fs::write(self.base.join("ready"), b"").unwrap();
            for _ in 0..600 {
                if self.base.join("go").exists() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            panic!("parent did not resume quarantine test");
        }
    }

    impl QuarantineMover for PausedMove {
        fn move_no_replace(
            &self,
            from: &Path,
            to: &Path,
        ) -> Result<MoveOutcome, QuarantineFsError> {
            if self.before {
                self.pause();
            }
            let outcome = Win32QuarantineMover.move_no_replace(from, to)?;
            if !self.before {
                self.pause();
            }
            Ok(outcome)
        }
    }

    #[test]
    fn batch_survives_interruption_and_rejects_concurrent_changes() {
        use rbu_core::quarantine::{
            load_manifest, purge_with_metadata, restore_quarantine_batch, QuarantineError,
            QuarantineStore,
        };
        const MODE: &str = "RBU_QUARANTINE_TEST_CHILD";
        let platform = Win32QuarantinePlatform::from_environment();
        if let Ok(mode) = std::env::var(MODE) {
            let base = std::env::current_dir().unwrap();
            let store = QuarantineStore::new(base.join("q"));
            let mut batch = store
                .open_batch(&std::env::var("RBU_TEST_BATCH").unwrap())
                .unwrap();
            let mover = PausedMove {
                base: base.clone(),
                before: mode == "before",
            };
            if mode == "restore" || mode == "mid-restore" {
                let report = restore_quarantine_batch(batch.dir(), &mover, &platform).unwrap();
                assert!(!report.has_failures());
            } else {
                batch.quarantine_file(&mover, &base.join("a")).unwrap();
            }
            return;
        }
        for mode in ["before", "after", "restore", "mid-restore"] {
            let (_temp, base) = temp_base();
            let store = QuarantineStore::new(base.join("q"));
            let mut batch = store.create_batch(Vec::new()).unwrap();
            let a = base.join("a");
            let b = base.join("b");
            let c = base.join("c");
            fs::write(&a, b"alpha").unwrap();
            fs::write(&b, b"beta").unwrap();
            fs::write(&c, b"gamma").unwrap();
            if mode.ends_with("restore") {
                batch.quarantine_file(&Win32QuarantineMover, &a).unwrap();
                batch.quarantine_file(&Win32QuarantineMover, &b).unwrap();
            }
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "quarantine::tests::batch_survives_interruption_and_rejects_concurrent_changes",
                ])
                .current_dir(&base)
                .env(MODE, mode)
                .env("RBU_TEST_BATCH", batch.batch_id())
                .spawn()
                .unwrap();
            for _ in 0..400 {
                if base.join("ready").exists() {
                    break;
                }
                assert!(
                    child.try_wait().unwrap().is_none(),
                    "child stopped before {mode}"
                );
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            assert!(base.join("ready").exists(), "did not reach {mode}");
            let busy = |error| {
                assert!(
                    matches!(error, QuarantineError::Move(QuarantineFsError::Locked(_))),
                    "{mode}: {error}"
                )
            };
            busy(
                batch
                    .quarantine_file(&Win32QuarantineMover, &c)
                    .unwrap_err(),
            );
            busy(
                restore_quarantine_batch(batch.dir(), &Win32QuarantineMover, &platform)
                    .unwrap_err(),
            );
            busy(
                purge_with_metadata(
                    batch.dir(),
                    &crate::Win32FileRemover,
                    &batch.manifest().integrity,
                )
                .unwrap_err(),
            );
            assert!(store
                .create_batch(Vec::new())
                .unwrap()
                .discard_if_empty()
                .unwrap());
            if mode == "restore" {
                fs::write(base.join("go"), b"").unwrap();
                assert!(child.wait().unwrap().success());
                assert!(batch.quarantine_file(&Win32QuarantineMover, &c).is_err());
            } else {
                child.kill().unwrap();
                child.wait().unwrap();
            }
            for _ in 0..2 {
                let reopened = store.open_batch(batch.batch_id()).unwrap();
                assert!(!reopened.manifest().pending_move);
                let report =
                    restore_quarantine_batch(batch.dir(), &Win32QuarantineMover, &platform)
                        .unwrap();
                assert!(report.errors.is_empty(), "{mode}: {:?}", report.errors);
                assert_eq!(fs::read(&a).unwrap(), b"alpha");
                assert_eq!(fs::read(&b).unwrap(), b"beta");
                assert_eq!(fs::read(&c).unwrap(), b"gamma");
                assert!(load_manifest(batch.dir())
                    .unwrap()
                    .files
                    .iter()
                    .all(|e| e.restored));
            }
        }
    }

    #[test]
    fn classifier_maps_literal_17_and_other_codes() {
        let source = Path::new(r"C:\one\a.txt");
        let destination = Path::new(r"D:\two\a.txt");
        assert!(matches!(
            classify_move_error(17, source, destination),
            QuarantineFsError::CrossVolume { .. }
        ));
        assert_eq!(ERROR_NOT_SAME_DEVICE_CODE, 17);
        assert!(matches!(
            classify_move_error(183, source, destination),
            QuarantineFsError::ConflictExists(_)
        ));
        assert!(matches!(
            classify_move_error(80, source, destination),
            QuarantineFsError::ConflictExists(_)
        ));
        assert!(matches!(
            classify_move_error(2, source, destination),
            QuarantineFsError::SourceMissing(_)
        ));
        assert!(matches!(
            classify_move_error(3, source, destination),
            QuarantineFsError::SourceMissing(_)
        ));
        assert!(matches!(
            classify_move_error(32, source, destination),
            QuarantineFsError::Locked(_)
        ));
        assert!(matches!(
            classify_move_error(33, source, destination),
            QuarantineFsError::Locked(_)
        ));
        assert!(matches!(
            classify_move_error(5, source, destination),
            QuarantineFsError::AccessDenied(_)
        ));
        assert!(matches!(
            classify_move_error(4390, source, destination),
            QuarantineFsError::RefusedReparse(_)
        ));
        assert!(matches!(
            classify_move_error(123, source, destination),
            QuarantineFsError::UnsafePath(_)
        ));
        assert!(matches!(
            classify_move_error(9999, source, destination),
            QuarantineFsError::Other(_)
        ));
    }

    #[test]
    fn same_volume_roundtrip_and_no_overwrite_conflict() {
        let (_dir, base) = temp_base();
        let work = base.join("work");
        fs::create_dir_all(&work).unwrap();
        let source = work.join("payload.txt");
        fs::write(&source, b"payload").unwrap();
        let first_destination = work.join("moved.txt");
        let mover = Win32QuarantineMover::new();

        let identity = mover
            .move_no_replace(&source, &first_destination)
            .unwrap()
            .identity()
            .expect("identity should be reported");
        assert_ne!(identity.file_id, 0);
        assert!(!source.exists());
        assert_eq!(fs::read(&first_destination).unwrap(), b"payload");

        let second_destination = work.join("moved-again.txt");
        let identity2 = mover
            .move_no_replace(&first_destination, &second_destination)
            .unwrap()
            .identity();
        assert_eq!(identity2, Some(identity), "same object keeps its identity");
        assert!(!first_destination.exists());
        assert_eq!(fs::read(&second_destination).unwrap(), b"payload");

        let conflict_source = work.join("conflict-source.txt");
        fs::write(&conflict_source, b"new").unwrap();
        let conflict_destination = work.join("conflict-destination.txt");
        fs::write(&conflict_destination, b"existing").unwrap();
        let error = mover
            .move_no_replace(&conflict_source, &conflict_destination)
            .unwrap_err();
        assert!(matches!(error, QuarantineFsError::ConflictExists(_)));
        assert_eq!(fs::read(&conflict_source).unwrap(), b"new");
        assert_eq!(fs::read(&conflict_destination).unwrap(), b"existing");
    }

    #[test]
    fn restore_move_creates_missing_parent_chain_but_refuses_junction_ancestors() {
        let (_dir, base) = temp_base();
        let source = base.join("source.txt");
        fs::write(&source, b"payload").unwrap();
        let destination = base.join("missing").join("nested").join("dest.txt");
        let mover = Win32QuarantineMover::new();
        let error = mover.move_no_replace(&source, &destination).unwrap_err();
        assert!(matches!(error, QuarantineFsError::Other(_)), "{error:?}");
        assert!(!base.join("missing").exists());

        let outcome = mover
            .move_no_replace_restore(&source, &destination)
            .unwrap();
        assert!(outcome.identity().is_some());
        assert!(!source.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"payload");

        let target = base.join("target");
        fs::create_dir_all(&target).unwrap();
        let link = base.join("linked");
        if !make_junction(&link, &target) {
            return;
        }
        let second = base.join("second.txt");
        fs::write(&second, b"keep").unwrap();
        let error = mover
            .move_no_replace_restore(&second, &link.join("child").join("dest.txt"))
            .unwrap_err();
        assert!(
            matches!(error, QuarantineFsError::RefusedReparse(_)),
            "unexpected error: {error:?}"
        );
        assert!(second.exists());
        assert!(!target.join("child").exists());
    }

    #[test]
    fn directory_move_roundtrip_with_nested_files() {
        let (_dir, base) = temp_base();
        let source = base.join("tree");
        fs::create_dir_all(source.join("sub")).unwrap();
        fs::write(source.join("sub").join("file.txt"), b"nested").unwrap();
        let destination = base.join("tree-moved");
        let mover = Win32QuarantineMover::new();
        mover.move_no_replace(&source, &destination).unwrap();
        assert!(!source.exists());
        assert_eq!(
            fs::read(destination.join("sub").join("file.txt")).unwrap(),
            b"nested"
        );
        mover.move_no_replace(&destination, &source).unwrap();
        assert!(source.join("sub").join("file.txt").is_file());
    }

    #[test]
    fn unsafe_lexical_paths_are_refused_before_filesystem_access() {
        let (_dir, base) = temp_base();
        let destination = base.join("dest.txt");
        let mover = Win32QuarantineMover::new();
        for bad in [
            r"\\server\share\file.txt",
            r"\\?\C:\file.txt",
            r"\\.\C:\file.txt",
            r"C:\folder\..\file.txt",
            r"C:\folder\.\file.txt",
            r"C:\folder\file.txt:stream",
            r"C:\folder\CON.txt",
            r"C:\folder\trailing.",
            r"C:\",
            "/relative/file.txt",
        ] {
            let error = mover
                .move_no_replace(Path::new(bad), &destination)
                .unwrap_err();
            assert!(
                matches!(error, QuarantineFsError::UnsafePath(_)),
                "path {bad:?} produced {error:?}"
            );
        }
    }

    #[cfg(windows)]
    fn make_junction(link: &Path, target: &Path) -> bool {
        if let Some(parent) = link.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        std::process::Command::new("cmd")
            .current_dir(link.parent().unwrap())
            .args(["/D", "/C", "mklink", "/J"])
            .arg(link.file_name().unwrap())
            .arg(target)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[test]
    fn refuses_source_junction_destination_junction_and_nested_reparse() {
        let (_dir, base) = temp_base();
        let target = base.join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("inside.txt"), b"inside").unwrap();
        let source_link = base.join("source-link");
        if !make_junction(&source_link, &target) {
            return;
        }
        let mover = Win32QuarantineMover::new();
        let error = mover
            .move_no_replace(&source_link.join("inside.txt"), &base.join("moved.txt"))
            .unwrap_err();
        assert!(
            matches!(error, QuarantineFsError::RefusedReparse(_)),
            "unexpected error: {error:?}"
        );
        assert!(target.join("inside.txt").exists());

        let plain_source = base.join("plain.txt");
        fs::write(&plain_source, b"plain").unwrap();
        let destination_link = base.join("dest-link");
        if !make_junction(&destination_link, &target) {
            return;
        }
        let error = mover
            .move_no_replace(&plain_source, &destination_link.join("plain.txt"))
            .unwrap_err();
        assert!(
            matches!(error, QuarantineFsError::RefusedReparse(_)),
            "unexpected error: {error:?}"
        );
        assert!(plain_source.exists());
        assert!(!target.join("plain.txt").exists());

        let tree = base.join("tree");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join("ok.txt"), b"ok").unwrap();
        let nested = tree.join("nested-link");
        if !make_junction(&nested, &target) {
            return;
        }
        let error = mover
            .move_no_replace(&tree, &base.join("tree-moved"))
            .unwrap_err();
        assert!(matches!(error, QuarantineFsError::RefusedReparse(_)));
        assert!(tree.join("ok.txt").exists());
        assert!(!base.join("tree-moved").exists());
        assert!(!target.join("nested-link").exists());
    }

    #[test]
    fn f12_elevated_restore_returns_appdata_file_without_weakening_acls() {
        if !crate::recovery::elevated() {
            return;
        }
        use rbu_core::quarantine::restore_quarantine_batch;

        fn security_bytes(path: &Path) -> Vec<u8> {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Security::{
                GetFileSecurityW, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
                PSECURITY_DESCRIPTOR,
            };
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let info = OWNER_SECURITY_INFORMATION.0 | DACL_SECURITY_INFORMATION.0;
            let mut needed = 0u32;
            // SAFETY: first call with a null buffer only asks for the size.
            unsafe {
                let _ = GetFileSecurityW(PCWSTR(wide.as_ptr()), info, None, 0, &mut needed);
            }
            assert!(needed > 0);
            let mut buf = vec![0u32; (needed as usize).div_ceil(4)];
            // SAFETY: buffer is DWORD-aligned and at least `needed` bytes;
            // path is NUL-terminated and lives across the call.
            let ok = unsafe {
                GetFileSecurityW(
                    PCWSTR(wide.as_ptr()),
                    info,
                    Some(PSECURITY_DESCRIPTOR(buf.as_mut_ptr().cast())),
                    (buf.len() * 4) as u32,
                    &mut needed,
                )
            };
            assert!(ok.as_bool());
            buf.into_iter()
                .flat_map(u32::to_le_bytes)
                .take(needed as usize)
                .collect()
        }

        let local = crate::known_folders::known_folder_path(
            &windows::Win32::UI::Shell::FOLDERID_LocalAppData,
        )
        .unwrap();
        let temp = tempfile::Builder::new()
            .prefix("RBU-AppData-Test-")
            .tempdir_in(&local)
            .unwrap();
        let vendor = temp.path().join("Vendor");
        let sub = vendor.join("Sub");
        fs::create_dir_all(&sub).unwrap();
        let original = sub.join("data.bin");
        fs::write(&original, b"appdata-payload").unwrap();
        let root_acl = security_bytes(temp.path());
        let original_acl = security_bytes(&original);

        let mut batch = crate::recovery::session_store()
            .unwrap()
            .create_active_batch(vec![])
            .unwrap();
        let batch_dir = batch.dir().to_path_buf();
        batch
            .quarantine_file(&Win32QuarantineMover::new(), &original)
            .unwrap();
        drop(batch);
        assert!(!original.exists());
        fs::remove_dir(&sub).unwrap();
        crate::recovery::authorize_restore(&batch_dir).unwrap();

        let platform = Win32QuarantinePlatform::from_environment();
        let result = restore_quarantine_batch(&batch_dir, &Win32QuarantineMover::new(), &platform);
        let _ = fs::remove_dir_all(&batch_dir);
        let report = result.unwrap();
        assert!(report.errors.is_empty(), "{report:?}");
        assert_eq!(report.files_restored, 1);
        assert_eq!(fs::read(&original).unwrap(), b"appdata-payload");
        assert_eq!(
            security_bytes(temp.path()),
            root_acl,
            "AppData parent ACL must stay unchanged"
        );
        assert_eq!(
            security_bytes(&original),
            original_acl,
            "restored file security descriptor must be preserved"
        );
    }

    #[test]
    fn startup_folder_restore_is_create_new_and_idempotent() {
        let (_dir, base) = temp_base();
        let startup_root = base.join("Startup");
        fs::create_dir_all(&startup_root).unwrap();
        let artifact_dir = base.join("artifact");
        fs::create_dir_all(&artifact_dir).unwrap();
        let artifact = artifact_dir.join("item.bin");
        fs::write(&artifact, b"shortcut-bytes").unwrap();
        let file = VerifiedBackupFile {
            file: "item.bin".into(),
            path: artifact,
            bytes: 14,
            sha256: sha256_bytes(b"shortcut-bytes"),
        };
        let original = startup_root.join("Test.lnk");
        let allowed = [startup_root.as_path()];

        crate::startup::restore_startup_folder_in(&file, &original, &allowed).unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"shortcut-bytes");

        // Same bytes already present: idempotent no-op, not a conflict.
        crate::startup::restore_startup_folder_in(&file, &original, &allowed).unwrap();

        // Different content: refusal, existing file untouched.
        fs::write(&original, b"user-changed").unwrap();
        let error =
            crate::startup::restore_startup_folder_in(&file, &original, &allowed).unwrap_err();
        assert_eq!(error.reason, RestoreErrorReason::ConflictExists);
        assert_eq!(fs::read(&original).unwrap(), b"user-changed");

        // A path outside the allowed Startup roots is refused.
        let outside = base.join("outside").join("elsewhere.lnk");
        fs::create_dir_all(outside.parent().unwrap()).unwrap();
        let error =
            crate::startup::restore_startup_folder_in(&file, &outside, &allowed).unwrap_err();
        assert_eq!(error.reason, RestoreErrorReason::UnsafePath);
        assert!(!outside.exists());
    }
}
