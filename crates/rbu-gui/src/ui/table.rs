use std::sync::mpsc::Sender;

use egui::{
    pos2, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};
use rbu_core::{AppEntry, AppSource, CertificateStatus, QuietSupport};

use crate::state::sort::{source_label, SortKey};
use crate::state::view_model::{
    architecture_label, format_date, format_size, installer_label, quiet_label, registry_path,
    AppListModel,
};
use crate::theme;
use crate::ui::{
    app_icon, badge, fluent_checkbox, painted_pill, sort_chevron, status_dot_label, Tone,
};
use crate::worker::icons::{IconCache, IconRequest};

pub enum RowAction {
    /// Selection checkbox click. `extend` is the `Shift` state at click time.
    ToggleSelection {
        id: String,
        extend: bool,
    },
    SelectAllFiltered,
    ClearSelection,
    Focus(String),
    ClearFocus,
    Sort(SortKey),
    EditNote(String),
    Uninstall(String),
    OpenInstallDir(String),
    OpenRegedit(String),
    VerifySignature(String),
    CopyUninstallerDigest(String),
    SearchWeb(String),
    Copy {
        label: String,
        text: String,
    },
    HideApps(Vec<String>),
    UnhideApps(Vec<String>),
    RemoveDeadRegistry(String),
}

/// One-shot request to bring a row into view.
///
/// `align` is `Some(..)` for an explicit jump (clicking a treemap tile) and
/// `None` for keyboard stepping, where `TableBuilder::scroll_to_row(idx, None)`
/// only scrolls when the row is actually off screen.
#[derive(Clone, Debug)]
pub struct ScrollRequest {
    pub id: String,
    pub align: Option<Align>,
}

impl ScrollRequest {
    pub fn centered(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            align: Some(Align::Center),
        }
    }

    /// Keyboard stepping: minimal scroll, never a forced re-centering.
    pub fn minimal(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            align: None,
        }
    }
}

const HEADER_HEIGHT: f32 = 32.0;
const ROW_HEIGHT: f32 = 34.0;
/// Wide enough to center the 16px checkbox with even space between it and
/// the card's left border.
const CHECKBOX_WIDTH: f32 = 42.0;
const ICON_WIDTH: f32 = 26.0;
const NAME_MIN: f32 = 160.0;
const PUBLISHER_MIN: f32 = 104.0;
const PUBLISHER_MAX: f32 = 360.0;
const VERSION_MIN: f32 = 104.0;
const VERSION_MAX: f32 = 176.0;
const SIZE_MIN: f32 = 84.0;
const SIZE_INITIAL: f32 = 90.0;
/// Right-hand gutter between the right-aligned Size and the Install date cell.
const SIZE_GUTTER: f32 = 18.0;
const INSTALL_DATE_MIN: f32 = 84.0;
const INSTALL_DATE_INITIAL: f32 = 88.0;
const SOURCE_MIN: f32 = 72.0;
const SOURCE_MAX: f32 = 92.0;
const CERTIFICATE_MIN: f32 = 82.0;
const CERTIFICATE_INITIAL: f32 = 86.0;
const QUIET_MIN: f32 = 70.0;
const QUIET_INITIAL: f32 = 76.0;
/// Matches `ui.spacing().item_spacing.x` from `theme::apply`.
const COLUMN_GAP: f32 = 8.0;
/// Width below which no weighted slack is distributed to secondary columns.
const MIN_ALL: f32 = 890.0;

/// Optional columns for one table width. Narrowing a width only ever clears
/// flags, so the sets stay strictly nested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TableColumns {
    publisher: bool,
    version: bool,
    install_date: bool,
    source: bool,
    certificate: bool,
    quiet: bool,
}

impl TableColumns {
    fn all() -> Self {
        Self {
            publisher: true,
            version: true,
            install_date: true,
            source: true,
            certificate: true,
            quiet: true,
        }
    }

    fn min_width(self) -> f32 {
        let mut sum = CHECKBOX_WIDTH + ICON_WIDTH + NAME_MIN + SIZE_MIN;
        let mut count = 4;
        for (visible, width) in [
            (self.publisher, PUBLISHER_MIN),
            (self.version, VERSION_MIN),
            (self.install_date, INSTALL_DATE_MIN),
            (self.source, SOURCE_MIN),
            (self.certificate, CERTIFICATE_MIN),
            (self.quiet, QUIET_MIN),
        ] {
            if visible {
                sum += width;
                count += 1;
            }
        }
        sum + COLUMN_GAP * (count - 1) as f32
    }

    #[cfg(test)]
    fn contains(self, other: Self) -> bool {
        self.mask() & other.mask() == other.mask()
    }

    fn mask(self) -> u32 {
        1 | 1 << 1
            | u32::from(self.publisher) << 2
            | u32::from(self.version) << 3
            | u32::from(self.install_date) << 4
            | u32::from(self.source) << 5
            | u32::from(self.certificate) << 6
            | u32::from(self.quiet) << 7
    }
}

