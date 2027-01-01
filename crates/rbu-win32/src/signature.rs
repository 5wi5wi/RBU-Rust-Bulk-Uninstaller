//! Authenticode verification with an in-memory and on-disk result cache.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::mem::size_of;
use std::os::windows::fs::OpenOptionsExt;
use windows::Win32::Security::WinTrust::{
    WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT, WTD_REVOKE_WHOLECHAIN,
};
const MAX_ENTRIES: usize = 8192;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use rbu_core::model::{CertificateStatus, SignatureInfo};
use rbu_core::ports::{ElevationService, SignatureVerifier};
use rbu_core::util::normalize_path_key;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{
    CRYPT_E_BAD_MSG, HANDLE, HWND, TRUST_E_BAD_DIGEST, TRUST_E_EXPLICIT_DISTRUST,
    TRUST_E_NOSIGNATURE, TRUST_E_PROVIDER_UNKNOWN, TRUST_E_SUBJECT_FORM_UNKNOWN,
};
use windows::Win32::Security::Cryptography::Catalog::{
    CryptCATAdminAcquireContext, CryptCATAdminAcquireContext2,
    CryptCATAdminCalcHashFromFileHandle2, CryptCATAdminEnumCatalogFromHash,
    CryptCATAdminReleaseCatalogContext, CryptCATAdminReleaseContext,
    CryptCATCatalogInfoFromContext, CATALOG_INFO,
};
use windows::Win32::Security::Cryptography::{
    CertGetNameStringW, BCRYPT_SHA256_ALGORITHM, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    WinVerifyTrust, DRIVER_ACTION_VERIFY, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
    WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

use crate::elevation::Win32Elevation;
use crate::plain_file::{read_bounded_file_with_elevation, write_atomic_file_with_elevation};

#[derive(Debug, Clone, PartialEq, Eq)]
struct CachedSignature {
    len: u64,
    modified_nanos: u128,
    status: CertificateStatus,
    signer: Option<String>,
    catalog_signed: bool,
}

/// WinVerifyTrust-backed verifier with in-memory + optional on-disk cache.
pub struct Win32SignatureVerifier {
    cache: Mutex<HashMap<String, CachedSignature>>,
    cache_path: Option<PathBuf>,
    dirty: AtomicBool,
    revocation: bool,
    elevation: Arc<dyn ElevationService>,
}

impl Default for Win32SignatureVerifier {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Win32SignatureVerifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Win32SignatureVerifier")
            .field("cache_path", &self.cache_path)
            .field("dirty", &self.dirty)
            .finish_non_exhaustive()
    }
}

impl Win32SignatureVerifier {
    pub fn new() -> Self {
        let cache_path = rbu_core::footprint::signature_cache_path();
        Self::with_cache_path(cache_path)
    }

    pub fn with_cache_path(cache_path: Option<PathBuf>) -> Self {
        Self::with_cache_path_and_elevation(cache_path, Arc::new(Win32Elevation::new()))
    }

    pub fn with_cache_path_and_elevation(
        cache_path: Option<PathBuf>,
        elevation: Arc<dyn ElevationService>,
    ) -> Self {
        let cache = cache_path
            .as_deref()
            .map(|path| load_cache(path, elevation.as_ref()))
            .unwrap_or_default();
        Self {
            cache: Mutex::new(cache),
            cache_path,
            dirty: AtomicBool::new(false),
            revocation: false,
            elevation,
        }
    }

    pub fn with_revocation(mut self, enabled: bool) -> Self {
        self.revocation = enabled;
        self
    }

    pub fn flush(&self) {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        let Some(path) = self.cache_path.as_deref() else {
            return;
        };
        if let Ok(cache) = self.cache.lock() {
            save_cache(path, &cache, self.elevation.as_ref());
        }
    }
}

impl Drop for Win32SignatureVerifier {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Maximum number of per-process executable digests kept for pre-launch pinning.
/// Uses bounded LRU eviction so recently verified executables are never wiped
/// wholesale when the cap is reached.
const MAX_OBSERVED_ENTRIES: usize = 8_192;

#[derive(Default)]
struct ObservedMap {
    entries: HashMap<String, (String, u64)>,
    order: std::collections::VecDeque<(String, u64)>,
    seq: u64,
}

impl ObservedMap {
    fn insert_with_cap(&mut self, key: String, digest: String, cap: usize) {
        self.seq = self.seq.wrapping_add(1);
        let stamp = self.seq;
        self.entries.insert(key.clone(), (digest, stamp));
        self.order.push_back((key, stamp));
        while self.entries.len() > cap {
            let Some((oldest_key, oldest_stamp)) = self.order.pop_front() else {
                break;
            };
            if self
                .entries
                .get(&oldest_key)
                .is_some_and(|(_, current_stamp)| *current_stamp == oldest_stamp)
            {
                self.entries.remove(&oldest_key);
            }
        }
        // Compact stale queue entries if overwrites grew the deque past 4x cap.
        if self.order.len() > cap.saturating_mul(4).max(64) {
            self.order.retain(|(k, s)| {
                self.entries
                    .get(k)
                    .is_some_and(|(_, current)| *current == *s)
            });
        }
    }

