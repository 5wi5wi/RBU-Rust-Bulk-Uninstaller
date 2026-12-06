//! Filesystem candidate discovery.

use std::path::{Path, PathBuf};

use crate::junk::model::{JunkFailure, JunkKind};
use crate::model::AppEntry;
use crate::paths::SystemPaths;
use crate::ports::{FileSystem, ShortcutResolver};
use crate::safety::PathRole;
use crate::util::{
    exe_path_from_command, expand_env_vars, normalize_name_key, normalize_path_key, path_is_within,
};

pub(super) struct ScannedPath {
    pub app_index: usize,
    pub path: PathBuf,
    pub kind: JunkKind,
    pub role: PathRole,
    pub target: Option<PathBuf>,
}

pub(super) fn collect(
    fs: &dyn FileSystem,
    shortcuts: &dyn ShortcutResolver,
    paths: &SystemPaths,
    apps: &[AppEntry],
    failures: &mut Vec<JunkFailure>,
) -> Vec<ScannedPath> {
    let mut found = Vec::new();
    for (app_index, app) in apps.iter().enumerate() {
        if let Some(install) = &app.install_location {
            if fs.exists(install) && fs.is_dir(install) {
                found.push(ScannedPath {
                    app_index,
                    path: install.clone(),
                    kind: JunkKind::InstallDirectory,
                    role: PathRole::InstallDirectory,
                    target: None,
                });
            }
            if let Some(parent) = install.parent() {
                if is_publisher_parent(parent, paths)
                    && fs.is_dir(parent)
                    && fs.read_dir(parent).is_ok_and(|entries| entries.is_empty())
                {
                    found.push(ScannedPath {
                        app_index,
                        path: parent.to_path_buf(),
                        kind: JunkKind::PublisherDirectory,
                        role: PathRole::PublisherDirectory,
                        target: None,
                    });
                }
            }
        }
        collect_appdata(fs, paths, app, app_index, &mut found);
        collect_shortcuts(fs, shortcuts, paths, app, app_index, failures, &mut found);
        collect_tasks(fs, paths, app, app_index, &mut found);
    }
    found
}

fn collect_appdata(
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    app: &AppEntry,
    app_index: usize,
    found: &mut Vec<ScannedPath>,
) {
    let roots = [
        paths.appdata.as_ref(),
        paths.local_appdata.as_ref(),
        paths.program_data.as_ref(),
    ]
    .into_iter()
    .flatten()
    .cloned()
    .chain(
        paths
            .local_appdata
            .as_ref()
            .map(|root| root.join("Programs")),
    );
    let variants = name_variants(app);
    let publisher = app.publisher.as_deref().map(normalize_name_key);

    for root in roots {
        let Ok(entries) = fs.read_dir(&root) else {
            continue;
        };
        for entry in entries {
            if !entry.is_dir {
                continue;
            }
            let Some(leaf) = entry.path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let leaf_key = normalize_name_key(leaf);
            let is_publisher = publisher.as_deref() == Some(leaf_key.as_str());
            if is_publisher {
                let children = fs.read_dir(&entry.path).unwrap_or_default();
                if children.is_empty() {
                    found.push(ScannedPath {
                        app_index,
                        path: entry.path,
                        kind: JunkKind::PublisherDirectory,
                        role: PathRole::PublisherDirectory,
                        target: None,
                    });
                    continue;
                }
                for child in children {
                    if !child.is_dir {
                        continue;
                    }
                    let Some(child_name) = child.path.file_name().and_then(|name| name.to_str())
                    else {
                        continue;
                    };
                    if variants.contains(&normalize_name_key(child_name)) {
                        found.push(ScannedPath {
                            app_index,
                            path: child.path,
                            kind: JunkKind::AppDataDirectory,
                            role: PathRole::AppDataDirectory,
                            target: None,
                        });
                    }
                }
                continue;
            }
            if variants.contains(&leaf_key) {
                found.push(ScannedPath {
                    app_index,
                    path: entry.path,
                    kind: JunkKind::AppDataDirectory,
                    role: PathRole::AppDataDirectory,
                    target: None,
                });
            }
        }
    }
}

