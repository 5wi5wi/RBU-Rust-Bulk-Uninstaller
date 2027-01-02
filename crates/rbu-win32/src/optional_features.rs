//! Read enabled Windows Optional Features through the in-box WMI provider.
//!
//! `Win32_OptionalFeature` is available to standard users, so feature discovery
//! never needs UAC. The COM interfaces are called through their documented
//! vtables instead of a generated WMI feature so the crate keeps its existing
//! `windows` feature set.

use std::ffi::c_void;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use rbu_core::ports::{OptionalFeatureInfo, OptionalFeatureSource};
use rbu_core::ProviderError;
use windows::core::{IUnknown, Interface, BSTR, GUID, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CoTaskMemFree, CLSCTX_INPROC_SERVER, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{VariantClear, VariantToStringAlloc, VARIANT};

use crate::com;

const WBEM_LOCATOR_CLSID: GUID = GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
const WBEM_LOCATOR_IID: GUID = GUID::from_u128(0xdc12a687_737f_11cf_884d_00aa004b2e24);
const WBEM_S_FALSE: i32 = 1;
const WBEM_S_TIMEDOUT: i32 = 0x0004_0004;
const WBEM_FLAG_RETURN_IMMEDIATELY: i32 = 0x10;
const WBEM_FLAG_FORWARD_ONLY: i32 = 0x20;
const QUERY_TIMEOUT: Duration = Duration::from_millis(6000);
const NEXT_TIMEOUT_MS: i32 = 5000;
const CACHE_TTL: Duration = Duration::from_secs(30);

struct CachedFeatures {
    fetched_at: Instant,
    features: Vec<OptionalFeatureInfo>,
}

static FEATURE_CACHE: Mutex<Option<CachedFeatures>> = Mutex::new(None);

#[repr(C)]
struct IUnknownVtable {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

type ConnectServerFn = unsafe extern "system" fn(
    *mut c_void,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    i32,
    *const u16,
    *mut c_void,
    *mut *mut c_void,
) -> i32;

#[repr(C)]
struct WbemLocatorVtable {
    base: IUnknownVtable,
    connect_server: ConnectServerFn,
}

type ExecQueryFn = unsafe extern "system" fn(
    *mut c_void,
    *const u16,
    *const u16,
    i32,
    *mut c_void,
    *mut *mut c_void,
) -> i32;

#[repr(C)]
struct WbemServicesVtable {
    base: IUnknownVtable,
    // OpenNamespace, CancelAsyncCall, QueryObjectSink, GetObject, GetObjectAsync,
    // PutClass, PutClassAsync, DeleteClass, DeleteClassAsync, CreateClassEnum,
    // CreateClassEnumAsync, PutInstance, PutInstanceAsync, DeleteInstance,
    // DeleteInstanceAsync, CreateInstanceEnum, CreateInstanceEnumAsync.
    before_exec_query: [usize; 17],
    exec_query: ExecQueryFn,
}

type NextFn = unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void, *mut u32) -> i32;

#[repr(C)]
struct EnumWbemClassObjectVtable {
    base: IUnknownVtable,
    reset: usize,
    next: NextFn,
}

type GetPropertyFn = unsafe extern "system" fn(
    *mut c_void,
    *const u16,
    i32,
    *mut VARIANT,
    *mut i32,
    *mut i32,
) -> i32;

#[repr(C)]
struct WbemClassObjectVtable {
    base: IUnknownVtable,
    get_qualifier_set: usize,
    get: GetPropertyFn,
}

struct OwnedCom(*mut c_void);

impl Drop for OwnedCom {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from a successful COM call and is
            // released exactly once when this guard drops. The vtable slot is
            // IUnknown::Release at offset 2.
            unsafe {
                let vtable = *(self.0 as *const *const IUnknownVtable);
                ((*vtable).release)(self.0);
            }
        }
    }
}

/// In-box WMI adapter for `Win32_OptionalFeature`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32OptionalFeatures;

impl Win32OptionalFeatures {
    pub fn new() -> Self {
        Self
    }
}

impl OptionalFeatureSource for Win32OptionalFeatures {
    fn features(&self) -> Result<Vec<OptionalFeatureInfo>, ProviderError> {
        self.features_cancellable(&rbu_core::runner::CancellationToken::new())
    }

    fn features_cancellable(
        &self,
        cancel: &rbu_core::runner::CancellationToken,
    ) -> Result<Vec<OptionalFeatureInfo>, ProviderError> {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        if let Some(features) = cached_features() {
            return Ok(features);
        }
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let token = cancel.clone();
        let features = bounded_query(&BUSY, QUERY_TIMEOUT, move |deadline| {
            let _guard = com::init_mta().map_err(|e| ProviderError::new("windows-feature", e))?;
            query_optional_features(deadline, &token)
        })?;
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        cache_features(features.clone());
        Ok(features)
    }
}

fn timeout() -> ProviderError {
    ProviderError::new("windows-feature", "WMI optional feature query timed out")
}

fn remaining(deadline: Instant) -> Result<Duration, ProviderError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(timeout)
}

