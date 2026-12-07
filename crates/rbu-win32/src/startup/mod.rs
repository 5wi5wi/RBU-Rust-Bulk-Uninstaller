//! Windows startup entries: Run/RunOnce registry values, Startup folders, and
//! logon/boot/registration scheduled tasks.

mod folder;
mod registry;
mod tasks;

use rbu_core::{StartupEntry, StartupError, StartupListing, StartupStore, SystemPaths};

use folder::StartupFolders;
use registry::RegistryStartup;
use tasks::TaskStartup;

pub struct Win32StartupStore {
    registry: RegistryStartup,
    folders: StartupFolders,
    tasks: TaskStartup,
}

impl Win32StartupStore {
    pub fn new(paths: &SystemPaths) -> Self {
        Self {
            registry: RegistryStartup::new(),
            folders: StartupFolders::new(paths),
            tasks: TaskStartup::new(),
        }
    }
}

impl StartupStore for Win32StartupStore {
    fn entries(&self) -> StartupListing {
        merge([
            self.registry.entries(),
            self.folders.entries(),
            self.tasks.entries(),
        ])
    }

    fn set_enabled(&self, entry: &StartupEntry, enabled: bool) -> Result<(), StartupError> {
        match entry.source {
            rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce => {
                self.registry.set_enabled(entry, enabled)
            }
            rbu_core::StartupSource::StartupFolder => self.folders.set_enabled(entry, enabled),
            rbu_core::StartupSource::ScheduledTask => self.tasks.set_enabled(entry, enabled),
        }
    }

    fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        match entry.source {
            rbu_core::StartupSource::Run | rbu_core::StartupSource::RunOnce => {
                self.registry.delete(entry)
            }
            rbu_core::StartupSource::StartupFolder => self.folders.delete(entry),
            rbu_core::StartupSource::ScheduledTask => self.tasks.delete(entry),
        }
    }
}

fn merge<const N: usize>(listings: [StartupListing; N]) -> StartupListing {
    let mut merged = StartupListing::default();
    for listing in listings {
        merged.entries.extend(listing.entries);
        merged.failures.extend(listing.failures);
    }
    merged
}
