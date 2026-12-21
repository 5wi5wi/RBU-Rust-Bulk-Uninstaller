//! Safe Win32/WinRT adapters for rbu-core ports.
//!
//! Every raw API call lives in this crate. `rbu-core` and the UI crates stay
//! free of `unsafe`.

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(clippy::undocumented_unsafe_blocks)]

pub mod appx;
pub mod appx_remover;
mod com;
pub mod elevation;
pub mod error;
pub mod file_dialog;
pub mod http;
pub mod icon;
pub mod job;
pub mod known_folders;
pub mod monitor;
pub mod msi;
pub mod process;
pub mod reboot;
pub mod recycle;
pub mod regedit;
pub mod registry;
pub mod restart_manager;
pub mod restore;
pub mod shortcut;
pub mod signature;
pub mod startup;
pub mod update;

mod winrt;

pub use appx::Win32AppxPackages;
pub use appx_remover::Win32AppxRemover;
pub use elevation::Win32Elevation;
pub use error::Win32Error;
pub use file_dialog::{save_export_file, ExportFileFormat};
pub use icon::{IconImage, Win32IconExtractor};
pub use known_folders::{desktop_directory, Win32KnownFolders};
pub use monitor::{centered_position, primary_work_area, rect_is_on_any_monitor, ScreenRect};
pub use msi::Win32MsiProducts;
pub use process::{
    launch_disk_cleanup, spawn_detached, system32_executable, window_target_at,
    window_target_under_cursor, Win32ProcessLauncher, WindowTarget, WindowTargetError,
};
pub use reboot::Win32RebootDeleter;
pub use recycle::Win32FileRemover;
pub use regedit::{
    import_registry_backups, open_regedit_at, RegistryImport, RegistryImportFailure,
};
pub use registry::{Win32Registry, Win32RegistryWriter};
pub use restart_manager::Win32ProcessControl;
pub use restore::Win32RestorePoint;
pub use shortcut::Win32ShortcutResolver;
pub use signature::Win32SignatureVerifier;
pub use startup::{scheduled_task_location, scheduled_task_scope, Win32StartupStore};
pub use update::{
    cleanup_stale_update_temp, cleanup_stale_update_temp_in, installer_arguments, installer_launch,
    launch_installer, launch_installer_checked, spawn_portable_update, InstallerLaunch,
    StagingGuard, UpdateLaunchError,
};
