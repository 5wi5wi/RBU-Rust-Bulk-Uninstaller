use std::sync::mpsc::Sender;

use egui::{Align, Context, Layout, Margin, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use rbu_core::{StartupListing, StartupScope};

use crate::theme;
use crate::ui::{danger_button, danger_ghost_button, ghost_button, notice, Tone};
use crate::worker::GuiCommand;

#[derive(Default)]
pub struct StartupUiState {
    pub listing: Option<StartupListing>,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub delete_target: Option<String>,
}

fn scope_label(scope: StartupScope) -> &'static str {
    match scope {
        StartupScope::User => "User",
        StartupScope::Machine => "Machine",
    }
}

pub fn show(ui: &mut Ui, state: &mut StartupUiState, commands: &Sender<GuiCommand>) {
    let tokens = *theme::tokens(ui);
    ui.horizontal(|ui| {
        ui.label(theme::semibold("Startup Manager", 16.0));
        ui.add_space(8.0);
        if let Some(listing) = &state.listing {
            ui.label(
                RichText::new(format!("{} entries", listing.entries.len()))
                    .size(11.0)
                    .color(tokens.text_muted),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled_ui(!state.loading, |ui| ghost_button(ui, "Refresh"))
                .inner
                .on_hover_text("Reload startup entries")
                .clicked()
            {
                state.loading = true;
                let _ = commands.send(GuiCommand::LoadStartup);
            }
            if state.loading {
                ui.spinner();
            }
        });
    });
    ui.add_space(8.0);

    if let Some(error) = &state.error {
        notice(ui, Tone::Danger, error);
        ui.add_space(8.0);
    }

    let Some(listing) = state.listing.as_ref() else {
        egui::Frame::new()
            .fill(tokens.surface)
            .stroke(egui::Stroke::new(1.0, tokens.border.gamma_multiply(0.65)))
            .corner_radius(6)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Loading startup entries…")
                            .size(12.0)
                            .color(tokens.text_muted),
                    );
                });
            });
        return;
    };

    if !listing.failures.is_empty() {
        egui::Frame::new()
            .fill(tokens.warning_soft)
            .stroke(egui::Stroke::new(1.0, tokens.warning.gamma_multiply(0.2)))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                egui::CollapsingHeader::new(
                    RichText::new(format!("Startup warnings ({})", listing.failures.len()))
                        .size(12.0)
                        .color(tokens.warning),
                )
                .default_open(false)
                .show(ui, |ui| {
                    for failure in &listing.failures {
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                failure.source.label(),
                                failure.message
                            ))
                            .size(12.0)
                            .color(tokens.text),
                        );
                    }
                });
            });
        ui.add_space(8.0);
    }

    if listing.entries.is_empty() {
        empty_hint(ui);
        return;
    }

    let mut toggle = None;
    let mut delete = None;
    let mut refresh = false;
    let table_rect = ui.max_rect();
    let mut header_bottom = None;
    // Rows are click targets, not text: dragging must never select cell text.
    ui.style_mut().interaction.selectable_labels = false;
    TableBuilder::new(ui)
        .id_salt("startup-table")
        .striped(false)
        .resizable(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::exact(70.0))
        .column(Column::initial(220.0).at_least(120.0).clip(true))
        .column(Column::remainder().at_least(220.0).clip(true))
        .column(Column::initial(110.0).at_least(80.0))
        .column(Column::initial(90.0).at_least(70.0))
        .column(Column::exact(80.0))
        .header(30.0, |mut header| {
            for label in ["Enabled", "Name", "Command", "Source", "Scope", ""] {
                header.col(|ui| {
                    ui.label(
                        RichText::new(label)
                            .font(egui::FontId::new(11.0, theme::semibold_family()))
                            .color(tokens.text_muted),
                    );
                });
            }
            header_bottom = Some(header.response().rect.bottom());
        })
        .body(|body| {
            body.rows(30.0, listing.entries.len(), |mut row| {
                let entry = &listing.entries[row.index()];
                let id = entry.id.clone();
                row.col(|ui| {
                    let rect = ui.max_rect();
                    let clip = ui.clip_rect();
                    let y = (rect.bottom() - 1.0).round();
                    let line = egui::Rect::from_min_max(
                        egui::pos2(table_rect.left(), y),
                        egui::pos2(table_rect.right(), y + 1.0),
                    );
                    let viewport = egui::Rect::from_min_max(
                        egui::pos2(table_rect.left(), clip.top()),
                        egui::pos2(table_rect.right(), clip.bottom()),
                    );
                    if line.intersects(viewport) {
                        ui.painter().with_clip_rect(viewport).rect_filled(
                            line,
                            0.0,
                            tokens.divider,
                        );
                    }
                    let mut enabled = entry.enabled;
                    let response =
                        ui.add_enabled(!state.busy, egui::Checkbox::new(&mut enabled, ""));
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Checkbox,
                            !state.busy,
                            enabled,
                            "Enable startup entry",
                        )
                    });
                    if response.changed() {
                        toggle = Some((id.clone(), enabled));
                    }
                });
                row.col(|ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&entry.name).size(12.0).color(tokens.text))
                            .truncate(),
                    )
                    .on_hover_text(&entry.name);
                });
                row.col(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&entry.command)
                                .font(egui::FontId::monospace(11.5))
                                .color(tokens.text_muted),
                        )
                        .wrap_mode(egui::TextWrapMode::Truncate),
                    )
                    .on_hover_text(&entry.command);
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(entry.source.label())
                            .size(11.0)
                            .color(tokens.text_muted),
                    );
                });
                row.col(|ui| {
                    ui.label(
                        RichText::new(scope_label(entry.scope))
                            .size(11.0)
                            .color(tokens.text_muted),
                    );
                });
                row.col(|ui| {
                    if ui
                        .add_enabled_ui(!state.busy, |ui| danger_ghost_button(ui, "Delete"))
                        .inner
                        .clicked()
                    {
                        delete = Some(id.clone());
                    }
                });
                row.response().context_menu(|ui| {
                    if ui.button("Reload list").clicked() {
                        refresh = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(!state.busy, egui::Button::new("Delete"))
                        .clicked()
                    {
                        delete = Some(id.clone());
                        ui.close();
                    }
                });
            });
        });

    if let Some(bottom) = header_bottom {
        let y = (bottom - 1.0).round();
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(table_rect.left(), y),
                egui::pos2(table_rect.right(), y + 1.0),
            ),
            0.0,
            tokens.divider,
        );
    }

    if refresh {
        state.loading = true;
        let _ = commands.send(GuiCommand::LoadStartup);
    }
    if let Some((id, enabled)) = toggle {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::SetStartup { id, enabled });
    }
    if let Some(id) = delete {
        state.delete_target = Some(id);
    }
}

