//! Opt-in per-user Explorer context menu verbs (`HKCU\Software\Classes`).
//!
//! Every write targets only the three RBU-owned `RBUUninstall` subkeys. No
//! elevation, HKLM, `runas`, shell or command-string concatenation is used.

use std::path::{Component, Path, PathBuf};

use rbu_core::footprint::{
    context_menu_command, context_menu_verb_key, owns_context_menu_command, CONTEXT_MENU_VERB_PATHS,
};
use rbu_core::ports::{RegistryHive, RegistryKey, RegistryReader, RegistryView, RegistryWriter};
use windows::Win32::System::Registry::REG_SZ as WIN32_REG_SZ;

use crate::error::Win32Error;
use crate::registry::{write_raw_value, Win32Registry, Win32RegistryWriter};

/// Reject quotes/control characters, relative paths, `..`, UNC/device paths,
/// and any symlink or reparse point on the executable or its ancestors.
pub fn canonical_gui_exe_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("executable path must be an absolute normalized path".into());
    }
    let text = path
        .to_str()
        .ok_or_else(|| "executable path is not valid Unicode".to_owned())?;
    if text.contains('"') || text.chars().any(char::is_control) {
        return Err("executable path contains quotes or control characters".into());
    }
    if rbu_core::util::is_non_disk_path(path) {
        return Err("UNC or device paths are not accepted".into());
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "executable path has no file name".to_owned())?;
    if !file_name.eq_ignore_ascii_case("rbu-gui.exe") {
        return Err("context menu target must be rbu-gui.exe".into());
    }
    let mut current = Some(path);
    while let Some(candidate) = current {
        if candidate.as_os_str().is_empty() {
            break;
        }
        if let Ok(metadata) = std::fs::symlink_metadata(candidate) {
            if is_reparse(&metadata) {
                return Err(format!(
                    "refusing reparse point in executable path: {}",
                    candidate.display()
                ));
            }
        }
        current = candidate.parent();
    }
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("executable is unavailable: {error}"))?;
    if !metadata.is_file() || is_reparse(&metadata) {
        return Err("executable is not a plain file".into());
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| format!("could not canonicalize executable path: {error}"))?;
    let canonical_text = canonical
        .to_str()
        .ok_or_else(|| "canonical executable path is not valid Unicode".to_owned())?;
    let stripped = canonical_text
        .strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(canonical_text);
    if stripped.starts_with(r"\\") {
        return Err("UNC or volume device paths are not accepted".into());
    }
    let normalized = PathBuf::from(stripped);
    context_menu_command(&normalized)
        .ok_or_else(|| "executable path failed context menu validation".to_owned())?;
    Ok(normalized)
}

