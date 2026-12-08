use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use rbu_core::ProviderFailure;

use crate::persist::PersistService;
use crate::state::restart::{self, RestartState, WizardResume};
use crate::state::settings::{PersistedState, Tab, ThemeSetting};
use crate::state::view_model::{format_size, AppListModel};
use crate::state::wizard::WizardState;
use crate::theme;
use crate::ui;
use crate::ui::chrome::WindowAction;
use crate::ui::notes::NoteEditor;
use crate::ui::startup::StartupUiState;
use crate::ui::table::RowAction;
use crate::update::{self, UpdateInfo};
use crate::worker::icons::{IconCache, IconService};
use crate::worker::{self, GuiCommand, GuiEvent};

struct StatusMessage {
    text: String,
    error: bool,
    at: Instant,
}

pub struct RbuApp {
    model: AppListModel,
    theme: ThemeSetting,
    tab: Tab,
    pending_restore: Option<RestartState>,
    command_tx: Sender<GuiCommand>,
    event_rx: Receiver<GuiEvent>,
    icons: IconCache,
    icon_service: IconService,
    update_rx: Receiver<UpdateInfo>,
    update: Option<UpdateInfo>,
    app_icon: egui::TextureHandle,
    persist: Option<PersistService>,
    settings_dirty: bool,
    applied_theme: Option<ThemeSetting>,
    applied_dark: Option<bool>,
    scanning: bool,
    engine_ready: bool,
    elevated: bool,
    warnings: Vec<String>,
    provider_failures: Vec<ProviderFailure>,
    status: Option<StatusMessage>,
    startup: StartupUiState,
    wizard: WizardState,
    note_editor: Option<NoteEditor>,
    search_id: egui::Id,
    focus_search: bool,
}

