use std::cmp::Ordering;
use std::collections::BTreeMap;

use rbu_core::{AppEntry, AppSource, CertificateStatus, QuietSupport};
use serde::{Deserialize, Serialize};

use crate::i18n::UiLanguage;
use crate::state::search_query::{MatchRank, PreparedSearchFields};
use crate::state::startup::{StartupLinkIndex, StartupPresence};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Name,
    Publisher,
    Version,
    Size,
    InstallDate,
    Source,
    Certificate,
    Quiet,
    Boot,
    Note,
}

/// Direction of a column sort.
///
/// [`SortSpec`] keeps its `ascending` bool for persisted compatibility; new
/// sortable views spell the same state out so a direction can be compared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

impl SortDirection {
    pub fn is_ascending(self) -> bool {
        matches!(self, Self::Asc)
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SortSpec {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            ascending: true,
        }
    }
}

impl SortSpec {
    pub fn toggle(&mut self, key: SortKey) {
        if self.key == key {
            self.ascending = !self.ascending;
        } else {
            self.key = key;
            self.ascending = true;
        }
    }
}

pub fn sort_indices(
    apps: &[AppEntry],
    indices: &mut [usize],
    spec: &SortSpec,
    notes: &BTreeMap<String, String>,
    startup_links: &StartupLinkIndex,
    lang: UiLanguage,
) {
    sort_indices_impl(apps, indices, spec, notes, startup_links, None, None, lang);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sort_indices_prepared(
    apps: &[AppEntry],
    indices: &mut [usize],
    spec: &SortSpec,
    notes: &BTreeMap<String, String>,
    startup_links: &StartupLinkIndex,
    search_fields: &[PreparedSearchFields],
    search_ranks: Option<&[MatchRank]>,
    lang: UiLanguage,
) {
    sort_indices_impl(
        apps,
        indices,
        spec,
        notes,
        startup_links,
        Some(search_fields),
        search_ranks,
        lang,
    );
}

#[allow(clippy::too_many_arguments)]
fn sort_indices_impl(
    apps: &[AppEntry],
    indices: &mut [usize],
    spec: &SortSpec,
    notes: &BTreeMap<String, String>,
    startup_links: &StartupLinkIndex,
    search_fields: Option<&[PreparedSearchFields]>,
    search_ranks: Option<&[MatchRank]>,
    lang: UiLanguage,
) {
    let rank_order = |left: usize, right: usize| {
        search_ranks
            .filter(|ranks| ranks.len() > left.max(right))
            .map_or(Ordering::Equal, |ranks| ranks[left].cmp(&ranks[right]))
    };
    if spec.key == SortKey::Name {
        indices.sort_by(|left_index, right_index| {
            let left = &apps[*left_index];
            let right = &apps[*right_index];
            let ordering = match search_fields {
                Some(fields) if fields.len() == apps.len() => fields[*left_index]
                    .name_lower()
                    .cmp(fields[*right_index].name_lower()),
                _ => rbu_core::util::cmp_ignore_case(&left.display_name, &right.display_name),
            };
            let ordering = if spec.ascending {
                ordering
            } else {
                ordering.reverse()
            };
            rank_order(*left_index, *right_index)
                .then(ordering)
                .then_with(|| left.id.cmp(&right.id))
        });
        return;
    }
    indices.sort_by(|left_index, right_index| {
        let left = &apps[*left_index];
        let right = &apps[*right_index];
        let ordering = compare(left, right, spec.key, notes, startup_links, lang);
        let ordering = if spec.ascending {
            ordering
        } else {
            ordering.reverse()
        };
        rank_order(*left_index, *right_index)
            .then(ordering)
            .then_with(|| rbu_core::util::cmp_ignore_case(&left.display_name, &right.display_name))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn compare(
    left: &AppEntry,
    right: &AppEntry,
    key: SortKey,
    notes: &BTreeMap<String, String>,
    startup_links: &StartupLinkIndex,
    lang: UiLanguage,
) -> Ordering {
    match key {
        SortKey::Name => rbu_core::util::cmp_ignore_case(&left.display_name, &right.display_name),
        SortKey::Publisher => optional_text(left.publisher.as_deref(), right.publisher.as_deref()),
        SortKey::Version => optional_text(left.version.as_deref(), right.version.as_deref()),
        SortKey::Size => optional_value(left.footprint_bytes(), right.footprint_bytes()),
        SortKey::InstallDate => optional_value(left.install_date, right.install_date),
        SortKey::Source => source_label(left.source, lang).cmp(source_label(right.source, lang)),
        SortKey::Certificate => certificate_rank(left.certificate_status)
            .cmp(&certificate_rank(right.certificate_status)),
        SortKey::Quiet => quiet_rank(left.quiet_support).cmp(&quiet_rank(right.quiet_support)),
        SortKey::Boot => boot_rank(startup_links.presence(&left.id))
            .cmp(&boot_rank(startup_links.presence(&right.id))),
        SortKey::Note => optional_text(note(left, notes), note(right, notes)),
    }
}

fn note<'a>(app: &'a AppEntry, notes: &'a BTreeMap<String, String>) -> Option<&'a str> {
    notes
        .get(&app.id)
        .map(String::as_str)
        .or(app.custom_note.as_deref())
        .filter(|value| !value.trim().is_empty())
}

fn optional_text(left: Option<&str>, right: Option<&str>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => rbu_core::util::cmp_ignore_case(left, right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn optional_value<T: Ord>(left: Option<T>, right: Option<T>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn certificate_rank(status: CertificateStatus) -> u8 {
    match status {
        CertificateStatus::Valid | CertificateStatus::ValidWithRevocation => 0,
        CertificateStatus::Invalid => 1,
        CertificateStatus::Tampered => 2,
        CertificateStatus::Unsigned => 3,
        CertificateStatus::Unchecked => 4,
    }
}

fn quiet_rank(support: QuietSupport) -> u8 {
    match support {
        QuietSupport::Supported => 0,
        QuietSupport::Uncertain => 1,
        QuietSupport::Unsupported => 2,
        QuietSupport::Unknown => 3,
    }
}

/// Ascending Boot order surfaces apps that start with Windows first, then
/// linked-but-disabled entries, with unlinked apps last.
fn boot_rank(presence: StartupPresence) -> u8 {
    match presence {
        StartupPresence::Enabled(_) => 0,
        StartupPresence::Disabled => 1,
        StartupPresence::None => 2,
    }
}

pub fn source_label(source: AppSource, lang: crate::i18n::UiLanguage) -> &'static str {
    use crate::i18n::{self, TextKey};
    match source {
        AppSource::Registry => i18n::t(lang, TextKey::CommonRegistry),
        AppSource::Msi => "MSI",
        AppSource::AppX => i18n::t(lang, TextKey::SortStore),
        AppSource::Winget => i18n::t(lang, TextKey::CommonWinget),
        AppSource::Scoop => i18n::t(lang, TextKey::CommonScoop),
        AppSource::Chocolatey => i18n::t(lang, TextKey::CommonChocolatey),
        AppSource::Steam => i18n::t(lang, TextKey::CommonSteam),
        AppSource::Epic => i18n::t(lang, TextKey::CommonEpic),
        AppSource::Gog => "GOG",
        AppSource::Ea => "EA",
        AppSource::Ubisoft => i18n::t(lang, TextKey::CommonUbisoft),
        AppSource::Orphaned => i18n::t(lang, TextKey::CommonOrphaned),
        AppSource::WindowsFeature => i18n::t(lang, TextKey::CommonWindowsFeature),
        AppSource::WindowsUpdate => i18n::t(lang, TextKey::CommonWindowsUpdate),
    }
}

/// Raw counterpart of [`source_label`], for filling into another template.
pub fn source_label_raw(source: AppSource, lang: crate::i18n::UiLanguage) -> &'static str {
    use crate::i18n::{self, TextKey};
    match source {
        AppSource::Registry => i18n::raw_t(lang, TextKey::CommonRegistry),
        AppSource::Msi => "MSI",
        AppSource::AppX => i18n::raw_t(lang, TextKey::SortStore),
        AppSource::Winget => i18n::raw_t(lang, TextKey::CommonWinget),
        AppSource::Scoop => i18n::raw_t(lang, TextKey::CommonScoop),
        AppSource::Chocolatey => i18n::raw_t(lang, TextKey::CommonChocolatey),
        AppSource::Steam => i18n::raw_t(lang, TextKey::CommonSteam),
        AppSource::Epic => i18n::raw_t(lang, TextKey::CommonEpic),
        AppSource::Gog => "GOG",
        AppSource::Ea => "EA",
        AppSource::Ubisoft => i18n::raw_t(lang, TextKey::CommonUbisoft),
        AppSource::Orphaned => i18n::raw_t(lang, TextKey::CommonOrphaned),
        AppSource::WindowsFeature => i18n::raw_t(lang, TextKey::CommonWindowsFeature),
        AppSource::WindowsUpdate => i18n::raw_t(lang, TextKey::CommonWindowsUpdate),
    }
}

#[cfg(test)]
mod tests {
    use super::{sort_indices, SortKey, SortSpec};
    use crate::i18n::UiLanguage;
    use crate::state::startup::StartupLinkIndex;
    use rbu_core::util::InstallOwnerIndex;
    use rbu_core::{AppEntry, AppSource, StartupEntry, StartupScope, StartupSource};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn app(name: &str, size: Option<u64>) -> AppEntry {
        let mut app = AppEntry::new(name, name, AppSource::Registry);
        app.estimated_size_bytes = size;
        app
    }

    #[test]
    fn sorts_names_case_insensitively() {
        let apps = vec![app("beta", None), app("Alpha", None)];
        let mut indices = vec![0, 1];
        sort_indices(
            &apps,
            &mut indices,
            &SortSpec::default(),
            &BTreeMap::new(),
            &StartupLinkIndex::default(),
            UiLanguage::En,
        );
        assert_eq!(indices, vec![1, 0]);
    }

    #[test]
    fn none_sizes_sort_last() {
        let apps = vec![app("b", None), app("a", Some(10))];
        let mut indices = vec![0, 1];
        sort_indices(
            &apps,
            &mut indices,
            &SortSpec {
                key: SortKey::Size,
                ascending: true,
            },
            &BTreeMap::new(),
            &StartupLinkIndex::default(),
            UiLanguage::En,
        );
        assert_eq!(indices, vec![1, 0]);
    }

    #[test]
    fn boot_sort_orders_enabled_then_disabled_then_none() {
        let mut apps = vec![
            AppEntry::new("none", "None", AppSource::Registry),
            AppEntry::new("disabled", "Disabled", AppSource::Registry),
            AppEntry::new("enabled", "Enabled", AppSource::Registry),
        ];
        for (index, app) in apps.iter_mut().enumerate() {
            app.install_location = Some(PathBuf::from(format!(r"C:\Apps\boot{index}")));
        }
        let owners = InstallOwnerIndex::build(apps.iter().map(|app| {
            (
                app.id.clone(),
                app.display_name.clone(),
                app.install_location.clone(),
            )
        }));
        let entry = |id: &str, app: &str, enabled: bool| {
            StartupEntry::new(
                id,
                format!(r"C:\Apps\{app}\{id}.exe"),
                StartupSource::Run,
                StartupScope::User,
                enabled,
                "HKCU\\...\\Run",
            )
        };
        let links = StartupLinkIndex::build(
            &[
                entry("e1", "boot2", true),
                entry("e2", "boot2", true),
                entry("e3", "boot1", false),
            ],
            &owners,
            UiLanguage::En,
        );
        let mut indices = vec![0, 1, 2];
        sort_indices(
            &apps,
            &mut indices,
            &SortSpec {
                key: SortKey::Boot,
                ascending: true,
            },
            &BTreeMap::new(),
            &links,
            UiLanguage::En,
        );
        assert_eq!(indices, vec![2, 1, 0]);
        sort_indices(
            &apps,
            &mut indices,
            &SortSpec {
                key: SortKey::Boot,
                ascending: false,
            },
            &BTreeMap::new(),
            &links,
            UiLanguage::En,
        );
        assert_eq!(indices, vec![0, 1, 2]);
    }

    #[test]
    fn toggling_reverses_same_key() {
        let mut spec = SortSpec::default();
        spec.toggle(SortKey::Name);
        assert!(!spec.ascending);
        spec.toggle(SortKey::Size);
        assert_eq!(spec.key, SortKey::Size);
        assert!(spec.ascending);
    }
}
