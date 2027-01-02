//! Open Regedit at a registry key through its LastKey setting, and restore the
//! `.reg` backups RBU wrote before a registry deletion.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use rbu_core::junk::{
    is_lowercase_sha256_hex, validate_manifest_file_name, VerifiedBackup, VerifiedBackupFile,
};
use rbu_core::{RegistryHive, RegistryKey, RegistryView};
use windows::Win32::System::Registry::REG_SZ;

use crate::error::Win32Error;
use crate::process::{system32_executable, CREATE_NO_WINDOW};
use crate::registry::write_raw_value;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Upper bound on one restore: a run writes at most one `.reg` per registry
/// key, and this keeps a hostile folder from turning one click into thousands
/// of child processes.
const MAX_BACKUP_FILES: usize = 512;

/// Resolve `regedit.exe` from `%SystemRoot%` rather than `PATH`, mirroring
/// the `explorer.exe` resolution in the GUI worker.
///
/// `PATH` can contain user-writable directories, so a `regedit.exe` dropped
/// there would run instead of the system editor. `regedit.exe` sits at the
/// root of the Windows directory, not in `System32`.
fn regedit_program() -> Result<PathBuf, Win32Error> {
    let system32 = system32_executable("reg.exe")?;
    let windows_dir = system32
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| Win32Error::Message("Could not resolve Windows directory".to_owned()))?;
    regedit_in(windows_dir).ok_or_else(|| {
        Win32Error::Message(format!(
            "{} is missing",
            windows_dir.join("regedit.exe").display()
        ))
    })
}

/// The resolved `regedit.exe` inside `system_root`, when it exists.
fn regedit_in(system_root: &Path) -> Option<PathBuf> {
    let program = system_root.join("regedit.exe");
    program.is_file().then_some(program)
}

