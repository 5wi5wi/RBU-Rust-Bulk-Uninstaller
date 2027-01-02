//! Recycle-only transfers through the Windows Shell.

use std::ffi::c_void;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf};

use rbu_core::ports::{DeleteMode, FileRemover, RemoveError, RemoveOutcome};
use rbu_core::quarantine::FileIdentity;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FileBasicInfo, FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_BASIC_INFO,
    FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_INFO_BY_HANDLE_CLASS, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::{
    BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, COPYENGINE_E_RECYCLE_BIN_NOT_FOUND,
    COPYENGINE_E_RECYCLE_FORCE_NUKE, COPYENGINE_E_RECYCLE_PATH_TOO_LONG,
    COPYENGINE_E_RECYCLE_SIZE_TOO_BIG, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH, TSF_NORMAL,
};

use crate::com::with_sta_mutation;
use crate::error::Win32Error;

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32FileRemover;

impl Win32FileRemover {
    pub fn new() -> Self {
        Self
    }
}

impl FileRemover for Win32FileRemover {
    fn remove_empty_dir(&self, path: &Path) -> Result<RemoveOutcome, RemoveError> {
        let pins = open_pinned_chain(path)?;
        let target = pins
            .last()
            .ok_or_else(|| RemoveError::new(5, "invalid target"))?;
        if !target.metadata().map_err(to_io_remove_error)?.is_dir() {
            return Err(RemoveError::new(5, "expected an empty directory"));
        }
        // FileDispositionInfo rejects nonempty directories. No traversal, no
        // changes to read-only flags, no recursive fallback on error.
        set_handle_info(target, &FILE_DISPOSITION_INFO { DeleteFile: true }, path)?;
        Ok(RemoveOutcome::PermanentlyDeleted)
    }

    fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        match mode {
            DeleteMode::Permanent => remove_permanent(path),
            DeleteMode::RecycleBin => recycle_removal(path),
        }
    }
}

fn recycle_removal(path: &Path) -> Result<RemoveOutcome, RemoveError> {
    let owned = path.to_path_buf();
    with_sta_mutation(move || recycle(&owned)).map_err(recycle_failure)
}

fn recycle_failure(error: Win32Error) -> RemoveError {
    // The copy engine often returns an HRESULT with no message.
    match windows::core::HRESULT(error.code()) {
        COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => {
            RemoveError::recycle_refused("item too large for the Recycle Bin")
        }
        COPYENGINE_E_RECYCLE_BIN_NOT_FOUND => {
            RemoveError::recycle_refused("Recycle Bin unavailable on this volume")
        }
        COPYENGINE_E_RECYCLE_PATH_TOO_LONG => {
            RemoveError::recycle_refused("path too long for the Recycle Bin")
        }
        COPYENGINE_E_RECYCLE_FORCE_NUKE => {
            RemoveError::recycle_refused("Windows requested permanent deletion")
        }
        _ => RemoveError::recycle_refused(error),
    }
}

fn recycle(path: &Path) -> Result<RemoveOutcome, Win32Error> {
    validate_no_reparse(path).map_err(|error| {
        Win32Error::Message(format!(
            "refusing redirected cleanup path: {}",
            error.message
        ))
    })?;
    let pins = open_pinned_chain(path).map_err(|e| Win32Error::Message(e.message))?;
    let original = identity(
        pins.last()
            .ok_or_else(|| Win32Error::Message("missing pinned recycle target".into()))?,
    )?;
    let wide = to_wide(path);
    // SAFETY: all interfaces stay in this STA. The path is NUL-terminated
    // and the source and destination remain alive throughout the transfer.
    let moved = unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>)?;
        let source: ITransferSource = item
            .GetParent()?
            .BindToHandler(None::<&IBindCtx>, &BHID_Transfer)?;
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        // DeleteItem may silently delete permanently when the bin is full.
        // RecycleItem requests only a recycle transfer and returns its destination.
        let pins = release_target_pin(pins);
        let result = source.RecycleItem(&item, &bin, TSF_NORMAL.0 as u32)?;
        drop(pins);
        result
    };
    // SAFETY: the Shell owns the allocation until it is handed to us.
    // Copy the UTF-16 path before freeing it once with the COM allocator.
    let destination = unsafe {
        use std::os::windows::ffi::OsStringExt;
        let raw = moved.GetDisplayName(SIGDN_FILESYSPATH)?;
        if raw.is_null() {
            return Err(Win32Error::Message(
                "missing Recycle Bin destination".into(),
            ));
        }
        let path = std::ffi::OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        PathBuf::from(path)
    };
    verify_transfer(path, &destination, original)
}

