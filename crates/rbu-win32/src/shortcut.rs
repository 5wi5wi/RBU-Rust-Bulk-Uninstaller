//! Shortcut target resolution through `IShellLinkW`.

use std::path::{Path, PathBuf};

use rbu_core::ports::{ShortcutError, ShortcutResolver};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::STGM_READ;

use crate::com::{with_shell_link, with_sta};
use crate::error::Win32Error;

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32ShortcutResolver;

impl Win32ShortcutResolver {
    pub fn new() -> Self {
        Self
    }
}

/// Resolve a `.lnk` for CLI path targeting with strict validation: reject
/// embedded arguments, UNC/device targets, symlinks/reparse targets, missing
/// targets, and paths containing quotes or control characters.
pub fn resolve_shortcut_target(shortcut: &Path) -> Result<PathBuf, Win32Error> {
    if rbu_core::util::is_non_disk_path(shortcut) {
        return Err(Win32Error::Message(
            "shortcut is a UNC or device path".into(),
        ));
    }
    let metadata = std::fs::symlink_metadata(shortcut)
        .map_err(|error| Win32Error::Message(format!("shortcut is unavailable: {error}")))?;
    if is_reparse(&metadata) || !metadata.is_file() {
        return Err(Win32Error::Message(
            "shortcut is not a plain file".to_owned(),
        ));
    }
    let path = shortcut.to_path_buf();
    let resolved = with_sta(move || resolve_sta_checked(&path))?;
    validate_shortcut_target(&resolved)?;
    Ok(resolved)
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

fn resolve_sta_checked(shortcut: &Path) -> Result<PathBuf, Win32Error> {
    let wide = to_wide(shortcut);
    with_shell_link(|link, persist, buffer| {
        // SAFETY: `wide` is null-terminated and lives for the call, and
        // `persist` is the live persistence interface of the worker's link.
        unsafe { persist.Load(PCWSTR(wide.as_ptr()), STGM_READ)? };
        let mut args = vec![0u16; 4096];
        // SAFETY: `args` is a writable UTF-16 buffer for its full length.
        unsafe { link.GetArguments(&mut args)? };
        let args_len = args
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(args.len());
        if args_len != 0 {
            return Err(Win32Error::Message(
                "shortcut has embedded arguments and is refused".into(),
            ));
        }
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `buffer` is valid for its full length and `data` is a valid
        // out pointer. Flags are zero, so the raw path is returned.
        unsafe { link.GetPath(buffer, &mut data, 0)? };
        let length = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(buffer.len());
        if length == 0 {
            return Err(Win32Error::Message("shortcut has no target".into()));
        }
        Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
    })
}

fn validate_shortcut_target(target: &Path) -> Result<(), Win32Error> {
    let text = target
        .to_str()
        .ok_or_else(|| Win32Error::Message("shortcut target is not valid Unicode".into()))?;
    if !target.is_absolute()
        || text.contains('"')
        || text.chars().any(char::is_control)
        || target
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(Win32Error::Message(
            "shortcut target path is malformed".into(),
        ));
    }
    if rbu_core::util::is_non_disk_path(target) {
        return Err(Win32Error::Message(
            "shortcut target is a UNC or device path".into(),
        ));
    }
    let mut current = Some(target);
    while let Some(candidate) = current {
        if candidate.as_os_str().is_empty() {
            break;
        }
        if let Ok(metadata) = std::fs::symlink_metadata(candidate) {
            if is_reparse(&metadata) {
                return Err(Win32Error::Message(
                    "shortcut target contains a reparse point".into(),
                ));
            }
        }
        current = candidate.parent();
    }
    let metadata = std::fs::symlink_metadata(target)
        .map_err(|_| Win32Error::Message("shortcut target is missing".into()))?;
    if is_reparse(&metadata) {
        return Err(Win32Error::Message(
            "shortcut target is a reparse point".into(),
        ));
    }
    Ok(())
}

impl ShortcutResolver for Win32ShortcutResolver {
    fn resolve(&self, shortcut: &Path) -> Result<PathBuf, ShortcutError> {
        let path = shortcut.to_path_buf();
        with_sta(move || resolve_sta(&path)).map_err(to_shortcut_error)
    }
}

fn resolve_sta(shortcut: &Path) -> Result<PathBuf, Win32Error> {
    let wide = to_wide(shortcut);
    // The Shell Link object and its 32 KiB scratch buffer are created once on
    // the shared STA worker and reused for every resolution.
    with_shell_link(|link, persist, buffer| {
        // SAFETY: `wide` is null-terminated and lives for the call, and
        // `persist` is the live persistence interface of the worker's link.
        unsafe { persist.Load(PCWSTR(wide.as_ptr()), STGM_READ)? };

        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `buffer` is valid for its full length and `data` is a valid
        // out pointer. Flags are zero, so the raw path is returned.
        unsafe { link.GetPath(buffer, &mut data, 0)? };
        let length = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(buffer.len());
        if length == 0 {
            return Err(Win32Error::Message("shortcut has no target".into()));
        }
        Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
    })
}

fn to_shortcut_error(error: Win32Error) -> ShortcutError {
    ShortcutError::new(error.code(), error.to_string())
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

    #[test]
    fn forward_slash_unc_and_device_paths_are_refused() {
        for raw in [r"//server/share/x.exe", r"//?/C:/x.exe"] {
            let error = validate_shortcut_target(Path::new(raw)).unwrap_err();
            assert!(
                error.to_string().contains("UNC or device"),
                "{raw}: {error}"
            );
            let error = resolve_shortcut_target(Path::new(raw)).unwrap_err();
            assert!(
                error.to_string().contains("UNC or device"),
                "{raw}: {error}"
            );
        }
    }
}
