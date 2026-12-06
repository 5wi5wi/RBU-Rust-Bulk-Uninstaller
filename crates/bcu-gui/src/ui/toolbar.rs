use egui::{TextEdit, Ui};

use crate::state::filters::Filters;
use crate::state::view_model::AppListModel;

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
                .hint_text("Search name, publisher, path, note…")
                .desired_width(360.0),
        );
        if *focus_search {
            response.request_focus();
            *focus_search = false;
        }
        if response.changed() {
            model.recompute();
        }
        if !model.search.is_empty() && ui.button("Clear").clicked() {
            model.search.clear();
            model.recompute();
        }
    });

    ui.add_space(4.0);
    let before = model.filters.clone();
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut model.filters.hide_system, "Hide System Components")
            .on_hover_text("Exclude entries flagged as system components");
        ui.toggle_value(&mut model.filters.show_store, "Show Store Apps")
            .on_hover_text("Include Microsoft Store / AppX packages");
        ui.toggle_value(&mut model.filters.show_orphaned, "Show Orphaned")
            .on_hover_text("Include apps that no longer have a registered install location");
        ui.toggle_value(&mut model.filters.invalid_only, "Invalid Uninstallers")
            .on_hover_text(
                "Show only apps with no usable uninstall command (AppX and Steam excluded)",
            );
        ui.toggle_value(&mut model.filters.unsigned_only, "Unsigned Apps")
            .on_hover_text("Show only apps whose uninstaller is unsigned");
        if ui.button("Reset filters").clicked() {
            model.filters = Filters::default();
        }
    });
    if model.filters != before {
        model.recompute();
        filters_changed = true;
    }
    filters_changed
}
