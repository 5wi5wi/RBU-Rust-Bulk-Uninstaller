use std::collections::{BTreeMap, BTreeSet};

use rbu_core::{
    AppEntry, AppSource, Architecture, CertificateStatus, InstallerType, QuietSupport,
    RegistryHive, RegistryView,
};
use time::Date;

use crate::state::filters::Filters;
use crate::state::sort::{sort_indices, source_label, SortKey, SortSpec};

#[derive(Default)]
pub struct AppListModel {
    pub apps: Vec<AppEntry>,
    pub search: String,
    pub filters: Filters,
    pub sort: SortSpec,
    pub filtered_indices: Vec<usize>,
    pub selected: BTreeSet<String>,
    /// Row shown in the inspector. Distinct from the uninstall selection.
    pub focused: Option<String>,
    pub notes: BTreeMap<String, String>,
    /// Registry-sourced apps whose uninstaller is missing; drives the removal action.
    pub dead_registry: BTreeSet<String>,
    /// Apps the user hid from the Applications list.
    pub hidden: BTreeSet<String>,
    /// `true` while the Hidden tab owns the table: the filter flips to hidden-only.
    pub show_hidden: bool,
    /// Bumped whenever the visible/ordered set changes, so derived views can cache.
    pub revision: u64,
    haystacks: Vec<String>,
}

impl AppListModel {
    pub fn set_apps(&mut self, apps: Vec<AppEntry>) {
        self.apps = apps;
        self.apply_persisted_notes();
        self.rebuild_haystacks();
        let existing: BTreeSet<&str> = self.apps.iter().map(|app| app.id.as_str()).collect();
        self.selected.retain(|id| existing.contains(id.as_str()));
        self.dead_registry
            .retain(|id| existing.contains(id.as_str()));
        self.recompute();
    }

    pub fn set_dead_registry(&mut self, ids: BTreeSet<String>) {
        let existing: BTreeSet<&str> = self.apps.iter().map(|app| app.id.as_str()).collect();
        self.dead_registry = ids
            .into_iter()
            .filter(|id| existing.contains(id.as_str()))
            .collect();
        self.recompute();
    }

    pub fn is_dead_registry(&self, id: &str) -> bool {
        self.dead_registry.contains(id)
    }

    pub fn set_hidden(&mut self, hidden: BTreeSet<String>) {
        self.hidden = hidden;
        self.recompute();
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.contains(id)
    }

    /// Hides installed apps and drops them from the selection so a bulk uninstall
    /// can never reach an app the user just removed from the list.
    pub fn hide_apps(&mut self, ids: &[String]) {
        let existing: BTreeSet<&str> = self.apps.iter().map(|app| app.id.as_str()).collect();
        for id in ids.iter().filter(|id| existing.contains(id.as_str())) {
            self.hidden.insert(id.clone());
            self.selected.remove(id);
        }
        self.recompute();
    }

    pub fn unhide_apps(&mut self, ids: &[String]) {
        for id in ids {
            self.hidden.remove(id);
        }
        self.recompute();
    }

    /// Hidden apps that are currently installed; drives the tab count.
    pub fn hidden_count(&self) -> usize {
        self.apps
            .iter()
            .filter(|app| self.hidden.contains(&app.id))
            .count()
    }

    pub fn set_search(&mut self, search: String) {
        self.search = search;
        self.recompute();
    }

    pub fn sort_by(&mut self, key: SortKey) {
        self.sort.toggle(key);
        self.recompute();
    }

