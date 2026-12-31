//! Lexical path validation and reparse-free directory helpers for quarantine.
//!
//! Everything here is deliberately name-based and safe Rust: these checks are
//! repeated under pinned handles by the Win32 mover before a rename.

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

use super::QuarantineError;

pub const MAX_ABSOLUTE_PATH_CHARS: usize = 32_760;
pub const MAX_COMPONENT_UTF16: usize = 255;
pub const MAX_RELATIVE_PATH_CHARS: usize = 1024;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct PathValidationError(pub String);

fn invalid(reason: impl Into<String>) -> PathValidationError {
    PathValidationError(reason.into())
}

fn is_reserved_dos_name(name: &str) -> bool {
    if matches!(
        name,
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    let Some(rest) = name
        .strip_prefix("COM")
        .or_else(|| name.strip_prefix("LPT"))
    else {
        return false;
    };
    matches!(
        rest,
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{00B9}" | "\u{00B2}" | "\u{00B3}"
    )
}

fn validate_component(part: &str) -> Result<(), PathValidationError> {
    if part.is_empty() {
        return Err(invalid("empty path component"));
    }
    if part == "." || part == ".." {
        return Err(invalid("dot path component"));
    }
    if part.chars().any(char::is_control) {
        return Err(invalid("control character in path component"));
    }
    if part
        .chars()
        .any(|ch| matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\'))
    {
        return Err(invalid(
            "invalid character (or alternate data stream) in path component",
        ));
    }
    if part.ends_with('.') || part.ends_with(' ') {
        return Err(invalid("path component must not end with a dot or space"));
    }
    if part.encode_utf16().count() > MAX_COMPONENT_UTF16 {
        return Err(invalid("path component is longer than 255 UTF-16 units"));
    }
    let base = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.'])
        .to_ascii_uppercase();
    if is_reserved_dos_name(&base) {
        return Err(invalid(
            "reserved DOS device name in path component (including extensions)",
        ));
    }
    Ok(())
}

/// Validate one exact Windows drive-absolute path: `X:\leaf...`.
///
/// UNC, verbatim (`\\?\`), device (`\\.\`), root-relative, alternate data
/// stream, dot, reserved-name, invalid-character, and trailing dot/space
/// components are all rejected. The drive root itself and an empty leaf are
/// rejected. The string is never rewritten; callers store it verbatim and only
/// prefix `\\?\` when handing it to a Win32 API.
pub fn validate_windows_absolute_path(path: &str) -> Result<(), PathValidationError> {
    if path.is_empty() {
        return Err(invalid("empty path"));
    }
    if path.chars().count() > MAX_ABSOLUTE_PATH_CHARS {
        return Err(invalid("path is too long"));
    }
    if path.chars().any(char::is_control) {
        return Err(invalid("control character in path"));
    }
    if path.contains('/') {
        return Err(invalid("path must use backslashes, not forward slashes"));
    }
    let bytes = path.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return Err(invalid(
            "path must be an absolute local drive path like C:\\folder\\item",
        ));
    }
    if path[3..].contains(':') {
        return Err(invalid("alternate data stream in path"));
    }
    let rest = &path[3..];
    if rest.is_empty() {
        return Err(invalid("drive root is not an item path"));
    }
    for part in rest.split('\\') {
        validate_component(part)?;
    }
    Ok(())
}

/// Validate a manifest-relative path under `required_prefix` (for example
/// `files/item-0001` with prefix `files`).
pub fn validate_relative_path(rel: &str, required_prefix: &str) -> Result<(), PathValidationError> {
    if rel.is_empty() {
        return Err(invalid("empty relative path"));
    }
    if rel.chars().count() > MAX_RELATIVE_PATH_CHARS {
        return Err(invalid("relative path is too long"));
    }
    if rel.contains('\\') || rel.contains(':') {
        return Err(invalid(
            "relative path must use forward slashes and contain no drive or stream",
        ));
    }
    if rel.starts_with('/') || rel.ends_with('/') {
        return Err(invalid("relative path must not start or end with '/'"));
    }
    let mut parts = rel.split('/');
    let first = parts.next().unwrap_or("");
    if !first.eq_ignore_ascii_case(required_prefix) {
        return Err(invalid(format!(
            "relative path must be under '{required_prefix}/'"
        )));
    }
    let mut rest = parts.peekable();
    if rest.peek().is_none() {
        return Err(invalid("relative path must name an item under its prefix"));
    }
    for part in rest {
        validate_component(part)?;
    }
    Ok(())
}

/// Validate a plain base file name used for artifacts and manifest ids.
pub fn validate_simple_name(name: &str) -> Result<(), PathValidationError> {
    if name.is_empty() || name.chars().count() > MAX_COMPONENT_UTF16 {
        return Err(invalid("invalid empty or oversized name"));
    }
    validate_component(name)
}

/// Check a manifest id: non-empty, bounded, no separators or control chars.
pub fn validate_item_id(id: &str) -> Result<(), PathValidationError> {
    if id.is_empty() || id.len() > 128 {
        return Err(invalid("invalid item id length"));
    }
    if id.chars().any(char::is_control) || id.contains(['/', '\\', ':']) || id == "." || id == ".."
    {
        return Err(invalid("invalid character in item id"));
    }
    Ok(())
}

/// Map a validated manifest-relative path below `base`; never canonicalizes.
pub(crate) fn rel_under(
    base: &Path,
    rel: &str,
    required_prefix: &str,
) -> Result<PathBuf, QuarantineError> {
    validate_relative_path(rel, required_prefix)
        .map_err(|error| QuarantineError::UnsafePath(error.to_string()))?;
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        path.push(part);
    }
    Ok(path)
}

