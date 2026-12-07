//! MTA initialization for WinRT calls.

use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// Initialize the calling thread for WinRT. Already-initialized apartments
/// return `S_FALSE` or `RPC_E_CHANGED_MODE`; both are benign here.
pub(crate) fn initialize_mta() {
    // SAFETY: RoInitialize has no pointer arguments. The result is intentionally
    // ignored because every apartment state is usable by the caller.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}