/// Keep ancestor pins, but drop the target handle so the Shell can move it.
fn release_target_pin(mut pins: Vec<std::fs::File>) -> Vec<std::fs::File> {
    drop(pins.pop());
    pins
}

fn identity(file: &std::fs::File) -> Result<FileIdentity, Win32Error> {
    crate::quarantine::identity_of(file).map_err(|e| Win32Error::Message(e.to_string()))
}

fn verify_transfer(
    source: &Path,
    destination: &Path,
    original: FileIdentity,
) -> Result<RemoveOutcome, Win32Error> {
    let moved = open_component(
        destination,
        ANCESTOR_ACCESS,
        MUTABLE_SHARE | FILE_SHARE_DELETE.0,
    )
    .map_err(|e| Win32Error::Message(e.message))?;
    if identity(&moved)? != original
        || !matches!(std::fs::symlink_metadata(source), Err(error) if error.kind() == io::ErrorKind::NotFound)
    {
        return Err(Win32Error::Message(
            "Recycle Bin transfer could not be verified".into(),
        ));
    }
    Ok(RemoveOutcome::Recycled)
}

fn remove_permanent(path: &Path) -> Result<RemoveOutcome, RemoveError> {
    validate_no_reparse(path)?;
    let mut pins = open_pinned_chain(path)?;
    let target = pins.pop().ok_or_else(|| {
        RemoveError::new(
            ERROR_ACCESS_DENIED.0 as i32,
            "refusing to delete a drive root",
        )
    })?;
    delete_handle_tree(target, path)?;
    drop(pins);
    Ok(RemoveOutcome::PermanentlyDeleted)
}

fn validate_no_reparse(path: &Path) -> Result<(), RemoveError> {
    let metadata = std::fs::symlink_metadata(path).map_err(to_io_remove_error)?;
    if is_reparse_point(&metadata) {
        return Err(RemoveError::new(
            ERROR_ACCESS_DENIED.0 as i32,
            format!(
                "refusing to permanently delete the reparse point {}",
                path.display()
            ),
        ));
    }
    if metadata.is_dir() {
        ensure_no_reparse_points(path)?;
    }
    Ok(())
}

/// Traverse-only ancestors need just their attributes; a parent folder the user
/// can enter but not read must still pin.
const ANCESTOR_ACCESS: u32 = FILE_READ_ATTRIBUTES.0;
/// The leaf and its children are deleted through their own handles, and
/// `FILE_WRITE_ATTRIBUTES` lets `mark_delete` clear the read-only bit first.
const TARGET_ACCESS: u32 = GENERIC_READ.0 | DELETE.0 | FILE_WRITE_ATTRIBUTES.0;
/// Mutable components: no `FILE_SHARE_DELETE`, so nothing can rename them away.
const MUTABLE_SHARE: u32 = FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0;

fn open_component(path: &Path, access: u32, share: u32) -> Result<std::fs::File, RemoveError> {
    let flags = FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0;
    let file = std::fs::File::options()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(flags)
        .open(path)
        .map_err(to_io_remove_error)?;
    let metadata = file.metadata().map_err(to_io_remove_error)?;
    if is_reparse_point(&metadata) {
        return Err(RemoveError::new(
            ERROR_ACCESS_DENIED.0 as i32,
            format!(
                "refusing to permanently delete the reparse point {}",
                path.display()
            ),
        ));
    }
    Ok(file)
}

