use std::sync::mpsc::Sender;

use egui::{
    pos2, Align, Color32, FontId, Layout, Rect, RichText, Sense, Ui, Vec2, WidgetInfo, WidgetType,
};
use egui_extras::{Column, TableBuilder};
use rbu_core::{AppEntry, AppSource, CertificateStatus, QuietSupport};

use crate::state::sort::{source_label, SortKey};
use crate::state::view_model::{
    architecture_label, format_date, format_size, installer_label, quiet_label, registry_path,
    AppListModel,
};
use crate::theme;
use crate::ui::{app_icon, badge, certificate_tone, sort_chevron, status_cell, Tone};
use crate::worker::icons::{IconCache, IconRequest};

pub enum RowAction {
    ToggleSelection(String),
    Focus(String),
    ClearFocus,
    Sort(SortKey),
    EditNote(String),
    Uninstall(String),
    OpenInstallDir(String),
    OpenRegedit(String),
    Copy { label: String, text: String },
    HideApps(Vec<String>),
    UnhideApps(Vec<String>),
    RemoveDeadRegistry(String),
}

const CHECKBOX_WIDTH: f32 = 26.0;
const ICON_WIDTH: f32 = 30.0;
const NAME_MIN: f32 = 150.0;
const PUBLISHER_MIN: f32 = 90.0;
const VERSION_MIN: f32 = 96.0;
const SIZE_MIN: f32 = 68.0;
const INSTALL_DATE_MIN: f32 = 80.0;
const SOURCE_MIN: f32 = 62.0;
const CERTIFICATE_MIN: f32 = 84.0;
const QUIET_MIN: f32 = 64.0;
/// Matches `ui.spacing().item_spacing.x` from `theme::apply`.
const COLUMN_GAP: f32 = 8.0;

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

/// Publisher grows toward its DESIGN width only once every column fits at its
/// minimum; Name (the remainder) keeps the rest.
fn publisher_width(table_width: f32) -> f32 {
    let min_all = TableColumns::all().min_width();
    (PUBLISHER_MIN + (table_width - min_all).clamp(0.0, 30.0)).min(120.0)
}

