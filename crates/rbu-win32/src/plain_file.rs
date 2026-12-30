//! Handle-checked reads and atomic writes for RBU-owned cache files.
//!
//! Cache I/O is disabled while RBU is elevated: the cache lives in a
//! user-writable directory, so an elevated process must not follow a swapped
//! junction into a protected location.
//!
//! shortcut: ancestor and leaf checks are handle-based but separate from the
//! final create/rename path, so a same-user swap can race a non-elevated
//! process; use handle-relative renames if elevated cache I/O is ever enabled.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::size_of;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path};

use rbu_core::ports::ElevationService;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_DEVICE,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

use crate::elevation::Win32Elevation;

fn refused(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn cache_io_allowed(elevation: &dyn ElevationService) -> io::Result<()> {
    if elevation.is_elevated() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "cache I/O is disabled for elevated processes",
        ));
    }
    Ok(())
}

fn allowed_attributes(attributes: u32, directory: bool) -> bool {
    let skip = FILE_ATTRIBUTE_REPARSE_POINT.0
        | FILE_ATTRIBUTE_DEVICE.0
        | FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
    attributes != 0
        && attributes & skip == 0
        && (attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0) == directory
}

fn checked_attributes(file: &File, directory: bool) -> io::Result<()> {
    let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: file owns the handle for the call and tag is the exact writable
    // output type for FileAttributeTagInfo.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            (&raw mut tag).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )?;
    }
    if !allowed_attributes(tag.FileAttributes, directory) || tag.ReparseTag != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "refusing a directory, reparse point, or unsafe file attributes",
        ));
    }
    Ok(())
}

fn open_metadata(path: &Path, directory: bool) -> io::Result<File> {
    // DIRECTORY semantics let a directory reparse point be opened as the leaf
    // so checked_attributes rejects it instead of the OS denying the open.
    let flags =
        FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_BACKUP_SEMANTICS;
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(flags.0)
        .open(path)?;
    checked_attributes(&file, directory)?;
    Ok(file)
}

fn validate_existing_ancestors(path: &Path) -> io::Result<()> {
    for ancestor in path.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            break;
        }
        match open_metadata(ancestor, true) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn ensure_plain_parent(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| refused("cache path has no parent directory"))?;
    validate_existing_ancestors(path)?;
    if open_metadata(parent, true).is_ok() {
        return Ok(());
    }
    let mut missing = Vec::new();
    let mut current = parent;
    loop {
        match std::fs::symlink_metadata(current) {
            Ok(metadata) => {
                if !metadata.is_dir()
                    || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
                {
                    return Err(refused("refusing a reparse point or non-directory parent"));
                }
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                missing.push(current.to_path_buf());
                current = current
                    .parent()
                    .ok_or_else(|| refused("no existing parent"))?;
            }
            Err(error) => return Err(error),
        }
    }
    for directory in missing.into_iter().rev() {
        match std::fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        open_metadata(&directory, true)?;
    }
    open_metadata(parent, true).map(|_| ())
}

fn validate_leaf(path: &Path) -> io::Result<()> {
    match open_metadata(path, false) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Read a plain file after validating every existing ancestor and the leaf
/// with no-follow handles. The byte cap bounds allocation before parsing.
pub fn read_bounded_file(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    read_bounded_file_with_elevation(path, max_bytes, &Win32Elevation::new())
}

/// Read a plain file using the supplied elevation policy.
pub fn read_bounded_file_with_elevation(
    path: &Path,
    max_bytes: u64,
    elevation: &dyn ElevationService,
) -> io::Result<Vec<u8>> {
    cache_io_allowed(elevation)?;
    read_plain(path, max_bytes)
}

fn read_plain(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(refused("cache path must be absolute without '..'"));
    }
    validate_existing_ancestors(path)?;
    validate_leaf(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL).0)
        .open(path)?;
    checked_attributes(&file, false)?;
    let len = file.metadata()?.len();
    if len > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "cache file exceeds the byte cap",
        ));
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "cache file exceeds the byte cap",
        ));
    }
    Ok(bytes)
}

