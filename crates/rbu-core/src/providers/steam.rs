use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::ProviderError;
use crate::model::{AppEntry, AppSource, Architecture, InstallerType};
use crate::ports::{AppProvider, FileSystem};
use crate::util::normalize_path_key;

use super::steam_vdf::{object_get, parse, VdfValue, MAX_VDF_BYTES};

/// Maximum Steam appmanifest size inspected during discovery.
pub(crate) const MAX_STEAM_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

/// Discovers Steam applications from `libraryfolders.vdf` and app manifests.
pub struct SteamAppProvider {
    fs: Arc<dyn FileSystem>,
    root: Option<PathBuf>,
}

impl SteamAppProvider {
    pub fn new(fs: Arc<dyn FileSystem>, root: Option<PathBuf>) -> Self {
        Self { fs, root }
    }
}

impl AppProvider for SteamAppProvider {
    fn name(&self) -> &'static str {
        "steam"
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
        if !self.fs.is_dir(root) {
            return Ok(Vec::new());
        }

        let mut libraries = vec![root.to_path_buf()];
        let library_file = root.join(r"steamapps\libraryfolders.vdf");
        match self.fs.read_to_string_bounded(&library_file, MAX_VDF_BYTES) {
            Ok(contents) => libraries.extend(parse_library_folders(&contents)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(path = %library_file.display(), error = %error, "failed to read Steam library folders");
            }
        }

        let mut seen_libraries = HashSet::new();
        let mut seen_apps = HashSet::new();
        let mut apps = Vec::new();

        for library in libraries {
            if cancel.is_aborted() {
                return Ok(Vec::new());
            }
            let key = normalize_path_key(&library);
            if !seen_libraries.insert(key) {
                continue;
            }
            let steamapps = library.join("steamapps");
            if !self.fs.is_dir(&steamapps) {
                continue;
            }
            let entries = match self.fs.read_dir(&steamapps) {
                Ok(entries) => entries,
                Err(error) => {
                    tracing::warn!(path = %steamapps.display(), error = %error, "failed to scan Steam library");
                    continue;
                }
            };
            for entry in entries {
                if cancel.is_aborted() {
                    return Ok(Vec::new());
                }
                if !entry.is_file {
                    continue;
                }
                let Some(file_name) = entry.path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let lower = file_name.to_lowercase();
                if !(lower.starts_with("appmanifest_") && lower.ends_with(".acf")) {
                    continue;
                }
                let contents = match self
                    .fs
                    .read_to_string_bounded(&entry.path, MAX_STEAM_MANIFEST_BYTES)
                {
                    Ok(contents) => contents,
                    Err(error) => {
                        tracing::warn!(path = %entry.path.display(), error = %error, "failed to read Steam app manifest");
                        continue;
                    }
                };
                if let Some(mut app) = manifest_entry(&contents, &library) {
                    if seen_apps.insert(app.id.clone()) {
                        app.install_date = self.fs.created_date(&entry.path);
                        app.install_date_estimated = app.install_date.is_some();
                        apps.push(app);
                    }
                }
            }
        }

        Ok(apps)
    }
}

fn parse_library_folders(contents: &str) -> Vec<PathBuf> {
    let Ok(document) = parse(contents) else {
        return Vec::new();
    };
    let Some(folders) = document.get("libraryfolders").and_then(VdfValue::as_object) else {
        return Vec::new();
    };

    let mut paths = Vec::new();
    for value in folders.values() {
        match value {
            VdfValue::String(path) if looks_like_windows_path(path) => {
                paths.push(PathBuf::from(path));
            }
            VdfValue::Object(object) => {
                if let Some(path) = object_get(object, "path")
                    .and_then(VdfValue::as_str)
                    .filter(|path| looks_like_windows_path(path))
                {
                    paths.push(PathBuf::from(path));
                }
            }
            _ => {}
        }
    }
    paths
}

fn looks_like_windows_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
        && !value.chars().any(char::is_control)
}

fn is_safe_install_dir(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('\\')
        && !value.contains('/')
        && !value.contains(':')
        && !value.chars().any(char::is_control)
}

