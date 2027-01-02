//! Run and RunOnce startup entries stored in the registry.

use rbu_core::ports::{
    RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryView,
    RegistryWriter,
};
use rbu_core::{
    junk::ScanWarningReason, StartupEntry, StartupError, StartupFailure, StartupListing,
    StartupScope, StartupSource,
};

use crate::registry::{
    delete_raw_value, read_raw_value, write_raw_value, RawRegistryValue, Win32Registry,
    Win32RegistryWriter,
};

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct RegistryStartup;

impl RegistryStartup {
    pub(super) fn new() -> Self {
        Self
    }

    pub(super) fn entries(&self) -> StartupListing {
        let registry = Win32Registry::new();
        let mut listing = StartupListing::default();

        for location in locations() {
            let key = RegistryKey::new(location.hive, location.view, location.key_path);
            match registry.values(&key) {
                Ok(values) => {
                    for value in values {
                        let command = value.as_str().unwrap_or_default().to_string();
                        listing.entries.push(StartupEntry::new(
                            value.name,
                            command,
                            location.source,
                            location.scope,
                            true,
                            location.label,
                        ));
                    }
                }
                Err(error) if missing_key(&error) => {}
                Err(error) => listing.failures.push(StartupFailure::warning(
                    location.source,
                    location.scope,
                    location.label,
                    registry_failure_reason(&error),
                    format!("{}: {}", location.label, error.message),
                )),
            }

            let quarantine = RegistryKey::new(
                location.hive,
                location.view,
                quarantine_path(location.source),
            );
            match registry.values(&quarantine) {
                Ok(values) => {
                    for value in values {
                        let command = value.as_str().unwrap_or_default().to_string();
                        listing.entries.push(StartupEntry::new(
                            value.name,
                            command,
                            location.source,
                            location.scope,
                            false,
                            location.label,
                        ));
                    }
                }
                Err(error) if missing_key(&error) => {}
                Err(error) => listing.failures.push(StartupFailure::warning(
                    location.source,
                    location.scope,
                    format!("{} quarantine", location.label),
                    registry_failure_reason(&error),
                    format!("{} quarantine: {}", location.label, error.message),
                )),
            }
        }

        listing
    }

    pub(super) fn set_enabled(
        &self,
        entry: &StartupEntry,
        enabled: bool,
    ) -> Result<(), StartupError> {
        let location = location_for(entry).ok_or_else(|| {
            StartupError::new(
                -1,
                format!("unknown registry startup location: {}", entry.location),
            )
        })?;
        move_value(
            &location,
            &entry.name,
            enabled,
            |view, path| read_raw_value(location.hive, view, path, &entry.name),
            |view, path, raw| {
                write_raw_value(location.hive, view, path, &entry.name, raw.kind, &raw.bytes)
            },
            |view, path| delete_raw_value(location.hive, view, path, &entry.name),
        )
    }

    pub(super) fn validate(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        matching_raw(entry).map(|_| ())
    }