fn collect_shortcuts(
    fs: &dyn FileSystem,
    shortcuts: &dyn ShortcutResolver,
    paths: &SystemPaths,
    app: &AppEntry,
    app_index: usize,
    failures: &mut Vec<JunkFailure>,
    found: &mut Vec<ScannedPath>,
) {
    let variants = name_variants(app);
    let mut roots = Vec::new();
    if let Some(root) = &paths.start_menu_user {
        roots.push((root.clone(), JunkKind::StartMenuShortcut, 5));
    }
    if let Some(root) = &paths.start_menu_common {
        roots.push((root.clone(), JunkKind::StartMenuShortcut, 5));
    }
    if let Some(root) = &paths.desktop_user {
        roots.push((root.clone(), JunkKind::DesktopShortcut, 1));
    }
    if let Some(root) = &paths.desktop_public {
        roots.push((root.clone(), JunkKind::DesktopShortcut, 1));
    }

    for (root, kind, max_depth) in roots {
        let mut links = Vec::new();
        walk_links(fs, &root, max_depth, &mut links);
        for link in links {
            let leaf = link
                .file_stem()
                .and_then(|name| name.to_str())
                .map(normalize_name_key)
                .unwrap_or_default();
            let target = match shortcuts.resolve(&link) {
                Ok(target) => Some(target),
                Err(error) => {
                    if variants.contains(&leaf) {
                        failures.push(JunkFailure {
                            label: link.display().to_string(),
                            message: error.to_string(),
                        });
                    }
                    None
                }
            };
            let target_inside = target
                .as_deref()
                .is_some_and(|target| target_belongs_to(target, app));
            if target_inside || variants.contains(&leaf) {
                found.push(ScannedPath {
                    app_index,
                    path: link,
                    kind,
                    role: PathRole::Shortcut {
                        target: target.clone(),
                    },
                    target,
                });
            }
        }
    }
}

fn walk_links(fs: &dyn FileSystem, root: &Path, max_depth: usize, links: &mut Vec<PathBuf>) {
    if links.len() >= 3_000 || max_depth == 0 || !fs.is_dir(root) {
        return;
    }
    let Ok(entries) = fs.read_dir(root) else {
        return;
    };
    for entry in entries {
        if fs.is_reparse_point(&entry.path) {
            continue;
        }
        if entry.is_dir {
            walk_links(fs, &entry.path, max_depth - 1, links);
        } else if entry
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        {
            links.push(entry.path);
        }
    }
}

fn collect_tasks(
    fs: &dyn FileSystem,
    paths: &SystemPaths,
    app: &AppEntry,
    app_index: usize,
    found: &mut Vec<ScannedPath>,
) {
    let Some(tasks_root) = paths
        .windows_dir
        .as_ref()
        .map(|root| root.join(r"System32\Tasks"))
    else {
        return;
    };
    let Some(install) = &app.install_location else {
        return;
    };
    let mut files = Vec::new();
    walk_files(fs, &tasks_root, 4, &mut files);
    for task in files {
        let Ok(text) = fs.read_to_string(&task) else {
            continue;
        };
        let Some(command) = xml_tag(&text, "Command") else {
            continue;
        };
        let command = expand_env_vars(command.trim_matches('"').trim());
        let Some(command) = exe_path_from_command(&command) else {
            continue;
        };
        let target = command;
        if path_is_within(&normalize_path_key(&target), &normalize_path_key(install)) {
            found.push(ScannedPath {
                app_index,
                path: task,
                kind: JunkKind::ScheduledTask,
                role: PathRole::Other,
                target: Some(target),
            });
        }
    }
}

