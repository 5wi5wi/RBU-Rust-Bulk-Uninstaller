//! COM apartment helpers.

use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_OK};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

use crate::error::Win32Error;

/// Balances a successful `CoInitializeEx` on the current thread, including on
/// an unwind, so a panic in COM work cannot leak an apartment for the process.
struct ApartmentGuard;

impl Drop for ApartmentGuard {
    fn drop(&mut self) {
        // SAFETY: this guard is only constructed after a successful
        // `CoInitializeEx` on the current thread, and it is dropped on that
        // same thread exactly once, so the call is balanced.
        unsafe { CoUninitialize() };
    }
}

/// Run a COM call on an STA thread. If the caller is already MTA
/// (`RPC_E_CHANGED_MODE`), use a short-lived helper thread instead of
/// reusing the wrong apartment.
pub fn with_sta<T, F>(work: F) -> Result<T, Win32Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    // SAFETY: no COM pointers are created here. The call only sets the
    // apartment for this thread; `ApartmentGuard` releases it.
    let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if result == S_OK || result == windows::Win32::Foundation::S_FALSE {
        let _guard = ApartmentGuard;
        return work();
    }
    if result != RPC_E_CHANGED_MODE {
        return Err(windows::core::Error::from_hresult(result).into());
    }

    let worker = std::thread::spawn(move || {
        // SAFETY: this is a fresh thread, so it cannot be in MTA. The guard
        // releases the apartment when the closure exits.
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result != S_OK && result != windows::Win32::Foundation::S_FALSE {
            return Err(windows::core::Error::from_hresult(result).into());
        }
        let _guard = ApartmentGuard;
        work()
    });
    worker
        .join()
        .map_err(|_| Win32Error::Message("STA helper thread panicked".into()))?
}
