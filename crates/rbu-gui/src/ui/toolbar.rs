use egui::{TextEdit, Ui};

use crate::state::filters::Filters;
use crate::state::view_model::AppListModel;
use crate::theme;
use crate::ui::{chip, ghost_button};

/// Returns true when a persisted filter changed.
pub fn show(
    ui: &mut Ui,
    model: &mut AppListModel,
    search_id: egui::Id,
    focus_search: &mut bool,
) -> bool {
    let mut filters_changed = false;
    let search_width = (ui.available_width() - 120.0).clamp(240.0, 420.0);
    ui.horizontal(|ui| {
        let response = ui.add(
            TextEdit::singleline(&mut model.search)
                .id(search_id)
                .hint_text("Search apps, publishers, paths…")
                .margin(egui::Margin::symmetric(8, 3))
                .desired_width(search_width),
        );
        if *focus_search {
            response.request_focus();
            *focus_search = false;
        }
        if response.changed() {
            model.recompute();
        }
        if !model.search.is_empty() && ui.add(ghost_button(ui, "Clear search")).clicked() {
            model.search.clear();
            model.recompute();
        }
    });

    ui.add_space(6.0);
    let before = model.filters.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("Filters")
                .size(11.0)
                .color(theme::faint(ui)),
        );
        ui.add_space(2.0);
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
            && ui
                .add(ghost_button(ui, format!("Clear filters ({active})")))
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
