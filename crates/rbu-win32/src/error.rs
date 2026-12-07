//! Error types shared by the Win32 adapters.

use rbu_core::ports::RegistryError;
use thiserror::Error;
use windows::Win32::Foundation::WIN32_ERROR;

/// Failure from a safe Win32 wrapper.
#[derive(Debug, Error)]
pub enum Win32Error {
    #[error("Windows error {code}: {message}")]
    Windows { code: i32, message: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Message(String),
}

impl Win32Error {
    /// Build an error from a Win32 status code.
    pub fn windows(code: i32) -> Self {
        Self::Windows {
            code,
            message: std::io::Error::from_raw_os_error(code).to_string(),
        }
    }

    /// Build an error from the calling thread's last error.
    pub fn last() -> Self {
        Self::windows(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
    }

    pub fn code(&self) -> i32 {
        match self {
            Self::Windows { code, .. } => *code,
            Self::Io(error) => error.raw_os_error().unwrap_or(0),
            Self::Message(_) => -1,
        }
    }
}

impl From<windows::core::Error> for Win32Error {
    fn from(error: windows::core::Error) -> Self {
        Self::Windows {
            code: error.code().0,
            message: error.message(),
        }
    }
}

pub(crate) fn registry_error(code: WIN32_ERROR) -> RegistryError {
    RegistryError {
        code: code.0 as i32,
        message: std::io::Error::from_raw_os_error(code.0 as i32).to_string(),
    }
}
