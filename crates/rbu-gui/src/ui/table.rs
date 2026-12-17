use std::sync::mpsc::Sender;

use egui::{
    pos2, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use egui_extras::{Column, TableBuilder};
use rbu_core::{AppEntry, AppSource, CertificateStatus, QuietSupport};

use crate::state::sort::{source_label, SortKey};
use crate::state::view_model::{
    architecture_label, installer_label, quiet_label, registry_path, AppListModel,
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
    /// Toggle the protected flag, which keeps the app out of bulk uninstalls.
    ToggleProtect(String),
    /// Save the Inspector's custom silent flags for one app.
    ApplyQuietOverride {
        app_id: String,
        text: String,
    },
    ClearQuietOverride(String),
    RemoveDeadRegistry(String),
    /// Open the export dialog for the current selection.
    ExportSelected,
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

mod columns;
mod header;
mod menu;
mod rows;

pub(crate) use columns::SIZE_GUTTER;
use columns::*;

/// `(all_selected, some_selected)` for the header checkbox, counted against
/// selectable (non-protected) visible rows: `select_all_filtered` skips
/// protected apps, so they must not keep `all_selected` permanently false.
fn header_selection_state(model: &AppListModel) -> (bool, bool) {
    let selectable_visible = model
        .filtered_indices
        .iter()
        .filter(|index| !model.is_protected(&model.apps[**index].id))
        .count();
    let selected_visible = model.selected_visible();
    let all_selected = selectable_visible > 0 && selected_visible == selectable_visible;
    let some_selected = selected_visible > 0 && selected_visible < selectable_visible;
    (all_selected, some_selected)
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
        let ctx = ui.ctx().clone();
        let width_state_id = egui::Id::new(("apps-table-column-widths", columns.mask()));
        let last_widths: Vec<f32> = ui
            .data(|data| data.get_temp::<Vec<f32>>(width_state_id))
            .unwrap_or_default();
        let mut mins = vec![CHECKBOX_WIDTH, ICON_WIDTH, NAME_MIN];
        if columns.publisher {
            mins.push(PUBLISHER_MIN);
        }
        if columns.version {
            mins.push(VERSION_MIN);
        }
        mins.push(SIZE_MIN);
        if columns.install_date {
            mins.push(INSTALL_DATE_MIN);
        }
        if columns.source {
            mins.push(SOURCE_MIN);
        }
        if columns.certificate {
            mins.push(CERTIFICATE_MIN);
        }
        if columns.quiet {
            mins.push(QUIET_MIN);
        }
        let caps = column_caps(
            available - ui.spacing().scroll.allocated_width(),
            &last_widths,
            &mins,
            2,
        );
        let mut painted_widths = Vec::with_capacity(mins.len());
        let mut column_index = 3;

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

        let (all_selected, some_selected) = header_selection_state(model);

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
            // Name takes the leftover width, so it stays responsive instead of
            // freezing its previous frame width when the window or Inspector
            // changes. The user-resizable columns keep their own widths.
            .column(
                Column::remainder()
                    .at_least(NAME_MIN)
                    .clip(true)
                    .resizable(false),
            );
        if columns.publisher {
            builder = builder.column(
                Column::initial(widths.publisher)
                    .at_least(PUBLISHER_MIN)
                    .at_most(caps[column_index])
                    .clip(true),
            );
            column_index += 1;
        }
        if columns.version {
            builder = builder.column(
                Column::initial(widths.version)
                    .at_least(VERSION_MIN)
                    .at_most(caps[column_index])
                    .clip(true),
            );
            column_index += 1;
        }
        builder = builder.column(
            Column::initial(SIZE_INITIAL)
                .at_least(SIZE_MIN)
                .at_most(caps[column_index])
                .clip(true),
        );
        column_index += 1;
        if columns.install_date {
            builder = builder.column(
                Column::initial(INSTALL_DATE_INITIAL)
                    .at_least(INSTALL_DATE_MIN)
                    .at_most(caps[column_index])
                    .clip(true),
            );
            column_index += 1;
        }
        if columns.source {
            builder = builder.column(
                Column::initial(widths.source)
                    .at_least(SOURCE_MIN)
                    .at_most(caps[column_index])
                    .clip(true),
            );
            column_index += 1;
        }
        if columns.certificate {
            builder = builder.column(
                Column::initial(CERTIFICATE_INITIAL)
                    .at_least(CERTIFICATE_MIN)
                    .at_most(caps[column_index])
                    .clip(true),
            );
            column_index += 1;
        }
        if columns.quiet {
            builder = builder.column(
                Column::initial(QUIET_INITIAL)
                    .at_least(QUIET_MIN)
                    .at_most(caps[column_index])
                    .clip(true),
            );
        }
        let table = builder;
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
                header_bottom = Some(header::header(
                    &mut header,
                    columns,
                    sorted,
                    ascending,
                    all_selected,
                    some_selected,
                    actions,
                    &mut painted_widths,
                ));
                ctx.data_mut(|data| {
                    data.insert_temp(width_state_id, std::mem::take(&mut painted_widths));
                });
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, model.filtered_indices.len(), |mut row| {
                    let index = model.filtered_indices[row.index()];
                    let app = &model.apps[index];
                    let app_id = app.id.clone();
                    row.set_selected(model.focused.as_deref() == Some(app_id.as_str()));
                    let mut view = rows::RowView {
                        model,
                        app,
                        app_id,
                        size_text: model.size_text(index),
                        date_text: model.date_text(index),
                        columns,
                        table_rect,
                        tokens,
                        shift_held,
                        can_remove,
                        actions,
                    };
                    rows::row(&mut row, &mut view, icons, icon_requests);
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

/// Per-column upper bounds that keep the adjustable columns inside the table
/// while leaving Name its minimum. The most recent painted widths stand in for
/// the widths the table owns internally.
fn column_caps(available: f32, last: &[f32], mins: &[f32], remainder: usize) -> Vec<f32> {
    let count = mins.len();
    let mut caps = vec![f32::INFINITY; count];
    if last.len() != count || count == 0 || remainder >= count {
        return caps;
    }
    let gaps = COLUMN_GAP * count.saturating_sub(1) as f32;
    let target_fixed = available - gaps - mins[remainder];
    let fixed_sum: f32 = last
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != remainder)
        .map(|(_, width)| *width)
        .sum();
    if fixed_sum <= target_fixed {
        for (index, cap) in caps.iter_mut().enumerate() {
            if index != remainder {
                *cap = (target_fixed - (fixed_sum - last[index])).max(mins[index]);
            }
        }
        return caps;
    }

    // The table shrank. Give back the overflow from the adjustable columns in
    // proportion to the slack each one had, instead of resetting the layout.
    let excess = fixed_sum - target_fixed;
    let total_slack: f32 = (0..count)
        .filter(|index| *index != remainder)
        .map(|index| (last[index] - mins[index]).max(0.0))
        .sum();
    let ratio = if total_slack > 0.0 {
        (excess / total_slack).min(1.0)
    } else {
        1.0
    };
    for (index, cap) in caps.iter_mut().enumerate() {
        if index != remainder {
            let slack = (last[index] - mins[index]).max(0.0);
            *cap = (last[index] - slack * ratio).max(mins[index]);
        }
    }
    caps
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

    #[test]
    fn header_selection_state_excludes_protected_rows() {
        let mut model = AppListModel::default();
        model.set_apps(vec![
            AppEntry::new("alpha", "Alpha", AppSource::Registry),
            AppEntry::new("beta", "Beta", AppSource::Registry),
            AppEntry::new("gamma", "Gamma", AppSource::Registry),
        ]);
        model.toggle_protected("beta");
        assert_eq!(model.visible_count(), 3);

        // Protected + visible, nothing selected.
        assert_eq!(header_selection_state(&model), (false, false));

        model.toggle_selection("alpha");
        assert_eq!(header_selection_state(&model), (false, true));

        model.select_all_filtered();
        assert!(!model.selected.contains("beta"));
        assert_eq!(
            header_selection_state(&model),
            (true, false),
            "every selectable row is selected, so the header clears on the next click"
        );

        // No selectable rows at all: never vacuously all-selected.
        model.toggle_protected("alpha");
        model.toggle_protected("gamma");
        assert_eq!(header_selection_state(&model), (false, false));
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

    /// A protected row names the state with the compact accent pill, painted
    /// inside the row and never as a text suffix.
    #[test]
    fn protected_rows_paint_the_accent_pill_in_both_themes() {
        use crate::state::settings::ThemeSetting;
        use crate::test_support::{paint, texts, THEMES};
        use crate::worker::icons::{IconCache, IconRequest};
        use std::sync::mpsc;

        for theme_setting in THEMES {
            let mut model = AppListModel::default();
            model.set_apps(vec![
                AppEntry::new("alpha", "Alpha", AppSource::Registry),
                AppEntry::new("beta", "Beta", AppSource::Msi),
            ]);
            model.toggle_protected("alpha");
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);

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
                texts(&shapes).iter().any(|(text, _)| text == "Protected"),
                "{theme_setting:?}: the protected row pill is missing"
            );
            let pill = shapes.iter().find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == tokens.accent_soft
                        && rect.corner_radius.nw == 4
                        && (rect.rect.height() - 17.0).abs() < 0.5 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            });
            let pill = pill.unwrap_or_else(|| panic!("{theme_setting:?}: accent pill missing"));
            assert!(
                pill.width() >= 58.0,
                "{theme_setting:?}: the pill is too narrow for its label"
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
                model.sort = sort.clone();
                model.set_apps(vec![
                    AppEntry::new("a", "Alpha", AppSource::Registry),
                    AppEntry::new("b", "Beta", AppSource::Msi),
                ]);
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

    #[test]
    fn dragged_application_column_survives_resize_without_reset() {
        use crate::state::settings::ThemeSetting;
        use crate::worker::icons::{IconCache, IconRequest};
        use rbu_core::{AppEntry, AppSource};
        use std::sync::mpsc;

        fn run(
            ctx: &egui::Context,
            model: &AppListModel,
            icons: &mut IconCache,
            requests: &mpsc::Sender<IconRequest>,
            actions: &mut Vec<RowAction>,
            width: f32,
            events: Vec<egui::Event>,
        ) -> egui::FullOutput {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        show(ui, model, icons, requests, None, false, actions);
                    });
            })
        }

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
        model.set_apps(vec![
            AppEntry::new("a", "Alpha", AppSource::Registry),
            AppEntry::new("b", "Beta", AppSource::Msi),
        ]);
        let mut icons = IconCache::default();
        let (requests, _service) = mpsc::channel::<IconRequest>();
        let mut actions = Vec::new();
        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![],
        );
        let output = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![],
        );

        let header_left = |output: &egui::FullOutput, label: &str| {
            crate::test_support::texts(&output.shapes)
                .into_iter()
                .find(|(text, _)| text == label)
                .map(|(_, rect)| rect.left())
                .unwrap_or_else(|| panic!("the table paints the {label:?} header"))
        };
        let default_width = header_left(&output, "Version") - header_left(&output, "Publisher");
        let version = crate::test_support::texts(&output.shapes)
            .into_iter()
            .find(|(text, _)| text == "Version")
            .map(|(_, rect)| rect)
            .expect("Version header");
        let y = version.center().y;
        let separator = (1..=24)
            .map(|offset| version.left() - offset as f32)
            .find(|&x| {
                let output = run(
                    &ctx,
                    &model,
                    &mut icons,
                    &requests,
                    &mut actions,
                    1400.0,
                    vec![egui::Event::PointerMoved(egui::pos2(x, y))],
                );
                output.platform_output.cursor_icon == egui::CursorIcon::ResizeColumn
            })
            .expect("Publisher resize handle");
        let start = egui::pos2(separator, y);
        let end = egui::pos2(start.x + 70.0, y);
        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![egui::Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![egui::Event::PointerMoved(end)],
        );
        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![egui::Event::PointerMoved(end)],
        );
        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![egui::Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![],
        );
        let dragged = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1400.0,
            vec![],
        );
        let dragged_width = header_left(&dragged, "Version") - header_left(&dragged, "Publisher");
        assert!(
            dragged_width > default_width + 40.0,
            "Publisher should follow the drag: {default_width:.1} -> {dragged_width:.1}"
        );

        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1200.0,
            vec![],
        );
        let narrower = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            1200.0,
            vec![],
        );
        let preserved = header_left(&narrower, "Version") - header_left(&narrower, "Publisher");
        let fresh_1200 = column_widths(1200.0).publisher + COLUMN_GAP;
        assert!(
            preserved > fresh_1200 + 40.0,
            "window resize reset the dragged Publisher column: fresh@1200={fresh_1200:.1}, dragged={dragged_width:.1}, preserved={preserved:.1}"
        );

        let _ = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            960.0,
            vec![],
        );
        let narrow = run(
            &ctx,
            &model,
            &mut icons,
            &requests,
            &mut actions,
            960.0,
            vec![],
        );
        let panel_right = 960.0 - 12.0;
        let mut escaped = Vec::new();
        let mut clipped = Vec::new();
        for shape in &narrow.shapes {
            let egui::Shape::Text(text) = &shape.shape else {
                continue;
            };
            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
            let label = text.galley.text().to_owned();
            if rect.right() > panel_right + 0.5 && shape.clip_rect.right() > panel_right + 0.5 {
                escaped.push(label.clone());
            }
            if rect.right() > shape.clip_rect.right() + 0.5 {
                clipped.push(label);
            }
        }
        assert!(escaped.is_empty(), "{escaped:?}");
        assert!(clipped.is_empty(), "{clipped:?}");
        assert!(
            crate::test_support::texts(&narrow.shapes)
                .iter()
                .any(|(label, _)| label == "Name"),
            "Name must survive the narrowed table"
        );
    }

    /// Painted-geometry guard for the table spacing polish: pills stay compact
    /// instead of inheriting the 34px row, the checkbox clears the card edge and
    /// shares one x between header and body, and Size keeps its right gutter.
    #[test]
    fn polish_spacing_holds_in_painted_table() {
        use crate::state::settings::ThemeSetting;
        use crate::state::view_model::format_size;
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

        let mut app = AppEntry::new("a", "Alpha", AppSource::Registry);
        app.estimated_size_bytes = Some(132_276_000);
        app.install_date = Some(
            time::Date::from_calendar_date(2026, time::Month::November, 13).expect("valid date"),
        );
        app.certificate_status = CertificateStatus::Unsigned;
        app.quiet_support = QuietSupport::Uncertain;
        let mut model = AppListModel::default();
        model.set_apps(vec![app]);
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