fn remove_plain_file(path: &Path) -> io::Result<()> {
    match open_metadata(path, false) {
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Replace `path` through a same-directory exclusive temp file: validate the
/// parent chain, write the temp with sync_all, then rename over the target.
/// A failed write removes only the temp and leaves an existing target intact.
pub fn write_atomic_file(path: &Path, temp_path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_file_with_elevation(path, temp_path, bytes, &Win32Elevation::new())
}

/// Replace `path` atomically using the supplied elevation policy.
pub fn write_atomic_file_with_elevation(
    path: &Path,
    temp_path: &Path,
    bytes: &[u8],
    elevation: &dyn ElevationService,
) -> io::Result<()> {
    cache_io_allowed(elevation)?;
    let name_ok = |p: &Path| {
        p.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                !name.is_empty()
                    && !name.contains(['/', '\\', '"'])
                    && !name.chars().any(char::is_control)
            })
    };
    if !path.is_absolute()
        || !temp_path.is_absolute()
        || path
            .components()
            .chain(temp_path.components())
            .any(|component| matches!(component, Component::ParentDir))
        || !name_ok(path)
        || !name_ok(temp_path)
    {
        return Err(refused("cache path must be absolute without '..'"));
    }
    let parent = path.parent();
    if parent.is_none() || parent != temp_path.parent() || path == temp_path {
        return Err(refused("cache temp must be a sibling of the cache file"));
    }
    ensure_plain_parent(path)?;
    validate_leaf(path)?;
    remove_plain_file(temp_path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL).0)
        .open(temp_path)?;
    let result = (|| {
        checked_attributes(&file, false)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(temp_path, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp_path);
    }
    result
}

const STATE_LIMIT: u64 = 32 * 1024 * 1024;

/// Keep ancestors pinned against replacement for the duration of a state transaction.
fn state_parents(path: &Path, create: bool) -> io::Result<Vec<File>> {
    if !crate::storage::is_local_disk_path(path) || path.file_name().is_none() {
        return Err(refused("Expected a plain local state file"));
    }
    let mut pins = Vec::new();
    for dir in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let open = || {
            OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES.0)
                .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
                .custom_flags(
                    (FILE_FLAG_OPEN_REPARSE_POINT
                        | FILE_FLAG_OPEN_NO_RECALL
                        | FILE_FLAG_BACKUP_SEMANTICS)
                        .0,
                )
                .open(dir)
        };
        let pin = match open() {
            Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                if let Err(e) = std::fs::create_dir(dir) {
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e);
                    }
                }
                open()?
            }
            result => result?,
        };
        checked_attributes(&pin, true)?;
        pins.push(pin);
    }
    Ok(pins)
}

