//! Hashing and plain-file helpers for quarantine (safe Rust, no unsafe).

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::Path;

use crate::update::Sha256Digest;

use super::path::is_reparse;
use super::QuarantineError;

const HASH_CHUNK: usize = 64 * 1024;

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

/// Size and SHA-256 of a plain file, read through one no-follow handle.
pub(crate) fn file_digest(path: &Path) -> Result<(u64, String), QuarantineError> {
    let file = open_plain_file(path)?;
    hash_reader(file)
}

/// SHA-256 of a plain file.
pub fn sha256_file(path: &Path) -> Result<String, QuarantineError> {
    Ok(file_digest(path)?.1)
}

fn walk_tree(
    root: &Path,
    directory: &Path,
    hasher: &mut Sha256Digest,
    total: &mut u64,
) -> Result<(), QuarantineError> {
    let mut entries: Vec<(Vec<u8>, fs::DirEntry)> = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        entries.push((entry.file_name().as_encoded_bytes().to_vec(), entry));
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    for (_, entry) in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if is_reparse(&metadata) {
            return Err(QuarantineError::RefusedReparse(path.display().to_string()));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| QuarantineError::UnsafePath("tree escape".into()))?;
        let relative = relative.as_os_str().as_encoded_bytes();
        if metadata.is_dir() {
            hasher.update(b"D\0");
            hasher.update(&(relative.len() as u64).to_le_bytes());
            hasher.update(relative);
            walk_tree(root, &path, hasher, total)?;
        } else if metadata.is_file() {
            let (size, digest) = file_digest(&path)?;
            hasher.update(b"F\0");
            hasher.update(&(relative.len() as u64).to_le_bytes());
            hasher.update(relative);
            hasher.update(&size.to_le_bytes());
            hasher.update(digest.as_bytes());
            *total = total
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
    let mut hasher = Sha256Digest::new();
    let mut total = 0u64;
    walk_tree(root, root, &mut hasher, &mut total)?;
    Ok((total, hasher.finish_hex()))
}
