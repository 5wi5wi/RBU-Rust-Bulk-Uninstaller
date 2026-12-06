use std::sync::mpsc::Sender;

use bcu_core::{AppEntry, AppSource};
use egui::{
    Align, Align2, Color32, FontId, Layout, RichText, Sense, Ui, Vec2, WidgetInfo, WidgetType,
};
use egui_extras::{Column, TableBuilder};

use crate::state::sort::{source_label, SortKey};
use crate::state::view_model::{
    architecture_label, certificate_label, format_date, format_size, installer_label, quiet_label,
    AppListModel,
};
use crate::theme;
use crate::ui::{badge, certificate_tone, quiet_tone};
use crate::worker::icons::{IconCache, IconRequest};

pub enum RowAction {
    ToggleSelection(String),
    SelectOnly(String),
    Sort(SortKey),
    EditNote(String),
    Uninstall(String),
    OpenInstallDir(String),
    OpenRegedit(String),
    CopyCommand(String),
}

pub fn show(
    ui: &mut Ui,
    model: &AppListModel,
    icons: &mut IconCache,
    icon_requests: &Sender<IconRequest>,
    actions: &mut Vec<RowAction>,
) {
    let table = TableBuilder::new(ui)
        .id_salt("apps-table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::exact(28.0))
        .column(Column::exact(28.0))
        .column(Column::initial(250.0).at_least(140.0).clip(true))
        .column(Column::initial(150.0).at_least(90.0).clip(true))
        .column(Column::initial(80.0).at_least(60.0).clip(true))
        .column(Column::initial(80.0).at_least(65.0).clip(true))
        .column(Column::initial(90.0).at_least(80.0).clip(true))
        .column(Column::initial(80.0).at_least(70.0).clip(true))
        .column(Column::initial(100.0).at_least(90.0).clip(true))
        .column(Column::initial(90.0).at_least(70.0).clip(true))
        .column(Column::remainder().at_least(120.0).clip(true));

    let sorted = model.sort.key;
    let ascending = model.sort.ascending;
    table
        .header(26.0, |mut header| {
            header.col(|_| {});
            header.col(|_| {});
            sortable_header(
                &mut header,
                "Name",
                SortKey::Name,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Publisher",
                SortKey::Publisher,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Version",
                SortKey::Version,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Size",
                SortKey::Size,
                sorted,
                ascending,
                true,
                actions,
            );
            sortable_header(
                &mut header,
                "Install date",
                SortKey::InstallDate,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Source",
                SortKey::Source,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Certificate",
                SortKey::Certificate,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Quiet",
                SortKey::Quiet,
                sorted,
                ascending,
                false,
                actions,
            );
            sortable_header(
                &mut header,
                "Custom note",
                SortKey::Note,
                sorted,
                ascending,
                false,
                actions,
            );
        })
        .body(|body| {
            body.rows(26.0, model.filtered_indices.len(), |mut row| {
                let index = model.filtered_indices[row.index()];
                let app = &model.apps[index];
                let app_id = app.id.clone();

                row.col(|ui| {
                    let mut selected = model.selected.contains(&app_id);
                    let response = ui.checkbox(&mut selected, "");
                    response.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            selected,
                            "Select application",
                        )
                    });
                    if response.changed() {
                        actions.push(RowAction::ToggleSelection(app_id.clone()));
                    }
                });
                row.col(|ui| {
                    icon_cell(ui, app, icons, icon_requests);
                });
                row.col(|ui| {
                    name_cell(ui, app, model);
                });
                row.col(|ui| {
                    let publisher = app.publisher.as_deref().unwrap_or("—");
                    ui.add(
                        egui::Label::new(
                            RichText::new(publisher).size(12.0).color(theme::muted(ui)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(publisher);
                });
                row.col(|ui| {
                    ui.label(mono(
                        ui,
                        app.version.as_deref().unwrap_or("—"),
                        theme::muted(ui),
                    ));
                });
                row.col(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(mono(
                            ui,
                            &format_size(app.estimated_size_bytes),
                            theme::tokens(ui).text,
                        ))
                        .on_hover_text("Estimated installed size");
                    });
                });
                row.col(|ui| {
                    ui.label(mono(ui, &format_date(app.install_date), theme::muted(ui)));
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(source_label(app.source))
                            .size(11.5)
                            .color(theme::muted(ui)),
                    );
                });
                row.col(|ui| {
                    badge(
                        ui,
                        certificate_label(app.certificate_status),
                        certificate_tone(app.certificate_status),
                        "Authenticode status of the uninstaller",
                    );
                });
                row.col(|ui| {
                    badge(
                        ui,
                        quiet_label(app.quiet_support),
                        quiet_tone(app.quiet_support),
                        "Whether a silent uninstall command is known",
                    );
                });
                row.col(|ui| {
                    if let Some(note) = model.note_for(app) {
                        ui.add(egui::Label::new(RichText::new(note).size(12.0)).truncate())
                            .on_hover_text(note);
                    } else {
                        ui.label(RichText::new("—").color(theme::muted(ui)));
                    }
                });

                let response = row.response();
                if response.secondary_clicked() && !model.selected.contains(&app_id) {
                    actions.push(RowAction::SelectOnly(app_id.clone()));
                }
                response.context_menu(|ui| {
                    let open_dir = app.install_location.is_some();
                    if ui
                        .add_enabled(open_dir, egui::Button::new("Open install dir"))
                        .clicked()
                    {
                        actions.push(RowAction::OpenInstallDir(app_id.clone()));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            app.registry_key.is_some(),
                            egui::Button::new("Open in Regedit"),
                        )
                        .clicked()
                    {
                        actions.push(RowAction::OpenRegedit(app_id.clone()));
                        ui.close();
                    }
                    let command = app
                        .quiet_uninstall_string
                        .as_deref()
                        .or(app.uninstall_string.as_deref());
                    if ui
                        .add_enabled(
                            command.is_some(),
                            egui::Button::new("Copy uninstall command"),
                        )
                        .clicked()
                    {
                        if let Some(command) = command {
                            actions.push(RowAction::CopyCommand(command.to_owned()));
                        }
                        ui.close();
                    }
                    if ui.button("Edit custom note").clicked() {
                        actions.push(RowAction::EditNote(app_id.clone()));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Uninstall").clicked() {
                        actions.push(RowAction::Uninstall(app_id.clone()));
                        ui.close();
                    }
                });
            });
        });
}

