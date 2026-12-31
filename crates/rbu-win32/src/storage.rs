//! Read-only, metadata-only probes for the background storage scan.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{align_of, offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rbu_core::size::plausible_bytes;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileAttributeTagInfo, FileIdExtdDirectoryInfo, FileIdInfo, FileStandardInfo,
    GetDriveTypeW, GetFileAttributesW, GetFileInformationByHandleEx, QueryDosDeviceW,
    FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_EXTD_DIR_INFO, FILE_ID_INFO, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO,
    OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR,
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::Win32::System::IO::DeviceIoControl;

const DIR_BUF_WORDS: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileUsage {
    /// Volume serial and full file ID for deduplicating hard links within a scan.
    pub id: (u64, u128),
    pub allocated: u64,
    pub logical: u64,
    pub links: u32,
}

/// One entry returned by [enumerate_directory].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListedEntry {
    Dir(String),
    File(FileUsage),
    /// Unsafe attributes/name or a failed fallback; the caller marks partial.
    Rejected,
}

/// Directory listing plus whether enumeration stopped before its clean end.
#[derive(Debug, Default)]
pub struct DirListing {
    pub entries: Vec<ListedEntry>,
    pub partial: bool,
}

fn ordinary_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains([':', '\0', '*', '?', '"', '<', '>', '|', '\\', '/'])
    {
        return false;
    }
    // DOS device names also work with extensions, e.g. NUL.txt.
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
    {
        return false;
    }
    !stem.split_at_checked(3).is_some_and(|(prefix, suffix)| {
        (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
            && matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
    })
}

// Validate before Path::components can silently remove embedded dot segments.
fn disk_path(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    let [letter, b':', b'\\' | b'/', ..] = text.as_bytes() else {
        return None;
    };
    let tail = &text[3..];
    (letter.is_ascii_alphabetic()
        && (tail.is_empty() || tail.split_terminator(['\\', '/']).all(ordinary_name)))
    .then_some(text)
}

/// Check the DOS device mapping before any file or directory probe.
pub(crate) fn is_local_disk_path(path: &Path) -> bool {
    disk_path(path).is_some_and(|text| fixed_drive(text.as_bytes()[0]))
}

fn fixed_drive(letter: u8) -> bool {
    let drive = [letter as u16, b':' as u16, 0];
    let mut target = [0u16; 512];
    // SAFETY: drive is NUL-terminated and target is a live output buffer.
    let written = unsafe { QueryDosDeviceW(PCWSTR(drive.as_ptr()), Some(&mut target)) };
    if written == 0 || written as usize >= target.len() {
        return false;
    }
    // Reject redirected and SUBST drives before probing the root, including
    // aliases that could hide a junction in an otherwise fixed drive.
    let first = target.split(|unit| *unit == 0).next().unwrap_or_default();
    let Ok(device) = String::from_utf16(first) else {
        return false;
    };
    if !device
        .strip_prefix(r"\Device\HarddiskVolume")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a live, NUL-terminated drive root.
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_FIXED }
}

fn allowed_attributes(attributes: u32, directory: bool) -> bool {
    let skip = FILE_ATTRIBUTE_REPARSE_POINT
        | FILE_ATTRIBUTE_DEVICE
        | FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    attributes != 0
        && attributes & skip.0 == 0
        && (attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0) == directory
}

fn open_metadata(path: &Path, directory: bool) -> io::Result<File> {
    let mut flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
    if directory {
        flags |= FILE_FLAG_BACKUP_SEMANTICS;
    }
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(flags.0)
        .open(path)?;
    let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: file owns the handle throughout the call and tag is the exact
    // writable output type for FileAttributeTagInfo.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            (&raw mut tag).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )?;
    }
    if !allowed_attributes(tag.FileAttributes, directory) || tag.ReparseTag != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

/// Check each component from the root down, stopping before following any
/// redirect. Repeat immediately before enumerating each directory.
pub fn safe_local_dir(path: &Path) -> bool {
    let Some(text) = disk_path(path) else {
        return false;
    };
    if !fixed_drive(text.as_bytes()[0]) {
        return false;
    }
    let mut current = PathBuf::from(&text[..3]);
    // WindowsApps allows a directory attribute query even when opening
    // its parent for a handle is denied. No directory listing is needed.
    let directory = ordinary_directory;
    if !directory(&current) {
        return false;
    }
    text[3..].split_terminator(['\\', '/']).all(|name| {
        current.push(name);
        directory(&current)
    })
}

fn ordinary_directory(p: &Path) -> bool {
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: wide holds the NUL-terminated path until the query returns.
    let attributes = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    allowed_attributes(attributes, true)
}

/// Only for a direct child discovered under a validated root. Every
/// ancestor has already been checked on descent. Recheck the directory
/// itself immediately before listing, without repeating the volume and
/// ancestor probes for every subdirectory.
pub fn ordinary_child_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(ordinary_name)
        && ordinary_directory(path)
}

// FILE_STAT_BASIC_INFORMATION from ntifs.h. windows 0.62 lacks this
// class. Resolve the export once so older Windows releases can still start.
#[repr(C)]
#[derive(Default)]
struct BasicStat {
    file_id_and_times: [i64; 5],
    allocation: i64,
    length: i64,
    attributes: u32,
    reparse_tag: u32,
    links: u32,
    device_type: u32,
    characteristics: u32,
    reserved: u32,
    volume: u64,
    id: [u8; 16],
}
const _: () = {
    assert!(size_of::<BasicStat>() == 104);
    assert!(align_of::<BasicStat>() == 8);
    assert!(offset_of!(BasicStat, allocation) == 40);
    assert!(offset_of!(BasicStat, length) == 48);
    assert!(offset_of!(BasicStat, attributes) == 56);
    assert!(offset_of!(BasicStat, reparse_tag) == 60);
    assert!(offset_of!(BasicStat, links) == 64);
    assert!(offset_of!(BasicStat, volume) == 80);
    assert!(offset_of!(BasicStat, id) == 88);
};
// winbase.h: FILE_INFO_BY_NAME_CLASS::FileStatBasicByNameInfo == 3.
const FILE_STAT_BASIC_BY_NAME_INFO: i32 = 3;

