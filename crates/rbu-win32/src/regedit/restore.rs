//! Decode the bounded subset written by RBU. Never pass a user-controlled
//! command or an unchecked .reg section to a privileged registry importer.
use super::last_key_path;
use crate::registry::RestoreTransaction;
use rbu_core::junk::BackupEntry;
use rbu_core::{RegistryHive, RegistryKey, RegistryView};
use std::io::{Read, Seek};

fn quoted(s: &str) -> Result<(String, &str), String> {
    let s = s
        .strip_prefix('"')
        .ok_or("Expected a quoted registry string")?;
    let mut result = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Ok((result, chars.as_str())),
            '\\' => result.push(match chars.next() {
                Some('r') => '\r',
                Some('n') => '\n',
                Some(c @ ('\\' | '"')) => c,
                _ => return Err("Invalid registry string escape".into()),
            }),
            c => result.push(c),
        }
    }
    Err("Unterminated registry string".into())
}

fn value(s: &str) -> Result<(u32, Vec<u8>), String> {
    if s.starts_with('"') {
        let (text, tail) = quoted(s)?;
        if !tail.is_empty() {
            return Err("Unexpected data after registry string".into());
        }
        return Ok((
            1,
            text.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect(),
        ));
    }
    let (tag, data) = s.split_once(':').ok_or("Unsupported registry assignment")?;
    if tag == "dword" && data.len() == 8 {
        return Ok((
            4,
            u32::from_str_radix(data, 16)
                .map_err(|e| e.to_string())?
                .to_le_bytes()
                .to_vec(),
        ));
    }
    let kind = if tag == "hex" {
        3
    } else {
        let hex = tag
            .strip_prefix("hex(")
            .and_then(|v| v.strip_suffix(')'))
            .ok_or("Unsupported registry type")?;
        u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?
    };
    if data.is_empty() {
        return Ok((kind, Vec::new()));
    }
    let bytes = data
        .split(',')
        .map(|b| {
            if b.len() != 2 {
                return Err("Invalid registry byte".to_string());
            }
            u8::from_str_radix(b, 16).map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((kind, bytes))
}

fn destination(
    section: &str,
    entry: Option<&BackupEntry>,
    view: RegistryView,
    machine: bool,
) -> Result<RegistryKey, String> {
    let hive = if machine {
        RegistryHive::Hklm
    } else {
        RegistryHive::Hkcu
    };
    let prefix = if machine {
        r"HKEY_LOCAL_MACHINE\"
    } else {
        r"HKEY_CURRENT_USER\"
    };
    let path = section
        .strip_prefix(prefix)
        .ok_or("Backup is outside the authorized registry hive")?;
    if path
        .split('\\')
        .any(|s| s.is_empty() || matches!(s, "." | ".."))
        || path.chars().any(char::is_control)
    {
        return Err("Invalid registry path".into());
    }
    if let Some(entry) = entry {
        let key = RegistryKey::new(entry.hive, entry.view, &entry.key);
        let expected = last_key_path(&key);
        let physical = &expected["Computer\\".len()..];
        let tail = section
            .get(physical.len()..)
            .ok_or("Unexpected registry section")?;
        if entry.hive != hive
            || !section[..physical.len()].eq_ignore_ascii_case(physical)
            || !(tail.is_empty() || tail.starts_with('\\'))
        {
            return Err("Registry section differs from manifest".into());
        }
        // Native32 exports contain a physical WOW6432Node for manual import.
        // Use the logical manifest key with the original native view instead.
        return Ok(RegistryKey::new(
            entry.hive,
            entry.view,
            format!("{}{tail}", entry.key),
        ));
    }
    Ok(RegistryKey::new(hive, view, path))
}

pub(super) fn restore(
    file: &mut std::fs::File,
    entry: Option<&BackupEntry>,
    view: RegistryView,
    machine: bool,
) -> Result<(), String> {
    use super::MAX_REG_BACKUP_BYTES as LIMIT;
    file.rewind().map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > LIMIT || !data.starts_with(&[255, 254]) || data.len() % 2 != 0 {
        return Err("Invalid or oversized UTF-16LE backup".into());
    }
    let words = data[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect::<Vec<_>>();
    let text = String::from_utf16(&words).map_err(|e| e.to_string())?;
    if text.contains('\0') {
        return Err("Embedded NUL in backup".into());
    }
    let mut lines = text.lines();
    if lines.next() != Some("Windows Registry Editor Version 5.00") {
        return Err("Invalid registry header".into());
    }
    let mut tx = RestoreTransaction::new()?;
    let mut seen = false;
    while let Some(line) = lines.next() {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            let key = destination(section, entry, view, machine)?;
            tx.open(&key)?;
            seen = true;
        } else {
            let (name, rest) = if let Some(rest) = line.strip_prefix('@') {
                (String::new(), rest)
            } else {
                quoted(line)?
            };
            let mut raw = rest
                .strip_prefix('=')
                .ok_or("Missing registry assignment")?
                .to_owned();
            while raw.ends_with(",\\") {
                raw.pop();
                raw.push_str(lines.next().ok_or("Truncated registry bytes")?.trim_start());
            }
            let (kind, bytes) = value(&raw)?;
            tx.insert_missing(&name, kind, &bytes)?;
        }
    }
    if !seen {
        return Err("No registry sections".into());
    }
    tx.commit()
}

#[test]
fn f01_reject_foreign_hives_and_deletion() {
    let view = RegistryView::Native64;
    assert!(destination(r"HKEY_CURRENT_USER\Software\Demo", None, view, false).is_ok());
    for name in [
        r"HKEY_LOCAL_MACHINE\Software\Demo",
        r"-HKEY_CURRENT_USER\Software\Demo",
        r"HKEY_USERS\Demo",
    ] {
        assert!(destination(name, None, view, false).is_err());
    }
    assert!(destination(r"HKEY_CURRENT_USER\Software\Demo", None, view, true).is_err());
    assert!(value("-").is_err());
}
