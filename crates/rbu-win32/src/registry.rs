//! Registry access with explicit 32/64-bit views.

use rbu_core::ports::{
    RegistryError, RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryView,
    RegistryWriter,
};
use rbu_core::providers::registry::is_hidden_uninstall_entry;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
};
use windows::Win32::Storage::FileSystem::DELETE;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW,
    RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_CREATE_SUB_KEY, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_READ,
    KEY_SET_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_NONE, REG_OPTION_NON_VOLATILE,
    REG_SAM_FLAGS, REG_VALUE_TYPE,
};

use crate::error::registry_error;

/// Registry adapter backed by the Win32 registry API.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32Registry;

impl Win32Registry {
    pub fn new() -> Self {
        Self
    }

    /// Lightweight hidden-entry probe: opens the key once and reads only the
    /// three values that can mark an Uninstall entry hidden.
    pub(crate) fn is_hidden_uninstall_key(&self, key: &RegistryKey) -> bool {
        let Ok(hkey) = open_key(key) else {
            return false;
        };
        let mut values = Vec::with_capacity(3);
        for name in ["SystemComponent", "ParentKeyName", "ReleaseType"] {
            let Ok(Some(raw)) = read_raw_value_from(hkey.0, name) else {
                continue;
            };
            values.push(RegistryValue::from_raw(name, raw.kind.0, &raw.bytes));
        }
        is_hidden_uninstall_entry(&values)
    }
}

impl RegistryReader for Win32Registry {
    fn last_write_date(&self, key: &RegistryKey) -> Option<time::Date> {
        let handle = open_key(key).ok()?;
        let mut stamp = windows::Win32::Foundation::FILETIME::default();
        // SAFETY: handle stays open and stamp is writable for the call.
        unsafe {
            windows::Win32::System::Registry::RegQueryInfoKeyW(
                handle.0,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(&mut stamp),
            )
            .ok()
            .ok()?;
        }
        crate::local_date_from_filetime(
            (i64::from(stamp.dwHighDateTime) << 32) | i64::from(stamp.dwLowDateTime),
        )
    }

    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        let hkey = open_key(key)?;
        let mut names = Vec::new();
        let mut buffer = vec![0u16; 512];
        let mut index = 0u32;

        loop {
            let mut length = buffer.len() as u32;
            // SAFETY: `buffer` is valid for `length` UTF-16 elements. The optional
            // class and timestamp pointers are null, which the API permits.
            let result = unsafe {
                RegEnumKeyExW(
                    hkey.0,
                    index,
                    Some(PWSTR(buffer.as_mut_ptr())),
                    &mut length,
                    None,
                    None,
                    None,
                    None,
                )
            };

            match result {
                ERROR_SUCCESS => {
                    let length = (length as usize).min(buffer.len());
                    names.push(String::from_utf16_lossy(&buffer[..length]));
                    index += 1;
                }
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA if buffer.len() < 32_768 => {
                    buffer.resize(buffer.len() * 2, 0);
                }
                other => return Err(registry_error(other)),
            }
        }

        Ok(names)
    }

    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        let hkey = open_key(key)?;
        let mut values = Vec::new();
        let mut name_buf = vec![0u16; 256];
        let mut data_buf = vec![0u8; 512];
        let mut index = 0u32;

        loop {
            let mut name_length = name_buf.len() as u32;
            let mut value_type = REG_NONE;
            let mut data_length = data_buf.len() as u32;
            // SAFETY: `name_buf` and `data_buf` are valid for `name_length` UTF-16
            // units and `data_length` bytes respectively.
            let result = unsafe {
                RegEnumValueW(
                    hkey.0,
                    index,
                    Some(PWSTR(name_buf.as_mut_ptr())),
                    &mut name_length,
                    None,
                    Some(&mut value_type.0),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_length),
                )
            };

            match result {
                ERROR_SUCCESS => {
                    let name_length = (name_length as usize).min(name_buf.len());
                    let name = String::from_utf16_lossy(&name_buf[..name_length]);
                    let len = (data_length as usize).min(data_buf.len());
                    values.push(RegistryValue::from_raw(
                        name,
                        value_type.0,
                        &data_buf[..len],
                    ));
                    index += 1;
                }
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA => {
                    if (data_length as usize) > data_buf.len() {
                        data_buf.resize(data_length as usize, 0);
                    } else if name_buf.len() < 32_768 {
                        name_buf.resize(name_buf.len() * 2, 0);
                    } else {
                        return Err(registry_error(result));
                    }
                }
                other => return Err(registry_error(other)),
            }
        }

        Ok(values)
    }

    fn string_value(&self, key: &RegistryKey, name: &str) -> Option<String> {
        let handle = open_key(key).ok()?;
        let value = read_raw_value_from(handle.0, name).ok()??;
        RegistryValue::from_raw(name, value.kind.0, &value.bytes)
            .as_str()
            .map(str::to_owned)
    }

    fn try_string_value(
        &self,
        key: &RegistryKey,
        name: &str,
    ) -> Result<Option<String>, RegistryError> {
        let handle = match open_key(key) {
            Ok(handle) => handle,
            Err(error) if error.code == 2 || error.code == 3 => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(value) = read_raw_value_from(handle.0, name)? else {
            return Ok(None);
        };
        Ok(RegistryValue::from_raw(name, value.kind.0, &value.bytes)
            .as_str()
            .map(str::to_owned))
    }

    fn key_exists(&self, key: &RegistryKey) -> Result<bool, RegistryError> {
        match open_key(key) {
            Ok(_) => Ok(true),
            Err(error) if error.code == 2 || error.code == 3 => Ok(false),
            Err(error) => Err(error),
        }
    }
}