/// Sanitize a leaf name to ASCII `[A-Za-z0-9._-]`, at most 48 characters, for
/// generated quarantine item names like `file-0001-<sanitized>`.
pub fn sanitize_item_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if out.len() >= 48 {
            break;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|ch| ch == '.' || ch == ' ');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(windows)]
pub(crate) fn is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub(crate) fn is_reparse(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Validate that `path` and every existing ancestor is a plain directory.
pub(crate) fn reject_reparse_ancestors(path: &Path) -> Result<(), QuarantineError> {
    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) => {
                if is_reparse(&metadata) {
                    return Err(QuarantineError::RefusedReparse(
                        ancestor.display().to_string(),
                    ));
                }
                if !metadata.is_dir() {
                    return Err(QuarantineError::UnsafePath(format!(
                        "ancestor is not a directory: {}",
                        ancestor.display()
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(QuarantineError::Io(error)),
        }
    }
    Ok(())
}

/// Require an existing plain, non-reparse directory (`path` included).
pub(crate) fn ensure_plain_dir(path: &Path) -> Result<(), QuarantineError> {
    let metadata = fs::symlink_metadata(path)?;
    if is_reparse(&metadata) {
        return Err(QuarantineError::RefusedReparse(path.display().to_string()));
    }
    if !metadata.is_dir() {
        return Err(QuarantineError::UnsafePath(format!(
            "not a directory: {}",
            path.display()
        )));
    }
    Ok(())
}

/// Create `path` (and missing ancestors) one component at a time, reopening
/// and checking every component. Never uses `create_dir_all`.
pub(crate) fn create_dir_chain(path: &Path) -> Result<(), QuarantineError> {
    if !path.is_absolute() {
        return Err(QuarantineError::UnsafePath(format!(
            "directory path must be absolute: {}",
            path.display()
        )));
    }
    // Check every existing ancestor up to the drive root, even when a plain
    // leaf already exists below a junction. A link above the first existing
    // directory would otherwise escape validation.
    reject_reparse_ancestors(path)?;
    let mut missing: Vec<PathBuf> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if is_reparse(&metadata) {
                    return Err(QuarantineError::RefusedReparse(
                        current.display().to_string(),
                    ));
                }
                if !metadata.is_dir() {
                    return Err(QuarantineError::UnsafePath(format!(
                        "not a directory: {}",
                        current.display()
                    )));
                }
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(current.clone());
                let Some(parent) = current.parent() else {
                    return Err(QuarantineError::UnsafePath(format!(
                        "path has no existing ancestor: {}",
                        path.display()
                    )));
                };
                if parent == current || parent.as_os_str().is_empty() {
                    if parent == current {
                        return Err(QuarantineError::UnsafePath(format!(
                            "path has no existing ancestor: {}",
                            path.display()
                        )));
                    }
                    current = PathBuf::from(".");
                } else {
                    current = parent.to_path_buf();
                }
            }
            Err(error) => return Err(QuarantineError::Io(error)),
        }
    }
    for directory in missing.into_iter().rev() {
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(QuarantineError::Io(error)),
        }
        let metadata = fs::symlink_metadata(&directory)?;
        if is_reparse(&metadata) {
            return Err(QuarantineError::RefusedReparse(
                directory.display().to_string(),
            ));
        }
        if !metadata.is_dir() {
            return Err(QuarantineError::UnsafePath(format!(
                "not a directory: {}",
                directory.display()
            )));
        }
    }
    reject_reparse_ancestors(path)?;
    Ok(())
}

/// Create every missing ancestor of `original_path`, one at a time, checking
/// each component before and after creation. The leaf itself is not touched.
pub(crate) fn ensure_parent_chain_create(original_path: &Path) -> Result<(), QuarantineError> {
    let mut components = original_path.components();
    let Some(prefix) = components.next() else {
        return Err(QuarantineError::UnsafePath(
            "missing drive prefix".to_string(),
        ));
    };
    let Some(root) = components
        .next()
        .filter(|c| matches!(c, Component::RootDir))
    else {
        return Err(QuarantineError::UnsafePath(
            "path must be an absolute drive path".to_string(),
        ));
    };
    let mut parts: Vec<OsString> = Vec::new();
    for component in components {
        match component {
            Component::Normal(name) => parts.push(name.to_os_string()),
            _ => {
                return Err(QuarantineError::UnsafePath(
                    "non-normal path component".to_string(),
                ))
            }
        }
    }
    let Some((_leaf, parents)) = parts.split_last() else {
        return Err(QuarantineError::UnsafePath(
            "path must not be a drive root".to_string(),
        ));
    };

    let mut current = PathBuf::new();
    current.push(prefix.as_os_str());
    current.push(root.as_os_str());
    ensure_plain_dir(&current)?;

    for part in parents {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if is_reparse(&metadata) {
                    return Err(QuarantineError::RefusedReparse(
                        current.display().to_string(),
                    ));
                }
                if !metadata.is_dir() {
                    return Err(QuarantineError::UnsafePath(format!(
                        "ancestor is not a directory: {}",
                        current.display()
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(QuarantineError::Io(error)),
                }
                let metadata = fs::symlink_metadata(&current)?;
                if is_reparse(&metadata) {
                    return Err(QuarantineError::RefusedReparse(
                        current.display().to_string(),
                    ));
                }
                if !metadata.is_dir() {
                    return Err(QuarantineError::UnsafePath(format!(
                        "ancestor is not a directory: {}",
                        current.display()
                    )));
                }
            }
            Err(error) => return Err(QuarantineError::Io(error)),
        }
    }
    Ok(())
}
