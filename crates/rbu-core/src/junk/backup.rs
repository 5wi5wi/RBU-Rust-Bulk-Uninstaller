//! UTF-16 `.reg` export written before any registry deletion.

use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ports::{
    FileWriter, RegistryData, RegistryError, RegistryHive, RegistryKey, RegistryReader,
    RegistryValue, RegistryValueKind, RegistryView, REG_BINARY, REG_DWORD, REG_EXPAND_SZ,
    REG_MULTI_SZ, REG_QWORD, REG_SZ,
};
use crate::update::sha256_bytes;
use crate::util::stable_path_id;

const MAX_KEYS: usize = 20_000;
pub const BACKUP_MANIFEST_VERSION: u32 = 2;
pub const BACKUP_MANIFEST_FILE: &str = "manifest.json";
pub const MAX_BACKUP_FILES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupEntry {
    pub hive: RegistryHive,
    pub view: RegistryView,
    pub key: String,
    pub file: String,
    pub note: String,
    #[serde(alias = "size")]
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupManifest {
    pub version: u32,
    pub created_unix: i64,
    pub entries: Vec<BackupEntry>,
}

#[derive(Debug, Clone)]
pub struct RegistryBackup {
    pub directory: PathBuf,
    pub entries: Vec<BackupEntry>,
}

/// One `.reg` file whose length and SHA-256 match the v2 manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedBackupFile {
    pub file: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
}

/// A backup folder whose manifest and every `.reg` file passed verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedBackup {
    pub directory: PathBuf,
    pub created_unix: i64,
    pub entries: Vec<BackupEntry>,
    pub files: Vec<VerifiedBackupFile>,
}

/// Trust classification shown before a restore is allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupHealth {
    Verified,
    LegacyUnverified,
    Invalid(String),
}

impl RegistryBackup {
    /// Serialize every tree into memory, then write the files. A read error
    /// aborts before anything is written, so cleanup can abort with no deletion.
    pub fn build(
        reader: &dyn RegistryReader,
        writer: &dyn FileWriter,
        backup_root: &Path,
        keys: &[RegistryKey],
    ) -> Result<Self, RegistryError> {
        Self::build_reviewed(reader, writer, backup_root, keys, &[])
    }

    pub(crate) fn build_reviewed(
        reader: &dyn RegistryReader,
        writer: &dyn FileWriter,
        backup_root: &Path,
        keys: &[RegistryKey],
        registrations: &[(&RegistryKey, Option<&RegistryValue>)],
    ) -> Result<Self, RegistryError> {
        Self::build_with_reservation(reader, writer, backup_root, keys, registrations, |path| {
            writer.reserve_backup(path)
        })
    }

    pub(crate) fn build_with_reservation(
        reader: &dyn RegistryReader,
        writer: &dyn FileWriter,
        backup_root: &Path,
        keys: &[RegistryKey],
        registrations: &[(&RegistryKey, Option<&RegistryValue>)],
        reserve: impl FnOnce(&Path) -> std::io::Result<PathBuf>,
    ) -> Result<Self, RegistryError> {
        if keys.len().saturating_add(registrations.len()) > MAX_BACKUP_FILES {
            return Err(RegistryError::new(-5, "too many keys for one backup"));
        }
        if keys
            .iter()
            .chain(registrations.iter().map(|(key, _)| *key))
            .any(|k| !writer.supports_backup_hive(k.hive))
        {
            return Err(RegistryError::new(
                -5,
                "Run HKLM cleanup as administrator and HKCU cleanup without elevation.",
            ));
        }
        let created_unix = time::OffsetDateTime::now_utc().unix_timestamp();
        validate_write_root(backup_root).map_err(|error| RegistryError::new(-2, error))?;
        let mut files = Vec::new();
        let mut entries = Vec::new();
        for key in keys {
            let mut lines = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
            let mut key_count = 0;
            export_tree(reader, key, &mut lines, &mut key_count, 0)?;
            // Keys and view tags come from the registry, so the file name must
            // be derived only from the path-safe stable hash.
            let name = format!(
                "{}.reg",
                stable_path_id(
                    "backup",
                    &[&key.path, hive_tag(key.hive), view_tag(key.view)]
                )
            );
            let bytes = encode_reg(&lines);
            files.push((name.clone(), bytes.clone()));
            entries.push(BackupEntry {
                hive: key.hive,
                view: key.view,
                key: key.path.clone(),
                file: name,
                note: "Registry values are exported with their original type codes and unexpanded data"
                    .into(),
                bytes: bytes.len() as u64,
                sha256: sha256_bytes(&bytes),
            });
        }
        // Never export an entire shared key for one broken value. These
        // snapshots contain either the exact reviewed REG_SZ or an empty key.
        for &(key, value) in registrations {
            if key.path.chars().any(char::is_control) {
                return Err(RegistryError::new(-5, "Unsafe registry section name"));
            }
            let mut lines = format!(
                "Windows Registry Editor Version 5.00\r\n\r\n[{}]\r\n",
                registry_path(key)
            );
            let leaf = value.map_or("", |v| v.name.as_str());
            if let Some(value) = value {
                write_value(&mut lines, value);
            }
            lines.push_str("\r\n");
            let name = format!(
                "{}.reg",
                stable_path_id(
                    "registration",
                    &[hive_tag(key.hive), view_tag(key.view), &key.path, leaf]
                )
            );
            let bytes = encode_reg(&lines);
            files.push((name.clone(), bytes.clone()));
            entries.push(BackupEntry {
                hive: key.hive,
                view: key.view,
                key: key.path.clone(),
                file: name,
                note: value.map_or_else(
                    || "Empty app key".to_string(),
                    |_| format!("Only value {leaf}"),
                ),
                bytes: bytes.len() as u64,
                sha256: sha256_bytes(&bytes),
            });
        }
        let manifest = BackupManifest {
            version: BACKUP_MANIFEST_VERSION,
            created_unix,
            entries: entries.clone(),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|error| RegistryError::new(-1, error.to_string()))?;

        let directory =
            reserve(backup_root).map_err(|error| RegistryError::new(-2, error.to_string()))?;
        let backup_root = directory.as_path();
        reject_reparse_chain(backup_root).map_err(|error| RegistryError::new(-2, error))?;
        for (name, bytes) in &files {
            validate_manifest_file_name(name).map_err(|error| RegistryError::new(-3, error))?;
            writer
                .write(&backup_root.join(name), bytes)
                .map_err(|error| RegistryError::new(-3, error.to_string()))?;
        }
        writer
            .write(&backup_root.join(BACKUP_MANIFEST_FILE), &manifest_bytes)
            .map_err(|error| RegistryError::new(-4, error.to_string()))?;

        writer
            .verify_backup(backup_root, &manifest_bytes)
            .map_err(|error| {
                RegistryError::new(-5, format!("backup verification failed: {error}"))
            })?;
        Ok(Self { directory, entries })
    }
}