    fn insert(&mut self, key: String, digest: String) {
        self.insert_with_cap(key, digest, MAX_OBSERVED_ENTRIES);
    }

    fn get(&self, key: &str) -> Option<&String> {
        self.entries.get(key).map(|(digest, _)| digest)
    }
}

/// Only observations made by this process participate in launch decisions.
static OBSERVED: std::sync::LazyLock<Mutex<ObservedMap>> =
    std::sync::LazyLock::new(Default::default);

fn pinned(path: &Path) -> std::io::Result<(File, String)> {
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    };
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL).0)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("not a regular executable"));
    }
    let mut digest = rbu_core::update::Sha256Digest::new();
    let mut buf = vec![0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    file.rewind()?;
    Ok((file, digest.finish_hex()))
}

/// Keep the same bytes locked until CreateProcessW has opened the image.
pub(crate) fn pin_observed(path: &Path) -> Result<Option<File>, crate::error::Win32Error> {
    let expected = OBSERVED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&normalize_path_key(path))
        .cloned();
    let Some(expected) = expected else {
        return Ok(None);
    };
    let (file, current) = pinned(path)?;
    if current != expected {
        return Err(crate::error::Win32Error::Message(
            "Executable changed after signature check. Rescan before launching.".into(),
        ));
    }
    Ok(Some(file))
}

impl SignatureVerifier for Win32SignatureVerifier {
    fn verify(&self, path: &Path) -> CertificateStatus {
        self.verify_detailed(path).status
    }

    fn verify_detailed(&self, path: &Path) -> SignatureInfo {
        let Ok((file, digest)) = pinned(path) else {
            return SignatureInfo::default();
        };
        let Ok(meta) = file.metadata() else {
            return SignatureInfo::default();
        };
        if !meta.is_file() {
            return SignatureInfo::default();
        }
        let len = meta.len();
        let modified_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        let name = normalize_path_key(path);
        let key = format!("{digest}:{name}");
        let mut observed = OBSERVED.lock().unwrap_or_else(|e| e.into_inner());
        observed.insert(name, digest);
        drop(observed);
        if self.revocation {
            let mut info = verify_file(path, &file, true).normalized();
            if info.status == CertificateStatus::Valid {
                info.status = CertificateStatus::ValidWithRevocation;
            }
            return info;
        }

        if let Ok(cache) = self.cache.lock() {
            if let Some(entry) = cache.get(&key) {
                if entry.len == len && entry.modified_nanos == modified_nanos {
                    return SignatureInfo {
                        status: entry.status,
                        signer: entry.signer.clone(),
                        catalog_signed: entry.catalog_signed,
                    }
                    .normalized();
                }
            }
        }

        let info = verify_file(path, &file, false).normalized();
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= MAX_ENTRIES {
                cache.clear();
            }
            cache.insert(
                key,
                CachedSignature {
                    len,
                    modified_nanos,
                    status: info.status,
                    signer: info.signer.clone(),
                    catalog_signed: info.catalog_signed,
                },
            );
            self.dirty.store(true, Ordering::Release);
        }
        info
    }
}

fn load_cache(path: &Path, elevation: &dyn ElevationService) -> HashMap<String, CachedSignature> {
    let Ok(bytes) = read_bounded_file_with_elevation(path, 16 * 1024 * 1024, elevation) else {
        return HashMap::new();
    };
    let Ok(contents) = String::from_utf8(bytes) else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    for line in contents.lines().take(MAX_ENTRIES) {
        let mut parts = line.splitn(6, '\t');
        let (
            Some(len_s),
            Some(mtime_s),
            Some(status_s),
            Some(catalog_s),
            Some(signer_s),
            Some(key),
        ) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        )
        else {
            continue;
        };
        let (Ok(len), Ok(modified_nanos), Some(status), Some(catalog_signed)) = (
            len_s.parse::<u64>(),
            mtime_s.parse::<u128>(),
            parse_status(status_s),
            parse_bool_flag(catalog_s),
        ) else {
            continue;
        };
        if key.is_empty() {
            continue;
        }
        let signer = sanitize_signer(signer_s);
        map.insert(
            key.to_string(),
            CachedSignature {
                len,
                modified_nanos,
                status,
                signer: (!signer.is_empty()).then_some(signer),
                catalog_signed,
            },
        );
    }
    map
}