impl BasicStat {
    /// Validate a `FileStatBasicByNameInfo` result before trusting it.
    fn fast_path_usage(&self) -> Option<FileUsage> {
        // Sparse/compressed files have been observed returning arbitrary bytes
        // in AllocationSize through the by-name class; use the handle fallback.
        if !allowed_attributes(self.attributes, false)
            || self.attributes & (FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_COMPRESSED).0 != 0
            || self.reparse_tag != 0
            || self.volume == 0
            || self.links == 0
        {
            return None;
        }
        let id = u128::from_le_bytes(self.id);
        if id == 0 {
            return None;
        }
        let allocated = u64::try_from(self.allocation)
            .ok()
            .and_then(plausible_bytes)?;
        let logical = u64::try_from(self.length).ok().and_then(plausible_bytes)?;
        Some(FileUsage {
            id: (self.volume, id),
            allocated,
            logical,
            links: self.links,
        })
    }
}

fn query_basic_stat(wide: &[u16]) -> Option<BasicStat> {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    // BOOL is an int; zero reports failure.
    type Query = unsafe extern "system" fn(PCWSTR, i32, *mut BasicStat, u32) -> i32;
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    // SAFETY: kernel32 stays loaded for the lifetime of the process.
    // Query uses the documented GetFileInformationByName ABI.
    let query = (*QUERY.get_or_init(|| unsafe {
        let module = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let proc = GetProcAddress(module, s!("GetFileInformationByName"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Query,
        >(proc))
    }))?;
    let mut stat = BasicStat::default();
    // SAFETY: the path stays NUL terminated and FileStatBasicByNameInfo
    // (3) writes one BasicStat into the supplied buffer.
    let ok = unsafe {
        query(
            PCWSTR(wide.as_ptr()),
            FILE_STAT_BASIC_BY_NAME_INFO,
            &mut stat,
            size_of::<BasicStat>() as u32,
        )
    };
    (ok != 0).then_some(stat)
}

fn by_name(path: &Path) -> Option<FileUsage> {
    disk_path(path)?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    query_basic_stat(&wide)?.fast_path_usage()
}

/// Only for ordinary directory entries under a validated parent. Windows
/// supplies these attributes with the directory listing at no extra I/O.
pub fn listed_file_usage(item: &std::fs::DirEntry) -> io::Result<FileUsage> {
    use std::os::windows::fs::MetadataExt;
    if !allowed_attributes(item.metadata()?.file_attributes(), false) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let path = item.path();
    if !item.file_name().to_str().is_some_and(ordinary_name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if let Some(info) = by_name(&path) {
        return Ok(info);
    }
    file_usage(&path)
}

/// Measure one direct child of a directory just checked with [safe_local_dir].
/// The caller validates the ancestors once per directory. All file queries
/// use one non-following handle so a rename cannot mix two files' metadata.
pub fn file_usage(path: &Path) -> io::Result<FileUsage> {
    let text = disk_path(path).ok_or(io::ErrorKind::InvalidInput)?;
    if text.ends_with(['\\', '/']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = open_metadata(path, false)?;
    let handle = HANDLE(file.as_raw_handle());
    let mut standard = FILE_STANDARD_INFO::default();
    let mut identity = FILE_ID_INFO::default();
    // SAFETY: file owns handle throughout both calls. Each class is paired
    // with its corresponding writable struct and the exact buffer length.
    unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileStandardInfo,
            (&raw mut standard).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )?;
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&raw mut identity).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )?;
    }
    let id = u128::from_le_bytes(identity.FileId.Identifier);
    let allocated = u64::try_from(standard.AllocationSize)
        .ok()
        .and_then(plausible_bytes);
    let logical = u64::try_from(standard.EndOfFile)
        .ok()
        .and_then(plausible_bytes);
    if id == 0
        || identity.VolumeSerialNumber == 0
        || standard.NumberOfLinks == 0
        || standard.DeletePending
        || standard.Directory
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let (Some(allocated), Some(logical)) = (allocated, logical) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    Ok(FileUsage {
        id: (identity.VolumeSerialNumber, id),
        allocated,
        logical,
        links: standard.NumberOfLinks,
    })
}

struct RawEntry {
    name: String,
    attributes: u32,
    reparse_tag: u32,
    file_id: u128,
    allocation: i64,
    logical: i64,
}

enum ParsedEntry {
    Invalid,
    Valid(RawEntry),
}

const _: () = {
    assert!(DIR_BUF_WORDS * size_of::<u64>() == 64 * 1024);
    assert!(align_of::<FILE_ID_EXTD_DIR_INFO>() <= align_of::<u64>());
    assert!(offset_of!(FILE_ID_EXTD_DIR_INFO, FileName) % 2 == 0);
    assert!(
        offset_of!(FILE_ID_EXTD_DIR_INFO, FileName) + size_of::<u16>()
            <= size_of::<FILE_ID_EXTD_DIR_INFO>()
    );
    assert!(align_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() <= 4);
    assert!(size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() >= 9);
    assert!(size_of::<SeekPenaltyDescriptor>() == size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>());
    assert!(align_of::<SeekPenaltyDescriptor>() == align_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>());
    assert!(
        offset_of!(SeekPenaltyDescriptor, version)
            == offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, Version)
    );
    assert!(
        offset_of!(SeekPenaltyDescriptor, size) == offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, Size)
    );
    assert!(
        offset_of!(SeekPenaltyDescriptor, incurs_seek_penalty)
            == offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty)
    );
};

