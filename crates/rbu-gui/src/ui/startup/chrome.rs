//! Startup chrome: header, loading and warning cards, toolbar, and empty states.

use super::*;

pub(super) fn header(
    ui: &mut Ui,
    state: &mut StartupUiState,
    commands: &Sender<GuiCommand>,
    tokens: &theme::Tokens,
) {
    ui.horizontal(|ui| {
        ui.label(theme::semibold("Startup Manager", 16.0));
        ui.add_space(8.0);
        if let Some(listing) = &state.listing {
            let enabled = listing.entries.iter().filter(|entry| entry.enabled).count();
            let disabled = listing.entries.len() - enabled;
            badge(
                ui,
                &format!("{enabled} enabled"),
                Tone::Success,
                "Entries that start with Windows",
            );
            ui.label(RichText::new("·").size(11.0).color(tokens.text_faint));
            ui.label(
                RichText::new(format!("{disabled} disabled"))
                    .size(11.0)
                    .color(tokens.text_muted),
            )
            .on_hover_text("Entries that are registered but switched off");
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
}

pub(super) fn loading_card(ui: &mut Ui, tokens: &theme::Tokens) {
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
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
}

pub(super) fn warnings(ui: &mut Ui, listing: &StartupListing, tokens: &theme::Tokens) {
    egui::Frame::new()
        .fill(tokens.warning_soft)
        .stroke(egui::Stroke::new(1.0, tokens.warning_border))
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
                        RichText::new(format!("{}: {}", failure.source.label(), failure.message))
                            .size(12.0)
                            .color(tokens.text),
                    );
                }
            });
        });
}

pub(super) fn toolbar(ui: &mut Ui, state: &mut StartupUiState) {
    ui.horizontal_wrapped(|ui| {
        search_field(
            ui,
            egui::Id::new("rbu-startup-search"),
            &mut state.query,
            "Search startup entries…",
            &mut state.focus_search,
        );

        if !state.query.is_empty() && ghost_button(ui, "Clear").clicked() {
            state.query.clear();
        }

        if neutral_toggle_chip(
            ui,
            state.filters.enabled == Some(true),
            "Enabled",
            "Show only entries that start with Windows",
        )
        .clicked()
        {
            state.filters.enabled = (state.filters.enabled != Some(true)).then_some(true);
        }
        if neutral_toggle_chip(
            ui,
            state.filters.enabled == Some(false),
            "Disabled",
            "Show only entries that are switched off",
        )
        .clicked()
        {
            state.filters.enabled = (state.filters.enabled != Some(false)).then_some(false);
        }
        if neutral_toggle_chip(
            ui,
            state.filters.scope == Some(StartupScope::User),
            "User",
            "Show only current-user entries",
        )
        .clicked()
        {
            state.filters.scope =
                (state.filters.scope != Some(StartupScope::User)).then_some(StartupScope::User);
        }
        if neutral_toggle_chip(
            ui,
            state.filters.scope == Some(StartupScope::Machine),
            "Machine",
            "Show only machine-wide entries",
        )
        .clicked()
        {
            state.filters.scope = (state.filters.scope != Some(StartupScope::Machine))
                .then_some(StartupScope::Machine);
        }

        let active = state.filters.active_count();
        if active > 0
            && ghost_button(ui, format!("Clear filters ({active})"))
                .on_hover_text("Show every startup entry again")
                .clicked()
        {
            state.filters = StartupFilters::default();
        }
    });
}

/// What the contextual selection bar reported this frame.
#[derive(Default)]
pub(super) struct BulkBar {
    pub action: Option<BulkAction>,
    pub restart_as_admin: bool,
    /// Whether the bar was on screen, so the caller keeps the table's gap right.
    pub drawn: bool,
}

/// Contextual bulk actions for the current selection.
///
/// Machine-wide entries an unelevated RBU cannot touch are counted here rather
/// than silently dropped: the bar states how many will be skipped and offers the
/// one control that makes them reachable.
pub(super) fn bulk_bar(ui: &mut Ui, state: &mut StartupUiState, plan: &BulkPlan) -> BulkBar {
    let mut bar = BulkBar::default();
    let selected = state.selection.count();
    if selected == 0 {
        return bar;
    }
    bar.drawn = true;
    let tokens = *theme::tokens(ui);
    let busy = state.busy;
    let blocked = plan.is_empty();
    let mut cleared = false;

    ui.add_space(6.0);
    egui::Frame::new()
        .fill(tokens.accent_soft)
        .stroke(egui::Stroke::new(1.0, tokens.accent_border))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::semibold(
                    if selected == 1 {
                        "1 selected".to_owned()
                    } else {
                        format!("{selected} selected")
                    },
                    12.0,
                ));
                if plan.skipped > 0 {
                    let text = if plan.skipped == 1 {
                        "· 1 machine-wide entry needs administrator".to_owned()
                    } else {
                        format!("· {} machine-wide entries need administrator", plan.skipped)
                    };
                    ui.label(RichText::new(text).size(11.0).color(tokens.accent_text))
                        .on_hover_text(MACHINE_ELEVATION_REASON);
                    if ghost_button(ui, "Restart as admin")
                        .on_hover_text("Relaunch RBU elevated to reach machine-wide entries")
                        .clicked()
                    {
                        bar.restart_as_admin = true;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let delete = ui
                        .add_enabled_ui(!busy && !blocked, |ui| {
                            danger_ghost_button(ui, "Delete selected")
                        })
                        .inner;
                    let delete = if blocked {
                        delete.on_disabled_hover_text(MACHINE_ELEVATION_REASON)
                    } else {
                        delete.on_hover_text("Delete the selected startup entries")
                    };
                    if delete.clicked() {
                        bar.action = Some(BulkAction::Delete);
                    }

                    for (action, label) in [
                        (BulkAction::Disable, "Disable selected"),
                        (BulkAction::Enable, "Enable selected"),
                    ] {
                        let button = ui
                            .add_enabled_ui(!busy && !blocked, |ui| secondary_button(ui, label))
                            .inner;
                        let button = if blocked {
                            button.on_disabled_hover_text(MACHINE_ELEVATION_REASON)
                        } else {
                            button.on_hover_text(match action {
                                BulkAction::Enable => "Start every selected entry with Windows",
                                _ => "Stop every selected entry from starting with Windows",
                            })
                        };
                        if button.clicked() {
                            bar.action = Some(action);
                        }
                    }

                    if ghost_button(ui, "Clear")
                        .on_hover_text("Keep the rows but drop the selection")
                        .clicked()
                    {
                        cleared = true;
                    }
                });
            });
        });
    ui.add_space(6.0);

    if cleared {
        state.selection.clear();
    }
    bar
}

pub(super) fn filtered_empty(ui: &mut Ui, state: &mut StartupUiState, tokens: &theme::Tokens) {
    let mut cleared = false;
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(120.0);
            ui.vertical_centered(|ui| {
                ui.add_space(18.0);
                ui.label(theme::semibold("No startup entries match", 13.0));
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Adjust the search or clear the filter chips.")
                        .size(12.0)
                        .color(tokens.text_muted),
                );
                ui.add_space(8.0);
                if ghost_button(ui, "Clear search and filters").clicked() {
                    cleared = true;
                }
            });
        });
    if cleared {
        state.query.clear();
        state.filters = StartupFilters::default();
    }
}

pub(super) fn empty_hint(ui: &mut Ui) {
    let tokens = *theme::tokens(ui);
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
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
