//! Authenticode verification with an in-memory result cache.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rbu_core::model::CertificateStatus;
use rbu_core::ports::SignatureVerifier;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HWND, TRUST_E_NOSIGNATURE};
use windows::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE,
    WTD_REVOKE_NONE, WTD_STATEACTION_IGNORE, WTD_UI_NONE,
};

/// WinVerifyTrust-backed verifier.
#[derive(Debug, Default)]
pub struct Win32SignatureVerifier {
    cache: Mutex<HashMap<PathBuf, CertificateStatus>>,
}

impl Win32SignatureVerifier {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SignatureVerifier for Win32SignatureVerifier {
    fn verify(&self, path: &Path) -> CertificateStatus {
        if !path.is_file() {
            return CertificateStatus::Unchecked;
        }

        if let Ok(cache) = self.cache.lock() {
            if let Some(status) = cache.get(path) {
                return *status;
            }
        }

        let status = verify_file(path);
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(path.to_path_buf(), status);
        }
        status
    }
}

fn verify_file(path: &Path) -> CertificateStatus {
    let path_wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path_wide.as_ptr()),
        hFile: HANDLE(std::ptr::null_mut()),
        pgKnownSubject: std::ptr::null_mut(),
    };

    let mut trust_data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: &mut file_info,
        },
        dwStateAction: WTD_STATEACTION_IGNORE,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };

    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: the file path stays alive for the call, `trust_data` points at a
    // valid WINTRUST_FILE_INFO, and no UI or state handle is requested.
    let status = unsafe {
        WinVerifyTrust(
            HWND(std::ptr::null_mut()),
            &mut action,
            &mut trust_data as *mut _ as *mut c_void,
        )
    };

    classify(status)
}

fn classify(status: i32) -> CertificateStatus {
    if status == 0 {
        CertificateStatus::Valid
    } else if status as u32 == TRUST_E_NOSIGNATURE.0 as u32 {
        CertificateStatus::Unsigned
    } else {
        CertificateStatus::Invalid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_trust_statuses() {
        assert_eq!(classify(0), CertificateStatus::Valid);
        assert_eq!(classify(TRUST_E_NOSIGNATURE.0), CertificateStatus::Unsigned);
        assert_eq!(classify(0x8009_6010u32 as i32), CertificateStatus::Invalid);
    }

    #[test]
    fn missing_file_is_unchecked_and_is_not_cached_as_invalid() {
        let verifier = Win32SignatureVerifier::new();
        assert_eq!(
            verifier.verify(Path::new(r"C:\does-not-exist-rbu\missing.exe")),
            CertificateStatus::Unchecked
        );
    }
}
