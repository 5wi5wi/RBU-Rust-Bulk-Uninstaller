use std::path::PathBuf;

use rbu_core::ports::{KnownFolder, KnownFolderError, KnownFolders};
use windows::core::{Error as CoreError, GUID, HRESULT, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonStartup, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads,
    FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Startup, FOLDERID_Videos, SHGetKnownFolderPath,
    KF_FLAG_DEFAULT,
};

use crate::error::Win32Error;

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

/// OneDrive-aware Desktop directory from `SHGetKnownFolderPath(FOLDERID_Desktop)`.
///
/// Needs no COM apartment. Returns the raw HRESULT on failure so callers keep
/// the shell's code rather than a normalized Win32 code.
pub fn desktop_directory() -> Result<PathBuf, Win32Error> {
    known_folder_path(&FOLDERID_Desktop).map_err(|error| Win32Error::Windows {
        code: error.code().0,
        message: error.message(),
    })
}

pub(crate) fn known_folder_path(id: &GUID) -> Result<PathBuf, CoreError> {
    // SAFETY: `id` is a valid FOLDERID and the returned string is owned by
    // the shell allocator; the guard frees it exactly once.
    let raw = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }?;
    let guard = TaskMemGuard(raw);
    if guard.0.is_null() {
        return Err(CoreError::from_hresult(HRESULT(0x8000_4005u32 as i32)));
    }

    // SAFETY: `raw` is a null-terminated UTF-16 string allocated by the
    // shell and kept alive by `guard` for the duration of this read.
    let text = unsafe { guard.0.to_string() }?;
    Ok(PathBuf::from(text))
}

impl KnownFolders for Win32KnownFolders {
    fn path(&self, folder: KnownFolder) -> Result<PathBuf, KnownFolderError> {
        let id = match folder {
            KnownFolder::Desktop => &FOLDERID_Desktop,
            KnownFolder::Documents => &FOLDERID_Documents,
            KnownFolder::Downloads => &FOLDERID_Downloads,
            KnownFolder::Pictures => &FOLDERID_Pictures,
            KnownFolder::Videos => &FOLDERID_Videos,
            KnownFolder::Music => &FOLDERID_Music,
            KnownFolder::StartupUser => &FOLDERID_Startup,
            KnownFolder::StartupCommon => &FOLDERID_CommonStartup,
        };
        known_folder_path(id)
            .map_err(|error| KnownFolderError::new(error.code().0, error.message()))
    }
}

struct TaskMemGuard(PWSTR);

impl Drop for TaskMemGuard {
    fn drop(&mut self) {
        // SAFETY: the pointer came from SHGetKnownFolderPath, which allocates
        // with CoTaskMemAlloc, and is freed only here.
        unsafe { CoTaskMemFree(Some(self.0.as_ptr().cast())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::{
        safety::{PathRole, SafetyEngine},
        AppEntry, AppSource, RealFileSystem, SystemPaths,
    };

    #[test]
    fn f12_native_folder_ids_match_the_shell() {
        for (folder, id) in [
            (KnownFolder::Downloads, FOLDERID_Downloads),
            (KnownFolder::Pictures, FOLDERID_Pictures),
            (KnownFolder::Videos, FOLDERID_Videos),
            (KnownFolder::Music, FOLDERID_Music),
        ] {
            let expected = known_folder_path(&id).map_err(|e| e.code().0);
            assert_eq!(Win32KnownFolders.path(folder).map_err(|e| e.code), expected);
        }
    }

    // Model shell redirection in an isolated profile without changing the
    // logged-in user's folders or moving any existing data.
    struct Redirected(PathBuf);
    impl KnownFolders for Redirected {
        fn path(&self, folder: KnownFolder) -> Result<PathBuf, KnownFolderError> {
            Ok(self.0.join(format!("Library-{folder:?}")))
        }
    }

    fn check_profile(redirect: bool) {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = SystemPaths::for_test(dir.path());
        let target = dir.path().join("Redirected");
        if redirect {
            assert!(paths
                .apply_known_folders(&Redirected(target.clone()))
                .is_empty());
        }
        let app = AppEntry::new("demo", "Demo", AppSource::Registry);
        let fs = RealFileSystem;
        let safety = SafetyEngine::new(&fs, &paths, &[]);
        for name in ["Downloads", "Pictures", "Videos", "Music"] {
            let mut roots = vec![paths.user_profile.as_ref().unwrap().join(name)];
            if redirect {
                roots.push(target.join(format!("Library-{name}")));
            }
            for root in roots {
                let child = root.join("Demo");
                std::fs::create_dir_all(&child).unwrap();
                for path in [&root, &child] {
                    assert!(
                        safety
                            .assess_path(&app, path, &PathRole::InstallDirectory)
                            .hard_blocked,
                        "{}",
                        path.display()
                    );
                }
            }
        }
        let neighbor = target.join("Library-Downloads-Editor");
        std::fs::create_dir_all(&neighbor).unwrap();
        assert!(
            !safety
                .assess_path(&app, &neighbor, &PathRole::InstallDirectory)
                .hard_blocked
        );
    }

    #[test]
    fn f12_redirected_roots_and_neighbors() {
        check_profile(true);
    }
    #[test]
    fn f12_standard_roots_and_neighbors() {
        check_profile(false);
    }
}
