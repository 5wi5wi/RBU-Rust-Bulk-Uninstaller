//! Persisted Phase 2 view preferences: grouping mode, per-column visibility,
//! and the transient Treemap <-> Table hover-sync hand-off.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::sort::SortKey;

/// Collapsible grouping applied to the Applications table.
#[derive(Debug, Clone, Copy, Default, Hash, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupBy {
    #[default]
    None,
    Recent,
    Source,
    Publisher,
    Certificate,
    InstallDate,
    Size,
}

impl GroupBy {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Recent,
        Self::Source,
        Self::Publisher,
        Self::Certificate,
        Self::InstallDate,
        Self::Size,
    ];

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::None => i18n::t(lang, TextKey::CommonNone),
            Self::Recent => i18n::t(lang, TextKey::CommonNewPrograms),
            Self::Source => i18n::t(lang, TextKey::CommonSource),
            Self::Publisher => i18n::t(lang, TextKey::CommonPublisher),
            Self::Certificate => i18n::t(lang, TextKey::CommonCertificate),
            Self::InstallDate => i18n::t(lang, TextKey::CommonInstallDate),
            Self::Size => i18n::t(lang, TextKey::CommonSize),
        }
    }
}

/// Every reorderable data column in the Applications and Hidden tables.
/// The leading selection checkbox and icon stay pinned on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableColumn {
    Name,
    Publisher,
    Version,
    Size,
    InstallDate,
    Source,
    Certificate,
    Quiet,
    Boot,
}

impl TableColumn {
    pub const COUNT: usize = 9;

    pub const DEFAULT_ORDER: [Self; Self::COUNT] = [
        Self::Name,
        Self::Publisher,
        Self::Version,
        Self::Size,
        Self::InstallDate,
        Self::Source,
        Self::Certificate,
        Self::Quiet,
        Self::Boot,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Publisher => "publisher",
            Self::Version => "version",
            Self::Size => "size",
            Self::InstallDate => "install_date",
            Self::Source => "source",
            Self::Certificate => "certificate",
            Self::Quiet => "quiet",
            Self::Boot => "boot",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "name" => Self::Name,
            "publisher" => Self::Publisher,
            "version" => Self::Version,
            "size" => Self::Size,
            "install_date" => Self::InstallDate,
            "source" => Self::Source,
            "certificate" => Self::Certificate,
            "quiet" => Self::Quiet,
            "boot" => Self::Boot,
            _ => return None,
        })
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::Name => i18n::t(lang, TextKey::CommonName),
            Self::Publisher => i18n::t(lang, TextKey::CommonPublisher),
            Self::Version => i18n::t(lang, TextKey::CommonVersion),
            Self::Size => i18n::t(lang, TextKey::CommonSize),
            Self::InstallDate => i18n::t(lang, TextKey::CommonInstallDate),
            Self::Source => i18n::t(lang, TextKey::CommonSource),
            Self::Certificate => i18n::t(lang, TextKey::CommonCertificate),
            Self::Quiet => i18n::t(lang, TextKey::CommonQuiet),
            Self::Boot => i18n::t(lang, TextKey::CommonBoot),
        }
    }

    pub const fn sort_key(self) -> SortKey {
        match self {
            Self::Name => SortKey::Name,
            Self::Publisher => SortKey::Publisher,
            Self::Version => SortKey::Version,
            Self::Size => SortKey::Size,
            Self::InstallDate => SortKey::InstallDate,
            Self::Source => SortKey::Source,
            Self::Certificate => SortKey::Certificate,
            Self::Quiet => SortKey::Quiet,
            Self::Boot => SortKey::Boot,
        }
    }

    pub const fn right_aligned(self) -> bool {
        matches!(self, Self::Size)
    }
}

/// Persisted display order of the 9 Applications table columns.
/// Always contains every [`TableColumn`] exactly once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColumnOrder([TableColumn; TableColumn::COUNT]);

impl Default for ColumnOrder {
    fn default() -> Self {
        Self(TableColumn::DEFAULT_ORDER)
    }
}

impl ColumnOrder {
    pub fn from_columns(columns: &[TableColumn]) -> Self {
        let mut out = Vec::with_capacity(TableColumn::COUNT);
        for &column in columns {
            if !out.contains(&column) {
                out.push(column);
            }
        }
        for column in TableColumn::DEFAULT_ORDER {
            if !out.contains(&column) {
                out.push(column);
            }
        }
        let array: [TableColumn; TableColumn::COUNT] = out
            .try_into()
            .expect("sanitized column order has exact column count");
        Self(array)
    }

    pub fn as_slice(&self) -> &[TableColumn] {
        &self.0
    }

