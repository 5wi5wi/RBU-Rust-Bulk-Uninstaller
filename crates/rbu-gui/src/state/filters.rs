use rbu_core::{AppEntry, AppSource, CertificateStatus};
use serde::{Deserialize, Serialize};

/// Local, user-assigned safety/bloatware label for an installed app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppTag {
    Safe,
    Bloatware,
    Caution,
}

impl AppTag {
    pub const ALL: [Self; 3] = [Self::Safe, Self::Bloatware, Self::Caution];

    pub fn label(self) -> &'static str {
        match self {
            Self::Safe => "Safe",
            Self::Bloatware => "Bloatware",
            Self::Caution => "Caution",
        }
    }
}

/// Source-filter order and labels in the Applications toolbar dropdown.
pub const SOURCE_FILTERS: [(AppSource, &str); 12] = [
    (AppSource::Registry, "Registry"),
    (AppSource::Msi, "MSI"),
    (AppSource::AppX, "Store/AppX"),
    (AppSource::Winget, "Winget"),
    (AppSource::Scoop, "Scoop"),
    (AppSource::Chocolatey, "Chocolatey"),
    (AppSource::Steam, "Steam"),
    (AppSource::Epic, "Epic"),
    (AppSource::Gog, "GOG"),
    (AppSource::Ea, "EA"),
    (AppSource::Ubisoft, "Ubisoft"),
    (AppSource::Orphaned, "Orphaned"),
];

/// Visibility toggles for the app table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub hide_system: bool,
    pub show_store: bool,
    pub show_orphaned: bool,
    /// Diagnostic filter: when true, show only apps with no usable uninstall command.
    pub invalid_only: bool,
    /// Diagnostic filter: when true, show only unsigned apps.
    pub unsigned_only: bool,
    /// Diagnostic filter: when true, show only apps the user protected.
    pub protected_only: bool,
    /// Source-filter selection; empty means every provider source is shown.
    pub sources: Vec<AppSource>,
    /// Drive-filter selection (normalized ASCII drive letters); empty means
    /// every detected drive is shown.
    #[serde(default)]
    pub drives: Vec<char>,
    /// Optional local tag filter; `None` shows every app regardless of tags.
    #[serde(default)]
    pub tag_filter: Option<AppTag>,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            hide_system: true,
            show_store: true,
            show_orphaned: true,
            invalid_only: false,
            unsigned_only: false,
            protected_only: false,
            sources: Vec::new(),
            drives: Vec::new(),
            tag_filter: None,
        }
    }
}

impl Filters {
    /// Toggles that differ from the defaults, for the "Clear filters" affordance.
    pub fn active_count(&self) -> usize {
        usize::from(!self.hide_system)
            + usize::from(!self.show_store)
            + usize::from(!self.show_orphaned)
            + usize::from(self.invalid_only)
            + usize::from(self.unsigned_only)
            + usize::from(self.protected_only)
            + usize::from(!self.sources.is_empty())
            + usize::from(!self.drives.is_empty())
            + usize::from(self.tag_filter.is_some())
    }

    pub fn toggle_source(&mut self, source: AppSource) {
        if let Some(position) = self.sources.iter().position(|selected| *selected == source) {
            self.sources.remove(position);
        } else {
            self.sources.push(source);
        }
    }

    pub fn clear_sources(&mut self) {
        self.sources.clear();
    }

    pub fn toggle_drive(&mut self, drive: char) {
        let drive = drive.to_ascii_uppercase();
        if let Some(position) = self.drives.iter().position(|selected| *selected == drive) {
            self.drives.remove(position);
        } else {
            self.drives.push(drive);
        }
    }

    pub fn clear_drives(&mut self) {
        self.drives.clear();
    }

    pub(crate) fn matches_drive(&self, drive: Option<char>) -> bool {
        self.drives.is_empty()
            || drive.is_some_and(|drive| {
                let drive = drive.to_ascii_uppercase();
                self.drives.contains(&drive)
            })
    }

    pub fn matches(&self, app: &AppEntry) -> bool {
        self.matches_with_dead(app, false)
    }

    pub fn matches_with_dead(&self, app: &AppEntry, is_dead: bool) -> bool {
        self.matches_except_sources(app, is_dead)
            && (self.sources.is_empty() || self.sources.contains(&app.source))
            && self.matches_drive(app.install_drive())
    }