fn is_reparse(metadata: &std::fs::Metadata) -> bool {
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

fn to_registry_error(error: rbu_core::RegistryError) -> Win32Error {
    Win32Error::Windows {
        code: error.code,
        message: error.message,
    }
}

fn utf16_sz(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
    for unit in text.encode_utf16().chain(std::iter::once(0)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn verb_command_path(verb: &str) -> String {
    format!(r"Software\Classes\{verb}\command")
}

fn verb_root_path(verb: &str) -> String {
    format!(r"Software\Classes\{verb}")
}

/// Write the three per-user verbs for `exe`, or cleanly remove only RBU-owned
/// ones when `enabled` is false.
pub fn set_context_menu(exe: &Path, enabled: bool) -> Result<(), String> {
    let exe = canonical_gui_exe_path(exe)?;
    if !enabled {
        remove_for(&exe)
            .map(|_| ())
            .map_err(|error| error.to_string())
    } else {
        let reader = Win32Registry::new();
        for verb in CONTEXT_MENU_VERB_PATHS {
            let key = context_menu_verb_key(verb).ok_or("Unknown context menu verb")?;
            if reader
                .try_string_value(&key.child("command"), "")
                .map_err(|e| e.message)?
                .is_some_and(|existing| !owns_context_menu_command(&exe, &existing))
            {
                return Err("Another installation owns the Explorer command.".into());
            }
        }
        let command = context_menu_command(&exe)
            .ok_or_else(|| "could not format the RBU context menu command".to_owned())?;
        for verb in CONTEXT_MENU_VERB_PATHS {
            let root = verb_root_path(verb);
            let command_path = verb_command_path(verb);
            write_raw_value(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                &root,
                "",
                WIN32_REG_SZ,
                &utf16_sz("Uninstall with RBU"),
            )
            .map_err(|error| to_registry_error(error).to_string())?;
            if let Err(error) = write_raw_value(
                RegistryHive::Hkcu,
                RegistryView::Native64,
                &command_path,
                "",
                WIN32_REG_SZ,
                &utf16_sz(&command),
            ) {
                let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, root);
                let _ = Win32RegistryWriter::new().delete_tree(&key);
                return Err(to_registry_error(error).to_string());
            }
        }
        Ok(())
    }
}

/// True when every RBU verb still holds a command in RBU's exact format.
pub fn context_menu_enabled() -> Result<bool, Win32Error> {
    let exe = std::env::current_exe()?.with_file_name("rbu-gui.exe");
    let reader = Win32Registry::new();
    for verb in CONTEXT_MENU_VERB_PATHS {
        let Some(key) = context_menu_verb_key(verb) else {
            return Ok(false);
        };
        let command = reader
            .try_string_value(&key.child("command"), "")
            .map_err(to_registry_error)?;
        if !command
            .as_deref()
            .is_some_and(|cmd| owns_context_menu_command(&exe, cmd))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Remove only `RBUUninstall` subkeys whose command matches RBU's expected
/// quoted format. Never touches parent `shell`, `*`, `Directory`, `lnkfile`,
/// or any key that is not RBU-owned. Returns the number of verbs removed.
pub fn remove_rbu_context_menu() -> Result<usize, Win32Error> {
    remove_for(&std::env::current_exe()?.with_file_name("rbu-gui.exe"))
}
fn remove_for(exe: &Path) -> Result<usize, Win32Error> {
    let reader = Win32Registry::new();
    let writer = Win32RegistryWriter::new();
    rbu_core::footprint::remove_rbu_context_menu_verbs(exe, &reader, &writer)
        .map_err(Win32Error::Message)
}

/// Shared validation helper for tests and UI: exact command string or error.
pub fn context_menu_command_for(exe: &Path) -> Result<String, String> {
    let canonical = canonical_gui_exe_path(exe)?;
    context_menu_command(&canonical)
        .ok_or_else(|| "could not format the RBU context menu command".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::footprint::is_rbu_context_menu_command;

    #[test]
    fn validates_rbu_gui_paths_and_formats_the_exact_quoted_command() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("rbu-gui.exe");
        std::fs::write(&exe, b"exe").unwrap();
        let canonical = canonical_gui_exe_path(&exe).unwrap();
        let command = context_menu_command(&canonical).unwrap();
        assert_eq!(
            command,
            format!("\"{}\" --target-path \"%1\"", canonical.display())
        );
        assert!(is_rbu_context_menu_command(&command));
        assert_eq!(context_menu_command_for(&exe).unwrap(), command);
    }

    #[test]
    fn rejects_wrong_name_quotes_controls_and_relative_paths() {
        let dir = tempfile::tempdir().unwrap();
        let wrong = dir.path().join("other.exe");
        std::fs::write(&wrong, b"exe").unwrap();
        assert!(canonical_gui_exe_path(&wrong).is_err());

        let quoted = dir.path().join("rbu-gui\".exe");
        assert!(canonical_gui_exe_path(&quoted).is_err());
        let control = dir.path().join("rbu-gui\n.exe");
        assert!(canonical_gui_exe_path(&control).is_err());
        assert!(canonical_gui_exe_path(Path::new(r"rbu-gui.exe")).is_err());
        for raw in [
            r"\\server\share\rbu-gui.exe",
            r"//server/share/rbu-gui.exe",
            r"//?/C:/rbu-gui.exe",
        ] {
            let error = canonical_gui_exe_path(Path::new(raw)).unwrap_err();
            assert!(error.contains("UNC or device"), "{raw}: {error}");
        }
        assert!(canonical_gui_exe_path(&dir.path().join("..").join("rbu-gui.exe")).is_err());
    }

    #[test]
    fn command_format_rejects_variants_and_unrelated_commands() {
        for bad in [
            "",
            "cmd.exe /c calc",
            r#""C:\RBU\rbu-gui.exe" %1"#,
            r#""C:\RBU\rbu-gui.exe" --target-path %1"#,
            r#""C:\RBU\rbu-gui.exe" --target-path "%1" extra"#,
            r#""C:\RBU\rbu-gui.exe" --target-path "%1" "#,
            "\"C:\\RBU\\rbu-gui.exe\" --target-path \"%1\"\n",
        ] {
            assert!(!is_rbu_context_menu_command(bad), "accepted {bad:?}");
        }
        assert!(is_rbu_context_menu_command(
            r#""C:\Program Files\RBU\rbu-gui.exe" --target-path "%1""#
        ));
    }

    #[test]
    fn registry_verb_keys_are_only_the_three_rbu_subkeys() {
        for verb in CONTEXT_MENU_VERB_PATHS {
            let key = context_menu_verb_key(verb).unwrap();
            assert_eq!(key.hive, RegistryHive::Hkcu);
            assert_eq!(key.view, RegistryView::Native64);
            assert!(key.path.starts_with(r"Software\Classes\"));
            assert!(key.path.ends_with("\\RBUUninstall"));
        }
        assert!(context_menu_verb_key("*\\shell").is_none());
        assert!(context_menu_verb_key("Directory\\shell\\Other").is_none());
        assert!(context_menu_verb_key("Software\\Classes\\*\\shell\\RBUUninstall").is_none());
    }
}