/// Drop order is fixed: Publisher, Certificate, Source, Quiet, Install date,
/// Version. Name and Size never drop. Widths include inter-column gaps.
fn visible_columns(table_width: f32) -> TableColumns {
    let mut columns = TableColumns::all();
    if table_width >= columns.min_width() {
        return columns;
    }
    for next in [
        |c: &mut TableColumns| c.publisher = false,
        |c: &mut TableColumns| c.certificate = false,
        |c: &mut TableColumns| c.source = false,
        |c: &mut TableColumns| c.quiet = false,
        |c: &mut TableColumns| c.install_date = false,
        |c: &mut TableColumns| c.version = false,
    ] {
        next(&mut columns);
        if table_width >= columns.min_width() {
            break;
        }
    }
    columns
}

/// Weighted slack for the columns that grow with the window. Name stays the
/// remainder; these three absorb the rest in fixed proportions.
#[derive(Clone, Copy, Debug)]
struct ColumnWidths {
    publisher: f32,
    version: f32,
    source: f32,
}

fn column_widths(table_width: f32) -> ColumnWidths {
    let slack = (table_width - MIN_ALL).max(0.0);
    ColumnWidths {
        publisher: (PUBLISHER_MIN + slack * 0.34).min(PUBLISHER_MAX),
        version: (VERSION_MIN + slack * 0.16).min(VERSION_MAX),
        source: (SOURCE_MIN + slack * 0.04).min(SOURCE_MAX),
    }
}

