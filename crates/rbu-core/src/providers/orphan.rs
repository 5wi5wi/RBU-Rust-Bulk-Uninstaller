use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;

use crate::error::ProviderError;
use crate::model::{AppEntry, AppSource, InstallerType};
use crate::paths::SystemPaths;
use crate::ports::FileSystem;
use crate::util::{
    exe_path_from_command, normalize_name_key, normalize_path_key, path_is_within, stable_id,
};

const GENERIC_DIRECTORIES: &[&str] = &[
    "chocolatey",
    "common files",
    "dotnet",
    "hyper-v",
    "installshield installation information",
    "internet explorer",
    "microsoft",
    "microsoft gameinput",
    "microsoft shared",
    "microsoft.net",
    "modifiablewindowsapps",
    "msbuild",
    "reference assemblies",
    "scoop",
    "steam",
    "steamlibrary",
    "temp",
    "uninstall information",
    "update",
    "winget",
    "windows mail",
    "windows media player",
    "windows nt",
    "windows photo viewer",
    "windows powershell",
    "windowsapps",
    "wsl",
    "xboxservice",
];

/// Finds install directories that no provider claimed as installed software.
pub struct OrphanScanner {
    fs: Arc<dyn FileSystem>,
    roots: Vec<PathBuf>,
}

impl OrphanScanner {
    pub fn new(fs: Arc<dyn FileSystem>, paths: &SystemPaths) -> Self {
        let roots = [
            paths.program_files.clone(),
            paths.program_files_x86.clone(),
            paths
                .local_appdata
                .as_ref()
                .map(|root| root.join("Programs")),
        ]
        .into_iter()
        .flatten()
        .collect();
        Self { fs, roots }
    }

    pub fn with_roots(fs: Arc<dyn FileSystem>, roots: Vec<PathBuf>) -> Self {
        Self { fs, roots }
    }

    /// Scan after the provider pass so claimed install locations can be excluded.
    pub fn discover(&self, known: &[AppEntry]) -> Result<Vec<AppEntry>, ProviderError> {
        let normalized_roots: Vec<String> = self
            .roots
            .iter()
            .map(|root| normalize_path_key(root))
            .collect();
        let mut claimed: Vec<String> = known
            .iter()
            .filter_map(|app| app.install_location.as_deref())
            .map(normalize_path_key)
            .collect();
        for app in known {
            self.claim_command_parent(
                &mut claimed,
                &normalized_roots,
                app.uninstall_string.as_deref(),
            );
            self.claim_command_parent(&mut claimed, &normalized_roots, app.display_icon.as_deref());
        }

        let known_names: Vec<(String, String)> = known
            .iter()
            .map(|app| {
                (
                    compact_name(&app.display_name),
                    normalize_name_key(&app.display_name),
                )
            })
            .filter(|(name, _)| !name.is_empty())
            .collect();

        let candidates: Vec<(PathBuf, String, String)> = self
            .roots
            .iter()
            .filter(|root| self.fs.is_dir(root))
            .flat_map(|root| match self.fs.read_dir(root) {
                Ok(entries) => entries,
                Err(error) => {
                    tracing::warn!(path = %root.display(), error = %error, "failed to scan orphan root");
                    Vec::new()
                }
            })
            .filter_map(|entry| {
                if !entry.is_dir {
                    return None;
                }
                let name = entry.path.file_name().and_then(|name| name.to_str())?.to_string();
                if name.starts_with('.') || is_generic_directory(&name) {
                    return None;
                }
                if matches_known_name(&name, &known_names) {
                    return None;
                }
                let candidate = normalize_path_key(&entry.path);
                if claimed
                    .iter()
                    .any(|claimed_path| paths_overlap(claimed_path, &candidate))
                {
                    return None;
                }
                Some((entry.path, name, candidate))
            })
            .collect();

        let orphans = candidates
            .into_par_iter()
            .filter_map(|(path, name, candidate)| {
                if !self.contains_executable(&path, 2) {
                    return None;
                }
                let mut app = AppEntry::new(
                    stable_id("orphan", &[&candidate]),
                    name,
                    AppSource::Orphaned,
                );
                app.install_location = Some(path);
                app.is_orphaned = true;
                app.installer_type = InstallerType::Unknown;
                Some(app)
            })
            .collect();

        Ok(orphans)
    }

    fn claim_command_parent(
        &self,
        claimed: &mut Vec<String>,
        normalized_roots: &[String],
        command: Option<&str>,
    ) {
        let Some(executable) = command.and_then(exe_path_from_command) else {
            return;
        };
        let Some(parent) = executable.parent() else {
            return;
        };
        let parent = normalize_path_key(parent);
        if parent.is_empty() {
            return;
        }
        let inside_root = normalized_roots
            .iter()
            .any(|root| parent != *root && path_is_within(&parent, root));
        if inside_root {
            claimed.push(parent);
        }
    }

    fn contains_executable(&self, directory: &Path, depth: u8) -> bool {
        if depth == 0 {
            return false;
        }
        let Ok(entries) = self.fs.read_dir(directory) else {
            return false;
        };
        if entries.iter().any(|entry| {
            entry.is_file
                && entry
                    .path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        }) {
            return true;
        }
        entries
            .iter()
            .filter(|entry| entry.is_dir)
            .any(|entry| self.contains_executable(&entry.path, depth - 1))
    }
}