pub fn show(
    ui: &mut Ui,
    model: &AppListModel,
    icons: &mut IconCache,
    icon_requests: &Sender<IconRequest>,
    scroll_to: Option<&str>,
    can_remove: bool,
    actions: &mut Vec<RowAction>,
) {
    // The table paints a divider at every column by default; row hairlines carry
    // the rhythm, so drop the vertical grid without changing other separators.
    ui.scope(|ui| {
        let tokens = *theme::tokens(ui);
        // Rows are click targets, not text: dragging must never select cell text.
        ui.style_mut().interaction.selectable_labels = false;
        ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, tokens.text);
        let table_rect = ui.max_rect();
        let available = ui.available_width();
        let columns = visible_columns(available);
        let width_id = egui::Id::new("apps-table-width");
        let last: Option<f32> = ui.data(|data| data.get_temp(width_id));
        let resized = last.is_some_and(|last| (last - available).abs() > 1.0);
        ui.data_mut(|data| data.insert_temp(width_id, available));

        let mut header_bottom = None;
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
                Column::initial(publisher_width(available))
                    .at_least(PUBLISHER_MIN)
                    .clip(true),
            );
        }
        builder = builder
            .column(
                Column::initial(VERSION_MIN)
                    .at_least(VERSION_MIN)
                    .clip(true),
            )
            .column(Column::initial(SIZE_MIN).at_least(SIZE_MIN).clip(true));
        if columns.install_date {
            builder = builder.column(
                Column::initial(INSTALL_DATE_MIN)
                    .at_least(INSTALL_DATE_MIN)
                    .clip(true),
            );
        }
        if columns.source {
            builder = builder.column(Column::initial(SOURCE_MIN).at_least(SOURCE_MIN).clip(true));
        }
        if columns.certificate {
            builder = builder.column(
                Column::initial(CERTIFICATE_MIN)
                    .at_least(CERTIFICATE_MIN)
                    .clip(true),
            );
        }
        if columns.quiet {
            builder = builder.column(Column::initial(QUIET_MIN).at_least(QUIET_MIN).clip(true));
        }
        let table = builder;
        if resized {
            table.reset();
        }
        let scroll_row = scroll_to.and_then(|id| {
            model
                .filtered_indices
                .iter()
                .position(|index| model.apps[*index].id == id)
        });
        let table = match scroll_row {
            Some(row) => table.scroll_to_row(row, Some(Align::Center)),
            None => table,
        };

        let sorted = model.sort.key;
        let ascending = model.sort.ascending;
        table
            .header(30.0, |mut header| {
                header.col(|_| {});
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
                sortable_header(
                    &mut header,
                    "Version",
                    SortKey::Version,
                    sorted,
                    ascending,
                    false,
                    actions,
                );
                sortable_header(
                    &mut header,
                    "Size",
                    SortKey::Size,
                    sorted,
                    ascending,
                    true,
                    actions,
                );
                sortable_header(
                    &mut header,
                    "Install date",
                    SortKey::InstallDate,
                    sorted,
                    ascending,
                    false,
                    actions,
                );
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
                body.rows(30.0, model.filtered_indices.len(), |mut row| {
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
                        if model.selected.contains(&app_id) {
                            ui.painter().rect_filled(
                                Rect::from_min_size(rect.left_top(), Vec2::new(2.0, rect.height())),
                                0.0,
                                tokens.accent,
                            );
                        }
                        let mut selected = model.selected.contains(&app_id);
                        let response = ui.checkbox(&mut selected, "");
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::Checkbox,
                                true,
                                selected,
                                "Select application",
                            )
                        });
                        if response.changed() {
                            actions.push(RowAction::ToggleSelection(app_id.clone()));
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
                            let publisher = app.publisher.as_deref().unwrap_or("—");
                            ui.add(
                                egui::Label::new(
                                    RichText::new(publisher).size(12.0).color(theme::muted(ui)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(publisher);
                        });
                    }
                    row.col(|ui| {
                        ui.label(mono(
                            ui,
                            app.version.as_deref().unwrap_or("—"),
                            theme::muted(ui),
                        ));
                    });
                    row.col(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(8.0);
                            ui.label(mono(
                                ui,
                                &format_size(app.estimated_size_bytes),
                                tokens.text,
                            ))
                            .on_hover_text("Estimated installed size");
                        });
                    });
                    if columns.install_date {
                        row.col(|ui| {
                            ui.label(mono(ui, &format_date(app.install_date), theme::muted(ui)));
                        });
                    }
                    if columns.source {
                        row.col(|ui| {
                            ui.label(
                                RichText::new(source_label(app.source))
                                    .size(11.5)
                                    .color(theme::muted(ui)),
                            );
                        });
                    }
                    if columns.certificate {
                        row.col(|ui| {
                            certificate_cell(ui, app.certificate_status);
                        });
                    }
                    if columns.quiet {
                        row.col(|ui| {
                            quiet_cell(ui, app.quiet_support);
                        });
                    }

                    let response = row.response();
                    if response.clicked() || response.secondary_clicked() {
                        actions.push(RowAction::Focus(app_id.clone()));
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
                        ui.menu_button("Copy", |ui| {
                            let location = app
                                .install_location
                                .as_ref()
                                .map(|path| path.display().to_string());
                            let command = app
                                .quiet_uninstall_string
                                .as_deref()
                                .or(app.uninstall_string.as_deref());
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
            let y = (bottom - 1.0).round();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(table_rect.left(), y),
                    pos2(table_rect.right(), y + 1.0),
                ),
                0.0,
                tokens.divider,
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
    let command = app
        .quiet_uninstall_string
        .as_deref()
        .or(app.uninstall_string.as_deref());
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
                ui.add_space(8.0);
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

fn certificate_cell(ui: &mut Ui, status: CertificateStatus) {
    let tone = certificate_tone(status);
    let label = match status {
        CertificateStatus::Valid => "Signed",
        CertificateStatus::Invalid => "Invalid",
        CertificateStatus::Unsigned => "Unsigned",
        CertificateStatus::Unchecked => "Unchecked",
    };
    status_cell(ui, label, tone, "Authenticode status of the uninstaller");
}

fn quiet_cell(ui: &mut Ui, support: QuietSupport) {
    match support {
        QuietSupport::Supported => {
            badge(
                ui,
                "Quiet",
                Tone::Success,
                "A silent uninstall command is known",
            );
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
            ui.label(
                RichText::new("Interactive")
                    .size(11.0)
                    .color(theme::muted(ui)),
            )
            .on_hover_text("The uninstaller requires interaction");
        }
        QuietSupport::Unknown => {
            ui.label(RichText::new("Unknown").size(11.0).color(theme::faint(ui)))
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
    let mut text = app.display_name.clone();
    if app.is_orphaned {
        text.push_str("  [orphaned]");
    }
    let response = ui.add(egui::Label::new(text).truncate());
    if model.note_for(app).is_some() {
        let rect = ui.max_rect();
        ui.painter().circle_filled(
            egui::pos2(rect.right() - 5.0, rect.center().y),
            2.0,
            theme::tokens(ui).accent_text,
        );
    }
    let mut tooltip = app
        .install_location
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| app.id.clone());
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
        let all_min = TableColumns::all().min_width();
        assert_eq!(publisher_width(all_min), PUBLISHER_MIN);
        assert!(publisher_width(1200.0) > PUBLISHER_MIN);
        assert!(publisher_width(4000.0) <= 120.0);
    }
}
