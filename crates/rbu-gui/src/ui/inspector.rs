use std::ops::RangeInclusive;
use std::sync::mpsc::Sender;

use egui::{FontId, Layout, RichText, Ui};
use rbu_core::AppEntry;

use crate::state::sort::source_label;
use crate::state::view_model::{
    architecture_label, certificate_label, format_date, format_size, installer_label, quiet_label,
    registry_path, AppListModel,
};
use crate::theme;
use crate::ui::table::RowAction;
use crate::ui::{
    app_icon, badge, certificate_tone, danger_ghost_button, ghost_button, primary_button,
    quiet_tone, secondary_button, section_title, Tone,
};
use crate::worker::icons::{IconCache, IconRequest};

pub const MIN_WIDTH: f32 = 300.0;
pub const DEFAULT_WIDTH: f32 = 320.0;
pub const MAX_WIDTH: f32 = 420.0;
const TABLE_FLOOR: f32 = 480.0;
const PAGE_GUTTER: f32 = 24.0;

/// Panel range for the current viewport; clamps the cap so the table keeps a
/// usable width on a 960px window.
pub fn width_range(viewport_width: f32) -> RangeInclusive<f32> {
    let max = (viewport_width - TABLE_FLOOR - PAGE_GUTTER).clamp(MIN_WIDTH, MAX_WIDTH);
    MIN_WIDTH..=max
}

pub fn show(
    ui: &mut Ui,
    app: &AppEntry,
    model: &AppListModel,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
    can_remove: bool,
    actions: &mut Vec<RowAction>,
) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui, app, model, icons, requests, can_remove, actions);
        });
}

fn body(
    ui: &mut Ui,
    app: &AppEntry,
    model: &AppListModel,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
    can_remove: bool,
    actions: &mut Vec<RowAction>,
) {
    let tokens = *theme::tokens(ui);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if ghost_button(ui, "Close")
                .on_hover_text("Close details")
                .clicked()
            {
                actions.push(RowAction::ClearFocus);
            }
            ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                app_icon(ui, app, 32.0, icons, requests);
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width());
                    ui.add(egui::Label::new(theme::semibold(&app.display_name, 14.0)).truncate())
                        .on_hover_text(&app.display_name);
                    ui.add(
                        egui::Label::new(
                            RichText::new(app.publisher.as_deref().unwrap_or("Unknown publisher"))
                                .size(11.5)
                                .color(tokens.text_muted),
                        )
                        .truncate(),
                    );
                });
            });
        });
    });
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        badge(
            ui,
            certificate_label(app.certificate_status),
            certificate_tone(app.certificate_status),
            "Authenticode status of the uninstaller",
        );
        badge(
            ui,
            quiet_label(app.quiet_support),
            quiet_tone(app.quiet_support),
            "Whether a silent uninstall command is known",
        );
        if app.is_orphaned {
            badge(
                ui,
                "Orphaned",
                Tone::Warning,
                "No registered install location",
            );
        }
        if app.is_system_component {
            badge(ui, "System", Tone::Neutral, "Flagged as a system component");
        }
    });

    section(ui, "Package");
    field(ui, "Version", app.version.as_deref().unwrap_or("—"), true);
    field(ui, "Size", &format_size(app.estimated_size_bytes), true);
    field(ui, "Installed", &format_date(app.install_date), true);
    field(ui, "Source", source_label(app.source), false);
    field(ui, "Installer", installer_label(app.installer_type), false);
    field(
        ui,
        "Architecture",
        architecture_label(app.architecture),
        false,
    );

    section(ui, "Location");
    let location = app
        .install_location
        .as_ref()
        .map(|path| path.display().to_string());
    mono_block(ui, location.as_deref().unwrap_or("Not recorded"));

    section(ui, "Uninstall");
    let command = app
        .quiet_uninstall_string
        .as_deref()
        .or(app.uninstall_string.as_deref());
    ui.label(
        RichText::new(if app.quiet_uninstall_string.is_some() {
            "Silent command"
        } else {
            "Command"
        })
        .size(11.0)
        .color(tokens.text_faint),
    );
    mono_block(ui, command.unwrap_or("No uninstall command recorded"));
    let registry = registry_path(app);
    ui.add_space(6.0);
    ui.label(
        RichText::new("Registry key")
            .size(11.0)
            .color(tokens.text_faint),
    );
    mono_block(ui, registry.as_deref().unwrap_or("Not recorded"));

    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled_ui(app.install_location.is_some(), |ui| {
                secondary_button(ui, "Open folder")
            })
            .inner
            .clicked()
        {
            actions.push(RowAction::OpenInstallDir(app.id.clone()));
        }
        if ui
            .add_enabled_ui(app.registry_key.is_some(), |ui| {
                secondary_button(ui, "Regedit")
            })
            .inner
            .clicked()
        {
            actions.push(RowAction::OpenRegedit(app.id.clone()));
        }
        let copy = ui
            .add_enabled_ui(command.is_some(), |ui| secondary_button(ui, "Copy cmd"))
            .inner;
        if copy.on_hover_text("Copy uninstall command").clicked() {
            if let Some(command) = command {
                actions.push(RowAction::Copy {
                    label: "uninstall command".to_owned(),
                    text: command.to_owned(),
                });
            }
        }
        // `ghost_button` pins TextWrapMode::Extend, so the label never wraps mid-word
        // at MIN_WIDTH; it wraps to the next line instead.
        let hide_label = if model.show_hidden {
            "Unhide app"
        } else {
            "Hide app"
        };
        let hide_tip = if model.show_hidden {
            "Return this app to the Applications list"
        } else {
            "Keep this app out of the Applications list"
        };
        if ghost_button(ui, hide_label)
            .on_hover_text(hide_tip)
            .clicked()
        {
            actions.push(if model.show_hidden {
                RowAction::UnhideApps(vec![app.id.clone()])
            } else {
                RowAction::HideApps(vec![app.id.clone()])
            });
        }
    });

    if model.is_dead_registry(&app.id) {
        ui.add_space(6.0);
        let remove = ui
            .add_enabled_ui(can_remove, |ui| {
                danger_ghost_button(ui, "Remove dead entry…")
            })
            .inner;
        if remove
            .on_hover_text("Delete the orphaned uninstall registry key")
            .clicked()
        {
            actions.push(RowAction::RemoveDeadRegistry(app.id.clone()));
        }
    }

    section(ui, "Note");
    match model.note_for(app) {
        Some(note) => {
            ui.label(RichText::new(note).size(12.0));
        }
        None => {
            ui.label(RichText::new("No note").size(12.0).color(tokens.text_faint));
        }
    }
    if ghost_button(
        ui,
        if model.note_for(app).is_some() {
            "Edit note"
        } else {
            "Add note"
        },
    )
    .clicked()
    {
        actions.push(RowAction::EditNote(app.id.clone()));
    }

    ui.add_space(12.0);
    // The Hidden tab is a management view: unhide before uninstalling.
    let uninstall = ui
        .add_enabled_ui(!model.show_hidden, |ui| {
            ui.with_layout(
                egui::Layout::top_down_justified(egui::Align::Center),
                |ui| primary_button(ui, "Uninstall"),
            )
            .inner
        })
        .inner;
    if uninstall
        .on_hover_text("Unhide the app to uninstall it")
        .clicked()
    {
        actions.push(RowAction::Uninstall(app.id.clone()));
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    section_title(ui, title);
    ui.add_space(6.0);
}