fn sortable_header(
    header: &mut egui_extras::TableRow<'_, '_>,
    text: &str,
    key: SortKey,
    current: SortKey,
    ascending: bool,
    right_aligned: bool,
    actions: &mut Vec<RowAction>,
) {
    header.col(|ui| {
        let tokens = theme::tokens(ui);
        let sort_label = text.to_owned();
        let label = if current == key {
            format!("{text} {}", if ascending { "↑" } else { "↓" })
        } else {
            text.to_owned()
        };
        let color = if current == key {
            tokens.text
        } else {
            tokens.text_muted
        };
        let text = RichText::new(label)
            .font(FontId::new(11.0, theme::semibold_family()))
            .color(color);
        let button = egui::Button::new(text).frame(false);
        let response = if right_aligned {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(button))
                .inner
        } else {
            ui.add(button)
        };
        if response
            .on_hover_text(format!("Sort by {sort_label}"))
            .clicked()
        {
            actions.push(RowAction::Sort(key));
        }
    });
}

fn mono(_ui: &Ui, text: &str, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::monospace(11.5))
        .color(color)
}

fn icon_cell(
    ui: &mut Ui,
    app: &AppEntry,
    icons: &mut IconCache,
    icon_requests: &Sender<IconRequest>,
) {
    if let Some(texture) = icons.texture(&app.id) {
        ui.add(egui::Image::new(texture).fit_to_exact_size(Vec2::splat(18.0)));
    } else {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        let hue = app.display_name.bytes().fold(0u32, |acc, byte| {
            acc.wrapping_mul(31).wrapping_add(u32::from(byte))
        });
        let color = Color32::from_rgb(
            70 + (hue % 80) as u8,
            80 + ((hue / 7) % 70) as u8,
            95 + ((hue / 13) % 60) as u8,
        );
        ui.painter().rect_filled(rect, 3.0, color);
        let initial = app
            .display_name
            .chars()
            .next()
            .map(|character| character.to_uppercase().to_string())
            .unwrap_or_else(|| "?".into());
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(10.5),
            Color32::WHITE,
        );
        icons.request(app, icon_requests);
    }
}

fn name_cell(ui: &mut Ui, app: &AppEntry, model: &AppListModel) {
    let mut text = app.display_name.clone();
    if app.is_orphaned {
        text.push_str("  [orphaned]");
    }
    let response = ui.add(egui::Label::new(text).truncate());
    let mut tooltip = app
        .install_location
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| app.id.clone());
    if app.is_system_component {
        tooltip.push_str("\nSystem component");
    }
    if app.source == AppSource::AppX {
        tooltip.push_str("\nStore app");
    }
    tooltip.push_str(&format!(
        "\n{}\n{}",
        installer_label(app.installer_type),
        architecture_label(app.architecture)
    ));
    if let Some(note) = model.note_for(app) {
        tooltip.push_str("\nNote: ");
        tooltip.push_str(note);
    }
    response.on_hover_text(tooltip);
}