    /// All visibility and quick-filter checks except the source whitelist.
    pub(crate) fn matches_except_sources(&self, app: &AppEntry, is_dead: bool) -> bool {
        if self.hide_system && app.is_system_component {
            return false;
        }
        if !self.show_store && app.source == AppSource::AppX {
            return false;
        }
        if !self.show_orphaned && app.is_orphaned {
            return false;
        }
        let orphaned = app.is_orphaned || app.source == AppSource::Orphaned;
        if self.invalid_only && (orphaned || !(invalid_uninstaller(app) || is_dead)) {
            return false;
        }
        if self.unsigned_only && app.certificate_status != CertificateStatus::Unsigned {
            return false;
        }
        true
    }
}

/// Position in [`SOURCE_FILTERS`], in O(1) instead of scanning the table.
pub(crate) fn source_filter_index(source: AppSource) -> Option<usize> {
    Some(match source {
        AppSource::Registry => 0,
        AppSource::Msi => 1,
        AppSource::AppX => 2,
        AppSource::Winget => 3,
        AppSource::Scoop => 4,
        AppSource::Chocolatey => 5,
        AppSource::Steam => 6,
        AppSource::Epic => 7,
        AppSource::Gog => 8,
        AppSource::Ea => 9,
        AppSource::Ubisoft => 10,
        AppSource::Orphaned => 11,
    })
}

/// AppX and Steam use provider-specific removal, so a missing command is not invalid.
pub fn invalid_uninstaller(app: &AppEntry) -> bool {
    if app.is_orphaned || app.source == AppSource::Orphaned {
        return false;
    }
    if matches!(app.source, AppSource::AppX | AppSource::Steam) {
        return false;
    }
    let has_normal = app
        .uninstall_string
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let has_quiet = app
        .quiet_uninstall_string
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    !has_normal && !has_quiet
}

#[cfg(test)]
mod tests {
    use super::{invalid_uninstaller, Filters, SOURCE_FILTERS};
    use rbu_core::{AppEntry, AppSource, CertificateStatus};

    fn app(name: &str) -> AppEntry {
        AppEntry::new(name, name, AppSource::Registry)
    }

    #[test]
    fn defaults_hide_system_but_show_categories() {
        let filters = Filters::default();
        let mut system = app("system");
        system.is_system_component = true;
        assert!(!filters.matches(&system));
        assert!(filters.matches(&app("normal")));
        assert_eq!(filters.active_count(), 0);
    }

    #[test]
    fn active_count_tracks_deviations_from_defaults() {
        let filters = Filters {
            hide_system: false,
            unsigned_only: true,
            ..Default::default()
        };
        assert_eq!(filters.active_count(), 2);
    }

    #[test]
    fn diagnostic_filters_narrow() {
        let filters = Filters {
            invalid_only: true,
            ..Default::default()
        };
        assert!(filters.matches(&app("empty")));
        let mut command = app("with-command");
        command.uninstall_string = Some("unins000.exe".into());
        assert!(!filters.matches(&command));
        assert!(filters.matches_with_dead(&command, true));

        let filters = Filters {
            unsigned_only: true,
            ..Default::default()
        };
        let mut signed = app("signed");
        signed.certificate_status = CertificateStatus::Valid;
        assert!(!filters.matches(&signed));
        let mut unsigned = app("unsigned");
        unsigned.certificate_status = CertificateStatus::Unsigned;
        assert!(filters.matches(&unsigned));
    }

    #[test]
    fn appx_without_command_is_not_invalid() {
        let app = AppEntry::new("appx:x", "Store", AppSource::AppX);
        assert!(!invalid_uninstaller(&app));
        assert!(invalid_uninstaller(&AppEntry::new(
            "reg:x",
            "Registry",
            AppSource::Registry
        )));
    }