/// Write the key to Regedit's LastKey value and launch `regedit.exe -m`.
pub fn open_regedit_at(key: &RegistryKey) -> Result<(), Win32Error> {
    let program = regedit_program()?;
    let path = last_key_path(key);
    let mut data = Vec::with_capacity(path.len() * 2 + 2);
    for unit in path.encode_utf16().chain(std::iter::once(0)) {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    write_raw_value(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit",
        "LastKey",
        REG_SZ,
        &data,
    )
    .map_err(|error| Win32Error::Windows {
        code: error.code,
        message: error.message,
    })?;

    Command::new(program)
        .arg("-m")
        .spawn()
        .map(|_| ())
        .map_err(Win32Error::from)
}

fn last_key_path(key: &RegistryKey) -> String {
    let root = match key.hive {
        RegistryHive::Hklm => "HKEY_LOCAL_MACHINE",
        RegistryHive::Hkcu => "HKEY_CURRENT_USER",
    };
    let path = key.path.trim_start_matches('\\');
    // Only HKLM 32-bit views redirect through WOW6432Node; HKCU 32-bit keys
    // live at their plain path (mirror of rbu-core's backup registry_path).
    let path = if key.hive == RegistryHive::Hklm && key.view == RegistryView::Native32 {
        let lower = path.to_ascii_lowercase();
        if lower.starts_with(r"software\") && !lower.starts_with(r"software\wow6432node\") {
            format!(r"Software\WOW6432Node\{}", &path[r"Software\".len()..])
        } else {
            path.to_owned()
        }
    } else {
        path.to_owned()
    };
    format!("Computer\\{root}\\{path}")
}

/// One `.reg` file that could not be restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryImportFailure {
    pub path: PathBuf,
    pub message: String,
}

/// Outcome of restoring a backup folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryImport {
    /// Files `reg.exe` reported as imported.
    pub imported: usize,
    pub failures: Vec<RegistryImportFailure>,
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn reject_reparse_chain(path: &Path) -> Result<(), String> {
    let mut current = Some(path);
    while let Some(candidate) = current {
        if candidate.as_os_str().is_empty() {
            break;
        }
        match fs::symlink_metadata(candidate) {
            Ok(metadata) if is_reparse(&metadata) => {
                return Err(format!(
                    "refusing reparse point in backup path: {}",
                    candidate.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "could not inspect {}: {error}",
                    candidate.display()
                ))
            }
        }
        current = candidate.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn open_verified_handle(path: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    OpenOptions::new()
        .read(true)
        // Read-only sharing blocks writers/deleters until importing finishes.
        .share_mode(FILE_SHARE_READ)
        // Never follow a reparse point swapped in after validation.
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(not(windows))]
fn open_verified_handle(path: &Path) -> std::io::Result<fs::File> {
    OpenOptions::new().read(true).open(path)
}

#[derive(Debug)]
struct VerifiedBackupFileGuard {
    path: PathBuf,
    _handle: fs::File,
}

/// Re-open, read and hash one manifest-listed `.reg` file from a single
/// read-only handle, refusing reparse points, path escapes and any byte-length
/// or SHA-256 mismatch. The returned guard keeps a no-write/no-delete handle
/// open so the verified bytes cannot be swapped before `reg.exe` reads them.
fn open_verified_backup_file(
    root: &Path,
    verified: &VerifiedBackupFile,
) -> Result<VerifiedBackupFileGuard, String> {
    validate_manifest_file_name(&verified.file)?;
    if !is_lowercase_sha256_hex(&verified.sha256) {
        return Err(format!("invalid SHA-256 for {}", verified.file));
    }
    if rbu_core::util::is_non_disk_path(root) {
        return Err("backup folder must be a local drive path".into());
    }
    reject_reparse_chain(root)?;
    let canonical_root = fs::canonicalize(root)
        .map_err(|error| format!("backup folder {} is unavailable: {error}", root.display()))?;
    let root_meta = fs::symlink_metadata(&canonical_root)
        .map_err(|error| format!("could not inspect backup root: {error}"))?;
    if is_reparse(&root_meta) || !root_meta.is_dir() {
        return Err("backup root is not a plain directory".into());
    }
    let path = canonical_root.join(&verified.file);
    let link_meta = fs::symlink_metadata(&path)
        .map_err(|error| format!("backup file {} is unavailable: {error}", verified.file))?;
    if is_reparse(&link_meta) || !link_meta.is_file() {
        return Err(format!("{} is not a plain file", verified.file));
    }
    let canonical_path = fs::canonicalize(&path)
        .map_err(|error| format!("could not canonicalize backup file: {error}"))?;
    if canonical_path.parent() != Some(canonical_root.as_path()) {
        return Err(format!("{} escapes the backup folder", verified.file));
    }
    let text = canonical_path.to_string_lossy();
    if text.contains('"') || text.chars().any(char::is_control) {
        return Err("backup path contains invalid characters".into());
    }

    let mut handle = open_verified_handle(&canonical_path)
        .map_err(|error| format!("could not open {}: {error}", verified.file))?;
    let handle_meta = handle
        .metadata()
        .map_err(|error| format!("could not inspect {}: {error}", verified.file))?;
    if is_reparse(&handle_meta) || !handle_meta.is_file() {
        return Err(format!("{} is not a plain file", verified.file));
    }
    const MAX_REG_BACKUP_BYTES: u64 = 64 * 1024 * 1024;
    if verified.bytes > MAX_REG_BACKUP_BYTES || handle_meta.len() > MAX_REG_BACKUP_BYTES {
        return Err(format!(
            "backup file {} exceeds maximum size ({MAX_REG_BACKUP_BYTES} bytes)",
            verified.file
        ));
    }
    if handle_meta.len() != verified.bytes {
        return Err(format!(
            "byte length mismatch for {}: expected {}, got {}",
            verified.file,
            verified.bytes,
            handle_meta.len()
        ));
    }
    // Stream-hash with a fixed 64 KiB buffer so a large backup never triggers
    // a proportional heap allocation before verification.
    let mut hasher = rbu_core::update::Sha256Digest::new();
    let mut total_read = 0u64;
    let mut buf = [0u8; 64 * 1024];
    let mut limited = (&mut handle).take(verified.bytes.saturating_add(1));
    loop {
        let n = limited
            .read(&mut buf)
            .map_err(|error| format!("could not read {}: {error}", verified.file))?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        if total_read > verified.bytes {
            return Err(format!(
                "byte length mismatch for {}: expected {}, got more than {}",
                verified.file, verified.bytes, verified.bytes
            ));
        }
        hasher.update(&buf[..n]);
    }
    if total_read != verified.bytes {
        return Err(format!(
            "byte length mismatch for {}: expected {}, got {total_read}",
            verified.file, verified.bytes
        ));
    }
    let digest = hasher.finish_hex();
    if digest != verified.sha256 {
        return Err(format!(
            "SHA-256 mismatch for {}: expected {}, got {digest}",
            verified.file, verified.sha256
        ));
    }
    let reg_path = reg_exe_compatible_path(&canonical_path);
    Ok(VerifiedBackupFileGuard {
        path: reg_path,
        _handle: handle,
    })
}

/// `reg.exe import` can reject `\\?\C:\...` verbatim prefixes on standard-length
/// drive paths. Strip `\\?\` when the plain path stays under MAX_PATH while the
/// verified file handle remains pinned in `VerifiedBackupFileGuard`.
fn reg_exe_compatible_path(canonical: &Path) -> PathBuf {
    let text = canonical.to_string_lossy();
    if let Some(stripped) = text.strip_prefix(r"\\?\").filter(|rest| {
        let b = rest.as_bytes();
        b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && rest.len() < 260
    }) {
        return PathBuf::from(stripped);
    }
    canonical.to_path_buf()
}

/// Verify one manifest-listed `.reg` file and return its canonical path.
pub fn verify_backup_file_for_import(
    root: &Path,
    verified: &VerifiedBackupFile,
) -> Result<PathBuf, String> {
    open_verified_backup_file(root, verified).map(|guard| guard.path)
}

// reg.exe exports UTF-16LE. Reject other encodings and every section
// outside HKCU before invoking it, including in legacy backups.
fn authorize_import(path: &Path) -> Result<(), String> {
    crate::quarantine::require_user_owner(path)?;
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    check_user_export(std::io::BufReader::new(file))
}

fn check_user_export(mut input: impl std::io::BufRead) -> Result<(), String> {
    let mut bom = [0; 2];
    input.read_exact(&mut bom).map_err(|e| e.to_string())?;
    if bom != [255, 254] {
        return Err("Expected a UTF-16LE registry export".into());
    }
    let mut line = String::new();
    let mut section = false;
    let mut bytes = input.bytes();
    while let Some(low) = bytes.next() {
        let high = bytes.next().ok_or("Truncated registry export")?;
        let unit = u16::from_le_bytes([
            low.map_err(|e| e.to_string())?,
            high.map_err(|e| e.to_string())?,
        ]);
        if unit == 0 {
            return Err("Embedded NUL in registry export".into());
        }
        if matches!(unit, 10 | 13) {
            section |= user_section(&line)?;
            line.clear();
        } else if line.is_empty() && matches!(unit, 9 | 32) {
            continue;
        } else if line.len() < 256 {
            line.push(char::from_u32(unit as u32).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
    }
    if user_section(&line)? || section {
        Ok(())
    } else {
        Err("Missing user registry section".into())
    }
}

fn user_section(line: &str) -> Result<bool, String> {
    let line = line.trim_start();
    if !line.starts_with('[') {
        return Ok(false);
    }
    if !line.starts_with("[HKEY_CURRENT_USER\\") {
        return Err("Only HKEY_CURRENT_USER backups can be restored".into());
    }
    Ok(true)
}

#[test]
fn r05_registry_scope() {
    let user = r"[HKEY_CURRENT_USER\Software\App]";
    for (text, ok) in [
        (user.to_owned(), true),
        (
            format!(
                "{user}\r\n{}[HKEY_LOCAL_MACHINE\\Software\\App]",
                " ".repeat(512)
            ),
            false,
        ),
    ] {
        let encoded: Vec<u8> = std::iter::once(0xfeff)
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(check_user_export(&encoded[..]).is_ok(), ok);
    }

    assert_eq!(user_section(r"[HKEY_CURRENT_USER\Software\App]"), Ok(true));
    assert!(user_section(r" [HKEY_LOCAL_MACHINE\Software\App]").is_err());
    assert!(user_section(r"[-HKEY_CURRENT_USER\Software\App]").is_err());
}

/// Import one manifest-verified `.reg` file with a single `reg.exe import`
/// invocation. Refuses tampered/missing/reparse files before spawning.
pub fn import_verified_registry_backup(
    root: &Path,
    verified: &VerifiedBackupFile,
) -> Result<(), String> {
    import_verified_registry_backup_with_view(root, verified, None)
}

/// Same pinned/no-follow verification as [`import_verified_registry_backup`],
/// optionally selecting `/reg:32` or `/reg:64` for startup Run/RunOnce
/// artifacts exported from a specific registry view.
pub fn import_verified_registry_backup_with_view(
    root: &Path,
    verified: &VerifiedBackupFile,
    view: Option<u32>,
) -> Result<(), String> {
    if let Some(view) = view {
        if !matches!(view, 32 | 64) {
            return Err(format!("invalid registry view: {view}"));
        }
    }
    let guard = open_verified_backup_file(root, verified)?;
    authorize_import(&guard.path)?;
    let program = system32_executable("reg.exe").map_err(|error| error.to_string())?;
    let mut command = Command::new(&program);
    command.arg("import").arg(&guard.path);
    if let Some(view) = view {
        command.arg(format!("/reg:{view}"));
    }
    let job = crate::job::Win32Job::create().map_err(|error| error.to_string())?;
    let mut child = command
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| error.to_string())?;
    use std::os::windows::io::AsRawHandle as _;
    let raw_handle = windows::Win32::Foundation::HANDLE(child.as_raw_handle());
    if let Err(error) = job.assign(raw_handle) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.to_string());
    }
    const REG_IMPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
    let deadline = std::time::Instant::now() + REG_IMPORT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = job.terminate(1);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("reg.exe import timed out after 60 seconds".to_owned());
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(error) => {
                let _ = job.terminate(1);
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.to_string());
            }
        }
    };
    if status.success() {
        Ok(())
    } else {
        Err(match status.code() {
            Some(code) => format!("reg.exe exited with code {code}"),
            None => "reg.exe was terminated".to_owned(),
        })
    }
}

