//! Deterministic sorting, search and chip filtering for the Startup Manager.
//!
//! Everything here is pure so the table's ordering and row set can be tested
//! without a window; [`StartupView`] memoizes the result for the repaint loop.

use std::cmp::Ordering;

use rbu_core::{StartupEntry, StartupScope, StartupSource};

use crate::state::sort::SortDirection;

/// Sortable columns of the Startup table, in header order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StartupSortColumn {
    Enabled,
    #[default]
    Name,
    Command,
    Source,
    Scope,
}

impl StartupSortColumn {
    pub fn label(self) -> &'static str {
        match self {
            Self::Enabled => "Enabled",
            Self::Name => "Name",
            Self::Command => "Command",
            Self::Source => "Source",
            Self::Scope => "Scope",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartupSort {
    pub column: StartupSortColumn,
    pub direction: SortDirection,
}

impl StartupSort {
    /// Re-selecting the active column reverses it; a new column starts ascending.
    pub fn toggle(&mut self, column: StartupSortColumn) {
        if self.column == column {
            self.direction = self.direction.toggled();
        } else {
            self.column = column;
            self.direction = SortDirection::Asc;
        }
    }
}

/// Quick-filter chips. `enabled` is `Some(true)` for the Enabled chip and
/// `Some(false)` for Disabled; `scope` narrows to one startup scope.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartupFilters {
    pub enabled: Option<bool>,
    pub scope: Option<StartupScope>,
}

impl StartupFilters {
    /// Active chips, for the "Clear filters" affordance.
    pub fn active_count(self) -> usize {
        usize::from(self.enabled.is_some()) + usize::from(self.scope.is_some())
    }

    pub fn matches(self, entry: &StartupEntry) -> bool {
        self.enabled.is_none_or(|enabled| entry.enabled == enabled)
            && self.scope.is_none_or(|scope| entry.scope == scope)
    }
}

pub fn scope_label(scope: StartupScope) -> &'static str {
    match scope {
        StartupScope::User => "User",
        StartupScope::Machine => "Machine",
    }
}

/// Compact pill label: the full [`StartupSource::label`] overflows its column.
pub fn source_label(source: StartupSource) -> &'static str {
    match source {
        StartupSource::Run => "Run",
        StartupSource::RunOnce => "RunOnce",
        StartupSource::StartupFolder => "Folder",
        StartupSource::ScheduledTask => "Task",
    }
}

fn compare(left: &StartupEntry, right: &StartupEntry, column: StartupSortColumn) -> Ordering {
    match column {
        // Ascending puts enabled entries first.
        StartupSortColumn::Enabled => right.enabled.cmp(&left.enabled),
        StartupSortColumn::Name => rbu_core::util::cmp_ignore_case(&left.name, &right.name),
        StartupSortColumn::Command => {
            rbu_core::util::cmp_ignore_case(&left.command, &right.command)
        }
        StartupSortColumn::Source => {
            rbu_core::util::cmp_ignore_case(source_label(left.source), source_label(right.source))
        }
        StartupSortColumn::Scope => {
            rbu_core::util::cmp_ignore_case(scope_label(left.scope), scope_label(right.scope))
        }
    }
}

/// Sorts entry indices in place.
///
/// Only the column comparison is reversed for `Desc`; the case-insensitive
/// name and the stable id always break ties, so equal rows never swap between
/// frames.
pub fn sort_indices(entries: &[StartupEntry], indices: &mut [usize], sort: StartupSort) {
    indices.sort_by(|left, right| {
        let left = &entries[*left];
        let right = &entries[*right];
        let ordering = compare(left, right, sort.column);
        let ordering = if sort.direction.is_ascending() {
            ordering
        } else {
            ordering.reverse()
        };
        ordering
            .then_with(|| rbu_core::util::cmp_ignore_case(&left.name, &right.name))
            .then_with(|| left.id.cmp(&right.id))
    });
}

/// Whitespace-separated terms, all of which must appear in the entry.
fn search_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn matches_search(entry: &StartupEntry, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    // Everything the row shows is searchable, including the pill labels.
    let haystack = format!(
        "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
        entry.name,
        entry.command,
        entry.location,
        source_label(entry.source),
        scope_label(entry.scope)
    )
    .to_lowercase();
    terms.iter().all(|term| haystack.contains(term))
}