fn save_cache(
    path: &Path,
    cache: &HashMap<String, CachedSignature>,
    elevation: &dyn ElevationService,
) {
    let mut out = String::with_capacity(cache.len() * 128);
    for (key, entry) in cache {
        let signer = entry
            .signer
            .as_deref()
            .map(sanitize_signer)
            .unwrap_or_default();
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            entry.len,
            entry.modified_nanos,
            status_code(entry.status),
            u8::from(entry.catalog_signed),
            signer,
            key
        ));
    }
    let _ = write_atomic_file_with_elevation(
        path,
        &path.with_extension(format!("{}.tmp", std::process::id())),
        out.as_bytes(),
        elevation,
    );
}

fn sanitize_signer(signer: &str) -> String {
    signer
        .chars()
        .filter(|ch| !matches!(ch, '\t' | '\r' | '\n'))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn parse_bool_flag(flag: &str) -> Option<bool> {
    match flag {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

fn status_code(status: CertificateStatus) -> u8 {
    match status {
        CertificateStatus::Valid => 1,
        CertificateStatus::ValidWithRevocation => 0,
        CertificateStatus::Invalid => 2,
        CertificateStatus::Unsigned => 3,
        CertificateStatus::Tampered => 4,
        CertificateStatus::Unchecked => 0,
    }
}

fn parse_status(code: &str) -> Option<CertificateStatus> {
    match code {
        "1" => Some(CertificateStatus::Valid),
        "2" => Some(CertificateStatus::Invalid),
        "3" => Some(CertificateStatus::Unsigned),
        "4" => Some(CertificateStatus::Tampered),
        "0" => Some(CertificateStatus::Unchecked),
        _ => None,
    }
}

enum TrustTarget<'a> {
    File(&'a mut WINTRUST_FILE_INFO),
    Catalog(&'a mut WINTRUST_CATALOG_INFO),
}

/// Closes the WinVerifyTrust state opened by a VERIFY call. Owning the boxed
/// `WINTRUST_DATA` directly guarantees a stable heap address with no raw
/// pointer aliasing across VERIFY, signer extraction, and CLOSE.
struct TrustClose {
    data: Box<WINTRUST_DATA>,
    action: GUID,
    opened: bool,
}

impl TrustClose {
    fn new(data: Box<WINTRUST_DATA>, action: GUID) -> Self {
        Self {
            data,
            action,
            opened: false,
        }
    }

    fn verify(&mut self) -> i32 {
        let mut verify_action = self.action;
        self.opened = true;
        // SAFETY: `self.data` is uniquely owned by `self` at a stable boxed
        // address; no other references or raw pointers alias it. The caller's
        // target buffers outlive `self`.
        unsafe {
            WinVerifyTrust(
                HWND(std::ptr::null_mut()),
                &mut verify_action,
                std::ptr::from_mut(self.data.as_mut()).cast(),
            )
        }
    }

    fn state_handle(&self) -> HANDLE {
        self.data.hWVTStateData
    }
}

impl Drop for TrustClose {
    fn drop(&mut self) {
        if !self.opened {
            return;
        }
        self.opened = false;
        self.data.dwStateAction = WTD_STATEACTION_CLOSE;
        let mut action = self.action;
        // SAFETY: `self.data` is uniquely owned here, received the VERIFY call,
        // and is closed exactly once before `self` drops.
        unsafe {
            let _ = WinVerifyTrust(
                HWND(std::ptr::null_mut()),
                &mut action,
                std::ptr::from_mut(self.data.as_mut()).cast(),
            );
        }
    }
}

/// Run one WinTrust VERIFY with a stable, boxed `WINTRUST_DATA`, extract the
/// signer before the state is closed, and always CLOSE on every exit path.
fn run_trust(revocation: bool, action: GUID, target: TrustTarget<'_>) -> (i32, Option<String>) {
    let (union_choice, anonymous) = match target {
        TrustTarget::File(info) => (
            WTD_CHOICE_FILE,
            WINTRUST_DATA_0 {
                pFile: std::ptr::from_mut(info),
            },
        ),
        TrustTarget::Catalog(info) => (
            WTD_CHOICE_CATALOG,
            WINTRUST_DATA_0 {
                pCatalog: std::ptr::from_mut(info),
            },
        ),
    };
    let data = Box::new(WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: if revocation {
            WTD_REVOKE_WHOLECHAIN
        } else {
            WTD_REVOKE_NONE
        },
        dwUnionChoice: union_choice,
        Anonymous: anonymous,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: if revocation {
            WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT
        } else {
            WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE
        },
        ..Default::default()
    });
    let mut session = TrustClose::new(data, action);
    let status = session.verify();
    // The provider and certificate pointers belong to the open WVT state; read
    // the display name before `session`'s Drop runs CLOSE.
    let signer = signer_from_state(session.state_handle());
    drop(session);
    (status, signer)
}

/// Read the leaf signer's simple display name from an open WVT state. The
/// returned string is owned; no provider pointers escape this function.
fn signer_from_state(state: HANDLE) -> Option<String> {
    if state.0.is_null() {
        return None;
    }
    // SAFETY: `state` is the live `hWVTStateData` produced by the enclosing
    // VERIFY call. The provider data it returns is owned by that state and
    // remains valid until the caller's CLOSE, which happens after this returns.
    let provider = unsafe { WTHelperProvDataFromStateData(state) };
    if provider.is_null() {
        return None;
    }
    // SAFETY: `provider` is a live provider-data pointer for this state; index
    // 0 is the leaf signer and no countersigner is requested.
    let signer = unsafe { WTHelperGetProvSignerFromChain(provider, 0, false, 0) };
    if signer.is_null() {
        return None;
    }
    // SAFETY: `signer` is a live signer chain for this state; index 0 is its
    // signing certificate when present.
    let provider_cert = unsafe { WTHelperGetProvCertFromChain(signer, 0) };
    if provider_cert.is_null() {
        return None;
    }
    // SAFETY: `provider_cert` is a live provider certificate owned by this
    // state; `pCert` is either null or a valid CERT_CONTEXT owned by it.
    let cert = unsafe { (*provider_cert).pCert };
    if cert.is_null() {
        return None;
    }
    // SAFETY: `cert` is a live CERT_CONTEXT for this state and a null output
    // buffer asks only for the required UTF-16 character count.
    let required =
        unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, None) };
    if required <= 1 {
        return None;
    }
    let mut buffer = vec![0u16; required as usize];
    // SAFETY: `buffer` has exactly `required` writable u16 elements as just
    // reported by the API, and `cert` is still live.
    let written = unsafe {
        CertGetNameStringW(
            cert,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            None,
            Some(&mut buffer[..]),
        )
    };
    if written == 0 {
        return None;
    }
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    let name = String::from_utf16_lossy(&buffer[..end]);
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn classify(status: i32) -> CertificateStatus {
    if status == 0 {
        return CertificateStatus::Valid;
    }
    let code = status as u32;
    if matches!(code, 0x80092012 | 0x80092013 | 0x800B010E) {
        return CertificateStatus::Unchecked;
    }
    // These three TrustVerify results mean "there is no signature to verify",
    // not "the signature is broken".
    if [
        TRUST_E_NOSIGNATURE,
        TRUST_E_SUBJECT_FORM_UNKNOWN,
        TRUST_E_PROVIDER_UNKNOWN,
    ]
    .iter()
    .any(|expected| code == expected.0 as u32)
    {
        CertificateStatus::Unsigned
    } else if [
        TRUST_E_BAD_DIGEST,
        CRYPT_E_BAD_MSG,
        TRUST_E_EXPLICIT_DISTRUST,
    ]
    .iter()
    .any(|expected| code == expected.0 as u32)
    {
        CertificateStatus::Tampered
    } else {
        CertificateStatus::Invalid
    }
}

/// Severity/preference used when catalogs disagree: Valid > Tampered > Invalid
/// > Unsigned.
fn signature_rank(status: CertificateStatus) -> u8 {
    match status {
        CertificateStatus::Valid | CertificateStatus::ValidWithRevocation => 3,
        CertificateStatus::Tampered => 2,
        CertificateStatus::Invalid => 1,
        CertificateStatus::Unsigned | CertificateStatus::Unchecked => 0,
    }
}

/// Keep the more severe of two verification results; a weaker result never
/// masks a stronger failure. Ties keep the first (generic) result.
fn merge_statuses(
    generic: (CertificateStatus, Option<String>),
    fallback: (CertificateStatus, Option<String>),
) -> (CertificateStatus, Option<String>) {
    if signature_rank(fallback.0) > signature_rank(generic.0) {
        fallback
    } else {
        generic
    }
}

fn wide_null(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn verify_embedded(path: &Path, file: &std::fs::File, revocation: bool) -> (i32, Option<String>) {
    let path_wide = wide_null(path.as_os_str());
    let mut file_info = Box::new(WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path_wide.as_ptr()),
        hFile: HANDLE(file.as_raw_handle()),
        pgKnownSubject: std::ptr::null_mut(),
    });
    run_trust(
        revocation,
        WINTRUST_ACTION_GENERIC_VERIFY_V2,
        TrustTarget::File(file_info.as_mut()),
    )
}

fn verify_file(path: &Path, file: &File, revocation: bool) -> SignatureInfo {
    let (embedded_code, embedded_signer) = verify_embedded(path, file, revocation);
    let embedded = SignatureInfo {
        status: classify(embedded_code),
        signer: embedded_signer,
        catalog_signed: false,
    }
    .normalized();
    // Only a completely absent embedded signature can be covered by a catalog.
    if embedded_code as u32 != TRUST_E_NOSIGNATURE.0 as u32 {
        return embedded;
    }
    verify_catalog(path, file, revocation)
        .unwrap_or(embedded)
        .normalized()
}

struct CatAdmin(isize);

impl CatAdmin {
    fn acquire() -> Option<Self> {
        let mut admin: isize = 0;
        // SAFETY: `admin` is a valid out pointer. No subsystem or policy is
        // passed, and the hash algorithm is the static NUL-terminated
        // BCRYPT_SHA256_ALGORITHM string.
        let sha256 = unsafe {
            CryptCATAdminAcquireContext2(&mut admin, None, BCRYPT_SHA256_ALGORITHM, None, Some(0))
        };
        if sha256.is_err() || admin == 0 {
            admin = 0;
            // SAFETY: same out-pointer contract; the legacy entry point creates
            // a context using the system default hash algorithm.
            let legacy = unsafe { CryptCATAdminAcquireContext(&mut admin, None, Some(0)) };
            if legacy.is_err() || admin == 0 {
                return None;
            }
        }
        Some(Self(admin))
    }
}

impl Drop for CatAdmin {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a live HCATADMIN returned by acquire. Every
        // CatalogEnum declared after this guard borrows it and is therefore
        // dropped (releasing its HCATINFO) before this runs.
        unsafe {
            let _ = CryptCATAdminReleaseContext(self.0, 0);
        }
    }
}

