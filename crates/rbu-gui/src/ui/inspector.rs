use std::sync::mpsc::Sender;

use egui::{FontId, RichText, Ui};
use rbu_core::{AppEntry, RegistryHive, RegistryView};

use crate::state::sort::source_label;
use crate::state::view_model::{
    architecture_label, certificate_label, format_date, format_size, installer_label, quiet_label,
    AppListModel,
};
use crate::theme;
use crate::ui::table::RowAction;
use crate::ui::{
    app_icon, badge, certificate_tone, ghost_button, primary_button, quiet_tone, secondary_button,
    section_title, Tone,
};
use crate::worker::icons::{IconCache, IconRequest};

pub fn show(
    ui: &mut Ui,
    app: &AppEntry,
    model: &AppListModel,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
    actions: &mut Vec<RowAction>,
) {
    ui.vertical(|ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                body(ui, app, model, icons, requests, actions);
            });
    });
}

fn body(
    ui: &mut Ui,
    app: &AppEntry,
    model: &AppListModel,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
    actions: &mut Vec<RowAction>,
) {
    let tokens = *theme::tokens(ui);
    ui.horizontal(|ui| {
        app_icon(ui, app, 32.0, icons, requests);
        ui.vertical(|ui| {
            ui.set_max_width(156.0);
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
        if ghost_button(ui, "Close")
            .on_hover_text("Close details")
            .clicked()
        {
            actions.push(RowAction::ClearFocus);
        }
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
                actions.push(RowAction::CopyCommand(command.to_owned()));
            }
        }
    });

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
    if ui
        .with_layout(
            egui::Layout::top_down_justified(egui::Align::Center),
            |ui| primary_button(ui, "Uninstall"),
        )
        .inner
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
        ui.add(egui::Label::new(text).truncate())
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
            ui.set_min_width(ui.available_width());
            ui.add(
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

fn registry_path(app: &AppEntry) -> Option<String> {
    let key = app.registry_key.as_ref()?;
    let hive = match key.hive {
        RegistryHive::Hklm => "HKLM",
        RegistryHive::Hkcu => "HKCU",
    };
    let view = match key.view {
        RegistryView::Native64 => "",
        RegistryView::Native32 => " (32-bit)",
    };
    Some(format!("{hive}{view}\\{}", key.path))
}