/// Filtered, then sorted, row indices for one query/chip/sort combination.
pub fn view_indices(
    entries: &[StartupEntry],
    query: &str,
    filters: StartupFilters,
    sort: StartupSort,
) -> Vec<usize> {
    let terms = search_terms(query);
    let mut indices: Vec<usize> = (0..entries.len())
        .filter(|index| {
            let entry = &entries[*index];
            filters.matches(entry) && matches_search(entry, &terms)
        })
        .collect();
    sort_indices(entries, &mut indices, sort);
    indices
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StartupViewKey {
    revision: u64,
    query: String,
    filters: StartupFilters,
    sort: StartupSort,
}

/// Memoized row indices for the Startup table.
///
/// [`StartupView::sync`] rebuilds only when the listing revision, the query,
/// the chips or the sort change, so a repaint never re-sorts.
#[derive(Debug, Default)]
pub struct StartupView {
    indices: Vec<usize>,
    key: Option<StartupViewKey>,
}

impl StartupView {
    pub fn indices(&self) -> &[usize] {
        &self.indices
    }

    /// Returns `true` when the cached indices were rebuilt.
    pub fn sync(
        &mut self,
        revision: u64,
        entries: &[StartupEntry],
        query: &str,
        filters: StartupFilters,
        sort: StartupSort,
    ) -> bool {
        let key = StartupViewKey {
            revision,
            query: query.to_owned(),
            filters,
            sort,
        };
        if self.key.as_ref() == Some(&key) {
            return false;
        }
        self.indices = view_indices(entries, query, filters, sort);
        self.key = Some(key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{
        sort_indices, source_label, view_indices, StartupFilters, StartupSort, StartupSortColumn,
        StartupView,
    };
    use crate::state::sort::SortDirection;
    use rbu_core::{StartupEntry, StartupScope, StartupSource};

    fn entry(
        name: &str,
        command: &str,
        source: StartupSource,
        scope: StartupScope,
        enabled: bool,
    ) -> StartupEntry {
        let location = format!("{}:{}", source.tag(), name);
        StartupEntry::new(name, command, source, scope, enabled, location)
    }

    fn sample() -> Vec<StartupEntry> {
        vec![
            entry(
                "zeta",
                "C:\\Tools\\zeta.exe --tray",
                StartupSource::Run,
                StartupScope::User,
                false,
            ),
            entry(
                "Alpha",
                "C:\\Program Files\\App\\alpha.exe",
                StartupSource::StartupFolder,
                StartupScope::Machine,
                true,
            ),
            entry(
                "beta",
                "rundll32.exe beta.dll,Run",
                StartupSource::RunOnce,
                StartupScope::User,
                true,
            ),
            entry(
                "alpha",
                "C:\\Windows\\system32\\schtasks.exe",
                StartupSource::ScheduledTask,
                StartupScope::Machine,
                false,
            ),
        ]
    }

    fn names(entries: &[StartupEntry], indices: &[usize]) -> Vec<String> {
        indices
            .iter()
            .map(|index| entries[*index].name.to_lowercase())
            .collect()
    }

    fn sorted(
        entries: &[StartupEntry],
        column: StartupSortColumn,
        direction: SortDirection,
    ) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..entries.len()).collect();
        sort_indices(entries, &mut indices, StartupSort { column, direction });
        indices
    }

    #[test]
    fn enabled_column_puts_enabled_first_ascending() {
        let entries = sample();
        let ascending = sorted(&entries, StartupSortColumn::Enabled, SortDirection::Asc);
        let enabled: Vec<bool> = ascending
            .iter()
            .map(|index| entries[*index].enabled)
            .collect();
        assert_eq!(enabled, vec![true, true, false, false]);
        // Ties inside each group fall back to the case-insensitive name.
        assert_eq!(
            names(&entries, &ascending),
            vec!["alpha", "beta", "alpha", "zeta"]
        );

        let descending = sorted(&entries, StartupSortColumn::Enabled, SortDirection::Desc);
        let enabled: Vec<bool> = descending
            .iter()
            .map(|index| entries[*index].enabled)
            .collect();
        assert_eq!(enabled, vec![false, false, true, true]);
        assert_eq!(
            names(&entries, &descending),
            vec!["alpha", "zeta", "alpha", "beta"]
        );
    }

    #[test]
    fn name_column_is_case_insensitive_both_directions() {
        let entries = sample();
        let ascending = sorted(&entries, StartupSortColumn::Name, SortDirection::Asc);
        assert_eq!(
            names(&entries, &ascending),
            vec!["alpha", "alpha", "beta", "zeta"]
        );
        let descending = sorted(&entries, StartupSortColumn::Name, SortDirection::Desc);
        assert_eq!(
            names(&entries, &descending),
            vec!["zeta", "beta", "alpha", "alpha"]
        );
    }

    #[test]
    fn command_column_is_case_insensitive_both_directions() {
        let entries = sample();
        let ascending = sorted(&entries, StartupSortColumn::Command, SortDirection::Asc);
        let commands: Vec<&str> = ascending
            .iter()
            .map(|index| entries[*index].command.as_str())
            .collect();
        assert_eq!(
            commands,
            vec![
                "C:\\Program Files\\App\\alpha.exe",
                "C:\\Tools\\zeta.exe --tray",
                "C:\\Windows\\system32\\schtasks.exe",
                "rundll32.exe beta.dll,Run",
            ]
        );

        let descending = sorted(&entries, StartupSortColumn::Command, SortDirection::Desc);
        let commands: Vec<&str> = descending
            .iter()
            .map(|index| entries[*index].command.as_str())
            .collect();
        assert_eq!(
            commands,
            vec![
                "rundll32.exe beta.dll,Run",
                "C:\\Windows\\system32\\schtasks.exe",
                "C:\\Tools\\zeta.exe --tray",
                "C:\\Program Files\\App\\alpha.exe",
            ]
        );
    }

    #[test]
    fn source_and_scope_columns_sort_by_their_labels() {
        let entries = sample();
        let by_source = sorted(&entries, StartupSortColumn::Source, SortDirection::Asc);
        let labels: Vec<&str> = by_source
            .iter()
            .map(|index| source_label(entries[*index].source))
            .collect();
        // Folder < Run < RunOnce < Task.
        assert_eq!(labels, vec!["Folder", "Run", "RunOnce", "Task"]);

        let by_scope = sorted(&entries, StartupSortColumn::Scope, SortDirection::Asc);
        assert_eq!(entries[by_scope[0]].scope, StartupScope::Machine);
        assert_eq!(entries[*by_scope.last().unwrap()].scope, StartupScope::User);
        let by_scope = sorted(&entries, StartupSortColumn::Scope, SortDirection::Desc);
        assert_eq!(entries[by_scope[0]].scope, StartupScope::User);
    }

    #[test]
    fn equal_names_keep_a_stable_order() {
        let entries = vec![
            entry(
                "same",
                "b.exe",
                StartupSource::Run,
                StartupScope::User,
                true,
            ),
            entry(
                "same",
                "a.exe",
                StartupSource::Run,
                StartupScope::User,
                true,
            ),
        ];
        let first = sorted(&entries, StartupSortColumn::Name, SortDirection::Asc);
        let second = sorted(&entries, StartupSortColumn::Name, SortDirection::Asc);
        assert_eq!(first, second, "identical rows must not swap between sorts");
        // Different commands prove these really are two distinct rows.
        assert_ne!(entries[first[0]].command, entries[first[1]].command);
    }

    #[test]
    fn toggling_a_column_reverses_and_switching_resets() {
        let mut sort = StartupSort::default();
        assert_eq!(sort.column, StartupSortColumn::Name);
        assert_eq!(sort.direction, SortDirection::Asc);
        sort.toggle(StartupSortColumn::Name);
        assert_eq!(sort.direction, SortDirection::Desc);
        sort.toggle(StartupSortColumn::Command);
        assert_eq!(sort.column, StartupSortColumn::Command);
        assert_eq!(sort.direction, SortDirection::Asc);
    }

    #[test]
    fn chips_filter_enabled_disabled_and_scope() {
        let entries = sample();
        let all = StartupFilters::default();
        assert_eq!(all.active_count(), 0);
        assert_eq!(
            view_indices(&entries, "", all, StartupSort::default()).len(),
            4
        );

        let enabled = StartupFilters {
            enabled: Some(true),
            ..StartupFilters::default()
        };
        assert_eq!(enabled.active_count(), 1);
        let rows = view_indices(&entries, "", enabled, StartupSort::default());
        assert_eq!(names(&entries, &rows), vec!["alpha", "beta"]);

        let disabled_machine = StartupFilters {
            enabled: Some(false),
            scope: Some(StartupScope::Machine),
        };
        assert_eq!(disabled_machine.active_count(), 2);
        let rows = view_indices(&entries, "", disabled_machine, StartupSort::default());
        assert_eq!(names(&entries, &rows), vec!["alpha"]);

        let user_scope = StartupFilters {
            enabled: None,
            scope: Some(StartupScope::User),
        };
        let rows = view_indices(&entries, "", user_scope, StartupSort::default());
        assert_eq!(names(&entries, &rows), vec!["beta", "zeta"]);

        let machine_scope = StartupFilters {
            enabled: None,
            scope: Some(StartupScope::Machine),
        };
        let rows = view_indices(&entries, "", machine_scope, StartupSort::default());
        assert_eq!(names(&entries, &rows), vec!["alpha", "alpha"]);
    }

    #[test]
    fn search_matches_name_command_and_location_case_insensitively() {
        let entries = sample();
        let rows = view_indices(
            &entries,
            "SCHTASKS",
            StartupFilters::default(),
            StartupSort::default(),
        );
        assert_eq!(names(&entries, &rows), vec!["alpha"]);

        let rows = view_indices(
            &entries,
            "zeta",
            StartupFilters::default(),
            StartupSort::default(),
        );
        assert_eq!(names(&entries, &rows), vec!["zeta"]);

        // The location is searchable too.
        let rows = view_indices(
            &entries,
            "scheduled_task",
            StartupFilters::default(),
            StartupSort::default(),
        );
        assert_eq!(names(&entries, &rows), vec!["alpha"]);

        // Terms are AND-ed across the whole entry, like the Applications search.
        let rows = view_indices(
            &entries,
            "rundll32 user",
            StartupFilters::default(),
            StartupSort::default(),
        );
        assert_eq!(names(&entries, &rows), vec!["beta"]);

        let rows = view_indices(
            &entries,
            "rundll32 machine",
            StartupFilters::default(),
            StartupSort::default(),
        );
        assert!(rows.is_empty());
    }

    #[test]
    fn search_and_chips_compose() {
        let entries = sample();
        let filters = StartupFilters {
            enabled: Some(true),
            ..StartupFilters::default()
        };
        let rows = view_indices(&entries, "alpha", filters, StartupSort::default());
        assert_eq!(names(&entries, &rows), vec!["alpha"]);
        let rows = view_indices(&entries, "zeta", filters, StartupSort::default());
        assert!(rows.is_empty(), "the disabled zeta row is filtered out");
    }

    #[test]
    fn view_rebuilds_only_when_its_inputs_change() {
        let entries = sample();
        let mut view = StartupView::default();
        assert!(view.sync(
            1,
            &entries,
            "",
            StartupFilters::default(),
            StartupSort::default()
        ));
        assert_eq!(view.indices().len(), 4);
        // Repeated repaints with identical inputs do no work.
        assert!(!view.sync(
            1,
            &entries,
            "",
            StartupFilters::default(),
            StartupSort::default()
        ));
        assert!(!view.sync(
            1,
            &entries,
            "",
            StartupFilters::default(),
            StartupSort::default()
        ));

        // A refresh bumps the revision even when the query and chips are unchanged.
        assert!(view.sync(
            2,
            &entries,
            "",
            StartupFilters::default(),
            StartupSort::default()
        ));
        assert!(view.sync(
            2,
            &entries,
            "zeta",
            StartupFilters::default(),
            StartupSort::default()
        ));
        assert_eq!(view.indices().len(), 1);

        let disabled = StartupFilters {
            enabled: Some(false),
            ..StartupFilters::default()
        };
        assert!(view.sync(2, &entries, "zeta", disabled, StartupSort::default()));

        let mut sort = StartupSort::default();
        sort.toggle(StartupSortColumn::Name);
        assert!(view.sync(2, &entries, "zeta", disabled, sort));
        assert!(!view.sync(2, &entries, "zeta", disabled, sort));
    }
}