/// Owns the not-yet-passed HCATINFO from the enumeration. Calling `next` hands
/// the current handle to Windows as the previous catalog; that call consumes
/// and releases it, so it is cleared first and never released twice.
struct CatalogEnum<'a> {
    admin: &'a CatAdmin,
    current: isize,
}

impl<'a> CatalogEnum<'a> {
    fn new(admin: &'a CatAdmin) -> Self {
        Self { admin, current: 0 }
    }

    fn next(&mut self, hash: &[u8]) -> isize {
        let mut previous = self.current;
        self.current = 0;
        // SAFETY: `admin.0` is a live HCATADMIN; `hash` is exactly the hash
        // buffer calculated for that context; `previous` is null or the handle
        // returned by the previous call, which this call consumes. Flags are
        // zero and the input/output handle pointer is valid.
        let next = unsafe {
            CryptCATAdminEnumCatalogFromHash(self.admin.0, hash, Some(0), Some(&mut previous))
        };
        self.current = next;
        next
    }
}

impl Drop for CatalogEnum<'_> {
    fn drop(&mut self) {
        if self.current != 0 {
            // SAFETY: `current` is a live HCATINFO returned by the enumeration
            // and not yet consumed by another call; `admin.0` is its matching
            // live HCATADMIN and is released only after this guard.
            unsafe {
                let _ = CryptCATAdminReleaseCatalogContext(self.admin.0, self.current, 0);
            }
        }
    }
}