/// The worker retains the slot even when the caller has stopped waiting.
/// A blocked COM call cannot be killed safely. Discard its result on return.
fn bounded_query<T: Send + 'static>(
    busy: &'static std::sync::atomic::AtomicBool,
    budget: Duration,
    query: impl FnOnce(Instant) -> Result<T, ProviderError> + Send + 'static,
) -> Result<T, ProviderError> {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Slot(&'static AtomicBool);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    if busy.swap(true, Ordering::Acquire) {
        return Err(ProviderError::new(
            "windows-feature",
            "WMI optional feature query already running",
        ));
    }
    let slot = Slot(busy);
    let deadline = Instant::now() + budget;
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("rbu-wmi-optional-features".into())
        .spawn(move || {
            let result = remaining(deadline).and_then(|_| query(deadline));
            drop(slot);
            let _ = sender.send(result);
        })
        .map_err(|e| ProviderError::new("windows-feature", e))?;
    let result = receiver
        .recv_timeout(remaining(deadline)?)
        .map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => timeout(),
            mpsc::RecvTimeoutError::Disconnected => {
                ProviderError::new("windows-feature", "WMI worker stopped")
            }
        })?;
    remaining(deadline)?;
    result
}

fn cached_features() -> Option<Vec<OptionalFeatureInfo>> {
    let guard = FEATURE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.as_ref().and_then(|cached| {
        (cached.fetched_at.elapsed() < CACHE_TTL).then(|| cached.features.clone())
    })
}

fn cache_features(features: Vec<OptionalFeatureInfo>) {
    let mut guard = FEATURE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some(CachedFeatures {
        fetched_at: Instant::now(),
        features,
    });
}