    pub fn recompute(&mut self) {
        let terms: Vec<String> = self
            .search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.filtered_indices = (0..self.apps.len())
            .filter(|index| {
                let app = &self.apps[*index];
                self.hidden.contains(&app.id) == self.show_hidden
                    && self
                        .filters
                        .matches_with_dead(app, self.dead_registry.contains(&app.id))
                    && terms.iter().all(|term| {
                        self.haystacks
                            .get(*index)
                            .is_some_and(|hay| hay.contains(term))
                    })
            })
            .collect();
        sort_indices(
            &self.apps,
            &mut self.filtered_indices,
            &self.sort,
            &self.notes,
        );
        let visible: BTreeSet<&str> = self
            .filtered_indices
            .iter()
            .map(|index| self.apps[*index].id.as_str())
            .collect();
        self.selected.retain(|id| visible.contains(id.as_str()));
        self.focused = self
            .focused
            .take()
            .filter(|id| visible.contains(id.as_str()));
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn focus(&mut self, id: &str) {
        self.focused = Some(id.to_owned());
    }

    pub fn focused_app(&self) -> Option<&AppEntry> {
        self.focused.as_deref().and_then(|id| self.app(id))
    }

    pub fn toggle_selection(&mut self, id: &str) {
        if self.selected.contains(id) {
            self.selected.remove(id);
        } else {
            self.selected.insert(id.to_owned());
        }
    }

    pub fn select_only(&mut self, id: &str) {
        self.selected.clear();
        self.selected.insert(id.to_owned());
    }

    pub fn select_all_filtered(&mut self) {
        for index in &self.filtered_indices {
            self.selected.insert(self.apps[*index].id.clone());
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub fn visible_count(&self) -> usize {
        self.filtered_indices.len()
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn selected_size_bytes(&self) -> u64 {
        self.apps
            .iter()
            .filter(|app| self.selected.contains(&app.id))
            .filter_map(|app| app.estimated_size_bytes)
            .sum()
    }

    pub fn selected_apps(&self) -> Vec<AppEntry> {
        self.apps
            .iter()
            .filter(|app| self.selected.contains(&app.id))
            .cloned()
            .collect()
    }

    pub fn app(&self, id: &str) -> Option<&AppEntry> {
        self.apps.iter().find(|app| app.id == id)
    }

    pub fn note_for<'a>(&'a self, app: &'a AppEntry) -> Option<&'a str> {
        self.notes
            .get(&app.id)
            .map(String::as_str)
            .or(app.custom_note.as_deref())
            .filter(|value| !value.trim().is_empty())
    }

    pub fn load_notes(&mut self, notes: BTreeMap<String, String>) {
        self.notes = notes;
        self.apply_persisted_notes();
        self.rebuild_haystacks();
        self.recompute();
    }

    pub fn set_note(&mut self, app_id: &str, note: String) {
        let trimmed = note.trim().to_owned();
        if trimmed.is_empty() {
            self.notes.remove(app_id);
        } else {
            self.notes.insert(app_id.to_owned(), trimmed.clone());
        }
        if let Some(app) = self.apps.iter_mut().find(|app| app.id == app_id) {
            app.custom_note = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        }
        self.rebuild_haystacks();
        self.recompute();
    }

    fn apply_persisted_notes(&mut self) {
        for app in &mut self.apps {
            if let Some(note) = self.notes.get(&app.id) {
                app.custom_note = if note.trim().is_empty() {
                    None
                } else {
                    Some(note.clone())
                };
            }
        }
    }

    fn rebuild_haystacks(&mut self) {
        self.haystacks = self
            .apps
            .iter()
            .map(|app| {
                let mut haystack = String::new();
                haystack.push_str(&app.display_name);
                haystack.push('\n');
                if let Some(publisher) = &app.publisher {
                    haystack.push_str(publisher);
                    haystack.push('\n');
                }
                if let Some(location) = &app.install_location {
                    haystack.push_str(&location.to_string_lossy());
                    haystack.push('\n');
                }
                haystack.push_str(source_label(app.source));
                haystack.push('\n');
                haystack.push_str(&app.id);
                haystack.push('\n');
                if let Some(note) = self.notes.get(&app.id).or(app.custom_note.as_ref()) {
                    haystack.push_str(note);
                }
                haystack.to_lowercase()
            })
            .collect();
    }
}

pub fn format_size(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return "—".into();
    };
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_date(date: Option<Date>) -> String {
    date.map_or_else(
        || "—".into(),
        |date| {
            format!(
                "{:04}-{:02}-{:02}",
                date.year(),
                u8::from(date.month()),
                date.day()
            )
        },
    )
}

pub fn certificate_label(status: CertificateStatus) -> &'static str {
    match status {
        CertificateStatus::Valid => "Signed",
        CertificateStatus::Invalid => "Invalid signature",
        CertificateStatus::Unsigned => "Unsigned",
        CertificateStatus::Unchecked => "Unchecked",
    }
}

pub fn quiet_label(support: QuietSupport) -> &'static str {
    match support {
        QuietSupport::Supported => "Quiet",
        QuietSupport::Uncertain => "Maybe quiet",
        QuietSupport::Unsupported => "Interactive",
        QuietSupport::Unknown => "Unknown",
    }
}

pub fn installer_label(installer: InstallerType) -> &'static str {
    match installer {
        InstallerType::Msi => "MSI",
        InstallerType::InnoSetup => "Inno Setup",
        InstallerType::Nsis => "NSIS",
        InstallerType::InstallShield => "InstallShield",
        InstallerType::Squirrel => "Squirrel",
        InstallerType::Burn => "Burn",
        InstallerType::AppX => "AppX",
        InstallerType::Steam => "Steam",
        InstallerType::Scoop => "Scoop",
        InstallerType::Chocolatey => "Chocolatey",
        InstallerType::Winget => "Winget",
        InstallerType::Portable => "Portable",
        InstallerType::Unknown => "Unknown",
    }
}

pub fn architecture_label(architecture: Architecture) -> &'static str {
    match architecture {
        Architecture::X64 => "x64",
        Architecture::X86 => "x86",
        Architecture::Arm64 => "ARM64",
        Architecture::Neutral => "Neutral",
    }
}