    /// Reorder `from` into `target_slot` (`0..=visible.len()`) relative to the
    /// currently visible columns while preserving hidden columns' relative order.
    #[must_use]
    pub fn move_visible(
        self,
        from: TableColumn,
        target_slot: usize,
        visible: &[TableColumn],
    ) -> Self {
        if visible.len() < 2 {
            return self;
        }
        let Some(current_visible_index) = visible.iter().position(|&col| col == from) else {
            return self;
        };
        let clamped_slot = target_slot.min(visible.len());
        // Dropping right before or right after the column's own slot is a no-op.
        if clamped_slot == current_visible_index || clamped_slot == current_visible_index + 1 {
            return self;
        }

        let mut list: Vec<TableColumn> = self.0.to_vec();
        let Some(old_pos) = list.iter().position(|&col| col == from) else {
            return self;
        };
        list.remove(old_pos);

        let insert_pos = if clamped_slot >= visible.len() {
            // Place immediately after the last remaining visible column.
            visible
                .iter()
                .rev()
                .find(|&&col| col != from)
                .and_then(|anchor| list.iter().position(|col| col == anchor))
                .map_or(list.len(), |idx| idx + 1)
        } else {
            let anchor = visible[clamped_slot];
            list.iter()
                .position(|&col| col == anchor)
                .unwrap_or(list.len())
        };
        list.insert(insert_pos, from);
        Self::from_columns(&list)
    }
}

impl Serialize for ColumnOrder {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_slice().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ColumnOrder {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Ignore IDs from newer builds instead of rejecting the whole settings file.
        let raw = Vec::<String>::deserialize(deserializer)?;
        let columns: Vec<TableColumn> = raw
            .iter()
            .filter_map(|id| TableColumn::from_id(id))
            .collect();
        Ok(Self::from_columns(&columns))
    }
}

/// User-chosen visibility for every optional Applications table column.
/// Mandatory columns (checkbox, icon, Name, Size) are always shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnVisibility {
    pub publisher: bool,
    pub version: bool,
    pub install_date: bool,
    pub source: bool,
    pub certificate: bool,
    pub quiet: bool,
    pub boot: bool,
}

impl Default for ColumnVisibility {
    fn default() -> Self {
        Self {
            publisher: true,
            version: true,
            install_date: true,
            source: true,
            certificate: true,
            quiet: true,
            boot: true,
        }
    }
}

/// One-frame hand-off between the Treemap and the Applications table.
///
/// The bottom panel paints the Treemap before the central table each frame, so
/// the Treemap reads `table` (written by the previous frame) and writes
/// `treemap`, which the table reads later in the same frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoverSync {
    pub table: Option<String>,
    pub treemap: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_order_sanitizes_duplicates_and_missing_entries() {
        let partial =
            ColumnOrder::from_columns(&[TableColumn::Size, TableColumn::Size, TableColumn::Boot]);
        assert_eq!(partial.as_slice().len(), TableColumn::COUNT);
        assert_eq!(partial.as_slice()[0], TableColumn::Size);
        assert_eq!(partial.as_slice()[1], TableColumn::Boot);
        assert_eq!(partial.as_slice()[2], TableColumn::Name);
        assert_ne!(partial, ColumnOrder::default());
    }

    #[test]
    fn column_order_moves_visible_columns_and_preserves_hidden_relative_positions() {
        let order = ColumnOrder::default();
        // Suppose Publisher and Version are hidden.
        let visible = [
            TableColumn::Name,
            TableColumn::Size,
            TableColumn::InstallDate,
            TableColumn::Source,
            TableColumn::Certificate,
            TableColumn::Quiet,
            TableColumn::Boot,
        ];
        // Dropping Name in its own adjacent slots is a no-op.
        assert_eq!(order.move_visible(TableColumn::Name, 0, &visible), order);
        assert_eq!(order.move_visible(TableColumn::Name, 1, &visible), order);

        // Move Boot to the very front (slot 0).
        let moved_front = order.move_visible(TableColumn::Boot, 0, &visible);
        assert_eq!(moved_front.as_slice()[0], TableColumn::Boot);
        assert_eq!(moved_front.as_slice()[1], TableColumn::Name);
        assert_eq!(moved_front.as_slice()[2], TableColumn::Publisher);

        // Move Name to the end (slot visible.len()).
        let moved_end = order.move_visible(TableColumn::Name, visible.len(), &visible);
        assert_eq!(
            moved_end.as_slice()[TableColumn::COUNT - 1],
            TableColumn::Name
        );
    }

    #[test]
    fn column_order_roundtrips_through_snake_case_json() {
        let custom =
            ColumnOrder::from_columns(&[TableColumn::Source, TableColumn::Name, TableColumn::Size]);
        let json = serde_json::to_string(&custom).unwrap();
        assert!(json.contains("\"install_date\""), "{json}");
        let decoded: ColumnOrder = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, custom);
    }

    #[test]
    fn column_order_ignores_unknown_and_duplicate_ids() {
        let decoded: ColumnOrder =
            serde_json::from_str(r#"["boot","future_column","name","boot"]"#).unwrap();
        assert_eq!(
            decoded,
            ColumnOrder::from_columns(&[TableColumn::Boot, TableColumn::Name])
        );
    }
}