// Matches DEVICE_SEEK_PENALTY_DESCRIPTOR layout, but keeps IncursSeekPenalty as
// raw bytes: a filter driver may write any nonzero BOOLEAN, which is invalid bool.
#[repr(C)]
#[derive(Default)]
struct SeekPenaltyDescriptor {
    version: u32,
    size: u32,
    incurs_seek_penalty: u8,
}

// Parse one FileIdExtdDirectoryInfo buffer without ever forming &FILE_ID_EXTD_DIR_INFO.
// Buffer is zero-initialized by the caller and filled by the kernel before this call.
fn parse_extd_batch(buf: &[u64]) -> Result<Vec<ParsedEntry>, ()> {
    let bytes_len = buf.len().checked_mul(size_of::<u64>()).ok_or(())?;
    // SAFETY: buf is a live slice of initialized u64 values; viewing it as bytes
    // for exactly its byte length is valid because u8 has alignment 1 and reads
    // stay within the same allocation.
    let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes_len) };
    let align = align_of::<FILE_ID_EXTD_DIR_INFO>();
    let name_offset = offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
    let header = offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
    let mut offset = 0usize;
    let mut entries = Vec::new();
    loop {
        if !offset.is_multiple_of(align) {
            return Err(());
        }
        let remaining = bytes_len.checked_sub(offset).ok_or(())?;
        if remaining < header {
            return Err(());
        }
        let read_u32 = |field: usize| -> Option<u32> {
            let pos = offset.checked_add(field)?;
            let slice = bytes.get(pos..pos.checked_add(4)?)?;
            Some(u32::from_le_bytes(slice.try_into().ok()?))
        };
        let read_i64 = |field: usize| -> Option<i64> {
            let pos = offset.checked_add(field)?;
            let slice = bytes.get(pos..pos.checked_add(8)?)?;
            Some(i64::from_le_bytes(slice.try_into().ok()?))
        };
        let next = read_u32(offset_of!(FILE_ID_EXTD_DIR_INFO, NextEntryOffset)).ok_or(())?;
        let attributes = read_u32(offset_of!(FILE_ID_EXTD_DIR_INFO, FileAttributes)).ok_or(())?;
        let name_bytes = read_u32(offset_of!(FILE_ID_EXTD_DIR_INFO, FileNameLength)).ok_or(())?;
        let reparse_tag = read_u32(offset_of!(FILE_ID_EXTD_DIR_INFO, ReparsePointTag)).ok_or(())?;
        let allocation = read_i64(offset_of!(FILE_ID_EXTD_DIR_INFO, AllocationSize)).ok_or(())?;
        let logical = read_i64(offset_of!(FILE_ID_EXTD_DIR_INFO, EndOfFile)).ok_or(())?;
        let id_pos = offset
            .checked_add(offset_of!(FILE_ID_EXTD_DIR_INFO, FileId))
            .ok_or(())?;
        let id_slice = bytes
            .get(id_pos..id_pos.checked_add(16).ok_or(())?)
            .ok_or(())?;
        let file_id = u128::from_le_bytes(id_slice.try_into().map_err(|_| ())?);
        if name_bytes == 0 || !name_bytes.is_multiple_of(2) {
            return Err(());
        }
        let name_len = usize::try_from(name_bytes).map_err(|_| ())?;
        let name_start = offset.checked_add(name_offset).ok_or(())?;
        let name_end = name_start.checked_add(name_len).ok_or(())?;
        if name_end > bytes_len {
            return Err(());
        }
        let mut units = Vec::with_capacity(name_len / 2);
        for unit in bytes[name_start..name_end].as_chunks::<2>().0 {
            units.push(u16::from_le_bytes(*unit));
        }
        let entry = match String::from_utf16(&units) {
            Ok(name) if name == "." || name == ".." => None,
            Ok(name) if ordinary_name(&name) => Some(ParsedEntry::Valid(RawEntry {
                name,
                attributes,
                reparse_tag,
                file_id,
                allocation,
                logical,
            })),
            _ => Some(ParsedEntry::Invalid),
        };
        if let Some(entry) = entry {
            entries.push(entry);
        }
        if next == 0 {
            break;
        }
        let next = next as usize;
        if !next.is_multiple_of(align) {
            return Err(());
        }
        let entry_end = name_end.max(
            offset
                .checked_add(size_of::<FILE_ID_EXTD_DIR_INFO>())
                .ok_or(())?,
        );
        let next_abs = offset.checked_add(next).ok_or(())?;
        if next_abs < entry_end || next_abs >= bytes_len {
            return Err(());
        }
        offset = next_abs;
    }
    Ok(entries)
}

fn needs_handle_fallback(attributes: u32, allocation: i64, logical: i64) -> bool {
    attributes & (FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_COMPRESSED).0 != 0
        || u64::try_from(allocation)
            .ok()
            .and_then(plausible_bytes)
            .is_none()
        || u64::try_from(logical)
            .ok()
            .and_then(plausible_bytes)
            .is_none()
}

