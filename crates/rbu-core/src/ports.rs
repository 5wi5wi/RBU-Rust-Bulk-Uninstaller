use std::io;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::ProviderError;
use crate::model::{AppEntry, Architecture, CertificateStatus, SignatureInfo};
use crate::util::expand_env_vars_with;

/// Win32 registry value type codes (`REG_*`).
pub const REG_NONE: u32 = 0;
pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_MULTI_SZ: u32 = 7;
pub const REG_QWORD: u32 = 11;

/// Registry hive containing an application entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryHive {
    Hklm,
    Hkcu,
}

/// Registry view requested explicitly so 32- and 64-bit entries are both seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryView {
    Native64,
    Native32,
}

/// A registry key addressed by hive, view and path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RegistryKey {
    pub hive: RegistryHive,
    pub view: RegistryView,
    pub path: String,
}

impl RegistryKey {
    pub fn new(hive: RegistryHive, view: RegistryView, path: impl Into<String>) -> Self {
        Self {
            hive,
            view,
            path: path.into(),
        }
    }

    pub fn child(&self, name: &str) -> Self {
        Self {
            path: format!("{}\\{}", self.path, name),
            ..self.clone()
        }
    }

    /// Physical registration identity. `HKCU\Software` is shared by both WOW64
    /// views, while `HKLM\Software` is redirected, so only HKLM keeps its view.
    pub fn registration_identity(&self) -> (RegistryHive, Option<RegistryView>, String) {
        let view = (self.hive == RegistryHive::Hklm).then_some(self.view);
        let path = self
            .path
            .replace('/', "\\")
            .trim()
            .trim_matches('\\')
            .to_ascii_lowercase();
        (self.hive, view, path)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegistryValueKind {
    String,
    ExpandString,
    Dword,
    Qword,
    MultiString,
    Binary,
    Other,
}

impl RegistryValueKind {
    fn canonical_type(self) -> u32 {
        match self {
            RegistryValueKind::String => REG_SZ,
            RegistryValueKind::ExpandString => REG_EXPAND_SZ,
            RegistryValueKind::Dword => REG_DWORD,
            RegistryValueKind::Qword => REG_QWORD,
            RegistryValueKind::MultiString => REG_MULTI_SZ,
            RegistryValueKind::Binary => REG_BINARY,
            RegistryValueKind::Other => REG_NONE,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryData {
    String(String),
    Dword(u32),
    Qword(u64),
    MultiString(Vec<String>),
    Binary(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryValue {
    pub name: String,
    pub kind: RegistryValueKind,
    pub data: RegistryData,
    /// Exact Win32 `REG_*` type code stored by the registry.
    pub raw_type: u32,
    /// Raw value bytes as stored by the registry, unexpanded and untrimmed.
    pub raw_bytes: Vec<u8>,
}

impl RegistryValue {
    /// Build a value from its decoded view, deriving canonical raw bytes.
    pub fn new(name: impl Into<String>, kind: RegistryValueKind, data: RegistryData) -> Self {
        let raw_type = kind.canonical_type();
        let raw_bytes = encode_raw_value(&data);
        Self {
            name: name.into(),
            kind,
            data,
            raw_type,
            raw_bytes,
        }
    }

    /// Decode registry bytes while retaining the original type and raw bytes.
    ///
    /// `REG_EXPAND_SZ` is expanded only in the convenience [`Self::data`] view;
    /// [`Self::raw_bytes`] keeps the unexpanded UTF-16LE bytes for backups.
    pub fn from_raw(name: impl Into<String>, raw_type: u32, raw_bytes: &[u8]) -> Self {
        Self::from_raw_with(name, raw_type, raw_bytes, |variable| {
            std::env::var_os(variable)
        })
    }

    pub(crate) fn from_raw_with(
        name: impl Into<String>,
        raw_type: u32,
        raw_bytes: &[u8],
        lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
    ) -> Self {
        let (kind, data) = decode_value(raw_type, raw_bytes, &lookup);
        Self {
            name: name.into(),
            kind,
            data,
            raw_type,
            raw_bytes: raw_bytes.to_vec(),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.data {
            RegistryData::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self.data {
            RegistryData::Dword(value) => Some(u64::from(value)),
            RegistryData::Qword(value) => Some(value),
            _ => None,
        }
    }
}

fn encode_raw_value(data: &RegistryData) -> Vec<u8> {
    match data {
        RegistryData::String(text) => utf16_bytes(text, true),
        RegistryData::Dword(value) => value.to_le_bytes().to_vec(),
        RegistryData::Qword(value) => value.to_le_bytes().to_vec(),
        RegistryData::MultiString(values) => {
            let mut bytes = Vec::new();
            for value in values {
                bytes.extend_from_slice(&utf16_bytes(value, true));
            }
            bytes.extend_from_slice(&[0, 0]);
            bytes
        }
        RegistryData::Binary(bytes) => bytes.clone(),
    }
}

fn decode_value(
    type_code: u32,
    bytes: &[u8],
    lookup: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> (RegistryValueKind, RegistryData) {
    match type_code {
        REG_SZ => (
            RegistryValueKind::String,
            RegistryData::String(utf16_string(bytes)),
        ),
        REG_EXPAND_SZ => (
            RegistryValueKind::ExpandString,
            RegistryData::String(expand_env_vars_with(&utf16_string(bytes), lookup)),
        ),
        REG_DWORD if bytes.len() >= 4 => (
            RegistryValueKind::Dword,
            RegistryData::Dword(u32::from_le_bytes(
                bytes[..4].try_into().expect("length checked"),
            )),
        ),
        REG_QWORD if bytes.len() >= 8 => (
            RegistryValueKind::Qword,
            RegistryData::Qword(u64::from_le_bytes(
                bytes[..8].try_into().expect("length checked"),
            )),
        ),
        REG_MULTI_SZ => (
            RegistryValueKind::MultiString,
            RegistryData::MultiString(multi_string(bytes)),
        ),
        _ => (
            if type_code == REG_BINARY {
                RegistryValueKind::Binary
            } else {
                RegistryValueKind::Other
            },
            RegistryData::Binary(bytes.to_vec()),
        ),
    }
}

fn utf16_bytes(text: &str, null_terminated: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    for unit in text.encode_utf16().chain(null_terminated.then_some(0)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn utf16_string(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

fn multi_string(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();

    units
        .split(|unit| *unit == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// Read-only registry access. Decoded [`RegistryValue::data`] exposes
/// `REG_EXPAND_SZ` expanded and strings without trailing NUL characters, while
/// [`RegistryValue::raw_type`] and [`RegistryValue::raw_bytes`] keep the
/// original type code and unexpanded bytes.
pub trait RegistryReader: Send + Sync {
    fn last_write_date(&self, _key: &RegistryKey) -> Option<time::Date> {
        None
    }

    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError>;
    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError>;

    /// Fallible string lookup for callers that must not treat an unreadable
    /// key or value as an absent one.
    fn try_string_value(
        &self,
        key: &RegistryKey,
        name: &str,
    ) -> Result<Option<String>, RegistryError> {
        Ok(self
            .values(key)?
            .iter()
            .find(|value| value.name.eq_ignore_ascii_case(name))
            .and_then(RegistryValue::as_str)
            .map(str::to_owned))
    }

    fn string_value(&self, key: &RegistryKey, name: &str) -> Option<String> {
        self.values(key)
            .ok()?
            .iter()
            .find(|value| value.name.eq_ignore_ascii_case(name))?
            .as_str()
            .map(str::to_owned)
    }

    /// Whether a key exists. Implementations should distinguish "not found"
    /// from access denied instead of treating both as missing.
    fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
        match self.subkeys(key) {
            Ok(_) => Ok(true),
            Err(error) if error.code == 2 || error.code == 3 => Ok(false),
            Err(error) => Err(error),
        }
    }
}

/// Destructive registry access. Only the cleanup engine may call this.
pub trait RegistryWriter: Send + Sync {
    fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError>;

    fn delete_empty_key(&self, _key: &RegistryKey) -> Result<(), RegistryError> {
        Err(RegistryError::new(-1, "Empty key removal is unavailable"))
    }

    fn delete_matching_value(
        &self,
        _key: &RegistryKey,
        _value: &RegistryValue,
    ) -> Result<(), RegistryError> {
        Err(RegistryError::new(-1, "Value removal is unavailable"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("registry error {code}: {message}")]
pub struct RegistryError {
    pub code: i32,
    pub message: String,
}

impl RegistryError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn is_access_denied(&self) -> bool {
        self.code == 5
    }

    /// Win32 `ERROR_FILE_NOT_FOUND` and `ERROR_PATH_NOT_FOUND`.
    ///
    /// Optional launcher roots (GOG, EA, Ubisoft) are absent on most machines
    /// and must be treated as empty rather than as provider failures.
    pub fn is_not_found(&self) -> bool {
        matches!(self.code, 2 | 3)
    }
}

/// Minimal filesystem seam used by every provider and the orphan scanner.
pub trait FileSystem: Send + Sync {
    fn created_date(&self, _path: &Path) -> Option<time::Date> {
        None
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>>;
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
    /// Read at most `limit` bytes from the start of a file. Used for bounded
    /// PE string scans without loading multi-gigabyte installers.
    fn read_prefix(&self, path: &Path, limit: usize) -> io::Result<Vec<u8>>;
    /// Read a UTF-8 text file with a strict byte cap. Oversized files are
    /// rejected before allocating memory proportional to the whole file.
    fn read_to_string_bounded(&self, path: &Path, max_bytes: usize) -> io::Result<String> {
        if self
            .file_size(path)
            .is_some_and(|size| size > max_bytes as u64)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("file exceeds maximum size of {max_bytes} bytes"),
            ));
        }
        let bytes = self.read_prefix(path, max_bytes.saturating_add(1))?;
        if bytes.len() > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("file exceeds maximum size of {max_bytes} bytes"),
            ));
        }
        String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
    fn exists(&self, path: &Path) -> bool;
    /// A service folder is safe to release only if the image is known to be absent.
    fn may_exist(&self, path: &Path) -> bool {
        self.exists(path)
    }
    fn is_dir(&self, path: &Path) -> bool;
    fn file_size(&self, path: &Path) -> Option<u64>;
    fn modified(&self, _path: &Path) -> Option<std::time::SystemTime> {
        None
    }

    /// True for symlinks, junctions and other reparse points. Safety checks
    /// must never descend through them.
    fn is_reparse_point(&self, path: &Path) -> bool {
        let _ = path;
        false
    }

    /// Called only for absolute drive paths, before probing any component.
    fn local_tree(&self, path: &Path) -> bool {
        path.ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|p| !self.is_reparse_point(p))
    }

    /// Resolve a path without the `\\?\` prefix. Defaults to the input.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        Ok(path.to_path_buf())
    }

    /// Read directory entries with inline type, reparse-point, and size metadata.
    /// Avoids extra per-entry stat calls when the OS directory listing provides them.
    fn read_dir_meta(&self, path: &Path) -> io::Result<Vec<DirEntryMeta>> {
        let entries = self.read_dir(path)?;
        Ok(entries
            .into_iter()
            .map(|entry| {
                let is_reparse_point = self.is_reparse_point(&entry.path);
                let file_size = if entry.is_file && !is_reparse_point {
                    self.file_size(&entry.path).unwrap_or(0)
                } else {
                    0
                };
                DirEntryMeta {
                    modified: self.modified(&entry.path),
                    path: entry.path,
                    is_dir: entry.is_dir,
                    is_file: entry.is_file,
                    is_reparse_point,
                    file_size,
                }
            })
            .collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_file: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryMeta {
    pub modified: Option<std::time::SystemTime>,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_file: bool,
    pub is_reparse_point: bool,
    pub file_size: u64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RealFileSystem;

impl FileSystem for RealFileSystem {
    /// UTC fallback; Windows runtime composition uses `Win32FileSystem` for
    /// local calendar dates.
    fn created_date(&self, path: &Path) -> Option<time::Date> {
        let timestamp = std::fs::symlink_metadata(path).ok()?.created().ok()?;
        if timestamp <= std::time::UNIX_EPOCH || timestamp > std::time::SystemTime::now() {
            return None;
        }
        Some(time::OffsetDateTime::from(timestamp).date())
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            entries.push(DirEntryInfo {
                path: entry.path(),
                is_dir: file_type.is_dir(),
                is_file: file_type.is_file(),
            });
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn read_prefix(&self, path: &Path, limit: usize) -> io::Result<Vec<u8>> {
        let file = std::fs::File::open(path)?;
        let mut buffer = Vec::with_capacity(limit.min(64 * 1024));
        file.take(limit as u64).read_to_end(&mut buffer)?;
        Ok(buffer)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn may_exist(&self, path: &Path) -> bool {
        may_exist_from_result(path.try_exists())
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn modified(&self, path: &Path) -> Option<std::time::SystemTime> {
        std::fs::symlink_metadata(path).ok()?.modified().ok()
    }

    fn file_size(&self, path: &Path) -> Option<u64> {
        std::fs::metadata(path).ok().map(|metadata| metadata.len())
    }

    fn is_reparse_point(&self, path: &Path) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            std::fs::symlink_metadata(path)
                .map(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
                .unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            std::fs::symlink_metadata(path)
                .map(|metadata| metadata.file_type().is_symlink())
                .unwrap_or(false)
        }
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let canonical = std::fs::canonicalize(path)?;
        Ok(strip_verbatim_prefix(canonical))
    }

    fn read_dir_meta(&self, path: &Path) -> io::Result<Vec<DirEntryMeta>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            #[cfg(windows)]
            let (is_reparse_point, file_size) = {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                (
                    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0,
                    meta.file_size(),
                )
            };
            #[cfg(not(windows))]
            let (is_reparse_point, file_size) = (meta.file_type().is_symlink(), meta.len());

            entries.push(DirEntryMeta {
                modified: meta.modified().ok(),
                path: entry.path(),
                is_dir: meta.is_dir(),
                is_file: meta.is_file(),
                is_reparse_point,
                file_size,
            });
        }
        Ok(entries)
    }
}

fn may_exist_from_result(result: io::Result<bool>) -> bool {
    result.unwrap_or(true)
}

fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

/// How file cleanup is performed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    #[default]
    RecycleBin,
    Permanent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveOutcome {
    Recycled,
    PermanentlyDeleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("remove error {code}: {message}")]
pub struct RemoveError {
    pub code: i32,
    pub message: String,
}

impl RemoveError {
    // Application status, distinct from Win32 lock and missing-file codes.
    pub(crate) const RECYCLE_REFUSED: i32 = -2;

    /// A failed or unconfirmed recycle must never become a destructive retry.
    pub fn recycle_refused(reason: impl std::fmt::Display) -> Self {
        Self::new(
            Self::RECYCLE_REFUSED,
            format!("Recycle Bin transfer failed: {reason}"),
        )
    }

    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// A live process holds the path, so no delete can succeed until it exits.
    ///
    /// Windows can report `ERROR_ACCESS_DENIED` for an in-use item that
    /// denies delete sharing, and the Win32 file APIs report the two lock
    /// codes directly. COM and shell callers may instead surface the
    /// `FACILITY_WIN32` HRESULT forms of those codes, or the shell copy
    /// engine's sharing-violation code, so all of those forms count here.
    pub fn is_sharing_violation(&self) -> bool {
        // Compare as `u32` so the negative `i32` bit patterns of FAILED
        // HRESULTs match their unsigned constants.
        [
            ERROR_ACCESS_DENIED_CODE as u32,
            ERROR_SHARING_VIOLATION_CODE,
            ERROR_LOCK_VIOLATION_CODE,
            ERROR_DIR_NOT_EMPTY_CODE,
            HRESULT_ERROR_ACCESS_DENIED,
            HRESULT_ERROR_SHARING_VIOLATION,
            HRESULT_ERROR_LOCK_VIOLATION,
            HRESULT_ERROR_DIR_NOT_EMPTY,
            COPYENGINE_E_SHARING_VIOLATION,
        ]
        .contains(&(self.code as u32))
    }

    /// The exact target vanished before the delete started. Callers must still
    /// re-check absence because an unrelated missing ancestor is not proof.
    pub fn is_not_found(&self) -> bool {
        matches!(
            self.code as u32,
            ERROR_FILE_NOT_FOUND_CODE
                | ERROR_PATH_NOT_FOUND_CODE
                | HRESULT_ERROR_FILE_NOT_FOUND
                | HRESULT_ERROR_PATH_NOT_FOUND
        )
    }
}

const ERROR_ACCESS_DENIED_CODE: i32 = 5;
const ERROR_SHARING_VIOLATION_CODE: u32 = 32;
const ERROR_LOCK_VIOLATION_CODE: u32 = 33;
const ERROR_DIR_NOT_EMPTY_CODE: u32 = 145;
const HRESULT_ERROR_ACCESS_DENIED: u32 = 0x8007_0005;
const HRESULT_ERROR_SHARING_VIOLATION: u32 = 0x8007_0020;
const HRESULT_ERROR_LOCK_VIOLATION: u32 = 0x8007_0021;
const HRESULT_ERROR_DIR_NOT_EMPTY: u32 = 0x8007_0091;
const COPYENGINE_E_SHARING_VIOLATION: u32 = 0x8027_0009;
const ERROR_FILE_NOT_FOUND_CODE: u32 = 2;
const ERROR_PATH_NOT_FOUND_CODE: u32 = 3;
const HRESULT_ERROR_FILE_NOT_FOUND: u32 = 0x8007_0002;
const HRESULT_ERROR_PATH_NOT_FOUND: u32 = 0x8007_0003;

/// Deletes a file tree or returns it to the Recycle Bin.
pub trait FileRemover: Send + Sync {
    /// The OS operation must fail if even one child appears. Never fall back
    /// to a recursive remover or a shell operation that can move that child.
    fn remove_empty_dir(&self, _path: &Path) -> Result<RemoveOutcome, RemoveError> {
        Err(RemoveError::new(
            50,
            "empty-only directory removal is unsupported",
        ))
    }

    fn remove(&self, path: &Path, mode: DeleteMode) -> Result<RemoveOutcome, RemoveError>;
}

/// Registers one path for deletion at the next reboot.
///
/// This is the last resort for a file a running process keeps open. Windows
/// implements it with `MOVEFILE_DELAY_UNTIL_REBOOT`, which requires an
/// administrator token, so [`RebootDeleteErrorKind::RequiresElevation`] is an
/// expected outcome rather than a fault.
pub trait RebootDeleter: Send + Sync {
    fn schedule(&self, path: &Path) -> Result<(), RebootDeleteError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RebootDeleteErrorKind {
    /// The process lacks the administrator token the API requires.
    RequiresElevation,
    /// A symlink or junction: deleting the link at boot would delete its target.
    ReparsePoint,
    /// A relative or otherwise ineligible path.
    InvalidPath,
    /// The tree is deeper or larger than a boot-time rename list may hold.
    TooLarge,
    /// The path no longer exists when it is handed to the scheduler.
    NotFound,
    /// Any other Win32 failure.
    Io,
}

impl RebootDeleteErrorKind {
    /// Backwards-compatible spelling kept for existing callers.
    #[allow(non_upper_case_globals)]
    pub const ElevationRequired: Self = Self::RequiresElevation;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("reboot delete error ({code}): {message}")]
pub struct RebootDeleteError {
    pub kind: RebootDeleteErrorKind,
    pub code: i32,
    pub message: String,
}

impl RebootDeleteError {
    pub fn new(kind: RebootDeleteErrorKind, code: i32, message: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            message: message.into(),
        }
    }

    pub fn elevation_required() -> Self {
        Self::new(
            RebootDeleteErrorKind::RequiresElevation,
            ERROR_ACCESS_DENIED_CODE,
            "Locked by another process — restart RBU as Administrator to schedule removal on next reboot",
        )
    }

    pub fn requires_elevation() -> Self {
        Self::elevation_required()
    }

    pub fn not_found() -> Self {
        Self::new(RebootDeleteErrorKind::NotFound, 2, "path no longer exists")
    }

    pub fn is_elevation_required(&self) -> bool {
        self.kind == RebootDeleteErrorKind::RequiresElevation
    }
}

/// Resolves the target of a Windows shortcut.
pub trait ShortcutResolver: Send + Sync {
    fn resolve(&self, shortcut: &Path) -> Result<PathBuf, ShortcutError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("shortcut error {code}: {message}")]
pub struct ShortcutError {
    pub code: i32,
    pub message: String,
}

impl ShortcutError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Small writable seam for backup and manifest files.
pub trait FileWriter: Send + Sync {
    /// Production backup stores may restrict which hive can be restored.
    fn supports_backup_hive(&self, _hive: RegistryHive) -> bool {
        true
    }

    /// Production storage must reserve a fresh operation directory and
    /// validate its durable contents before any destructive registry work.
    fn reserve_backup(&self, root: &Path) -> io::Result<PathBuf> {
        self.create_dir_all(root)?;
        Ok(root.to_owned())
    }
    fn verify_backup(&self, _root: &Path, _manifest: &[u8]) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "backup verification unavailable",
        ))
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()>;
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RealFileWriter;

impl FileWriter for RealFileWriter {
    fn reserve_backup(&self, root: &Path) -> io::Result<PathBuf> {
        let parent = root
            .parent()
            .filter(|_| root.is_absolute())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "absolute backup path required")
            })?;
        let prefix = root
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid backup name"))?;
        crate::staging::create_staged_dir(parent, prefix)
    }

    fn verify_backup(&self, root: &Path, manifest: &[u8]) -> io::Result<()> {
        let expected: crate::junk::BackupManifest = serde_json::from_slice(manifest)?;
        let checked = crate::junk::verify_backup_directory(root).map_err(io::Error::other)?;
        if checked.created_unix != expected.created_unix || checked.entries != expected.entries {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "backup manifest changed",
            ));
        }
        Ok(())
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    /// Write through a same-directory exclusive temp file, fsync it, then
    /// atomically replace the target. A failed write cleans only the temp file
    /// and never deletes an existing target.
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        use std::fs::OpenOptions;
        use std::io::Write as _;
        use std::sync::atomic::{AtomicU64, Ordering};

        static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| {
                !name.is_empty()
                    && !name.contains(['/', '\\', '"'])
                    && !name.chars().any(char::is_control)
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid file name"))?;
        if path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing path with '..'",
            ));
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        reject_reparse_path(parent)?;
        if let Ok(metadata) = std::fs::symlink_metadata(path) {
            if is_reparse_metadata(&metadata) || metadata.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "refusing to replace a directory or reparse point",
                ));
            }
        }
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(
            ".{file_name}.tmp-{}-{sequence}",
            std::process::id()
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let mut file = options.open(&temp)?;
        let result = (|| {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result
    }
}

fn is_reparse_metadata(metadata: &std::fs::Metadata) -> bool {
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

/// Reject a path when it or any existing ancestor is a symlink/junction.
fn reject_reparse_path(path: &Path) -> io::Result<()> {
    let mut current = Some(path);
    while let Some(candidate) = current {
        if candidate.as_os_str().is_empty() {
            break;
        }
        match std::fs::symlink_metadata(candidate) {
            Ok(metadata) if is_reparse_metadata(&metadata) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("refusing reparse point {}", candidate.display()),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        current = candidate.parent();
    }
    Ok(())
}

/// Verifies the Authenticode signature of an executable.
pub trait SignatureVerifier: Send + Sync {
    fn verify(&self, path: &Path) -> CertificateStatus;

    /// Detailed result including signer identity and catalog provenance.
    /// Implementors that only override [`Self::verify`] keep compiling with
    /// no signer details.
    fn verify_detailed(&self, path: &Path) -> SignatureInfo {
        SignatureInfo {
            status: self.verify(path),
            ..SignatureInfo::default()
        }
    }
}

/// Windows Installer product states (`INSTALLSTATE_*`). Only
/// [`MSI_INSTALLSTATE_DEFAULT`] means the product is actually installed;
/// advertised products have no cached package to uninstall.
pub const MSI_INSTALLSTATE_BROKEN: i32 = 0;
pub const MSI_INSTALLSTATE_ADVERTISED: i32 = 1;
pub const MSI_INSTALLSTATE_ABSENT: i32 = 2;
pub const MSI_INSTALLSTATE_DEFAULT: i32 = 5;
pub const MSI_INSTALLSTATE_UNKNOWN: i32 = -1;

/// One product reported by the Windows Installer API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsiProduct {
    pub product_code: String,
    pub name: Option<String>,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<PathBuf>,
    pub install_date: Option<time::Date>,
    pub display_icon: Option<String>,
    /// Product installation state from `INSTALLPROPERTY_PRODUCTSTATE`.
    pub state: Option<i32>,
    /// Cached package path (`INSTALLPROPERTY_LOCALPACKAGE`), when reported.
    pub local_package: Option<PathBuf>,
    pub is_system_component: bool,
}

impl MsiProduct {
    /// Whether Windows Installer reports the product as installed.
    pub fn is_installed(&self) -> bool {
        self.state == Some(MSI_INSTALLSTATE_DEFAULT)
    }
}

pub trait MsiProductSource: Send + Sync {
    fn products(&self) -> Result<Vec<MsiProduct>, ProviderError>;
    fn products_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> Result<Vec<MsiProduct>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        self.products()
    }
}

/// Normalized data returned by the WinRT package manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppxPackageInfo {
    pub full_name: String,
    pub family_name: String,
    pub name: String,
    pub display_name: Option<String>,
    pub publisher: Option<String>,
    pub version: String,
    pub architecture: Architecture,
    pub install_location: Option<PathBuf>,
    pub install_date: Option<time::Date>,
    pub display_icon: Option<String>,
    pub is_framework: bool,
    pub is_resource_package: bool,
    pub is_bundle: bool,
    pub is_system: bool,
}

pub trait AppxPackageSource: Send + Sync {
    fn packages(&self) -> Result<Vec<AppxPackageInfo>, ProviderError>;

    fn packages_filtered(
        &self,
        _include_frameworks: bool,
    ) -> Result<Vec<AppxPackageInfo>, ProviderError> {
        self.packages()
    }
    fn packages_filtered_cancellable(
        &self,
        include_frameworks: bool,
        cancel: &crate::runner::CancellationToken,
    ) -> Result<Vec<AppxPackageInfo>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        self.packages_filtered(include_frameworks)
    }
}

/// One Windows Optional Feature reported by `Win32_OptionalFeature` or a
/// fixture. `enabled` mirrors `InstallState == 1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalFeatureInfo {
    pub name: String,
    pub caption: Option<String>,
    pub enabled: bool,
}

/// Read-only source of Windows Optional Features.
pub trait OptionalFeatureSource: Send + Sync {
    fn features(&self) -> Result<Vec<OptionalFeatureInfo>, ProviderError>;
    fn features_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> Result<Vec<OptionalFeatureInfo>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        self.features()
    }
}

/// One installed Windows update candidate. `removable` is the platform's
/// uninstallability verdict; permanent Servicing Stack Updates and base OS
/// packages must arrive with `removable == false` or be filtered before this
/// layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsUpdateInfo {
    pub kb: String,
    pub title: Option<String>,
    pub classification: Option<String>,
    pub install_date: Option<time::Date>,
    pub removable: bool,
}

/// Read-only source of installed Windows updates.
pub trait WindowsUpdateSource: Send + Sync {
    fn updates(&self) -> Result<Vec<WindowsUpdateInfo>, ProviderError>;
    fn updates_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> Result<Vec<WindowsUpdateInfo>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        self.updates()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ElevationError {
    #[error("elevation was cancelled or denied")]
    Cancelled,
    #[error("elevation failed: {0}")]
    Failed(String),
    #[error("elevated process exited with code {0}")]
    ExitCode(u32),
}

pub trait ElevationService: Send + Sync {
    fn is_elevated(&self) -> bool;
    fn relaunch_elevated(&self, program: &Path, args: &[String]) -> Result<(), ElevationError>;
    fn spawn_elevated(&self, program: &Path, args: &[String]) -> Result<(), ElevationError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("restore point failed with status {code}")]
pub struct RestorePointError {
    pub code: u32,
}

impl RestorePointError {
    pub fn new(code: u32) -> Self {
        Self { code }
    }
}

pub trait RestorePointService: Send + Sync {
    fn create(&self, description: &str) -> Result<(), RestorePointError>;
}

/// Shell-known folder needed for safety and startup discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Videos,
    Music,
    StartupUser,
    StartupCommon,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("known folder error {code}: {message}")]
pub struct KnownFolderError {
    pub code: i32,
    pub message: String,
}

impl KnownFolderError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Resolves redirected shell folders such as OneDrive Desktop and Documents.
pub trait KnownFolders: Send + Sync {
    fn path(&self, folder: KnownFolder) -> Result<PathBuf, KnownFolderError>;
}

/// A source of installed applications.
pub trait AppProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn discover(&self) -> Result<Vec<AppEntry>, ProviderError>;

    /// Enumerate applications while observing cooperative cancellation between
    /// items. Implementations without custom cancellation stop immediately if
    /// `cancel` is already aborted before discovery starts.
    fn discover_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> Result<Vec<AppEntry>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        self.discover()
    }

