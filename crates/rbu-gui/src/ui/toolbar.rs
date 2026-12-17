use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Response, Sense, Shape,
    Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::state::filters::{Filters, SOURCE_FILTERS};
use crate::state::view_model::AppListModel;
use crate::theme;
use crate::ui::{
    chip_toned, fluent_checkbox, focus_ring, ghost_button, neutral_toggle_chip, primary_button,
    secondary_button, Tone,
};

/// Available width at or above which the command bar stays on one row.
///
/// Available width is the viewport minus the 12px CentralPanel margins, so 1416px
/// is a 1440px window. The single row needs the search minimum (180px) plus the
/// fixed worst-case chrome from [`single_row_chrome`]. With actions present
/// there are four 6px gaps (field→search Clear, search Clear→filter strip,
/// filter strip→Clear slot, Clear slot→actions): 49 + 690 + 110 + 363 + 4 × 6 =
/// 1236px, so 180 + 1236 = 1416px, exactly the 1416px available width of a
/// 1440px window. Wrapping depends only on the viewport, not on active filters
/// or selection.
pub const SINGLE_ROW_WIDTH: f32 = 1416.0;

/// Narrowest search field on the single row.
const SEARCH_MIN_WIDTH: f32 = 180.0;
/// Widest search field on the single row; the rest of the width goes to the chips.
const SEARCH_MAX_WIDTH: f32 = 260.0;
/// Gap between clusters on the single row (also the toolbar's item spacing).
/// Tightened from 8px so the worst-case Clear filters button clears Export.
const CLUSTER_GAP: f32 = 6.0;
/// Worst-case search `Clear` ghost button (measured with `ghost_button`).
const SEARCH_CLEAR_WIDTH: f32 = 49.0;
/// Worst-case filter strip: seven chips (`Source (12)`, `Invalid uninstallers`)
/// plus the hairline separator and the gaps between them (measured from the
/// painted capsules at 1800px).
const FILTER_STRIP_WIDTH: f32 = 690.0;
/// Clear slot: fixed width for the worst-case `Clear filters (12)` ghost button
/// (measured 110px); blank when no filter is active.
const CLEAR_SLOT_WIDTH: f32 = 110.0;
/// Worst-case action cluster width, including its internal gaps: `Uninstall
/// selected (12)`, `Export selected (12)` and `Rescan` buttons (measured
/// 132.8 + 145.8 + 59.7 = 338.3px of button rects, plus internal gaps; the
/// reserved 363px covers the widest painted cluster at 1440px).
const ACTION_CLUSTER_WIDTH: f32 = 363.0;

/// What the command bar may render to the right of the filters.
#[derive(Clone, Copy, Default)]
pub struct CommandBar {
    pub scanning: bool,
    pub selected: usize,
    /// Applications only: render Rescan and the primary Uninstall CTA.
    pub actions: bool,
}

#[derive(Clone, Copy, Default)]
pub struct ToolbarOutput {
    pub filters_changed: bool,
    pub rescan: bool,
    pub uninstall: bool,
    /// Open the export dialog for the current selection.
    pub export: bool,
}

/// Sunken search field with a painted magnifier and the `Ctrl+F` keycap hint.
///
/// Shared by the Applications, Hidden and Startup toolbars so the field reads
/// the same everywhere. Callers react to `changed()` and to "Clear" themselves.
pub fn search_field(
    ui: &mut Ui,
    id: egui::Id,
    text: &mut String,
    hint: &str,
    focus: &mut bool,
) -> Response {
    let width = field_width(ui.available_width());
    field(ui, id, text, hint, width, Some(focus), true, true)
}

/// The same field inside a modal, where no global shortcut focuses it.
pub fn filter_field(ui: &mut Ui, id: egui::Id, text: &mut String, hint: &str) -> Response {
    let width = field_width(ui.available_width());
    field(ui, id, text, hint, width, None, false, true)
}

/// The same outline without the magnifier, filling the available width.
///
/// `input_bg` is only 1.11:1 against `canvas`, so the field's border and its
/// 1.5px focus stroke are the boundary a keyboard user relies on; keeping one
/// implementation keeps that true for every field in the app.
pub fn path_field(ui: &mut Ui, id: egui::Id, text: &mut String, hint: &str) -> Response {
    let width = ui.available_width().max(160.0);
    field(ui, id, text, hint, width, None, false, false)
}

/// 300px when the bar has room, 240px when it is stacked or narrow.
fn field_width(available: f32) -> f32 {
    if available >= 760.0 {
        300.0
    } else {
        240.0
    }
}

#[allow(clippy::too_many_arguments)]
fn field(
    ui: &mut Ui,
    id: egui::Id,
    text: &mut String,
    hint: &str,
    width: f32,
    focus: Option<&mut bool>,
    keycap: bool,
    glyph: bool,
) -> Response {
    let tokens = *theme::tokens(ui);
    let left_inset = if glyph { 26 } else { 10 };
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            for state in [
                &mut widgets.noninteractive,
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_stroke = Stroke::NONE;
                state.corner_radius = CornerRadius::same(6);
            }
            ui.add(
                TextEdit::singleline(text)
                    .id(id)
                    .hint_text(hint)
                    .background_color(tokens.input_bg)
                    .margin(Margin {
                        left: left_inset,
                        right: 10,
                        top: 6,
                        bottom: 6,
                    })
                    .desired_width(width),
            )
        })
        .inner;

    if let Some(focus) = focus {
        if *focus {
            response.request_focus();
            *focus = false;
        }
    }

    let rect = response.rect;
    // The field cannot carry its own stroke, so draw the state ring after it.
    let (width, color) = if response.has_focus() {
        (1.5, tokens.focus)
    } else if response.hovered() {
        (1.0, tokens.control_border_hover)
    } else {
        (1.0, tokens.border_strong)
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(width, color),
        StrokeKind::Inside,
    );

    let glyph_color = if response.has_focus() {
        tokens.accent
    } else {
        tokens.text_faint
    };
    if glyph {
        let center = pos2(rect.left() + 13.0, rect.center().y);
        let stroke = Stroke::new(1.4, glyph_color);
        ui.painter().circle_stroke(center, 3.4, stroke);
        ui.painter().line_segment(
            [
                pos2(center.x + 2.6, center.y + 2.6),
                pos2(center.x + 5.6, center.y + 5.6),
            ],
            stroke,
        );
    }

    if keycap && text.is_empty() && !response.has_focus() {
        let galley = ui.painter().layout_no_wrap(
            "Ctrl+F".to_owned(),
            FontId::proportional(10.0),
            tokens.text_faint,
        );
        let size = Vec2::new(galley.size().x + 10.0, 16.0);
        let key_rect = egui::Rect::from_center_size(
            pos2(rect.right() - 8.0 - size.x / 2.0, rect.center().y),
            size,
        );
        ui.painter().rect(
            key_rect,
            3.0,
            tokens.sunken,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
        ui.painter().galley(
            key_rect.center() - galley.size() / 2.0,
            galley,
            tokens.text_faint,
        );
    }

    response
}

