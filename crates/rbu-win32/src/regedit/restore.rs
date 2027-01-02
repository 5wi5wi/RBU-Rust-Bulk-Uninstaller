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
    let s = s.trim();
    if s.starts_with('"') {
        let (text, tail) = quoted(s)?;
        if !tail.trim().is_empty() {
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
    if s == "-" {
        return Err("Registry value deletion is not supported".into());
    }
    let (tag, data) = s.split_once(':').ok_or("Unsupported registry assignment")?;
    let tag = tag.trim().to_ascii_lowercase();
    let data = data.trim();
    if tag == "dword" {
        if data.len() != 8 {
            return Err("Invalid registry DWORD".into());
        }
        return Ok((
            4,
            u32::from_str_radix(data, 16)
                .map_err(|_| "Invalid registry DWORD".to_string())?
                .to_le_bytes()
                .to_vec(),
        ));
    }
    if tag == "qword" {
        if data.len() != 16 {
            return Err("Invalid registry QWORD: expected 16 hex digits".into());
        }
        return Ok((
            11,
            u64::from_str_radix(data, 16)
                .map_err(|_| "Invalid registry QWORD".to_string())?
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
            .filter(|hex| !hex.is_empty())
            .ok_or_else(|| format!("Unsupported registry type: {tag}"))?;
        u32::from_str_radix(hex, 16).map_err(|_| format!("Unsupported registry type: {tag}"))?
    };
    if data.is_empty() {
        if kind == 11 {
            return Err("Invalid registry QWORD: expected 8 bytes".into());
        }
        return Ok((kind, Vec::new()));
    }
    let bytes = data
        .split(',')
        .map(|b| {
            let b = b.trim();
            if b.len() != 2 {
                return Err("Invalid registry byte".to_string());
            }
            u8::from_str_radix(b, 16).map_err(|_| "Invalid registry byte".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if kind == 11 && bytes.len() != 8 {
        return Err("Invalid registry QWORD: expected 8 bytes".into());
    }
    Ok((kind, bytes))
}

#[derive(Debug)]
enum ParsedLine {
    Section(String),
    Value {
        name: String,
        kind: u32,
        bytes: Vec<u8>,
    },
}

fn parse_reg_text(text: &str) -> Result<Vec<ParsedLine>, String> {
    let mut lines = text.lines();
    if lines.next() != Some("Windows Registry Editor Version 5.00") {
        return Err("Invalid registry header".into());
    }
    let mut parsed = Vec::new();
    while let Some(line) = lines.next() {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            let section = line
                .strip_prefix('[')
                .and_then(|value| value.strip_suffix(']'))
                .ok_or("Invalid registry section")?;
            parsed.push(ParsedLine::Section(section.to_string()));
            continue;
        }
        let (name, rest) = if let Some(rest) = line.strip_prefix('@') {
            (String::new(), rest)
        } else {
            let (name, rest) = quoted(line)?;
            (name, rest)
        };
        let rest = rest.trim_start();
        let mut raw = rest
            .strip_prefix('=')
            .ok_or("Missing registry assignment")?
            .trim()
            .to_owned();
        while raw
            .strip_suffix('\\')
            .is_some_and(|before| before.ends_with(',') || before.ends_with(':'))
        {
            raw.pop();
            let next = lines
                .next()
                .ok_or("Truncated registry value continuation")?;
            raw.push_str(next.trim());
        }
        let (kind, bytes) = value(&raw)?;
        parsed.push(ParsedLine::Value { name, kind, bytes });
    }
    Ok(parsed)
}

fn registry_segment_eq(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() {
        return left.eq_ignore_ascii_case(right);
    }
    let left_u16: Vec<u16> = left.encode_utf16().collect();
    let right_u16: Vec<u16> = right.encode_utf16().collect();
    if i32::try_from(left_u16.len()).is_err() || i32::try_from(right_u16.len()).is_err() {
        return false;
    }
    // SAFETY: `CompareStringOrdinal` only reads the two valid UTF-16 slices for
    // their exact lengths and performs an ordinal case-insensitive comparison
    // matching Windows NT registry key semantics.
    unsafe {
        windows::Win32::Globalization::CompareStringOrdinal(&left_u16, &right_u16, true)
            == windows::Win32::Globalization::CSTR_EQUAL
    }
}

fn destination(
    section: &str,
    entry: Option<&BackupEntry>,
    view: RegistryView,
    machine: bool,
    startup: bool,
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
    if startup {
        // Startup registry artifacts may only recreate values in the exact
        // Run/RunOnce keys (active or RBU's disabled quarantine), for the
        // hive and 32/64-bit view that the privileged caller authorized.
        let logical = if machine && view == RegistryView::Native32 {
            path.strip_prefix(r"Software\WOW6432Node\")
                .map(|tail| format!(r"Software\{tail}"))
                .unwrap_or_else(|| path.to_owned())
        } else {
            path.to_owned()
        };
        const ALLOWED: [&str; 4] = [
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
            r"Software\RBU\Startup\Disabled\Run",
            r"Software\RBU\Startup\Disabled\RunOnce",
        ];
        if !ALLOWED
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(&logical))
        {
            return Err(
                "Startup registry section is outside the authorized Run/RunOnce keys".into(),
            );
        }
        return Ok(RegistryKey::new(hive, view, logical));
    }
    if let Some(entry) = entry {
        let key = RegistryKey::new(entry.hive, entry.view, &entry.key);
        let expected = last_key_path(&key);
        let physical = &expected["Computer\\".len()..];
        if entry.hive != hive {
            return Err("Registry section differs from manifest".into());
        }
        let expected_parts: Vec<&str> = physical.split('\\').collect();
        let section_parts: Vec<&str> = section.split('\\').collect();
        if section_parts.len() < expected_parts.len() {
            return Err("Unexpected registry section".into());
        }
        if !section_parts
            .iter()
            .zip(expected_parts.iter())
            .all(|(actual, want)| registry_segment_eq(actual, want))
        {
            return Err("Registry section differs from manifest".into());
        }
        // Native32 exports contain a physical WOW6432Node for manual import.
        // Use the logical manifest key with the original native view instead.
        let tail = &section_parts[expected_parts.len()..];
        let logical = if tail.is_empty() {
            entry.key.clone()
        } else {
            format!("{}\\{}", entry.key, tail.join("\\"))
        };
        return Ok(RegistryKey::new(entry.hive, entry.view, logical));
    }
    Ok(RegistryKey::new(hive, view, path))
}

fn validate_startup(
    parsed: &[ParsedLine],
    backup: &rbu_core::quarantine::StartupBackupRef,
    view: RegistryView,
    machine: bool,
) -> Result<(), String> {
    let [ParsedLine::Section(section), ParsedLine::Value { name, .. }] = parsed else {
        return Err("Expected exactly one startup key and value".into());
    };
    let expected = crate::startup::expected_startup_key(backup)?;
    let actual = destination(section, None, view, machine, true)?;
    if actual.hive != expected.hive
        || actual.view != expected.view
        || !actual.path.eq_ignore_ascii_case(&expected.path)
        || name != &backup.name
    {
        return Err("Startup registry target differs from manifest".into());
    }
    Ok(())
}

pub(super) fn restore(
    file: &mut std::fs::File,
    entry: Option<&BackupEntry>,
    view: RegistryView,
    machine: bool,
    startup: Option<&rbu_core::quarantine::StartupBackupRef>,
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
    let parsed = parse_reg_text(&text)?;
    if let Some(backup) = startup {
        validate_startup(&parsed, backup, view, machine)?;
    }
    let mut tx = RestoreTransaction::new()?;
    let mut seen = false;
    for line in parsed {
        match line {
            ParsedLine::Section(section) => {
                let key = destination(&section, entry, view, machine, startup.is_some())?;
                tx.open(&key)?;
                seen = true;
            }
            ParsedLine::Value { name, kind, bytes } => {
                tx.insert_missing(&name, kind, &bytes)?;
            }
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
    assert!(destination(r"HKEY_CURRENT_USER\Software\Demo", None, view, false, false).is_ok());
    for name in [
        r"HKEY_LOCAL_MACHINE\Software\Demo",
        r"-HKEY_CURRENT_USER\Software\Demo",
        r"HKEY_USERS\Demo",
    ] {
        assert!(destination(name, None, view, false, false).is_err());
    }
    assert!(destination(r"HKEY_CURRENT_USER\Software\Demo", None, view, true, false).is_err());
    assert!(value("-").is_err());

    let run64 = r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\Run";
    assert!(destination(run64, None, RegistryView::Native64, true, true).is_ok());
    assert!(destination(run64, None, RegistryView::Native32, true, true).is_ok());
    let physical32 =
        r"HKEY_LOCAL_MACHINE\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    assert!(destination(physical32, None, RegistryView::Native32, true, true).is_ok());
    for bad in [
        r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\Run\Evil",
        r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\RunOnce\Evil",
        r"HKEY_LOCAL_MACHINE\Software\Other",
        r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run",
    ] {
        assert!(
            destination(bad, None, RegistryView::Native64, true, true).is_err(),
            "{bad}"
        );
    }
    assert!(destination(
        r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\RunOnce",
        None,
        RegistryView::Native64,
        false,
        true
    )
    .is_ok());
}

#[cfg(test)]
fn utf16_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(test)]
fn parsed_values(text: &str) -> Vec<(String, u32, Vec<u8>)> {
    parse_reg_text(text)
        .unwrap()
        .into_iter()
        .filter_map(|line| match line {
            ParsedLine::Value { name, kind, bytes } => Some((name, kind, bytes)),
            ParsedLine::Section(_) => None,
        })
        .collect()
}

#[test]
fn f10_accepts_windows_export_syntax_and_rejects_unsupported_forms() {
    let text = [
        "Windows Registry Editor Version 5.00",
        "",
        r#"; comment"#,
        r#"[HKEY_CURRENT_USER\Software\Demo]"#,
        r#""LongName" = hex(2):\"#,
        r#"  41,00,42,00,\"#,
        "  00,00",
        r#""Binary"=hex:01,02,\"#,
        "  03,\\",
        "  04",
        r#""QWord" = qword:0102030405060708"#,
        r#""QWordHex"=hex(b):08,07,06,05,04,03,02,01"#,
        r#""Dword" = dword:0000002A"#,
        r#""Upper" = DWORD:0000000A"#,
        r#""Text" = "spaced value""#,
        r#"@ = "default text""#,
        r#""Empty"=hex:"#,
    ]
    .join("\r\n");
    let values = parsed_values(&text);
    let find = |name: &str| {
        values
            .iter()
            .find(|(value, _, _)| value == name)
            .unwrap_or_else(|| panic!("missing {name:?} in {values:?}"))
    };
    assert_eq!(
        find("LongName"),
        &(
            "LongName".into(),
            2,
            vec![0x41, 0x00, 0x42, 0x00, 0x00, 0x00]
        )
    );
    assert_eq!(find("Binary"), &("Binary".into(), 3, vec![1, 2, 3, 4]));
    let qword_bytes = vec![8, 7, 6, 5, 4, 3, 2, 1];
    assert_eq!(find("QWord"), &("QWord".into(), 11, qword_bytes.clone()));
    assert_eq!(find("QWordHex"), &("QWordHex".into(), 11, qword_bytes));
    assert_eq!(find("Dword"), &("Dword".into(), 4, vec![0x2a, 0, 0, 0]));
    assert_eq!(find("Upper"), &("Upper".into(), 4, vec![10, 0, 0, 0]));
    assert_eq!(
        find("Text"),
        &("Text".into(), 1, utf16_bytes("spaced value"))
    );
    assert_eq!(find(""), &(String::new(), 1, utf16_bytes("default text")));
    assert_eq!(find("Empty"), &("Empty".into(), 3, Vec::new()));

    for (line, needle) in [
        (r#""Bad"=hex(b):01,02"#, "QWORD"),
        (r#""Bad"=qword:1234"#, "QWORD"),
        (r#""Bad"=-"#, "deletion"),
        (r#""Bad"=float:01"#, "Unsupported registry type"),
        (r#""Bad"=hex(zz):01"#, "Unsupported registry type"),
        (r#""Bad"=hex(2):\"#, "Truncated"),
        (r#""Bad"=hex:01,02,\"#, "Truncated"),
    ] {
        let text = format!(
            "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Demo]\r\n{line}\r\n"
        );
        let error = parse_reg_text(&text).unwrap_err();
        assert!(error.contains(needle), "{line}: {error}");
    }
}

#[test]
fn f11_unsupported_line_leaves_isolated_registry_key_untouched() {
    use crate::registry::{read_raw_value, Win32Registry, Win32RegistryWriter};
    use rbu_core::ports::{RegistryReader, RegistryWriter};

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = format!(r"Software\RBU-Audit-Test-{}-{nonce}", std::process::id());
    let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, path.clone());
    let writer = Win32RegistryWriter::new();
    let _ = writer.delete_tree(&key);
    let text = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\{path}]\r\n\"Before\"=\"ok\"\r\n\"Bad\"=hex(b):01,02\r\n"
    );
    let mut data = vec![0xff, 0xfe];
    for unit in text.encode_utf16() {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    let temp = tempfile::tempdir().unwrap();
    let file_path = temp.path().join("partial.reg");
    std::fs::write(&file_path, data).unwrap();
    let mut file = std::fs::File::open(&file_path).unwrap();
    let error = restore(&mut file, None, RegistryView::Native64, false, None).unwrap_err();
    assert!(error.contains("QWORD"), "{error}");
    let existed = Win32Registry::new().key_exists(&key).unwrap();
    let before =
        read_raw_value(RegistryHive::Hkcu, RegistryView::Native64, &path, "Before").unwrap();
    let _ = writer.delete_tree(&key);
    assert!(!existed, "parse refusal must not create the registry key");
    assert!(
        before.is_none(),
        "parse refusal must not write earlier values"
    );
}

#[test]
fn v27_matches_non_ascii_registry_case_and_rejects_sibling_prefix() {
    let entry = BackupEntry {
        hive: RegistryHive::Hkcu,
        view: RegistryView::Native64,
        key: r"Software\Приложение".into(),
        file: "001.reg".into(),
        note: String::new(),
        bytes: 0,
        sha256: String::new(),
    };

    let same_lower = destination(
        r"HKEY_CURRENT_USER\Software\приложение",
        Some(&entry),
        RegistryView::Native64,
        false,
        false,
    )
    .expect("Cyrillic lowercase must match manifest key");
    assert_eq!(same_lower.path, r"Software\Приложение");

    let child_upper = destination(
        r"HKEY_CURRENT_USER\SOFTWARE\ПРИЛОЖЕНИЕ\Подключ",
        Some(&entry),
        RegistryView::Native64,
        false,
        false,
    )
    .expect("Cyrillic uppercase parent with child must match manifest key");
    assert_eq!(child_upper.path, r"Software\Приложение\Подключ");

    for sibling in [
        r"HKEY_CURRENT_USER\Software\Приложение2",
        r"HKEY_CURRENT_USER\Software\приложение_extra",
        r"HKEY_CURRENT_USER\Software\Приложени",
    ] {
        assert!(
            destination(sibling, Some(&entry), RegistryView::Native64, false, false).is_err(),
            "sibling with shared prefix must be rejected: {sibling}"
        );
    }

    let wow32_entry = BackupEntry {
        hive: RegistryHive::Hklm,
        view: RegistryView::Native32,
        key: r"Software\Приложение".into(),
        file: "002.reg".into(),
        note: String::new(),
        bytes: 0,
        sha256: String::new(),
    };
    let wow32_match = destination(
        r"HKEY_LOCAL_MACHINE\Software\Wow6432Node\приложение\Параметры",
        Some(&wow32_entry),
        RegistryView::Native32,
        true,
        false,
    )
    .expect("Native32 WOW6432Node Cyrillic match must preserve logical key");
    assert_eq!(wow32_match.view, RegistryView::Native32);
    assert_eq!(wow32_match.path, r"Software\Приложение\Параметры");
}

#[test]
fn v04_binds_startup_to_original_key_view_state_and_value() {
    use rbu_core::quarantine::{BackupFileDigest, StartupBackupKind, StartupBackupRef};
    let location = r"HKLM32\Software\Microsoft\Windows\CurrentVersion\Run";
    let header = |enabled| {
        rbu_core::update::sha256_bytes(
            format!("Name: Demo\nLocation: {location}\nSource: Run\nEnabled: {enabled}\n")
                .as_bytes(),
        )
    };
    let mut backup = StartupBackupRef {
        id: "test".into(),
        rel_path: "startup/test".into(),
        source: StartupBackupKind::RegistryRun,
        location: location.into(),
        name: "Demo".into(),
        original_path: None,
        registry_view: Some(32),
        files: vec![BackupFileDigest {
            file: "entry.txt".into(),
            bytes: 0,
            sha256: header(true),
        }],
        restored: false,
    };
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let disabled = r"Software\RBU\Startup\Disabled\Run";
    let check = |backup: &StartupBackupRef, path: &str, name: &str, view| {
        let text = format!("Windows Registry Editor Version 5.00\r\n\r\n[HKEY_LOCAL_MACHINE\\{path}]\r\n\"{name}\"=\"x\"\r\n");
        let lines = parse_reg_text(&text).unwrap();
        validate_startup(&lines, backup, view, true).is_ok()
    };
    let x86 = RegistryView::Native32;
    assert!(check(&backup, run, "Demo", x86));
    let extra = format!("Windows Registry Editor Version 5.00\r\n[HKEY_LOCAL_MACHINE\\{run}]\r\n\"Demo\"=\"x\"\r\n[HKEY_LOCAL_MACHINE\\{run}Once]\r\n");
    assert!(validate_startup(&parse_reg_text(&extra).unwrap(), &backup, x86, true).is_err());
    assert!(!check(&backup, run, "Other", x86));
    assert!(!check(&backup, run, "Demo", RegistryView::Native64));
    assert!(!check(&backup, &format!("{run}Once"), "Demo", x86));
    assert!(!check(&backup, disabled, "Demo", x86));
    backup.files[0].sha256 = header(false);
    assert!(check(&backup, disabled, "Demo", x86));
    assert!(!check(&backup, run, "Demo", x86));
}
