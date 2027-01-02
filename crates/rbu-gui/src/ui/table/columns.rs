//! Column set for one table width, its drop order, and the weighted widths that
//! grow with the window, plus the checkbox centering shared by header and rows.

use egui::Ui;

use crate::i18n::UiLanguage;
use crate::state::table_prefs::{ColumnOrder, ColumnVisibility, TableColumn};
use crate::ui::column_resize::ColumnSpec;

pub(super) const HEADER_HEIGHT: f32 = 32.0;
pub(super) const ROW_HEIGHT: f32 = 34.0;
/// Wide enough to center the 16px checkbox with even space between it and
/// the card's left border.
pub(super) const CHECKBOX_WIDTH: f32 = 42.0;
pub(super) const ICON_WIDTH: f32 = 26.0;
pub(super) const NAME_MIN: f32 = 160.0;
/// Name's drag floor/ceiling. Auto-fill still uses `NAME_MIN`; a manual drag
/// can shrink below it and widen well past the default share.
pub(super) const NAME_RESIZE_MIN: f32 = 120.0;
pub(super) const NAME_RESIZE_MAX: f32 = 800.0;
/// Interactive resize floor, kept below the layout minimum so the user can
/// shrink a column even when its default width is close to the layout floor.
pub(super) const RESIZE_MIN: f32 = 64.0;
pub(super) const PUBLISHER_MIN: f32 = 64.0;
pub(super) const PUBLISHER_MAX: f32 = 480.0;
pub(super) const VERSION_MIN: f32 = 64.0;
pub(super) const VERSION_MAX: f32 = 480.0;
/// `~999.9 MB` in 11.5px mono plus the 18px right gutter, with font slack.
pub(super) const SIZE_MIN: f32 = 104.0;
pub(super) const SIZE_INITIAL: f32 = 112.0;
pub(super) const SIZE_MAX: f32 = 480.0;
/// Right-hand gutter between the right-aligned Size and the Install date cell.
/// Shared with the history table so both size columns line up.
pub(crate) const SIZE_GUTTER: f32 = 18.0;
/// `~2026-12-31` in 11.5px mono, with font slack.
pub(super) const INSTALL_DATE_MIN: f32 = 88.0;
pub(super) const INSTALL_DATE_INITIAL: f32 = 96.0;
pub(super) const INSTALL_DATE_MAX: f32 = 480.0;
/// Wide enough for `Windows feature` plus pill padding and cell air.
pub(super) const SOURCE_MIN: f32 = 120.0;
pub(super) const SOURCE_MAX: f32 = 480.0;
pub(super) const CERTIFICATE_MIN: f32 = 82.0;
pub(super) const CERTIFICATE_INITIAL: f32 = 112.0;
pub(super) const CERTIFICATE_MAX: f32 = 480.0;
pub(super) const QUIET_MIN: f32 = 80.0;
pub(super) const QUIET_INITIAL: f32 = 84.0;
pub(super) const QUIET_MAX: f32 = 480.0;
/// Localized statuses need room for the longest catalog label in each column
/// (Spanish source, Indonesian certificate, Russian quiet). English keeps the
/// original compact widths.
const SOURCE_MIN_LOCALIZED: f32 = 152.0;
const CERTIFICATE_MIN_LOCALIZED: f32 = 128.0;
const CERTIFICATE_INITIAL_LOCALIZED: f32 = 132.0;
const QUIET_MIN_LOCALIZED: f32 = 100.0;
const QUIET_INITIAL_LOCALIZED: f32 = 104.0;
/// Compact Boot pill: `On` / `On (12)` / `Off` / `None` all share one origin.
pub(super) const BOOT_MIN: f32 = 64.0;
pub(super) const BOOT_INITIAL: f32 = 72.0;
pub(super) const BOOT_MAX: f32 = 360.0;
/// Extra breathing room required while the docked Inspector is open, so the
/// lowest-priority columns auto-hide a little earlier on narrow windows.
pub(super) const INSPECTOR_COMPACT_RESERVE: f32 = 96.0;
/// Matches `ui.spacing().item_spacing.x` from `theme::apply`.
pub(super) const COLUMN_GAP: f32 = 8.0;
/// Minimum width of every optional column plus the mandatory four, gaps included.
/// No weighted slack is handed out until a table is wider than this.
pub(super) const MIN_ALL: f32 = CHECKBOX_WIDTH
    + ICON_WIDTH
    + NAME_MIN
    + PUBLISHER_MIN
    + VERSION_MIN
    + SIZE_MIN
    + INSTALL_DATE_MIN
    + SOURCE_MIN
    + CERTIFICATE_MIN
    + QUIET_MIN
    + BOOT_MIN
    + COLUMN_GAP * 10.0;

