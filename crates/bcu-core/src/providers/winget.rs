use std::path::PathBuf;
use std::sync::Arc;

use crate::error::ProviderError;
use crate::model::{AppEntry, AppSource, Architecture, InstallerType};
use crate::ports::{AppProvider, FileSystem};

/// Discovers portable packages installed by WinGet.
///
/// `%LOCALAPPDATA%\Microsoft\WinGet\Packages` contains a directory per portable
/// package named `<package-id>_<hash>`. The WinGet database and CLI are
/// intentionally not used; the directory scan is sufficient for Phase 1.
pub struct WingetAppProvider {
    fs: Arc<dyn FileSystem>,
    root: Option<PathBuf>,
}

impl WingetAppProvider {
    pub fn new(fs: Arc<dyn FileSystem>, root: Option<PathBuf>) -> Self {
        Self { fs, root }
    }
}

impl AppProvider for WingetAppProvider {
    fn name(&self) -> &'static str {
        "winget"
    }

    fn discover(&self) -> Result<Vec<AppEntry>, ProviderError> {
        let Some(root) = self.root.as_deref() else {
            return Ok(Vec::new());
        };
        if !self.fs.is_dir(root) {
            return Ok(Vec::new());
        }

        let entries = self
            .fs
            .read_dir(root)
            .map_err(|error| ProviderError::new("winget", error))?;
        let mut apps = Vec::new();
        for entry in entries {
            if !entry.is_dir {
                continue;
            }
            let Some(directory_name) = entry.path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let package_id = portable_id(directory_name);
            if package_id.is_empty() {
                continue;
            }

            let mut app = AppEntry::new(
                format!("winget:{package_id}"),
                package_id.clone(),
                AppSource::Winget,
            );
            app.install_location = Some(entry.path);
            app.uninstall_string = Some(format!(
                "winget uninstall --id {package_id} --silent --accept-source-agreements"
            ));
            app.installer_type = InstallerType::Winget;
            app.architecture = Architecture::Neutral;
            apps.push(app);
        }
        Ok(apps)
    }
}

fn portable_id(directory: &str) -> String {
    match directory.rsplit_once('_') {
        Some((id, suffix))
            if !id.is_empty()
                && suffix.len() >= 6
                && suffix.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            id.to_string()
        }
        _ => directory.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RealFileSystem;
    use tempfile::TempDir;

    #[test]
    fn discovers_portable_packages() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("Packages");
        std::fs::create_dir_all(root.join("JanDeDobbeleer.OhMyPosh_abc123def456")).unwrap();
        std::fs::create_dir_all(root.join("NoHash")).unwrap();
        std::fs::write(root.join("stray-file.txt"), "ignore me").unwrap();

        let provider = WingetAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps.len(), 2);
        let ids: Vec<_> = apps.iter().map(|app| app.id.as_str()).collect();
        assert!(ids.contains(&"winget:JanDeDobbeleer.OhMyPosh"));
        assert!(ids.contains(&"winget:NoHash"));
        assert!(apps
            .iter()
            .all(|app| app.installer_type == InstallerType::Winget));
    }

    #[test]
    fn missing_root_is_not_an_error() {
        let provider = WingetAppProvider::new(
            Arc::new(RealFileSystem),
            Some(PathBuf::from(r"C:\does-not-exist-bcu")),
        );
        assert!(provider.discover().unwrap().is_empty());
    }

    #[test]
    fn strips_only_hex_hash_suffixes() {
        assert_eq!(portable_id("Publisher.App_abcdef123456"), "Publisher.App");
        assert_eq!(portable_id("Publisher.App_final"), "Publisher.App_final");
        assert_eq!(portable_id("Plain"), "Plain");
    }
}
