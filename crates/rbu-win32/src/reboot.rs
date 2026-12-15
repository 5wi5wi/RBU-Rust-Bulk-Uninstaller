//! Reboot-scheduled deletion through `MoveFileExW`.
//!
//! `MoveFileExW(path, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)` writes the path into
//! the kernel's pending-rename list, which is replayed before the boot-time
//! services start. It is the only way to remove a file a running process keeps
//! open, and it needs an administrator token.
//!
//! One path per call: a directory survives the reboot only if it is empty by
//! then, so `rbu_core::junk::RebootScheduler` walks the tree and calls this
//! depth-first with every child before its parent.

use std::path::Path;

use rbu_core::ports::{ElevationService, RebootDeleteError, RebootDeleteErrorKind, RebootDeleter};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};

use crate::elevation::Win32Elevation;

/// `FILE_ATTRIBUTE_REPARSE_POINT`; a symlink or junction carries this flag.
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// `ERROR_ACCESS_DENIED` in its `FACILITY_WIN32` HRESULT form, which is how
/// the `windows` crate may surface the failure.
const ERROR_ACCESS_DENIED_HRESULT: i32 = 0x8007_0005_u32 as i32;

#[derive(Debug, Clone, Copy)]
pub struct Win32RebootDeleter {
    /// The process token cannot change while the process lives, so the check
    /// runs once instead of on every path.
    elevated: bool,
}

impl Win32RebootDeleter {
    pub fn new() -> Self {
        Self {
            elevated: Win32Elevation::new().is_elevated(),
        }
    }

    /// Same seen-through-the-link check `recycle.rs` uses: `symlink_metadata`
    /// describes the link, never what it points at.
    fn reparse_point(&self, path: &Path) -> Result<bool, RebootDeleteError> {
        let metadata = std::fs::symlink_metadata(path).map_err(|error| {
            RebootDeleteError::new(
                RebootDeleteErrorKind::Io,
                error.raw_os_error().unwrap_or(0),
                error.to_string(),
            )
        })?;
        use std::os::windows::fs::MetadataExt;
        Ok(metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
    }
}

impl Default for Win32RebootDeleter {
    fn default() -> Self {
        Self::new()
    }
}

impl RebootDeleter for Win32RebootDeleter {
    fn schedule(&self, path: &Path) -> Result<(), RebootDeleteError> {
        if !path.is_absolute() {
            return Err(RebootDeleteError::new(
                RebootDeleteErrorKind::InvalidPath,
                0,
                format!(
                    "scheduling a delete on reboot needs an absolute path, got {}",
                    path.display()
                ),
            ));
        }
        if self.reparse_point(path)? {
            return Err(RebootDeleteError::new(
                RebootDeleteErrorKind::ReparsePoint,
                ERROR_ACCESS_DENIED.0 as i32,
                format!(
                    "refusing to schedule the reparse point {} for deletion",
                    path.display()
                ),
            ));
        }
        if !self.elevated {
            return Err(RebootDeleteError::elevation_required());
        }

        let wide = to_wide(path);
        // SAFETY: `wide` is null-terminated and outlives the call. The second
        // argument is NULL because the entry only registers a delete, not a
        // rename, which is what MOVEFILE_DELAY_UNTIL_REBOOT documents.
        let result = unsafe {
            MoveFileExW(
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                MOVEFILE_DELAY_UNTIL_REBOOT,
            )
        };
        result.map_err(|error| {
            let code = error.code().0;
            RebootDeleteError::new(kind_for_code(code), code, error.message())
        })
    }
}

/// `MoveFileExW` needs an administrator token, so an access-denied failure
/// (bare or HRESULT form) means elevation is missing, not a generic I/O fault.
fn kind_for_code(code: i32) -> RebootDeleteErrorKind {
    if code == ERROR_ACCESS_DENIED.0 as i32 || code == ERROR_ACCESS_DENIED_HRESULT {
        RebootDeleteErrorKind::ElevationRequired
    } else {
        RebootDeleteErrorKind::Io
    }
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
    fn a_relative_path_is_rejected_before_anything_else() {
        let error = Win32RebootDeleter { elevated: true }
            .schedule(Path::new(r"relative\file.exe"))
            .expect_err("relative paths cannot be queued for a reboot");

        assert_eq!(error.kind, RebootDeleteErrorKind::InvalidPath);
    }

    #[test]
    fn a_missing_path_fails_as_io_not_as_missing_elevation() {
        let temp = tempfile::TempDir::new().expect("temp dir");
        let error = Win32RebootDeleter { elevated: false }
            .schedule(&temp.path().join("gone.exe"))
            .expect_err("a path that does not exist cannot be queued");

        assert_eq!(error.kind, RebootDeleteErrorKind::Io);
        assert!(!error.is_elevation_required());
    }

    #[test]
    fn an_unelevated_process_gets_the_typed_elevation_error() {
        let temp = tempfile::TempDir::new().expect("temp dir");
        let file = temp.path().join("locked.dll");
        std::fs::write(&file, b"dll").expect("write fixture");

        let error = Win32RebootDeleter { elevated: false }
            .schedule(&file)
            .expect_err("an unelevated process cannot queue a reboot delete");

        assert!(error.is_elevation_required());
        assert_eq!(error.kind, RebootDeleteErrorKind::ElevationRequired);
    }

    #[test]
    fn access_denied_codes_require_elevation_in_both_forms() {
        assert_eq!(
            kind_for_code(ERROR_ACCESS_DENIED.0 as i32),
            RebootDeleteErrorKind::ElevationRequired
        );
        assert_eq!(kind_for_code(5), RebootDeleteErrorKind::ElevationRequired);
        assert_eq!(
            kind_for_code(ERROR_ACCESS_DENIED_HRESULT),
            RebootDeleteErrorKind::ElevationRequired
        );
        assert_eq!(
            kind_for_code(0x8007_0005_u32 as i32),
            RebootDeleteErrorKind::ElevationRequired
        );
    }

    #[test]
    fn non_access_denied_codes_are_io() {
        assert_eq!(kind_for_code(32), RebootDeleteErrorKind::Io);
        assert_eq!(
            kind_for_code(0x8007_0020_u32 as i32),
            RebootDeleteErrorKind::Io
        );
        assert_eq!(kind_for_code(2), RebootDeleteErrorKind::Io);
    }
}
