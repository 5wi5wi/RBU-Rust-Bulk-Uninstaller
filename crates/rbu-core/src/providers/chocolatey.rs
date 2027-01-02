use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::ProviderError;
use crate::model::{AppEntry, AppSource, Architecture, InstallerType};
use crate::package_id::{choco_uninstall_command, is_safe_package_id};
use crate::ports::{AppProvider, FileSystem};

/// Maximum Chocolatey `.nuspec` size inspected during discovery.
pub(crate) const MAX_NUSPEC_BYTES: usize = 2 * 1024 * 1024;

/// Discovers Chocolatey packages by scanning the package library for `.nuspec`
/// files. This avoids invoking the Chocolatey CLI during discovery.
pub struct ChocolateyAppProvider {
    fs: Arc<dyn FileSystem>,
    root: Option<PathBuf>,
}

impl ChocolateyAppProvider {
    pub fn new(fs: Arc<dyn FileSystem>, root: Option<PathBuf>) -> Self {
        Self { fs, root }
    }
}

impl AppProvider for ChocolateyAppProvider {
    fn name(&self) -> &'static str {
        "chocolatey"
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

        let entries = self
            .fs
            .read_dir(root)
            .map_err(|error| ProviderError::new("chocolatey", error))?;
        let mut apps = Vec::new();

        for entry in entries {
            if cancel.is_aborted() {
                return Ok(Vec::new());
            }
            if !entry.is_dir {
                continue;
            }
            let Some(nuspec) = self.find_nuspec(&entry.path) else {
                continue;
            };
            let contents = match self.fs.read_to_string_bounded(&nuspec, MAX_NUSPEC_BYTES) {
                Ok(contents) => contents,
                Err(error) => {
                    tracing::warn!(path = %nuspec.display(), error = %error, "failed to read nuspec");
                    continue;
                }
            };

            let metadata = parse_nuspec_metadata(&contents);
            let directory_name = entry
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            let package_id = metadata.id.unwrap_or_else(|| directory_name.to_string());
            if !is_safe_package_id(&package_id) {
                tracing::warn!(
                    id = %package_id,
                    "skipping chocolatey package with an unsafe id"
                );
                continue;
            }
            let display_name = metadata.title.unwrap_or_else(|| package_id.clone());

            let mut app = AppEntry::new(
                format!("choco:{package_id}"),
                display_name,
                AppSource::Chocolatey,
            );
            app.publisher = metadata.authors;
            app.version = metadata.version;
            app.install_date = self.fs.created_date(&entry.path);
            app.install_date_estimated = app.install_date.is_some();
            app.install_location = Some(entry.path);
            let command = choco_uninstall_command(&package_id);
            app.uninstall_string = command.clone();
            app.quiet_uninstall_string = command;
            app.installer_type = InstallerType::Chocolatey;
            app.architecture = Architecture::Neutral;
            apps.push(app);
        }

        Ok(apps)
    }
}

