//! WinRT implementation of AppX/MSIX package removal.

use bcu_core::runner::{AppxRemover, RunnerError};
use windows::core::HSTRING;
use windows::Management::Deployment::PackageManager;

use crate::winrt;

/// Removes AppX packages through [`PackageManager::RemovePackageAsync`].
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32AppxRemover;

impl Win32AppxRemover {
    pub fn new() -> Self {
        Self
    }
}

impl AppxRemover for Win32AppxRemover {
    fn remove(&self, package_full_name: &str) -> Result<(), RunnerError> {
        winrt::initialize_mta();
        let manager = PackageManager::new().map_err(|error| RunnerError::appx(error.message()))?;
        manager
            .RemovePackageAsync(&HSTRING::from(package_full_name))
            .map_err(|error| RunnerError::appx(error.message()))?
            .join()
            .map_err(|error| RunnerError::appx(error.message()))?;
        Ok(())
    }
}