/// Whether the command bar wraps to two rows at `available` width.
///
/// Wrapping depends only on the viewport width. Optional controls and active
/// filters use the fixed worst-case width, so they never flip the layout while
/// the user is interacting with it.
pub fn stacks(available: f32) -> bool {
    available < SINGLE_ROW_WIDTH
}

/// Fixed horizontal space the single row keeps besides the search field: the
/// search Clear button, the worst-case filter strip, the Clear slot, and (with
/// actions) the action cluster. Gap transitions with search Clear present:
/// field→search Clear, search Clear→strip, strip→slot, and (with actions)
/// slot→actions, so four gaps with actions and three without. Never depends
/// on live filter, search, or selection state.
fn single_row_chrome(actions: bool) -> f32 {
    let actions_width = if actions { ACTION_CLUSTER_WIDTH } else { 0.0 };
    let gaps = if actions { 4.0 } else { 3.0 } * CLUSTER_GAP;
    SEARCH_CLEAR_WIDTH + FILTER_STRIP_WIDTH + CLEAR_SLOT_WIDTH + actions_width + gaps
}
/// Search width on the single row: the viewport minus the fixed chrome, clamped.
fn single_row_search_width(available: f32, actions: bool) -> f32 {
    (available - single_row_chrome(actions)).clamp(SEARCH_MIN_WIDTH, SEARCH_MAX_WIDTH)
}

fn left_aligned_row(ui: &mut Ui, wrap: bool, add_contents: impl FnOnce(&mut Ui)) {
    // Allocate the row across the viewport and always flow from the left,
    // independent of any alignment inherited from the parent layout.
    let initial_size = vec2(
        ui.available_size_before_wrap().x,
        ui.spacing().interact_size.y,
    );
    ui.allocate_ui_with_layout(
        initial_size,
        Layout::left_to_right(Align::Center).with_main_wrap(wrap),
        add_contents,
    );
}

/// Unified command and filter bar; returns the actions the view must apply.
pub fn show(
    ui: &mut Ui,
    model: &mut AppListModel,
    search_id: egui::Id,
    focus_search: &mut bool,
    bar: CommandBar,
) -> ToolbarOutput {
    let mut output = ToolbarOutput::default();
    let before = model.filters.clone();
    let width = ui.available_width();
    // The fixed worst-case threshold makes this decision depend only on the
    // viewport, so toggling filters can never switch rows or alignment.
    let stacked = stacks(width);

    if stacked {
        left_aligned_row(ui, false, |ui| {
            search_cluster(ui, model, search_id, focus_search);
            if bar.actions {
                action_cluster(ui, bar, &mut output);
            }
        });
        ui.add_space(6.0);
        left_aligned_row(ui, true, |ui| {
            filter_cluster(ui, model, false);
        });
    } else {
        let search_width = single_row_search_width(width, bar.actions);
        left_aligned_row(ui, false, |ui| {
            ui.spacing_mut().item_spacing.x = CLUSTER_GAP;
            search_cluster_sized(ui, model, search_id, focus_search, search_width);
            filter_cluster(ui, model, true);
            // Fixed Clear slot: exactly CLEAR_SLOT_WIDTH, blank with no active
            // filters, so the reset control never moves the action cluster.
            ui.allocate_ui_with_layout(
                vec2(CLEAR_SLOT_WIDTH, ui.spacing().interact_size.y),
                Layout::left_to_right(Align::Center),
                |ui| clear_filters_button(ui, model),
            );
            if bar.actions {
                // Last: the right-to-left child claims the remaining width.
                action_cluster(ui, bar, &mut output);
            }
        });
    }

    if model.filters != before {
        model.recompute();
        output.filters_changed = true;
    }
    output
}

fn search_cluster(
    ui: &mut Ui,
    model: &mut AppListModel,
    search_id: egui::Id,
    focus_search: &mut bool,
) {
    let width = field_width(ui.available_width());
    search_cluster_sized(ui, model, search_id, focus_search, width);
}

fn search_cluster_sized(
    ui: &mut Ui,
    model: &mut AppListModel,
    search_id: egui::Id,
    focus_search: &mut bool,
    width: f32,
) {
    let response = field(
        ui,
        search_id,
        &mut model.search,
        "Search apps, publishers, paths…",
        width,
        Some(focus_search),
        true,
        true,
    );
    if response.changed() {
        model.recompute();
    }
    if !model.search.is_empty() && ghost_button(ui, "Clear").clicked() {
        model.search.clear();
        model.recompute();
    }
}

fn filter_cluster(ui: &mut Ui, model: &mut AppListModel, single_row: bool) {
    let tokens = *theme::tokens(ui);
    if neutral_toggle_chip(
        ui,
        model.filters.hide_system,
        "Hide system",
        "Exclude entries flagged as system components",
    )
    .clicked()
    {
        model.filters.hide_system = !model.filters.hide_system;
    }
    if neutral_toggle_chip(
        ui,
        model.filters.show_store,
        "Store apps",
        "Include Microsoft Store / AppX packages",
    )
    .clicked()
    {
        model.filters.show_store = !model.filters.show_store;
    }
    if neutral_toggle_chip(
        ui,
        model.filters.show_orphaned,
        "Orphaned",
        "Include apps that no longer have a registered install location",
    )
    .clicked()
    {
        model.filters.show_orphaned = !model.filters.show_orphaned;
    }
    source_chip(ui, &mut model.filters);

    // A hairline keeps the neutral toggles apart from the toned exception filters.
    ui.add_space(2.0);
    let (rule, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rule, 0.0, tokens.border);
    ui.add_space(2.0);

    if chip_toned(
        ui,
        model.filters.invalid_only,
        Tone::Accent,
        "Invalid uninstallers",
        "Show only apps with no usable uninstall command (AppX and Steam excluded)",
    )
    .clicked()
    {
        model.filters.invalid_only = !model.filters.invalid_only;
    }
    if chip_toned(
        ui,
        model.filters.unsigned_only,
        Tone::Warning,
        "Unsigned",
        "Show only apps whose uninstaller is unsigned",
    )
    .clicked()
    {
        model.filters.unsigned_only = !model.filters.unsigned_only;
    }
    if chip_toned(
        ui,
        model.filters.protected_only,
        Tone::Accent,
        "Protected",
        "Show only apps excluded from bulk uninstalls",
    )
    .clicked()
    {
        model.filters.protected_only = !model.filters.protected_only;
    }

    // The stacked layout keeps the reset at the end of the chip row; the single
    // row draws it in its fixed slot instead.
    if !single_row {
        clear_filters_button(ui, model);
    }
}