fn hive_handle(hive: RegistryHive) -> HKEY {
    match hive {
        RegistryHive::Hklm => HKEY_LOCAL_MACHINE,
        RegistryHive::Hkcu => HKEY_CURRENT_USER,
    }
}

fn view_flags(view: RegistryView) -> windows::Win32::System::Registry::REG_SAM_FLAGS {
    match view {
        RegistryView::Native64 => KEY_WOW64_64KEY,
        RegistryView::Native32 => KEY_WOW64_32KEY,
    }
}

fn open_key(key: &RegistryKey) -> Result<OwnedHkey, RegistryError> {
    open_key_with_access(key, KEY_READ)
}

fn open_key_with_access(
    key: &RegistryKey,
    access: REG_SAM_FLAGS,
) -> Result<OwnedHkey, RegistryError> {
    let path = to_wide(&key.path);
    let mut hkey = HKEY::default();
    // SAFETY: `path` is null-terminated for the duration of the call and `hkey`
    // is a valid out pointer. The view is always explicit, never process-default.
    let result = unsafe {
        RegOpenKeyExW(
            hive_handle(key.hive),
            PCWSTR(path.as_ptr()),
            None,
            access | view_flags(key.view),
            &mut hkey,
        )
    };

    if result != ERROR_SUCCESS {
        return Err(registry_error(result));
    }

    Ok(OwnedHkey(hkey))
}

/// Registry adapter that can delete a key tree after a backup exists.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32RegistryWriter;

impl Win32RegistryWriter {
    pub fn new() -> Self {
        Self
    }
}

/// Access rights needed on the key whose tree `RegDeleteTreeW` removes.
///
/// `RegDeleteTreeW` deletes the target's values before its subkeys, and
/// deleting a value requires `KEY_SET_VALUE` on the key that owns it. Without
/// that right a populated key fails with `ERROR_ACCESS_DENIED` (5).
fn delete_tree_access() -> REG_SAM_FLAGS {
    REG_SAM_FLAGS(DELETE.0) | KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE | KEY_SET_VALUE
}

/// Access rights needed on the parent handle passed to `RegDeleteKeyExW`.
///
/// The API opens the named child itself with `DELETE`; the parent handle is
/// only there to address it, so it needs no delete right of its own. Asking
/// for `DELETE` on the parent needlessly fails when the caller may delete the
/// child but not the container.
fn delete_key_parent_access() -> REG_SAM_FLAGS {
    KEY_QUERY_VALUE
}

impl RegistryWriter for Win32RegistryWriter {
    fn delete_tree(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        if !rbu_core::safety::registry_tree_removal_allowed(key.hive, &key.path) {
            return Err(RegistryError::new(
                -1,
                "Refusing to delete a shared, protected, or malformed registry key",
            ));
        }
        let (parent_path, leaf) = split_key_path(&key.path)
            .ok_or_else(|| RegistryError::new(-1, "refusing to delete a registry hive root"))?;
        let target = open_key_with_access(key, delete_tree_access())?;
        // SAFETY: `target` is an open key handle carrying DELETE, KEY_SET_VALUE,
        // KEY_ENUMERATE_SUB_KEYS and KEY_QUERY_VALUE. A null subkey pointer means
        // the opened key itself; its values and subkeys are deleted while the
        // handle remains valid.
        let result = unsafe { RegDeleteTreeW(target.0, PCWSTR::null()) };
        if result != ERROR_SUCCESS {
            return Err(registry_error(result));
        }
        drop(target);
        delete_leaf(key, parent_path, leaf)
    }