fn manifest_entry(contents: &str, library: &Path) -> Option<AppEntry> {
    if !looks_like_windows_path(&library.to_string_lossy()) {
        return None;
    }
    let document = parse(contents).ok()?;
    let state = document
        .get("AppState")
        .and_then(VdfValue::as_object)
        .or_else(|| document.as_object())?;
    let field = |name: &str| object_get(state, name).and_then(VdfValue::as_str);

    let app_id = field("appid")?.trim();
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Bit 2 (value 4) means "fully installed". Higher bits add update state
    // ("update required", "files missing", "update started") and must not hide
    // an installed game: 6, 20 and 1028 all include the installed bit.
    if field("StateFlags")?.trim().parse::<u32>().ok()? & 4 == 0 {
        return None;
    }
    let name = field("name")?.trim();
    if name.is_empty() {
        return None;
    }
    let install_dir = field("installdir")?.trim();
    if !is_safe_install_dir(install_dir) {
        return None;
    }
    let estimated_size_bytes = field("SizeOnDisk").and_then(|size| size.trim().parse::<u64>().ok());

    let mut app = AppEntry::new(
        format!("steam:{app_id}"),
        name.to_string(),
        AppSource::Steam,
    );
    app.install_location = Some(library.join("steamapps").join("common").join(install_dir));
    app.estimated_size_bytes = estimated_size_bytes;
    app.uninstall_string = Some(format!("steam://uninstall/{app_id}"));
    app.installer_type = InstallerType::Steam;
    app.architecture = Architecture::Neutral;
    Some(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RealFileSystem;
    use tempfile::TempDir;

    fn write_manifest(path: &Path, app_id: u32, name: &str, state: u32, install_dir: &str) {
        let contents = format!(
            r#""AppState"
{{
    "appid" "{app_id}"
    "name" "{name}"
    "StateFlags" "{state}"
    "installdir" "{install_dir}"
    "SizeOnDisk" "4096"
}}"#
        );
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn parses_fixture_manifest() {
        let contents = include_str!("../../../../tests/fixtures/steam/appmanifest_730.acf");
        let app = manifest_entry(contents, Path::new(r"C:\Program Files (x86)\Steam")).unwrap();
        assert_eq!(app.id, "steam:730");
        assert_eq!(app.display_name, "Counter-Strike 2");
        assert_eq!(app.estimated_size_bytes, Some(123_456_789));
        assert_eq!(
            app.install_location.as_deref(),
            Some(Path::new(
                r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive"
            ))
        );
        assert_eq!(
            app.uninstall_string.as_deref(),
            Some("steam://uninstall/730")
        );
    }

    #[test]
    fn enforces_manifest_and_library_size_limits_at_the_boundary() {
        use crate::test_support::InMemoryFileSystem;

        fn padded(mut text: String, len: usize) -> String {
            assert!(text.len() <= len);
            text.push_str(&" ".repeat(len - text.len()));
            text
        }
        fn manifest(app_id: u32, name: &str) -> String {
            format!(
                r#""AppState" {{ "appid" "{app_id}" "name" "{name}" "StateFlags" "4" "installdir" "dir{app_id}" }}"#
            )
        }
        let root = PathBuf::from(r"C:\Steam");
        let steamapps = root.join("steamapps");
        let second = PathBuf::from(r"C:\SteamLibrary");
        let library = padded(
            r#""libraryfolders" { "0" { "path" "C:\\SteamLibrary" } }"#.to_owned(),
            MAX_VDF_BYTES,
        );
        let fs = InMemoryFileSystem::new()
            .with_dir(&root)
            .with_dir(&steamapps)
            .with_dir(second.join("steamapps"))
            .with_text(steamapps.join("libraryfolders.vdf"), &library)
            .with_text(
                steamapps.join("appmanifest_1.acf"),
                &padded(manifest(1, "Boundary"), MAX_STEAM_MANIFEST_BYTES),
            )
            .with_text(
                steamapps.join("appmanifest_2.acf"),
                &padded(manifest(2, "Oversized"), MAX_STEAM_MANIFEST_BYTES + 1),
            )
            .with_text(steamapps.join("appmanifest_3.acf"), &manifest(3, "Good"))
            .with_text(
                second.join(r"steamapps\appmanifest_4.acf"),
                &manifest(4, "Second"),
            );
        let apps = SteamAppProvider::new(Arc::new(fs), Some(root))
            .discover()
            .unwrap();
        let ids: HashSet<_> = apps.iter().map(|app| app.id.as_str()).collect();
        assert!(ids.contains("steam:1"), "exact manifest limit must pass");
        assert!(
            ids.contains("steam:4"),
            "exact libraryfolders limit must be parsed"
        );
        assert!(ids.contains("steam:3"));
        assert!(!ids.contains("steam:2"), "oversized manifest is skipped");

        let root = PathBuf::from(r"C:\Steam");
        let steamapps = root.join("steamapps");
        let oversized_library = padded(
            r#""libraryfolders" { "0" { "path" "C:\\SteamLibrary" } }"#.to_owned(),
            MAX_VDF_BYTES + 1,
        );
        let fs = InMemoryFileSystem::new()
            .with_dir(&root)
            .with_dir(&steamapps)
            .with_dir(second.join("steamapps"))
            .with_text(steamapps.join("libraryfolders.vdf"), &oversized_library)
            .with_text(steamapps.join("appmanifest_3.acf"), &manifest(3, "Good"))
            .with_text(
                second.join(r"steamapps\appmanifest_4.acf"),
                &manifest(4, "Second"),
            );
        let apps = SteamAppProvider::new(Arc::new(fs), Some(root))
            .discover()
            .unwrap();
        let ids: HashSet<_> = apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, HashSet::from(["steam:3"]));
    }

    #[test]
    fn skips_not_fully_installed_apps() {
        let contents = include_str!("../../../../tests/fixtures/steam/appmanifest_730.acf")
            .replace("\"StateFlags\" \"4\"", "\"StateFlags\" \"2\"");
        assert!(manifest_entry(&contents, Path::new(r"C:\Steam")).is_none());
    }

    #[test]
    fn accepts_installed_flag_bits_beyond_exactly_four() {
        // 6 = installed + update required, 20 = installed + files missing,
        // 1028 adds the "update started" bit. Only bit 2 means "fully installed".
        for flags in [4u32, 6, 20, 1028] {
            let contents = include_str!("../../../../tests/fixtures/steam/appmanifest_730.acf")
                .replace(
                    "\"StateFlags\" \"4\"",
                    &format!("\"StateFlags\" \"{flags}\""),
                );
            let app = manifest_entry(&contents, Path::new(r"C:\Steam"));
            assert!(app.is_some(), "StateFlags {flags} is an installed game");
        }
    }

    #[test]
    fn discovers_apps_across_libraries() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("Steam");
        let second = temp.path().join("SteamLibrary");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::create_dir_all(second.join("steamapps")).unwrap();

        let escaped_second = second.display().to_string().replace('\\', "\\\\");
        std::fs::write(
            root.join(r"steamapps\libraryfolders.vdf"),
            format!(
                r#""libraryfolders"
{{
    "0" {{ "path" "{escaped_second}" }}
    "1" {{ "path" "{}" }}
}}"#,
                root.display().to_string().replace('\\', "\\\\")
            ),
        )
        .unwrap();

        write_manifest(
            &root.join(r"steamapps\appmanifest_730.acf"),
            730,
            "Counter-Strike 2",
            4,
            "cs2",
        );
        write_manifest(
            &second.join(r"steamapps\appmanifest_440.acf"),
            440,
            "Team Fortress 2",
            4,
            "tf2",
        );
        write_manifest(
            &second.join(r"steamapps\appmanifest_999.acf"),
            999,
            "Not Installed",
            2,
            "gone",
        );

        let provider = SteamAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps.len(), 2);
        let ids: HashSet<_> = apps.iter().map(|app| app.id.as_str()).collect();
        assert!(ids.contains("steam:730"));
        assert!(ids.contains("steam:440"));
        assert!(!ids.contains("steam:999"));
    }

    #[test]
    fn accepts_v1_library_folders() {
        let contents = include_str!("../../../../tests/fixtures/steam/libraryfolders.vdf");
        let paths = parse_library_folders(contents);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(paths[1], PathBuf::from(r"D:\SteamLibrary"));
    }

    #[test]
    fn missing_root_is_not_an_error() {
        let provider = SteamAppProvider::new(Arc::new(RealFileSystem), None);
        assert!(provider.discover().unwrap().is_empty());
    }

    #[test]
    fn rejects_unc_libraries_traversal_installdirs_and_non_numeric_app_ids() {
        let unc_vdf = r#""libraryfolders" { "0" { "path" "\\\\server\\share\\Steam" } }"#;
        assert!(parse_library_folders(unc_vdf).is_empty());

        let traversal = r#""AppState" { "appid" "730" "name" "Game" "StateFlags" "4" "installdir" "..\\..\\Windows" }"#;
        assert!(manifest_entry(traversal, Path::new(r"C:\Steam")).is_none());

        let absolute_installdir = r#""AppState" { "appid" "730" "name" "Game" "StateFlags" "4" "installdir" "C:\\Windows" }"#;
        assert!(manifest_entry(absolute_installdir, Path::new(r"C:\Steam")).is_none());

        let bad_id = r#""AppState" { "appid" "730?evil=1" "name" "Game" "StateFlags" "4" "installdir" "cs2" }"#;
        assert!(manifest_entry(bad_id, Path::new(r"C:\Steam")).is_none());
    }
}
