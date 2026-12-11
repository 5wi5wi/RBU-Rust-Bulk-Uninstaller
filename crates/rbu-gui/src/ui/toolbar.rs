use egui::{
    pos2, vec2, Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Response, Sense, Shape,
    Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::state::filters::Filters;
use crate::state::view_model::AppListModel;
use crate::theme;
use crate::ui::{chip_toned, ghost_button, neutral_toggle_chip, primary_button, Tone};

/// Width at which the command bar keeps one row even with no reset actions.
pub const SINGLE_ROW_WIDTH: f32 = 1240.0;
/// Width below which a visible `Clear` / `Clear filters (N)` forces a second row.
pub const RESET_ACTIONS_WIDTH: f32 = 1320.0;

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
    field(ui, id, text, hint, Some(focus), true)
}

/// The same field inside a modal, where no global shortcut focuses it.
pub fn filter_field(ui: &mut Ui, id: egui::Id, text: &mut String, hint: &str) -> Response {
    field(ui, id, text, hint, None, false)
}

fn field(
    ui: &mut Ui,
    id: egui::Id,
    text: &mut String,
    hint: &str,
    focus: Option<&mut bool>,
    keycap: bool,
) -> Response {
    let tokens = *theme::tokens(ui);
    let width = if ui.available_width() >= 760.0 {
        300.0
    } else {
        240.0
    };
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
                        left: 26,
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
    let center = pos2(rect.left() + 13.0, rect.center().y);
    let glyph = Stroke::new(1.4, glyph_color);
    ui.painter().circle_stroke(center, 3.4, glyph);
    ui.painter().line_segment(
        [
            pos2(center.x + 2.6, center.y + 2.6),
            pos2(center.x + 5.6, center.y + 5.6),
        ],
        glyph,
    );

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
/// The single row is kept only at 1240+, or 1320+ when a reset action is
/// visible: below that, `Clear` / `Clear filters (N)` would collide with the
/// right-hand commands.
pub fn stacks(available: f32, has_clear: bool, active_filters: usize) -> bool {
    available < SINGLE_ROW_WIDTH
        || ((has_clear || active_filters > 0) && available < RESET_ACTIONS_WIDTH)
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
    let has_clear = !model.search.is_empty();
    // Reset actions appearing near the wrap threshold would otherwise collide
    // with the right-hand commands, so those widths get the two-row layout.
    let stacked = stacks(width, has_clear, model.filters.active_count());

    if stacked {
        ui.horizontal(|ui| {
            search_cluster(ui, model, search_id, focus_search);
            if bar.actions {
                action_cluster(ui, bar, &mut output);
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            filter_cluster(ui, model);
        });
    } else {
        ui.horizontal(|ui| {
            search_cluster(ui, model, search_id, focus_search);
            filter_cluster(ui, model);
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
    let response = search_field(
        ui,
        search_id,
        &mut model.search,
        "Search apps, publishers, paths…",
        focus_search,
    );
    if response.changed() {
        model.recompute();
    }
    if !model.search.is_empty() && ghost_button(ui, "Clear").clicked() {
        model.search.clear();
        model.recompute();
    }
}

fn filter_cluster(ui: &mut Ui, model: &mut AppListModel) {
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

    let active = model.filters.active_count();
    if active > 0
        && ghost_button(ui, format!("Clear filters ({active})"))
            .on_hover_text("Restore the default filter set")
            .clicked()
    {
        model.filters = Filters::default();
    }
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
    });
}

/// Secondary button with a painted circular refresh glyph.
fn rescan_button(ui: &mut Ui, scanning: bool) -> Response {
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

    #[test]
    fn wraps_only_when_reset_actions_could_collide() {
        // No reset actions: the documented 1240 boundary.
        assert!(!stacks(1240.0, false, 0));
        assert!(stacks(1239.0, false, 0));
        // A visible Clear / Clear filters widens the single-row requirement.
        assert!(stacks(1300.0, true, 0));
        assert!(stacks(1300.0, false, 1));
        assert!(!stacks(1320.0, true, 1));
        // Wide enough for everything regardless of reset actions.
        assert!(!stacks(1440.0, true, 1));
    }
}