    fn delete_empty_key(&self, key: &RegistryKey) -> Result<(), RegistryError> {
        if !rbu_core::safety::empty_key_removal_allowed(&key.path) {
            return Err(RegistryError::new(
                -1,
                "Refusing to delete a shared or protected registry key",
            ));
        }
        let (parent, leaf) =
            split_key_path(&key.path).ok_or_else(|| RegistryError::new(-1, "Invalid key"))?;
        let reader = Win32Registry::new();
        let handle = open_key(key)?;
        let parent = open_key_with_access(
            &RegistryKey::new(key.hive, key.view, parent),
            delete_key_parent_access(),
        )?;
        let leaf = to_wide(leaf);
        let (mut children, mut values) = (0, 0);
        // SAFETY: both out parameters belong to this call. Query both counts
        // on the same live handle, including the unnamed default value.
        let status = unsafe {
            windows::Win32::System::Registry::RegQueryInfoKeyW(
                handle.0,
                None,
                None,
                None,
                Some(&mut children),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(registry_error(status));
        }
        if children != 0 || values != 0 {
            return Err(RegistryError::new(-1, "Registry key is no longer empty"));
        }
        // RegDeleteKeyExW fails while any handle to the child is still open.
        drop(handle);
        // SAFETY: only the reviewed direct child is addressed. No recursion: a
        // subkey created after the count check makes this call fail.
        // shortcut: a value added between the count check and this call is
        // deleted with the key; registry deletion has no atomic empty check.
        let status = unsafe {
            RegDeleteKeyExW(
                parent.0,
                PCWSTR(leaf.as_ptr()),
                view_flags(key.view).0,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(registry_error(status));
        }
        if reader.key_exists(key)? {
            return Err(RegistryError::new(-1, "Registry key is still present"));
        }
        Ok(())
    }

    fn delete_matching_value(
        &self,
        key: &RegistryKey,
        value: &RegistryValue,
    ) -> Result<(), RegistryError> {
        if value.name.is_empty() || value.name.chars().any(char::is_control) {
            return Err(RegistryError::new(-1, "Invalid registry value name"));
        }
        let handle = open_key_with_access(key, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        let raw = read_raw_value_from(handle.0, &value.name)?
            .ok_or_else(|| RegistryError::new(-1, "Value is gone"))?;
        if raw.kind.0 != value.raw_type || raw.bytes != value.raw_bytes {
            return Err(RegistryError::new(-1, "Registration changed"));
        }
        let name = to_wide(&value.name);
        // SAFETY: the exact value was checked on this handle. The name stays live.
        let result = unsafe { RegDeleteValueW(handle.0, PCWSTR(name.as_ptr())) };
        if result != ERROR_SUCCESS {
            return Err(registry_error(result));
        }
        if read_raw_value_from(handle.0, &value.name)?.is_some() {
            return Err(RegistryError::new(-1, "Registry value is still present"));
        }
        Ok(())
    }
}

fn delete_leaf(key: &RegistryKey, parent_path: &str, leaf: &str) -> Result<(), RegistryError> {
    let parent = RegistryKey::new(key.hive, key.view, parent_path);
    let parent = open_key_with_access(&parent, delete_key_parent_access())?;
    let leaf = to_wide(leaf);
    // SAFETY: `parent` is an open ancestor handle, `leaf` is a
    // null-terminated direct child name, and the explicit view is passed so
    // 32/64-bit redirection matches the handle used above. `RegDeleteKeyExW`
    // opens that child itself with DELETE, so the parent handle's rights do
    // not take part in the deletion.
    let result = unsafe {
        RegDeleteKeyExW(
            parent.0,
            PCWSTR(leaf.as_ptr()),
            view_flags(key.view).0,
            None,
        )
    };
    if result != ERROR_SUCCESS {
        return Err(registry_error(result));
    }
    Ok(())
}

fn split_key_path(path: &str) -> Option<(&str, &str)> {
    path.rsplit_once('\\')
        .filter(|(parent, leaf)| !parent.is_empty() && !leaf.is_empty())
}

/// Raw registry value bytes, kept undecoded so startup entries can be moved
/// between keys without changing their type or data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawRegistryValue {
    pub kind: REG_VALUE_TYPE,
    pub bytes: Vec<u8>,
}

pub(crate) fn read_raw_value(
    hive: RegistryHive,
    view: RegistryView,
    path: &str,
    name: &str,
) -> Result<Option<RawRegistryValue>, RegistryError> {
    let key = RegistryKey::new(hive, view, path);
    match open_key(&key) {
        Ok(hkey) => read_raw_value_from(hkey.0, name),
        Err(error) if error.code == 2 || error.code == 3 => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_raw_value_from(hkey: HKEY, name: &str) -> Result<Option<RawRegistryValue>, RegistryError> {
    let name_wide = to_wide(name);
    let mut value_type = REG_NONE;
    let mut size = 0u32;

    // SAFETY: `name_wide` is null-terminated for the call. Asking for the type
    // and size first is the documented two-call pattern for registry data.
    let result = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_wide.as_ptr()),
            None,
            Some(&mut value_type as *mut REG_VALUE_TYPE),
            None,
            Some(&mut size as *mut u32),
        )
    };

    if result == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if result != ERROR_SUCCESS {
        return Err(registry_error(result));
    }

    const MAX_REGISTRY_VALUE_BYTES: usize = 16 * 1024 * 1024;
    const MAX_QUERY_ATTEMPTS: usize = 8;
    if size as usize > MAX_REGISTRY_VALUE_BYTES {
        return Err(RegistryError::new(
            13,
            format!("registry value exceeds {MAX_REGISTRY_VALUE_BYTES} byte limit"),
        ));
    }
    let mut data = vec![0u8; size as usize];
    let mut attempts = 0usize;
    loop {
        let mut read = data.len() as u32;
        let buffer = if data.is_empty() {
            None
        } else {
            Some(data.as_mut_ptr())
        };
        // SAFETY: when present, `data` has `read` writable bytes; when absent the
        // API is queried for the required size. `name_wide` stays alive for the
        // call and the out pointers are valid. If the value grows between calls,
        // the reported size is used to grow the buffer before retrying.
        let result = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name_wide.as_ptr()),
                None,
                Some(&mut value_type as *mut REG_VALUE_TYPE),
                buffer,
                Some(&mut read as *mut u32),
            )
        };

        match result {
            ERROR_SUCCESS if read as usize > data.len() => {
                if read as usize > MAX_REGISTRY_VALUE_BYTES {
                    return Err(RegistryError::new(
                        13,
                        format!("registry value exceeds {MAX_REGISTRY_VALUE_BYTES} byte limit"),
                    ));
                }
                attempts += 1;
                if attempts >= MAX_QUERY_ATTEMPTS {
                    return Err(RegistryError::new(
                        234,
                        "registry value kept growing across retries",
                    ));
                }
                data.resize(read as usize, 0);
            }
            ERROR_SUCCESS => {
                data.truncate(read as usize);
                break;
            }
            ERROR_MORE_DATA if read as usize > data.len() => {
                if read as usize > MAX_REGISTRY_VALUE_BYTES {
                    return Err(RegistryError::new(
                        13,
                        format!("registry value exceeds {MAX_REGISTRY_VALUE_BYTES} byte limit"),
                    ));
                }
                attempts += 1;
                if attempts >= MAX_QUERY_ATTEMPTS {
                    return Err(RegistryError::new(
                        234,
                        "registry value kept growing across retries",
                    ));
                }
                data.resize(read as usize, 0);
            }
            ERROR_FILE_NOT_FOUND => return Ok(None),
            other => return Err(registry_error(other)),
        }
    }

    Ok(Some(RawRegistryValue {
        kind: value_type,
        bytes: data,
    }))
}