/// The reset control; draws nothing when no filter is active.
fn clear_filters_button(ui: &mut Ui, model: &mut AppListModel) {
    let active = model.filters.active_count();
    if active > 0
        && ghost_button(ui, format!("Clear filters ({active})"))
            .on_hover_text("Restore the default filter set")
            .clicked()
    {
        model.filters = Filters::default();
    }
}

const SOURCE_CHIP_HEIGHT: f32 = 26.0;
/// Stable id of the Source popup, shared by the trigger, keyboard toggle, and tests.
pub const SOURCE_POPUP_ID: &str = "applications_source_filter_popup";
const SOURCE_MENU_WIDTH: f32 = 190.0;

fn source_chip_label(filters: &Filters) -> String {
    if filters.sources.is_empty() {
        "Source".to_owned()
    } else {
        format!("Source ({})", filters.sources.len())
    }
}

/// Compact dropdown filter for the provider source, matching the neutral
/// toolbar chips and the Tools menu trigger.
fn source_chip(ui: &mut Ui, filters: &mut Filters) {
    let tokens = *theme::tokens(ui);
    let label = source_chip_label(filters);
    let active = !filters.sources.is_empty();
    let font = if active {
        FontId::new(12.0, theme::semibold_family())
    } else {
        FontId::proportional(12.0)
    };
    let base_color = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    let galley = ui.painter().layout_no_wrap(label, font, base_color);
    // Reserve the widest possible label once, so the button (and every chip
    // after it) stays put while the selection count changes.
    let widest = ui.painter().layout_no_wrap(
        "Source (12)".to_owned(),
        FontId::new(12.0, theme::semibold_family()),
        base_color,
    );
    let width = (10.0 + galley.size().x + 7.0 + 8.0 + 10.0)
        .max(10.0 + widest.size().x + 7.0 + 8.0 + 10.0)
        .ceil();
    // Stable explicit id: the Source popup must not depend on sibling widgets or
    // on the footprint panel that may appear or disappear around the toolbar.
    let popup_id = egui::Id::new(SOURCE_POPUP_ID);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, SOURCE_CHIP_HEIGHT), Sense::hover());
    let response = ui.interact(rect, popup_id.with("trigger"), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            if active {
                "Source filter, active"
            } else {
                "Source filter"
            },
        )
    });

    if response.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
        })
    {
        egui::Popup::toggle_id(ui.ctx(), popup_id);
    }
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let hovered = response.hovered();
    let fill = if active {
        tokens.chip_on_bg
    } else if open || hovered {
        tokens.overlay_hover
    } else {
        Color32::TRANSPARENT
    };
    let border = if active {
        tokens.chip_on_border
    } else if open || hovered {
        tokens.control_border_hover
    } else {
        tokens.border
    };
    ui.painter().rect_filled(rect, 13.0, fill);
    ui.painter()
        .rect_stroke(rect, 13.0, Stroke::new(1.0, border), StrokeKind::Inside);
    let text_color = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );

    let chevron = Stroke::new(
        1.5,
        if active || open {
            tokens.text
        } else {
            tokens.text_muted
        },
    );
    let center = pos2(rect.right() - 14.0, rect.center().y);
    let direction = if open { -1.0 } else { 1.0 };
    ui.painter().line_segment(
        [
            center + vec2(-4.0, -2.0 * direction),
            center + vec2(0.0, 2.0 * direction),
        ],
        chevron,
    );
    ui.painter().line_segment(
        [
            center + vec2(0.0, 2.0 * direction),
            center + vec2(4.0, -2.0 * direction),
        ],
        chevron,
    );
    focus_ring(ui, &response, 13);
    let response = response.on_hover_text("Filter apps by discovery source");

    egui::Popup::menu(&response)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .style(move |style: &mut egui::Style| {
            style.visuals.window_fill = tokens.raised;
            style.visuals.window_stroke = Stroke::new(1.0, tokens.border);
            style.visuals.menu_corner_radius = egui::CornerRadius::same(8);
            style.spacing.menu_margin = egui::Margin::same(5);

            let widgets = &mut style.visuals.widgets;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_stroke = Stroke::NONE;
            widgets.inactive.fg_stroke.color = tokens.text;
            widgets.hovered.weak_bg_fill = tokens.overlay_hover;
            widgets.hovered.bg_stroke = Stroke::NONE;
            widgets.active.weak_bg_fill = tokens.overlay_pressed;
            widgets.active.bg_stroke = Stroke::NONE;
            widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.noninteractive.fg_stroke.color = tokens.text_faint;
        })
        .show(|ui| {
            ui.set_min_width(SOURCE_MENU_WIDTH);
            if ui
                .add(
                    egui::Button::new(egui::RichText::new("All sources").size(12.5))
                        .min_size(Vec2::new(SOURCE_MENU_WIDTH, 24.0))
                        .corner_radius(6),
                )
                .clicked()
            {
                filters.clear_sources();
            }
            ui.add_space(3.0);
            ui.separator();
            ui.add_space(3.0);
            for (source, label) in SOURCE_FILTERS {
                let selected = filters.sources.contains(&source);
                ui.horizontal(|ui| {
                    let mut toggled = false;
                    if fluent_checkbox(ui, selected, false, label).clicked() {
                        toggled = true;
                    }
                    let response = ui.add(
                        egui::Label::new(egui::RichText::new(label).size(12.5).color(tokens.text))
                            .sense(Sense::click()),
                    );
                    if response.clicked() {
                        toggled = true;
                    }
                    if toggled {
                        filters.toggle_source(source);
                    }
                });
            }
        });
}

