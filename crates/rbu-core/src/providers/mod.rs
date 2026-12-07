pub mod appx;
pub mod chocolatey;
pub mod msi;
pub mod orphan;
pub mod registry;
pub mod scoop;
pub mod steam;
pub mod steam_vdf;
pub mod winget;

pub use appx::AppxAppProvider;
pub use chocolatey::ChocolateyAppProvider;
pub use msi::MsiAppProvider;
pub use orphan::OrphanScanner;
pub use registry::RegistryAppProvider;
pub use scoop::ScoopAppProvider;
pub use steam::SteamAppProvider;
pub use winget::WingetAppProvider;