pub fn source_name(source: AppSource) -> &'static str {
    source_label(source)
}

/// Registry location behind a registry-sourced app, formatted for copy and display.
pub fn registry_path(app: &AppEntry) -> Option<String> {
    let key = app.registry_key.as_ref()?;
    let hive = match key.hive {
        RegistryHive::Hklm => "HKLM",
        RegistryHive::Hkcu => "HKCU",
    };
    let view = match key.view {
        RegistryView::Native64 => "",
        RegistryView::Native32 => " (32-bit)",
    };
    Some(format!("{hive}{view}\\{}", key.path))
}

#[cfg(test)]
mod tests {
    use super::{format_size, AppListModel};
    use crate::state::sort::SortKey;
    use rbu_core::{AppEntry, AppSource, CertificateStatus};

    fn app(name: &str) -> AppEntry {
        AppEntry::new(name, name, AppSource::Registry)
    }

    fn model() -> AppListModel {
        let mut model = AppListModel::default();
        let mut system = AppEntry::new("system", "System", AppSource::Registry);
        system.is_system_component = true;
        model.set_apps(vec![app("Beta"), app("Alpha"), system]);
        model
    }

    #[test]
    fn revision_tracks_visible_set_not_focus() {
        let mut model = model();
        let start = model.revision;
        model.focus("Alpha");
        model.toggle_selection("Alpha");
        assert_eq!(model.revision, start);
        model.set_search("alp".into());
        assert!(model.revision > start);
        let searched = model.revision;
        model.sort_by(SortKey::Name);
        assert!(model.revision > searched);
    }

    #[test]
    fn search_matches_name_and_terms() {
        let mut model = model();
        model.set_search("alp".into());
        assert_eq!(model.visible_count(), 1);
        assert_eq!(model.apps[model.filtered_indices[0]].display_name, "Alpha");
    }

    #[test]
    fn hides_system_components_by_default() {
        let model = model();
        assert_eq!(model.visible_count(), 2);
    }

    #[test]
    fn sorting_and_selection_survive_refresh() {
        let mut model = model();
        model.select_all_filtered();
        assert_eq!(model.selected_count(), 2);
        model.sort_by(SortKey::Name);
        assert_eq!(model.selected_count(), 2);
        model.set_search("alpha".into());
        assert_eq!(model.selected_count(), 1);
    }