fn action_cluster(ui: &mut Ui, bar: CommandBar, output: &mut ToolbarOutput) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let label = if bar.selected > 0 {
            format!("Uninstall selected ({})", bar.selected)
        } else {
            "Uninstall selected".to_owned()
        };
        let uninstall = ui
            .add_enabled_ui(bar.selected > 0 && !bar.scanning, |ui| {
                primary_button(ui, label)
            })
            .inner;
        if uninstall
            .on_hover_text("Review and uninstall the selected apps")
            .clicked()
        {
            output.uninstall = true;
        }
        let rescan = ui
            .add_enabled_ui(!bar.scanning, |ui| rescan_button(ui, bar.scanning))
            .inner;
        if rescan
            .on_hover_text(if bar.scanning {
                "Scanning installed applications…"
            } else {
                "Rescan installed applications (F5)"
            })
            .clicked()
        {
            output.rescan = true;
        }
        // Present only with a selection, so the bar never spends width on an
        // action that cannot run. It sits left of Rescan in reading order.
        if bar.selected > 0
            && secondary_button(ui, format!("Export selected ({})", bar.selected))
                .on_hover_text("Write the selected apps as app IDs, CSV, or JSON")
                .clicked()
        {
            output.export = true;
        }
    });
}

/// Secondary button with a painted circular refresh glyph.
///
/// Shared with the Startup command bar so both tables carry the same Rescan
/// affordance, glyph included.
pub(crate) fn rescan_button(ui: &mut Ui, scanning: bool) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let text = if scanning { "Scanning…" } else { "Rescan" };
    let color = if enabled {
        tokens.text
    } else {
        tokens.text_faint
    };
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let glyph = 12.0;
    let gap = 6.0;
    let width = (10.0 + glyph + gap + galley.size().x + 10.0).ceil();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let (fill, stroke) = if !enabled {
        (tokens.sunken, Stroke::NONE)
    } else if pressed {
        (tokens.pressed, Stroke::new(1.0, tokens.border_strong))
    } else if hovered {
        (tokens.hover, Stroke::new(1.0, tokens.border_strong))
    } else {
        (tokens.surface, Stroke::new(1.0, tokens.border_strong))
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let center = pos2(rect.left() + 10.0 + glyph / 2.0, rect.center().y);
    paint_refresh(ui, center, color);
    ui.painter().galley(
        pos2(
            rect.left() + 10.0 + glyph + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.5),
            CornerRadius::same(5),
            Stroke::new(1.5, tokens.focus),
            StrokeKind::Inside,
        );
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, text));
    response
}