/// Lexical checks shared by backup writes and restore verification.
pub fn validate_backup_root_path(directory: &Path) -> Result<(), String> {
    if directory
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("backup directory must not contain '..'".into());
    }
    if directory.as_os_str().is_empty()
        || directory
            .to_string_lossy()
            .chars()
            .any(|ch| ch.is_control() || ch == '"')
    {
        return Err("backup directory contains invalid characters".into());
    }
    Ok(())
}

fn validate_write_root(directory: &Path) -> Result<(), String> {
    validate_backup_root_path(directory)?;
    reject_reparse_chain(directory)?;
    if let Ok(metadata) = fs::symlink_metadata(directory) {
        if is_reparse(&metadata) || !metadata.is_dir() {
            return Err("backup root is not a plain directory".into());
        }
    }
    Ok(())
}

/// A manifest entry must be a plain base `.reg` file name, never a path.
pub fn validate_manifest_file_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.eq_ignore_ascii_case(BACKUP_MANIFEST_FILE)
        || name.contains(['/', '\\', ':', '"'])
        || name.chars().any(char::is_control)
        || Path::new(name)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || Path::new(name).file_name().and_then(|part| part.to_str()) != Some(name)
    {
        return Err(format!(
            "manifest file name is not a canonical base name: {name:?}"
        ));
    }
    if !name
        .rsplit_once('.')
        .is_some_and(|(stem, extension)| !stem.is_empty() && extension.eq_ignore_ascii_case("reg"))
    {
        return Err(format!("manifest entry is not a .reg file: {name:?}"));
    }
    Ok(())
}

pub fn is_lowercase_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// Reject symlinks/junctions on `path` and every existing ancestor.
fn reject_reparse_chain(path: &Path) -> Result<(), String> {
    let mut current = Some(path);
    while let Some(candidate) = current {
        if candidate.as_os_str().is_empty() {
            break;
        }
        match fs::symlink_metadata(candidate) {
            Ok(metadata) if is_reparse(&metadata) => {
                return Err(format!(
                    "refusing reparse point in backup path: {}",
                    candidate.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "could not inspect {}: {error}",
                    candidate.display()
                ))
            }
        }
        current = candidate.parent();
    }
    Ok(())
}

fn normalize_canonical(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(text) = path.to_str() {
            if let Some(rest) = text.strip_prefix(r"\\?\") {
                if rest.as_bytes().get(1) == Some(&b':') {
                    return PathBuf::from(rest);
                }
            }
        }
    }
    path
}

fn canonical_backup_root(directory: &Path) -> Result<PathBuf, String> {
    if !directory.is_absolute() {
        return Err("backup directory must be an absolute path".into());
    }
    validate_backup_root_path(directory)?;
    reject_reparse_chain(directory)?;
    let metadata = fs::symlink_metadata(directory).map_err(|error| {
        format!(
            "backup folder {} is unavailable: {error}",
            directory.display()
        )
    })?;
    if is_reparse(&metadata) || !metadata.is_dir() {
        return Err(format!(
            "backup folder {} is not a plain directory",
            directory.display()
        ));
    }
    let root = normalize_canonical(
        fs::canonicalize(directory)
            .map_err(|error| format!("could not canonicalize {}: {error}", directory.display()))?,
    );
    Ok(root)
}

fn read_plain_file(root: &Path, path: &Path) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("could not inspect {}: {error}", path.display()))?;
    if is_reparse(&metadata) || !metadata.is_file() {
        return Err(format!("{} is not a plain file", path.display()));
    }
    let canonical = normalize_canonical(
        fs::canonicalize(path)
            .map_err(|error| format!("could not canonicalize {}: {error}", path.display()))?,
    );
    if canonical.parent() != Some(root) {
        return Err(format!("{} escapes the backup folder", path.display()));
    }
    fs::read(&canonical).map_err(|error| format!("could not read {}: {error}", path.display()))
}