/// Verify a whole backup folder then import each verified file one process at
/// a time.
pub fn import_verified_backup(verified: &VerifiedBackup) -> RegistryImport {
    let mut report = RegistryImport::default();
    if verified.files.len() > MAX_BACKUP_FILES {
        report.failures = verified
            .files
            .iter()
            .map(|file| RegistryImportFailure {
                path: file.path.clone(),
                message: "Too many backup files. Nothing imported.".into(),
            })
            .collect();
        return report;
    }
    for file in &verified.files {
        let path = verified.directory.join(&file.file);
        match import_verified_registry_backup(&verified.directory, file) {
            Ok(()) => report.imported += 1,
            Err(message) => report
                .failures
                .push(RegistryImportFailure { path, message }),
        }
    }
    report
}

/// Restore every listed `.reg` backup with `reg.exe import`.
///
/// `reg.exe` is used rather than `regedit.exe /s` because it is the documented
/// non-interactive import and never paints a dialog over the app. The binary is
/// resolved from `%SystemRoot%\System32` (never `PATH`), each path is validated
/// before any child process starts, and no shell is involved, so a file name
/// cannot become a command.
pub fn import_registry_backups(files: &[PathBuf]) -> RegistryImport {
    let mut report = RegistryImport::default();
    if files.len() > MAX_BACKUP_FILES {
        report.failures = files
            .iter()
            .map(|path| RegistryImportFailure {
                path: path.clone(),
                message: "Too many backup files. Nothing imported.".into(),
            })
            .collect();
        return report;
    }
    if files.is_empty() {
        return report;
    }
    let program = match system32_executable("reg.exe") {
        Ok(program) => program,
        Err(error) => {
            report.failures = files
                .iter()
                .map(|path| RegistryImportFailure {
                    path: path.clone(),
                    message: error.to_string(),
                })
                .collect();
            return report;
        }
    };

    for path in files {
        if let Err(message) = validate_backup_file(path) {
            report.failures.push(RegistryImportFailure {
                path: path.clone(),
                message,
            });
            continue;
        }
        // Hold a read-only no-follow handle across `reg.exe import` so a
        // concurrent writer cannot replace or truncate the legacy `.reg` file
        // between validation and import.
        let canonical = match fs::canonicalize(path) {
            Ok(canonical) => canonical,
            Err(error) => {
                report.failures.push(RegistryImportFailure {
                    path: path.clone(),
                    message: format!("could not canonicalize backup file: {error}"),
                });
                continue;
            }
        };
        let _pinned = match open_verified_handle(&canonical).and_then(|file| {
            let meta = file.metadata()?;
            if is_reparse(&meta) || !meta.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "backup target is not a plain file",
                ));
            }
            Ok(file)
        }) {
            Ok(file) => file,
            Err(error) => {
                report.failures.push(RegistryImportFailure {
                    path: path.clone(),
                    message: format!("could not pin backup file: {error}"),
                });
                continue;
            }
        };
        if let Err(message) = authorize_import(&canonical) {
            report.failures.push(RegistryImportFailure {
                path: path.clone(),
                message,
            });
            continue;
        }
        let reg_path = reg_exe_compatible_path(&canonical);
        let status = Command::new(&program)
            .arg("import")
            .arg(&reg_path)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        match status {
            Ok(status) if status.success() => report.imported += 1,
            Ok(status) => report.failures.push(RegistryImportFailure {
                path: path.clone(),
                message: match status.code() {
                    Some(code) => format!("reg.exe exited with code {code}"),
                    None => "reg.exe was terminated".to_owned(),
                },
            }),
            Err(error) => report.failures.push(RegistryImportFailure {
                path: path.clone(),
                message: error.to_string(),
            }),
        }
    }
    report
}