pub(crate) fn write_raw_value(
    hive: RegistryHive,
    view: RegistryView,
    path: &str,
    name: &str,
    kind: REG_VALUE_TYPE,
    bytes: &[u8],
) -> Result<(), RegistryError> {
    let path_wide = to_wide(path);
    let mut hkey = HKEY::default();
    // SAFETY: `path_wide` is null-terminated and `hkey` is a valid out pointer.
    // The explicit view matches the caller's source key.
    let result = unsafe {
        RegCreateKeyExW(
            hive_handle(hive),
            PCWSTR(path_wide.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_CREATE_SUB_KEY | view_flags(view),
            None,
            &mut hkey,
            None,
        )
    };
    if result != ERROR_SUCCESS {
        return Err(registry_error(result));
    }
    let key = OwnedHkey(hkey);

    let name_wide = to_wide(name);
    // SAFETY: `key` is open for writing, `name_wide` is null-terminated, and
    // `bytes` stays alive for the duration of the call.
    let result =
        unsafe { RegSetValueExW(key.0, PCWSTR(name_wide.as_ptr()), None, kind, Some(bytes)) };
    if result != ERROR_SUCCESS {
        return Err(registry_error(result));
    }
    Ok(())
}

pub(crate) fn delete_raw_value(
    hive: RegistryHive,
    view: RegistryView,
    path: &str,
    name: &str,
) -> Result<(), RegistryError> {
    let key = RegistryKey::new(hive, view, path);
    let hkey = match open_key_with_access(&key, KEY_SET_VALUE) {
        Ok(hkey) => hkey,
        Err(error) if error.code == 2 || error.code == 3 => return Ok(()),
        Err(error) => return Err(error),
    };

    let name_wide = to_wide(name);
    // SAFETY: `hkey` is open for KEY_SET_VALUE and `name_wide` is a
    // null-terminated value name owned by this call.
    let result = unsafe { RegDeleteValueW(hkey.0, PCWSTR(name_wide.as_ptr())) };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if result != ERROR_SUCCESS {
        return Err(registry_error(result));
    }
    Ok(())
}

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

struct OwnedHkey(HKEY);

impl Drop for OwnedHkey {
    fn drop(&mut self) {
        // SAFETY: this handle was returned by `RegOpenKeyExW` or
        // `RegCreateKeyExW` after checking `ERROR_SUCCESS` and is owned by this
        // guard, so it is closed exactly once and is never used afterwards.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

// Keep comparison and insertion in the same transaction. On any failure,
// closing the uncommitted transaction rolls back every change in this file.
pub(crate) struct RestoreTransaction {
    key: Option<OwnedHkey>,
    transaction: std::os::windows::io::OwnedHandle,
}

impl RestoreTransaction {
    pub(crate) fn new() -> Result<Self, String> {
        use std::os::windows::io::FromRawHandle;
        use windows::Win32::Storage::FileSystem::CreateTransaction;
        // SAFETY: all optional arguments are null. The new handle is owned
        // exclusively by this object and closed by OwnedHandle.
        let transaction = unsafe {
            let h = CreateTransaction(
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                0,
                0,
                60000,
                PCWSTR::null(),
            )
            .map_err(|e| e.to_string())?;
            std::os::windows::io::OwnedHandle::from_raw_handle(h.0)
        };
        Ok(Self {
            key: None,
            transaction,
        })
    }

    fn handle(&self) -> windows::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        windows::Win32::Foundation::HANDLE(self.transaction.as_raw_handle())
    }

    pub(crate) fn open(&mut self, key: &RegistryKey) -> Result<(), String> {
        use windows::Win32::System::Registry::RegCreateKeyTransactedW;
        let path = to_wide(&key.path);
        let mut h = HKEY::default();
        // SAFETY: the UTF-16 path and transaction outlive the call. The
        // output becomes an owned registry handle only after success.
        let rc = unsafe {
            RegCreateKeyTransactedW(
                hive_handle(key.hive),
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE | view_flags(key.view),
                None,
                &mut h,
                None,
                self.handle(),
                None,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(registry_error(rc).to_string());
        }
        self.key = Some(OwnedHkey(h));
        Ok(())
    }

    pub(crate) fn insert_missing(&self, name: &str, kind: u32, bytes: &[u8]) -> Result<(), String> {
        let h = self.key.as_ref().ok_or("Value before registry section")?.0;
        if let Some(current) = read_raw_value_from(h, name).map_err(|e| e.to_string())? {
            if current.kind.0 == kind && current.bytes == bytes {
                return Ok(());
            }
            return Err(format!(
                "Registry conflict: preserved existing value {name:?}. No changes from this file."
            ));
        }
        let name = to_wide(name);
        // SAFETY: h belongs to this transaction, both buffers are live and
        // the name is NUL-terminated.
        let rc = unsafe {
            RegSetValueExW(
                h,
                PCWSTR(name.as_ptr()),
                None,
                REG_VALUE_TYPE(kind),
                Some(bytes),
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(registry_error(rc).to_string());
        }
        Ok(())
    }

    pub(crate) fn commit(mut self) -> Result<(), String> {
        self.key = None;
        // SAFETY: self owns the transaction until this call returns.
        unsafe { windows::Win32::Storage::FileSystem::CommitTransaction(self.handle()) }
            .map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_DWORD, REG_SZ};

    #[test]
    fn splits_only_direct_child_paths() {
        assert_eq!(
            split_key_path(r"Software\Microsoft\Uninstall\App"),
            Some((r"Software\Microsoft\Uninstall", "App"))
        );
        assert_eq!(split_key_path("Software"), None);
        assert_eq!(split_key_path(r"Software\"), None);
        assert_eq!(split_key_path(""), None);
    }

    #[test]
    fn writer_refuses_to_delete_a_hive_root() {
        let writer = Win32RegistryWriter::new();
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, "");
        assert!(writer.delete_tree(&key).is_err());
    }

    #[test]
    fn empty_key_delete_refuses_shared_roots_without_touching_the_host() {
        let writer = Win32RegistryWriter::new();
        for path in [
            r"Software",
            r"Software\Microsoft",
            r"Software\RegisteredApplications",
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations",
        ] {
            let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, path);
            assert!(
                writer.delete_empty_key(&key).is_err(),
                "{path} must be refused"
            );
        }
    }

    #[test]
    #[ignore = "reads the live host registry; run explicitly on Windows"]
    fn reads_real_registry_value() {
        let reader = Win32Registry::new();
        let key = RegistryKey::new(
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        );
        let values = reader.values(&key).expect("read CurrentVersion");
        assert!(values.iter().any(|value| value.name == "ProductName"));
    }

    #[test]
    fn delete_tree_mask_covers_values_and_subkeys() {
        let access = delete_tree_access().0;
        assert_eq!(access & DELETE.0, DELETE.0, "delete_tree needs DELETE");
        assert_eq!(
            access & KEY_SET_VALUE.0,
            KEY_SET_VALUE.0,
            "RegDeleteTreeW removes values, which needs KEY_SET_VALUE"
        );
        assert_eq!(access & KEY_ENUMERATE_SUB_KEYS.0, KEY_ENUMERATE_SUB_KEYS.0);
        assert_eq!(access & KEY_QUERY_VALUE.0, KEY_QUERY_VALUE.0);
    }

    #[test]
    fn delete_key_parent_handle_does_not_request_delete() {
        let access = delete_key_parent_access().0;
        assert_eq!(access, KEY_QUERY_VALUE.0);
        assert_eq!(
            access & DELETE.0,
            0,
            "RegDeleteKeyExW opens the child itself; the parent must not ask for DELETE"
        );
    }

    /// Regression: `RegDeleteTreeW` failed with `ERROR_ACCESS_DENIED` (5) on a
    /// key holding values when the handle lacked `KEY_SET_VALUE`, so dead-key
    /// removal aborted after a successful backup. Uses a scratch key in the
    /// current user's hive and removes everything it creates.
    #[test]
    #[ignore = "mutates the host registry; run explicitly in an isolated environment"]
    fn delete_tree_removes_a_populated_key_with_values_and_a_subkey() {
        let writer = Win32RegistryWriter::new();
        let reader = Win32Registry::new();
        let unique = format!(
            "rbu-win32-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        );
        let root = RegistryKey::new(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            format!(r"Software\{unique}"),
        );
        let key = root.child("Leaf");
        let nested = key.child("Nested");

        // The leaf and root appear as a side effect of creating their values.
        write_raw_value(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            &key.path,
            "Ghost",
            REG_SZ,
            &utf16_bytes("Ghost App"),
        )
        .expect("seed a value on the leaf key");
        write_raw_value(
            RegistryHive::Hkcu,
            RegistryView::Native64,
            &nested.path,
            "Flag",
            REG_DWORD,
            &7u32.to_le_bytes(),
        )
        .expect("seed a value on the nested key");
        assert!(reader.key_exists(&key).expect("probe leaf"));
        assert!(reader.key_exists(&nested).expect("probe nested"));

        let deleted = writer.delete_tree(&key);
        // Remove the scratch root even when the delete above failed, so a
        // regression cannot leave test keys behind.
        let _ = writer.delete_tree(&root);
        deleted.expect("delete_tree must remove a populated key");

        assert!(!reader.key_exists(&key).expect("probe removed leaf"));
        assert!(!reader.key_exists(&nested).expect("probe removed nested"));
        assert!(!reader.key_exists(&root).expect("probe removed root"));
    }

    fn utf16_bytes(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for unit in text.encode_utf16().chain(std::iter::once(0)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }
}
