use egui::{TextEdit, Ui};

use crate::state::filters::Filters;
use crate::state::view_model::AppListModel;
use crate::ui::{chip, ghost_button};

/// Returns true when a persisted filter changed.
pub fn show(
    ui: &mut Ui,
    model: &mut AppListModel,
    search_id: egui::Id,
    focus_search: &mut bool,
) -> bool {
    let mut filters_changed = false;
    ui.horizontal(|ui| {
        let response = ui.add(
            TextEdit::singleline(&mut model.search)
                .id(search_id)
                .hint_text("Search apps (Ctrl+F)")
                .desired_width(340.0),
        );
        if *focus_search {
            response.request_focus();
            *focus_search = false;
        }
        if response.changed() {
            model.recompute();
        }
        if !model.search.is_empty() && ui.add(ghost_button(ui, "Clear")).clicked() {
            model.search.clear();
            model.recompute();
        }
    });

    ui.add_space(6.0);
    let before = model.filters.clone();
    ui.horizontal_wrapped(|ui| {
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
        if model.filters != Filters::default()
            && ui.add(ghost_button(ui, "Reset filters")).clicked()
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