/// Rejects anything that is not an existing, absolute `.reg` file.
///
/// A double quote is refused outright: `reg.exe` parses its own command line,
/// so a quote in a file name is the one character that could change the
/// meaning of the argument.
fn validate_backup_file(path: &Path) -> Result<(), String> {
    let text = path.to_string_lossy();
    if text.contains('"') {
        return Err("path contains a double quote".to_owned());
    }
    if !path.is_absolute() {
        return Err("path is not absolute".to_owned());
    }
    if rbu_core::util::is_non_disk_path(path) {
        return Err("path must be a local drive path".to_owned());
    }
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("reg"))
    {
        return Err("not a .reg file".to_owned());
    }
    reject_reparse_chain(path)?;
    let metadata = fs::symlink_metadata(path).map_err(|_| "file no longer exists".to_owned())?;
    if is_reparse(&metadata) || !metadata.is_file() {
        return Err("file no longer exists".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{import_registry_backups, last_key_path, regedit_in, validate_backup_file};
    use rbu_core::{RegistryHive, RegistryKey, RegistryView};
    use std::path::{Path, PathBuf};

    #[test]
    fn builds_full_last_key_path() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SOFTWARE\Vendor\App",
        );
        assert_eq!(
            last_key_path(&key),
            r"Computer\HKEY_LOCAL_MACHINE\SOFTWARE\Vendor\App"
        );
    }

    #[test]
    fn includes_wow6432node_for_32_bit_views() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"SOFTWARE\Vendor\App",
        );
        assert_eq!(
            last_key_path(&key),
            r"Computer\HKEY_LOCAL_MACHINE\Software\WOW6432Node\Vendor\App"
        );
    }

    #[test]
    fn hkcu_32_bit_view_has_no_wow6432node_redirect() {
        let key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native32,
            r"Software\Vendor\App",
        );
        assert_eq!(
            last_key_path(&key),
            r"Computer\HKEY_CURRENT_USER\Software\Vendor\App"
        );
    }

    #[test]
    fn already_redirected_hklm_path_is_not_doubled() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"Software\WOW6432Node\Vendor\App",
        );
        assert_eq!(
            last_key_path(&key),
            r"Computer\HKEY_LOCAL_MACHINE\Software\WOW6432Node\Vendor\App"
        );
    }

    #[test]
    fn regedit_in_finds_a_created_regedit_exe() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(regedit_in(dir.path()), None);
        let program = dir.path().join("regedit.exe");
        std::fs::write(&program, b"").unwrap();
        assert_eq!(regedit_in(dir.path()), Some(program));
    }

    #[test]
    fn backup_validation_rejects_anything_but_a_reg_file() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("run.reg");
        std::fs::write(&good, b"Windows Registry Editor Version 5.00\r\n").unwrap();
        assert!(validate_backup_file(&good).is_ok());

        let text = dir.path().join("notes.txt");
        std::fs::write(&text, b"nope").unwrap();
        assert_eq!(validate_backup_file(&text).unwrap_err(), "not a .reg file");

        assert_eq!(
            validate_backup_file(&dir.path().join("absent.reg")).unwrap_err(),
            "file no longer exists"
        );
        assert_eq!(
            validate_backup_file(Path::new(r"relative.reg")).unwrap_err(),
            "path is not absolute"
        );
        assert_eq!(
            validate_backup_file(&dir.path().join(r#"quote".reg"#)).unwrap_err(),
            "path contains a double quote"
        );
        for raw in [r"//server/share/x.reg", r"//?/C:/x.reg"] {
            assert_eq!(
                validate_backup_file(Path::new(raw)).unwrap_err(),
                "path must be a local drive path",
                "{raw}"
            );
        }
    }

    #[test]
    fn verified_import_holds_a_no_write_no_delete_handle() {
        use super::open_verified_backup_file;
        use rbu_core::junk::VerifiedBackupFile;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let reg = root.join("run.reg");
        let original = b"Windows Registry Editor Version 5.00\r\n";
        std::fs::write(&reg, original).unwrap();
        let verified = VerifiedBackupFile {
            file: "run.reg".to_owned(),
            path: reg.clone(),
            bytes: original.len() as u64,
            sha256: rbu_core::update::sha256_bytes(original),
        };
        let guard = open_verified_backup_file(root, &verified).expect("verified file opens");
        assert_eq!(guard.path.file_name().unwrap(), "run.reg");
        assert!(
            std::fs::OpenOptions::new().write(true).open(&reg).is_err(),
            "writer must be blocked while the verified handle is held"
        );
        assert!(
            std::fs::remove_file(&reg).is_err(),
            "delete must be blocked while the verified handle is held"
        );
        let missing_root = Path::new(r"//server/share/backups");
        let error = open_verified_backup_file(missing_root, &verified).unwrap_err();
        assert!(error.contains("local drive"), "{error}");
    }

    /// A refused list never starts a child process: every entry reports the
    /// validation error and nothing was imported.
    #[test]
    fn invalid_backup_lists_are_reported_without_importing() {
        let dir = tempfile::tempdir().unwrap();
        let files = vec![
            dir.path().join("missing.reg"),
            dir.path().to_path_buf(),
            PathBuf::from(r"..\escape.reg"),
        ];
        let report = import_registry_backups(&files);
        assert_eq!(report.imported, 0);
        assert_eq!(report.failures.len(), files.len());
    }

    #[test]
    fn an_empty_list_imports_nothing() {
        let report = import_registry_backups(&[]);
        assert_eq!(report.imported, 0);
        assert!(report.failures.is_empty());
    }

    #[test]
    fn verified_import_reopens_and_refuses_tampered_missing_or_traversal_files() {
        use super::{import_verified_registry_backup, verify_backup_file_for_import};
        use rbu_core::junk::VerifiedBackupFile;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let reg = root.join("run.reg");
        let original = b"Windows Registry Editor Version 5.00\r\n";
        std::fs::write(&reg, original).unwrap();
        let verified = VerifiedBackupFile {
            file: "run.reg".to_owned(),
            path: reg.clone(),
            bytes: original.len() as u64,
            sha256: rbu_core::update::sha256_bytes(original),
        };
        assert!(verify_backup_file_for_import(root, &verified).is_ok());

        // Same-length tamper is caught by SHA-256 before any reg.exe spawn.
        let mut tampered = original.to_vec();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        std::fs::write(&reg, &tampered).unwrap();
        let error = import_verified_registry_backup(root, &verified).unwrap_err();
        assert!(error.contains("SHA-256 mismatch"), "{error}");

        std::fs::remove_file(&reg).unwrap();
        let error = verify_backup_file_for_import(root, &verified).unwrap_err();
        assert!(error.contains("unavailable"), "{error}");

        let traversal = VerifiedBackupFile {
            file: r"..\escape.reg".to_owned(),
            path: root.join(r"..\escape.reg"),
            bytes: original.len() as u64,
            sha256: rbu_core::update::sha256_bytes(original),
        };
        let error = verify_backup_file_for_import(root, &traversal).unwrap_err();
        assert!(error.contains("canonical base name"), "{error}");

        let wrong_len = VerifiedBackupFile {
            file: "run.reg".to_owned(),
            path: reg,
            bytes: 1,
            sha256: verified.sha256.clone(),
        };
        assert!(verify_backup_file_for_import(root, &wrong_len).is_err());
    }

    #[test]
    fn oversized_import_has_no_partial_success() {
        let report = import_registry_backups(&vec![PathBuf::from("unused.reg"); 513]);
        assert_eq!((report.imported, report.failures.len()), (0, 513));
    }
}
