use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::error::ProviderError;
use crate::model::{AppEntry, AppSource, Architecture, InstallerType};
use crate::package_id::{is_safe_package_id, scoop_uninstall_command};
use crate::ports::{AppProvider, FileSystem};

/// Maximum Scoop `manifest.json` size inspected during discovery.
pub(crate) const MAX_SCOOP_MANIFEST_BYTES: usize = 1024 * 1024;

/// Discovers Scoop applications from `<root>\apps\<name>\current\manifest.json`.
pub struct ScoopAppProvider {
    fs: Arc<dyn FileSystem>,
    root: Option<PathBuf>,
}

impl ScoopAppProvider {
    pub fn new(fs: Arc<dyn FileSystem>, root: Option<PathBuf>) -> Self {
        Self { fs, root }
    }
}

impl AppProvider for ScoopAppProvider {
    fn name(&self) -> &'static str {
        "scoop"
    }

    fn discover(&self) -> Result<Vec<AppEntry>, ProviderError> {
        self.discover_cancellable(&crate::runner::CancellationToken::new())
    }

    fn discover_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> Result<Vec<AppEntry>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        let Some(root) = self.root.as_deref() else {
            return Ok(Vec::new());
        };
        let apps_root = root.join("apps");
        if !self.fs.is_dir(&apps_root) {
            return Ok(Vec::new());
        }

        let entries = self
            .fs
            .read_dir(&apps_root)
            .map_err(|error| ProviderError::new("scoop", error))?;
        let mut apps = Vec::new();

        for entry in entries {
            if cancel.is_aborted() {
                return Ok(Vec::new());
            }
            if !entry.is_dir {
                continue;
            }
            let Some(name) = entry.path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let current = entry.path.join("current");
            if !self.fs.is_dir(&current) {
                continue;
            }
            let manifest_path = current.join("manifest.json");
            let manifest = match self
                .fs
                .read_to_string_bounded(&manifest_path, MAX_SCOOP_MANIFEST_BYTES)
            {
                Ok(contents) => serde_json::from_str::<Value>(&contents).ok(),
                Err(error) => {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        tracing::warn!(path = %manifest_path.display(), error = %error, "failed to read Scoop manifest");
                    }
                    None
                }
            };

            if !is_safe_package_id(name) {
                tracing::warn!(name, "skipping scoop package with an unsafe id");
                continue;
            }
            let mut app =
                AppEntry::new(format!("scoop:{name}"), name.to_string(), AppSource::Scoop);
            app.version = manifest
                .as_ref()
                .and_then(|value| value.get("version"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|version| !version.is_empty())
                .map(ToOwned::to_owned);
            app.install_date = self.fs.created_date(&entry.path);
            app.install_date_estimated = app.install_date.is_some();
            app.install_location = Some(current);
            let command = scoop_uninstall_command(name);
            app.uninstall_string = command.clone();
            app.quiet_uninstall_string = command;
            app.installer_type = InstallerType::Scoop;
            app.architecture = Architecture::Neutral;
            apps.push(app);
        }

        Ok(apps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RealFileSystem;
    use tempfile::TempDir;

    #[test]
    fn discovers_apps_from_custom_root() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("scoop");
        let current = root.join(r"apps\demo\current");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(
            current.join("manifest.json"),
            r#"{"version":"1.4.2","description":"Demo"}"#,
        )
        .unwrap();
        std::fs::create_dir_all(root.join(r"apps\broken\current")).unwrap();

        let provider = ScoopAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps.len(), 2);
        let demo = apps.iter().find(|app| app.id == "scoop:demo").unwrap();
        assert_eq!(demo.version.as_deref(), Some("1.4.2"));
        assert_eq!(demo.installer_type, InstallerType::Scoop);
        assert_eq!(
            demo.uninstall_string.as_deref(),
            Some(r#"scoop uninstall "demo""#)
        );
        let broken = apps.iter().find(|app| app.id == "scoop:broken").unwrap();
        assert_eq!(broken.version, None);
    }

    #[test]
    fn ignores_apps_without_current_directory() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("scoop");
        std::fs::create_dir_all(root.join(r"apps\demo\1.0.0")).unwrap();
        let provider = ScoopAppProvider::new(Arc::new(RealFileSystem), Some(root));
        assert!(provider.discover().unwrap().is_empty());
    }

    #[test]
    fn skips_packages_whose_folder_name_carries_shell_metacharacters() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("scoop");
        let good = root.join(r"apps\demo\current");
        std::fs::create_dir_all(&good).unwrap();
        // `&` and spaces are legal in a folder name but not in an ID.
        std::fs::create_dir_all(root.join(r"apps\Evil & calc\current")).unwrap();

        let provider = ScoopAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "scoop:demo");
        assert!(!apps[0]
            .uninstall_string
            .as_deref()
            .unwrap_or_default()
            .contains("calc"));
    }

    #[test]
    fn enforces_the_manifest_size_limit_at_the_boundary() {
        use crate::test_support::InMemoryFileSystem;

        fn padded(mut text: String, len: usize) -> String {
            assert!(text.len() <= len);
            text.push_str(&" ".repeat(len - text.len()));
            text
        }
        let root = PathBuf::from(r"C:\scoop");
        let apps_root = root.join("apps");
        let fs = InMemoryFileSystem::new()
            .with_dir(apps_root.join("boundary").join("current"))
            .with_dir(apps_root.join("oversized").join("current"))
            .with_dir(apps_root.join("good").join("current"))
            .with_text(
                apps_root.join(r"boundary\current\manifest.json"),
                &padded(
                    r#"{"version":"1.0.0"}"#.to_owned(),
                    MAX_SCOOP_MANIFEST_BYTES,
                ),
            )
            .with_text(
                apps_root.join(r"oversized\current\manifest.json"),
                &padded(
                    r#"{"version":"9.9.9"}"#.to_owned(),
                    MAX_SCOOP_MANIFEST_BYTES + 1,
                ),
            )
            .with_text(
                apps_root.join(r"good\current\manifest.json"),
                r#"{"version":"2.0.0"}"#,
            );
        let apps = ScoopAppProvider::new(Arc::new(fs), Some(root))
            .discover()
            .unwrap();
        let version = |name: &str| {
            apps.iter()
                .find(|app| app.id == format!("scoop:{name}"))
                .and_then(|app| app.version.clone())
        };
        assert_eq!(version("boundary").as_deref(), Some("1.0.0"));
        assert_eq!(version("good").as_deref(), Some("2.0.0"));
        assert_eq!(
            version("oversized"),
            None,
            "oversized manifest is not parsed, while its app stays discoverable"
        );
        assert_eq!(apps.len(), 3);
    }

    #[test]
    fn missing_root_is_not_an_error() {
        let provider = ScoopAppProvider::new(Arc::new(RealFileSystem), None);
        assert!(provider.discover().unwrap().is_empty());
    }
}
