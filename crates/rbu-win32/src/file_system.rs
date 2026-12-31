//! File-system adapter that reports creation dates in local time.

use std::io;
use std::path::Path;

use rbu_core::ports::{DirEntryInfo, DirEntryMeta, FileSystem, RealFileSystem};

#[derive(Debug, Clone, Copy, Default)]
pub struct Win32FileSystem;

impl FileSystem for Win32FileSystem {
    fn created_date(&self, path: &Path) -> Option<time::Date> {
        let timestamp = std::fs::symlink_metadata(path).ok()?.created().ok()?;
        crate::local_date_from_system_time(timestamp)
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>> {
        RealFileSystem.read_dir(path)
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        RealFileSystem.read_to_string(path)
    }

    fn read_prefix(&self, path: &Path, limit: usize) -> io::Result<Vec<u8>> {
        RealFileSystem.read_prefix(path, limit)
    }

    fn exists(&self, path: &Path) -> bool {
        RealFileSystem.exists(path)
    }

    fn may_exist(&self, path: &Path) -> bool {
        RealFileSystem.may_exist(path)
    }

    fn is_dir(&self, path: &Path) -> bool {
        RealFileSystem.is_dir(path)
    }

    fn file_size(&self, path: &Path) -> Option<u64> {
        RealFileSystem.file_size(path)
    }

    fn is_reparse_point(&self, path: &Path) -> bool {
        RealFileSystem.is_reparse_point(path)
    }

    fn local_tree(&self, path: &Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        // Reject mapped and SUBST drives before touching an ancestor.
        crate::storage::is_local_disk_path(path)
            && path
                .ancestors()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .all(|p| {
                    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x400 == 0)
                })
    }

    fn canonicalize(&self, path: &Path) -> io::Result<std::path::PathBuf> {
        RealFileSystem.canonicalize(path)
    }

    fn read_dir_meta(&self, path: &Path) -> io::Result<Vec<DirEntryMeta>> {
        RealFileSystem.read_dir_meta(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_date_matches_the_win32_local_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("created.txt");
        std::fs::write(&path, b"x").unwrap();
        let created = std::fs::symlink_metadata(&path).unwrap().created().unwrap();
        assert_eq!(
            Win32FileSystem.created_date(&path),
            crate::local_date_from_system_time(created)
        );
    }
}