    /// A partial provider can keep readable rows while marking coverage incomplete.
    fn discover_report(&self) -> crate::model::DiscoveryReport {
        self.discover_report_cancellable(&crate::runner::CancellationToken::new())
    }

    /// Report-returning discovery that observes cooperative cancellation.
    fn discover_report_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> crate::model::DiscoveryReport {
        if cancel.is_aborted() {
            return crate::model::DiscoveryReport::cancelled();
        }
        match self.discover_cancellable(cancel) {
            Ok(apps) => {
                if cancel.is_aborted() {
                    return crate::model::DiscoveryReport::cancelled();
                }
                crate::model::DiscoveryReport {
                    apps,
                    failures: vec![],
                }
            }
            Err(error) => crate::model::DiscoveryReport {
                apps: vec![],
                failures: vec![crate::model::ProviderFailure {
                    provider: error.provider.into(),
                    message: error.message,
                }],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_string_and_multi_string_but_preserves_raw_bytes() {
        let bytes = utf16_bytes("Hello", true);
        let value = RegistryValue::from_raw("Greeting", REG_SZ, &bytes);
        assert_eq!(value.kind, RegistryValueKind::String);
        assert_eq!(value.as_str(), Some("Hello"));
        assert_eq!(value.raw_bytes, bytes);

        let multi = {
            let mut bytes = utf16_bytes("one", true);
            bytes.extend_from_slice(&utf16_bytes("two", true));
            bytes.extend_from_slice(&[0, 0]);
            bytes
        };
        let value = RegistryValue::from_raw("List", REG_MULTI_SZ, &multi);
        assert_eq!(
            value.data,
            RegistryData::MultiString(vec!["one".into(), "two".into()])
        );
        assert_eq!(value.raw_type, REG_MULTI_SZ);
        assert_eq!(value.raw_bytes, multi);
    }

    #[test]
    fn unrecognized_type_keeps_exact_code_and_odd_length_bytes() {
        let value = RegistryValue::from_raw("Blob", REG_NONE, &[1, 2, 3]);
        assert_eq!(value.kind, RegistryValueKind::Other);
        assert_eq!(value.data, RegistryData::Binary(vec![1, 2, 3]));
        assert_eq!(value.raw_type, REG_NONE);
        assert_eq!(value.raw_bytes, vec![1, 2, 3]);

        let odd = [0x41, 0x00, 0x42];
        let value = RegistryValue::from_raw("Odd", 10, &odd);
        assert_eq!(value.kind, RegistryValueKind::Other);
        assert_eq!(value.data, RegistryData::Binary(odd.to_vec()));
        assert_eq!(value.raw_type, 10);
        assert_eq!(value.raw_bytes, odd);
    }

    #[test]
    fn expand_string_expands_only_the_decoded_view() {
        let raw = utf16_bytes("%TEMP%\\Acme", true);
        let value = RegistryValue::from_raw_with("Path", REG_EXPAND_SZ, &raw, |variable| {
            (variable == "TEMP").then(|| std::ffi::OsString::from(r"C:\Expanded"))
        });
        assert_eq!(value.kind, RegistryValueKind::ExpandString);
        assert_eq!(value.as_str(), Some(r"C:\Expanded\Acme"));
        assert_eq!(value.raw_type, REG_EXPAND_SZ);
        assert_eq!(value.raw_bytes, raw);
        assert_eq!(decode_utf16(&value.raw_bytes), r"%TEMP%\Acme");
    }

    fn decode_utf16(bytes: &[u8]) -> String {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_string()
    }

    #[test]
    fn remove_error_classifies_bare_and_hresult_sharing_violations() {
        let sharing_codes = [
            ERROR_ACCESS_DENIED_CODE,
            ERROR_SHARING_VIOLATION_CODE as i32,
            ERROR_LOCK_VIOLATION_CODE as i32,
            ERROR_DIR_NOT_EMPTY_CODE as i32,
            HRESULT_ERROR_ACCESS_DENIED as i32,
            HRESULT_ERROR_SHARING_VIOLATION as i32,
            HRESULT_ERROR_LOCK_VIOLATION as i32,
            HRESULT_ERROR_DIR_NOT_EMPTY as i32,
            COPYENGINE_E_SHARING_VIOLATION as i32,
        ];
        for code in sharing_codes {
            assert!(
                RemoveError::new(code, "locked").is_sharing_violation(),
                "code {code:#010x} must be a sharing violation"
            );
        }

        let non_sharing_codes = [0, 2, -1, 0x8007_0002_u32 as i32, 0x8027_0001_u32 as i32];
        for code in non_sharing_codes {
            assert!(
                !RemoveError::new(code, "other").is_sharing_violation(),
                "code {code:#010x} must not be a sharing violation"
            );
        }
    }

    #[test]
    fn remove_error_not_found_codes_are_exact() {
        for code in [2, 3, 0x8007_0002_u32 as i32, 0x8007_0003_u32 as i32] {
            assert!(
                RemoveError::new(code, "missing").is_not_found(),
                "{code:#x}"
            );
        }
        for code in [0, 5, 32, 33, 145, 0x8027_0009_u32 as i32] {
            assert!(!RemoveError::new(code, "other").is_not_found(), "{code:#x}");
        }
    }

    #[test]
    fn may_exist_is_fail_closed_when_an_existence_check_errors() {
        assert!(!may_exist_from_result(Ok(false)));
        assert!(may_exist_from_result(Ok(true)));
        assert!(may_exist_from_result(Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "access denied"
        ))));
    }
}
