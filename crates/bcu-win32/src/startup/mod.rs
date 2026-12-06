//! Windows startup entries: Run/RunOnce registry values, Startup folders, and
//! logon/boot/registration scheduled tasks.

mod folder;
mod registry;
mod tasks;

use bcu_core::{StartupEntry, StartupError, StartupListing, StartupStore, SystemPaths};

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
            bcu_core::StartupSource::Run | bcu_core::StartupSource::RunOnce => {
                self.registry.set_enabled(entry, enabled)
            }
            bcu_core::StartupSource::StartupFolder => self.folders.set_enabled(entry, enabled),
            bcu_core::StartupSource::ScheduledTask => self.tasks.set_enabled(entry, enabled),
        }
    }

    fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        match entry.source {
            bcu_core::StartupSource::Run | bcu_core::StartupSource::RunOnce => {
                self.registry.delete(entry)
            }
            bcu_core::StartupSource::StartupFolder => self.folders.delete(entry),
            bcu_core::StartupSource::ScheduledTask => self.tasks.delete(entry),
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
