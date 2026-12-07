//! Recycle Bin deletion through `IFileOperation`.

use std::path::Path;

use rbu_core::ports::{DeleteMode, FileRemover, RemoveError, RemoveOutcome};
use windows::core::{IUnknown, BOOL, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, IBindCtx, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE,
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
};

use crate::com::with_sta;
use crate::error::Win32Error;

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32FileRemover;

impl Win32FileRemover {
    pub fn new() -> Self {
        Self
    }
}

impl FileRemover for Win32FileRemover {
    fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError> {
        match mode {
            DeleteMode::Permanent => remove_permanent(path),
            DeleteMode::RecycleBin => {
                let owned = path.to_path_buf();
                with_sta(move || recycle(&owned)).map_err(to_remove_error)
            }
        }
    }
}

fn recycle(path: &Path) -> Result<RemoveOutcome, Win32Error> {
    let wide = to_wide(path);
    // SAFETY: `wide` is null-terminated and lives for the call. The returned
    // shell item is reference-counted and owned locally.
    let item: IShellItem =
        unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>)? };
    // SAFETY: standard COM activation of the documented FileOperation CLSID.
    let operation: IFileOperation =
        unsafe { CoCreateInstance(&FileOperation, None::<&IUnknown>, CLSCTX_ALL)? };
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_RECYCLEONDELETE;
    // SAFETY: `operation` is a live IFileOperation; flags are documented. The
    // progress sink is optional and null.
    unsafe {
        operation.SetOperationFlags(flags)?;
        operation.DeleteItem(&item, None)?;
        operation.PerformOperations()?;
    }
    // SAFETY: `operation` is still live; the out pointer is valid.
    let aborted: BOOL = unsafe { operation.GetAnyOperationsAborted()? };
    if aborted.as_bool() {
        return Err(Win32Error::Message(
            "IFileOperation aborted without recycling the path".into(),
        ));
    }
    if path.exists() {
        return Err(Win32Error::Message(
            "IFileOperation did not remove the path".into(),
        ));
    }
    Ok(RemoveOutcome::Recycled)
}

fn remove_permanent(path: &Path) -> Result<RemoveOutcome, RemoveError> {
    let result = match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) => Err(error),
    };
    result
        .map_err(|error| RemoveError::new(error.raw_os_error().unwrap_or(0), error.to_string()))?;
    Ok(RemoveOutcome::PermanentlyDeleted)
}

fn to_remove_error(error: Win32Error) -> RemoveError {
    RemoveError::new(error.code(), error.to_string())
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
    fn recycle_flags_include_undo_and_recycle_only() {
        let flags =
            FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_RECYCLEONDELETE;
        assert!(flags.contains(FOF_ALLOWUNDO));
        assert!(flags.contains(FOFX_RECYCLEONDELETE));
    }
}
