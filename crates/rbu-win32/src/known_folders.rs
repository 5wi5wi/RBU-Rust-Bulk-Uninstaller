use std::path::PathBuf;

use rbu_core::ports::{KnownFolder, KnownFolderError, KnownFolders};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonStartup, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Startup,
    SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

/// Resolves shell known folders through `SHGetKnownFolderPath`.
pub struct Win32KnownFolders;

impl Win32KnownFolders {
    pub fn new() -> Self {
        Self
    }
}

impl Default for Win32KnownFolders {
    fn default() -> Self {
        Self::new()
    }
}

impl KnownFolders for Win32KnownFolders {
    fn path(&self, folder: KnownFolder) -> Result<PathBuf, KnownFolderError> {
        let id = match folder {
            KnownFolder::Desktop => &FOLDERID_Desktop,
            KnownFolder::Documents => &FOLDERID_Documents,
            KnownFolder::StartupUser => &FOLDERID_Startup,
            KnownFolder::StartupCommon => &FOLDERID_CommonStartup,
        };

        // SAFETY: `id` is a valid FOLDERID and the returned string is owned by
        // the shell allocator; the guard frees it exactly once.
        let raw = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }
            .map_err(|error| KnownFolderError::new(error.code().0, error.message()))?;
        let guard = TaskMemGuard(raw);
        if guard.0.is_null() {
            return Err(KnownFolderError::new(
                0x8000_4005u32 as i32,
                "SHGetKnownFolderPath returned a null path",
            ));
        }

        // SAFETY: `raw` is a null-terminated UTF-16 string allocated by the
        // shell and kept alive by `guard` for the duration of this read.
        let text = unsafe { guard.0.to_string() }
            .map_err(|error| KnownFolderError::new(0x8007_0057u32 as i32, error.to_string()))?;
        Ok(PathBuf::from(text))
    }
}

struct TaskMemGuard(windows::core::PWSTR);

impl Drop for TaskMemGuard {
    fn drop(&mut self) {
        // SAFETY: the pointer came from SHGetKnownFolderPath, which allocates
        // with CoTaskMemAlloc, and is freed only here.
        unsafe { CoTaskMemFree(Some(self.0.as_ptr().cast())) };
    }
}
