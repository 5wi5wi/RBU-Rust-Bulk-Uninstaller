//! Make a recovery copy before removing a startup registration.
//! Never execute the copy or overwrite a previous backup.

use std::fs;
use std::io::{self, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use rbu_core::StartupEntry;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const MAX_STARTUP_BACKUP_BYTES: u64 = 16 * 1024 * 1024;
static BACKUP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn reject_reparse_ancestors(root: &Path) -> io::Result<()> {
    for ancestor in root.ancestors() {
        if ancestor.as_os_str().is_empty() {
            break;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !meta.is_dir() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "refusing reparse point in backup path: {}",
                            ancestor.display()
                        ),
                    ));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(super) fn utf16(text: &str) -> Vec<u8> {
    std::iter::once(0xfeff)
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

pub(super) fn entry_header(
    name: &str,
    location: &str,
    source: rbu_core::StartupSource,
    enabled: bool,
) -> String {
    format!(
        "Name: {name}\nLocation: {location}\nSource: {}\nEnabled: {enabled}\n",
        source.label()
    )
}

pub(super) fn save(
    root: &Path,
    entry: &StartupEntry,
    filename: &str,
    source: impl io::Read,
) -> io::Result<()> {
    reject_reparse_ancestors(root)?;
    fs::create_dir_all(root)?;
    reject_reparse_ancestors(root)?;
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let seq = BACKUP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let dir = root.join(format!("{stamp}-{}-{seq}", std::process::id()));
    fs::create_dir(&dir)?;
    save_to(&dir, entry, filename, source)
}

/// Write one recovery artifact into an existing, caller-created directory.
/// Every file is created with `create_new` so an existing artifact is never
/// overwritten. Used by the unified quarantine batch capture.
pub(super) fn save_to(
    dir: &Path,
    entry: &StartupEntry,
    filename: &str,
    source: impl io::Read,
) -> io::Result<()> {
    reject_reparse_ancestors(dir)?;
    let mut copy = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join(filename))?;
    let mut limited = io::Read::take(source, MAX_STARTUP_BACKUP_BYTES + 1);
    let copied = io::copy(&mut limited, &mut copy)?;
    if copied > MAX_STARTUP_BACKUP_BYTES {
        drop(copy);
        let _ = fs::remove_file(dir.join(filename));
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "startup backup payload exceeds the 16 MiB limit",
        ));
    }
    copy.sync_all()?;
    let mut info = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join("entry.txt"))?;
    info.write_all(
        entry_header(&entry.name, &entry.location, entry.source, entry.enabled).as_bytes(),
    )?;
    if entry.source == rbu_core::StartupSource::StartupFolder {
        writeln!(
            info,
            "Original file: {}",
            super::startup_file(entry).display()
        )?;
    }
    info.sync_all()
}