/// Open the drive root, every ancestor, and the target with
/// `FILE_FLAG_OPEN_REPARSE_POINT`. Only the drive root allows `FILE_SHARE_DELETE`:
/// it is immutable, and refusing it would fail with a spurious sharing violation.
///
/// Holding these handles pins every component against rename/replacement while
/// the leaf is deleted through its own handle; a junction swapped into any
/// component is opened as a reparse point and refused rather than followed.
fn open_pinned_chain(path: &Path) -> Result<Vec<std::fs::File>, RemoveError> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(RemoveError::new(
            ERROR_ACCESS_DENIED.0 as i32,
            "refusing to delete a relative or non-drive path",
        ));
    };
    let (drive, verbatim) = match prefix.kind() {
        std::path::Prefix::Disk(drive) if drive.is_ascii_alphabetic() => (drive, false),
        std::path::Prefix::VerbatimDisk(drive) if drive.is_ascii_alphabetic() => (drive, true),
        _ => {
            return Err(RemoveError::new(
                ERROR_ACCESS_DENIED.0 as i32,
                "refusing to delete a device or network path",
            ))
        }
    };
    if components.next() != Some(Component::RootDir) || components.next().is_none() {
        return Err(RemoveError::new(
            ERROR_ACCESS_DENIED.0 as i32,
            "refusing to delete a drive root or malformed path",
        ));
    }
    let mut parts = vec![path
        .components()
        .nth(2)
        .and_then(|component| match component {
            Component::Normal(name) => Some(name.to_os_string()),
            _ => None,
        })
        .ok_or_else(|| RemoveError::new(ERROR_ACCESS_DENIED.0 as i32, "invalid path component"))?];
    for component in components {
        let Component::Normal(name) = component else {
            return Err(RemoveError::new(
                ERROR_ACCESS_DENIED.0 as i32,
                "refusing to delete a path with a non-normal component",
            ));
        };
        parts.push(name.to_os_string());
    }

    let mut current = if verbatim {
        PathBuf::from(format!(r"\\?\{}:\", drive as char))
    } else {
        PathBuf::from(format!(r"{}:\", drive as char))
    };
    let mut pins = Vec::with_capacity(parts.len() + 1);
    pins.push(open_component(
        &current,
        ANCESTOR_ACCESS,
        MUTABLE_SHARE | FILE_SHARE_DELETE.0,
    )?);
    for (index, part) in parts.iter().enumerate() {
        current.push(part);
        let is_target = index + 1 == parts.len();
        let access = if is_target {
            TARGET_ACCESS
        } else {
            ANCESTOR_ACCESS
        };
        pins.push(open_component(&current, access, MUTABLE_SHARE)?);
    }
    Ok(pins)
}

fn delete_handle_tree(handle: std::fs::File, path: &Path) -> Result<(), RemoveError> {
    let metadata = handle.metadata().map_err(to_io_remove_error)?;
    if metadata.is_dir() {
        let children: Vec<PathBuf> = std::fs::read_dir(path)
            .map_err(to_io_remove_error)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<_>>()
            .map_err(to_io_remove_error)?;
        for child_path in children {
            let child = open_component(&child_path, TARGET_ACCESS, MUTABLE_SHARE)?;
            delete_handle_tree(child, &child_path)?;
        }
    }
    mark_delete(&handle, path)?;
    drop(handle);
    Ok(())
}

/// Delete only the file already opened and authenticated by the restart reader.
pub fn consume_handoff(file: &std::fs::File, path: &Path) -> Result<(), RemoveError> {
    set_handle_info(file, &FILE_DISPOSITION_INFO { DeleteFile: true }, path)
}

fn mark_delete(handle: &std::fs::File, path: &Path) -> Result<(), RemoveError> {
    clear_readonly(handle, path)?;
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    set_handle_info(handle, &disposition, path)
}

/// Binds a Win32 information struct to the `FILE_INFO_BY_HANDLE_CLASS` that
/// `SetFileInformationByHandle` expects for it. Private, so only the structs
/// listed below can be passed.
trait HandleInfo {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS;
}

impl HandleInfo for FILE_DISPOSITION_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileDispositionInfo;
}

impl HandleInfo for FILE_BASIC_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileBasicInfo;
}

/// `FileDispositionInfo` fails with `ERROR_ACCESS_DENIED` on a read-only file,
/// so the bit is cleared through the same pinned handle first.
fn clear_readonly(handle: &std::fs::File, path: &Path) -> Result<(), RemoveError> {
    use std::os::windows::fs::MetadataExt;

    let attributes = handle
        .metadata()
        .map_err(to_io_remove_error)?
        .file_attributes();
    if attributes & FILE_ATTRIBUTE_READONLY == 0 {
        return Ok(());
    }
    // Keep only the bits `FileBasicInfo` accepts (`FILE_ATTRIBUTE_DIRECTORY`
    // and similar are not settable). Zero FileAttributes means "leave
    // unchanged", so an otherwise-empty word becomes FILE_ATTRIBUTE_NORMAL;
    // zero timestamps also keep their values.
    let cleared = match (attributes & FILE_ATTRIBUTE_SETTABLE) & !FILE_ATTRIBUTE_READONLY {
        0 => FILE_ATTRIBUTE_NORMAL,
        value => value,
    };
    let info = FILE_BASIC_INFO {
        CreationTime: 0,
        LastAccessTime: 0,
        LastWriteTime: 0,
        ChangeTime: 0,
        FileAttributes: cleared,
    };
    set_handle_info(handle, &info, path)
}

fn set_handle_info<T: HandleInfo>(
    handle: &std::fs::File,
    info: &T,
    path: &Path,
) -> Result<(), RemoveError> {
    // SAFETY: `handle` is a live handle owned by the caller and opened with the
    // access the class needs. `info` is a `T` that outlives the call, and
    // `T::CLASS` is the class whose buffer layout `T` is, per the private
    // `HandleInfo` impls above.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(handle.as_raw_handle()),
            T::CLASS,
            info as *const T as *const c_void,
            std::mem::size_of::<T>() as u32,
        )
    }
    .map_err(|error| {
        RemoveError::new(
            error.code().0,
            format!(
                "cannot update {} through its pinned handle: {error}",
                path.display()
            ),
        )
    })
}