fn convert_batch_entry(
    raw: RawEntry,
    dir: &Path,
    volume: u64,
    prefix: &[u16],
    scratch: &mut Vec<u16>,
    exact_links: bool,
) -> ListedEntry {
    let is_dir = raw.attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    if raw.reparse_tag != 0 || !allowed_attributes(raw.attributes, is_dir) {
        return ListedEntry::Rejected;
    }
    // The parser already validated this; keep the scratch-path boundary local too.
    if !ordinary_name(&raw.name) {
        return ListedEntry::Rejected;
    }
    if is_dir {
        return ListedEntry::Dir(raw.name);
    }
    let fallback = needs_handle_fallback(raw.attributes, raw.allocation, raw.logical);
    if !fallback && volume != 0 && raw.file_id != 0 {
        let allocated = u64::try_from(raw.allocation).ok().and_then(plausible_bytes);
        let logical = u64::try_from(raw.logical).ok().and_then(plausible_bytes);
        if let (Some(allocated), Some(logical)) = (allocated, logical) {
            if !exact_links {
                // links == 0: unknown without a per-file open; Counter dedupes by id.
                return ListedEntry::File(FileUsage {
                    id: (volume, raw.file_id),
                    allocated,
                    logical,
                    links: 0,
                });
            }
            scratch.clear();
            scratch.extend_from_slice(prefix);
            scratch.extend(raw.name.encode_utf16());
            scratch.push(0);
            // prefix comes from a disk_path-validated directory and ends in a
            // separator; raw.name was checked by ordinary_name above, so the
            // NUL-terminated scratch path cannot escape its validated parent.
            if let Some(stat) = query_basic_stat(scratch) {
                let stat_id = u128::from_le_bytes(stat.id);
                if stat.volume == volume
                    && stat_id == raw.file_id
                    && stat.links > 0
                    && allowed_attributes(stat.attributes, false)
                    && stat.reparse_tag == 0
                {
                    return ListedEntry::File(FileUsage {
                        id: (volume, raw.file_id),
                        allocated,
                        logical,
                        links: stat.links,
                    });
                }
            }
        }
    }
    match file_usage(&dir.join(&raw.name)) {
        Ok(usage) => ListedEntry::File(usage),
        Err(_) => ListedEntry::Rejected,
    }
}

fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode((FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES).0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(
            (FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
                .0,
        )
        .open(path)
}

fn visit_legacy(
    path: &Path,
    visit: &mut impl FnMut(ListedEntry) -> std::ops::ControlFlow<()>,
) -> io::Result<bool> {
    let mut partial = false;
    let mut stopped = false;
    for item in std::fs::read_dir(path)? {
        let item = match item {
            Ok(item) => item,
            Err(_) => {
                partial = true;
                continue;
            }
        };
        let entry = if let Some(name) = item.file_name().to_str().map(str::to_owned) {
            if name == "." || name == ".." {
                continue;
            }
            if !ordinary_name(&name) {
                partial = true;
                ListedEntry::Rejected
            } else {
                match item.file_type() {
                    Ok(t) if t.is_dir() => ListedEntry::Dir(name),
                    Ok(t) if t.is_file() => match listed_file_usage(&item) {
                        Ok(usage) => ListedEntry::File(usage),
                        Err(_) => {
                            partial = true;
                            ListedEntry::Rejected
                        }
                    },
                    _ => {
                        partial = true;
                        ListedEntry::Rejected
                    }
                }
            }
        } else {
            partial = true;
            ListedEntry::Rejected
        };
        if visit(entry).is_break() {
            stopped = true;
            break;
        }
    }
    Ok(partial || stopped)
}

fn unsupported_directory_class(code: u32) -> bool {
    // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_INVALID_PARAMETER
    matches!(code, 1 | 50 | 87)
}

fn win32_error_code(error: windows::core::Error) -> u32 {
    let hr = error.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        hr & 0xFFFF
    } else {
        hr
    }
}

thread_local! {
    static DIR_BUFFER: std::cell::RefCell<Vec<u64>> =
        std::cell::RefCell::new(vec![0u64; DIR_BUF_WORDS]);
}

/// Consecutive all-dotted batches a directory may return before the walk gives
/// up and marks the listing partial.
const MAX_EMPTY_BATCHES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmptyBatchAction {
    Continue,
    StopPartial,
}

fn advance_empty_batch(streak: &mut usize) -> EmptyBatchAction {
    *streak += 1;
    if *streak > MAX_EMPTY_BATCHES {
        EmptyBatchAction::StopPartial
    } else {
        EmptyBatchAction::Continue
    }
}

/// Stream one validated directory to `visit`, stopping early when it returns
/// `Break`. Returns whether enumeration stopped before its clean end.
/// Nested visits allocate a private buffer while an outer batch is borrowed.
/// Batched file entries report `links == 0` (unknown) without a per-file open.
pub fn visit_directory(
    path: &Path,
    exact_links: bool,
    mut visit: impl FnMut(ListedEntry) -> std::ops::ControlFlow<()>,
) -> io::Result<bool> {
    disk_path(path).ok_or(io::ErrorKind::InvalidInput)?;
    let file = open_directory(path)?;
    let handle = HANDLE(file.as_raw_handle());
    let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: file owns the handle for the call and tag is the exact output
    // type for FileAttributeTagInfo with its size.
    unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileAttributeTagInfo,
            (&raw mut tag).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )?;
    }
    if tag.ReparseTag != 0 || !allowed_attributes(tag.FileAttributes, true) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut identity = FILE_ID_INFO::default();
    // SAFETY: handle is live and identity is the exact output struct for FileIdInfo.
    if unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&raw mut identity).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    }
    .is_err()
        || identity.VolumeSerialNumber == 0
    {
        return visit_legacy(path, &mut visit);
    }
    let volume = identity.VolumeSerialNumber;
    let mut prefix: Vec<u16> = path.as_os_str().encode_wide().collect();
    if !matches!(prefix.last(), Some(&c) if c == b'\\' as u16 || c == b'/' as u16) {
        prefix.push(b'\\' as u16);
    }
    let mut scratch = Vec::with_capacity(prefix.len() + 260);
    let mut partial = false;
    let mut fallback = false;
    let mut stopped = false;
    let mut empty_batches = 0usize;
    DIR_BUFFER.with(|cell| -> io::Result<()> {
        let mut shared = cell.try_borrow_mut().ok();
        let mut nested;
        let buffer: &mut [u64] = match &mut shared {
            Some(words) => words.as_mut_slice(),
            None => {
                nested = vec![0u64; DIR_BUF_WORDS];
                &mut nested
            }
        };
        let mut first = true;
        while !stopped {
            let byte_len = std::mem::size_of_val(buffer);
            // SAFETY: handle is live for the loop, buffer is exclusively
            // borrowed, aligned to u64 (>= align_of::<FILE_ID_EXTD_DIR_INFO>()),
            // zero-initialized, and byte_len (65536) fits u32. The API writes
            // at most byte_len bytes.
            let result = unsafe {
                GetFileInformationByHandleEx(
                    handle,
                    FileIdExtdDirectoryInfo,
                    buffer.as_mut_ptr().cast(),
                    byte_len as u32,
                )
            };
            if let Err(error) = result {
                let raw = win32_error_code(error);
                if raw == windows::Win32::Foundation::ERROR_NO_MORE_FILES.0 {
                    break;
                }
                if first && unsupported_directory_class(raw) {
                    fallback = true;
                    break;
                }
                if first {
                    return Err(io::Error::from_raw_os_error(raw as i32));
                }
                partial = true;
                break;
            }
            first = false;
            let parsed = match parse_extd_batch(buffer) {
                Ok(parsed) => parsed,
                Err(()) => {
                    partial = true;
                    break;
                }
            };
            if parsed.is_empty() {
                // The batch held only "." / ".." entries; keep asking for the
                // next batch, but bound a filter driver that never progresses.
                if advance_empty_batch(&mut empty_batches) == EmptyBatchAction::StopPartial {
                    partial = true;
                    break;
                }
                continue;
            }
            empty_batches = 0;
            for entry in parsed {
                let entry = match entry {
                    ParsedEntry::Valid(raw) => {
                        convert_batch_entry(raw, path, volume, &prefix, &mut scratch, exact_links)
                    }
                    ParsedEntry::Invalid => ListedEntry::Rejected,
                };
                if matches!(entry, ListedEntry::Rejected) {
                    partial = true;
                }
                if visit(entry).is_break() {
                    stopped = true;
                    break;
                }
            }
        }
        Ok(())
    })?;
    if fallback {
        return visit_legacy(path, &mut visit);
    }
    Ok(partial || stopped)
}