pub fn show(
    ui: &mut Ui,
    model: &AppListModel,
    icons: &mut IconCache,
    icon_requests: &Sender<IconRequest>,
    scroll_to: Option<&ScrollRequest>,
    can_remove: bool,
    actions: &mut Vec<RowAction>,
) {
    let tokens = *theme::tokens(ui);
    let card = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::ZERO);
    card.show(ui, |ui| {
        // Flush rows: vertical item spacing would open dead hover gaps.
        ui.spacing_mut().item_spacing = Vec2::new(COLUMN_GAP, 0.0);
        // Rows are click targets, not text: dragging must never select cell text.
        ui.style_mut().interaction.selectable_labels = false;
        ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, tokens.text);

        let table_rect = ui.max_rect();
        let available = ui.available_width();
        let columns = visible_columns(available);
        let widths = column_widths(available);
        let width_id = egui::Id::new("apps-table-width");
        let last: Option<f32> = ui.data(|data| data.get_temp(width_id));
        let resized = last.is_some_and(|last| (last - available).abs() > 1.0);
        ui.data_mut(|data| data.insert_temp(width_id, available));

        // Header band: inside the card stroke, so only the top corners round.
        let band =
            Rect::from_min_size(table_rect.min, Vec2::new(table_rect.width(), HEADER_HEIGHT));
        ui.painter().rect_filled(
            band,
            egui::CornerRadius {
                nw: 7,
                ne: 7,
                sw: 0,
                se: 0,
            },
            tokens.surface_subtle,
        );

        let total = model.filtered_indices.len();
        let selected_visible = model
            .filtered_indices
            .iter()
            .filter(|index| model.selected.contains(&model.apps[**index].id))
            .count();
        let all_selected = total > 0 && selected_visible == total;
        let some_selected = selected_visible > 0 && selected_visible < total;

        let mut header_bottom = None;
        // Read the modifier once: `ui` is mutably borrowed by the builder below, so
        // the row closures cannot query input themselves.
        let shift_held = ui.input(|input| input.modifiers.shift);
        let mut builder = TableBuilder::new(ui)
            .id_salt(("apps-table", columns.mask()))
            .striped(false)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(CHECKBOX_WIDTH))
            .column(Column::exact(ICON_WIDTH))
            .column(Column::remainder().at_least(NAME_MIN).clip(true));
        if columns.publisher {
            builder = builder.column(
                Column::initial(widths.publisher)
                    .at_least(PUBLISHER_MIN)
                    .clip(true),
            );
        }
        if columns.version {
            builder = builder.column(
                Column::initial(widths.version)
                    .at_least(VERSION_MIN)
                    .clip(true),
            );
        }
        builder = builder.column(Column::initial(SIZE_INITIAL).at_least(SIZE_MIN).clip(true));
        if columns.install_date {
            builder = builder.column(
                Column::initial(INSTALL_DATE_INITIAL)
                    .at_least(INSTALL_DATE_MIN)
                    .clip(true),
            );
        }
        if columns.source {
            builder = builder.column(
                Column::initial(widths.source)
                    .at_least(SOURCE_MIN)
                    .clip(true),
            );
        }
        if columns.certificate {
            builder = builder.column(
                Column::initial(CERTIFICATE_INITIAL)
                    .at_least(CERTIFICATE_MIN)
                    .clip(true),
            );
        }
        if columns.quiet {
            builder = builder.column(
                Column::initial(QUIET_INITIAL)
                    .at_least(QUIET_MIN)
                    .clip(true),
            );
        }
        let table = builder;
        if resized {
            table.reset();
        }
        let scroll_row = scroll_to.and_then(|scroll| {
            model
                .filtered_indices
                .iter()
                .position(|index| model.apps[*index].id == scroll.id)
                .map(|row| (row, scroll.align))
        });
        let table = match scroll_row {
            Some((row, align)) => table.scroll_to_row(row, align),
            None => table,
        };

        let sorted = model.sort.key;
        let ascending = model.sort.ascending;
        table
            .header(HEADER_HEIGHT, |mut header| {
                header.col(|ui| {
                    pad_checkbox(ui);
                    let response = fluent_checkbox(
                        ui,
                        all_selected,
                        some_selected,
                        if all_selected {
                            "Clear selection"
                        } else {
                            "Select all shown applications"
                        },
                    );
                    if response.clicked() {
                        actions.push(if all_selected {
                            RowAction::ClearSelection
                        } else {
                            RowAction::SelectAllFiltered
                        });
                    }
                });
                header.col(|_| {});
                sortable_header(
                    &mut header,
                    "Name",
                    SortKey::Name,
                    sorted,
                    ascending,
                    false,
                    actions,
                );
                if columns.publisher {
                    sortable_header(
                        &mut header,
                        "Publisher",
                        SortKey::Publisher,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
                if columns.version {
                    sortable_header(
                        &mut header,
                        "Version",
                        SortKey::Version,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
                sortable_header(
                    &mut header,
                    "Size",
                    SortKey::Size,
                    sorted,
                    ascending,
                    true,
                    actions,
                );
                if columns.install_date {
                    sortable_header(
                        &mut header,
                        "Install date",
                        SortKey::InstallDate,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
                if columns.source {
                    sortable_header(
                        &mut header,
                        "Source",
                        SortKey::Source,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
                if columns.certificate {
                    sortable_header(
                        &mut header,
                        "Certificate",
                        SortKey::Certificate,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
                if columns.quiet {
                    sortable_header(
                        &mut header,
                        "Quiet",
                        SortKey::Quiet,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
                header_bottom = Some(header.response().rect.bottom());
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, model.filtered_indices.len(), |mut row| {
                    let index = model.filtered_indices[row.index()];
                    let app = &model.apps[index];
                    let app_id = app.id.clone();
                    let focused = model.focused.as_deref() == Some(app_id.as_str());
                    row.set_selected(focused);

                    row.col(|ui| {
                        let rect = ui.max_rect();
                        let clip = ui.clip_rect();
                        let y = (rect.bottom() - 1.0).round();
                        let line = Rect::from_min_max(
                            pos2(table_rect.left(), y),
                            pos2(table_rect.right(), y + 1.0),
                        );
                        let viewport = Rect::from_min_max(
                            pos2(table_rect.left(), clip.top()),
                            pos2(table_rect.right(), clip.bottom()),
                        );
                        if line.intersects(viewport) {
                            ui.painter().with_clip_rect(viewport).rect_filled(
                                line,
                                0.0,
                                tokens.divider,
                            );
                        }
                        let selected = model.selected.contains(&app_id);
                        if selected {
                            // Inset 1px so the accent rail never covers the card stroke.
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    pos2(table_rect.left() + 1.0, rect.top()),
                                    Vec2::new(3.0, rect.height()),
                                ),
                                0.0,
                                tokens.accent,
                            );
                        }
                        pad_checkbox(ui);
                        let response = fluent_checkbox(ui, selected, false, "Select application");
                        if response.clicked() {
                            actions.push(RowAction::ToggleSelection {
                                id: app_id.clone(),
                                extend: shift_held,
                            });
                        }
                    });
                    row.col(|ui| {
                        app_icon(ui, app, 20.0, icons, icon_requests);
                    });
                    row.col(|ui| {
                        name_cell(ui, app, model);
                    });
                    if columns.publisher {
                        row.col(|ui| {
                            match app
                                .publisher
                                .as_deref()
                                .filter(|value| !value.trim().is_empty())
                            {
                                Some(publisher) => {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(publisher)
                                                .size(12.0)
                                                .color(tokens.text_muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(publisher);
                                }
                                None => {
                                    ui.label(
                                        RichText::new("—").size(12.0).color(tokens.placeholder),
                                    );
                                }
                            }
                        });
                    }
                    if columns.version {
                        row.col(|ui| {
                            match app
                                .version
                                .as_deref()
                                .filter(|value| !value.trim().is_empty())
                            {
                                Some(version) => {
                                    ui.label(mono(ui, version, tokens.text_muted));
                                }
                                None => {
                                    ui.label(
                                        RichText::new("—").size(11.5).color(tokens.placeholder),
                                    );
                                }
                            }
                        });
                    }
                    row.col(|ui| {
                        // Right-aligned numeric cell painted exactly, with the same
                        // gutter as its header; an RTL label would overshoot the cell
                        // clip.
                        let (color, font, text, tip) = match app.estimated_size_bytes {
                            Some(_) => (
                                tokens.text,
                                FontId::monospace(11.5),
                                format_size(app.estimated_size_bytes),
                                "Estimated installed size",
                            ),
                            None => (
                                tokens.placeholder,
                                FontId::proportional(11.5),
                                "—".to_owned(),
                                "No size reported",
                            ),
                        };
                        let galley = ui.painter().layout_no_wrap(text, font, color);
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 16.0),
                            Sense::hover(),
                        );
                        ui.painter().galley(
                            pos2(
                                rect.right() - SIZE_GUTTER - galley.size().x,
                                rect.center().y - galley.size().y / 2.0,
                            ),
                            galley,
                            color,
                        );
                        response.on_hover_text(tip);
                    });
                    if columns.install_date {
                        row.col(|ui| {
                            if app.install_date.is_some() {
                                ui.label(mono(
                                    ui,
                                    &format_date(app.install_date),
                                    tokens.text_muted,
                                ));
                            } else {
                                ui.label(
                                    RichText::new(format_date(app.install_date))
                                        .size(11.5)
                                        .color(tokens.placeholder),
                                );
                            }
                        });
                    }
                    if columns.source {
                        row.col(|ui| {
                            ui.label(
                                RichText::new(source_label(app.source))
                                    .size(11.5)
                                    .color(tokens.text_muted),
                            );
                        });
                    }
                    if columns.certificate {
                        row.col(|ui| {
                            certificate_cell(
                                ui,
                                app.certificate_status,
                                model.is_verifying(&app_id),
                            );
                        });
                    }
                    if columns.quiet {
                        row.col(|ui| {
                            quiet_cell(ui, app.quiet_support);
                        });
                    }

                    let response = row.response();
                    if response.clicked() || response.secondary_clicked() {
                        // A Shift+Click anywhere on the row extends the range from
                        // the anchor; a plain click only moves the inspector.
                        if shift_held {
                            actions.push(RowAction::ToggleSelection {
                                id: app_id.clone(),
                                extend: true,
                            });
                        } else {
                            actions.push(RowAction::Focus(app_id.clone()));
                        }
                    }
                    response.context_menu(|ui| {
                        if ui.button("Show details").clicked() {
                            actions.push(RowAction::Focus(app_id.clone()));
                            ui.close();
                        }
                        ui.separator();
                        let open_dir = app.install_location.is_some();
                        if ui
                            .add_enabled(open_dir, egui::Button::new("Open install dir"))
                            .clicked()
                        {
                            actions.push(RowAction::OpenInstallDir(app_id.clone()));
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                app.registry_key.is_some(),
                                egui::Button::new("Open in Regedit"),
                            )
                            .clicked()
                        {
                            actions.push(RowAction::OpenRegedit(app_id.clone()));
                            ui.close();
                        }
                        // On-demand Authenticode check for this one row: enabled
                        // whenever a local uninstaller resolved at scan time.
                        let has_uninstaller = model.has_uninstaller(&app_id);
                        let verifying = model.is_verifying(&app_id);
                        let verify_label = if verifying {
                            "Verifying signature…"
                        } else {
                            "Verify signature"
                        };
                        if ui
                            .add_enabled(
                                has_uninstaller && !verifying,
                                egui::Button::new(verify_label),
                            )
                            .on_hover_text(if has_uninstaller {
                                "Check the Authenticode signature of the uninstaller"
                            } else {
                                "No local uninstaller executable was found"
                            })
                            .clicked()
                        {
                            actions.push(RowAction::VerifySignature(app_id.clone()));
                            ui.close();
                        }
                        if ui.button("Search web").clicked() {
                            actions.push(RowAction::SearchWeb(app_id.clone()));
                            ui.close();
                        }
                        ui.menu_button("Copy", |ui| {
                            let location = app
                                .install_location
                                .as_ref()
                                .map(|path| path.display().to_string());
                            let command = app.uninstaller_command();
                            let registry = registry_path(app);
                            copy_item(ui, "Name", "Name", Some(&app.display_name), actions);
                            copy_item(
                                ui,
                                "Publisher",
                                "Publisher",
                                app.publisher.as_deref(),
                                actions,
                            );
                            copy_item(ui, "Version", "Version", app.version.as_deref(), actions);
                            copy_item(
                                ui,
                                "Install location",
                                "install location",
                                location.as_deref(),
                                actions,
                            );
                            copy_item(
                                ui,
                                "Uninstall command",
                                "uninstall command",
                                command,
                                actions,
                            );
                            // The digest needs a real file, so it is disabled when
                            // the tokenizer resolved nothing.
                            if ui
                                .add_enabled(
                                    has_uninstaller,
                                    egui::Button::new("Uninstaller SHA-256"),
                                )
                                .on_hover_text(if has_uninstaller {
                                    "Copy the lower-case SHA-256 of the uninstaller executable"
                                } else {
                                    "No local uninstaller executable was found"
                                })
                                .clicked()
                            {
                                actions.push(RowAction::CopyUninstallerDigest(app_id.clone()));
                                ui.close();
                            }
                            copy_item(
                                ui,
                                "Registry key",
                                "registry key",
                                registry.as_deref(),
                                actions,
                            );
                            copy_item(ui, "App ID", "App ID", Some(&app.id), actions);
                            ui.separator();
                            copy_item(
                                ui,
                                "Copy summary",
                                "summary",
                                Some(&copy_summary(app, location.as_deref())),
                                actions,
                            );
                        });
                        if ui.button("Edit custom note").clicked() {
                            actions.push(RowAction::EditNote(app_id.clone()));
                            ui.close();
                        }

                        // Hiding is bulk-aware: right-clicking inside a multi-row
                        // selection acts on the whole selection.
                        let bulk = model.selected.contains(&app_id) && model.selected.len() > 1;
                        let targets: Vec<String> = if bulk {
                            model.selected.iter().cloned().collect()
                        } else {
                            vec![app_id.clone()]
                        };
                        let count = targets.len();
                        if model.show_hidden {
                            let label = if count > 1 {
                                format!("Unhide {count} selected apps")
                            } else {
                                "Unhide app".to_owned()
                            };
                            if ui.button(label).clicked() {
                                actions.push(RowAction::UnhideApps(targets));
                                ui.close();
                            }
                        } else {
                            let label = if count > 1 {
                                format!("Hide {count} selected apps")
                            } else {
                                "Hide app".to_owned()
                            };
                            if ui.button(label).clicked() {
                                actions.push(RowAction::HideApps(targets));
                                ui.close();
                            }
                        }

                        if model.is_dead_registry(&app_id) {
                            let selected_dead = if model.selected.contains(&app_id) {
                                model
                                    .selected
                                    .iter()
                                    .filter(|id| model.is_dead_registry(id))
                                    .count()
                            } else {
                                0
                            };
                            let label = if selected_dead > 1 {
                                format!("Remove {selected_dead} dead registry entries…")
                            } else {
                                "Remove dead registry entry…".to_owned()
                            };
                            if ui
                                .add_enabled(can_remove, egui::Button::new(label))
                                .clicked()
                            {
                                actions.push(RowAction::RemoveDeadRegistry(app_id.clone()));
                                ui.close();
                            }
                        }
                        ui.separator();
                        // The Hidden tab is a management view: an app has to be
                        // unhidden before it can be uninstalled.
                        if !model.show_hidden && ui.button("Uninstall").clicked() {
                            actions.push(RowAction::Uninstall(app_id.clone()));
                            ui.close();
                        }
                    });
                });
            });

        if let Some(bottom) = header_bottom {
            let y = (bottom - 0.5).round();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(table_rect.left(), y),
                    pos2(table_rect.right(), y + 1.0),
                ),
                0.0,
                tokens.border,
            );
        }
    });
}

/// Menu entry that copies `value`. Blank values keep the menu shape stable but
/// are disabled; `noun` feeds the status-bar confirmation.
fn copy_item(
    ui: &mut egui::Ui,
    label: &str,
    noun: &str,
    value: Option<&str>,
    actions: &mut Vec<RowAction>,
) {
    let value = value.filter(|value| !value.trim().is_empty());
    if ui
        .add_enabled(value.is_some(), egui::Button::new(label))
        .clicked()
    {
        if let Some(value) = value {
            actions.push(RowAction::Copy {
                label: noun.to_owned(),
                text: value.to_owned(),
            });
        }
        ui.close();
    }
}

fn copy_summary(app: &AppEntry, location: Option<&str>) -> String {
    let command = app.uninstaller_command();
    let or_dash = |value: Option<&str>| {
        value
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("—")
            .to_owned()
    };
    format!(
        "Name: {}\nPublisher: {}\nVersion: {}\nSource: {}\nLocation: {}\nUninstall: {}",
        app.display_name,
        or_dash(app.publisher.as_deref()),
        or_dash(app.version.as_deref()),
        source_label(app.source),
        or_dash(location),
        or_dash(command),
    )
}

/// Centers the 16px checkbox inside its column so it never hugs the card edge.
fn pad_checkbox(ui: &mut Ui) {
    ui.add_space(((ui.available_width() - 16.0) * 0.5).max(0.0));
}

fn sortable_header(
    header: &mut egui_extras::TableRow<'_, '_>,
    text: &str,
    key: SortKey,
    current: SortKey,
    ascending: bool,
    right_aligned: bool,
    actions: &mut Vec<RowAction>,
) {
    header.col(|ui| {
        let tokens = theme::tokens(ui);
        let sort_label = text.to_owned();
        let active = current == key;
        let color = if active {
            tokens.text
        } else {
            tokens.text_muted
        };
        let label = RichText::new(text)
            .font(FontId::new(11.0, theme::semibold_family()))
            .color(color);
        let button = egui::Button::new(label).frame(false);
        // The chevron is painted in the same 7x4 triangle the Startup table
        // uses, so both tables share one sort indicator and no font glyph.
        let mut chevron = None;
        let response = if right_aligned {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(SIZE_GUTTER);
                if active {
                    chevron = Some(
                        ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover())
                            .0,
                    );
                }
                ui.add(button)
            })
            .inner
        } else {
            let response = ui.add(button);
            if active {
                ui.add_space(4.0);
                chevron = Some(
                    ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover())
                        .0,
                );
            }
            response
        };
        if let Some(rect) = chevron {
            sort_chevron(ui, rect, ascending, color);
        }
        if response
            .on_hover_text(format!("Sort by {sort_label}"))
            .clicked()
        {
            actions.push(RowAction::Sort(key));
        }
    });
}