fn field(ui: &mut Ui, label: &str, value: &str, mono: bool) {
    let tokens = *theme::tokens(ui);
    ui.horizontal(|ui| {
        ui.add_sized(
            [92.0, 18.0],
            egui::Label::new(RichText::new(label).size(11.0).color(tokens.text_faint)),
        );
        let text = if mono {
            RichText::new(value)
                .font(FontId::monospace(11.0))
                .color(tokens.text)
        } else {
            RichText::new(value).size(12.0).color(tokens.text)
        };
        let width = ui.available_width();
        ui.add_sized([width, 18.0], egui::Label::new(text).truncate())
            .on_hover_text(value);
    });
}

fn mono_block(ui: &mut Ui, text: &str) {
    let tokens = *theme::tokens(ui);
    egui::Frame::new()
        .fill(tokens.sunken)
        .stroke(egui::Stroke::new(1.0, tokens.border.gamma_multiply(0.6)))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(7, 5))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_min_width(width);
            ui.set_max_width(width);
            ui.add_sized(
                [width, 18.0],
                egui::Label::new(
                    RichText::new(text)
                        .font(FontId::monospace(10.5))
                        .color(tokens.text_muted),
                )
                .truncate(),
            )
            .on_hover_text(text);
        });
}

#[cfg(test)]
mod tests {
    use super::{width_range, DEFAULT_WIDTH, MAX_WIDTH, MIN_WIDTH};

    #[test]
    fn width_range_keeps_panel_and_table_usable() {
        for viewport in [720.0, 800.0, 960.0, 1200.0, 1920.0] {
            let range = width_range(viewport);
            assert_eq!(*range.start(), MIN_WIDTH);
            assert!(range.start() <= range.end(), "inverted range at {viewport}");
            assert!(*range.end() <= MAX_WIDTH);
            let default = DEFAULT_WIDTH.clamp(*range.start(), *range.end());
            assert!(
                range.contains(&default),
                "default {default} outside range at {viewport}"
            );
        }
        assert_eq!(*width_range(960.0).end(), MAX_WIDTH);
        assert_eq!(*width_range(800.0).end(), MIN_WIDTH);
        assert_eq!(*width_range(720.0).end(), MIN_WIDTH);
        assert_eq!(*width_range(1920.0).end(), MAX_WIDTH);
    }
}