fn is_generic_directory(name: &str) -> bool {
    let normalized = name.trim().to_lowercase();
    normalized.starts_with("windows defender") || GENERIC_DIRECTORIES.contains(&normalized.as_str())
}

fn compact_name(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn name_tokens(name: &str) -> Vec<String> {
    name.split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.len() >= 2)
        .map(|token| token.to_ascii_lowercase())
        .collect()
}

fn is_generic_name_token(token: &str) -> bool {
    matches!(
        token,
        "microsoft" | "windows" | "common" | "visual" | "program" | "software" | "app" | "apps"
    )
}

fn matches_known_name(name: &str, known_names: &[(String, String)]) -> bool {
    let candidate = compact_name(name);
    let normalized = normalize_name_key(name);
    let candidate_tokens = name_tokens(name);
    if candidate.is_empty() {
        return false;
    }
    known_names.iter().any(|(known, known_normalized)| {
        let same_first_token = candidate_tokens.len() >= 2
            && candidate_tokens
                .first()
                .is_some_and(|token| token.len() >= 3 && !is_generic_name_token(token))
            && {
                let known_tokens = name_tokens(known_normalized);
                known_tokens.len() >= 2 && known_tokens.first() == candidate_tokens.first()
            };
        *known == candidate
            || (candidate.len() >= 4 && known.starts_with(&candidate))
            || *known_normalized == normalized
            || (normalized.len() >= 2 && known_normalized.starts_with(&format!("{normalized} ")))
            || same_first_token
    })
}

fn paths_overlap(left: &str, right: &str) -> bool {
    left == right
        || left.starts_with(&format!("{right}\\"))
        || right.starts_with(&format!("{left}\\"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RealFileSystem;
    use tempfile::TempDir;

    fn touch_exe(root: &Path, relative: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fake exe").unwrap();
    }

    fn scanner(root: &Path) -> OrphanScanner {
        OrphanScanner::with_roots(Arc::new(RealFileSystem), vec![root.join("Program Files")])
    }

    #[test]
    fn reports_unclaimed_directories_with_executables() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Orphan\orphan.exe");
        std::fs::create_dir_all(root.join(r"Program Files\NoExe\data")).unwrap();

        let orphans = scanner(root).discover(&[]).unwrap();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].display_name, "Orphan");
        assert!(orphans[0].is_orphaned);
        assert_eq!(orphans[0].source, AppSource::Orphaned);
    }

    #[test]
    fn skips_claimed_paths_and_their_children() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Claimed\claimed.exe");
        touch_exe(&root.join("Program Files"), r"Claimed\sub\helper.exe");

        let mut known = AppEntry::new("reg:1", "Claimed", AppSource::Registry);
        known.install_location = Some(root.join(r"Program Files\Claimed"));
        let orphans = scanner(root).discover(&[known]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_generic_directories() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Common Files\tool.exe");
        touch_exe(&root.join("Program Files"), r"Microsoft\thing.exe");
        touch_exe(
            &root.join("Program Files"),
            r"Windows Defender Advanced Threat Protection\MsMpEng.exe",
        );
        let orphans = scanner(root).discover(&[]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_parent_of_uninstall_executable() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        let install = root.join("Program Files").join("ViaUninstall");
        touch_exe(&root.join("Program Files"), r"ViaUninstall\uninstall.exe");

        let mut known = AppEntry::new("reg:2", "Different Name", AppSource::Registry);
        known.uninstall_string = Some(format!(
            "\"{}\" /S",
            install.join("uninstall.exe").display()
        ));

        let orphans = scanner(root).discover(&[known]).unwrap();
        assert!(orphans.is_empty());
    }

    #[test]
    fn skips_directories_matching_known_application_names() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(&root.join("Program Files"), r"Rayburst\rayburst.exe");
        touch_exe(&root.join("Program Files"), r"OBS Studio\obs64.exe");
        touch_exe(&root.join("Program Files"), r"Go\go.exe");
        touch_exe(&root.join("Program Files"), r"vlc-win64\vlc.exe");
        touch_exe(
            &root.join("Program Files"),
            r"Rust stable MSVC 1.93\rustc.exe",
        );

        let mut rayburst = AppEntry::new("reg:3", "Rayburst Renderer", AppSource::Registry);
        rayburst.install_location = None;
        let mut obs = AppEntry::new("reg:4", "obs-studio", AppSource::Registry);
        obs.install_location = None;
        let go = AppEntry::new(
            "msi:go",
            "Go Programming Language amd64 go1.27.0",
            AppSource::Msi,
        );
        let vlc = AppEntry::new("reg:5", "VLC media player", AppSource::Registry);
        let rust = AppEntry::new("msi:rust", "Rust 1.93 (MSVC 64-bit)", AppSource::Msi);

        let orphans = scanner(root)
            .discover(&[rayburst, obs, go, vlc, rust])
            .expect("scan orphans");
        assert!(orphans.is_empty());
    }

    #[test]
    fn only_scans_two_levels_for_executables() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        touch_exe(
            &root.join("Program Files"),
            r"Deep\level1\level2\buried.exe",
        );
        let orphans = scanner(root).discover(&[]).unwrap();
        assert!(orphans.is_empty());
    }
}