/// Materialize one directory listing for callers that need the whole listing.
/// Prefer [visit_directory] for bounded streaming walks.
pub fn enumerate_directory(path: &Path) -> io::Result<DirListing> {
    let mut listing = DirListing::default();
    listing.partial = visit_directory(path, false, |entry| {
        listing.entries.push(entry);
        std::ops::ControlFlow::Continue(())
    })?;
    Ok(listing)
}

/// Same as [enumerate_directory], but resolves exact hard-link counts through
/// the by-name probe (or handle fallback) for every file entry.
pub fn enumerate_directory_exact(path: &Path) -> io::Result<DirListing> {
    let mut listing = DirListing::default();
    listing.partial = visit_directory(path, true, |entry| {
        listing.entries.push(entry);
        std::ops::ControlFlow::Continue(())
    })?;
    Ok(listing)
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by CreateFileW and is owned uniquely
        // by this guard; Drop runs once and does not use it afterwards.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[allow(clippy::field_reassign_with_default)]
fn query_seek_penalty(letter: u8) -> Option<bool> {
    let mut volume: Vec<u16> = r"\\.\".encode_utf16().collect();
    volume.push(letter as u16);
    volume.push(b':' as u16);
    volume.push(0);
    // SAFETY: volume is NUL terminated and alive for the call; access 0 requests
    // only a query handle; CreateFileW returns an owned handle or an error.
    let raw = unsafe {
        CreateFileW(
            PCWSTR(volume.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()?;
    let handle = OwnedHandle(raw);
    let mut query = STORAGE_PROPERTY_QUERY::default();
    query.PropertyId = StorageDeviceSeekPenaltyProperty;
    query.QueryType = PropertyStandardQuery;
    query.AdditionalParameters = [0];
    let mut descriptor = SeekPenaltyDescriptor::default();
    let mut returned = 0u32;
    let expected = size_of::<SeekPenaltyDescriptor>() as u32;
    // SAFETY: handle is live; query is fully initialized from zeroed Default
    // with every field written; descriptor is aligned writable raw-byte storage
    // matching DEVICE_SEEK_PENALTY_DESCRIPTOR layout with an integer BOOLEAN
    // field, so any driver-written byte is valid; returned is a valid
    // out-parameter; no overlapped IO.
    unsafe {
        DeviceIoControl(
            handle.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some((&raw mut descriptor).cast()),
            expected,
            Some(&raw mut returned),
            None,
        )
    }
    .ok()?;
    interpret_seek_penalty(returned, &descriptor)
}

fn interpret_seek_penalty(returned: u32, descriptor: &SeekPenaltyDescriptor) -> Option<bool> {
    let expected = size_of::<SeekPenaltyDescriptor>() as u32;
    if returned < expected
        || descriptor.size != expected
        || (descriptor.version != expected && descriptor.version != 1)
    {
        return None;
    }
    Some(descriptor.incurs_seek_penalty != 0)
}

/// Whether the fixed drive holding `path` reports a seek penalty. None when
/// the volume cannot be queried; callers should choose conservative concurrency.
pub fn has_seek_penalty(path: &Path) -> Option<bool> {
    let drive = disk_path(path)?.as_bytes()[0].to_ascii_uppercase();
    let cache = SEEK_PENALTY.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let guard = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(value) = guard.get(&drive) {
            return *value;
        }
    }
    let result = query_seek_penalty(drive);
    let mut guard = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.insert(drive, result);
    result
}

static SEEK_PENALTY: OnceLock<Mutex<HashMap<u8, Option<bool>>>> = OnceLock::new();

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_ARCHIVE;

    fn basic_stat(allocation: i64, length: i64, attributes: u32) -> BasicStat {
        BasicStat {
            allocation,
            length,
            attributes,
            links: 1,
            volume: 7,
            id: [1; 16],
            ..BasicStat::default()
        }
    }

    fn put_bytes(buf: &mut [u64], byte_offset: usize, bytes: &[u8]) {
        for (index, byte) in bytes.iter().enumerate() {
            let pos = byte_offset + index;
            let word = pos / 8;
            let shift = (pos % 8) * 8;
            buf[word] = (buf[word] & !(0xFFu64 << shift)) | (u64::from(*byte) << shift);
        }
    }

    fn extd_entry(
        next: u32,
        attributes: u32,
        name: &str,
        allocation: i64,
        logical: i64,
    ) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut bytes = vec![0u8; 88 + units.len() * 2];
        bytes[0..4].copy_from_slice(&next.to_le_bytes());
        bytes[offset_of!(FILE_ID_EXTD_DIR_INFO, EndOfFile)..][..8]
            .copy_from_slice(&logical.to_le_bytes());
        bytes[offset_of!(FILE_ID_EXTD_DIR_INFO, AllocationSize)..][..8]
            .copy_from_slice(&allocation.to_le_bytes());
        bytes[offset_of!(FILE_ID_EXTD_DIR_INFO, FileAttributes)..][..4]
            .copy_from_slice(&attributes.to_le_bytes());
        bytes[offset_of!(FILE_ID_EXTD_DIR_INFO, FileNameLength)..][..4]
            .copy_from_slice(&((units.len() * 2) as u32).to_le_bytes());
        bytes[offset_of!(FILE_ID_EXTD_DIR_INFO, FileId)..][..16].copy_from_slice(&[9u8; 16]);
        for (index, unit) in units.iter().enumerate() {
            let pos = 88 + index * 2;
            bytes[pos..pos + 2].copy_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn basic_stat_layout_and_corrupt_metadata_are_rejected() {
        assert_eq!(FILE_STAT_BASIC_BY_NAME_INFO, 3);
        const CORRUPT: i64 = 3_900_244_152_489_963_379;
        for (allocation, length, attributes) in [
            (
                CORRUPT,
                204,
                (FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_SPARSE_FILE).0,
            ),
            (CORRUPT, 204, FILE_ATTRIBUTE_ARCHIVE.0),
            (-1, 204, FILE_ATTRIBUTE_ARCHIVE.0),
            (208, -1, FILE_ATTRIBUTE_ARCHIVE.0),
            (i64::MAX, 204, FILE_ATTRIBUTE_ARCHIVE.0),
            (208, i64::MAX, FILE_ATTRIBUTE_ARCHIVE.0),
            (
                208,
                204,
                (FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_COMPRESSED).0,
            ),
        ] {
            assert!(
                basic_stat(allocation, length, attributes)
                    .fast_path_usage()
                    .is_none(),
                "{allocation}/{length}/{attributes:#x} must not pass the fast path"
            );
        }

        let large = 9_048_948_736i64;
        let usage = basic_stat(large, large, FILE_ATTRIBUTE_ARCHIVE.0)
            .fast_path_usage()
            .unwrap();
        assert_eq!(usage.allocated, 9_048_948_736);
        assert_eq!(usage.logical, 9_048_948_736);
        assert_eq!(usage.links, 1);
    }

    #[test]
    fn hard_links_share_identity_and_report_allocation() {
        let root = tempfile::tempdir().unwrap();
        assert!(safe_local_dir(root.path()));
        let path = root.path().join("data.bin");
        let link = root.path().join("alias.bin");
        fs::write(&path, [11u8; 8193]).unwrap();
        fs::hard_link(&path, &link).unwrap();
        let usage = file_usage(&path).unwrap();
        if let Some(fast) = by_name(&path) {
            assert_eq!(fast, usage);
        }
        for item in fs::read_dir(root.path()).unwrap() {
            assert_eq!(listed_file_usage(&item.unwrap()).unwrap(), usage);
        }
        assert_eq!(usage, file_usage(&link).unwrap());
        assert_eq!(usage.logical, 8193);
        assert_eq!(usage.links, 2);
        assert!(usage.allocated > 0);
        assert_ne!(usage.id.1, 0);
        assert!(!safe_local_dir(&path));
        assert!(file_usage(root.path()).is_err());
        let empty = root.path().join("empty");
        File::create(&empty).unwrap();
        let second = file_usage(&empty).unwrap();
        assert_ne!(usage.id, second.id);
        assert_eq!(second.logical, 0);
    }

    #[test]
    fn rejects_ambiguous_paths_before_probing() {
        for path in [
            r"\\server\share",
            r"\\?\C:\Apps",
            r"\\.\PhysicalDrive0",
            r"relative\file",
            r"C:relative",
            r"C:\Apps\.\file",
            r"C:/Apps/../file",
            r"C:\Apps\name:stream",
            r"C:\Apps\bad.\child",
            r"C:\Apps\bad \child",
            r"C:\Apps\Nul.txt",
            r"C:\Apps\com1",
            r"C:\Apps\LPT².sys",
            "C:\\Apps\\name\0tail",
        ] {
            assert!(disk_path(Path::new(path)).is_none(), "{path}");
        }
        assert!(disk_path(Path::new(r"C:\Program Files\App\")).is_some());
        assert!(!ordinary_name(r"escape\child"));
        assert!(!ordinary_name("escape/child"));
    }

    #[test]
    fn rejects_offline_and_redirected_entries() {
        for flag in [
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_DEVICE,
        ] {
            assert!(!allowed_attributes(flag.0, false));
            assert!(!allowed_attributes(
                (flag | FILE_ATTRIBUTE_DIRECTORY).0,
                true
            ));
        }
    }

    #[test]
    fn rejects_junction_as_root_or_ancestor() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(r"real\child")).unwrap();
        let result = std::process::Command::new("cmd")
            .current_dir(root.path())
            .args(["/D", "/C", "mklink", "/J", "redirect", "real"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert!(safe_local_dir(&root.path().join(r"real\child")));
        assert!(!ordinary_child_dir(&root.path().join("redirect")));
        assert!(!safe_local_dir(&root.path().join("redirect")));
        assert!(!safe_local_dir(&root.path().join(r"redirect\child")));
    }

    #[test]
    fn nested_visit_preserves_outer_batch() {
        let temp = tempfile::tempdir().unwrap();
        let inner = temp.path().join("child");
        fs::create_dir(&inner).unwrap();
        fs::write(inner.join("inside"), b"nested").unwrap();
        fs::write(temp.path().join("outside"), b"outer").unwrap();
        let mut visits = 0;
        let partial = visit_directory(temp.path(), false, |_| {
            let listing = enumerate_directory(&inner).unwrap();
            assert!(!listing.partial);
            assert_eq!(listing.entries.len(), 1);
            visits += 1;
            std::ops::ControlFlow::Continue(())
        })
        .unwrap();
        assert!(!partial);
        assert_eq!(visits, 2);
    }

    #[test]
    fn batched_enumeration_handles_large_unicode_directories() {
        let root = tempfile::tempdir().unwrap();
        let bulk = root.path().join("bulk");
        let nested = bulk.join("nested");
        fs::create_dir_all(&nested).unwrap();
        for index in 0..1200 {
            let name = if index % 67 == 0 {
                format!("f{index}_café_Ω_日本.bin")
            } else {
                format!("file_{index:04}.bin")
            };
            fs::write(bulk.join(name), [index as u8; 37]).unwrap();
        }
        fs::write(nested.join("child.bin"), [5u8; 64]).unwrap();

        let listing = enumerate_directory(&bulk).unwrap();
        assert!(!listing.partial);
        let mut expected = HashMap::new();
        for item in fs::read_dir(&bulk).unwrap() {
            let item = item.unwrap();
            if item.file_type().unwrap().is_file() {
                let usage = file_usage(&item.path()).unwrap();
                expected.insert(usage.id, usage);
            }
        }
        assert_eq!(expected.len(), 1200);
        let mut files = 0usize;
        let mut dirs = 0usize;
        for entry in &listing.entries {
            match entry {
                ListedEntry::Dir(name) => {
                    assert_eq!(name, "nested");
                    dirs += 1;
                }
                ListedEntry::File(usage) => {
                    files += 1;
                    let handle = expected.get(&usage.id).expect("identity exists");
                    assert_eq!(usage.allocated, handle.allocated);
                    assert_eq!(usage.logical, handle.logical);
                    assert_eq!(usage.links, 0);
                }
                ListedEntry::Rejected => panic!("unexpected rejected entry"),
            }
        }
        assert_eq!(files, 1200);
        assert_eq!(dirs, 1);
        let nested_listing = enumerate_directory(&nested).unwrap();
        assert!(nested_listing
            .entries
            .iter()
            .any(|entry| matches!(entry, ListedEntry::File(u) if u.logical == 64)));

        let mut visited = 0usize;
        let stopped = visit_directory(&bulk, false, |_| {
            visited += 1;
            std::ops::ControlFlow::Break(())
        })
        .unwrap();
        assert_eq!(visited, 1);
        assert!(stopped);
    }

    #[test]
    fn batched_enumeration_preserves_hard_links_and_rejects_junctions() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("data.bin");
        let link = root.path().join("alias.bin");
        fs::write(&file, [3u8; 9001]).unwrap();
        fs::hard_link(&file, &link).unwrap();
        let canary = tempfile::tempdir().unwrap();
        fs::write(canary.path().join("canary.bin"), vec![9u8; 1_000_000]).unwrap();
        let junction = root.path().join("redirect");
        let result = std::process::Command::new("cmd")
            .current_dir(root.path())
            .args([
                "/D",
                "/C",
                "mklink",
                "/J",
                "redirect",
                canary.path().to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert!(!safe_local_dir(&junction));

        let fast = enumerate_directory(root.path()).unwrap();
        let listing = enumerate_directory_exact(root.path()).unwrap();
        let expected = file_usage(&file).unwrap();
        assert_eq!(expected.links, 2);
        assert_eq!(expected, file_usage(&link).unwrap());
        assert_eq!(
            fast.entries
                .iter()
                .filter(|entry| matches!(entry, ListedEntry::File(u) if u.id == expected.id && u.allocated == expected.allocated && u.logical == expected.logical && u.links == 0))
                .count(),
            2
        );
        assert_eq!(
            listing
                .entries
                .iter()
                .filter(|entry| matches!(entry, ListedEntry::File(u) if *u == expected))
                .count(),
            2
        );
        assert_eq!(
            listing
                .entries
                .iter()
                .filter(|entry| matches!(entry, ListedEntry::File(_)))
                .count(),
            2
        );
        assert!(listing
            .entries
            .iter()
            .any(|entry| matches!(entry, ListedEntry::Rejected)));
        assert!(!listing
            .entries
            .iter()
            .any(|entry| matches!(entry, ListedEntry::Dir(_))));
        assert!(listing.partial);
        assert!(enumerate_directory(&junction).is_err());
    }

    #[test]
    fn parser_rejects_malformed_buffers_and_sparse_metadata_falls_back() {
        let mut buf = vec![0u64; 32];
        let entry = extd_entry(0, FILE_ATTRIBUTE_ARCHIVE.0, "ok.txt", 4096, 100);
        put_bytes(&mut buf, 0, &entry);
        let parsed = parse_extd_batch(&buf).unwrap();
        assert_eq!(parsed.len(), 1);
        match &parsed[0] {
            ParsedEntry::Valid(raw) => {
                assert_eq!(raw.name, "ok.txt");
                assert!(!needs_handle_fallback(
                    raw.attributes,
                    raw.allocation,
                    raw.logical
                ));
            }
            _ => panic!("expected valid entry"),
        }

        for (allocation, logical, attributes) in [
            (-1, 100, FILE_ATTRIBUTE_ARCHIVE.0),
            (100, -1, FILE_ATTRIBUTE_ARCHIVE.0),
            (3_900_244_152_489_963_379, 100, FILE_ATTRIBUTE_ARCHIVE.0),
            (
                4096,
                100,
                (FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_SPARSE_FILE).0,
            ),
            (
                4096,
                100,
                (FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_COMPRESSED).0,
            ),
        ] {
            assert!(needs_handle_fallback(attributes, allocation, logical));
        }
        let sparse = extd_entry(
            0,
            (FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_SPARSE_FILE).0,
            "sparse.bin",
            3_900_244_152_489_963_379,
            204,
        );
        put_bytes(&mut buf, 0, &sparse);
        let parsed = parse_extd_batch(&buf).unwrap();
        match &parsed[0] {
            ParsedEntry::Valid(raw) => {
                assert!(needs_handle_fallback(
                    raw.attributes,
                    raw.allocation,
                    raw.logical
                ));
            }
            _ => panic!("expected valid sparse entry"),
        }

        // Misaligned NextEntryOffset.
        let mut bad = vec![0u64; 32];
        let entry = extd_entry(4, FILE_ATTRIBUTE_ARCHIVE.0, "a.txt", 4096, 100);
        put_bytes(&mut bad, 0, &entry);
        assert!(parse_extd_batch(&bad).is_err());

        // Zero and odd filename lengths.
        for length in [0u32, 3] {
            let mut bad = vec![0u64; 32];
            let mut entry = extd_entry(0, FILE_ATTRIBUTE_ARCHIVE.0, "a.txt", 4096, 100);
            entry[offset_of!(FILE_ID_EXTD_DIR_INFO, FileNameLength)..][..4]
                .copy_from_slice(&length.to_le_bytes());
            put_bytes(&mut bad, 0, &entry);
            assert!(parse_extd_batch(&bad).is_err());
        }

        // Name runs past the buffer.
        let mut bad = vec![0u64; 32];
        let mut entry = extd_entry(0, FILE_ATTRIBUTE_ARCHIVE.0, "a.txt", 4096, 100);
        entry[offset_of!(FILE_ID_EXTD_DIR_INFO, FileNameLength)..][..4]
            .copy_from_slice(&(100_000u32).to_le_bytes());
        put_bytes(&mut bad, 0, &entry);
        assert!(parse_extd_batch(&bad).is_err());

        // NextEntryOffset points backwards/outside the entry.
        let mut bad = vec![0u64; 32];
        let entry = extd_entry(24, FILE_ATTRIBUTE_ARCHIVE.0, "a.txt", 4096, 100);
        put_bytes(&mut bad, 0, &entry);
        assert!(parse_extd_batch(&bad).is_err());

        // Invalid UTF-16 entry is rejected, not decoded.
        let mut bad = vec![0u64; 32];
        let mut entry = extd_entry(0, FILE_ATTRIBUTE_ARCHIVE.0, "ab", 4096, 100);
        let pos = 88;
        entry[pos..pos + 2].copy_from_slice(&0xD800u16.to_le_bytes());
        put_bytes(&mut bad, 0, &entry);
        let parsed = parse_extd_batch(&bad).unwrap();
        assert!(matches!(parsed[0], ParsedEntry::Invalid));

        // "." and ".." are skipped.
        let mut dotted = vec![0u64; 64];
        let first = extd_entry(96, FILE_ATTRIBUTE_DIRECTORY.0, ".", 0, 0);
        put_bytes(&mut dotted, 0, &first);
        let second = extd_entry(96, FILE_ATTRIBUTE_DIRECTORY.0, "..", 0, 0);
        put_bytes(&mut dotted, 96, &second);
        let third = extd_entry(0, FILE_ATTRIBUTE_ARCHIVE.0, "keep.bin", 4096, 10);
        put_bytes(&mut dotted, 192, &third);
        let parsed = parse_extd_batch(&dotted).unwrap();
        assert_eq!(parsed.len(), 1);
    }

    #[test]
    fn empty_extended_batches_continue_with_a_hard_bound() {
        let mut streak = 0usize;
        for _ in 0..MAX_EMPTY_BATCHES {
            assert_eq!(
                advance_empty_batch(&mut streak),
                EmptyBatchAction::Continue,
                "a dotted-only batch must continue, not truncate the walk"
            );
        }
        assert_eq!(
            advance_empty_batch(&mut streak),
            EmptyBatchAction::StopPartial,
            "a filter driver returning only empty batches must be bounded"
        );
        streak = 0;
        assert_eq!(advance_empty_batch(&mut streak), EmptyBatchAction::Continue);

        let mut dotted_only = vec![0u64; 64];
        let first = extd_entry(96, FILE_ATTRIBUTE_DIRECTORY.0, ".", 0, 0);
        put_bytes(&mut dotted_only, 0, &first);
        let second = extd_entry(0, FILE_ATTRIBUTE_DIRECTORY.0, "..", 0, 0);
        put_bytes(&mut dotted_only, 96, &second);
        assert!(parse_extd_batch(&dotted_only).unwrap().is_empty());
    }

    #[test]
    fn seek_penalty_query_is_cached_and_conservative() {
        assert_eq!(has_seek_penalty(Path::new(r"relative")), None);
        let first = has_seek_penalty(Path::new(r"C:\"));
        assert_eq!(first, has_seek_penalty(Path::new(r"C:\Windows")));
    }

    #[test]
    fn seek_penalty_descriptor_accepts_any_nonzero_boolean_byte() {
        let expected = size_of::<SeekPenaltyDescriptor>() as u32;
        let descriptor = |byte: u8| SeekPenaltyDescriptor {
            version: 1,
            size: expected,
            incurs_seek_penalty: byte,
        };
        assert_eq!(
            interpret_seek_penalty(expected, &descriptor(0)),
            Some(false)
        );
        for byte in [1u8, 2, 0x80, 0xFF] {
            assert_eq!(
                interpret_seek_penalty(expected, &descriptor(byte)),
                Some(true)
            );
        }
        assert_eq!(interpret_seek_penalty(expected - 1, &descriptor(1)), None);
        let mut bad = descriptor(1);
        bad.size = 0;
        assert_eq!(interpret_seek_penalty(expected, &bad), None);
        bad = descriptor(1);
        bad.version = 7;
        assert_eq!(interpret_seek_penalty(expected, &bad), None);
    }
}
