//! Safe Win32/WinRT adapters for bcu-core ports.
//!
//! Every raw API call lives in this crate. `bcu-core` and the UI crates stay
//! free of `unsafe`.

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(clippy::undocumented_unsafe_blocks)]

pub mod appx;
pub mod elevation;
pub mod error;
pub mod msi;
pub mod registry;
pub mod restore;
pub mod signature;

mod winrt;

pub use appx::Win32AppxPackages;
pub use elevation::Win32Elevation;
pub use error::Win32Error;
pub use msi::Win32MsiProducts;
pub use registry::Win32Registry;
pub use restore::Win32RestorePoint;
pub use signature::Win32SignatureVerifier;