    #[test]
    fn diagnostics_narrow_the_table() {
        let mut model = model();
        model.filters.unsigned_only = true;
        model.recompute();
        assert_eq!(model.visible_count(), 0);
        model.apps[0].certificate_status = CertificateStatus::Unsigned;
        model.recompute();
        assert_eq!(model.visible_count(), 1);
    }

    #[test]
    fn dead_registry_entries_join_invalid_filter() {
        let mut model = model();
        model.apps[0].uninstall_string = Some("unins000.exe".into());
        model.filters.invalid_only = true;
        model.recompute();
        assert_eq!(model.visible_count(), 1);
        model.set_dead_registry(["Beta".to_string()].into_iter().collect());
        assert!(model.is_dead_registry("Beta"));
        assert_eq!(model.visible_count(), 2);
    }

    #[test]
    fn focus_clears_when_filtered_out() {
        let mut model = model();
        model.focus("Beta");
        assert_eq!(model.focused_app().map(|app| app.id.as_str()), Some("Beta"));
        model.set_search("alpha".into());
        assert!(model.focused_app().is_none());
    }

    #[test]
    fn refresh_drops_stale_selection_and_inspector_target() {
        let mut model = model();
        model.select_all_filtered();
        model.focus("Beta");
        model.set_apps(vec![app("Alpha")]);
        assert_eq!(
            model
                .selected
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["Alpha"]
        );
        assert!(model.focused.is_none());
    }

    #[test]
    fn notes_participate_in_search() {
        let mut model = model();
        model.set_note("Beta", "custom marker".into());
        model.set_search("marker".into());
        assert_eq!(model.visible_count(), 1);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(None), "—");
        assert_eq!(format_size(Some(512)), "512 B");
        assert_eq!(format_size(Some(1536)), "1.5 KB");
    }

    #[test]
    fn hiding_an_app_removes_it_from_the_applications_view() {
        let mut model = model();
        let before = model.revision;
        model.select_all_filtered();
        model.focus("Beta");

        model.hide_apps(&["Beta".to_string()]);

        assert!(model.is_hidden("Beta"));
        assert_eq!(model.hidden_count(), 1);
        assert_eq!(model.visible_count(), 1);
        assert_eq!(model.apps[model.filtered_indices[0]].id, "Alpha");
        assert!(!model.selected.contains("Beta"));
        assert!(model.focused.is_none());
        assert!(model.revision > before, "derived views must see the change");
    }

    #[test]
    fn hidden_view_lists_only_hidden_installed_apps() {
        let mut model = model();
        model.hide_apps(&["Beta".to_string()]);
        model.show_hidden = true;
        model.recompute();

        assert_eq!(model.visible_count(), 1);
        assert_eq!(model.apps[model.filtered_indices[0]].id, "Beta");

        // A persisted id whose app is no longer installed stays out of the table.
        model.hidden.insert("Gone".into());
        model.recompute();
        assert_eq!(model.visible_count(), 1);
        assert_eq!(model.hidden_count(), 1);
    }

    #[test]
    fn unhiding_returns_the_app_to_the_applications_view() {
        let mut model = model();
        model.hide_apps(&["Beta".to_string()]);
        model.show_hidden = true;
        model.recompute();

        model.unhide_apps(&["Beta".to_string()]);

        assert!(!model.is_hidden("Beta"));
        assert_eq!(model.visible_count(), 0, "the Hidden tab is empty again");

        model.show_hidden = false;
        model.recompute();
        assert_eq!(model.visible_count(), 2);
        assert_eq!(model.hidden_count(), 0);
    }

    #[test]
    fn hiding_a_row_that_is_not_installed_is_a_no_op() {
        let mut model = model();
        model.hide_apps(&["Ghost".to_string()]);
        assert!(!model.is_hidden("Ghost"));
        assert_eq!(model.hidden_count(), 0);
    }
}
