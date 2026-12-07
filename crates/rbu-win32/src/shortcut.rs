//! Shortcut target resolution through `IShellLinkW`.

use std::path::{Path, PathBuf};

use rbu_core::ports::{ShortcutError, ShortcutResolver};
use windows::core::{IUnknown, Interface, PCWSTR};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

use crate::com::with_sta;
use crate::error::Win32Error;

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32ShortcutResolver;

impl Win32ShortcutResolver {
    pub fn new() -> Self {
        Self
    }
}

impl ShortcutResolver for Win32ShortcutResolver {
    fn resolve(&self, shortcut: &Path) -> Result<PathBuf, ShortcutError> {
        let path = shortcut.to_path_buf();
        with_sta(move || resolve_sta(&path)).map_err(to_shortcut_error)
    }
}

fn resolve_sta(shortcut: &Path) -> Result<PathBuf, Win32Error> {
    // SAFETY: standard COM activation of the documented ShellLink CLSID.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None::<&IUnknown>, CLSCTX_ALL)? };
    // SAFETY: `link` is a live interface and the cast is a documented
    // QueryInterface to its persistence interface.
    let persist: IPersistFile = link.cast()?;
    let wide = to_wide(shortcut);
    // SAFETY: `wide` is null-terminated and lives for the call.
    unsafe { persist.Load(PCWSTR(wide.as_ptr()), STGM_READ)? };

    let mut buffer = vec![0u16; 32_768];
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: the buffer is valid for its full length and `data` is a valid
    // out pointer. Flags are zero, so the raw path is returned.
    unsafe { link.GetPath(&mut buffer, &mut data, 0)? };
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    if length == 0 {
        return Err(Win32Error::Message("shortcut has no target".into()));
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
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
