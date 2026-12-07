//! COM apartment helpers.

use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_OK};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

use crate::error::Win32Error;

/// Run a COM call on an STA thread. If the caller is already MTA
/// (`RPC_E_CHANGED_MODE`), use a short-lived helper thread instead of
/// reusing the wrong apartment.
pub fn with_sta<T, F>(work: F) -> Result<T, Win32Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    // SAFETY: no COM pointers are created here. The call only sets the
    // apartment for this thread and is balanced by CoUninitialize below.
    let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if result == S_OK || result == windows::Win32::Foundation::S_FALSE {
        let output = work();
        // SAFETY: balances the successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
        return output;
    }
    if result != RPC_E_CHANGED_MODE {
        return Err(windows::core::Error::from_hresult(result).into());
    }

    let worker = std::thread::spawn(move || {
        // SAFETY: this is a fresh thread, so it cannot be in MTA. Balanced below.
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result != S_OK && result != windows::Win32::Foundation::S_FALSE {
            return Err(windows::core::Error::from_hresult(result).into());
        }
        let output = work();
        // SAFETY: balances the successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
        output
    });
    worker
        .join()
        .map_err(|_| Win32Error::Message("STA helper thread panicked".into()))?
}