    #[test]
    fn invalid_uninstaller_excludes_orphaned_folders_but_matches_broken_registry() {
        let mut orphan_source = AppEntry::new("orphan:1", "Leftover", AppSource::Orphaned);
        orphan_source.is_orphaned = true;
        assert!(!invalid_uninstaller(&orphan_source));

        let mut orphan_registry = app("registered-leftover");
        orphan_registry.is_orphaned = true;
        assert!(!invalid_uninstaller(&orphan_registry));

        let broken_registry = app("broken-registry");
        assert!(invalid_uninstaller(&broken_registry));

        let filters = Filters {
            invalid_only: true,
            ..Default::default()
        };
        assert!(filters.matches(&broken_registry));
        assert!(!filters.matches(&orphan_source));
        assert!(!filters.matches(&orphan_registry));
        assert!(!filters.matches_with_dead(&orphan_source, true));

        let mut missing_executable = app("missing-executable");
        missing_executable.uninstall_string = Some(r"C:\Gone\unins000.exe".into());
        assert!(filters.matches_with_dead(&missing_executable, true));
    }

    #[test]
    fn category_filters_exclude() {
        let mut store = AppEntry::new("appx:x", "Store", AppSource::AppX);
        store.is_orphaned = true;
        let filters = Filters {
            show_store: false,
            show_orphaned: false,
            ..Default::default()
        };
        assert!(!filters.matches(&store));
    }

    #[test]
    fn source_filter_empty_shows_every_provider() {
        let filters = Filters::default();
        assert!(filters.sources.is_empty());
        assert_eq!(SOURCE_FILTERS.len(), 12);
        for (source, label) in SOURCE_FILTERS {
            let app = AppEntry::new("app", "App", source);
            assert!(filters.matches(&app), "default filter hid {label}");
        }
        assert_eq!(filters.active_count(), 0);
    }

    #[test]
    fn source_filter_narrows_and_clears() {
        let mut filters = Filters::default();
        filters.toggle_source(AppSource::Msi);
        filters.toggle_source(AppSource::Steam);
        assert_eq!(filters.active_count(), 1);
        assert!(filters.matches(&AppEntry::new("msi", "MSI", AppSource::Msi)));
        assert!(filters.matches(&AppEntry::new("steam", "Steam", AppSource::Steam)));
        assert!(!filters.matches(&AppEntry::new("reg", "Registry", AppSource::Registry)));

        filters.toggle_source(AppSource::Msi);
        assert!(!filters.matches(&AppEntry::new("msi", "MSI", AppSource::Msi)));
        assert!(filters.matches(&AppEntry::new("steam", "Steam", AppSource::Steam)));

        filters.toggle_source(AppSource::Steam);
        assert!(filters.sources.is_empty());
        assert_eq!(filters.active_count(), 0);
        assert!(filters.matches(&AppEntry::new("reg", "Registry", AppSource::Registry)));

        filters.toggle_source(AppSource::Orphaned);
        filters.clear_sources();
        assert!(filters.sources.is_empty());
        assert!(filters.matches(&AppEntry::new("reg", "Registry", AppSource::Registry)));
    }

    #[test]
    fn drive_filter_narrows_and_clears() {
        let mut filters = Filters::default();
        let mut on_c = app("c-app");
        on_c.install_location = Some(r"C:\Apps\C".into());
        let mut on_d = app("d-app");
        on_d.install_location = Some(r"d:\Apps\D".into());
        let unknown = app("unknown");

        assert!(filters.matches(&on_c));
        assert!(filters.matches(&on_d));
        assert!(filters.matches(&unknown));

        filters.toggle_drive('d');
        assert_eq!(filters.drives, vec!['D']);
        assert_eq!(filters.active_count(), 1);
        assert!(!filters.matches(&on_c));
        assert!(filters.matches(&on_d));
        assert!(!filters.matches(&unknown));

        filters.toggle_drive('C');
        assert_eq!(filters.drives, vec!['D', 'C']);
        assert!(filters.matches(&on_c));
        assert!(filters.matches(&on_d));

        filters.toggle_drive('D');
        assert_eq!(filters.drives, vec!['C']);
        assert!(filters.matches(&on_c));
        assert!(!filters.matches(&on_d));

        filters.toggle_drive('c');
        assert!(filters.drives.is_empty());
        assert_eq!(filters.active_count(), 0);
        assert!(filters.matches(&on_d));

        filters.toggle_drive('E');
        filters.clear_drives();
        assert!(filters.drives.is_empty());
        assert!(filters.matches(&on_d));
    }
}
