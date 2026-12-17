//! Workspace routing: the central panel, the app table, the Hidden header,
//! warnings, the footprint strip, and the inspector.

use super::*;

impl RbuApp {
    pub(super) fn empty_state(ui: &mut egui::Ui, title: &str, body: &str, action: &str) -> bool {
        let tokens = *theme::tokens(ui);
        let mut clicked = false;
        egui::Frame::new()
            .fill(tokens.surface)
            .stroke(egui::Stroke::new(1.0, tokens.border))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(140.0);
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.label(theme::semibold(title, 14.0));
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(body)
                            .size(12.0)
                            .color(tokens.text_muted),
                    );
                    ui.add_space(12.0);
                    clicked = ui::secondary_button(ui, action).clicked();
                });
            });
        clicked
    }

    pub(super) fn central(&mut self, ui: &mut egui::Ui) {
        if self.wizard.open {
            let output = ui::wizard_ui::show(
                ui,
                &mut self.wizard,
                &self.command_tx,
                self.elevated,
                &self.model.dead_registry,
            );
            if output.restart {
                self.restart_elevated();
            }
            if !output.remove_dead.is_empty() {
                self.open_dead_registry_for(output.remove_dead);
            }
            if let Some(options) = output.saved_options {
                // The wizard already owns these per-run values; mirror them into
                // the saved defaults and let the frame-end flush write them.
                self.wizard_prefs = WizardPreferences::from_options(options);
                self.settings_dirty = true;
            }
            return;
        }

        match self.tab {
            Tab::Applications => self.app_table(ui),
            Tab::Hidden => {
                self.hidden_header(ui);
                self.app_table(ui);
            }
            Tab::Startup => {
                let mut actions = Vec::new();
                let mut context = ui::startup::StartupContext {
                    elevated: self.elevated,
                    model: &self.model,
                    icons: &mut self.icons,
                    requests: &self.icon_service.requests,
                    commands: &self.command_tx,
                };
                let ctx = ui.ctx().clone();
                ui::startup::show(ui, &mut self.startup, &mut context, &mut actions);
                self.apply_startup_actions(&ctx, actions);
            }
        }
    }

    /// Folds the Startup view's requests back into app state.
    ///
    /// Both the table and the docked Inspector hand their actions here, so the
    /// clipboard, status bar, worker and navigation plumbing lives in one place.
    pub(super) fn apply_startup_actions(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<ui::startup::StartupAction>,
    ) {
        for action in actions {
            match action {
                ui::startup::StartupAction::Copy { label, text } => {
                    ctx.copy_text(text);
                    self.set_status(format!("Copied {label} to clipboard"));
                }
                ui::startup::StartupAction::OpenLocation { command } => {
                    let _ = self
                        .command_tx
                        .send(GuiCommand::OpenStartupLocation { command });
                }
                ui::startup::StartupAction::GoToApp { app_id } => self.go_to_app(&app_id),
                ui::startup::StartupAction::Status(text) => self.set_status(text),
                ui::startup::StartupAction::RestartAsAdmin => self.restart_elevated(),
            }
        }
    }

    /// Search bar, warnings, empty states, and the virtualized table shared by the
    /// Applications and Hidden views.
    pub(super) fn app_table(&mut self, ui: &mut egui::Ui) {
        let tokens = *theme::tokens(ui);
        let selected = self.model.selected_count();
        // Own id scope: the toolbar keeps the same widget ids whatever the footprint
        // panel above it is doing (its visibility depends on the filters).
        let toolbar = ui
            .push_id("applications-toolbar", |ui| {
                ui::toolbar::show(
                    ui,
                    &mut self.model,
                    self.search_id,
                    &mut self.focus_search,
                    ui::toolbar::CommandBar {
                        scanning: self.scanning,
                        selected,
                        actions: self.tab == Tab::Applications,
                    },
                )
            })
            .inner;
        if toolbar.filters_changed {
            self.settings_dirty = true;
        }
        if toolbar.rescan {
            self.scanning = true;
            let _ = self.command_tx.send(GuiCommand::Rescan);
        }
        if toolbar.uninstall {
            self.open_uninstall(None);
        }
        if toolbar.export {
            self.open_export();
        }
        ui.add_space(6.0);
        if self.tab == Tab::Applications {
            self.show_warnings(ui);
        }

        if !self.engine_ready && self.model.apps.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Starting engine…")
                        .size(12.0)
                        .color(tokens.text_muted),
                );
            });
            return;
        }
        if self.model.apps.is_empty() {
            if self.scanning {
                // An empty list that is being rescanned must still say so: a blank
                // workspace reads as a failed scan.
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new("Scanning installed applications…")
                            .size(12.0)
                            .color(tokens.text_muted),
                    );
                });
                return;
            }
            if Self::empty_state(
                ui,
                "No applications found",
                "The scan did not return any installed applications.",
                "Rescan",
            ) {
                self.scanning = true;
                let _ = self.command_tx.send(GuiCommand::Rescan);
            }
            return;
        }
        if self.tab == Tab::Hidden && self.model.hidden_count() == 0 {
            if Self::empty_state(
                ui,
                "No hidden apps",
                "Right-click any application or use the Inspector to hide it from the main list.",
                "Back to Applications",
            ) {
                self.change_tab(Tab::Applications);
            }
            return;
        }
        if self.model.visible_count() == 0 {
            if Self::empty_state(
                ui,
                "No apps match these filters",
                "Adjust the filters or clear the search to see more apps.",
                "Reset filters",
            ) {
                self.model.filters = Default::default();
                self.model.set_search(String::new());
                self.settings_dirty = true;
            }
            return;
        }

        let mut actions = Vec::new();
        ui::table::show(
            ui,
            &self.model,
            &mut self.icons,
            &self.icon_service.requests,
            self.scroll_to_focused.as_ref(),
            self.apps_loaded && !self.scanning,
            &mut actions,
        );
        let ctx = ui.ctx().clone();
        self.scroll_to_focused = None;
        self.apply_actions(&ctx, actions);
    }

    /// Header and bulk actions for the Hidden tab.
    pub(super) fn hidden_header(&mut self, ui: &mut egui::Ui) {
        let tokens = *theme::tokens(ui);
        let hidden_count = self.model.hidden_count();
        let all_hidden: Vec<String> = self
            .model
            .apps
            .iter()
            .filter(|app| self.model.is_hidden(&app.id))
            .map(|app| app.id.clone())
            .collect();
        ui.horizontal(|ui| {
            ui.label(theme::semibold("Hidden apps", 13.0));
            if hidden_count > 0 {
                ui.label(
                    egui::RichText::new(if hidden_count == 1 {
                        "1 app".to_owned()
                    } else {
                        format!("{hidden_count} apps")
                    })
                    .size(11.0)
                    .color(tokens.text_faint),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let selected = self.model.selected_count();
                let label = if selected > 1 {
                    format!("Unhide selected ({selected})")
                } else {
                    "Unhide selected".to_owned()
                };
                let unhide_selected = ui
                    .add_enabled_ui(selected > 0, |ui| ui::secondary_button(ui, label))
                    .inner;
                if unhide_selected
                    .on_hover_text("Return the selected apps to Applications")
                    .clicked()
                {
                    let ids: Vec<String> = self.model.selected.iter().cloned().collect();
                    self.apply_unhide(ids);
                }
                let unhide_all = ui
                    .add_enabled_ui(!all_hidden.is_empty(), |ui| {
                        ui::ghost_button(ui, "Unhide all")
                    })
                    .inner;
                if unhide_all
                    .on_hover_text("Return every hidden app to Applications")
                    .clicked()
                {
                    self.apply_unhide(all_hidden);
                }
            });
        });
        ui.add_space(6.0);
    }

    pub(super) fn show_warnings(&self, ui: &mut egui::Ui) {
        let mut warnings: Vec<String> = self.warnings.clone();
        warnings.extend(
            self.provider_failures
                .iter()
                .map(|failure| format!("{}: {}", failure.provider, failure.message)),
        );
        if warnings.is_empty() {
            return;
        }
        let tokens = *theme::tokens(ui);
        egui::Frame::new()
            .fill(tokens.warning_soft)
            .stroke(egui::Stroke::new(1.0, tokens.warning_border))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                egui::CollapsingHeader::new(
                    egui::RichText::new(format!("Warnings ({})", warnings.len()))
                        .size(12.0)
                        .color(tokens.warning),
                )
                .default_open(false)
                .show(ui, |ui| {
                    for warning in warnings {
                        ui.label(egui::RichText::new(warning).size(12.0).color(tokens.text));
                    }
                });
            });
        ui.add_space(8.0);
    }

    pub(super) fn footprint(&mut self, root: &mut egui::Ui) {
        let tokens = *theme::tokens(root);
        let frame = egui::Frame::new()
            .fill(tokens.canvas)
            .inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 0,
                bottom: 8,
            });
        let mut output = ui::treemap::TreemapOutput::default();
        egui::Panel::bottom("disk-footprint")
            .frame(frame)
            .show_separator_line(false)
            .resizable(false)
            .show(root, |ui| {
                // Own id scope so the panel content never shares ids with the toolbar.
                ui.push_id("disk-footprint-content", |ui| {
                    output = ui::treemap::show(
                        ui,
                        &self.model,
                        &mut self.treemap,
                        self.show_treemap,
                        self.treemap_scale,
                        self.treemap_hide_games,
                    );
                });
            });
        if output.toggled {
            self.show_treemap = !self.show_treemap;
            self.settings_dirty = true;
        }
        if let Some(scale) = output.set_scale {
            if self.treemap_scale != scale {
                self.treemap_scale = scale;
                self.settings_dirty = true;
            }
        }
        if output.toggle_games {
            self.treemap_hide_games = !self.treemap_hide_games;
            self.settings_dirty = true;
        }
        match output.action {
            Some(ui::treemap::TreemapAction::Focus(id)) => {
                self.model.focus(&id);
                self.scroll_to_focused = Some(ScrollRequest::centered(id));
            }
            Some(ui::treemap::TreemapAction::Toggle(id)) => self.model.toggle_selection(&id),
            None => {}
        }
    }
    pub(super) fn inspector_panel(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        let Some(app) = self.model.focused_app() else {
            return;
        };
        // Re-seed the flags editor whenever focus moves; a stale draft must not
        // follow the selection into another app.
        self.quiet_edit.seed(app, &self.model);
        let range = ui::inspector::width_range(ctx.content_rect().width());
        let min = *range.start();
        let max = *range.end();
        let default = ui::inspector::DEFAULT_WIDTH.clamp(min, max);
        let dark = ctx.style_of(ctx.theme()).visuals.dark_mode;
        let tokens = theme::tokens_for(dark);
        let frame = egui::Frame::new()
            .fill(tokens.canvas)
            .inner_margin(egui::Margin {
                left: 0,
                right: 12,
                top: 8,
                bottom: 8,
            });
        let mut actions = Vec::new();
        egui::Panel::right("inspector-panel")
            .resizable(true)
            .min_size(min)
            .max_size(max)
            .default_size(default)
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                let mut context = ui::inspector::InspectorContext {
                    quiet_edit: &mut self.quiet_edit,
                    icons: &mut self.icons,
                    requests: &self.icon_service.requests,
                    can_remove: self.apps_loaded && !self.scanning,
                };
                ui::inspector::show(ui, app, &self.model, &mut context, &mut actions);
            });
        self.apply_actions(&ctx, actions);
    }

    /// The docked right Startup Inspector, sharing the Applications panel's
    /// geometry and card.
    ///
    /// The focused row is the open state: a row click or a keyboard step opens
    /// it, the `×` closes it, and a rescan that drops the entry collapses it.
    pub(super) fn startup_inspector_panel(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        let Some(entry) = self.startup.focused_entry().cloned() else {
            return;
        };
        let owner = self
            .model
            .install_owners()
            .owner_of_command(&entry.command)
            .map(|(app_id, name)| (app_id.to_owned(), name.to_owned()));
        let range = ui::inspector::width_range(ctx.content_rect().width());
        let min = *range.start();
        let max = *range.end();
        let default = ui::inspector::DEFAULT_WIDTH.clamp(min, max);
        let dark = ctx.style_of(ctx.theme()).visuals.dark_mode;
        let tokens = theme::tokens_for(dark);
        let frame = egui::Frame::new()
            .fill(tokens.canvas)
            .inner_margin(egui::Margin {
                left: 0,
                right: 12,
                top: 8,
                bottom: 8,
            });
        let mut actions = Vec::new();
        egui::Panel::right("startup-inspector-panel")
            .resizable(true)
            .min_size(min)
            .max_size(max)
            .default_size(default)
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                let mut context = ui::startup::StartupContext {
                    elevated: self.elevated,
                    model: &self.model,
                    icons: &mut self.icons,
                    requests: &self.icon_service.requests,
                    commands: &self.command_tx,
                };
                ui::startup::inspector::show(
                    ui,
                    &entry,
                    owner
                        .as_ref()
                        .map(|(app_id, name)| (app_id.as_str(), name.as_str())),
                    &mut self.startup,
                    &mut context,
                    &mut actions,
                );
            });
        self.apply_startup_actions(&ctx, actions);
    }
}