fn parse_v2_manifest(bytes: &[u8]) -> Result<BackupManifest, String> {
    let manifest: BackupManifest = serde_json::from_slice(bytes)
        .map_err(|error| format!("malformed backup manifest: {error}"))?;
    if manifest.version != BACKUP_MANIFEST_VERSION {
        return Err(format!(
            "unsupported backup manifest version {}",
            manifest.version
        ));
    }
    if manifest.entries.len() > MAX_BACKUP_FILES {
        return Err(format!(
            "{} backup files exceed the limit of {MAX_BACKUP_FILES}. No files imported.",
            manifest.entries.len()
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for entry in &manifest.entries {
        validate_manifest_file_name(&entry.file)?;
        if !seen.insert(entry.file.to_ascii_lowercase()) {
            return Err(format!("duplicate manifest entry: {}", entry.file));
        }
        if !is_lowercase_sha256_hex(&entry.sha256) {
            return Err(format!("invalid SHA-256 for {}", entry.file));
        }
    }
    Ok(manifest)
}

/// Verify a backup folder: manifest v2, exact file membership, byte lengths
/// and lowercase SHA-256 digests, with every reparse point and escape refused.
/// Reads each `.reg` from one handle; returns the verified files in order.
pub fn verify_backup_directory(directory: &Path) -> Result<VerifiedBackup, String> {
    let root = canonical_backup_root(directory)?;
    let manifest_path = root.join(BACKUP_MANIFEST_FILE);
    let manifest_bytes = read_plain_file(&root, &manifest_path)
        .map_err(|error| format!("backup manifest unavailable: {error}"))?;
    verify_manifest_files(root, &manifest_bytes)
}

fn verify_manifest_files(root: PathBuf, manifest_bytes: &[u8]) -> Result<VerifiedBackup, String> {
    let manifest = parse_v2_manifest(manifest_bytes)?;

    let mut actual = std::collections::BTreeMap::new();
    let read_dir = fs::read_dir(&root)
        .map_err(|error| format!("could not list {}: {error}", root.display()))?;
    for entry in read_dir {
        let entry = entry.map_err(|error| format!("could not list backup folder: {error}"))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("could not inspect backup entry: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_reparse(&metadata) && name.to_ascii_lowercase().ends_with(".reg") {
            return Err(format!("refusing reparse point in backup folder: {name}"));
        }
        if name.eq_ignore_ascii_case(BACKUP_MANIFEST_FILE) {
            continue;
        }
        if name.to_ascii_lowercase().ends_with(".reg") {
            if !metadata.is_file() {
                return Err(format!("backup entry {name} is not a file"));
            }
            actual.insert(name, entry.path());
        }
    }

    let expected: std::collections::BTreeSet<String> = manifest
        .entries
        .iter()
        .map(|entry| entry.file.clone())
        .collect();
    for entry in &manifest.entries {
        if !actual.contains_key(&entry.file) {
            return Err(format!(
                "manifest entry {} is missing from the backup folder",
                entry.file
            ));
        }
    }
    for name in actual.keys() {
        if !expected.contains(name) {
            return Err(format!("extra .reg file not listed in manifest: {name}"));
        }
    }

    let mut files = Vec::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        let path = actual
            .get(&entry.file)
            .ok_or_else(|| format!("missing backup file {}", entry.file))?;
        let bytes = read_plain_file(&root, path)?;
        if bytes.len() as u64 != entry.bytes {
            return Err(format!(
                "byte length mismatch for {}: expected {}, got {}",
                entry.file,
                entry.bytes,
                bytes.len()
            ));
        }
        let digest = sha256_bytes(&bytes);
        if digest != entry.sha256 {
            return Err(format!(
                "SHA-256 mismatch for {}: expected {}, got {digest}",
                entry.file, entry.sha256
            ));
        }
        files.push(VerifiedBackupFile {
            file: entry.file.clone(),
            path: root.join(&entry.file),
            bytes: entry.bytes,
            sha256: entry.sha256.clone(),
        });
    }
    Ok(VerifiedBackup {
        directory: root,
        created_unix: manifest.created_unix,
        entries: manifest.entries,
        files,
    })
}

/// Legacy backup folders (v1 or no manifest) are never trusted as verified.
pub fn inspect_backup_directory(directory: &Path) -> BackupHealth {
    match inspect_backup_contents(directory) {
        Ok(Some(_)) => BackupHealth::Verified,
        Ok(None) => BackupHealth::LegacyUnverified,
        Err(message) => BackupHealth::Invalid(message),
    }
}

/// Return the verified files in the same pass. Only legacy folders yield None.
/// Call again immediately before restoring, regardless of earlier UI snapshots.
pub fn inspect_backup_contents(directory: &Path) -> Result<Option<VerifiedBackup>, String> {
    let root = canonical_backup_root(directory)?;
    let manifest_path = root.join(BACKUP_MANIFEST_FILE);
    let manifest_bytes = match fs::symlink_metadata(&manifest_path) {
        Ok(metadata) if is_reparse(&metadata) || !metadata.is_file() => {
            return Err("backup manifest is not a plain file".into())
        }
        Ok(_) => Some(read_plain_file(&root, &manifest_path)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
    };
    let count = fs::read_dir(&root).ok().map_or(0, |entries| {
        entries
            .flatten()
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("reg"))
            })
            .count()
    });
    if count == 0 {
        return Err("no .reg backups in folder".into());
    }
    if count > MAX_BACKUP_FILES {
        return Err(format!(
            "{count} files skipped. Restore limit is {MAX_BACKUP_FILES}."
        ));
    }
    let Some(manifest_bytes) = manifest_bytes else {
        return Ok(None);
    };
    let manifest_value: serde_json::Value = match serde_json::from_slice(&manifest_bytes) {
        Ok(value) => value,
        Err(_) => return Err("malformed backup manifest".into()),
    };
    let version = manifest_value
        .get("version")
        .and_then(|value| value.as_u64());
    match version {
        Some(2) => verify_manifest_files(root, &manifest_bytes).map(Some),
        Some(version) if version < 2 => Ok(None),
        None if manifest_value
            .get("entries")
            .is_some_and(|entries| entries.is_array()) =>
        {
            // Pre-v2 manifests carried no version field and no hashes.
            Ok(None)
        }
        _ => Err("unsupported or malformed backup manifest".into()),
    }
}

