use std::ops::RangeInclusive;
use std::sync::mpsc::Sender;

use egui::{
    pos2, Align, Color32, CornerRadius, FontId, Layout, Margin, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use rbu_core::AppEntry;

use crate::state::sort::source_label;
use crate::state::view_model::{
    architecture_label, certificate_label, format_date, format_size, installer_label, quiet_label,
    registry_path, AppListModel,
};
use crate::theme;
use crate::ui::table::RowAction;
use crate::ui::{
    app_icon, badge, certificate_tone, danger_ghost_button, ghost_button, quiet_tone,
    secondary_button, section_title, Tone,
};
use crate::worker::icons::{IconCache, IconRequest};

pub const MIN_WIDTH: f32 = 300.0;
pub const DEFAULT_WIDTH: f32 = 340.0;
pub const MAX_WIDTH: f32 = 420.0;
const TABLE_FLOOR: f32 = 480.0;
const PAGE_GUTTER: f32 = 24.0;
const CTA_HEIGHT: f32 = 30.0;
const FOOTER_HEIGHT: f32 = CTA_HEIGHT + 25.0;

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
    let tokens = *theme::tokens(ui);
    let card = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14));
    card.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let scroll_height = (ui.available_height() - FOOTER_HEIGHT).max(120.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(scroll_height)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                body(ui, app, model, icons, requests, can_remove, actions);
            });

        // The primary CTA is pinned below the scroll region, not scrolled with it.
        ui.add_space(8.0);
        let width = ui.available_width();
        let (rule, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
        ui.painter().rect_filled(rule, 0.0, tokens.divider);
        ui.add_space(8.0);
        let uninstall = ui
            .add_enabled_ui(!model.show_hidden, |ui| primary_cta(ui, "Uninstall"))
            .inner;
        if uninstall
            .on_hover_text("Unhide the app to uninstall it")
            .clicked()
        {
            actions.push(RowAction::Uninstall(app.id.clone()));
        }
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
        app_icon(ui, app, 36.0, icons, requests);
        ui.add_space(2.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if close_button(ui) {
                actions.push(RowAction::ClearFocus);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            theme::semibold(&app.display_name, 14.0).color(tokens.text),
                        )
                        .truncate(),
                    )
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
            ui.label(RichText::new(note).size(12.0).color(tokens.text));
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
}

/// Compact 26x26 painted × ghost icon button for Close.
fn close_button(ui: &mut Ui) -> bool {
    let tokens = *theme::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let hovered = response.hovered();
    if hovered || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            if response.is_pointer_button_down_on() {
                tokens.overlay_pressed
            } else {
                tokens.overlay_hover
            },
        );
    }
    let color = if hovered {
        tokens.text
    } else {
        tokens.text_muted
    };
    let center = rect.center();
    let stroke = Stroke::new(1.4, color);
    ui.painter().line_segment(
        [
            pos2(center.x - 4.0, center.y - 4.0),
            pos2(center.x + 4.0, center.y + 4.0),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [
            pos2(center.x + 4.0, center.y - 4.0),
            pos2(center.x - 4.0, center.y + 4.0),
        ],
        stroke,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            CornerRadius::same(5),
            Stroke::new(1.5, tokens.focus),
            StrokeKind::Inside,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close details"));
    response.on_hover_text("Close details").clicked()
}

/// Full-width 30px primary CTA used for the inspector footer.
fn primary_cta(ui: &mut Ui, text: &str) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        Color32::WHITE
    } else {
        tokens.text_faint
    };
    let width = ui.available_width();
    ui.scope(|ui| {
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
        widgets.noninteractive.weak_bg_fill = tokens.sunken;
        widgets.inactive.weak_bg_fill = if enabled {
            tokens.accent
        } else {
            tokens.sunken
        };
        widgets.hovered.weak_bg_fill = if enabled {
            tokens.accent_hover
        } else {
            tokens.sunken
        };
        widgets.active.weak_bg_fill = if enabled {
            tokens.accent_pressed
        } else {
            tokens.sunken
        };
        ui.add_sized(
            [width, CTA_HEIGHT],
            egui::Button::new(RichText::new(text).size(13.0).color(color))
                .frame(true)
                .corner_radius(CornerRadius::same(6)),
        )
    })
    .inner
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
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let width = ui.available_width();
            let text = if mono {
                RichText::new(value)
                    .font(FontId::monospace(11.0))
                    .color(tokens.text)
            } else {
                RichText::new(value).size(12.0).color(tokens.text)
            };
            ui.add_sized(
                [width, 18.0],
                egui::Label::new(text).truncate().halign(Align::Max),
            )
            .on_hover_text(value);
        });
    });
    let (rule, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rule, 0.0, tokens.divider);
}

fn mono_block(ui: &mut Ui, text: &str) {
    let tokens = *theme::tokens(ui);
    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 6))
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
