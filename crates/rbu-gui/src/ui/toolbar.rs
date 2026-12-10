use egui::{pos2, CornerRadius, FontId, Margin, Response, Stroke, StrokeKind, TextEdit, Ui, Vec2};

use crate::state::filters::Filters;
use crate::state::view_model::AppListModel;
use crate::theme;
use crate::ui::{chip, ghost_button};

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
                    .background_color(tokens.sunken)
                    .margin(Margin {
                        left: 26,
                        right: 10,
                        top: 4,
                        bottom: 4,
                    })
                    .desired_width(width),
            )
        })
        .inner;

    if *focus {
        response.request_focus();
        *focus = false;
    }

    let rect = response.rect;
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

    if text.is_empty() && !response.has_focus() {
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
            tokens.surface,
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

/// Returns true when a persisted filter changed.
pub fn show(
    ui: &mut Ui,
    model: &mut AppListModel,
    search_id: egui::Id,
    focus_search: &mut bool,
) -> bool {
    let mut filters_changed = false;
    let before = model.filters.clone();

    ui.horizontal_wrapped(|ui| {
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

        if chip(
            ui,
            model.filters.hide_system,
            "Hide system",
            "Exclude entries flagged as system components",
        )
        .clicked()
        {
            model.filters.hide_system = !model.filters.hide_system;
        }
        if chip(
            ui,
            model.filters.show_store,
            "Store apps",
            "Include Microsoft Store / AppX packages",
        )
        .clicked()
        {
            model.filters.show_store = !model.filters.show_store;
        }
        if chip(
            ui,
            model.filters.show_orphaned,
            "Orphaned",
            "Include apps that no longer have a registered install location",
        )
        .clicked()
        {
            model.filters.show_orphaned = !model.filters.show_orphaned;
        }
        if chip(
            ui,
            model.filters.invalid_only,
            "Invalid uninstallers",
            "Show only apps with no usable uninstall command (AppX and Steam excluded)",
        )
        .clicked()
        {
            model.filters.invalid_only = !model.filters.invalid_only;
        }
        if chip(
            ui,
            model.filters.unsigned_only,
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
    });

    if model.filters != before {
        model.recompute();
        filters_changed = true;
    }
    filters_changed
}
