//! Probe only local drive paths, distinguishing a missing target from an inaccessible one.
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT};
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE};

#[derive(PartialEq, Eq)]
pub(crate) enum LocalFile {
    Present(PathBuf),
    Missing,
}

pub(crate) fn resolve_local_file(path: &Path, links_left: u8) -> Option<LocalFile> {
    // shortcut: validation and the caller's path-based open are separate, so
    // a local reparse-point swap can race the check; use handle-based opens if
    // untrusted local writers become part of the threat model.
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    if parts.next() != Some(Component::RootDir) || !letter.is_ascii_alphabetic() {
        return None;
    }
    let tail = parts.as_path();
    if tail.components().any(|part| match part {
        Component::Normal(name) => !is_safe_component(&name.to_string_lossy()),
        _ => true,
    }) {
        return None;
    }
    let mut parts = tail.components();
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a live, NUL-terminated drive root.
    let drive = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
    if !matches!(drive, DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK) {
        return None;
    }
    let mut current = PathBuf::from(format!("{}:\\", letter as char));
    let mut file = false;
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return None;
        };
        let text = name.to_string_lossy();
        if !is_safe_component(&text) {
            return None;
        }
        current.push(name);
        let meta = match current.symlink_metadata() {
            Ok(meta) => meta,
            Err(err) if drive != DRIVE_REMOVABLE && err.kind() == std::io::ErrorKind::NotFound => {
                return Some(LocalFile::Missing)
            }
            Err(_) => return None,
        };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            let remaining = links_left.checked_sub(1)?;
            let target = current.read_link().ok()?;
            return redirected_file(&current, &target, parts.as_path(), remaining);
        }
        file = meta.is_file();
    }
    file.then_some(LocalFile::Present(current))
}

// Canonicalizing the original path could open a share before its target is checked.
pub(crate) fn redirected_file(
    link: &Path,
    target: &Path,
    tail: &Path,
    links_left: u8,
) -> Option<LocalFile> {
    let mut redirected = match target.components().next()? {
        Component::Prefix(prefix)
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
                && target.is_absolute() =>
        {
            target.to_owned()
        }
        Component::Normal(_) => link.parent()?.join(target),
        _ => return None,
    };
    if !tail.as_os_str().is_empty() {
        redirected.push(tail);
    }
    resolve_local_file(&redirected, links_left)
}

pub(crate) fn is_safe_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains([':', '\0', '/', '\\'])
        && !name.chars().any(|character| {
            character.is_control() || matches!(character, '<' | '>' | '|' | '?' | '*' | '"')
        })
        && !name.ends_with(['.', ' '])
        && !is_reserved_device_name(name)
}

fn is_reserved_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches([' ', '.']);
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CLOCK$"
            | "CONIN$"
            | "CONOUT$"
            | "COM¹"
            | "COM²"
            | "COM³"
            | "LPT¹"
            | "LPT²"
            | "LPT³"
    ) {
        return true;
    }
    let bytes = upper.as_bytes();
    bytes.len() == 4 && matches!(&bytes[..3], b"COM" | b"LPT") && matches!(bytes[3], b'1'..=b'9')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_local_relative_and_device_paths() {
        for path in [
            r"\\server\share\icon.png",
            r"\\.\C:\icon.png",
            r"C:relative\icon.png",
            r"C:\folder\icon.png:stream",
            r"C:\folder\..\icon.png",
            r"C:\folder\CON",
            r"C:\folder\con.txt",
            r"C:\folder\LPT1.log",
            r"C:\folder\COM¹.png",
            r"C:\folder\lpt³",
            r"C:\folder\name. ",
        ] {
            assert!(
                resolve_local_file(Path::new(path), 8).is_none(),
                "{path} must be rejected"
            );
        }
    }

    #[test]
    fn resolves_an_existing_local_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("icon.png");
        std::fs::write(&file, b"x").unwrap();
        assert!(matches!(
            resolve_local_file(&file, 8),
            Some(LocalFile::Present(path)) if path == file
        ));
    }
}