/// Refuse a tree containing any symlink or junction before deleting anything.
///
/// The caller has already checked the top-level path; a nested directory can
/// still have been swapped to a reparse point after scanning. Refusing the
/// whole tree keeps a junction target outside the intended root untouched.
fn ensure_no_reparse_points(root: &Path) -> Result<(), RemoveError> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let metadata = std::fs::symlink_metadata(&path).map_err(to_io_remove_error)?;
        if is_reparse_point(&metadata) {
            return Err(RemoveError::new(
                ERROR_ACCESS_DENIED.0 as i32,
                format!(
                    "refusing to permanently delete a tree containing the reparse point {}",
                    path.display()
                ),
            ));
        }
        if metadata.is_dir() {
            for entry in std::fs::read_dir(&path).map_err(to_io_remove_error)? {
                stack.push(entry.map_err(to_io_remove_error)?.path());
            }
        }
    }
    Ok(())
}

/// `FILE_ATTRIBUTE_REPARSE_POINT`; a symlink or junction carries this flag.
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
/// READONLY|HIDDEN|SYSTEM|ARCHIVE|NORMAL|TEMPORARY|OFFLINE|NOT_CONTENT_INDEXED.
const FILE_ATTRIBUTE_SETTABLE: u32 = 0x31A7;

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

fn to_io_remove_error(error: std::io::Error) -> RemoveError {
    RemoveError::new(error.raw_os_error().unwrap_or(0), error.to_string())
}