/// A 270-degree arc with a small arrowhead, drawn as vector points.
fn paint_refresh(ui: &Ui, center: Pos2, color: Color32) {
    let radius = 4.4;
    let start = -0.42 * std::f32::consts::PI;
    let end = 1.35 * std::f32::consts::PI;
    let steps = 22;
    let mut points = Vec::with_capacity(steps + 1);
    for index in 0..=steps {
        let t = index as f32 / steps as f32;
        let angle = start + (end - start) * t;
        points.push(center + vec2(angle.cos() * radius, angle.sin() * radius));
    }
    let stroke = Stroke::new(1.4, color);
    ui.painter().add(Shape::line(points, stroke));
    let tangent = vec2(-end.sin(), end.cos());
    let normal = vec2(end.cos(), end.sin());
    let tip = center + vec2(end.cos() * radius, end.sin() * radius) + tangent * 2.2;
    let base = center + vec2(end.cos() * radius, end.sin() * radius) - tangent * 1.2;
    ui.painter().add(Shape::convex_polygon(
        vec![tip, base + normal * 2.2, base - normal * 2.2],
        color,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::stacks;
    use crate::state::view_model::AppListModel;

    fn source_filter_frame(
        ctx: &egui::Context,
        model: &mut AppListModel,
        focus_search: &mut bool,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    super::show(
                        ui,
                        model,
                        egui::Id::new("source-filter-test-search"),
                        focus_search,
                        super::CommandBar {
                            scanning: false,
                            selected: 0,
                            actions: true,
                        },
                    );
                });
        })
    }

    fn click_source_filter(
        ctx: &egui::Context,
        model: &mut AppListModel,
        focus_search: &mut bool,
        position: egui::Pos2,
    ) {
        let _ = source_filter_frame(
            ctx,
            model,
            focus_search,
            vec![egui::Event::PointerMoved(position)],
        );
        let _ = source_filter_frame(
            ctx,
            model,
            focus_search,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = source_filter_frame(
            ctx,
            model,
            focus_search,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }

    fn painted_rect(output: &egui::FullOutput, label: &str) -> egui::Rect {
        crate::test_support::texts(&output.shapes)
            .into_iter()
            .find(|(text, _)| text == label)
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| panic!("{label:?} was not painted"))
    }

    fn source_button_rect(output: &egui::FullOutput) -> egui::Rect {
        crate::test_support::texts(&output.shapes)
            .into_iter()
            .find(|(text, _)| text == "Source" || text.starts_with("Source ("))
            .map(|(_, rect)| rect)
            .expect("Source filter button")
    }

    fn checkbox_point(label_rect: egui::Rect) -> egui::Pos2 {
        // The 16px checkbox is followed by the row's 8px item spacing, so the
        // label starts 24px right of the checkbox and its center is 16px left
        // of the label's left edge.
        egui::pos2(label_rect.left() - 16.0, label_rect.center().y)
    }

    #[test]
    fn wraps_by_viewport_width_at_the_worst_case_threshold() {
        // Narrow available widths keep the two-row layout, regardless of which
        // filters, search text, or selection are active.
        for width in [
            960.0, 1000.0, 1100.0, 1239.0, 1240.0, 1280.0, 1319.0, 1320.0, 1360.0, 1399.0,
        ] {
            assert!(stacks(width), "{width}px must stack");
        }
        // 1400px available is the smallest single row; a 1440px viewport leaves
        // 1416px after the CentralPanel margins and a 1536px viewport 1512px.
        assert!(!stacks(super::SINGLE_ROW_WIDTH));
        assert!(!stacks(1416.0));
        assert!(!stacks(1512.0));
        assert!(!stacks(1920.0));
    }

    /// The selection bar in both themes: with a selection the export action is
    /// painted beside Rescan and the primary, and at 960px the bar wraps rather
    /// than clipping one of the three commands.
    #[test]
    fn the_selection_bar_offers_export_without_clipping() {
        use crate::state::filters::Filters;
        use crate::state::view_model::AppListModel;
        use crate::test_support::{clipped_text, paint, text_past, text_runs, texts, THEMES};
        use rbu_core::{AppEntry, AppSource};

        for theme_setting in THEMES {
            for (width, selected) in [
                (1440.0, 2_usize),
                (1320.0, 2),
                (1240.0, 0),
                (960.0, 2),
                (960.0, 0),
            ] {
                let mut model = AppListModel::default();
                model.filters = Filters::default();
                model.set_apps(vec![
                    AppEntry::new("app:1", "Alpha", AppSource::Registry),
                    AppEntry::new("app:2", "Beta", AppSource::Registry),
                ]);
                for index in 0..selected {
                    if let Some(app_index) = model.filtered_indices.get(index) {
                        let id = model.apps[*app_index].id.clone();
                        model.selected.insert(id);
                    }
                }
                let mut focus_search = false;
                let shapes = paint(width, 300.0, theme_setting, |ui| {
                    super::show(
                        ui,
                        &mut model,
                        egui::Id::new("toolbar-test-search"),
                        &mut focus_search,
                        super::CommandBar {
                            scanning: false,
                            selected,
                            actions: true,
                        },
                    );
                });
                let painted = texts(&shapes);
                let has = |label: &str| painted.iter().any(|(text, _)| text == label);
                assert!(
                    has("Rescan"),
                    "{theme_setting:?}@{width}: Rescan is missing"
                );
                assert!(
                    has(&format!("Uninstall selected ({selected})")) || selected == 0,
                    "{theme_setting:?}@{width}: the primary is missing"
                );
                if selected > 0 {
                    let label = format!("Export selected ({selected})");
                    assert!(has(&label), "{theme_setting:?}@{width}: {label} is missing");
                    assert!(
                        text_runs(&shapes, &label)
                            .iter()
                            .all(|run| run.opacity >= 0.999),
                        "{theme_setting:?}@{width}: the export action is painted as disabled"
                    );
                } else {
                    assert!(
                        !painted
                            .iter()
                            .any(|(text, _)| text.starts_with("Export selected")),
                        "{theme_setting:?}@{width}: no export action without a selection"
                    );
                }
                // Nothing may run past the bar, and no label may be cut off.
                assert!(
                    text_past(&shapes, width).is_empty(),
                    "{theme_setting:?}@{width}: the bar overflows: {:?}",
                    text_past(&shapes, width)
                );
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme_setting:?}@{width}: the bar clips text: {:?}",
                    clipped_text(&shapes)
                );
            }
        }
    }

    #[test]
    fn source_chip_opens_and_filters_by_source() {
        use crate::state::filters::SOURCE_FILTERS;
        use crate::state::settings::ThemeSetting;
        use rbu_core::{AppEntry, AppSource};

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        let mut model = AppListModel::default();
        model.set_apps(vec![
            AppEntry::new("reg", "Registry app", AppSource::Registry),
            AppEntry::new("msi", "MSI app", AppSource::Msi),
        ]);
        let mut focus_search = false;
        let _ = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        let output = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        let source = source_button_rect(&output);
        click_source_filter(&ctx, &mut model, &mut focus_search, source.center());
        let output = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        assert!(egui::Popup::is_any_open(&ctx), "Source menu did not open");
        assert!(painted_rect(&output, "All sources").width() > 0.0);
        for (_, label) in SOURCE_FILTERS {
            assert!(
                painted_rect(&output, label).width() > 0.0,
                "Source menu is missing {label:?}"
            );
        }

        // Checking and unchecking rows updates the model without dismissing the menu.
        let msi = checkbox_point(painted_rect(&output, "MSI"));
        click_source_filter(&ctx, &mut model, &mut focus_search, msi);
        let output = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "clicking a source checkbox closed the Source menu"
        );
        assert_eq!(model.filters.sources, vec![AppSource::Msi]);
        assert_eq!(model.filters.active_count(), 1);
        assert_eq!(model.visible_count(), 1);
        assert_eq!(model.row_app(0).unwrap().id, "msi");

        let registry = checkbox_point(painted_rect(&output, "Registry"));
        click_source_filter(&ctx, &mut model, &mut focus_search, registry);
        let output = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        assert!(egui::Popup::is_any_open(&ctx));
        assert_eq!(
            model.filters.sources,
            vec![AppSource::Msi, AppSource::Registry]
        );

        let registry = checkbox_point(painted_rect(&output, "Registry"));
        click_source_filter(&ctx, &mut model, &mut focus_search, registry);
        let output = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        assert!(egui::Popup::is_any_open(&ctx));
        assert_eq!(model.filters.sources, vec![AppSource::Msi]);

        let all_sources = painted_rect(&output, "All sources").center();
        click_source_filter(&ctx, &mut model, &mut focus_search, all_sources);
        let _ = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "clicking All sources closed the Source menu"
        );
        assert!(model.filters.sources.is_empty());

        // A click elsewhere in the window closes the menu cleanly.
        click_source_filter(
            &ctx,
            &mut model,
            &mut focus_search,
            egui::pos2(1430.0, 790.0),
        );
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "clicking outside did not close the Source menu"
        );

        // Clicking the anchor button again toggles it closed.
        let output = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        let source = source_button_rect(&output).center();
        click_source_filter(&ctx, &mut model, &mut focus_search, source);
        assert!(egui::Popup::is_any_open(&ctx), "Source menu did not reopen");
        let _ = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        click_source_filter(&ctx, &mut model, &mut focus_search, source);
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "clicking the Source button again did not close its menu"
        );

        // Esc closes it as well.
        let _ = source_filter_frame(&ctx, &mut model, &mut focus_search, vec![]);
        click_source_filter(&ctx, &mut model, &mut focus_search, source);
        assert!(egui::Popup::is_any_open(&ctx), "Source menu did not reopen");
        let _ = source_filter_frame(
            &ctx,
            &mut model,
            &mut focus_search,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "Esc did not close the Source menu"
        );
    }

    #[test]
    fn active_source_filter_fits_at_the_wrap_threshold() {
        use crate::state::filters::Filters;
        use crate::state::view_model::AppListModel;
        use crate::test_support::{clipped_text, paint, text_past, texts, THEMES};
        use rbu_core::{AppEntry, AppSource};

        let width = super::SINGLE_ROW_WIDTH;
        for theme_setting in THEMES {
            let mut model = AppListModel::default();
            model.filters = Filters {
                sources: vec![AppSource::Registry],
                ..Filters::default()
            };
            model.set_apps(vec![
                AppEntry::new("reg", "Registry app", AppSource::Registry),
                AppEntry::new("msi", "MSI app", AppSource::Msi),
            ]);
            let mut focus_search = false;
            let shapes = paint(width, 300.0, theme_setting, |ui| {
                super::show(
                    ui,
                    &mut model,
                    egui::Id::new("source-threshold-test-search"),
                    &mut focus_search,
                    super::CommandBar {
                        scanning: false,
                        selected: 0,
                        actions: true,
                    },
                );
            });
            let painted = texts(&shapes);
            assert!(
                painted.iter().any(|(text, _)| text == "Source (1)"),
                "{theme_setting:?}: active Source label missing"
            );
            assert!(
                painted.iter().any(|(text, _)| text == "Clear filters (1)"),
                "{theme_setting:?}: clear-filters label missing"
            );
            assert!(
                text_past(&shapes, width).is_empty(),
                "{theme_setting:?}: toolbar overflows: {:?}",
                text_past(&shapes, width)
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: toolbar clips: {:?}",
                clipped_text(&shapes)
            );
        }
    }

    #[test]
    fn filter_controls_keep_their_rects_while_sources_are_toggled() {
        use crate::state::filters::{Filters, SOURCE_FILTERS};
        use crate::state::view_model::AppListModel;
        use crate::test_support::{
            clipped_text, paint, rects_with_radius, text_past, texts, THEMES,
        };
        use rbu_core::{AppEntry, AppSource};

        let selected_states = [
            Vec::new(),
            vec![SOURCE_FILTERS[0].0],
            SOURCE_FILTERS.iter().map(|(source, _)| *source).collect(),
        ];
        let widths = [960.0, 1000.0, 1100.0, 1240.0, 1280.0, 1320.0, 1440.0];

        for theme_setting in THEMES {
            for width in widths {
                let mut expected_buttons = None;
                for selected in &selected_states {
                    let count = selected.len();
                    let mut model = AppListModel::default();
                    model.filters = Filters {
                        sources: selected.clone(),
                        ..Filters::default()
                    };
                    model.set_apps(vec![AppEntry::new(
                        "reg",
                        "Registry app",
                        AppSource::Registry,
                    )]);
                    let mut focus_search = false;
                    let shapes = paint(width, 420.0, theme_setting, |ui| {
                        super::show(
                            ui,
                            &mut model,
                            egui::Id::new("source-layout-test-search"),
                            &mut focus_search,
                            super::CommandBar {
                                scanning: false,
                                selected: 0,
                                actions: true,
                            },
                        );
                    });
                    assert!(
                        text_past(&shapes, width).is_empty(),
                        "{theme_setting:?}@{width} with {count} sources: toolbar overflows: {:?}",
                        text_past(&shapes, width)
                    );
                    assert!(
                        clipped_text(&shapes).is_empty(),
                        "{theme_setting:?}@{width} with {count} sources: toolbar clips: {:?}",
                        clipped_text(&shapes)
                    );
                    let painted = texts(&shapes);
                    let expected_source = if count == 0 {
                        "Source".to_owned()
                    } else {
                        format!("Source ({count})")
                    };
                    for label in [
                        "Hide system",
                        "Store apps",
                        "Orphaned",
                        &expected_source,
                        "Invalid uninstallers",
                        "Unsigned",
                        "Protected",
                    ] {
                        assert!(
                            painted.iter().any(|(text, _)| text == label),
                            "{theme_setting:?}@{width} with {count} sources: {label:?} is missing"
                        );
                    }
                    if count > 0 {
                        let clear = painted
                            .iter()
                            .find(|(text, _)| text.starts_with("Clear filters ("))
                            .expect("active source filter paints Clear filters");
                        let protected = painted
                            .iter()
                            .find(|(text, _)| text == "Protected")
                            .expect("Protected chip");
                        assert!(
                            clear.1.left() >= protected.1.right(),
                            "{theme_setting:?}@{width} with {count} sources: Clear filters must trail the chips"
                        );
                    }

                    // Each capsule paints a fill and a stroke at the same rect.
                    let mut buttons = rects_with_radius(&shapes, 13);
                    buttons.dedup();
                    assert_eq!(
                        buttons.len(),
                        7,
                        "{theme_setting:?}@{width} with {count} sources: expected seven filter chips"
                    );
                    if let Some(expected) = &expected_buttons {
                        assert_eq!(
                            &buttons, expected,
                            "{theme_setting:?}@{width}: filter button rects moved after selecting {count} sources"
                        );
                    } else {
                        expected_buttons = Some(buttons);
                    }
                }
            }
        }
    }

    #[test]
    fn worst_case_source_and_reset_labels_fit_at_the_single_row_threshold() {
        use crate::state::filters::{Filters, SOURCE_FILTERS};
        use crate::state::view_model::AppListModel;
        use crate::test_support::{clipped_text, paint, text_past, texts, THEMES};
        use rbu_core::{AppEntry, AppSource};

        let width = super::SINGLE_ROW_WIDTH;
        for theme_setting in THEMES {
            let mut model = AppListModel::default();
            model.filters = Filters {
                invalid_only: true,
                unsigned_only: true,
                protected_only: true,
                sources: SOURCE_FILTERS.iter().map(|(source, _)| *source).collect(),
                ..Filters::default()
            };
            model.search = "Registry".to_owned();
            model.set_apps(vec![
                AppEntry::new("reg", "Registry app", AppSource::Registry),
                AppEntry::new("msi", "MSI app", AppSource::Msi),
            ]);
            let mut focus_search = false;
            let shapes = paint(width, 300.0, theme_setting, |ui| {
                super::show(
                    ui,
                    &mut model,
                    egui::Id::new("worst-case-threshold-test-search"),
                    &mut focus_search,
                    super::CommandBar {
                        scanning: false,
                        selected: 12,
                        actions: true,
                    },
                );
            });
            let painted = texts(&shapes);
            let rect = |label: &str| {
                painted
                    .iter()
                    .find(|(text, _)| text == label)
                    .map(|(_, rect)| *rect)
                    .unwrap_or_else(|| panic!("{theme_setting:?}: {label:?} is missing"))
            };
            for label in [
                "Source (12)",
                "Clear filters (4)",
                "Clear",
                "Export selected (12)",
                "Uninstall selected (12)",
            ] {
                assert!(
                    painted.iter().any(|(text, _)| text == label),
                    "{theme_setting:?}: worst-case toolbar is missing {label:?}"
                );
            }
            let clear = rect("Clear filters (4)");
            let export = rect("Export selected (12)");
            // With the three wider checked neutral chips active, the source
            // group plus three diagnostic filters reaches count 4. The absolute
            // maximum is 7 with narrower unchecked neutral chips. Measure the
            // extra width of a hypothetical `(12)` via the real button helper to
            // prove the gap also covers any one-digit-wider count.
            let button_width = |label: &str| {
                let mut measured = None;
                let _ = paint(400.0, 50.0, theme_setting, |ui| {
                    measured = Some(crate::ui::ghost_button(ui, label).rect.width());
                });
                measured.unwrap_or_else(|| panic!("{theme_setting:?}: {label:?} was not painted"))
            };
            let worst_clear_extra =
                button_width("Clear filters (12)") - button_width("Clear filters (4)");
            assert!(
                clear.right() + worst_clear_extra + super::CLUSTER_GAP <= export.left(),
                "{theme_setting:?}: worst-case Clear filters (12) overlaps the action cluster: {clear:?} vs {export:?}, extra {worst_clear_extra:.1}px"
            );
            assert!(
                text_past(&shapes, width).is_empty(),
                "{theme_setting:?}: worst-case toolbar overflows: {:?}",
                text_past(&shapes, width)
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: worst-case toolbar clips: {:?}",
                clipped_text(&shapes)
            );
        }
    }

    /// One production-ordered frame: an optional bottom footprint panel first,
    /// then the 12x10 CentralPanel margin that wraps the real toolbar.
    fn app_order_frame(
        ctx: &egui::Context,
        model: &mut AppListModel,
        focus_search: &mut bool,
        footprint_visible: bool,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            if footprint_visible {
                egui::Panel::bottom("disk-footprint")
                    .show_separator_line(false)
                    .resizable(false)
                    .show(ui, |ui| {
                        ui.label("Filtered Footprint");
                        ui.allocate_space(egui::vec2(ui.available_width(), 140.0));
                    });
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 10)))
                .show(ui, |ui| {
                    super::show(
                        ui,
                        model,
                        egui::Id::new("source-popup-flip-search"),
                        focus_search,
                        super::CommandBar {
                            scanning: false,
                            selected: 0,
                            actions: true,
                        },
                    );
                });
        })
    }

    /// Multi-frame: the Source menu must survive the footprint disappearing
    /// (its only sized app is filtered out) and reappearing when unchecked.
    #[test]
    fn source_popup_survives_footprint_visibility_flips() {
        use crate::state::settings::ThemeSetting;
        use crate::test_support::texts;
        use rbu_core::{AppEntry, AppSource};

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );

        let mut sized = AppEntry::new("msi", "MSI app", AppSource::Msi);
        sized.estimated_size_bytes = Some(1 << 30);
        let unsized_reg = AppEntry::new("reg", "Registry app", AppSource::Registry);
        let mut model = AppListModel::default();
        model.set_apps(vec![sized, unsized_reg]);
        let mut focus_search = false;

        // Footprint visible: the sized MSI app is listed.
        let _ = app_order_frame(&ctx, &mut model, &mut focus_search, true, vec![]);
        let output = app_order_frame(&ctx, &mut model, &mut focus_search, true, vec![]);
        assert!(model.has_sized(), "fixture must start with a sized app");
        let source = source_button_rect(&output);
        let frame = |ctx: &egui::Context,
                     model: &mut AppListModel,
                     focus_search: &mut bool,
                     footprint: bool,
                     events: Vec<egui::Event>| {
            app_order_frame(ctx, model, focus_search, footprint, events)
        };
        // Open the Source menu.
        let _ = frame(
            &ctx,
            &mut model,
            &mut focus_search,
            true,
            vec![egui::Event::PointerMoved(source.center())],
        );
        let _ = frame(
            &ctx,
            &mut model,
            &mut focus_search,
            true,
            vec![egui::Event::PointerButton {
                pos: source.center(),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = frame(
            &ctx,
            &mut model,
            &mut focus_search,
            true,
            vec![egui::Event::PointerButton {
                pos: source.center(),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let output = frame(&ctx, &mut model, &mut focus_search, true, vec![]);
        assert!(egui::Popup::is_any_open(&ctx), "Source menu did not open");

        // Check Registry: the only sized app disappears, footprint hides.
        let reg = {
            let row = texts(&output.shapes)
                .into_iter()
                .find(|(text, _)| text == "Registry")
                .map(|(_, rect)| rect)
                .expect("Registry checkbox label");
            egui::pos2(row.left() - 16.0, row.center().y)
        };
        for pressed in [true, false] {
            let _ = frame(
                &ctx,
                &mut model,
                &mut focus_search,
                true,
                vec![egui::Event::PointerMoved(reg)],
            );
            let _ = frame(
                &ctx,
                &mut model,
                &mut focus_search,
                true,
                vec![egui::Event::PointerButton {
                    pos: reg,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        let _ = frame(&ctx, &mut model, &mut focus_search, true, vec![]);
        assert!(
            !model.has_sized(),
            "checking Registry must remove every sized app"
        );
        assert!(!model.filters.sources.is_empty());
        // The footprint is hidden on the next frames.
        let output = frame(&ctx, &mut model, &mut focus_search, false, vec![]);
        let _ = frame(&ctx, &mut model, &mut focus_search, false, vec![]);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "Source menu closed when the footprint disappeared"
        );
        assert!(
            texts(&output.shapes)
                .iter()
                .any(|(text, _)| text == "Registry"),
            "Source menu not painted after the footprint disappeared"
        );

        // Uncheck Registry: footprint returns and the menu stays open.
        let reg = {
            let row = texts(&output.shapes)
                .into_iter()
                .find(|(text, _)| text == "Registry")
                .map(|(_, rect)| rect)
                .expect("Registry checkbox label");
            egui::pos2(row.left() - 16.0, row.center().y)
        };
        for pressed in [true, false] {
            let _ = frame(
                &ctx,
                &mut model,
                &mut focus_search,
                false,
                vec![egui::Event::PointerMoved(reg)],
            );
            let _ = frame(
                &ctx,
                &mut model,
                &mut focus_search,
                false,
                vec![egui::Event::PointerButton {
                    pos: reg,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        let _ = frame(&ctx, &mut model, &mut focus_search, false, vec![]);
        assert!(model.filters.sources.is_empty());
        let output = frame(&ctx, &mut model, &mut focus_search, true, vec![]);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "Source menu closed when the footprint reappeared"
        );
        assert!(texts(&output.shapes)
            .iter()
            .any(|(text, _)| text == "Registry"));
    }

    /// At the real 1440px and 1536px viewports the command bar stays one row:
    /// the seven filter chips, the search field, and the action cluster share a
    /// row, and no source state moves a chip or resizes the search field.
    #[test]
    fn single_row_fits_real_viewports_for_every_source_state() {
        use crate::state::filters::{Filters, SOURCE_FILTERS};
        use crate::state::view_model::AppListModel;
        use crate::test_support::{
            clipped_text, paint, rects_with_radius, text_past, texts, THEMES,
        };
        use rbu_core::{AppEntry, AppSource};

        let chip_labels = [
            "Hide system",
            "Store apps",
            "Orphaned",
            "Source",
            "Invalid uninstallers",
            "Unsigned",
            "Protected",
        ];
        let selected_states = [
            Vec::new(),
            vec![SOURCE_FILTERS[0].0],
            SOURCE_FILTERS
                .iter()
                .map(|(source, _)| *source)
                .collect::<Vec<_>>(),
        ];

        for theme_setting in THEMES {
            for width in [1440.0_f32, 1536.0] {
                // CentralPanel: viewport minus 12px inner margin on each side.
                let available = width - 24.0;
                let mut baseline: Option<Vec<(String, egui::Rect)>> = None;
                let mut baseline_search: Option<egui::Rect> = None;
                for sources in &selected_states {
                    let count = sources.len();
                    let mut model = AppListModel::default();
                    // Only the Source selection varies; diagnostic toggles stay at
                    // their defaults so their toned chip widths cannot move.
                    model.filters = Filters {
                        sources: sources.clone(),
                        ..Filters::default()
                    };
                    model.set_apps(vec![
                        AppEntry::new("reg", "Registry app", AppSource::Registry),
                        AppEntry::new("msi", "MSI app", AppSource::Msi),
                    ]);
                    let mut focus_search = false;
                    let selected = if count > 0 { 12 } else { 0 };
                    let shapes = paint(width, 420.0, theme_setting, |ui| {
                        // Mirror CentralPanel's 12px horizontal margin.
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                super::show(
                                    ui,
                                    &mut model,
                                    egui::Id::new("single-row-search"),
                                    &mut focus_search,
                                    super::CommandBar {
                                        scanning: false,
                                        selected,
                                        actions: true,
                                    },
                                );
                            });
                    });
                    assert!(
                        !super::stacks(available),
                        "{theme_setting:?}@{width}: {available}px available must be one row"
                    );
                    let painted = texts(&shapes);
                    let rect = |label: &str| {
                        painted
                            .iter()
                            .find(|(text, _)| text == label)
                            .map(|(_, rect)| *rect)
                            .unwrap_or_else(|| {
                                panic!("{theme_setting:?}@{width} {count}: {label:?} missing")
                            })
                    };
                    let export = rect(if count > 0 {
                        "Export selected (12)"
                    } else {
                        "Rescan"
                    });
                    let rescan = rect("Rescan");
                    let search_row_y = rescan.center().y;
                    for label in chip_labels {
                        let r = painted
                            .iter()
                            .find(|(text, _)| {
                                text == label || (label == "Source" && text.starts_with("Source ("))
                            })
                            .map(|(_, rect)| *rect)
                            .unwrap_or_else(|| {
                                panic!("{theme_setting:?}@{width} {count}: {label:?} missing")
                            });
                        assert!(
                            (r.center().y - search_row_y).abs() < 2.0,
                            "{theme_setting:?}@{width} {count}: {label:?} left the single row"
                        );
                    }
                    let chips: Vec<(String, egui::Rect)> = chip_labels
                        .iter()
                        .map(|label| {
                            let r = painted
                                .iter()
                                .find(|(text, _)| {
                                    text == label
                                        || (*label == "Source" && text.starts_with("Source ("))
                                })
                                .map(|(_, rect)| *rect)
                                .expect("chip label");
                            (label.to_string(), r)
                        })
                        .collect();
                    let capsules = rects_with_radius(&shapes, 13);
                    let search = painted
                        .iter()
                        .find(|(text, _)| text.starts_with("Search apps"))
                        .map(|(_, r)| *r);
                    // No overlap with Export/Rescan and no overflow.
                    let chip_right = chips
                        .iter()
                        .map(|(_, r)| r.right())
                        .fold(f32::MIN, f32::max);
                    assert!(
                        chip_right + 8.0 <= export.left().min(rescan.left()),
                        "{theme_setting:?}@{width} {count}: chips overlap the action cluster"
                    );
                    assert!(
                        text_past(&shapes, width).is_empty(),
                        "{theme_setting:?}@{width} {count}: overflows: {:?}",
                        text_past(&shapes, width)
                    );
                    assert!(
                        clipped_text(&shapes).is_empty(),
                        "{theme_setting:?}@{width} {count}: clips: {:?}",
                        clipped_text(&shapes)
                    );
                    let _ = capsules;

                    // Chip label positions must not move across source states.
                    match &baseline {
                        None => baseline = Some(chips.clone()),
                        Some(base) => {
                            for ((label, a), (_, b)) in base.iter().zip(&chips) {
                                assert_eq!(
                                    (a.left(), a.top()),
                                    (b.left(), b.top()),
                                    "{theme_setting:?}@{width}: {label:?} moved with {count} sources selected"
                                );
                            }
                        }
                    }
                    // Search width must stay identical across source states.
                    if let Some(search) = search {
                        match baseline_search {
                            None => baseline_search = Some(search),
                            Some(base) => assert!(
                                (base.width() - search.width()).abs() < 0.5,
                                "{theme_setting:?}@{width}: search width changed with {count} sources"
                            ),
                        }
                    }
                }
            }
        }
    }
}