fn query_optional_features(
    deadline: Instant,
    cancel: &rbu_core::runner::CancellationToken,
) -> Result<Vec<OptionalFeatureInfo>, ProviderError> {
    // SAFETY: standard in-proc COM activation of the documented WMI locator
    // class; no outer interface is supplied and the returned IUnknown is owned.
    let locator_unknown: IUnknown =
        unsafe { CoCreateInstance(&WBEM_LOCATOR_CLSID, None::<&IUnknown>, CLSCTX_INPROC_SERVER) }
            .map_err(|error| ProviderError::new("windows-feature", error.message()))?;
    let locator_unknown_raw = OwnedCom(locator_unknown.into_raw());
    if cancel.is_aborted() {
        return Ok(Vec::new());
    }
    remaining(deadline)?;
    let mut locator_raw = std::ptr::null_mut();
    // SAFETY: `locator_unknown_raw` is a live COM IUnknown pointer; we must
    // QueryInterface for IID_IWbemLocator before dispatching through
    // WbemLocatorVtable rather than assuming IUnknown shares its vtable.
    let hr = unsafe {
        let vtable = *(locator_unknown_raw.0 as *const *const IUnknownVtable);
        ((*vtable).query_interface)(locator_unknown_raw.0, &WBEM_LOCATOR_IID, &mut locator_raw)
    };
    if failed(hr) || locator_raw.is_null() {
        return Err(wmi_error("QueryInterface(IWbemLocator)", hr));
    }
    let locator = OwnedCom(locator_raw);

    let namespace = BSTR::from(r"ROOT\CIMV2");
    if cancel.is_aborted() {
        return Ok(Vec::new());
    }
    remaining(deadline)?;
    let mut services = std::ptr::null_mut();
    // SAFETY: `locator` is a live IWbemLocator obtained via QueryInterface; all
    // optional BSTR pointers are null and `services` is a valid out pointer.
    let hr = unsafe {
        let vtable = *(locator.0 as *const *const WbemLocatorVtable);
        ((*vtable).connect_server)(
            locator.0,
            namespace.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut services,
        )
    };
    if failed(hr) || services.is_null() {
        return Err(wmi_error("ConnectServer", hr));
    }
    let services = OwnedCom(services);
    if cancel.is_aborted() {
        return Ok(Vec::new());
    }
    remaining(deadline)?;
    // SAFETY: `services` is a live interface pointer; ManuallyDrop borrows it
    // only for CoSetProxyBlanket, and OwnedCom retains the single ownership.
    let proxy = std::mem::ManuallyDrop::new(unsafe { IUnknown::from_raw(services.0) });
    // SAFETY: the COM call applies standard local WMI impersonation to the
    // proxy; no optional auth identity pointer is supplied.
    unsafe {
        CoSetProxyBlanket(
            &*proxy,
            10, // RPC_C_AUTHN_WINNT
            0,  // RPC_C_AUTHZ_NONE
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
    .map_err(|error| ProviderError::new("windows-feature", error.message()))?;

    let language = BSTR::from("WQL");
    if cancel.is_aborted() {
        return Ok(Vec::new());
    }
    remaining(deadline)?;
    let query = BSTR::from("SELECT Name, Caption, InstallState FROM Win32_OptionalFeature");
    let mut enumerator = std::ptr::null_mut();
    // SAFETY: `services` is a live IWbemServices and the query BSTRs live
    // through the call. ExecQuery is the 18th method after IUnknown (17
    // methods before it), and `enumerator` is a valid out pointer.
    let hr = unsafe {
        let vtable = *(services.0 as *const *const WbemServicesVtable);
        ((*vtable).exec_query)(
            services.0,
            language.as_ptr(),
            query.as_ptr(),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            std::ptr::null_mut(),
            &mut enumerator,
        )
    };
    if failed(hr) || enumerator.is_null() {
        return Err(wmi_error("ExecQuery", hr));
    }
    let enumerator = OwnedCom(enumerator);

    let mut features = Vec::new();
    loop {
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        let wait_ms = remaining(deadline)?
            .as_millis()
            .clamp(1, NEXT_TIMEOUT_MS as u128) as i32;
        let mut object = std::ptr::null_mut();
        let mut returned = 0u32;
        // SAFETY: `enumerator` is a live IEnumWbemClassObject, and `object` /
        // `returned` are valid out pointers.
        let hr = unsafe {
            let vtable = *(enumerator.0 as *const *const EnumWbemClassObjectVtable);
            ((*vtable).next)(enumerator.0, wait_ms, 1, &mut object, &mut returned)
        };
        let object = OwnedCom(object);
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        remaining(deadline)?;
        if failed(hr) {
            return Err(wmi_error("Next", hr));
        }
        if hr == WBEM_S_TIMEDOUT {
            return Err(ProviderError::new(
                "windows-feature",
                "WMI optional feature enumeration timed out",
            ));
        }
        if hr == WBEM_S_FALSE && returned == 0 {
            break;
        }
        if hr != 0 || returned != 1 || object.0.is_null() {
            return Err(wmi_error("Incomplete Next", hr));
        }
        let Some(name) = read_property(object.0, "Name")? else {
            continue;
        };
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        remaining(deadline)?;
        let state = read_property(object.0, "InstallState")?
            .and_then(|value| value.trim().parse::<i32>().ok());
        if cancel.is_aborted() {
            return Ok(Vec::new());
        }
        remaining(deadline)?;
        features.push(OptionalFeatureInfo {
            name,
            caption: read_property(object.0, "Caption")?,
            enabled: state == Some(1),
        });
    }
    Ok(features)
}

fn read_property(object: *mut c_void, name: &str) -> Result<Option<String>, ProviderError> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut value = VARIANT::default();
    // SAFETY: `object` is a live IWbemClassObject; `wide` is a null-terminated
    // property name for the duration of the call, and `value` is a valid out
    // pointer. IWbemClassObject::Get is the second method after IUnknown.
    let hr = unsafe {
        let vtable = *(object as *const *const WbemClassObjectVtable);
        ((*vtable).get)(
            object,
            wide.as_ptr(),
            0,
            &mut value,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if failed(hr) {
        // A missing optional property is not a query failure.
        return Ok(None);
    }
    // SAFETY: `value` was initialized by Get; conversion allocates a PWSTR
    // that is freed with CoTaskMemFree, then VariantClear releases any BSTR.
    let text = unsafe {
        let converted = VariantToStringAlloc(&value).ok().and_then(|text| {
            let string = text.to_string().ok();
            CoTaskMemFree(Some(text.0 as *const c_void));
            string
        });
        let _ = VariantClear(&mut value);
        converted
    };
    Ok(text.filter(|text| !text.trim().is_empty()))
}

fn failed(hr: i32) -> bool {
    hr < 0
}

fn wmi_error(operation: &str, hr: i32) -> ProviderError {
    ProviderError::new(
        "windows-feature",
        format!("WMI {operation} failed with HRESULT 0x{:08X}", hr as u32),
    )
}

#[test]
fn v22_cancel_before_native_optional_features_enumeration() {
    let token = rbu_core::runner::CancellationToken::new();
    token.abort();
    assert!(Win32OptionalFeatures::new()
        .features_cancellable(&token)
        .unwrap()
        .is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_hresults_are_negative() {
        assert!(failed(0x8004_1003_u32 as i32));
        assert!(!failed(0));
        assert!(!failed(1));
    }

    #[test]
    fn guid_is_the_documented_wbem_locator_clsid() {
        assert_eq!(
            WBEM_LOCATOR_CLSID,
            GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24)
        );
    }

    #[test]
    fn slow_source_keeps_one_worker_and_recovers() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static BUSY: AtomicBool = AtomicBool::new(false);
        let (resume, wait) = mpsc::channel();
        let result = bounded_query(&BUSY, Duration::from_millis(100), move |_| {
            let _ = wait.recv_timeout(Duration::from_secs(5));
            Ok(vec![1])
        });
        assert!(result.is_err());
        for _ in 0..20 {
            assert!(bounded_query(&BUSY, Duration::from_secs(1), |_| Ok(42)).is_err());
        }
        resume.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while BUSY.load(Ordering::Acquire) && Instant::now() < end {
            std::thread::yield_now();
        }
        assert_eq!(
            bounded_query(&BUSY, Duration::from_secs(1), |_| Ok(42)).unwrap(),
            42
        );
    }
}