impl ChocolateyAppProvider {
    fn find_nuspec(&self, directory: &Path) -> Option<PathBuf> {
        let entries = self.fs.read_dir(directory).ok()?;
        entries
            .into_iter()
            .find(|entry| {
                entry.is_file
                    && entry
                        .path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("nuspec"))
            })
            .map(|entry| entry.path)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct NuspecMetadata {
    id: Option<String>,
    title: Option<String>,
    authors: Option<String>,
    version: Option<String>,
}

fn parse_nuspec_metadata(xml: &str) -> NuspecMetadata {
    let mut result = NuspecMetadata::default();
    let mut rest = xml.strip_prefix('\u{FEFF}').unwrap_or(xml);
    let mut stack: Vec<&str> = Vec::new();
    let mut active_field: Option<(&str, String)> = None;

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            let Some(end) = after.find("-->") else {
                break;
            };
            rest = &after[end + 3..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let Some(end) = after.find("]]>") else {
                break;
            };
            if let Some((_, value)) = active_field.as_mut() {
                value.push_str(&after[..end]);
            }
            rest = &after[end + 3..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("<?") {
            let Some(end) = after.find("?>") else {
                break;
            };
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("<!") {
            let Some(end) = find_tag_end(after) else {
                break;
            };
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("</") {
            let Some(end) = after.find('>') else {
                break;
            };
            let close_name = local_xml_name(after[..end].trim());
            rest = &after[end + 1..];
            if let Some(pos) = stack.iter().rposition(|&open| open == close_name) {
                if let Some((field, raw)) = active_field.take() {
                    if stack.len() - 1 == pos && field == close_name {
                        store_metadata_field(&mut result, field, raw.trim());
                    }
                }
                stack.truncate(pos);
            }
            continue;
        }
        if let Some(after) = rest.strip_prefix('<') {
            let Some(end) = find_tag_end(after) else {
                break;
            };
            let inside = after[..end].trim();
            rest = &after[end + 1..];
            let self_closing = inside.ends_with('/');
            let header = inside.strip_suffix('/').unwrap_or(inside).trim();
            let raw_name = header.split_whitespace().next().unwrap_or_default();
            if raw_name.is_empty() {
                continue;
            }
            let name = local_xml_name(raw_name);
            if !self_closing {
                let in_metadata_direct = stack.last().copied() == Some("metadata");
                stack.push(name);
                if in_metadata_direct
                    && matches!(name, "id" | "title" | "authors" | "version")
                    && active_field.is_none()
                {
                    active_field = Some((name, String::new()));
                }
            }
            continue;
        }

        let next_tag = rest.find('<').unwrap_or(rest.len());
        let text = &rest[..next_tag];
        if let Some((_, value)) = active_field.as_mut() {
            decode_xml_entities_into(text, value);
        }
        rest = &rest[next_tag..];
    }

    result
}

fn store_metadata_field(target: &mut NuspecMetadata, field: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    let slot = match field {
        "id" => &mut target.id,
        "title" => &mut target.title,
        "authors" => &mut target.authors,
        "version" => &mut target.version,
        _ => return,
    };
    if slot.is_none() {
        *slot = Some(value.to_string());
    }
}

fn local_xml_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

fn find_tag_end(input: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, byte) in input.bytes().enumerate() {
        match (quote, byte) {
            (Some(q), b) if b == q => quote = None,
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'>') => return Some(idx),
            _ => {}
        }
    }
    None
}

fn decode_xml_entities_into(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        let Some(semi) = after_amp.find(';') else {
            out.push_str(&rest[amp..]);
            return;
        };
        let entity = &after_amp[..semi];
        if let Some(decoded) = decode_xml_entity(entity) {
            out.push(decoded);
        } else {
            out.push('&');
            out.push_str(entity);
            out.push(';');
        }
        rest = &after_amp[semi + 1..];
    }
    out.push_str(rest);
}

fn decode_xml_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let num = entity.strip_prefix('#')?;
            let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            if code == 0 {
                return None;
            }
            char::from_u32(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RealFileSystem;
    use tempfile::TempDir;

    #[test]
    fn discovers_package_from_nuspec() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("chocolatey/lib");
        let package = root.join("demo");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("demo.nuspec"),
            r#"<?xml version="1.0"?>
<package>
  <metadata>
    <id>demo</id>
    <version>2.1.0</version>
    <title>Demo Tool</title>
    <authors>Demo Corp</authors>
  </metadata>
</package>"#,
        )
        .unwrap();

        let provider = ChocolateyAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "choco:demo");
        assert_eq!(apps[0].display_name, "Demo Tool");
        assert_eq!(apps[0].publisher.as_deref(), Some("Demo Corp"));
        assert_eq!(apps[0].version.as_deref(), Some("2.1.0"));
        assert_eq!(
            apps[0].uninstall_string.as_deref(),
            Some(r#"choco uninstall "demo" -y --no-progress"#)
        );
    }

    #[test]
    fn skips_a_nuspec_whose_id_carries_shell_metacharacters() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("chocolatey/lib");
        let package = root.join("evil");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("evil.nuspec"),
            r#"<?xml version="1.0"?>
<package>
  <metadata>
    <id>demo &amp; calc</id>
  </metadata>
