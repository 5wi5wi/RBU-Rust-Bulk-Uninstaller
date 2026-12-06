use std::sync::mpsc::Sender;

use bcu_core::StartupListing;
use egui::{Align, Context, Layout, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};

use crate::theme;
use crate::worker::GuiCommand;

#[derive(Default)]
pub struct StartupUiState {
    pub listing: Option<StartupListing>,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub delete_target: Option<String>,
}

pub fn show(ui: &mut Ui, state: &mut StartupUiState, commands: &Sender<GuiCommand>) {
    ui.horizontal(|ui| {
        ui.heading("Startup Manager");
        if ui
            .add_enabled(!state.loading, egui::Button::new("Refresh"))
            .clicked()
        {
            state.loading = true;
            let _ = commands.send(GuiCommand::LoadStartup);
        }
        if state.loading {
            ui.spinner();
        }
    });
    if let Some(error) = &state.error {
        ui.colored_label(theme::danger(ui), error);
    }

    let Some(listing) = state.listing.as_ref() else {
        ui.label("Loading startup entries…");
        return;
    };

    if !listing.failures.is_empty() {
        egui::CollapsingHeader::new(format!("Startup warnings ({})", listing.failures.len()))
            .default_open(false)
            .show(ui, |ui| {
                for failure in &listing.failures {
                    ui.label(format!("{:?}: {}", failure.source, failure.message));
                }
            });
    }

    let mut toggle = None;
    let mut delete = None;
    let mut refresh = false;
    TableBuilder::new(ui)
        .id_salt("startup-table")
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::exact(70.0))
        .column(Column::initial(220.0).at_least(120.0).clip(true))
        .column(Column::remainder().at_least(220.0).clip(true))
        .column(Column::initial(110.0).at_least(80.0))
        .column(Column::initial(90.0).at_least(70.0))
        .column(Column::exact(80.0))
        .header(24.0, |mut header| {
            for label in ["Enabled", "Name", "Command", "Source", "Scope", ""] {
                header.col(|ui| {
                    ui.strong(label);
                });
            }
        })
        .body(|body| {
            body.rows(27.0, listing.entries.len(), |mut row| {
                let entry = &listing.entries[row.index()];
                let id = entry.id.clone();
                row.col(|ui| {
                    let mut enabled = entry.enabled;
                    if ui
                        .add_enabled(!state.busy, egui::Checkbox::new(&mut enabled, ""))
                        .changed()
                    {
                        toggle = Some((id.clone(), enabled));
                    }
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&entry.name).truncate());
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(&entry.command).truncate())
                        .on_hover_text(&entry.command);
                });
                row.col(|ui| {
                    ui.label(entry.source.label());
                });
                row.col(|ui| {
                    ui.label(format!("{:?}", entry.scope));
                });
                row.col(|ui| {
                    if ui
                        .add_enabled(!state.busy, egui::Button::new("Delete"))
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
    let mut open = true;
    let mut confirm = false;
    let mut cancel = false;
    egui::Window::new("Delete startup entry?")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label("This removes the startup entry from the system.");
            ui.add_space(6.0);
            if ui.button("Delete").clicked() {
                confirm = true;
            }
            if ui.button("Cancel").clicked() {
                confirm = false;
                cancel = true;
            }
        });
    if confirm {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::DeleteStartup { id });
        state.delete_target = None;
    } else if !open || cancel {
        state.delete_target = None;
    }
}

pub fn empty_hint(ui: &mut Ui) {
    ui.label(RichText::new("No startup entries found.").color(theme::muted(ui)));
}