pub fn show_delete_confirm(
    ctx: &Context,
    state: &mut StartupUiState,
    commands: &Sender<GuiCommand>,
) {
    let Some(id) = state.delete_target.clone() else {
        return;
    };
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let mut confirm = false;
    let modal = egui::Modal::new(egui::Id::new("rbu-startup-delete-modal"))
        .backdrop_color(egui::Color32::from_black_alpha(120))
        .frame(
            egui::Frame::new()
                .fill(tokens.surface)
                .stroke(egui::Stroke::new(1.0, tokens.border.gamma_multiply(0.65)))
                .corner_radius(8)
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(theme::semibold("Delete startup entry?", 16.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new("This removes the entry from the system.")
                    .size(12.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(&id)
                    .font(egui::FontId::monospace(11.5))
                    .color(tokens.text),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "Delete").clicked() {
                    confirm = true;
                }
                if ghost_button(ui, "Cancel").clicked() {
                    ui.close();
                }
            });
        });
    if confirm {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::DeleteStartup { id });
        state.delete_target = None;
    } else if modal.should_close() {
        state.delete_target = None;
    }
}

pub fn empty_hint(ui: &mut Ui) {
    let tokens = *theme::tokens(ui);
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border.gamma_multiply(0.65)))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(140.0);
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.label(theme::semibold("No startup entries found", 14.0));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "No Run keys, Startup folder items, or scheduled tasks were found.",
                    )
                    .size(12.0)
                    .color(tokens.text_muted),
                );
            });
        });
}