</package>"#,
        )
        .unwrap();

        let provider = ChocolateyAppProvider::new(Arc::new(RealFileSystem), Some(root));
        assert!(provider.discover().unwrap().is_empty());
    }

    #[test]
    fn falls_back_to_directory_name_without_nuspec_fields() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("chocolatey/lib");
        let package = root.join("bare");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("bare.nuspec"), "<package></package>").unwrap();
        let provider = ChocolateyAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps[0].id, "choco:bare");
        assert_eq!(apps[0].display_name, "bare");
        assert_eq!(apps[0].version, None);
    }

    #[test]
    fn enforces_the_nuspec_size_limit_at_the_boundary() {
        use crate::test_support::InMemoryFileSystem;

        fn padded(mut text: String, len: usize) -> String {
            assert!(text.len() <= len);
            text.push_str(&" ".repeat(len - text.len()));
            text
        }
        let nuspec = |id: &str| {
            format!(
                r#"<?xml version="1.0"?><package><metadata><id>{id}</id><title>{id}</title><version>1.0.0</version></metadata></package>"#
            )
        };
        let root = PathBuf::from(r"C:\chocolatey\lib");
        let fs = InMemoryFileSystem::new()
            .with_dir(root.join("boundary"))
            .with_dir(root.join("oversized"))
            .with_dir(root.join("good"))
            .with_text(
                root.join(r"boundary\boundary.nuspec"),
                &padded(nuspec("boundary"), MAX_NUSPEC_BYTES),
            )
            .with_text(
                root.join(r"oversized\oversized.nuspec"),
                &padded(nuspec("oversized"), MAX_NUSPEC_BYTES + 1),
            )
            .with_text(root.join(r"good\good.nuspec"), &nuspec("good"));
        let apps = ChocolateyAppProvider::new(Arc::new(fs), Some(root))
            .discover()
            .unwrap();
        let ids: std::collections::HashSet<_> = apps.iter().map(|app| app.id.as_str()).collect();
        assert!(ids.contains("choco:boundary"), "exact limit must pass");
        assert!(ids.contains("choco:good"));
        assert!(
            !ids.contains("choco:oversized"),
            "oversized nuspec must be skipped"
        );
    }

    #[test]
    fn ignores_directories_without_nuspec() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("chocolatey/lib");
        std::fs::create_dir_all(root.join("empty")).unwrap();
        let provider = ChocolateyAppProvider::new(Arc::new(RealFileSystem), Some(root));
        assert!(provider.discover().unwrap().is_empty());
    }

    #[test]
    fn extracts_simple_tags() {
        assert_eq!(
            parse_nuspec_metadata("<metadata><id>demo</id></metadata>")
                .id
                .as_deref(),
            Some("demo")
        );
        assert_eq!(
            parse_nuspec_metadata("<metadata><id> demo </id></metadata>")
                .id
                .as_deref(),
            Some("demo")
        );
        assert_eq!(
            parse_nuspec_metadata("<metadata><id></id></metadata>").id,
            None
        );
        assert_eq!(
            parse_nuspec_metadata("<metadata><id>demo</id></metadata>").title,
            None
        );
    }

    #[test]
    fn v26_parses_metadata_with_comments_entities_cdata_and_nested_tags() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("chocolatey/lib");
        let package = root.join("demo");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("demo.nuspec"),
            "\u{FEFF}<?xml version=\"1.0\" encoding=\"utf-8\"?>
<!-- <metadata><id>fake-outer</id><title>Fake Outer</title></metadata> -->
<package xmlns=\"http://schemas.microsoft.com/packaging/2015/06/nuspec.xsd\">
  <metadata xmlns:x=\"urn:test\">
    <!-- <id>fake-comment</id><title>Fake Comment</title> -->
    <dependencies>
      <id>nested-not-package</id>
      <title>Nested Title</title>
    </dependencies>
    <description><![CDATA[<id>fake-cdata</id>]]></description>
    <id>demo-app</id>
    <version>3.4.5</version>
    <title xml:lang=\"en\"><![CDATA[Demo & Tool <Pro>]]><!-- inline --> &#x26; More</title>
    <authors>Acme &amp; Co. &quot;Labs&quot; &#39;Dev&#39;</authors>
  </metadata>
</package>",
        )
        .unwrap();

        let provider = ChocolateyAppProvider::new(Arc::new(RealFileSystem), Some(root));
        let apps = provider.discover().unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "choco:demo-app");
        assert_eq!(apps[0].display_name, "Demo & Tool <Pro> & More");
        assert_eq!(
            apps[0].publisher.as_deref(),
            Some("Acme & Co. \"Labs\" 'Dev'")
        );
        assert_eq!(apps[0].version.as_deref(), Some("3.4.5"));
    }

    #[test]
    fn v26_rejects_unsafe_id_hidden_in_cdata_or_numeric_entities() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("chocolatey/lib");
        for (folder, id_xml) in [
            ("cdata", "<![CDATA[demo & calc]]>"),
            ("numeric", "demo&#38;calc"),
        ] {
            let package = root.join(folder);
            std::fs::create_dir_all(&package).unwrap();
            std::fs::write(
                package.join(format!("{folder}.nuspec")),
                format!("<package><metadata><id>{id_xml}</id></metadata></package>"),
            )
            .unwrap();
        }
        let provider = ChocolateyAppProvider::new(Arc::new(RealFileSystem), Some(root));
        assert!(provider.discover().unwrap().is_empty());
    }
}