fn certificate_cell(ui: &mut Ui, status: CertificateStatus, verifying: bool) {
    let tokens = *theme::tokens(ui);
    // Inline progress for the one row being checked; the tone dot keeps the cell
    // readable while the worker runs WinVerifyTrust off the UI thread.
    if verifying {
        status_dot_label(
            ui,
            tokens.accent,
            "Checking…",
            tokens.text_muted,
            "Verifying the Authenticode signature of the uninstaller",
        );
        return;
    }
    match status {
        CertificateStatus::Valid => status_dot_label(
            ui,
            tokens.success,
            "Signed",
            tokens.text_muted,
            "Authenticode status of the uninstaller",
        ),
        CertificateStatus::Unsigned => {
            badge(
                ui,
                "Unsigned",
                Tone::Warning,
                "The uninstaller is not code-signed",
            );
        }
        CertificateStatus::Invalid => {
            badge(
                ui,
                "Invalid",
                Tone::Danger,
                "The uninstaller signature is invalid",
            );
        }
        CertificateStatus::Unchecked => {
            ui.label(
                RichText::new("Unchecked")
                    .size(11.0)
                    .color(tokens.text_faint),
            )
            .on_hover_text("Authenticode status has not been checked yet");
        }
    }
}

fn quiet_cell(ui: &mut Ui, support: QuietSupport) {
    let tokens = *theme::tokens(ui);
    match support {
        QuietSupport::Supported => {
            ui.label(RichText::new("Quiet").size(11.5).color(tokens.text_muted))
                .on_hover_text("A silent uninstall command is known");
        }
        QuietSupport::Uncertain => {
            badge(
                ui,
                "Maybe",
                Tone::Warning,
                "A silent uninstall command may work",
            );
        }
        QuietSupport::Unsupported => {
            // A category, not a status: recessed neutral pill, no tone.
            painted_pill(
                ui,
                "Interactive",
                tokens.surface_subtle,
                tokens.border,
                tokens.text_muted,
                "The uninstaller requires interaction",
            );
        }
        QuietSupport::Unknown => {
            ui.label(RichText::new("Unknown").size(11.0).color(tokens.text_faint))
                .on_hover_text(quiet_label(support));
        }
    }
}

