//! Safe extraction for the portable `.zip` update archive.

use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

use zip::ZipArchive;

/// A staged tree without the GUI binary is not a usable update, so it must never
/// replace a working install.
const REQUIRED_BINARY: &str = "rbu-gui.exe";

/// Refuse absurd archives before they fill the disk.
const MAX_EXTRACT_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    #[error("the archive entry {0:?} points outside the staging folder")]
    UnsafeEntry(String),
    #[error("the archive does not contain {0}")]
    MissingBinary(String),
    #[error("the archive expands to more than {MAX_EXTRACT_BYTES} bytes")]
    TooLarge,
    #[error("could not read the update archive: {0}")]
    Io(#[from] io::Error),
    #[error("the update archive is not a valid zip file: {0}")]
    Zip(#[from] zip::result::ZipError),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ExtractSummary {
    pub files: usize,
    pub bytes: u64,
}

/// A zip entry name that stays inside the staging folder.
///
/// Rejects absolute paths, drive prefixes, `..` traversal, `.` components,
/// empty components, and control characters. Both separators are treated as
/// separators so a Windows-only archive cannot smuggle `..\` through.
pub fn is_safe_entry_path(name: &str) -> bool {
    if name.is_empty() || name.chars().any(char::is_control) {
        return false;
    }
    let normalized = name.replace('\\', "/");
    let trimmed = normalized.strip_suffix('/').unwrap_or(&normalized);
    if trimmed.is_empty() {
        return false;
    }
    for component in trimmed.split('/') {
        if component.is_empty() {
            return false;
        }
        // `PathBuf::push("C:")` replaces the builder instead of appending, so a
        // drive-relative component would write outside the staging folder.
        if component.contains(':') {
            return false;
        }
        // Win32 strips trailing spaces and dots from each component before it
        // resolves the path, so `.. ` and `...` are just `..` in disguise.
        let component = component.trim_end_matches([' ', '.']);
        if component.is_empty() || component == "." || component == ".." {
            return false;
        }
    }
    let bytes = trimmed.as_bytes();
    if bytes[0] == b'/' || (bytes.len() >= 2 && bytes[1] == b':') {
        return false;
    }
    // A single-component name is fine, but `C:` alone is not a file.
    Path::new(trimmed)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
}

/// Map an archive entry onto its destination, or `None` when it is unsafe.
pub fn staging_target(staging: &Path, name: &str) -> Option<PathBuf> {
    if !is_safe_entry_path(name) {
        return None;
    }
    let normalized = name.replace('\\', "/");
    let mut target = staging.to_path_buf();
    for component in normalized.split('/').filter(|part| !part.is_empty()) {
        target.push(component);
    }
    target.starts_with(staging).then_some(target)
}

/// Extract a verified archive into `staging`, refusing traversal entries.
///
/// Every entry is validated before it is written, so nothing is created outside
/// `staging` even if the archive is hostile.
pub fn extract_zip(zip_path: &Path, staging: &Path) -> Result<ExtractSummary, ExtractError> {
    let mut archive = ZipArchive::new(File::open(zip_path)?)?;
    let mut summary = ExtractSummary::default();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.name()?.into_owned();
        let Some(target) = staging_target(staging, &name) else {
            return Err(ExtractError::UnsafeEntry(name));
        };
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170_000 == 0o120_000)
        {
            return Err(ExtractError::UnsafeEntry(name));
        }
        summary.bytes = summary.bytes.saturating_add(entry.size());
        if summary.bytes > MAX_EXTRACT_BYTES {
            return Err(ExtractError::TooLarge);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::create(&target)?;
        io::copy(&mut entry, &mut output)?;
        summary.files += 1;
    }

    if !staging.join(REQUIRED_BINARY).is_file() {
        return Err(ExtractError::MissingBinary(REQUIRED_BINARY.to_owned()));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("create zip");
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, body) in entries {
            writer.start_file(*name, options).expect("start entry");
            writer.write_all(body).expect("write entry");
        }
        writer.finish().expect("finish zip");
    }

    #[test]
    fn accepts_plain_relative_paths() {
        for name in [
            "rbu-gui.exe",
            "docs/README.md",
            "a/b/c.txt",
            "rbu-0.4.0-x86_64-pc-windows-msvc/",
        ] {
            assert!(is_safe_entry_path(name), "rejected {name:?}");
        }
    }

    #[test]
    fn rejects_drive_relative_and_space_padded_components() {
        for name in [
            // `PathBuf::push("C:")` replaces the builder, escaping staging.
            "docs/C:/evil.exe",
            "a/C:/Windows/evil.exe",
            "C:evil.exe",
            // Win32 strips trailing spaces and dots before resolving.
            ".. /evil.exe",
            ".. ./evil.exe",
            "docs/ .. /evil.exe",
            ".../evil.exe",
        ] {
            assert!(!is_safe_entry_path(name), "accepted {name:?}");
        }
    }

    #[test]
    fn refuses_an_archive_with_a_drive_relative_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip_path = dir.path().join("drive.zip");
        write_zip(
            &zip_path,
            &[("rbu-gui.exe", b"gui"), ("docs/C:/evil.exe", b"pwned")],
        );
        let staging = dir.path().join("staged");
        let error = extract_zip(&zip_path, &staging).expect_err("drive entry must fail");
        assert!(matches!(error, ExtractError::UnsafeEntry(_)), "{error}");
        assert!(!dir.path().join("evil.exe").exists());
    }

    #[test]
    fn refuses_an_archive_with_a_space_padded_traversal_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip_path = dir.path().join("padded.zip");
        write_zip(
            &zip_path,
            &[("rbu-gui.exe", b"gui"), (".. /evil.exe", b"pwned")],
        );
        let staging = dir.path().join("staged");
        let error = extract_zip(&zip_path, &staging).expect_err("padded traversal must fail");
        assert!(matches!(error, ExtractError::UnsafeEntry(_)), "{error}");
        assert!(!dir.path().join("evil.exe").exists());
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        for name in [
            "../evil.exe",
            "..\\evil.exe",
            "docs/../../evil.exe",
            "docs\\..\\..\\evil.exe",
            "/etc/passwd",
            "\\windows\\system32\\evil.exe",
            "C:/evil.exe",
            "C:\\evil.exe",
            "c:evil.exe",
            "./rbu-gui.exe",
            "docs//evil.exe",
            "docs/./evil.exe",
            "",
            "..",
            "docs/..",
            "evil\0.exe",
        ] {
            assert!(!is_safe_entry_path(name), "accepted {name:?}");
        }
    }

    #[test]
    fn staging_target_stays_inside_the_root() {
        let root = Path::new(r"C:\Temp\rbu-update-0.4.0\staged");
        let target = staging_target(root, "docs/README.md").expect("safe entry");
        assert_eq!(target, root.join("docs").join("README.md"));
        assert!(staging_target(root, "../evil.exe").is_none());
        assert!(staging_target(root, "C:\\evil.exe").is_none());
    }

    #[test]
    fn extracts_a_normal_archive() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip_path = dir.path().join("update.zip");
        write_zip(
            &zip_path,
            &[
                ("rbu-gui.exe", b"gui"),
                ("rbu.exe", b"cli"),
                ("README.md", b"readme"),
                ("docs/LICENSE-MIT", b"license"),
            ],
        );
        let staging = dir.path().join("staged");
        let summary = extract_zip(&zip_path, &staging).expect("extract");
        assert_eq!(summary.files, 4);
        assert_eq!(
            fs::read(staging.join("rbu-gui.exe")).expect("staged gui"),
            b"gui"
        );
        assert_eq!(
            fs::read(staging.join("docs").join("LICENSE-MIT")).expect("nested file"),
            b"license"
        );
    }

    #[test]
    fn refuses_an_archive_with_a_traversal_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip_path = dir.path().join("hostile.zip");
        write_zip(
            &zip_path,
            &[("rbu-gui.exe", b"gui"), ("../evil.exe", b"pwned")],
        );
        let staging = dir.path().join("staged");
        let error = extract_zip(&zip_path, &staging).expect_err("traversal must fail");
        assert!(matches!(error, ExtractError::UnsafeEntry(_)), "{error}");
        assert!(!dir.path().join("evil.exe").exists());
    }

    #[test]
    fn refuses_an_archive_without_the_gui_binary() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip_path = dir.path().join("partial.zip");
        write_zip(&zip_path, &[("README.md", b"readme")]);
        let staging = dir.path().join("staged");
        assert!(matches!(
            extract_zip(&zip_path, &staging),
            Err(ExtractError::MissingBinary(_))
        ));
    }
}