fn localized_status_mins(lang: UiLanguage) -> (f32, f32, f32) {
    if lang == UiLanguage::En {
        (SOURCE_MIN, CERTIFICATE_MIN, QUIET_MIN)
    } else {
        (
            SOURCE_MIN_LOCALIZED,
            CERTIFICATE_MIN_LOCALIZED,
            QUIET_MIN_LOCALIZED,
        )
    }
}

fn localized_min_all(lang: UiLanguage) -> f32 {
    let (source, certificate, quiet) = localized_status_mins(lang);
    MIN_ALL - SOURCE_MIN - CERTIFICATE_MIN - QUIET_MIN + source + certificate + quiet
}

/// Optional columns for one table width. Narrowing a width only ever clears
/// flags, so the sets stay strictly nested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TableColumns {
    pub(super) publisher: bool,
    pub(super) version: bool,
    pub(super) install_date: bool,
    pub(super) source: bool,
    pub(super) certificate: bool,
    pub(super) quiet: bool,
    pub(super) boot: bool,
}

impl TableColumns {
    #[cfg(test)]
    pub(super) fn all() -> Self {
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

    #[cfg(test)]
    pub(super) fn min_width(self) -> f32 {
        self.min_width_for(UiLanguage::En)
    }

    pub(super) fn min_width_for(self, lang: UiLanguage) -> f32 {
        let (source_min, certificate_min, quiet_min) = localized_status_mins(lang);
        let mut sum = CHECKBOX_WIDTH + ICON_WIDTH + NAME_MIN + SIZE_MIN;
        let mut count = 4;
        for (visible, width) in [
            (self.publisher, PUBLISHER_MIN),
            (self.version, VERSION_MIN),
            (self.install_date, INSTALL_DATE_MIN),
            (self.source, source_min),
            (self.certificate, certificate_min),
            (self.quiet, quiet_min),
            (self.boot, BOOT_MIN),
        ] {
            if visible {
                sum += width;
                count += 1;
            }
        }
        sum + COLUMN_GAP * (count - 1) as f32
    }

    #[cfg(test)]
    pub(super) fn contains(self, other: Self) -> bool {
        self.mask() & other.mask() == other.mask()
    }

    pub(super) fn is_visible(self, column: TableColumn) -> bool {
        match column {
            TableColumn::Name | TableColumn::Size => true,
            TableColumn::Publisher => self.publisher,
            TableColumn::Version => self.version,
            TableColumn::InstallDate => self.install_date,
            TableColumn::Source => self.source,
            TableColumn::Certificate => self.certificate,
            TableColumn::Quiet => self.quiet,
            TableColumn::Boot => self.boot,
        }
    }

    pub(super) fn ordered_visible(self, order: ColumnOrder) -> Vec<TableColumn> {
        order
            .as_slice()
            .iter()
            .copied()
            .filter(|&column| self.is_visible(column))
            .collect()
    }

    #[cfg(test)]
    pub(super) fn mask(self) -> u32 {
        1 | 1 << 1
            | u32::from(self.publisher) << 2
            | u32::from(self.version) << 3
            | u32::from(self.install_date) << 4
            | u32::from(self.source) << 5
            | u32::from(self.certificate) << 6
            | u32::from(self.quiet) << 7
            | u32::from(self.boot) << 8
    }
}

/// Drop order is fixed: Version -> Quiet -> Source -> Install date -> Publisher
/// -> Certificate -> Boot. Name, Size, checkbox and icon never drop. Widths
/// include inter-column gaps.
#[cfg(test)]
pub(super) fn visible_columns(
    table_width: f32,
    user: ColumnVisibility,
    inspector_open: bool,
) -> TableColumns {
    visible_columns_for(table_width, user, inspector_open, UiLanguage::En)
}

pub(super) fn visible_columns_for(
    table_width: f32,
    user: ColumnVisibility,
    inspector_open: bool,
    lang: UiLanguage,
) -> TableColumns {
    let mut columns = TableColumns {
        publisher: user.publisher,
        version: user.version,
        install_date: user.install_date,
        source: user.source,
        certificate: user.certificate,
        quiet: user.quiet,
        boot: user.boot,
    };
    let budget = if inspector_open {
        table_width - INSPECTOR_COMPACT_RESERVE
    } else {
        table_width
    };
    if budget >= columns.min_width_for(lang) {
        return columns;
    }
    for next in [
        |c: &mut TableColumns| c.version = false,
        |c: &mut TableColumns| c.quiet = false,
        |c: &mut TableColumns| c.source = false,
        |c: &mut TableColumns| c.install_date = false,
        |c: &mut TableColumns| c.publisher = false,
        |c: &mut TableColumns| c.certificate = false,
        |c: &mut TableColumns| c.boot = false,
    ] {
        next(&mut columns);
        if budget >= columns.min_width_for(lang) {
            break;
        }
    }
    columns
}

/// Weighted slack for the columns that grow with the window. Name stays the
/// remainder; these three absorb the rest in fixed proportions.
#[derive(Clone, Copy, Debug)]
pub(super) struct ColumnWidths {
    pub(super) publisher: f32,
    pub(super) version: f32,
    pub(super) size: f32,
    pub(super) install_date: f32,
    pub(super) source: f32,
    pub(super) certificate: f32,
    pub(super) quiet: f32,
    pub(super) boot: f32,
}

#[cfg(test)]
pub(super) fn column_widths(table_width: f32) -> ColumnWidths {
    column_widths_for(table_width, UiLanguage::En)
}

pub(super) fn column_widths_for(table_width: f32, lang: UiLanguage) -> ColumnWidths {
    let slack = (table_width - localized_min_all(lang)).max(0.0);
    let (source_min, certificate_min, quiet_min) = localized_status_mins(lang);
    let (certificate_initial, quiet_initial) = if lang == UiLanguage::En {
        (CERTIFICATE_INITIAL, QUIET_INITIAL)
    } else {
        (CERTIFICATE_INITIAL_LOCALIZED, QUIET_INITIAL_LOCALIZED)
    };
    ColumnWidths {
        publisher: (PUBLISHER_MIN + slack * 0.30).min(PUBLISHER_MAX),
        version: (VERSION_MIN + slack * 0.10).min(VERSION_MAX),
        size: (SIZE_MIN + slack * 0.03).min(SIZE_INITIAL),
        install_date: (INSTALL_DATE_MIN + slack * 0.02).min(INSTALL_DATE_INITIAL),
        source: (source_min + slack * 0.06).min(SOURCE_MAX),
        certificate: (certificate_min + slack * 0.14).min(certificate_initial),
        quiet: (quiet_min + slack * 0.02).min(quiet_initial),
        boot: (BOOT_MIN + slack * 0.04).min(BOOT_INITIAL),
    }
}

pub(super) fn spec_for(column: TableColumn, widths: ColumnWidths) -> ColumnSpec {
    match column {
        TableColumn::Name => {
            ColumnSpec::flexible("name", NAME_MIN, NAME_RESIZE_MIN, NAME_RESIZE_MAX)
        }
        TableColumn::Publisher => {
            ColumnSpec::resizable("publisher", RESIZE_MIN, widths.publisher, PUBLISHER_MAX)
        }
        TableColumn::Version => {
            ColumnSpec::resizable("version", RESIZE_MIN, widths.version, VERSION_MAX)
        }
        TableColumn::Size => ColumnSpec::resizable("size", SIZE_MIN, widths.size, SIZE_MAX),
        TableColumn::InstallDate => ColumnSpec::resizable(
            "install_date",
            INSTALL_DATE_MIN,
            widths.install_date,
            INSTALL_DATE_MAX,
        ),
        TableColumn::Source => {
            ColumnSpec::resizable("source", RESIZE_MIN, widths.source, SOURCE_MAX)
        }
        TableColumn::Certificate => ColumnSpec::resizable(
            "certificate",
            RESIZE_MIN,
            widths.certificate,
            CERTIFICATE_MAX,
        ),
        TableColumn::Quiet => ColumnSpec::resizable("quiet", RESIZE_MIN, widths.quiet, QUIET_MAX),
        TableColumn::Boot => ColumnSpec::resizable("boot", RESIZE_MIN, widths.boot, BOOT_MAX),
    }
}

/// Centers the 16px checkbox inside its column so it never hugs the card edge.
pub(super) fn pad_checkbox(ui: &mut Ui) {
    ui.add_space(((ui.available_width() - 16.0) * 0.5).max(0.0));
}