impl RbuApp {
    pub fn new(cc: &eframe::CreationContext<'_>, restore: Option<RestartState>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let (command_tx, event_rx) = worker::spawn(cc.egui_ctx.clone());
        let icon_service = IconService::spawn(cc.egui_ctx.clone());
        let update_rx = update::spawn_check(cc.egui_ctx.clone());
        let app_icon = {
            let data =
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/rbu-256.png"))
                    .expect("bundled app icon is a valid PNG");
            cc.egui_ctx.load_texture(
                "app-icon",
                egui::ColorImage::from_rgba_unmultiplied(
                    [data.width as usize, data.height as usize],
                    &data.rgba,
                ),
                egui::TextureOptions::LINEAR,
            )
        };
        Self {
            model: AppListModel::default(),
            theme: ThemeSetting::System,
            tab: Tab::Applications,
            pending_restore: restore,
            command_tx,
            event_rx,
            icons: IconCache::default(),
            icon_service,
            update_rx,
            update: None,
            app_icon,
            persist: None,
            settings_dirty: false,
            applied_theme: None,
            applied_dark: None,
            scanning: false,
            engine_ready: false,
            elevated: false,
            warnings: Vec::new(),
            provider_failures: Vec::new(),
            status: None,
            startup: StartupUiState::default(),
            wizard: WizardState::default(),
            note_editor: None,
            search_id: egui::Id::new("rbu-app-search"),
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
                    elevated,
                } => {
                    self.model.filters = state.filters;
                    self.model.sort = state.sort;
                    self.model.load_notes(state.notes);
                    self.theme = state.theme;
                    self.tab = state.last_tab;
                    self.persist = Some(PersistService::spawn(state_path));
                    self.warnings.extend(warnings);
                    self.elevated = elevated;
                    self.engine_ready = true;
                    if let Some(restore) = &self.pending_restore {
                        restart::apply_pre_scan(
                            restore,
                            &mut self.tab,
                            &mut self.theme,
                            &mut self.model,
                        );
                        // Push the overlaid theme into the context now; the frame's
                        // regular apply call is a no-op once these are set.
                        theme::apply(
                            ctx,
                            self.theme,
                            &mut self.applied_theme,
                            &mut self.applied_dark,
                        );
                    }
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
                    restart::apply_after_scan(
                        &mut self.model,
                        &mut self.wizard,
                        &mut self.pending_restore,
                    );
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
                    self.wizard.on_leftover_scanning();
                }
                GuiEvent::LeftoversReady {
                    candidates,
                    failures,
                } => {
                    self.wizard.on_leftovers(candidates, failures);
                }
                GuiEvent::CleanupStarted => {
                    self.wizard.cleanup_pending = true;
                }
                GuiEvent::CleanupFinished(report) => {
                    self.wizard.on_cleanup(report);
                }
                GuiEvent::CleanupFailed(message) => {
                    self.wizard.on_cleanup_failure(message);
                }
                GuiEvent::OperationFailed(message) => {
                    self.set_error(message);
                }
                GuiEvent::ElevationStarted => {
                    self.flush_persist();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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
        if self.wizard.open
            || self.wizard.consent.is_some()
            || self.note_editor.is_some()
            || self.startup.delete_target.is_some()
        {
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
        let tokens = *theme::tokens(root);
        let maximized = root
            .ctx()
            .input(|i| i.viewport().maximized.unwrap_or(false));
        let frame = egui::Frame::new()
            .fill(tokens.surface)
            .inner_margin(egui::Margin {
                left: 10,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .stroke(egui::Stroke::new(1.0, tokens.divider));
        egui::Panel::top("top-bar")
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                ui.set_height(ui::chrome::BAR_HEIGHT);
                let drag = ui.interact(
                    ui.max_rect(),
                    egui::Id::new("titlebar-drag"),
                    // Non-focusable click+drag: keeps the bar draggable without
                    // inserting an invisible Tab stop before the real controls.
                    egui::Sense::CLICK | egui::Sense::DRAG,
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Image::new(&self.app_icon).fit_to_exact_size(egui::vec2(22.0, 22.0)),
                    );
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(theme::semibold("RBU - Rust Bulk Uninstaller", 14.0))
                            .selectable(false),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("v{}", update::current_version()))
                                .font(egui::FontId::monospace(11.5))
                                .color(tokens.text_faint),
                        )
                        .selectable(false),
                    );
                    ui.add_space(10.0);
                    let (rule, _) =
                        ui.allocate_exact_size(egui::vec2(1.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(rule, 0.0, tokens.divider);
                    ui.add_space(10.0);

                    let apps = ui::nav_tab(
                        ui,
                        self.tab == Tab::Applications,
                        "Applications",
                        "Manage installed applications",
                    );
                    if apps.clicked() && !self.wizard.open {
                        self.change_tab(Tab::Applications);
                    }
                    ui.add_space(2.0);
                    let startup = ui::nav_tab(
                        ui,
                        self.tab == Tab::Startup,
                        "Startup",
                        "Manage startup entries",
                    );
                    if startup.clicked() && !self.wizard.open {
                        self.change_tab(Tab::Startup);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(action) = ui::chrome::window_controls(ui, maximized) {
                            let command = match action {
                                WindowAction::Minimize => egui::ViewportCommand::Minimized(true),
                                WindowAction::ToggleMaximize => {
                                    egui::ViewportCommand::Maximized(!maximized)
                                }
                                WindowAction::Close => egui::ViewportCommand::Close,
                            };
                            ui.ctx().send_viewport_cmd(command);
                        }
                        ui.add_space(2.0);

                        if let Some(update) = &self.update {
                            ui.add_space(8.0);
                            let pill = ui
                                .scope(|ui| {
                                    let widgets = &mut ui.style_mut().visuals.widgets;
                                    widgets.noninteractive.weak_bg_fill = tokens.accent_soft;
                                    widgets.inactive.weak_bg_fill = tokens.accent_soft;
                                    widgets.hovered.weak_bg_fill = tokens.accent_tint;
                                    widgets.active.weak_bg_fill = tokens.accent_tint;
                                    for state in [
                                        &mut widgets.noninteractive,
                                        &mut widgets.inactive,
                                        &mut widgets.hovered,
                                        &mut widgets.active,
                                    ] {
                                        state.bg_stroke = egui::Stroke::NONE;
                                    }
                                    ui.add(
                                        egui::Button::new(
                                            theme::semibold(
                                                format!("Update v{}", update.latest),
                                                11.5,
                                            )
                                            .color(tokens.accent_text),
                                        )
                                        .corner_radius(egui::CornerRadius::same(9))
                                        .min_size(egui::vec2(0.0, 22.0)),
                                    )
                                })
                                .inner;
                            let tip = format!(
                                "Update available: v{} → v{} (opens GitHub Releases)",
                                update::current_version(),
                                update.latest
                            );
                            if pill.on_hover_text(tip).clicked() {
                                update::open_release(ui.ctx(), &update.html_url);
                            }
                        }

                        let count = self.model.selected.len();
                        let can_uninstall =
                            !self.wizard.open && self.tab == Tab::Applications && count > 0;
                        let label = if count > 0 {
                            format!("Uninstall selected ({count})")
                        } else {
                            "Uninstall selected".to_owned()
                        };
                        let tip = if count > 0 {
                            format!("Review and uninstall {count} selected apps")
                        } else {
                            "Select apps to uninstall".to_owned()
                        };
                        let uninstall = ui
                            .add_enabled_ui(can_uninstall, |ui| ui::primary_button(ui, label))
                            .inner;
                        if uninstall.on_hover_text(tip).clicked() {
                            self.open_uninstall(None);
                        }

                        let can_rescan =
                            !self.scanning && !self.wizard.open && self.tab == Tab::Applications;
                        let rescan_label = if self.scanning {
                            "Scanning…"
                        } else {
                            "Rescan"
                        };
                        let rescan_tip = if self.scanning {
                            "Scanning installed applications…"
                        } else {
                            "Rescan installed applications (F5)"
                        };
                        let rescan = ui
                            .add_enabled_ui(can_rescan, |ui| ui::ghost_button(ui, rescan_label))
                            .inner;
                        if rescan.on_hover_text(rescan_tip).clicked() {
                            self.scanning = true;
                            let _ = self.command_tx.send(GuiCommand::Rescan);
                        }

                        ui.add_space(8.0);
                        let before_theme = self.theme;
                        let theme_text = match self.theme {
                            ThemeSetting::System => "System",
                            ThemeSetting::Light => "Light",
                            ThemeSetting::Dark => "Dark",
                        };
                        let theme_response = ui
                            .scope(|ui| {
                                let widgets = &mut ui.style_mut().visuals.widgets;
                                widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
                                widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                                widgets.hovered.weak_bg_fill = tokens.overlay_hover;
                                widgets.active.weak_bg_fill = tokens.overlay_pressed;
                                for state in [
                                    &mut widgets.noninteractive,
                                    &mut widgets.inactive,
                                    &mut widgets.hovered,
                                    &mut widgets.active,
                                ] {
                                    state.bg_stroke = egui::Stroke::NONE;
                                }
                                egui::ComboBox::from_id_salt("theme-select")
                                    .selected_text(
                                        egui::RichText::new(theme_text)
                                            .size(12.0)
                                            .color(tokens.text_muted),
                                    )
                                    .width(82.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut self.theme,
                                            ThemeSetting::System,
                                            "System",
                                        );
                                        ui.selectable_value(
                                            &mut self.theme,
                                            ThemeSetting::Light,
                                            "Light",
                                        );
                                        ui.selectable_value(
                                            &mut self.theme,
                                            ThemeSetting::Dark,
                                            "Dark",
                                        );
                                    })
                                    .response
                            })
                            .inner;
                        theme_response.on_hover_text("Theme");
                        if before_theme != self.theme {
                            self.settings_dirty = true;
                        }

                        ui.add_space(8.0);
                        if self.elevated {
                            ui::badge(
                                ui,
                                "Administrator",
                                ui::Tone::Success,
                                "Running with administrator rights",
                            );
                        } else {
                            let can_elevate = !self.wizard.open && !self.scanning;
                            let elevate = ui
                                .add_enabled_ui(can_elevate, |ui| {
                                    ui::ghost_button(ui, "Restart as admin")
                                })
                                .inner;
                            if elevate
                                .on_hover_text(
                                    "Restart with administrator rights for machine-wide apps",
                                )
                                .clicked()
                            {
                                self.restart_elevated();
                            }
                        }
                    });
                });
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
            });
    }

    fn bottom_bar(&mut self, root: &mut egui::Ui) {
        let tokens = *theme::tokens(root);
        let frame = egui::Frame::new()
            .fill(tokens.sunken)
            .inner_margin(egui::Margin::symmetric(12, 4))
            .stroke(egui::Stroke::new(1.0, tokens.divider));
        egui::Panel::bottom("status-bar")
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                ui.set_min_height(18.0);
                ui.horizontal(|ui| {
                    let summary = match self.tab {
                        Tab::Applications => format!(
                            "{} shown / {} total",
                            self.model.visible_count(),
                            self.model.apps.len()
                        ),
                        Tab::Startup => match &self.startup.listing {
                            Some(listing) => format!(
                                "{} enabled · {} startup items",
                                listing.entries.iter().filter(|entry| entry.enabled).count(),
                                listing.entries.len()
                            ),
                            None => "Loading startup entries…".to_owned(),
                        },
                    };
                    ui.label(
                        egui::RichText::new(summary)
                            .size(11.0)
                            .color(tokens.text_muted),
                    );
                    let selected = if self.tab == Tab::Applications {
                        self.model.selected_count()
                    } else {
                        0
                    };
                    if selected > 0 {
                        ui.label(egui::RichText::new("·").size(11.0).color(tokens.text_faint));
                        ui.label(
                            egui::RichText::new(format!(
                                "{} selected · {}",
                                selected,
                                format_size(Some(self.model.selected_size_bytes()))
                            ))
                            .size(11.0)
                            .color(tokens.text_muted),
                        );
                    }
                    if self.scanning {
                        ui.add(egui::Spinner::new().size(12.0));
                        ui.label(
                            egui::RichText::new("Scanning installed apps…")
                                .size(11.0)
                                .color(tokens.accent_text),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("F5 rescan  ·  Ctrl+F search")
                                .size(11.0)
                                .color(tokens.text_faint),
                        );
                        if let Some(status) = &self.status {
                            if status.at.elapsed() < Duration::from_secs(10) {
                                let color = if status.error {
                                    tokens.danger
                                } else {
                                    tokens.success
                                };
                                ui.label(egui::RichText::new("●").size(8.0).color(color));
                                let label = egui::Label::new(
                                    egui::RichText::new(&status.text).size(11.0).color(color),
                                )
                                .truncate();
                                ui.add(label).on_hover_text(&status.text);
                            }
                        }
                    });
                });
            });
    }

    fn empty_state(ui: &mut egui::Ui, title: &str, body: &str, action: &str) -> bool {
        let tokens = *theme::tokens(ui);
        let mut clicked = false;
        egui::Frame::new()
            .fill(tokens.surface)
            .stroke(egui::Stroke::new(1.0, tokens.border.gamma_multiply(0.65)))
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

    fn central(&mut self, ui: &mut egui::Ui) {
        if self.wizard.open {
            if ui::wizard_ui::show(ui, &mut self.wizard, &self.command_tx, self.elevated) {
                self.restart_elevated();
            }
            return;
        }

        match self.tab {
            Tab::Applications => {
                let tokens = *theme::tokens(ui);
                let filters_changed =
                    ui::toolbar::show(ui, &mut self.model, self.search_id, &mut self.focus_search);
                if filters_changed {
                    self.settings_dirty = true;
                }
                ui.add_space(6.0);
                self.show_warnings(ui);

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
                if self.model.focused_app().is_some() {
                    let inspector_width = 280.0;
                    let height = ui.available_height();
                    ui.horizontal_top(|ui| {
                        let table_width = (ui.available_width() - inspector_width - 8.0).max(320.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(table_width, height),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui::table::show(
                                    ui,
                                    &self.model,
                                    &mut self.icons,
                                    &self.icon_service.requests,
                                    &mut actions,
                                );
                            },
                        );
                        ui.add_space(8.0);
                        let frame = egui::Frame::new()
                            .fill(tokens.surface)
                            .inner_margin(egui::Margin::same(12));
                        let panel = frame.show(ui, |ui| {
                            ui.set_width(inspector_width - 24.0);
                            if let Some(app) = self.model.focused_app() {
                                ui::inspector::show(
                                    ui,
                                    app,
                                    &self.model,
                                    &mut self.icons,
                                    &self.icon_service.requests,
                                    &mut actions,
                                );
                            }
                        });
                        ui.painter().vline(
                            panel.response.rect.left(),
                            panel.response.rect.y_range(),
                            egui::Stroke::new(1.0, tokens.border),
                        );
                    });
                } else {
                    ui::table::show(
                        ui,
                        &self.model,
                        &mut self.icons,
                        &self.icon_service.requests,
                        &mut actions,
                    );
                }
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
        let tokens = *theme::tokens(ui);
        egui::Frame::new()
            .fill(tokens.warning_soft)
            .stroke(egui::Stroke::new(1.0, tokens.warning.gamma_multiply(0.45)))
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

    fn apply_actions(&mut self, ctx: &egui::Context, actions: Vec<RowAction>) {
        for action in actions {
            match action {
                RowAction::ToggleSelection(id) => {
                    self.model.toggle_selection(&id);
                }
                RowAction::Focus(id) => {
                    self.model.focus(&id);
                }
                RowAction::ClearFocus => {
                    self.model.focused = None;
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
                            focus_pending: true,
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

    fn restart_elevated(&mut self) {
        self.flush_persist();
        let state = RestartState {
            tab: self.tab,
            search: self.model.search.clone(),
            filters: self.model.filters.clone(),
            sort: self.model.sort.clone(),
            theme: self.theme,
            selected: self.model.selected.iter().cloned().collect(),
            focused: self.model.focused.clone(),
            wizard: self.wizard.open.then(|| WizardResume {
                app_ids: self.wizard.apps.iter().map(|app| app.id.clone()).collect(),
                step: self.wizard.step,
                options: self.wizard.options,
            }),
        };
        if self
            .command_tx
            .send(GuiCommand::RestartElevated { state })
            .is_err()
        {
            self.set_error("The engine worker is not running");
        }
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

impl eframe::App for RbuApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);
        self.drain_icon_results(&ctx);
        while let Ok(info) = self.update_rx.try_recv() {
            self.update = Some(info);
        }
        theme::apply(
            &ctx,
            self.theme,
            &mut self.applied_theme,
            &mut self.applied_dark,
        );
        self.handle_shortcuts(&ctx);
        ui::chrome::resize_edges(&ctx);
        self.top_bar(ui);
        self.bottom_bar(ui);
        let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(tokens.canvas)
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ui, |ui| self.central(ui));

        if self.wizard.should_rescan() {
            self.wizard.did_modify_apps = false;
            if !self.scanning {
                self.scanning = true;
                let _ = self.command_tx.send(GuiCommand::Rescan);
            }
        }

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
