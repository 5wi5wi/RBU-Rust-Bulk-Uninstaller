use std::sync::mpsc::Sender;

use egui::{
    pos2, Align, Color32, FontId, Layout, Rect, RichText, Sense, Ui, Vec2, WidgetInfo, WidgetType,
};
use egui_extras::{Column, TableBuilder};
use rbu_core::{AppEntry, AppSource, CertificateStatus, QuietSupport};

use crate::state::sort::{source_label, SortKey};
use crate::state::view_model::{
    architecture_label, format_date, format_size, installer_label, quiet_label, AppListModel,
};
use crate::theme;
use crate::ui::{app_icon, badge, certificate_tone, status_cell, Tone};
use crate::worker::icons::{IconCache, IconRequest};

pub enum RowAction {
    ToggleSelection(String),
    Focus(String),
    ClearFocus,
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
    // The table paints a divider at every column by default; row hairlines carry
    // the rhythm, so drop the vertical grid without changing other separators.
    ui.scope(|ui| {
        let tokens = *theme::tokens(ui);
        ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, tokens.text);
        let table_rect = ui.max_rect();
        let available = ui.available_width();
        let compact = available < 900.0;
        let width_id = egui::Id::new("apps-table-width");
        let last: Option<f32> = ui.data(|data| data.get_temp(width_id));
        let resized = last.is_some_and(|last| (last - available).abs() > 1.0);
        ui.data_mut(|data| data.insert_temp(width_id, available));

        let mut header_bottom = None;
        let mut builder = TableBuilder::new(ui)
            .id_salt("apps-table")
            .striped(false)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(26.0))
            .column(Column::exact(30.0))
            .column(Column::remainder().at_least(150.0).clip(true));
        if !compact {
            builder = builder.column(Column::initial(120.0).at_least(90.0).clip(true));
        }
        builder = builder
            .column(Column::initial(112.0).at_least(96.0).clip(true))
            .column(Column::initial(82.0).at_least(68.0).clip(true))
            .column(Column::initial(88.0).at_least(80.0).clip(true));
        if !compact {
            builder = builder
                .column(Column::initial(68.0).at_least(62.0).clip(true))
                .column(Column::initial(90.0).at_least(84.0).clip(true))
                .column(Column::initial(72.0).at_least(64.0).clip(true));
        }
        let table = builder;
        if resized {
            table.reset();
        }

        let sorted = model.sort.key;
        let ascending = model.sort.ascending;
        table
            .header(30.0, |mut header| {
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
                if !compact {
                    sortable_header(
                        &mut header,
                        "Publisher",
                        SortKey::Publisher,
                        sorted,
                        ascending,
                        false,
                        actions,
                    );
                }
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
                if !compact {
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
                }
                header_bottom = Some(header.response().rect.bottom());
            })
            .body(|body| {
                body.rows(30.0, model.filtered_indices.len(), |mut row| {
                    let index = model.filtered_indices[row.index()];
                    let app = &model.apps[index];
                    let app_id = app.id.clone();
                    let focused = model.focused.as_deref() == Some(app_id.as_str());
                    row.set_selected(focused);

                    row.col(|ui| {
                        let rect = ui.max_rect();
                        let clip = ui.clip_rect();
                        let y = (rect.bottom() - 1.0).round();
                        let line = Rect::from_min_max(
                            pos2(table_rect.left(), y),
                            pos2(table_rect.right(), y + 1.0),
                        );
                        let viewport = Rect::from_min_max(
                            pos2(table_rect.left(), clip.top()),
                            pos2(table_rect.right(), clip.bottom()),
                        );
                        if line.intersects(viewport) {
                            ui.painter().with_clip_rect(viewport).rect_filled(
                                line,
                                0.0,
                                tokens.divider,
                            );
                        }
                        if model.selected.contains(&app_id) {
                            ui.painter().rect_filled(
                                Rect::from_min_size(rect.left_top(), Vec2::new(2.0, rect.height())),
                                0.0,
                                tokens.accent,
                            );
                        }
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
                        app_icon(ui, app, 20.0, icons, icon_requests);
                    });
                    row.col(|ui| {
                        name_cell(ui, app, model);
                    });
                    if !compact {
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
                    }
                    row.col(|ui| {
                        ui.label(mono(
                            ui,
                            app.version.as_deref().unwrap_or("—"),
                            theme::muted(ui),
                        ));
                    });
                    row.col(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(8.0);
                            ui.label(mono(
                                ui,
                                &format_size(app.estimated_size_bytes),
                                tokens.text,
                            ))
                            .on_hover_text("Estimated installed size");
                        });
                    });
                    row.col(|ui| {
                        ui.label(mono(ui, &format_date(app.install_date), theme::muted(ui)));
                    });
                    if !compact {
                        row.col(|ui| {
                            ui.label(
                                RichText::new(source_label(app.source))
                                    .size(11.5)
                                    .color(theme::muted(ui)),
                            );
                        });
                        row.col(|ui| {
                            certificate_cell(ui, app.certificate_status);
                        });
                        row.col(|ui| {
                            quiet_cell(ui, app.quiet_support);
                        });
                    }

                    let response = row.response();
                    if response.clicked() || response.secondary_clicked() {
                        actions.push(RowAction::Focus(app_id.clone()));
                    }
                    response.context_menu(|ui| {
                        if ui.button("Show details").clicked() {
                            actions.push(RowAction::Focus(app_id.clone()));
                            ui.close();
                        }
                        ui.separator();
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

        if let Some(bottom) = header_bottom {
            let y = (bottom - 1.0).round();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(table_rect.left(), y),
                    pos2(table_rect.right(), y + 1.0),
                ),
                0.0,
                tokens.divider,
            );
        }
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                ui.add(button)
            })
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

fn certificate_cell(ui: &mut Ui, status: CertificateStatus) {
    let tone = certificate_tone(status);
    let label = match status {
        CertificateStatus::Valid => "Signed",
        CertificateStatus::Invalid => "Invalid",
        CertificateStatus::Unsigned => "Unsigned",
        CertificateStatus::Unchecked => "Unchecked",
    };
    status_cell(ui, label, tone, "Authenticode status of the uninstaller");
}

fn quiet_cell(ui: &mut Ui, support: QuietSupport) {
    match support {
        QuietSupport::Supported => {
            badge(
                ui,
                "Quiet",
                Tone::Success,
                "A silent uninstall command is known",
            );
        }
        QuietSupport::Uncertain => {
            badge(
                ui,
                "Maybe",
                Tone::Warning,
                "A silent uninstall command may work",
            );
        }
        QuietSupport::Unsupported => {
            ui.label(
                RichText::new("Interactive")
                    .size(11.0)
                    .color(theme::muted(ui)),
            )
            .on_hover_text("The uninstaller requires interaction");
        }
        QuietSupport::Unknown => {
            ui.label(RichText::new("Unknown").size(11.0).color(theme::faint(ui)))
                .on_hover_text(quiet_label(support));
        }
    }
}

fn mono(_ui: &Ui, text: &str, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::monospace(11.5))
        .color(color)
}

fn name_cell(ui: &mut Ui, app: &AppEntry, model: &AppListModel) {
    let mut text = app.display_name.clone();
    if app.is_orphaned {
        text.push_str("  [orphaned]");
    }
    let response = ui.add(egui::Label::new(text).truncate());
    if model.note_for(app).is_some() {
        let rect = ui.max_rect();
        ui.painter().circle_filled(
            egui::pos2(rect.right() - 5.0, rect.center().y),
            2.0,
            theme::tokens(ui).accent_text,
        );
    }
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