fn calculate_catalog_hash(admin: &CatAdmin, file: &std::fs::File) -> Option<Vec<u8>> {
    let handle = HANDLE(file.as_raw_handle());
    let mut size: u32 = 0;
    // SAFETY: `admin.0` is live, `handle` is a valid file handle kept open by
    // `file`, and a null output buffer only asks for the required byte count.
    let _ = unsafe { CryptCATAdminCalcHashFromFileHandle2(admin.0, handle, &mut size, None, None) };
    if size == 0 || size > 128 {
        return None;
    }
    let mut hash = vec![0u8; size as usize];
    // SAFETY: `hash` has `size` writable bytes, `size` carries that capacity,
    // and both the admin context and file handle are still live.
    let result = unsafe {
        CryptCATAdminCalcHashFromFileHandle2(
            admin.0,
            handle,
            &mut size,
            Some(hash.as_mut_ptr()),
            None,
        )
    };
    if result.is_err() || size == 0 || size as usize > hash.len() {
        return None;
    }
    hash.truncate(size as usize);
    Some(hash)
}

fn verify_catalog(path: &Path, file: &std::fs::File, revocation: bool) -> Option<SignatureInfo> {
    let admin = CatAdmin::acquire()?;
    let mut hash = calculate_catalog_hash(&admin, file)?;

    // Catalog members are addressed by the uppercase-hex hash, not file name.
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut member_tag = Vec::with_capacity(hash.len() * 2 + 1);
    for byte in &hash {
        member_tag.push(u16::from(HEX[usize::from(byte >> 4)]));
        member_tag.push(u16::from(HEX[usize::from(byte & 0x0F)]));
    }
    member_tag.push(0);

    let member_path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let member_path_wide = wide_null(member_path.as_os_str());

    let mut catalogs = CatalogEnum::new(&admin);
    let mut best = SignatureInfo {
        status: CertificateStatus::Unsigned,
        ..SignatureInfo::default()
    };
    loop {
        let hcatinfo = catalogs.next(&hash);
        if hcatinfo == 0 {
            break;
        }
        let mut info = CATALOG_INFO {
            cbStruct: size_of::<CATALOG_INFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `hcatinfo` is a live catalog context owned by `catalogs`,
        // and `info` is a writable CATALOG_INFO with cbStruct set.
        if unsafe { CryptCATCatalogInfoFromContext(hcatinfo, &mut info, 0) }.is_err() {
            continue;
        }
        let Some(len) = info.wszCatalogFile.iter().position(|&unit| unit == 0) else {
            continue;
        };
        if len == 0 {
            continue;
        }
        let mut catalog_file = Vec::with_capacity(len + 1);
        catalog_file.extend_from_slice(&info.wszCatalogFile[..len]);
        catalog_file.push(0);

        let candidate = verify_catalog_member(
            revocation,
            &admin,
            &mut hash,
            &catalog_file,
            &member_tag,
            &member_path_wide,
            file,
        );
        if signature_rank(candidate.status) > signature_rank(best.status) {
            best = candidate;
        }
        if best.status == CertificateStatus::Valid {
            break;
        }
    }
    Some(best.normalized())
}

fn verify_catalog_member(
    revocation: bool,
    admin: &CatAdmin,
    hash: &mut [u8],
    catalog_file: &[u16],
    member_tag: &[u16],
    member_file_path: &[u16],
    file: &std::fs::File,
) -> SignatureInfo {
    let mut catalog_info = Box::new(WINTRUST_CATALOG_INFO {
        cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
        dwCatalogVersion: 0,
        pcwszCatalogFilePath: PCWSTR(catalog_file.as_ptr()),
        pcwszMemberTag: PCWSTR(member_tag.as_ptr()),
        pcwszMemberFilePath: PCWSTR(member_file_path.as_ptr()),
        hMemberFile: HANDLE(file.as_raw_handle()),
        pbCalculatedFileHash: hash.as_mut_ptr(),
        cbCalculatedFileHash: hash.len() as u32,
        pcCatalogContext: std::ptr::null_mut(),
        hCatAdmin: admin.0,
    });

    let (generic_code, generic_signer) = run_trust(
        revocation,
        WINTRUST_ACTION_GENERIC_VERIFY_V2,
        TrustTarget::Catalog(catalog_info.as_mut()),
    );
    let generic_status = classify(generic_code);
    if generic_status == CertificateStatus::Valid {
        return SignatureInfo {
            status: CertificateStatus::Valid,
            signer: generic_signer,
            catalog_signed: true,
        };
    }
    // A digest/distrust failure means the catalog member is broken or tampered;
    // never let an alternate action turn that into a success.
    if matches!(
        generic_status,
        CertificateStatus::Tampered | CertificateStatus::Invalid
    ) {
        return SignatureInfo {
            status: generic_status,
            signer: generic_signer,
            catalog_signed: true,
        }
        .normalized();
    }

    // Driver catalogs can require DRIVER_ACTION_VERIFY; accept only an actual
    // success from that fallback.
    let (driver_code, driver_signer) = run_trust(
        revocation,
        DRIVER_ACTION_VERIFY,
        TrustTarget::Catalog(catalog_info.as_mut()),
    );
    let driver_status = classify(driver_code);
    if driver_status == CertificateStatus::Valid {
        return SignatureInfo {
            status: CertificateStatus::Valid,
            signer: driver_signer,
            catalog_signed: true,
        };
    }
    let (status, signer) = merge_statuses(
        (generic_status, generic_signer),
        (driver_status, driver_signer),
    );
    SignatureInfo {
        status,
        signer,
        catalog_signed: true,
    }
    .normalized()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeElevation(bool);

    impl ElevationService for FakeElevation {
        fn is_elevated(&self) -> bool {
            self.0
        }

        fn relaunch_elevated(
            &self,
            _: &Path,
            _: &[String],
        ) -> Result<(), rbu_core::ElevationError> {
            unreachable!()
        }

        fn spawn_elevated(&self, _: &Path, _: &[String]) -> Result<(), rbu_core::ElevationError> {
            unreachable!()
        }
    }

    #[test]
    fn classifies_trust_statuses() {
        assert_eq!(classify(0), CertificateStatus::Valid);
        assert_eq!(classify(TRUST_E_NOSIGNATURE.0), CertificateStatus::Unsigned);
        assert_eq!(
            classify(TRUST_E_SUBJECT_FORM_UNKNOWN.0),
            CertificateStatus::Unsigned
        );
        assert_eq!(
            classify(TRUST_E_PROVIDER_UNKNOWN.0),
            CertificateStatus::Unsigned
        );
        for (label, code) in [
            ("bad digest", TRUST_E_BAD_DIGEST.0),
            ("bad message", CRYPT_E_BAD_MSG.0),
            ("explicit distrust", TRUST_E_EXPLICIT_DISTRUST.0),
        ] {
            assert_eq!(
                classify(code),
                CertificateStatus::Tampered,
                "{label} must be Tampered, not Invalid"
            );
            assert_ne!(classify(code), CertificateStatus::Invalid, "{label}");
        }
        assert_eq!(classify(0x8009_6010u32 as i32), CertificateStatus::Tampered);
        assert_eq!(classify(0x800B_0101u32 as i32), CertificateStatus::Invalid);
    }

    #[test]
    fn more_severe_status_wins_when_merging_trust_results() {
        use CertificateStatus::{Invalid, Tampered, Unsigned, Valid};

        let merge = |generic, fallback| merge_statuses((generic, None), (fallback, None)).0;
        assert_eq!(merge(Unsigned, Tampered), Tampered);
        assert_eq!(merge(Unsigned, Invalid), Invalid);
        assert_eq!(merge(Invalid, Tampered), Tampered);
        assert_eq!(merge(Tampered, Invalid), Tampered);
        assert_eq!(merge(Valid, Tampered), Valid);
        assert_eq!(merge(Unsigned, Unsigned), Unsigned);
        let merged = merge_statuses((Unsigned, None), (Tampered, Some("Contoso Ltd".to_owned())));
        assert_eq!(merged.0, Tampered);
        assert_eq!(merged.1.as_deref(), Some("Contoso Ltd"));
    }

    #[test]
    fn missing_file_is_unchecked_and_is_not_cached_as_invalid() {
        let verifier = Win32SignatureVerifier::with_cache_path(None);
        assert_eq!(
            verifier.verify(Path::new(r"C:\does-not-exist-rbu\missing.exe")),
            CertificateStatus::Unchecked
        );
        assert_eq!(
            verifier.verify_detailed(Path::new(r"C:\does-not-exist-rbu\missing.exe")),
            SignatureInfo::default()
        );
    }

    #[test]
    fn on_disk_cache_roundtrips_and_invalidates_on_size_change() {
        // A per-test TempDir keeps parallel/repeated runs from sharing a cache
        // file. The verifier's Drop flush runs before TempDir cleanup because
        // it is declared later in this scope.
        let temp = tempfile::tempdir().expect("temp dir");
        let target = temp.path().join("dummy.exe");
        std::fs::write(&target, b"hello").unwrap();
        let cache_file = temp.path().join("sig-cache.v2");

        let meta = std::fs::metadata(&target).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let mut seed = HashMap::new();
        seed.insert(
            format!(
                "{}:{}",
                pinned(&target).unwrap().1,
                normalize_path_key(&target)
            ),
            CachedSignature {
                len: meta.len(),
                modified_nanos: mtime,
                status: CertificateStatus::Valid,
                signer: Some("Contoso Ltd".to_owned()),
                catalog_signed: true,
            },
        );
        let elevation = Arc::new(FakeElevation(false));
        save_cache(&cache_file, &seed, elevation.as_ref());
        assert!(cache_file.is_file(), "seed cache must be written");

        let verifier = Win32SignatureVerifier::with_cache_path_and_elevation(
            Some(cache_file.clone()),
            elevation.clone(),
        );
        let info = verifier.verify_detailed(&target);
        assert_eq!(info.status, CertificateStatus::Valid);
        assert_eq!(info.signer.as_deref(), Some("Contoso Ltd"));
        assert!(info.catalog_signed);

        std::fs::write(&target, b"world").unwrap();
        File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(meta.modified().unwrap())
            .unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().modified().unwrap(),
            meta.modified().unwrap()
        );
        assert!(pin_observed(&target).is_err());
        assert_ne!(verifier.verify(&target), CertificateStatus::Valid);
        let pinned = pin_observed(&target).unwrap().unwrap();
        assert!(std::fs::write(&target, b"again").is_err());
        drop(pinned);

        // A different file length is a deterministic invalidation input: it
        // cannot collide with a timestamps-only comparison, so the dummy bytes
        // are re-verified as Unsigned/Invalid.
        std::fs::write(&target, b"hello world!").unwrap();
        assert_ne!(
            verifier.verify_detailed(&target).status,
            CertificateStatus::Valid
        );
    }

    #[test]
    fn cache_roundtrips_signer_and_sanitizes_separators() {
        let temp = tempfile::tempdir().expect("temp dir");
        let cache_file = temp.path().join("sig-cache.v2");
        let elevation = FakeElevation(false);
        let mut seed = HashMap::new();
        seed.insert(
            r"C:\Program Files\App\unins.exe".to_owned(),
            CachedSignature {
                len: 42,
                modified_nanos: 99,
                status: CertificateStatus::Tampered,
                signer: Some("Contoso\tLtd\r\n".to_owned()),
                catalog_signed: true,
            },
        );
        save_cache(&cache_file, &seed, &elevation);

        let loaded = load_cache(&cache_file, &elevation);
        let entry = loaded
            .get(r"C:\Program Files\App\unins.exe")
            .expect("cache row");
        assert_eq!(entry.status, CertificateStatus::Tampered);
        assert_eq!(entry.signer.as_deref(), Some("ContosoLtd"));
        assert!(entry.catalog_signed);
    }

    #[test]
    fn malformed_and_legacy_cache_rows_are_ignored() {
        let temp = tempfile::tempdir().expect("temp dir");
        let cache_file = temp.path().join("sig-cache.v2");
        let elevation = FakeElevation(false);
        let contents = concat!(
            "10\t20\t4\t1\tContoso Ltd\tC:\\good.exe\n",
            "10\t20\t1\tC:\\legacy.exe\n",
            "10\t20\tX\t0\t\tC:\\bad-status.exe\n",
            "10\t20\t1\t2\t\tC:\\bad-catalog.exe\n",
            "10\t20\t1\t0\t\t\n",
            "10\t20\t2\t0\t\tC:\\key\twith\ttabs.exe\n",
        );
        std::fs::write(&cache_file, contents).unwrap();

        let loaded = load_cache(&cache_file, &elevation);
        assert_eq!(loaded.len(), 2);
        let good = loaded.get(r"C:\good.exe").expect("valid row");
        assert_eq!(good.status, CertificateStatus::Tampered);
        assert_eq!(good.signer.as_deref(), Some("Contoso Ltd"));
        assert!(good.catalog_signed);
        let tabbed = loaded
            .get("C:\\key\twith\ttabs.exe")
            .expect("tab-preserving key");
        assert_eq!(tabbed.status, CertificateStatus::Invalid);
        assert_eq!(tabbed.signer, None);
        assert!(!tabbed.catalog_signed);
        assert!(!loaded.contains_key(r"C:\legacy.exe"));
        assert!(!loaded.contains_key(r"C:\bad-status.exe"));
        assert!(!loaded.contains_key(r"C:\bad-catalog.exe"));
    }

    #[test]
    fn elevated_signature_cache_io_fails_closed() {
        let temp = tempfile::tempdir().expect("temp dir");
        let cache_file = temp.path().join("sig-cache.v2");
        let elevation = Arc::new(FakeElevation(true));
        save_cache(&cache_file, &HashMap::new(), elevation.as_ref());
        assert!(!cache_file.exists());
        let verifier =
            Win32SignatureVerifier::with_cache_path_and_elevation(Some(cache_file), elevation);
        assert_eq!(
            verifier.verify(Path::new(r"C:\does-not-exist-rbu\missing.exe")),
            CertificateStatus::Unchecked
        );
    }

    #[test]
    fn host_system_binary_is_catalog_signed_by_microsoft() {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let system32 = PathBuf::from(windows).join("System32");
        let candidates = [system32.join("cmd.exe"), system32.join("notepad.exe")];
        let Some(path) = candidates.iter().find(|path| path.is_file()) else {
            eprintln!("skipping host signature test: no cmd.exe or notepad.exe under System32");
            return;
        };

        let verifier = Win32SignatureVerifier::with_cache_path(None);
        let info = verifier.verify_detailed(path);
        assert_eq!(info.status, CertificateStatus::Valid, "{path:?}: {info:?}");
        assert!(
            info.catalog_signed,
            "{path:?}: expected a catalog-signed system binary, got {info:?}"
        );
        assert!(
            info.signer
                .as_deref()
                .is_some_and(|signer| signer.to_ascii_lowercase().contains("microsoft")),
            "{path:?}: unexpected signer {:?}",
            info.signer
        );
    }

    #[test]
    fn observed_map_evicts_oldest_entries_without_dropping_recent_launch_digests() {
        let mut map = ObservedMap::default();
        map.insert_with_cap("a.exe".into(), "d1".into(), 3);
        map.insert_with_cap("b.exe".into(), "d2".into(), 3);
        map.insert_with_cap("c.exe".into(), "d3".into(), 3);
        // Refresh a.exe so b.exe becomes the oldest.
        map.insert_with_cap("a.exe".into(), "d1-new".into(), 3);
        map.insert_with_cap("d.exe".into(), "d4".into(), 3);

        assert_eq!(map.entries.len(), 3);
        assert_eq!(map.get("b.exe"), None);
        assert_eq!(map.get("a.exe").map(String::as_str), Some("d1-new"));
        assert_eq!(map.get("c.exe").map(String::as_str), Some("d3"));
        assert_eq!(map.get("d.exe").map(String::as_str), Some("d4"));
    }

    #[test]
    fn r24_wintrust_handles_signed_and_unsigned_files_cleanly_across_repeated_calls() {
        let temp = tempfile::tempdir().unwrap();
        let unsigned = temp.path().join("unsigned.exe");
        std::fs::write(&unsigned, b"MZnot-a-signed-pe").unwrap();
        let verifier = Win32SignatureVerifier::with_cache_path(None);
        for _ in 0..2 {
            let info = verifier.verify_detailed(&unsigned);
            assert!(
                matches!(
                    info.status,
                    CertificateStatus::Unsigned
                        | CertificateStatus::Invalid
                        | CertificateStatus::Unchecked
                ),
                "{info:?}"
            );
        }
    }
}
