//! Hashing and plain-file helpers for quarantine (safe Rust, no unsafe).

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::Path;

use crate::update::Sha256Digest;

use super::path::is_reparse;
use super::{QuarantineError, QuarantineFsError};

const HASH_CHUNK: usize = 64 * 1024;
/// Maximum directory nesting depth hashed when fingerprinting a quarantined tree.
pub(crate) const MAX_TREE_DEPTH: usize = 64;
/// Maximum total entries visited when fingerprinting a quarantined tree.
pub(crate) const MAX_TREE_ENTRIES: usize = 100_000;

/// Open a regular file without following a reparse point and verify the
/// handle itself refers to a plain file.
pub(crate) fn open_plain_file(path: &Path) -> Result<File, QuarantineError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if is_reparse(&metadata) {
        return Err(QuarantineError::RefusedReparse(path.display().to_string()));
    }
    if !metadata.is_file() {
        return Err(QuarantineError::UnsafePath(format!(
            "not a regular file: {}",
            path.display()
        )));
    }
    Ok(file)
}

fn hash_reader(mut reader: impl Read) -> Result<(u64, String), QuarantineError> {
    let mut hasher = Sha256Digest::new();
    let mut buffer = [0u8; HASH_CHUNK];
    let mut total = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or_else(|| QuarantineError::Verify("file size overflow".into()))?;
        hasher.update(&buffer[..read]);
    }
    Ok((total, hasher.finish_hex()))
}

// Preserve the exact path that could not be read. In particular a lock on
// one descendant must never authorize scheduling the entire parent tree.
pub(super) fn read_error(path: &Path, error: std::io::Error) -> QuarantineError {
    match error.raw_os_error() {
        #[cfg(windows)]
        Some(32 | 33) => QuarantineFsError::Locked(path.to_owned()).into(),
        _ if error.kind() == std::io::ErrorKind::PermissionDenied => {
            QuarantineFsError::AccessDenied(path.to_owned()).into()
        }
        _ => QuarantineError::Io(error),
    }
}

/// Size and SHA-256 of a plain file, read through one no-follow handle.
pub(crate) fn file_digest(path: &Path) -> Result<(u64, String), QuarantineError> {
    open_plain_file(path)
        .and_then(hash_reader)
        .map_err(|error| match error {
            QuarantineError::Io(error) => read_error(path, error),
            other => other,
        })
}

/// SHA-256 of a plain file.
pub fn sha256_file(path: &Path) -> Result<String, QuarantineError> {
    Ok(file_digest(path)?.1)
}

struct TreeDigest {
    entries_seen: usize,
    hasher: Sha256Digest,
    total: u64,
}

fn walk_tree(
    root: &Path,
    directory: &Path,
    depth: usize,
    max_depth: usize,
    max_entries: usize,
    cancel: &dyn Fn() -> bool,
    digest: &mut TreeDigest,
) -> Result<(), QuarantineError> {
    if cancel() {
        return Err(QuarantineError::Verify("directory digest cancelled".into()));
    }
    if depth > max_depth {
        return Err(QuarantineError::UnsafePath(format!(
            "directory tree exceeds maximum nesting depth ({max_depth})"
        )));
    }
    let mut entries: Vec<(Vec<u8>, fs::DirEntry)> = Vec::new();
    for entry in fs::read_dir(directory)? {
        if cancel() {
            return Err(QuarantineError::Verify("directory digest cancelled".into()));
        }
        let entry = entry?;
        digest.entries_seen = digest
            .entries_seen
            .checked_add(1)
            .ok_or_else(|| QuarantineError::Verify("tree entry count overflow".into()))?;
        if digest.entries_seen > max_entries {
            return Err(QuarantineError::Verify(format!(
                "directory tree exceeds maximum entry limit ({max_entries})"
            )));
        }
        entries.push((entry.file_name().as_encoded_bytes().to_vec(), entry));
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    for (_, entry) in entries {
        if cancel() {
            return Err(QuarantineError::Verify("directory digest cancelled".into()));
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|e| read_error(&path, e))?;
        if is_reparse(&metadata) {
            return Err(QuarantineError::RefusedReparse(path.display().to_string()));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| QuarantineError::UnsafePath("tree escape".into()))?;
        let relative = relative.as_os_str().as_encoded_bytes();
        if metadata.is_dir() {
            digest.hasher.update(b"D\0");
            digest.hasher.update(&(relative.len() as u64).to_le_bytes());
            digest.hasher.update(relative);
            walk_tree(
                root,
                &path,
                depth + 1,
                max_depth,
                max_entries,
                cancel,
                digest,
            )?;
        } else if metadata.is_file() {
            let (size, file_hash) = file_digest(&path)?;
            digest.hasher.update(b"F\0");
            digest.hasher.update(&(relative.len() as u64).to_le_bytes());
            digest.hasher.update(relative);
            digest.hasher.update(&size.to_le_bytes());
            digest.hasher.update(file_hash.as_bytes());
            digest.total = digest
                .total
                .checked_add(size)
                .ok_or_else(|| QuarantineError::Verify("tree size overflow".into()))?;
        } else {
            return Err(QuarantineError::UnsafePath(format!(
                "unsupported entry in tree: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Deterministic digest of a plain directory tree: relative names, kinds,
/// sizes and per-file SHA-256. Any reparse point anywhere in the tree refuses.
pub(crate) fn directory_digest(root: &Path) -> Result<(u64, String), QuarantineError> {
    directory_digest_with_limits(root, MAX_TREE_DEPTH, MAX_TREE_ENTRIES, &|| false)
}

fn directory_digest_with_limits(
    root: &Path,
    max_depth: usize,
    max_entries: usize,
    cancel: &dyn Fn() -> bool,
) -> Result<(u64, String), QuarantineError> {
    let metadata = fs::symlink_metadata(root)?;
    if is_reparse(&metadata) {
        return Err(QuarantineError::RefusedReparse(root.display().to_string()));
    }
    if !metadata.is_dir() {
        return Err(QuarantineError::UnsafePath(format!(
            "not a directory: {}",
            root.display()
        )));
    }
    let mut digest = TreeDigest {
        entries_seen: 0,
        hasher: Sha256Digest::new(),
        total: 0,
    };
    walk_tree(root, root, 0, max_depth, max_entries, cancel, &mut digest)?;
    Ok((digest.total, digest.hasher.finish_hex()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_digest_enforces_depth_entry_cap_and_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        let nested = temp.path().join("a").join("b").join("c");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("f.txt"), b"ok").unwrap();

        assert!(directory_digest_with_limits(temp.path(), 1, 100, &|| false).is_err());
        assert!(directory_digest_with_limits(temp.path(), 10, 2, &|| false).is_err());
        assert!(directory_digest_with_limits(temp.path(), 10, 100, &|| true).is_err());
        let (bytes, digest) =
            directory_digest_with_limits(temp.path(), 10, 100, &|| false).unwrap();
        assert_eq!(bytes, 2);
        assert_eq!(digest.len(), 64);
    }
}
