//! Open Regedit at a registry key through its LastKey setting.

use std::process::Command;

use bcu_core::{RegistryHive, RegistryKey, RegistryView};
use windows::Win32::System::Registry::REG_SZ;

use crate::error::Win32Error;
use crate::registry::write_raw_value;

/// Write the key to Regedit's LastKey value and launch `regedit.exe -m`.
pub fn open_regedit_at(key: &RegistryKey) -> Result<(), Win32Error> {
    let path = last_key_path(key);
    let mut data = Vec::with_capacity(path.len() * 2 + 2);
    for unit in path.encode_utf16().chain(std::iter::once(0)) {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    write_raw_value(
        RegistryHive::Hkcu,
        RegistryView::Native64,
        r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit",
        "LastKey",
        REG_SZ,
        &data,
    )
    .map_err(|error| Win32Error::Windows {
        code: error.code,
        message: error.message,
    })?;

    Command::new("regedit.exe")
        .arg("-m")
        .spawn()
        .map(|_| ())
        .map_err(Win32Error::from)
}

fn last_key_path(key: &RegistryKey) -> String {
    let root = match key.hive {
        RegistryHive::Hklm => "HKEY_LOCAL_MACHINE",
        RegistryHive::Hkcu => "HKEY_CURRENT_USER",
    };
    let path = key.path.trim_start_matches('\\');
    let path = if key.view == RegistryView::Native32 {
        let lower = path.to_ascii_lowercase();
        if lower.starts_with(r"software\") && !lower.starts_with(r"software\wow6432node\") {
            format!(r"Software\WOW6432Node\{}", &path[r"Software\".len()..])
        } else {
            path.to_owned()
        }
    } else {
        path.to_owned()
    };
    format!("Computer\\{root}\\{path}")
}

#[cfg(test)]
mod tests {
    use super::last_key_path;
    use bcu_core::{RegistryHive, RegistryKey, RegistryView};

    #[test]
    fn builds_full_last_key_path() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SOFTWARE\Vendor\App",
        );
        assert_eq!(
            last_key_path(&key),
            r"Computer\HKEY_LOCAL_MACHINE\SOFTWARE\Vendor\App"
        );
    }

    #[test]
    fn includes_wow6432node_for_32_bit_views() {
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"SOFTWARE\Vendor\App",
        );
        assert_eq!(
            last_key_path(&key),
            r"Computer\HKEY_LOCAL_MACHINE\Software\WOW6432Node\Vendor\App"
        );
    }
}
