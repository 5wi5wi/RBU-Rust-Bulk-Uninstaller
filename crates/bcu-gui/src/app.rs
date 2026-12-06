use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use bcu_core::ProviderFailure;
use egui::{Key, Modifiers};

use crate::persist::PersistService;
use crate::state::settings::{PersistedState, Tab, ThemeSetting};
use crate::state::view_model::{format_size, AppListModel};
use crate::state::wizard::WizardState;
use crate::theme;
use crate::ui;
use crate::ui::notes::NoteEditor;
use crate::ui::startup::StartupUiState;
use crate::ui::table::RowAction;
use crate::worker::icons::{IconCache, IconService};
use crate::worker::{self, GuiCommand, GuiEvent};

struct StatusMessage {
    text: String,
    error: bool,
    at: Instant,
}

pub struct BcuApp {
    model: AppListModel,
    theme: ThemeSetting,
    tab: Tab,
    command_tx: Sender<GuiCommand>,
    event_rx: Receiver<GuiEvent>,
    icons: IconCache,
    icon_service: IconService,
    persist: Option<PersistService>,
    settings_dirty: bool,
    applied_theme: Option<ThemeSetting>,
    applied_dark: Option<bool>,
    scanning: bool,
    engine_ready: bool,
    warnings: Vec<String>,
    provider_failures: Vec<ProviderFailure>,
    status: Option<StatusMessage>,
    startup: StartupUiState,
    wizard: WizardState,
    note_editor: Option<NoteEditor>,
    search_id: egui::Id,
    focus_search: bool,
}