/// Canonical `.reg` files of an unhashed legacy folder, with reparse and
/// traversal refusal. Used only after an explicit unverified confirmation.
pub fn legacy_backup_files(directory: &Path) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let root = canonical_backup_root(directory)?;
    let mut files = Vec::new();
    let read_dir = fs::read_dir(&root)
        .map_err(|error| format!("could not list {}: {error}", root.display()))?;
    for entry in read_dir {
        let entry = entry.map_err(|error| format!("could not list backup folder: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.to_ascii_lowercase().ends_with(".reg") {
            continue;
        }
        validate_manifest_file_name(&name)?;
        let path = root.join(&name);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("could not inspect {}: {error}", path.display()))?;
        if is_reparse(&metadata) || !metadata.is_file() {
            return Err(format!("refusing reparse or non-file entry {name}"));
        }
        let canonical = normalize_canonical(
            fs::canonicalize(&path)
                .map_err(|error| format!("could not canonicalize {}: {error}", path.display()))?,
        );
        if canonical.parent() != Some(root.as_path()) {
            return Err(format!("{name} escapes the backup folder"));
        }
        files.push(canonical);
    }
    files.sort();
    if files.len() > MAX_BACKUP_FILES {
        return Err(format!(
            "{} backup files exceed the limit of {MAX_BACKUP_FILES}. No files imported.",
            files.len()
        ));
    }
    if files.is_empty() {
        return Err("no .reg backups were found".into());
    }
    Ok((root, files))
}

fn export_tree(
    reader: &dyn RegistryReader,
    key: &RegistryKey,
    output: &mut String,
    count: &mut usize,
    depth: usize,
) -> Result<(), RegistryError> {
    if key.path.chars().any(char::is_control) {
        return Err(RegistryError::new(-5, "Unsafe registry section name"));
    }
    if depth > 64 {
        return Err(RegistryError::new(
            -5,
            "registry tree exceeds backup depth limit",
        ));
    }
    *count += 1;
    if *count > MAX_KEYS {
        return Err(RegistryError::new(
            -5,
            "registry tree exceeds backup key limit",
        ));
    }
    write!(output, "[{}]\r\n", registry_path(key))
        .map_err(|error| RegistryError::new(-6, error.to_string()))?;
    for value in reader.values(key)? {
        write_value(output, &value);
    }
    output.push_str("\r\n");

    let mut children = reader.subkeys(key)?;
    children.sort();
    for child in children {
        export_tree(reader, &key.child(&child), output, count, depth + 1)?;
    }
    Ok(())
}

fn write_value(output: &mut String, value: &RegistryValue) {
    if value.name.is_empty() {
        output.push('@');
    } else {
        output.push('"');
        output.push_str(&escape_string(&value.name));
        output.push('"');
    }
    output.push('=');
    match (value.raw_type, &value.data) {
        (REG_SZ, RegistryData::String(text))
            if value.kind == RegistryValueKind::String
                && value.raw_bytes == utf16_null_terminated(text) =>
        {
            output.push('"');
            output.push_str(&escape_string(text));
            output.push('"');
        }
        (REG_EXPAND_SZ, _) => {
            output.push_str("hex(2):");
            output.push_str(&hex_bytes(&value.raw_bytes));
        }
        (REG_DWORD, RegistryData::Dword(number)) if value.raw_bytes.len() == 4 => {
            output.push_str(&format!("dword:{number:08x}"));
        }
        (REG_QWORD, RegistryData::Qword(_)) => {
            output.push_str("hex(b):");
            output.push_str(&hex_bytes(&value.raw_bytes));
        }
        (REG_MULTI_SZ, RegistryData::MultiString(_)) => {
            output.push_str("hex(7):");
            output.push_str(&hex_bytes(&value.raw_bytes));
        }
        (REG_BINARY, _) => {
            output.push_str("hex:");
            output.push_str(&hex_bytes(&value.raw_bytes));
        }
        (type_code, _) => {
            output.push_str(&format!("hex({type_code:x}):"));
            output.push_str(&hex_bytes(&value.raw_bytes));
        }
    }
    output.push_str("\r\n");
}

fn escape_string(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn utf16_null_terminated(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for unit in text.encode_utf16().chain(std::iter::once(0)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn hex_bytes(bytes: &[u8]) -> String {
    let parts: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    wrap_hex(&parts)
}

fn wrap_hex(parts: &[String]) -> String {
    let mut output = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        if index > 0 && index % 25 == 0 {
            output.push_str("\\\r\n  ");
        }
        output.push_str(part);
    }
    output
}

fn encode_reg(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xfe];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn registry_path(key: &RegistryKey) -> String {
    let mut path = key.path.clone();
    if key.hive == RegistryHive::Hklm && key.view == RegistryView::Native32 {
        // Native32 keys are stored logically without WOW6432Node; the export
        // must name the physical key or restoring it would hit the 64-bit view.
        if let Some(rest) = path
            .get(..9)
            .filter(|prefix| prefix.eq_ignore_ascii_case("Software\\"))
            .map(|_| &path[9..])
        {
            if !rest
                .get(..12)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("WOW6432Node\\"))
            {
                path = format!("{}\\WOW6432Node\\{}", &path[..8], rest);
            }
        }
    }
    format!("{}\\{}", hive_tag(key.hive), path)
}

fn hive_tag(hive: RegistryHive) -> &'static str {
    match hive {
        RegistryHive::Hklm => "HKEY_LOCAL_MACHINE",
        RegistryHive::Hkcu => "HKEY_CURRENT_USER",
    }
}