pub fn read_state(path: &Path) -> io::Result<String> {
    let _pins = state_parents(path, false)?;
    String::from_utf8(read_plain(path, STATE_LIMIT)?)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// A stable sidecar lock serializes read/merge/replace across RBU processes.
pub struct StateLock<'a> {
    path: &'a Path,
    _lock: File,
    _parents: Vec<File>,
}
impl<'a> StateLock<'a> {
    pub fn acquire(path: &'a Path) -> io::Result<Self> {
        let parents = state_parents(path, true)?;
        let mut name = path.as_os_str().to_owned();
        name.push(".lock");
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL).0)
            .open(name)?;
        checked_attributes(&lock, false)?;
        lock.lock()?;
        validate_leaf(path)?;
        Ok(Self {
            path,
            _lock: lock,
            _parents: parents,
        })
    }

    pub fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() as u64 > STATE_LIMIT {
            return Err(refused("state file too large"));
        }
        self.write_with(|f| f.write_all(bytes))
    }

    fn write_with(&self, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        use std::hash::BuildHasher;
        let nonce = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
        let temp = self.path.with_extension(format!("{nonce:016x}.tmp"));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&temp)?;
        let result = (|| {
            checked_attributes(&file, false)?;
            write(&mut file)?;
            file.sync_all()?;
            drop(file);
            validate_leaf(self.path)?;
            std::fs::rename(&temp, self.path)
        })();
        if result.is_err() {
            let _ = remove_plain_file(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeElevation(bool);

    impl ElevationService for FakeElevation {
        fn is_elevated(&self) -> bool {
            self.0
        }

        fn relaunch_elevated(
            &self,
            _: &Path,
            _: &[String],
        ) -> Result<(), rbu_core::ElevationError> {
            unreachable!()
        }

        fn spawn_elevated(&self, _: &Path, _: &[String]) -> Result<(), rbu_core::ElevationError> {
            unreachable!()
        }
    }

    fn write_temp(path: &Path, text: &str) {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .unwrap();
        (&file).write_all(text.as_bytes()).unwrap();
        file.sync_all().unwrap();
    }

    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) {
        let status = std::process::Command::new("cmd")
            .args([
                "/D",
                "/C",
                "mklink",
                "/J",
                link.to_str().unwrap(),
                target.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "junction creation failed");
    }

    #[test]
    fn round_trip_and_atomic_replace_leave_hard_links_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("storage-cache.json");
        let temp = dir.path().join("storage-cache.json.tmp");
        let original = dir.path().join("original.bin");
        std::fs::write(&original, "original").unwrap();
        std::fs::hard_link(&original, &path).unwrap();

        let elevation = FakeElevation(false);
        write_atomic_file_with_elevation(&path, &temp, b"new-cache", &elevation).unwrap();
        assert_eq!(
            read_bounded_file_with_elevation(&path, 1024, &elevation).unwrap(),
            b"new-cache"
        );
        assert_eq!(std::fs::read(&original).unwrap(), b"original");
        assert!(!temp.exists());

        write_atomic_file_with_elevation(&path, &temp, b"replaced", &elevation).unwrap();
        assert_eq!(
            read_bounded_file_with_elevation(&path, 1024, &elevation).unwrap(),
            b"replaced"
        );
        assert!(
            read_bounded_file_with_elevation(&path, 4, &elevation).is_err(),
            "byte cap is enforced"
        );
    }

    #[test]
    fn refuses_junctioned_parent_and_leaf() {
        let elevation = FakeElevation(false);
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("Outside");
        std::fs::create_dir_all(&outside).unwrap();
        let outside_cache = outside.join("storage-cache.json");
        std::fs::write(&outside_cache, "outside").unwrap();
        let link_dir = dir.path().join("rbu");
        junction(&link_dir, &outside);

        let via_junction = link_dir.join("storage-cache.json");
        let error = read_bounded_file_with_elevation(&via_junction, 1024, &elevation).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::PermissionDenied);
        let error = write_atomic_file_with_elevation(
            &via_junction,
            &link_dir.join("storage-cache.json.tmp"),
            b"overwrite",
            &elevation,
        )
        .unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read(&outside_cache).unwrap(), b"outside");

        let leaf_dir = dir.path().join("Leaf");
        std::fs::create_dir_all(&leaf_dir).unwrap();
        std::fs::write(leaf_dir.join("target"), "target").unwrap();
        let leaf = dir.path().join("leaf-cache.json");
        junction(&leaf, &leaf_dir.join("target"));
        let error = read_bounded_file_with_elevation(&leaf, 1024, &elevation).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::PermissionDenied, "{error:?}");
        let error = write_atomic_file_with_elevation(
            &leaf,
            &dir.path().join("leaf-cache.json.tmp"),
            b"x",
            &elevation,
        )
        .unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(!dir.path().join("leaf-cache.json.tmp").exists());
    }

    #[test]
    fn stale_plain_temp_is_replaced_but_directory_temp_is_refused() {
        let elevation = FakeElevation(false);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("storage-cache.json");
        let temp = dir.path().join("storage-cache.json.tmp");
        write_temp(&temp, "stale");
        write_atomic_file_with_elevation(&path, &temp, b"fresh", &elevation).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"fresh");

        std::fs::create_dir(&temp).unwrap();
        assert!(write_atomic_file_with_elevation(&path, &temp, b"again", &elevation).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"fresh");
    }

    #[test]
    fn elevated_process_refuses_read_and_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("storage-cache.json");
        let temp = dir.path().join("storage-cache.json.tmp");
        let elevation = FakeElevation(true);

        let read_error = read_bounded_file_with_elevation(&path, 1024, &elevation).unwrap_err();
        assert_eq!(read_error.kind(), io::ErrorKind::PermissionDenied);
        let write_error =
            write_atomic_file_with_elevation(&path, &temp, b"x", &elevation).unwrap_err();
        assert_eq!(write_error.kind(), io::ErrorKind::PermissionDenied);
        assert!(!path.exists());
        assert!(!temp.exists());
    }

    #[test]
    fn state_survives_full_disk_denied_write_and_locked_destination() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        let tx = StateLock::acquire(&path).unwrap();
        tx.replace(b"old").unwrap();
        for code in [112, 5] {
            assert!(tx
                .write_with(|f| {
                    f.write_all(b"partial")?;
                    Err(io::Error::from_raw_os_error(code))
                })
                .is_err());
            assert_eq!(read_state(&path).unwrap(), "old");
        }
        let held = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&path)
            .unwrap();
        assert!(tx.replace(b"new").is_err());
        drop(held);
        assert_eq!(read_state(&path).unwrap(), "old");
        tx.replace(b"new").unwrap();
        assert_eq!(read_state(&path).unwrap(), "new");
    }
}