impl BcuApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (command_tx, event_rx) = worker::spawn(cc.egui_ctx.clone());
        let icon_service = IconService::spawn(cc.egui_ctx.clone());
        Self {
            model: AppListModel::default(),
            theme: ThemeSetting::System,
            tab: Tab::Applications,
            command_tx,
            event_rx,
            icons: IconCache::default(),
            icon_service,
            persist: None,
            settings_dirty: false,
            applied_theme: None,
            applied_dark: None,
            scanning: false,
            engine_ready: false,
            warnings: Vec::new(),
            provider_failures: Vec::new(),
            status: None,
            startup: StartupUiState::default(),
            wizard: WizardState::default(),
            note_editor: None,
            search_id: egui::Id::new("bcu-app-search"),
            focus_search: false,
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        for _ in 0..500 {
            let event = match self.event_rx.try_recv() {
                Ok(event) => event,
                Err(_) => break,
            };
            match event {
                GuiEvent::Ready {
                    state,
                    state_path,
                    warnings,
                } => {
                    self.model.filters = state.filters;
                    self.model.sort = state.sort;
                    self.model.load_notes(state.notes);
                    self.theme = state.theme;
                    self.tab = state.last_tab;
                    self.persist = Some(PersistService::spawn(state_path));
                    self.warnings.extend(warnings);
                    self.engine_ready = true;
                    if self.tab == Tab::Startup {
                        self.startup.loading = true;
                        let _ = self.command_tx.send(GuiCommand::LoadStartup);
                    }
                }
                GuiEvent::ScanStarted => {
                    self.scanning = true;
                }
                GuiEvent::AppsLoaded(report) => {
                    let count = report.apps.len();
                    self.provider_failures = report.failures;
                    self.model.set_apps(report.apps);
                    self.icons.clear();
                    self.scanning = false;
                    self.status = Some(StatusMessage {
                        text: format!("Loaded {count} apps"),
                        error: false,
                        at: Instant::now(),
                    });
                }
                GuiEvent::StartupLoading => {
                    self.startup.loading = true;
                }
                GuiEvent::StartupLoaded(listing) => {
                    self.startup.listing = Some(listing);
                    self.startup.loading = false;
                    self.startup.busy = false;
                    self.startup.error = None;
                }
                GuiEvent::StartupFailed(message) => {
                    self.startup.loading = false;
                    self.startup.busy = false;
                    self.startup.error = Some(message);
                }
                GuiEvent::Queue(event) => {
                    if self.wizard.open {
                        self.wizard.apply_event(event);
                    }
                }
                GuiEvent::UninstallFailed(message) => {
                    self.wizard.on_leftover_failure(message);
                }
                GuiEvent::LeftoverScanning => {
                    if self.wizard.open {
                        self.wizard.on_leftover_scanning();
                    }
                }
                GuiEvent::LeftoversReady {
                    candidates,
                    failures,
                } => {
                    if self.wizard.open {
                        self.wizard.on_leftovers(candidates, failures);
                    }
                }
                GuiEvent::CleanupStarted => {
                    self.wizard.cleanup_pending = true;
                }
                GuiEvent::CleanupFinished(report) => {
                    if self.wizard.open {
                        self.wizard.on_cleanup(report);
                    }
                }
                GuiEvent::CleanupFailed(message) => {
                    self.wizard.on_cleanup_failure(message);
                }
                GuiEvent::OperationFailed(message) => {
                    self.set_error(message);
                }
            }
        }
        if self.engine_ready && self.scanning {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn drain_icon_results(&mut self, ctx: &egui::Context) {
        for _ in 0..200 {
            let Ok(result) = self.icon_service.results.try_recv() else {
                break;
            };
            self.icons.handle_result(ctx, result);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.wizard.open || self.note_editor.is_some() || self.startup.delete_target.is_some() {
            return;
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::F)) {
            self.change_tab(Tab::Applications);
            self.focus_search = true;
        }

        if !self.scanning && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F5)) {
            self.scanning = true;
            let _ = self.command_tx.send(GuiCommand::Rescan);
        }

        if !ctx.egui_wants_keyboard_input() && self.tab == Tab::Applications && !self.scanning {
            if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::A)) {
                self.model.select_all_filtered();
            }
            if !self.model.selected.is_empty()
                && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete))
            {
                self.open_uninstall(None);
            }
        }
    }

    fn top_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::top("top-bar").show(root, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Bulk Crap Uninstaller");
                ui.separator();

                let apps = ui.selectable_label(self.tab == Tab::Applications, "Applications");
                if apps.clicked() && !self.wizard.open {
                    self.change_tab(Tab::Applications);
                }
                let startup = ui.selectable_label(self.tab == Tab::Startup, "Startup");
                if startup.clicked() && !self.wizard.open {
                    self.change_tab(Tab::Startup);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let before_theme = self.theme;
                    ui.selectable_value(&mut self.theme, ThemeSetting::Dark, "Dark");
                    ui.selectable_value(&mut self.theme, ThemeSetting::Light, "Light");
                    ui.selectable_value(&mut self.theme, ThemeSetting::System, "System");
                    if before_theme != self.theme {
                        self.settings_dirty = true;
                    }

                    if ui
                        .add_enabled(
                            !self.scanning && !self.wizard.open && self.tab == Tab::Applications,
                            egui::Button::new("Rescan (F5)"),
                        )
                        .clicked()
                    {
                        self.scanning = true;
                        let _ = self.command_tx.send(GuiCommand::Rescan);
                    }
                    if ui
                        .add_enabled(
                            !self.wizard.open
                                && self.tab == Tab::Applications
                                && !self.model.selected.is_empty(),
                            egui::Button::new(format!(
                                "Uninstall selected ({})",
                                self.model.selected.len()
                            )),
                        )
                        .clicked()
                    {
                        self.open_uninstall(None);
                    }
                });
            });
        });
    }

    fn bottom_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("status-bar").show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} shown / {} total",
                    self.model.visible_count(),
                    self.model.apps.len()
                ));
                ui.separator();
                ui.label(format!(
                    "{} selected · {}",
                    self.model.selected_count(),
                    format_size(Some(self.model.selected_size_bytes()))
                ));
                if self.scanning {
                    ui.separator();
                    ui.label("Scanning installed apps…");
                }
                if let Some(status) = &self.status {
                    if status.at.elapsed() < Duration::from_secs(10) {
                        ui.separator();
                        if status.error {
                            ui.colored_label(theme::danger(ui), &status.text);
                        } else {
                            ui.colored_label(theme::success(ui), &status.text);
                        }
                    }
                }
            });
        });
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        if self.wizard.open {
            ui::wizard_ui::show(ui, &mut self.wizard, &self.command_tx);
            return;
        }

        match self.tab {
            Tab::Applications => {
                let filters_changed =
                    ui::toolbar::show(ui, &mut self.model, self.search_id, &mut self.focus_search);
                if filters_changed {
                    self.settings_dirty = true;
                }
                self.show_warnings(ui);
                if !self.engine_ready && self.model.apps.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Starting engine…");
                    });
                    return;
                }
                if self.scanning {
                    ui.add(
                        egui::ProgressBar::new(0.0)
                            .animate(true)
                            .text("Scanning installed apps…"),
                    );
                    ui.add_space(2.0);
                    if self.model.apps.is_empty() {
                        return;
                    }
                }
                if self.model.apps.is_empty() {
                    ui.label("No applications discovered.");
                    return;
                }
                let mut actions = Vec::new();
                ui::table::show(
                    ui,
                    &self.model,
                    &mut self.icons,
                    &self.icon_service.requests,
                    &mut actions,
                );
                let ctx = ui.ctx().clone();
                self.apply_actions(&ctx, actions);
            }
            Tab::Startup => {
                ui::startup::show(ui, &mut self.startup, &self.command_tx);
            }
        }
    }

    fn show_warnings(&self, ui: &mut egui::Ui) {
        let mut warnings: Vec<String> = self.warnings.clone();
        warnings.extend(
            self.provider_failures
                .iter()
                .map(|failure| format!("{}: {}", failure.provider, failure.message)),
        );
        if warnings.is_empty() {
            return;
        }
        egui::CollapsingHeader::new(format!("Warnings ({})", warnings.len()))
            .default_open(false)
            .show(ui, |ui| {
                for warning in warnings {
                    ui.label(warning);
                }
            });
    }

    fn apply_actions(&mut self, ctx: &egui::Context, actions: Vec<RowAction>) {
        for action in actions {
            match action {
                RowAction::ToggleSelection(id) => {
                    self.model.toggle_selection(&id);
                }
                RowAction::SelectOnly(id) => {
                    self.model.select_only(&id);
                }
                RowAction::Sort(key) => {
                    self.model.sort_by(key);
                    self.settings_dirty = true;
                }
                RowAction::EditNote(id) => {
                    if let Some(app) = self.model.app(&id) {
                        let note = self.model.note_for(app).unwrap_or("").to_owned();
                        self.note_editor = Some(NoteEditor {
                            app_id: id,
                            app_name: app.display_name.clone(),
                            text: note,
                        });
                    }
                }
                RowAction::Uninstall(id) => {
                    self.open_uninstall(Some(&id));
                }
                RowAction::OpenInstallDir(id) => {
                    let _ = self
                        .command_tx
                        .send(GuiCommand::OpenInstallDir { app_id: id });
                }
                RowAction::OpenRegedit(id) => {
                    let _ = self.command_tx.send(GuiCommand::OpenRegedit { app_id: id });
                }
                RowAction::CopyCommand(command) => {
                    ctx.copy_text(command.clone());
                    self.status = Some(StatusMessage {
                        text: "Uninstall command copied".into(),
                        error: false,
                        at: Instant::now(),
                    });
                }
            }
        }
    }

    fn open_uninstall(&mut self, app_id: Option<&str>) {
        if self.scanning || self.wizard.open {
            return;
        }
        let apps = if let Some(app_id) = app_id {
            if self.model.selected.contains(app_id) {
                self.model.selected_apps()
            } else {
                self.model.select_only(app_id);
                self.model.selected_apps()
            }
        } else {
            self.model.selected_apps()
        };
        self.wizard.open(apps);
    }

    fn change_tab(&mut self, tab: Tab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.settings_dirty = true;
        if tab == Tab::Startup {
            self.startup.loading = true;
            let _ = self.command_tx.send(GuiCommand::LoadStartup);
        }
    }

    fn set_error(&mut self, text: impl Into<String>) {
        self.status = Some(StatusMessage {
            text: text.into(),
            error: true,
            at: Instant::now(),
        });
    }

    fn snapshot(&self) -> PersistedState {
        PersistedState {
            version: crate::state::settings::STATE_VERSION,
            theme: self.theme,
            filters: self.model.filters.clone(),
            sort: self.model.sort.clone(),
            notes: self.model.notes.clone(),
            last_tab: self.tab,
        }
    }

    fn flush_persist(&mut self) {
        if let Some(error) = self
            .persist
            .as_ref()
            .and_then(|persist| persist.poll_error())
        {
            self.set_error(format!("Could not save settings: {error}"));
        }
        if self.settings_dirty {
            if let Some(persist) = &self.persist {
                persist.save(self.snapshot());
                self.settings_dirty = false;
            }
        }
        if let Some(status) = &self.status {
            if status.at.elapsed() > Duration::from_secs(12) {
                self.status = None;
            }
        }
    }
}

impl eframe::App for BcuApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        self.drain_icon_results(&ctx);
        theme::apply(
            &ctx,
            self.theme,
            &mut self.applied_theme,
            &mut self.applied_dark,
        );
        self.handle_shortcuts(&ctx);
        self.top_bar(ui);
        self.bottom_bar(ui);
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));

        if let Some((app_id, note)) = ui::notes::show(&ctx, &mut self.note_editor) {
            self.model.set_note(&app_id, note);
            self.settings_dirty = true;
            self.status = Some(StatusMessage {
                text: "Custom note saved".into(),
                error: false,
                at: Instant::now(),
            });
        }
        ui::startup::show_delete_confirm(&ctx, &mut self.startup, &self.command_tx);
        self.flush_persist();

        if self.scanning || self.wizard.open || self.startup.loading || self.startup.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}