fn mono(_ui: &Ui, text: &str, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::monospace(11.5))
        .color(color)
}

fn name_cell(ui: &mut Ui, app: &AppEntry, model: &AppListModel) {
    let tokens = *theme::tokens(ui);
    let pill_width = 58.0;
    let reserved = if app.is_orphaned {
        pill_width + 6.0
    } else {
        0.0
    };
    let available = ui.available_width();
    let font = FontId::new(12.5, theme::semibold_family());
    let measured = ui
        .painter()
        .layout_no_wrap(app.display_name.clone(), font, tokens.text)
        .size()
        .x;
    let text_width = measured.min((available - reserved).max(20.0));
    let response = ui.add_sized(
        [text_width, 18.0],
        egui::Label::new(theme::semibold(&app.display_name, 12.5).color(tokens.text)).truncate(),
    );
    if app.is_orphaned {
        // Compact amber pill inline after the truncated name, never a suffix.
        let pill = Rect::from_min_size(
            pos2(response.rect.right() + 6.0, response.rect.center().y - 8.5),
            Vec2::new(pill_width, 17.0),
        );
        ui.painter()
            .rect_filled(pill, CornerRadius::same(4), tokens.warning_soft);
        ui.painter().rect_stroke(
            pill,
            CornerRadius::same(4),
            Stroke::new(1.0, tokens.warning_border),
            StrokeKind::Inside,
        );
        ui.painter().text(
            pill.center(),
            Align2::CENTER_CENTER,
            "Orphaned",
            FontId::new(10.0, theme::semibold_family()),
            tokens.warning,
        );
    }
    if model.note_for(app).is_some() {
        let cell = ui.max_rect();
        ui.painter().circle_filled(
            pos2(cell.right() - 5.0, cell.center().y),
            2.0,
            tokens.accent_text,
        );
    }
    let mut tooltip = app
        .install_location
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| app.id.clone());
    if app.is_orphaned {
        tooltip.push_str("\nNo registered install location");
    }
    if app.is_system_component {
        tooltip.push_str("\nSystem component");
    }
    if app.source == AppSource::AppX {
        tooltip.push_str("\nStore app");
    }
    tooltip.push_str(&format!(
        "\n{}\n{}",
        installer_label(app.installer_type),
        architecture_label(app.architecture)
    ));
    if let Some(note) = model.note_for(app) {
        tooltip.push_str("\nNote: ");
        tooltip.push_str(note);
    }
    response.on_hover_text(tooltip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_requests_choose_centered_or_minimal() {
        // A treemap jump centers the row; a keyboard step must not, so a normal
        // mouse scroll is never fought.
        assert_eq!(ScrollRequest::centered("alpha").align, Some(Align::Center));
        assert_eq!(ScrollRequest::minimal("alpha").align, None);
        assert_eq!(ScrollRequest::minimal("alpha").id, "alpha");
    }

    /// The Hidden tab reuses this table: a hidden-mode paint must show the hidden
    /// rows (and only those) without letting text escape the card.
    #[test]
    fn hidden_mode_paints_only_the_hidden_rows() {
        use crate::test_support::{paint, text_color, text_past, texts, THEMES};
        use crate::worker::icons::{IconCache, IconRequest};
        use std::sync::mpsc;

        for theme_setting in THEMES {
            let mut model = AppListModel::default();
            model.set_apps(vec![
                AppEntry::new("alpha", "Alpha", AppSource::Registry),
                AppEntry::new("beta", "Beta", AppSource::Msi),
            ]);
            model.hide_apps(&["beta".to_string()]);
            model.show_hidden = true;
            model.recompute();
            assert_eq!(model.visible_count(), 1);

            let mut icons = IconCache::default();
            let (requests, _service) = mpsc::channel::<IconRequest>();
            let mut actions = Vec::new();
            let shapes = paint(960.0, 600.0, theme_setting, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        show(ui, &model, &mut icons, &requests, None, false, &mut actions);
                    });
            });

            assert!(
                text_color(&shapes, "Beta").is_some(),
                "{theme_setting:?}: the hidden row is missing"
            );
            assert!(
                !texts(&shapes).iter().any(|(text, _)| text == "Alpha"),
                "{theme_setting:?}: the Applications row leaked into the Hidden view"
            );
            assert!(
                text_past(&shapes, 960.0).is_empty(),
                "{theme_setting:?}: the Hidden table painted past the window"
            );
            assert!(actions.is_empty(), "a static render requests no action");
        }
    }

    #[test]
    fn visible_columns_is_strictly_nested() {
        let mut previous = visible_columns(400.0);
        for width in 401..=1600 {
            let current = visible_columns(width as f32);
            assert!(
                current.contains(previous),
                "width {width} lost a column that was visible at {}",
                width - 1
            );
            previous = current;
        }
        assert_eq!(visible_columns(1600.0), TableColumns::all());
    }

    #[test]
    fn minimum_widths_never_exceed_the_table() {
        for width in 400..=1600 {
            let columns = visible_columns(width as f32);
            assert!(
                columns.min_width() <= width as f32 + 0.01,
                "width {width}: set needs {:.1}",
                columns.min_width()
            );
        }
    }

    #[test]
    fn version_size_and_date_survive_inspector_widths() {
        for width in [800.0, 850.0, 900.0, 950.0] {
            let columns = visible_columns(width);
            assert!(columns.version, "Version hidden at {width}");
            assert!(columns.install_date, "Install date hidden at {width}");
            assert!(width >= columns.min_width());
        }
        assert!(visible_columns(950.0).publisher);
    }

    /// Paints the real table headlessly: the painted sort chevron must appear
    /// for both the left-aligned and the right-aligned (Size) header and no
    /// header label may be cut by its cell.
    #[test]
    fn header_chevron_paints_without_clipping_labels() {
        use crate::state::settings::ThemeSetting;
        use crate::worker::icons::{IconCache, IconRequest};
        use rbu_core::{AppEntry, AppSource};
        use std::sync::mpsc;

        for theme_setting in [ThemeSetting::Light, ThemeSetting::Dark] {
            for sort in [
                crate::state::sort::SortSpec {
                    key: crate::state::sort::SortKey::Name,
                    ascending: true,
                },
                crate::state::sort::SortSpec {
                    key: crate::state::sort::SortKey::Size,
                    ascending: false,
                },
            ] {
                let ctx = egui::Context::default();
                theme::install_fonts(&ctx);
                let mut applied_theme = None;
                let mut applied_dark = None;
                theme::apply(&ctx, theme_setting, &mut applied_theme, &mut applied_dark);

                let mut model = AppListModel::default();
                model.apps = vec![
                    AppEntry::new("a", "Alpha", AppSource::Registry),
                    AppEntry::new("b", "Beta", AppSource::Msi),
                ];
                model.sort = sort.clone();
                model.recompute();
                let mut icons = IconCache::default();
                let (requests, _service) = mpsc::channel::<IconRequest>();
                let mut actions = Vec::new();
                let mut chevrons = 0;
                let mut clipped = Vec::new();
                for _ in 0..2 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(960.0, 600.0),
                        )),
                        ..Default::default()
                    };
                    let output = ctx.run_ui(input, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                show(ui, &model, &mut icons, &requests, None, false, &mut actions);
                            });
                    });
                    chevrons = output
                        .shapes
                        .iter()
                        .filter(|clipped_shape| {
                            matches!(&clipped_shape.shape,
                                egui::Shape::Path(path) if path.closed && path.points.len() == 3)
                        })
                        .count();
                    for clipped_shape in &output.shapes {
                        let egui::Shape::Text(text) = &clipped_shape.shape else {
                            continue;
                        };
                        let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                        if rect.right() > clipped_shape.clip_rect.right() + 0.5 {
                            clipped.push(text.galley.text().to_owned());
                        }
                    }
                }
                assert_eq!(
                    chevrons, 1,
                    "{theme_setting:?} painted {chevrons} sort chevrons"
                );
                assert!(
                    clipped.is_empty(),
                    "{theme_setting:?} cut header text: {clipped:?}"
                );
            }
        }
    }

    #[test]
    fn publisher_grows_only_after_minimums_fit() {
        assert_eq!(column_widths(MIN_ALL).publisher, PUBLISHER_MIN);
        assert!(column_widths(1200.0).publisher > PUBLISHER_MIN);
        assert!(column_widths(4000.0).publisher <= 360.0);
        // Weighted caps: Publisher absorbs the largest share, then Version/Source.
        assert_eq!(column_widths(4000.0).publisher, PUBLISHER_MAX);
        assert_eq!(column_widths(4000.0).version, VERSION_MAX);
        assert_eq!(column_widths(4000.0).source, SOURCE_MAX);
    }

    /// Painted-geometry guard for the table spacing polish: pills stay compact
    /// instead of inheriting the 34px row, the checkbox clears the card edge and
    /// shares one x between header and body, and Size keeps its right gutter.
    #[test]
    fn polish_spacing_holds_in_painted_table() {
        use crate::state::settings::ThemeSetting;
        use crate::worker::icons::{IconCache, IconRequest};
        use std::sync::mpsc;

        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );

        let mut model = AppListModel::default();
        let mut app = AppEntry::new("a", "Alpha", AppSource::Registry);
        app.estimated_size_bytes = Some(132_276_000);
        app.install_date = Some(
            time::Date::from_calendar_date(2026, time::Month::November, 13).expect("valid date"),
        );
        app.certificate_status = CertificateStatus::Unsigned;
        app.quiet_support = QuietSupport::Uncertain;
        model.apps = vec![app];
        model.recompute();
        let mut icons = IconCache::default();
        let (requests, _service) = mpsc::channel::<IconRequest>();
        let mut actions = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960.0, 600.0),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    show(ui, &model, &mut icons, &requests, None, false, &mut actions);
                });
        });

        let mut header_band = None;
        let mut pills = Vec::new();
        let mut checkboxes = Vec::new();
        let mut size_header = None;
        let mut size_text = None;
        let mut size_cell = None;
        for shape in &output.shapes {
            match &shape.shape {
                egui::Shape::Rect(rect) => {
                    if rect.corner_radius.nw == 7 {
                        header_band = Some(rect.rect);
                    } else if rect.corner_radius.nw == 9 {
                        pills.push(rect.rect);
                    } else if rect.corner_radius.nw == 4 && rect.rect.width() == 16.0 {
                        checkboxes.push(rect.rect);
                    }
                }
                egui::Shape::Text(text) => {
                    if text.galley.text() == "Size" {
                        size_header = Some(egui::Rect::from_min_size(text.pos, text.galley.size()));
                    } else if text.galley.text() == format_size(Some(132_276_000)) {
                        size_text = Some(egui::Rect::from_min_size(text.pos, text.galley.size()));
                        size_cell = Some(shape.clip_rect);
                    }
                }
                _ => {}
            }
        }

        let header_band = header_band.expect("header band was painted");
        // Two badges, each painted as a fill plus an inside stroke.
        assert_eq!(pills.len(), 4, "expected the Unsigned and Maybe badges");
        for pill in &pills {
            assert!(
                (pill.height() - 20.0).abs() <= 0.01,
                "badge height {} is not compact",
                pill.height()
            );
        }
        assert_eq!(
            checkboxes.len(),
            4,
            "header and row checkbox fill + stroke expected"
        );
        let checkbox_x = checkboxes[0].left();
        for checkbox in &checkboxes {
            assert!(
                (checkbox.left() - checkbox_x).abs() <= 0.01,
                "checkbox column drifted: {checkboxes:?}"
            );
        }
        assert!(
            checkbox_x - header_band.left() >= 10.0,
            "checkbox hugs the card border: {checkbox_x} vs {}",
            header_band.left()
        );
        let row_center = header_band.bottom() + ROW_HEIGHT / 2.0;
        for pill in &pills {
            assert!(
                (pill.center().y - row_center).abs() <= 0.01,
                "badge is not vertically centered in the row: {} vs {row_center}",
                pill.center().y
            );
        }
        let size_text = size_text.expect("size text was painted");
        let size_cell = size_cell.expect("size cell clip was painted");
        let gutter = size_cell.right() - size_text.right();
        assert!(
            (gutter - SIZE_GUTTER).abs() <= 0.6,
            "size gutter {gutter} != {SIZE_GUTTER}"
        );
        let size_header = size_header.expect("Size header was painted");
        assert!(
            (size_header.right() - size_text.right()).abs() <= 0.6,
            "Size header and body right edges disagree: {} vs {}",
            size_header.right(),
            size_text.right()
        );
    }
}