fn to_wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Junctions need no elevation, unlike symlinks, so this test runs anywhere.
    fn create_junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    #[test]
    fn remove_permanent_refuses_a_junction_instead_of_deleting_its_target() {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("target");
        std::fs::create_dir(&target).expect("target dir");
        let sentinel = target.join("keep.txt");
        std::fs::write(&sentinel, b"keep").expect("sentinel");

        let link = dir.path().join("link");
        if !create_junction(&link, &target) {
            return; // Junctions are unavailable in this environment.
        }

        let error = remove_permanent(&link).expect_err("a junction must be refused");
        assert!(error.to_string().contains("reparse point"), "{error}");
        assert!(link.exists(), "the junction itself must survive");
        assert_eq!(
            std::fs::read(&sentinel).expect("sentinel survived"),
            b"keep"
        );
    }

    #[test]
    fn remove_permanent_aborts_after_a_directory_is_swapped_to_a_junction() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("cleanup");
        let candidate = root.join("app");
        std::fs::create_dir_all(&candidate).expect("candidate dir");
        let metadata = std::fs::symlink_metadata(&candidate).expect("scan metadata");
        assert!(!is_reparse_point(&metadata), "the scan saw a real folder");

        let canary = dir.path().join("canary");
        std::fs::create_dir(&canary).expect("canary dir");
        let sentinel = canary.join("keep.txt");
        std::fs::write(&sentinel, b"keep").expect("canary payload");

        std::fs::remove_dir(&candidate).expect("remove scanned folder");
        if !create_junction(&candidate, &canary) {
            return; // Junctions are unavailable in this environment.
        }

        let error = Win32FileRemover::new()
            .remove(&candidate, DeleteMode::Permanent)
            .expect_err("the swapped junction must be refused");
        assert!(error.to_string().contains("reparse point"), "{error}");
        assert_eq!(
            std::fs::read(&sentinel).expect("canary payload survived"),
            b"keep"
        );
        assert_eq!(
            std::fs::metadata(&sentinel).expect("canary metadata").len(),
            4
        );
    }

    #[test]
    fn remove_permanent_aborts_on_a_nested_junction_without_touching_its_target() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("cleanup");
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("nested dir");
        let canary = dir.path().join("canary");
        std::fs::create_dir(&canary).expect("canary dir");
        let sentinel = canary.join("keep.txt");
        std::fs::write(&sentinel, b"keep").expect("canary payload");

        std::fs::remove_dir(&nested).expect("remove scanned nested folder");
        if !create_junction(&nested, &canary) {
            return; // Junctions are unavailable in this environment.
        }

        let sibling = root.join("sibling.txt");
        std::fs::write(&sibling, b"sibling").expect("sibling file");

        let error = Win32FileRemover::new()
            .remove(&root, DeleteMode::Permanent)
            .expect_err("a nested junction must be refused");
        assert!(error.to_string().contains("reparse point"), "{error}");
        assert_eq!(
            std::fs::read(&sentinel).expect("canary payload survived"),
            b"keep"
        );
        assert!(nested.exists(), "the junction itself must survive");
        assert!(sibling.exists(), "a sibling must survive the refusal");
    }

    #[test]
    fn remove_permanent_refuses_a_file_symlink() {
        use std::os::windows::fs::symlink_file;

        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("target.txt");
        std::fs::write(&target, b"keep").expect("target file");
        let link = dir.path().join("link.txt");
        if symlink_file(&target, &link).is_err() {
            return; // Developer Mode is off.
        }

        let error = remove_permanent(&link).expect_err("a symlink must be refused");
        assert!(error.to_string().contains("reparse point"), "{error}");
        assert_eq!(std::fs::read(&target).expect("target survived"), b"keep");
    }

    #[test]
    fn remove_permanent_still_deletes_regular_files_and_trees() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("plain.txt");
        std::fs::write(&file, b"x").expect("file");
        assert_eq!(
            remove_permanent(&file).expect("file removed"),
            RemoveOutcome::PermanentlyDeleted
        );
        assert!(!file.exists());

        let tree = dir.path().join("nested");
        std::fs::create_dir_all(tree.join("deeper")).expect("tree");
        std::fs::write(tree.join("deeper").join("payload.bin"), b"x").expect("payload");
        assert_eq!(
            remove_permanent(&tree).expect("tree removed"),
            RemoveOutcome::PermanentlyDeleted
        );
        assert!(!tree.exists());
    }

    #[test]
    fn remove_permanent_deletes_a_directory_holding_a_read_only_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let tree = dir.path().join("locked");
        std::fs::create_dir(&tree).expect("tree");
        let file = tree.join("read-only.txt");
        std::fs::write(&file, b"x").expect("file");
        let mut permissions = std::fs::metadata(&file).expect("metadata").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).expect("read-only");

        assert_eq!(
            Win32FileRemover::new()
                .remove(&tree, DeleteMode::Permanent)
                .expect("read-only tree removed"),
            RemoveOutcome::PermanentlyDeleted
        );
        assert!(!tree.exists());
    }

    #[test]
    fn recycle_verifies_same_file_after_transfer() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("target");
        std::fs::write(&source, b"sentinel").unwrap();
        let id = identity(&std::fs::File::open(&source).unwrap()).unwrap();
        std::fs::rename(&source, &target).unwrap();
        assert_eq!(
            verify_transfer(&source, &target, id).unwrap(),
            RemoveOutcome::Recycled
        );
        std::fs::write(&source, b"replacement").unwrap();
        assert!(verify_transfer(&source, &target, id).is_err());
    }

    #[test]
    fn recycle_rejects_missing_or_unrelated_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("target");
        std::fs::write(&source, b"sentinel").unwrap();
        let id = identity(&std::fs::File::open(&source).unwrap()).unwrap();
        std::fs::rename(&source, dir.path().join("other")).unwrap();
        assert!(verify_transfer(&source, &target, id).is_err());
        std::fs::write(&target, b"sentinel").unwrap();
        assert!(verify_transfer(&source, &target, id).is_err());
    }

    #[test]
    fn recycle_refusal_never_looks_like_a_lock_or_absence() {
        for code in [
            5,
            2,
            32,
            COPYENGINE_E_RECYCLE_SIZE_TOO_BIG.0,
            COPYENGINE_E_RECYCLE_BIN_NOT_FOUND.0,
        ] {
            let error = Win32Error::Windows {
                code,
                message: "refused".into(),
            };
            let refused = recycle_failure(error);
            assert!(!refused.is_sharing_violation());
            assert!(!refused.is_not_found());
        }
    }

    #[test]
    fn empty_only_never_removes_new_contents() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("Reviewed");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("work.pdf");
        std::fs::write(&file, b"keep").unwrap();
        let remover = super::Win32FileRemover::new();
        assert!(rbu_core::FileRemover::remove_empty_dir(&remover, &dir).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"keep");
        std::fs::remove_file(file).unwrap();
        rbu_core::FileRemover::remove_empty_dir(&remover, &dir).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn recycle_releases_the_target_pin_but_keeps_ancestor_pins() {
        let temp = tempfile::tempdir().unwrap();
        let leaf = temp.path().join("leaf.txt");
        std::fs::write(&leaf, b"payload").unwrap();
        let pins = release_target_pin(open_pinned_chain(&leaf).unwrap());
        let opened = std::fs::OpenOptions::new()
            .access_mode(DELETE.0)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
            .open(&leaf);
        assert!(opened.is_ok(), "target pin still held: {opened:?}");
        assert!(
            !pins.is_empty(),
            "ancestor pins must remain held while the Shell recycles the leaf"
        );
    }

    #[test]
    fn r21_open_pinned_chain_accepts_verbatim_disk_paths() {
        let temp = tempfile::tempdir().unwrap();
        let leaf = temp.path().join("verbatim.txt");
        std::fs::write(&leaf, b"ok").unwrap();
        let verbatim = std::fs::canonicalize(&leaf).unwrap();
        assert!(verbatim.to_string_lossy().starts_with(r"\\?\"));
        let pins = open_pinned_chain(&verbatim).expect("verbatim disk path must pin");
        assert!(pins.len() >= 2);
    }
}