    /// Capture the current value into `dir/entry.reg` without deleting it.
    pub(super) fn capture(
        &self,
        entry: &StartupEntry,
        dir: &std::path::Path,
    ) -> Result<(), StartupError> {
        let (location, raw) = matching_raw(entry)?;
        let path = if entry.enabled {
            location.key_path
        } else {
            quarantine_path(entry.source)
        };
        let hive = match location.hive {
            RegistryHive::Hklm => "HKEY_LOCAL_MACHINE",
            RegistryHive::Hkcu => "HKEY_CURRENT_USER",
        };
        let view = match location.view {
            RegistryView::Native32 => 32,
            RegistryView::Native64 => 64,
        };
        let name = entry.name.replace('\\', "\\\\").replace('"', "\\\"");
        let bytes = raw
            .bytes
            .chunks(24)
            .map(|chunk| {
                chunk
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join(",\\\r\n  ");
        let text = format!(
            "Windows Registry Editor Version 5.00\r\n\r\n; Restore with reg import entry.reg /reg:{view}\r\n[{hive}\\{path}]\r\n\"{name}\"=hex({:x}):{bytes}\r\n",
            raw.kind.0
        );
        super::backup::save_to(
            dir,
            entry,
            "entry.reg",
            super::backup::utf16(&text).as_slice(),
        )
        .map_err(|err| StartupError::new(0, format!("Startup backup failed: {err}")))
    }

    pub(super) fn delete(
        &self,
        entry: &StartupEntry,
        backup_root: &std::path::Path,
    ) -> Result<(), StartupError> {
        let (location, raw) = matching_raw(entry)?;
        let path = if entry.enabled {
            location.key_path
        } else {
            quarantine_path(entry.source)
        };
        let hive = match location.hive {
            RegistryHive::Hklm => "HKEY_LOCAL_MACHINE",
            RegistryHive::Hkcu => "HKEY_CURRENT_USER",
        };
        let view = match location.view {
            RegistryView::Native32 => 32,
            RegistryView::Native64 => 64,
        };
        let name = entry.name.replace('\\', "\\\\").replace('"', "\\\"");
        let bytes = raw
            .bytes
            .chunks(24)
            .map(|chunk| {
                chunk
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join(",\\\r\n  ");
        let text = format!("Windows Registry Editor Version 5.00\r\n\r\n; Restore with reg import entry.reg /reg:{view}\r\n[{hive}\\{path}]\r\n\"{name}\"=hex({:x}):{bytes}\r\n",raw.kind.0);
        super::backup::save(
            backup_root,
            entry,
            "entry.reg",
            super::backup::utf16(&text).as_slice(),
        )
        .map_err(|err| StartupError::new(0, format!("Startup backup failed: {err}")))?;
        // Re-read and delete on the same key handle so the value must still
        // match the backed-up raw type and bytes at the point of removal.
        let value = RegistryValue::from_raw(entry.name.clone(), raw.kind.0, &raw.bytes);
        let key = RegistryKey::new(location.hive, location.view, path);
        Win32RegistryWriter::new()
            .delete_matching_value(&key, &value)
            .map_err(startup_error)?;
        if read_raw_value(location.hive, location.view, path, &entry.name)
            .map_err(startup_error)?
            .is_some()
        {
            return Err(StartupError::new(
                0,
                "Windows still reports this startup value.",
            ));
        }
        Ok(())
    }
}

fn matching_raw(entry: &StartupEntry) -> Result<(Location, RawRegistryValue), StartupError> {
    let location = location_for(entry).ok_or_else(|| {
        StartupError::new(
            -1,
            format!("unknown registry startup location: {}", entry.location),
        )
    })?;
    let path = if entry.enabled {
        location.key_path
    } else {
        quarantine_path(entry.source)
    };
    let raw = read_raw_value(location.hive, location.view, path, &entry.name)
        .map_err(startup_error)?
        .ok_or_else(|| StartupError::new(0, "Startup value no longer exists."))?;
    let value = RegistryValue::from_raw("", raw.kind.0, &raw.bytes);
    if value.as_str() != Some(entry.command.as_str()) || entry.name.chars().any(char::is_control) {
        return Err(StartupError::new(
            0,
            "Startup value changed or cannot be backed up. Rescan before removing it.",
        ));
    }
    Ok((location, raw))
}

fn registry_failure_reason(error: &RegistryError) -> ScanWarningReason {
    if error.is_access_denied() {
        ScanWarningReason::AccessDenied
    } else {
        ScanWarningReason::IoError
    }
}

#[derive(Clone, Copy)]
struct Location {
    hive: RegistryHive,
    view: RegistryView,
    key_path: &'static str,
    source: StartupSource,
    scope: StartupScope,
    label: &'static str,
}

const RUN_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_ONCE_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";

fn locations() -> [Location; 6] {
    [
        Location {
            hive: RegistryHive::Hklm,
            view: RegistryView::Native64,
            key_path: RUN_PATH,
            source: StartupSource::Run,
            scope: StartupScope::Machine,
            label: r"HKLM64\Software\Microsoft\Windows\CurrentVersion\Run",
        },
        Location {
            hive: RegistryHive::Hklm,
            view: RegistryView::Native64,
            key_path: RUN_ONCE_PATH,
            source: StartupSource::RunOnce,
            scope: StartupScope::Machine,
            label: r"HKLM64\Software\Microsoft\Windows\CurrentVersion\RunOnce",
        },
        Location {
            hive: RegistryHive::Hklm,
            view: RegistryView::Native32,
            key_path: RUN_PATH,
            source: StartupSource::Run,
            scope: StartupScope::Machine,
            label: r"HKLM32\Software\Microsoft\Windows\CurrentVersion\Run",
        },
        Location {
            hive: RegistryHive::Hklm,
            view: RegistryView::Native32,
            key_path: RUN_ONCE_PATH,
            source: StartupSource::RunOnce,
            scope: StartupScope::Machine,
            label: r"HKLM32\Software\Microsoft\Windows\CurrentVersion\RunOnce",
        },
        Location {
            hive: RegistryHive::Hkcu,
            view: RegistryView::Native64,
            key_path: RUN_PATH,
            source: StartupSource::Run,
            scope: StartupScope::User,
            label: r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
        },
        Location {
            hive: RegistryHive::Hkcu,
            view: RegistryView::Native64,
            key_path: RUN_ONCE_PATH,
            source: StartupSource::RunOnce,
            scope: StartupScope::User,
            label: r"HKCU64\Software\Microsoft\Windows\CurrentVersion\RunOnce",
        },
    ]
}

/// The manifest label identifies the original Run/RunOnce registration even
/// when disabled. Its verified entry.txt digest also binds the enabled bit.
pub(crate) fn expected_startup_key(
    backup: &rbu_core::quarantine::StartupBackupRef,
) -> Result<RegistryKey, String> {
    let loc = locations()
        .into_iter()
        .find(|l| l.label == backup.location)
        .ok_or("Unknown registry startup location")?;
    let info = backup
        .files
        .iter()
        .find(|f| f.file == "entry.txt")
        .ok_or("Missing startup metadata")?;
    let enabled = [true, false]
        .into_iter()
        .find(|enabled| {
            let header = super::backup::entry_header(&backup.name, loc.label, loc.source, *enabled);
            rbu_core::update::sha256_bytes(header.as_bytes()) == info.sha256
        })
        .ok_or("Startup metadata differs from manifest")?;
    let path = if enabled {
        loc.key_path
    } else {
        quarantine_path(loc.source)
    };
    Ok(RegistryKey::new(loc.hive, loc.view, path))
}

fn location_for(entry: &StartupEntry) -> Option<Location> {
    locations()
        .into_iter()
        .find(|location| location.label == entry.location && location.source == entry.source)
}

fn quarantine_path(source: StartupSource) -> &'static str {
    match source {
        StartupSource::RunOnce => r"Software\RBU\Startup\Disabled\RunOnce",
        _ => r"Software\RBU\Startup\Disabled\Run",
    }
}

/// Retry a partially completed move only if both type and bytes still match.
fn move_value(
    location: &Location,
    name: &str,
    enabled: bool,
    read: impl Fn(RegistryView, &str) -> Result<Option<RawRegistryValue>, RegistryError>,
    write: impl Fn(RegistryView, &str, &RawRegistryValue) -> Result<(), RegistryError>,
    delete: impl Fn(RegistryView, &str) -> Result<(), RegistryError>,
) -> Result<(), StartupError> {
    let active = location.key_path;
    let disabled = quarantine_path(location.source);
    let (src, dst) = if enabled {
        (disabled, active)
    } else {
        (active, disabled)
    };
    let view = location.view;
    let raw = read(view, src)
        .map_err(startup_error)?
        .ok_or_else(|| StartupError::new(2, format!("Startup source missing: {name}. Rescan.")))?;
    let created = match read(view, dst).map_err(startup_error)? {
        None => {
            write(view, dst, &raw).map_err(startup_error)?;
            true
        }
        Some(existing) if existing == raw => false,
        Some(_) => {
            return Err(StartupError::new(
                183,
                format!(
                    "Startup conflict for {name}: destination differs. Both entries preserved."
                ),
            ))
        }
    };
    let unchanged = |path: &str| read(view, path).is_ok_and(|v| v.as_ref() == Some(&raw));
    let state = |path: &str| match read(view, path) {
        Ok(None) => "absent".to_owned(),
        Ok(Some(v)) if v == raw => "present (original)".to_owned(),
        Ok(Some(_)) => "present (changed)".to_owned(),
        Err(e) => format!("unknown ({}: {})", e.code, e.message),
    };
    let conflict = |code, details: String| {
        StartupError::new(code,format!(
        "Startup conflict for {name} at {}. {details}. Enabled: {}. Quarantine: {}. Rescan before retrying.",
        location.label,state(active),state(disabled)))
    };
    if !unchanged(src) || !unchanged(dst) {
        return Err(conflict(183, "Could not verify both values".into()));
    }
    if let Err(error) = delete(view, src) {
        let rollback = if created && unchanged(src) && unchanged(dst) {
            match delete(view, dst) {
                Ok(()) => "rollback succeeded".to_owned(),
                Err(e) => format!("rollback failed ({}: {})", e.code, e.message),
            }
        } else {
            "rollback skipped to preserve pre-existing or changed data".to_owned()
        };
        return Err(conflict(
            error.code,
            format!(
                "Source deletion failed ({}: {}). {rollback}",
                error.code, error.message
            ),
        ));
    }
    Ok(())
}

fn missing_key(error: &RegistryError) -> bool {
    error.code == 2 || error.code == 3
}

fn startup_error(error: RegistryError) -> StartupError {
    StartupError::new(error.code, error.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_locations_are_unique_and_stable() {
        let locations = locations();
        assert_eq!(locations.len(), 6);
        for (index, left) in locations.iter().enumerate() {
            for right in &locations[index + 1..] {
                assert_ne!(left.label, right.label);
            }
        }
    }

    #[test]
    fn finds_location_by_entry_label() {
        let entry = StartupEntry::new(
            "Example",
            "example.exe",
            StartupSource::Run,
            StartupScope::Machine,
            true,
            r"HKLM64\Software\Microsoft\Windows\CurrentVersion\Run",
        );
        let location = location_for(&entry).expect("location");
        assert_eq!(location.hive, RegistryHive::Hklm);
        assert_eq!(location.view, RegistryView::Native64);
    }

    #[test]
    fn quarantine_paths_are_separate() {
        assert_ne!(
            quarantine_path(StartupSource::Run),
            quarantine_path(StartupSource::RunOnce)
        );
    }

    #[test]
    fn double_failure_reports_both_views_and_retry_preserves_raw_data() {
        use std::cell::{Cell, RefCell};
        use windows::Win32::System::Registry::REG_EXPAND_SZ;
        for location in locations() {
            for enabled in [false, true] {
                let active = location.key_path;
                let quarantine = quarantine_path(location.source);
                let (src, dst) = if enabled {
                    (quarantine, active)
                } else {
                    (active, quarantine)
                };
                let raw = RawRegistryValue {
                    kind: REG_EXPAND_SZ,
                    bytes: vec![37, 0, 65, 0, 37, 0, 0, 0, 0, 0],
                };
                let data = RefCell::new(std::collections::HashMap::from([(
                    src.to_string(),
                    raw.clone(),
                )]));
                let fail = Cell::new(true);
                let run = || {
                    move_value(
                        &location,
                        "app",
                        enabled,
                        |view, path| {
                            assert_eq!(view, location.view);
                            Ok(data.borrow().get(path).cloned())
                        },
                        |view, path, v| {
                            assert_eq!(view, location.view);
                            assert!(data
                                .borrow_mut()
                                .insert(path.to_owned(), v.clone())
                                .is_none());
                            Ok(())
                        },
                        |view, path| {
                            assert_eq!(view, location.view);
                            if fail.get() {
                                return Err(if path == src {
                                    RegistryError::new(5, "source denied")
                                } else {
                                    RegistryError::new(32, "rollback locked")
                                });
                            }
                            data.borrow_mut().remove(path);
                            Ok(())
                        },
                    )
                };
                let error = run().unwrap_err();
                for text in [
                    "source denied",
                    "rollback locked",
                    "Enabled: present",
                    "Quarantine: present",
                ] {
                    assert!(error.message.contains(text));
                }
                assert_eq!(data.borrow().len(), 2);
                fail.set(false);
                data.borrow_mut().get_mut(dst).unwrap().bytes.push(1);
                assert_eq!(run().unwrap_err().code, 183);
                assert_eq!(data.borrow()[src], raw);
                data.borrow_mut().get_mut(dst).unwrap().bytes.pop();
                run().unwrap();
                assert_eq!(data.borrow().len(), 1);
                assert_eq!(data.borrow()[dst], raw);
            }
        }
    }
}