fn view_tag(view: RegistryView) -> &'static str {
    match view {
        RegistryView::Native64 => "64",
        RegistryView::Native32 => "32",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::REG_NONE;
    use crate::test_support::{dword_value, string_value, MockRegistry};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct MemoryWriter {
        files: Arc<Mutex<std::collections::HashMap<PathBuf, Vec<u8>>>>,
    }

    impl FileWriter for MemoryWriter {
        fn verify_backup(&self, root: &Path, manifest: &[u8]) -> std::io::Result<()> {
            let files = self.files.lock().unwrap();
            assert_eq!(files[&root.join("manifest.json")], manifest);
            Ok(())
        }
        fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
            Ok(())
        }

        fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            self.files
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), bytes.to_vec());
            Ok(())
        }
    }

    #[test]
    fn r11_combined_limit_precedes_reservation() {
        let root = tempfile::tempdir().unwrap();
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Demo");
        let registry = MockRegistry::new().with_key(key.clone(), vec![]);
        let values: Vec<_> = (0..512)
            .map(|i| string_value(&format!("value-{i}"), "example"))
            .collect();
        for count in [511, 512, 513] {
            let writer = MemoryWriter::default();
            let registrations: Vec<_> = values
                .iter()
                .take(count - 1)
                .map(|v| (&key, Some(v)))
                .collect();
            let result = RegistryBackup::build_with_reservation(
                &registry,
                &writer,
                root.path(),
                std::slice::from_ref(&key),
                &registrations,
                |path| {
                    assert!(
                        count <= 512,
                        "over-limit backup must not reserve a directory"
                    );
                    Ok(path.to_owned())
                },
            );
            if count == 513 {
                assert!(result.is_err());
                assert!(writer.files.lock().unwrap().is_empty());
            } else {
                assert_eq!(result.unwrap().entries.len(), count);
                assert_eq!(writer.files.lock().unwrap().len(), count + 1);
            }
        }
    }

    #[test]
    fn r11_registration_views_and_previous_names_verify() {
        let dir = tempfile::tempdir().unwrap();
        let k32 = RegistryKey::new(RegistryHive::Hklm, RegistryView::Native32, r"Software\Demo");
        let k64 = RegistryKey::new(k32.hive, RegistryView::Native64, &k32.path);
        let v = string_value("Name", "Demo");
        let backup = RegistryBackup::build_reviewed(
            &MockRegistry::new(),
            &crate::ports::RealFileWriter,
            &dir.path().join("test"),
            &[],
            &[(&k32, Some(&v)), (&k64, Some(&v))],
        )
        .unwrap();
        let root = &backup.directory;
        assert_ne!(backup.entries[0].file, backup.entries[1].file);
        assert_eq!(verify_backup_directory(root).unwrap().files.len(), 2);
        // Earlier v2 manifests used a hash without the view.
        let path = root.join(BACKUP_MANIFEST_FILE);
        let mut manifest: BackupManifest =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let old = format!(
            "{}.reg",
            stable_path_id("registration", &[hive_tag(k32.hive), &k32.path, &v.name])
        );
        fs::rename(root.join(&manifest.entries[0].file), root.join(&old)).unwrap();
        manifest.entries[0].file = old;
        fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        assert_eq!(verify_backup_directory(root).unwrap().files.len(), 2);
    }

    #[test]
    fn exports_utf16_reg_with_defaults_and_types() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SOFTWARE\Acme\App",
        );
        let child = key.child("Sub");
        let registry = MockRegistry::new()
            .with_key(
                key.clone(),
                vec![
                    string_value("DisplayName", "Acme \"App\""),
                    dword_value("Flag", 7),
                    RegistryValue::new(
                        String::new(),
                        RegistryValueKind::String,
                        RegistryData::String("default".into()),
                    ),
                ],
            )
            .with_key(child, vec![]);
        let writer = MemoryWriter::default();
        let backup = RegistryBackup::build(
            &registry,
            &writer,
            Path::new(r"C:\Backup\1"),
            std::slice::from_ref(&key),
        )
        .unwrap();
        assert_eq!(backup.entries.len(), 1);
        let files = writer.files.lock().unwrap();
        let reg = files
            .iter()
            .find(|(path, _)| path.extension().is_some_and(|ext| ext == "reg"))
            .map(|(_, bytes)| bytes)
            .unwrap();
        assert_eq!(&reg[..2], &[0xff, 0xfe]);
        let text = String::from_utf16(
            &reg[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(text.contains(r#"[HKEY_LOCAL_MACHINE\SOFTWARE\Acme\App]"#));
        assert!(text.contains(r#""DisplayName"="Acme \"App\"""#));
        assert!(text.contains(r#""Flag"=dword:00000007"#));
        assert!(text.contains("@=\"default\""));
        assert!(text.contains(r#"[HKEY_LOCAL_MACHINE\SOFTWARE\Acme\App\Sub]"#));
    }

    #[test]
    fn read_failure_aborts_before_writes() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let registry =
            MockRegistry::new().with_failure(key.clone(), RegistryError::new(5, "access denied"));
        let writer = MemoryWriter::default();
        let error =
            RegistryBackup::build(&registry, &writer, Path::new(r"C:\Backup"), &[key]).unwrap_err();
        assert_eq!(error.code, 5);
        assert!(writer.files.lock().unwrap().is_empty());
    }

    #[test]
    fn read_failure_on_later_key_aborts_before_any_writes() {
        let first = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let second = first.child("Bad");
        let registry = MockRegistry::new()
            .with_key(first.clone(), vec![string_value("Name", "Acme")])
            .with_failure(second.clone(), RegistryError::new(5, "access denied"));
        let writer = MemoryWriter::default();
        let error = RegistryBackup::build(
            &registry,
            &writer,
            Path::new(r"C:\Backup"),
            &[first, second],
        )
        .unwrap_err();
        assert_eq!(error.code, 5);
        assert!(writer.files.lock().unwrap().is_empty());
    }

    fn reg_text(files: &std::collections::HashMap<PathBuf, Vec<u8>>) -> String {
        let bytes = files
            .iter()
            .find(|(path, _)| path.extension().is_some_and(|ext| ext == "reg"))
            .map(|(_, bytes)| bytes)
            .unwrap();
        String::from_utf16(
            &bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    #[test]
    fn hklm_native32_export_names_wow6432node_key() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Gone",
        );
        let registry = MockRegistry::new().with_key(key.clone(), vec![]);
        let writer = MemoryWriter::default();
        RegistryBackup::build(&registry, &writer, Path::new(r"C:\Backup"), &[key]).unwrap();
        let text = reg_text(&writer.files.lock().unwrap());
        assert!(text.contains(
            r"[HKEY_LOCAL_MACHINE\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Gone]"
        ));
    }

    #[test]
    fn hkcu_native32_export_stays_in_shared_software_view() {
        let key = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native32,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Gone",
        );
        let registry = MockRegistry::new().with_key(key.clone(), vec![]);
        let writer = MemoryWriter::default();
        RegistryBackup::build(&registry, &writer, Path::new(r"C:\Backup"), &[key]).unwrap();
        let text = reg_text(&writer.files.lock().unwrap());
        assert!(text.contains(
            r"[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Gone]"
        ));
        assert!(!text.contains("HKEY_CURRENT_USER\\Software\\WOW6432Node"));
    }

    #[test]
    fn expand_string_round_trips_unexpanded_bytes_across_temp_changes() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let raw_text = "%TEMP%\\Acme";
        let raw_bytes = utf16_bytes(raw_text);

        let first = RegistryValue::from_raw_with("Path", REG_EXPAND_SZ, &raw_bytes, |variable| {
            (variable == "TEMP").then(|| std::ffi::OsString::from(r"C:\TempOne"))
        });
        assert_eq!(first.raw_type, REG_EXPAND_SZ);
        assert_eq!(first.raw_bytes, raw_bytes);
        assert_eq!(first.as_str(), Some(r"C:\TempOne\Acme"));
        let first_reg = single_backup(&key, first);
        assert!(!first_reg.contains(r"C:\TempOne"));

        let second = RegistryValue::from_raw_with("Path", REG_EXPAND_SZ, &raw_bytes, |variable| {
            (variable == "TEMP").then(|| std::ffi::OsString::from(r"D:\TempTwo"))
        });
        assert_eq!(second.as_str(), Some(r"D:\TempTwo\Acme"));
        let second_reg = single_backup(&key, second);

        assert_eq!(first_reg, second_reg);
        let decoded = decode_hex_payload(&first_reg, "Path", "hex(2):");
        assert_eq!(decoded, raw_bytes);
        assert_eq!(decode_utf16(&decoded), raw_text);
    }

    #[test]
    fn reg_none_and_unrecognized_types_keep_type_code() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let text = single_backup(&key, RegistryValue::from_raw("None", REG_NONE, &[1, 2, 3]));
        assert!(text.contains("\"None\"=hex(0):01,02,03\r\n"), "{text}");
    }

    #[test]
    fn unrecognized_type_codes_use_lowercase_hex_type() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        for (type_code, name) in [
            (5u32, "DwordBigEndian"),
            (6, "Link"),
            (8, "ResourceList"),
            (9, "FullResourceDescriptor"),
            (10, "Reqs"),
            (0x1234_abcd, "High"),
        ] {
            let text = single_backup(
                &key,
                RegistryValue::from_raw(name, type_code, &[0xde, 0xad]),
            );
            let expected = format!("\"{name}\"=hex({type_code:x}):de,ad\r\n");
            assert!(text.contains(&expected), "{text}");
        }
    }

    #[test]
    fn noncanonical_reg_sz_falls_back_to_exact_raw_bytes() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let text = single_backup(
            &key,
            RegistryValue::from_raw("Raw", REG_SZ, &[0x41, 0x00, 0x42]),
        );
        assert!(text.contains("\"Raw\"=hex(1):41,00,42\r\n"), "{text}");
    }

    #[test]
    fn empty_unrecognized_payload_emits_empty_hex_value() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let text = single_backup(&key, RegistryValue::from_raw("Empty", REG_NONE, &[]));
        assert!(text.contains("\"Empty\"=hex(0):\r\n"), "{text}");
    }

    #[test]
    fn malformed_dword_falls_back_to_exact_raw_bytes() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let text = single_backup(
            &key,
            RegistryValue::from_raw("Wide", REG_DWORD, &[1, 2, 3, 4, 5]),
        );
        assert!(
            text.contains("\"Wide\"=hex(4):01,02,03,04,05\r\n"),
            "{text}"
        );
    }

    #[test]
    fn expand_string_keeps_odd_and_unterminated_bytes_verbatim() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        for (name, bytes) in [
            ("Odd", vec![0x25, 0x00, 0x05]),
            ("Unterminated", vec![0x41, 0x00]),
        ] {
            let text = single_backup(&key, RegistryValue::from_raw(name, REG_EXPAND_SZ, &bytes));
            let expected: String = bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join(",");
            assert!(
                text.contains(&format!("\"{name}\"=hex(2):{expected}\r\n")),
                "{text}"
            );
        }
    }

    #[test]
    fn long_hex_values_wrap_and_decode_back_to_raw_bytes() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let raw = utf16_bytes("%TEMP%\\Acme\\a-long-path-that-wraps-past-twenty-five-bytes");
        let text = single_backup(&key, RegistryValue::from_raw("Path", REG_EXPAND_SZ, &raw));
        assert!(text.contains(",\\\r\n  "), "{text}");
        let decoded = decode_hex_payload(&text, "Path", "hex(2):");
        assert_eq!(decoded, raw);
        assert_eq!(
            decode_utf16(&decoded),
            "%TEMP%\\Acme\\a-long-path-that-wraps-past-twenty-five-bytes"
        );
    }

    #[test]
    fn qword_is_exported_as_eight_bytes() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let registry = MockRegistry::new().with_key(
            key.clone(),
            vec![RegistryValue::new(
                "Big",
                RegistryValueKind::Qword,
                RegistryData::Qword(7),
            )],
        );
        let writer = MemoryWriter::default();
        RegistryBackup::build(&registry, &writer, Path::new(r"C:\Backup"), &[key]).unwrap();
        let files = writer.files.lock().unwrap();
        let reg = files
            .iter()
            .find(|(path, _)| path.extension().is_some_and(|ext| ext == "reg"))
            .map(|(_, bytes)| bytes)
            .unwrap();
        let text = String::from_utf16(
            &reg[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(text.contains("\"Big\"=hex(b):07,00,00,00,00,00,00,00"));
    }

    fn single_backup(key: &RegistryKey, value: RegistryValue) -> String {
        let registry = MockRegistry::new().with_key(key.clone(), vec![value]);
        let writer = MemoryWriter::default();
        let backup = RegistryBackup::build(
            &registry,
            &writer,
            Path::new(r"C:\Backup"),
            std::slice::from_ref(key),
        )
        .unwrap();
        assert!(!backup.entries[0].note.contains("already expanded"));
        let files = writer.files.lock().unwrap();
        reg_text(&files)
    }

    fn utf16_bytes(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for unit in text.encode_utf16().chain(std::iter::once(0)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    fn decode_hex_payload(text: &str, name: &str, prefix: &str) -> Vec<u8> {
        let marker = format!("\"{name}\"={prefix}");
        let rest = text.split(&marker).nth(1).expect("value marker");
        let mut payload = String::new();
        for line in rest.split("\r\n") {
            if line.starts_with('"') || line.starts_with('[') || line.starts_with('@') {
                break;
            }
            let line = line.strip_suffix('\\').unwrap_or(line);
            let line = if payload.is_empty() {
                line
            } else {
                line.strip_prefix("  ").unwrap_or(line)
            };
            payload.push_str(line);
        }
        payload
            .split(',')
            .filter(|part| !part.is_empty())
            .map(|byte| u8::from_str_radix(byte, 16).expect("hex byte"))
            .collect()
    }

    fn decode_utf16(bytes: &[u8]) -> String {
        let mut units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
            .collect();
        while units.last() == Some(&0) {
            units.pop();
        }
        String::from_utf16(&units).unwrap()
    }

    fn build_real_backup(dir: &std::path::Path) -> (PathBuf, String) {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"Software\Acme");
        let registry =
            MockRegistry::new().with_key(key.clone(), vec![string_value("Name", "Acme")]);
        let backup_root = dir.join("run-backup");
        let backup_root = RegistryBackup::build(
            &registry,
            &crate::ports::RealFileWriter,
            &backup_root,
            std::slice::from_ref(&key),
        )
        .unwrap()
        .directory;
        let reg_name = std::fs::read_dir(&backup_root)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|name| name.ends_with(".reg"))
            .expect("reg file written");
        (backup_root, reg_name)
    }

    #[test]
    fn v2_manifest_binds_file_size_and_lowercase_sha256_and_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let (root, reg_name) = build_real_backup(dir.path());
        let manifest: BackupManifest =
            serde_json::from_slice(&std::fs::read(root.join(BACKUP_MANIFEST_FILE)).unwrap())
                .unwrap();
        assert_eq!(manifest.version, BACKUP_MANIFEST_VERSION);
        let entry = &manifest.entries[0];
        assert_eq!(entry.file, reg_name);
        let bytes = std::fs::read(root.join(&reg_name)).unwrap();
        assert_eq!(entry.bytes, bytes.len() as u64);
        assert_eq!(entry.sha256, sha256_bytes(&bytes));
        assert!(is_lowercase_sha256_hex(&entry.sha256));

        let verified = verify_backup_directory(&root).unwrap();
        assert_eq!(verified.files.len(), 1);
        assert_eq!(verified.files[0].sha256, entry.sha256);
        assert_eq!(inspect_backup_directory(&root), BackupHealth::Verified);
    }

    #[test]
    fn tampered_reg_file_is_refused_before_import() {
        let dir = tempfile::tempdir().unwrap();
        let (root, reg_name) = build_real_backup(dir.path());
        let path = root.join(&reg_name);
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        std::fs::write(&path, bytes).unwrap();
        let error = verify_backup_directory(&root).unwrap_err();
        assert!(error.contains("SHA-256 mismatch"), "{error}");
    }

    #[test]
    fn missing_and_extra_manifest_entries_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (root, reg_name) = build_real_backup(dir.path());
        let reg_path = root.join(&reg_name);
        let saved = std::fs::read(&reg_path).unwrap();
        std::fs::remove_file(&reg_path).unwrap();
        assert!(verify_backup_directory(&root)
            .unwrap_err()
            .contains("missing"));
        std::fs::write(&reg_path, &saved).unwrap();

        std::fs::write(root.join("extra.reg"), b"extra").unwrap();
        assert!(verify_backup_directory(&root)
            .unwrap_err()
            .contains("extra"));

        // Removing a manifest entry leaves an extra file; editing in a
        // nonexistent entry leaves a missing file.
        let manifest_path = root.join(BACKUP_MANIFEST_FILE);
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        manifest["entries"].as_array_mut().unwrap().clear();
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(verify_backup_directory(&root).is_err());
    }

    #[test]
    fn manifest_rejects_traversal_absolute_separator_duplicate_and_unknown_fields() {
        for bad in [
            "../evil.reg",
            r"..\evil.reg",
            r"C:\evil.reg",
            "sub/a.reg",
            r"sub\a.reg",
            "manifest.json",
            "",
            ".reg",
        ] {
            assert!(
                validate_manifest_file_name(bad).is_err(),
                "accepted {bad:?}"
            );
        }
        assert!(validate_manifest_file_name("run-abc.reg").is_ok());

        let dir = tempfile::tempdir().unwrap();
        let (root, _reg_name) = build_real_backup(dir.path());
        let manifest_path = root.join(BACKUP_MANIFEST_FILE);
        let original: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();

        let mut traversal = original.clone();
        traversal["entries"][0]["file"] = serde_json::json!(r"..\evil.reg");
        std::fs::write(&manifest_path, serde_json::to_vec(&traversal).unwrap()).unwrap();
        assert!(verify_backup_directory(&root)
            .unwrap_err()
            .contains("canonical base name"));

        let mut absolute = original.clone();
        absolute["entries"][0]["file"] = serde_json::json!(r"C:\evil.reg");
        std::fs::write(&manifest_path, serde_json::to_vec(&absolute).unwrap()).unwrap();
        assert!(verify_backup_directory(&root).is_err());

        let mut unknown = original.clone();
        unknown["unexpected"] = serde_json::json!(true);
        std::fs::write(&manifest_path, serde_json::to_vec(&unknown).unwrap()).unwrap();
        assert!(verify_backup_directory(&root)
            .unwrap_err()
            .contains("malformed backup manifest"));

        let mut duplicate_entry = original.clone();
        let first = duplicate_entry["entries"][0].clone();
        duplicate_entry["entries"]
            .as_array_mut()
            .unwrap()
            .push(first);
        std::fs::write(
            &manifest_path,
            serde_json::to_vec(&duplicate_entry).unwrap(),
        )
        .unwrap();
        assert!(verify_backup_directory(&root)
            .unwrap_err()
            .contains("duplicate manifest entry"));
    }

    #[test]
    fn legacy_unhashed_backups_are_flagged_unverified_not_verified() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("old.reg"), b"x").unwrap();
        assert_eq!(
            inspect_backup_directory(dir.path()),
            BackupHealth::LegacyUnverified
        );
        let (root, files) = legacy_backup_files(dir.path()).unwrap();
        assert_eq!(
            root,
            normalize_canonical(fs::canonicalize(dir.path()).unwrap())
        );
        assert_eq!(files.len(), 1);

        // Malformed v2 is invalid, never silently legacy-verified.
        std::fs::write(dir.path().join(BACKUP_MANIFEST_FILE), b"{not json").unwrap();
        assert!(matches!(
            inspect_backup_directory(dir.path()),
            BackupHealth::Invalid(_)
        ));
        // Old versioned manifest without hashes is still legacy-unverified.
        std::fs::write(
            dir.path().join(BACKUP_MANIFEST_FILE),
            br#"{"version":1,"created_unix":1,"entries":[{"file":"old.reg"}]}"#,
        )
        .unwrap();
        assert_eq!(
            inspect_backup_directory(dir.path()),
            BackupHealth::LegacyUnverified
        );
    }

    #[cfg(windows)]
    #[test]
    fn symlinked_reg_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (root, reg_name) = build_real_backup(dir.path());
        let outside = dir.path().join("outside.reg");
        std::fs::write(&outside, b"outside").unwrap();
        let link = root.join("link.reg");
        if std::os::windows::fs::symlink_file(&outside, &link).is_err() {
            // Creating symlinks needs Developer Mode or elevation on some hosts.
            return;
        }
        let manifest_path = root.join(BACKUP_MANIFEST_FILE);
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        let bytes = std::fs::read(&outside).unwrap();
        let mut link_entry = manifest["entries"][0].clone();
        link_entry["file"] = serde_json::json!("link.reg");
        link_entry["bytes"] = serde_json::json!(bytes.len());
        link_entry["sha256"] = serde_json::json!(sha256_bytes(&bytes));
        manifest["entries"].as_array_mut().unwrap().push(link_entry);
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(
            verify_backup_directory(&root)
                .unwrap_err()
                .contains("reparse"),
            "symlinked .reg must be refused (existing {reg_name})"
        );
    }

    #[test]
    fn real_writer_replaces_atomically_without_leaving_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("manifest.json");
        let writer = crate::ports::RealFileWriter;
        crate::ports::FileWriter::write(&writer, &target, b"first").unwrap();
        crate::ports::FileWriter::write(&writer, &target, b"second").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );
    }

    #[test]
    fn astra_reused_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("run-123");
        let jobs = ["First", "Second", "First"].map(|name| {
            let root = root.clone();
            std::thread::spawn(move || {
                let key = RegistryKey::new(
                    RegistryHive::Hkcu,
                    RegistryView::Native64,
                    format!(r"Software\{name}"),
                );
                let registry =
                    MockRegistry::new().with_key(key.clone(), vec![string_value("Name", name)]);
                RegistryBackup::build(&registry, &crate::ports::RealFileWriter, &root, &[key])
                    .unwrap()
            })
        });
        let backups = jobs.map(|job| job.join().unwrap());
        let mut directories = std::collections::HashSet::new();
        let mut bytes = Vec::new();
        for backup in backups {
            assert!(directories.insert(backup.directory.clone()));
            let restored = verify_backup_directory(&backup.directory).unwrap();
            assert_eq!(restored.entries, backup.entries);
            bytes.push(fs::read(&restored.files[0].path).unwrap());
        }
        assert_eq!(bytes[0], bytes[2]);
        assert_ne!(bytes[0], bytes[1]);
    }

    #[test]
    fn astra_legacy_limit() {
        let dir = tempfile::tempdir().unwrap();
        for n in 1..=513 {
            fs::write(dir.path().join(format!("{n}.reg")), b"x").unwrap();
            if n == 511 || n == 512 {
                assert_eq!(legacy_backup_files(dir.path()).unwrap().1.len(), n);
            }
        }
        assert!(legacy_backup_files(dir.path()).unwrap_err().contains("513"));
    }

    #[test]
    fn deep_registry_tree_stops_before_writing() {
        let root = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, r"SOFTWARE\Demo");
        let mut key = root.clone();
        let mut registry = MockRegistry::new().with_key(key.clone(), vec![]);
        for _ in 0..70 {
            key = key.child("deep");
            registry = registry.with_key(key.clone(), vec![]);
        }
        let writer = MemoryWriter::default();
        let temp = tempfile::tempdir().unwrap();
        assert!(
            RegistryBackup::build(&registry, &writer, temp.path(), &[root])
                .unwrap_err()
                .to_string()
                .contains("depth")
        );
        assert!(writer.files.lock().unwrap().is_empty());
    }
}
