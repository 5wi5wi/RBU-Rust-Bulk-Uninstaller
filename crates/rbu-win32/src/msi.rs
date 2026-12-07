//! MSI product enumeration through the Windows Installer API.

use std::path::PathBuf;

use crate::registry::Win32Registry;
use rbu_core::error::ProviderError;
use rbu_core::ports::{
    MsiProduct, MsiProductSource, RegistryHive, RegistryKey, RegistryReader, RegistryView,
};
use rbu_core::util::parse_install_date;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::ApplicationInstallationAndServicing::{
    MsiEnumProductsExW, MsiGetProductInfoExW, MSIINSTALLCONTEXT, MSIINSTALLCONTEXT_ALL,
};

/// MSI adapter backed by `MsiEnumProductsExW`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32MsiProducts;

impl Win32MsiProducts {
    pub fn new() -> Self {
        Self
    }
}

impl MsiProductSource for Win32MsiProducts {
    fn products(&self) -> Result<Vec<MsiProduct>, ProviderError> {
        let registry = Win32Registry::new();
        let mut products = Vec::new();
        let mut index = 0u32;

        loop {
            let mut product_code = [0u16; 39];
            let mut context = MSIINSTALLCONTEXT::default();
            let mut sid = vec![0u16; 256];
            let mut sid_length = sid.len() as u32;

            // SAFETY: output buffers are correctly sized for the documented
            // limits, and null input filters mean "all visible products".
            let result = unsafe {
                MsiEnumProductsExW(
                    PCWSTR::null(),
                    PCWSTR::null(),
                    MSIINSTALLCONTEXT_ALL.0 as u32,
                    index,
                    Some(&mut product_code),
                    Some(&mut context as *mut MSIINSTALLCONTEXT),
                    Some(PWSTR(sid.as_mut_ptr())),
                    Some(&mut sid_length as *mut u32),
                )
            };

            if result == ERROR_NO_MORE_ITEMS.0 {
                break;
            }
            if result != ERROR_SUCCESS.0 {
                return Err(ProviderError::new(
                    "msi",
                    format!("MsiEnumProductsExW failed with {result}"),
                ));
            }

            index += 1;
            let code = wide_until_nul(&product_code);
            if code.is_empty() {
                continue;
            }
            let sid = String::from_utf16_lossy(&sid[..sid_length.min(sid.len() as u32) as usize]);
            let sid = sid.trim_end_matches('\0');

            products.push(read_product(&code, sid, context, &registry));
        }

        Ok(products)
    }
}

fn read_product(
    product_code: &str,
    user_sid: &str,
    context: MSIINSTALLCONTEXT,
    registry: &Win32Registry,
) -> MsiProduct {
    let name = product_info(product_code, user_sid, context, w!("InstalledProductName"))
        .or_else(|| product_info(product_code, user_sid, context, w!("ProductName")));
    let publisher = product_info(product_code, user_sid, context, w!("Publisher"));
    let version = product_info(product_code, user_sid, context, w!("VersionString"));
    let install_location = product_info(product_code, user_sid, context, w!("InstallLocation"))
        .map(|location| location.trim().trim_matches('"').to_string())
        .filter(|location| !location.is_empty())
        .map(PathBuf::from);
    let install_date = product_info(product_code, user_sid, context, w!("InstallDate"))
        .and_then(|date| parse_install_date(&date));

    MsiProduct {
        product_code: product_code.to_string(),
        name: name.clone(),
        publisher,
        version,
        install_location,
        install_date,
        is_system_component: name.is_none() || is_hidden_system_component(product_code, registry),
    }
}

fn is_hidden_system_component(product_code: &str, registry: &Win32Registry) -> bool {
    let path = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{product_code}");
    for hive in [RegistryHive::Hklm, RegistryHive::Hkcu] {
        for view in [RegistryView::Native64, RegistryView::Native32] {
            let key = RegistryKey::new(hive, view, path.clone());
            let Ok(values) = registry.values(&key) else {
                continue;
            };
            if values.iter().any(|value| {
                value.name.eq_ignore_ascii_case("SystemComponent") && value.as_u64() == Some(1)
            }) {
                return true;
            }
        }
    }
    false
}

fn product_info(
    product_code: &str,
    user_sid: &str,
    context: MSIINSTALLCONTEXT,
    property: PCWSTR,
) -> Option<String> {
    let code = to_wide(product_code);
    let sid = (!user_sid.is_empty()).then(|| to_wide(user_sid));
    let sid = sid
        .as_ref()
        .map_or(PCWSTR::null(), |sid| PCWSTR(sid.as_ptr()));
    let mut length = 0u32;

    // SAFETY: input strings are null-terminated for the call; a null value
    // buffer asks for the required length. Machine-context products have no
    // SID, which the API requires as a null pointer rather than an empty string.
    let result = unsafe {
        MsiGetProductInfoExW(
            PCWSTR(code.as_ptr()),
            sid,
            context,
            property,
            None,
            Some(&mut length as *mut u32),
        )
    };

    if result != ERROR_MORE_DATA.0 && result != ERROR_SUCCESS.0 {
        return None;
    }

    let mut capacity = length.max(1) + 1;
    for _ in 0..2 {
        let mut value = vec![0u16; capacity as usize];
        let mut written = capacity;
        // SAFETY: `value` has `capacity` writable UTF-16 elements, matching the
        // size passed in `written`.
        let result = unsafe {
            MsiGetProductInfoExW(
                PCWSTR(code.as_ptr()),
                sid,
                context,
                property,
                Some(PWSTR(value.as_mut_ptr())),
                Some(&mut written as *mut u32),
            )
        };

        if result == ERROR_MORE_DATA.0 {
            capacity = written + 1;
            continue;
        }
        if result != ERROR_SUCCESS.0 {
            return None;
        }

        let value = String::from_utf16_lossy(&value[..written.min(capacity) as usize]);
        let value = value.trim_end_matches('\0').trim();
        return (!value.is_empty()).then(|| value.to_string());
    }

    None
}

fn wide_until_nul(buffer: &[u16]) -> String {
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