fn walk_files(fs: &dyn FileSystem, root: &Path, max_depth: usize, files: &mut Vec<PathBuf>) {
    if files.len() >= 2_000 || max_depth == 0 || !fs.is_dir(root) {
        return;
    }
    let Ok(entries) = fs.read_dir(root) else {
        return;
    };
    for entry in entries {
        if fs.is_reparse_point(&entry.path) {
            continue;
        }
        if entry.is_dir {
            walk_files(fs, &entry.path, max_depth - 1, files);
        } else {
            files.push(entry.path);
        }
    }
}

fn xml_tag<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(&text[start..end])
}

pub(super) fn name_variants(app: &AppEntry) -> Vec<String> {
    let mut variants = vec![normalize_name_key(&app.display_name)];
    if let Some(publisher) = &app.publisher {
        let publisher = normalize_name_key(publisher);
        if !publisher.is_empty() {
            variants.push(publisher.clone());
            variants.push(normalize_name_key(&format!(
                "{} {}",
                app.display_name, publisher
            )));
        }
    }
    for separator in [" - ", " (", " v"] {
        if let Some((base, _)) = app.display_name.split_once(separator) {
            variants.push(normalize_name_key(base));
        }
    }
    let words: Vec<&str> = app.display_name.split_whitespace().collect();
    for count in 2..=3.min(words.len()) {
        let candidate = words[..count].join(" ");
        if candidate.len() >= 4
            && !candidate
                .chars()
                .all(|character| character.is_ascii_digit())
        {
            variants.push(normalize_name_key(&candidate));
        }
    }
    variants.retain(|variant| !variant.is_empty());
    variants.sort();
    variants.dedup();
    variants
}

fn target_belongs_to(target: &Path, app: &AppEntry) -> bool {
    app.install_location.as_deref().is_some_and(|install| {
        path_is_within(&normalize_path_key(target), &normalize_path_key(install))
    })
}

fn is_publisher_parent(parent: &Path, paths: &SystemPaths) -> bool {
    let key = normalize_path_key(parent);
    let roots = [
        paths.program_files.as_ref(),
        paths.program_files_x86.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|root| normalize_path_key(root));
    for root in roots {
        if key == root || !path_is_within(&key, &root) {
            continue;
        }
        let parent_key = parent.parent().map(normalize_path_key).unwrap_or_default();
        return parent_key == root;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use crate::test_support::InMemoryFileSystem;

    fn app() -> AppEntry {
        let mut app = AppEntry::new("a", "Acme Editor", AppSource::Registry);
        app.publisher = Some("Acme".into());
        app
    }

    #[test]
    fn variants_include_publisher_and_truncated_name() {
        let variants = name_variants(&app());
        assert!(variants.contains(&"acme editor".into()));
        assert!(variants.contains(&"acme".into()));
    }

    #[test]
    fn appdata_candidates_match_app_and_publisher_children() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let app = app();
        let appdata = paths.appdata.clone().unwrap();
        let fs = InMemoryFileSystem::new()
            .with_file(appdata.join("Acme Editor").join("config.json"), b"{}")
            .with_file(
                appdata.join("Acme").join("Acme Editor").join("cache.bin"),
                b"x",
            );
        let mut found = Vec::new();
        collect_appdata(&fs, &paths, &app, 0, &mut found);
        let names: Vec<_> = found
            .iter()
            .map(|candidate| {
                candidate
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        assert!(names.contains(&"Acme Editor".to_string()));
    }

    #[test]
    fn local_appdata_programs_is_scanned() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let app = app();
        let programs = paths.local_appdata.as_ref().unwrap().join("Programs");
        let fs = InMemoryFileSystem::new()
            .with_file(programs.join("Acme Editor").join("app.exe"), b"exe");
        let mut found = Vec::new();
        collect_appdata(&fs, &paths, &app, 0, &mut found);
        assert!(found
            .iter()
            .any(|candidate| candidate.path == programs.join("Acme Editor")));
    }
}
