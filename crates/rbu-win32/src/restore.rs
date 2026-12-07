//! System restore point creation.

use rbu_core::ports::{RestorePointError, RestorePointService};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Restore::{
    SRSetRestorePointW, APPLICATION_INSTALL, BEGIN_SYSTEM_CHANGE, RESTOREPOINTINFOW, STATEMGRSTATUS,
};

/// Win32 system restore adapter.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32RestorePoint;

impl Win32RestorePoint {
    pub fn new() -> Self {
        Self
    }
}

impl RestorePointService for Win32RestorePoint {
    fn create(&self, description: &str) -> Result<(), RestorePointError> {
        let mut info = RESTOREPOINTINFOW {
            dwEventType: BEGIN_SYSTEM_CHANGE,
            dwRestorePtType: APPLICATION_INSTALL,
            llSequenceNumber: 0,
            szDescription: [0; 256],
        };

        let encoded: Vec<u16> = description.encode_utf16().take(255).collect();
        let destination = std::ptr::addr_of_mut!(info.szDescription).cast::<u16>();
        // SAFETY: `destination` points at all 256 u16 slots of the packed
        // description field and `encoded` holds at most 255 elements.
        unsafe {
            std::ptr::copy_nonoverlapping(encoded.as_ptr(), destination, encoded.len());
        }

        let mut status = STATEMGRSTATUS {
            nStatus: ERROR_SUCCESS,
            llSequenceNumber: 0,
        };

        // SAFETY: `info` is a fully initialized RESTOREPOINTINFOW whose
        // description is null-padded, and `status` is a valid out pointer.
        let result = unsafe { SRSetRestorePointW(&info, &mut status) };

        if result.as_bool() {
            Ok(())
        } else {
            Err(RestorePointError {
                code: status.nStatus.0,
            })
        }
    }
}
