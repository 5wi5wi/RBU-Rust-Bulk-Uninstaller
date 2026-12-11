use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use rbu_core::ProviderFailure;

use crate::persist::PersistService;
use crate::state::dead_registry::{DeadRegistryState, DeadRegistryTarget};
use crate::state::history::{
    now_seconds, RemovalOutcome, UninstallHistory, UninstallHistoryEntry, HISTORY_FILE,
};
use crate::state::restart::{self, RestartState, WizardResume};
use crate::state::settings::{PersistedState, Tab, ThemeSetting, TreemapScale, WindowPlacement};
use crate::state::sort::source_label;
use crate::state::tools::ToolsState;
use crate::state::view_model::{format_size, AppListModel};
use crate::state::wizard::WizardState;
use crate::theme;
use crate::ui;
use crate::ui::chrome::WindowAction;
use crate::ui::history::HistoryUiState;
use crate::ui::notes::NoteEditor;
use crate::ui::startup::StartupUiState;
use crate::ui::table::{RowAction, ScrollRequest};
use crate::ui::update::UpdateUiState;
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
    update_ui: UpdateUiState,
    app_icon: egui::TextureHandle,
    persist: Option<PersistService>,
    /// Completed removals, loaded beside `gui-state.json` once the worker reports its path.
    history: Option<UninstallHistory>,
    history_ui: HistoryUiState,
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
    tools: ToolsState,
    dead_registry: DeadRegistryState,
    apps_loaded: bool,
    note_editor: Option<NoteEditor>,
    search_id: egui::Id,
    focus_search: bool,
    show_treemap: bool,
    treemap_scale: TreemapScale,
    treemap_hide_games: bool,
    treemap: ui::treemap::TreemapCache,
    /// One-shot request to scroll the table to this app id.
    scroll_to_focused: Option<ScrollRequest>,
    /// Last reported window rectangle; `maximized` mirrors the live state while the
    /// coordinates keep the last non-maximized geometry.
    window: Option<WindowPlacement>,
    /// When the live rectangle last changed, so saves stay debounced.
    window_dirty_at: Option<Instant>,
}

impl RbuApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        restore: Option<RestartState>,
        window: Option<WindowPlacement>,
    ) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let (command_tx, event_rx) = worker::spawn(cc.egui_ctx.clone());
        let icon_service = IconService::spawn(cc.egui_ctx.clone());
        let update_rx = update::spawn_check(cc.egui_ctx.clone());
        let app_icon = {
            let data =
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/rbu-64.png"))
                    .expect("bundled UI icon is a valid PNG");
            cc.egui_ctx.load_texture(
                "app-icon",
                egui::ColorImage::from_rgba_unmultiplied(
                    [data.width as usize, data.height as usize],
                    &data.rgba,
                ),
                egui::TextureOptions {
                    wrap_mode: egui::TextureWrapMode::ClampToEdge,
                    mipmap_mode: Some(egui::TextureFilter::Linear),
                    ..egui::TextureOptions::LINEAR
                },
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
            update_ui: UpdateUiState::default(),
            app_icon,
            persist: None,
            history: None,
            history_ui: HistoryUiState::default(),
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
            tools: ToolsState::default(),
            dead_registry: DeadRegistryState::default(),
            apps_loaded: false,
            note_editor: None,
            search_id: egui::Id::new("rbu-app-search"),
            focus_search: false,
            show_treemap: true,
            treemap_scale: TreemapScale::default(),
            treemap_hide_games: false,
            treemap: ui::treemap::TreemapCache::default(),
            scroll_to_focused: None,
            window,
            window_dirty_at: None,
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
                    self.show_treemap = state.show_treemap;
                    self.treemap_scale = state.treemap_scale;
                    self.treemap_hide_games = state.treemap_hide_games;
                    self.model.show_hidden = self.tab == Tab::Hidden;
                    self.model.set_hidden(state.hidden_app_ids);
                    let history = UninstallHistory::load(state_path.with_file_name(HISTORY_FILE));
                    if let Some(warning) = history.warning() {
                        self.warnings.push(warning.to_owned());
                    }
                    self.history = Some(history);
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
                    self.apps_loaded = true;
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
                GuiEvent::DeadRegistryReady(ids) => {
                    self.model.set_dead_registry(ids);
                }
                GuiEvent::UninstallerPaths(paths) => {
                    self.model.set_uninstaller_paths(paths);
                }
                GuiEvent::SignatureVerified { app_id, status } => {
                    let name = self
                        .model
                        .app(&app_id)
                        .map(|app| app.display_name.clone())
                        .unwrap_or_else(|| app_id.clone());
                    if self.model.set_certificate_status(&app_id, status) {
                        self.set_status(format!(
                            "{name}: {}",
                            crate::state::view_model::certificate_label(status)
                        ));
                    }
                }
                GuiEvent::UninstallerDigest { digest, .. } => {
                    ctx.copy_text(digest);
                    self.set_status("Copied the uninstaller SHA-256 to the clipboard");
                }
                GuiEvent::DeadRegistryEntriesRemoved(results) => {
                    let removed = results
                        .iter()
                        .filter(|result| result.error.is_none())
                        .count();
                    self.record_dead_registry_history(&results);
                    self.dead_registry.on_removed(results);
                    if removed > 0 {
                        self.status = Some(StatusMessage {
                            text: format!("Removed {removed} dead registry entries"),
                            error: false,
                            at: Instant::now(),
                        });
                    }
                }
                GuiEvent::StartupLoading => {
                    self.startup.loading = true;
                }
                GuiEvent::StartupLoaded(listing) => {
                    self.startup.set_listing(listing);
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
                GuiEvent::ProgramFilesReady(report) => {
                    self.tools.program_files.on_ready(report);
                }
                GuiEvent::ProgramFilesFailed(message) => {
                    self.tools.program_files.on_failed(message);
                }
                GuiEvent::ProgramFilesDeleted { deletions, report } => {
                    self.tools.program_files.on_deleted(deletions, report);
                }
                GuiEvent::RestorePointFinished(result) => {
                    self.tools.restore.on_finished(result);
                }
                GuiEvent::OperationFailed(message) => {
                    if self.dead_registry.busy {
                        self.dead_registry.on_failed(message.clone());
                    }
                    self.set_error(message);
                }
                GuiEvent::ElevationStarted => {
                    self.flush_persist(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                GuiEvent::UpdateDownloadProgress {
                    downloaded_bytes,
                    total_bytes,
                } => {
                    self.update_ui.on_progress(downloaded_bytes, total_bytes);
                }
                GuiEvent::UpdateReady { prepared } => {
                    // A cancelled download can still finish its last chunk; never
                    // apply an update the user backed out of.
                    if self.update_ui.on_ready() {
                        let _ = self.command_tx.send(GuiCommand::ApplyPreparedUpdate);
                        tracing::info!(version = %prepared.plan.version, "update verified");
                    }
                }
                GuiEvent::UpdateFailed(message) => {
                    self.update_ui.on_failed(message);
                }
                GuiEvent::UpdateApplied => {
                    // The updater owns the binaries now; exit before it replaces them.
                    self.flush_persist(true);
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

    /// A modal, wizard, or confirmation dialog owns the keyboard.
    fn modal_open(&self) -> bool {
        self.wizard.open
            || self.wizard.consent.is_some()
            || self.note_editor.is_some()
            || self.startup.delete_target.is_some()
            || self.dead_registry.open
            || self.update_ui.open
            || self.history_ui.open
    }

    /// Whether the table may act on keys this frame.
    ///
    /// See [`crate::state::table_nav::table_keys_available`]: no modal/wizard or
    /// popup, and no widget owning the keyboard (search field, note editor, a
    /// Tab-focused control).
    fn table_keys_available(&self, ctx: &egui::Context) -> bool {
        crate::state::table_nav::table_keys_available(ctx, self.modal_open())
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.modal_open() {
            return;
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::F)) {
            // Ctrl+F searches the tab in front of the user.
            if self.tab == Tab::Startup {
                self.startup.focus_search = true;
            } else {
                self.change_tab(Tab::Applications);
                self.focus_search = true;
            }
        }

        if !self.scanning && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F5)) {
            self.scanning = true;
            let _ = self.command_tx.send(GuiCommand::Rescan);
        }

        if !self.table_keys_available(ctx) {
            return;
        }
        self.table_keys(ctx);
    }

    /// Row navigation and selection for the table in front of the user.
    ///
    /// `Up`/`Down` step the visible rows and request a one-shot minimum scroll;
    /// `Space` toggles the focused checkbox; `Ctrl+A` and `Delete` keep their
    /// existing meaning. Startup only takes the arrows: its enable/disable toggle
    /// stays click-only so a stray keypress never changes what starts with Windows.
    fn table_keys(&mut self, ctx: &egui::Context) {
        match self.tab {
            Tab::Startup => {
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                    let _ = self.startup.step_focus(1);
                }
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                    let _ = self.startup.step_focus(-1);
                }
            }
            Tab::Applications | Tab::Hidden => {
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                    if let Some(id) = self.model.step_focus(1) {
                        // `None` alignment: only scroll a row that is off screen, so
                        // a keyboard walk never re-centers the table.
                        self.scroll_to_focused = Some(ScrollRequest::minimal(id));
                    }
                }
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                    if let Some(id) = self.model.step_focus(-1) {
                        self.scroll_to_focused = Some(ScrollRequest::minimal(id));
                    }
                }
                if let Some(id) = self.model.focused.clone() {
                    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space)) {
                        self.model.toggle_selection(&id);
                    }
                }
                // Selecting all and opening the wizard stay Applications-only: the
                // Hidden tab is a management view and never offers an uninstall.
                if self.tab != Tab::Applications || self.scanning {
                    return;
                }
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
    }

    fn top_bar(&mut self, root: &mut egui::Ui) {
        let tokens = *theme::tokens(root);
        let maximized = root
            .ctx()
            .input(|i| i.viewport().maximized.unwrap_or(false));
        let frame = egui::Frame::new()
            .fill(tokens.canvas)
            .inner_margin(egui::Margin {
                left: 12,
                right: 0,
                top: 0,
                bottom: 0,
            });
        egui::Panel::top("top-bar")
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                let rect = ui.max_rect();
                // Opaque hairline: the title bar owns its separation, not the frame stroke.
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 0.5,
                    egui::Stroke::new(1.0, tokens.border),
                );
                let drag = ui.interact(
                    rect,
                    egui::Id::new("titlebar-drag"),
                    // Non-focusable click+drag: keeps the bar draggable without
                    // inserting an invisible Tab stop before the real controls.
                    egui::Sense::CLICK | egui::Sense::DRAG,
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), ui::chrome::BAR_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let density = top_bar_density(ui.available_width());
                        let compact = density != TopBarDensity::Full;
                        ui.add(
                            egui::Image::new(&self.app_icon)
                                .fit_to_exact_size(egui::vec2(20.0, 20.0)),
                        );
                        ui.add_space(8.0);
                        let brand = ui
                            .add(egui::Label::new(theme::semibold("RBU", 13.5)).selectable(false));
                        if density == TopBarDensity::Tight {
                            brand.on_hover_text("Rust Bulk Uninstaller");
                        }
                        if density != TopBarDensity::Tight {
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("Rust Bulk Uninstaller")
                                        .size(12.0)
                                        .color(tokens.text_muted),
                                )
                                .selectable(false),
                            );
                        }
                        if density == TopBarDensity::Full {
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("v{}", update::current_version()))
                                        .font(egui::FontId::monospace(11.0))
                                        .color(tokens.text_faint),
                                )
                                .selectable(false),
                            );
                        }
                        ui.add_space(10.0);
                        let (rule, _) =
                            ui.allocate_exact_size(egui::vec2(1.0, 16.0), egui::Sense::hover());
                        ui.painter().rect_filled(rule, 0.0, tokens.border);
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
                        ui.add_space(2.0);
                        let hidden_count = self.model.hidden_count();
                        let hidden_label = if hidden_count > 0 {
                            format!("Hidden · {hidden_count}")
                        } else {
                            "Hidden".to_owned()
                        };
                        let hidden = ui::nav_tab(
                            ui,
                            self.tab == Tab::Hidden,
                            &hidden_label,
                            "Apps you hid from the main list",
                        );
                        if hidden.clicked() && !self.wizard.open {
                            self.change_tab(Tab::Hidden);
                        }
                        ui.add_space(6.0);
                        ui::tools::menu(
                            ui,
                            &mut self.tools,
                            &mut self.history_ui,
                            &self.command_tx,
                            self.wizard.open,
                            self.apps_loaded && !self.scanning,
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(action) = ui::chrome::window_controls(ui, maximized) {
                                let command = match action {
                                    WindowAction::Minimize => {
                                        egui::ViewportCommand::Minimized(true)
                                    }
                                    WindowAction::ToggleMaximize => {
                                        egui::ViewportCommand::Maximized(!maximized)
                                    }
                                    WindowAction::Close => egui::ViewportCommand::Close,
                                };
                                ui.ctx().send_viewport_cmd(command);
                            }
                            ui.add_space(2.0);

                            if let Some(update) = &self.update {
                                ui.add_space(if compact { 6.0 } else { 8.0 });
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
                                            state.bg_stroke =
                                                egui::Stroke::new(1.0, tokens.accent_border);
                                            state.corner_radius = egui::CornerRadius::same(9);
                                        }
                                        let label = if compact {
                                            "Update".to_owned()
                                        } else {
                                            format!("Update v{}", update.latest)
                                        };
                                        ui.add(
                                            egui::Button::new(
                                                theme::semibold(label, 11.5)
                                                    .color(tokens.accent_text),
                                            )
                                            .corner_radius(egui::CornerRadius::same(9))
                                            .min_size(egui::vec2(0.0, 22.0)),
                                        )
                                    })
                                    .inner;
                                let tip = format!(
                                    "Update available: v{} → v{} (opens the update window)",
                                    update::current_version(),
                                    update.latest
                                );
                                if pill.on_hover_text(tip).clicked() {
                                    let info = update.clone();
                                    self.update_ui.begin(info);
                                }
                            }

                            ui.add_space(if compact { 6.0 } else { 8.0 });
                            self.theme_menu(ui);
                            ui.add_space(if compact { 6.0 } else { 8.0 });
                            if self.elevated {
                                self.administrator_pill(ui);
                            } else {
                                let can_elevate = !self.wizard.open && !self.scanning;
                                let label = if compact {
                                    "Elevate"
                                } else {
                                    "Restart as admin"
                                };
                                let elevate = ui
                                    .add_enabled_ui(can_elevate, |ui| admin_button(ui, label))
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
                    },
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
            });
    }

    /// Compact ghost theme trigger: painted glyph + name + chevron, no combo box.
    fn theme_menu(&mut self, ui: &mut egui::Ui) {
        let tokens = *theme::tokens(ui);
        let name = match self.theme {
            ThemeSetting::System => "System",
            ThemeSetting::Light => "Light",
            ThemeSetting::Dark => "Dark",
        };
        let font = egui::FontId::proportional(12.0);
        let galley = ui
            .painter()
            .layout_no_wrap(name.to_owned(), font, tokens.text_muted);
        let glyph = 14.0;
        let width = 8.0 + glyph + 6.0 + galley.size().x + 6.0 + 6.0 + 8.0;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
        let hovered = response.hovered();
        if hovered || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius::same(6),
                if response.is_pointer_button_down_on() {
                    tokens.overlay_pressed
                } else {
                    tokens.overlay_hover
                },
            );
        }
        let center_y = rect.center().y;
        paint_theme_glyph(
            ui,
            egui::pos2(rect.left() + 8.0 + glyph / 2.0, center_y),
            self.theme,
        );
        ui.painter().galley(
            egui::pos2(
                rect.left() + 8.0 + glyph + 6.0,
                center_y - galley.size().y / 2.0,
            ),
            galley,
            tokens.text_muted,
        );
        let chevron_x = rect.right() - 8.0 - 3.0;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(chevron_x - 3.0, center_y - 1.5),
                egui::pos2(chevron_x + 3.0, center_y - 1.5),
                egui::pos2(chevron_x, center_y + 1.5),
            ],
            tokens.text_faint,
            egui::Stroke::NONE,
        ));
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                egui::CornerRadius::same(5),
                egui::Stroke::new(1.5, tokens.focus),
                egui::StrokeKind::Inside,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("Theme: {name}"))
        });
        let before = self.theme;
        egui::Popup::menu(&response).show(|ui| {
            ui.set_min_width(150.0);
            ui.selectable_value(&mut self.theme, ThemeSetting::System, "System");
            ui.selectable_value(&mut self.theme, ThemeSetting::Light, "Light");
            ui.selectable_value(&mut self.theme, ThemeSetting::Dark, "Dark");
        });
        if before != self.theme {
            self.settings_dirty = true;
        }
        response.on_hover_text("Theme");
    }

    /// Elevated state as a quiet success pill, never a full-height bar block.
    fn administrator_pill(&self, ui: &mut egui::Ui) {
        let tokens = *theme::tokens(ui);
        let font = egui::FontId::new(11.5, theme::semibold_family());
        let galley =
            ui.painter()
                .layout_no_wrap("Administrator".to_owned(), font.clone(), tokens.success);
        let dot = 6.0;
        let width = 9.0 + dot + 6.0 + galley.size().x + 9.0;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::hover());
        let radius = egui::CornerRadius::same(11);
        ui.painter().rect_filled(rect, radius, tokens.success_soft);
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, tokens.success_border),
            egui::StrokeKind::Inside,
        );
        let center_y = rect.center().y;
        ui.painter().circle_filled(
            egui::pos2(rect.left() + 9.0 + dot / 2.0, center_y),
            dot / 2.0,
            tokens.success,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 9.0 + dot + 6.0, center_y),
            egui::Align2::LEFT_CENTER,
            "Administrator",
            font,
            tokens.success,
        );
        response.on_hover_text("Running with administrator rights");
    }
    fn bottom_bar(&mut self, root: &mut egui::Ui) {
        let tokens = *theme::tokens(root);
        let frame = egui::Frame::new()
            .fill(tokens.sunken)
            .inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 0,
                bottom: 4,
            });
        egui::Panel::bottom("status-bar")
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                let rect = ui.max_rect();
                // The top edge carries the hairline; the 4px inset moves inside.
                ui.painter().hline(
                    rect.x_range(),
                    rect.top() + 0.5,
                    egui::Stroke::new(1.0, tokens.border),
                );
                ui.add_space(4.0);
                ui.set_min_height(18.0);
                ui.horizontal(|ui| {
                    let summary = match self.tab {
                        Tab::Applications => format!(
                            "{} shown / {} total",
                            self.model.visible_count(),
                            self.model.apps.len()
                        ),
                        Tab::Startup => match self.startup.listing.as_ref() {
                            None => "Loading startup entries…".to_owned(),
                            Some(listing) => {
                                let enabled =
                                    listing.entries.iter().filter(|entry| entry.enabled).count();
                                let total = listing.entries.len();
                                let filtered = !self.startup.query.is_empty()
                                    || self.startup.filters.active_count() > 0;
                                let shown = self.startup.row_count();
                                startup_summary(shown, total, enabled, filtered)
                            }
                        },
                        Tab::Hidden => format!(
                            "{} hidden · {} shown",
                            self.model.hidden_count(),
                            self.model.visible_count()
                        ),
                    };
                    ui.label(
                        egui::RichText::new(summary)
                            .size(11.0)
                            .color(tokens.text_muted),
                    );
                    let selected = if matches!(self.tab, Tab::Applications | Tab::Hidden) {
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

    fn central(&mut self, ui: &mut egui::Ui) {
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
                ui::startup::show(
                    ui,
                    &mut self.startup,
                    &self.command_tx,
                    self.elevated,
                    &mut actions,
                );
                for action in actions {
                    match action {
                        ui::startup::StartupAction::Copy { label, text } => {
                            ui.ctx().copy_text(text);
                            self.set_status(format!("Copied {label} to clipboard"));
                        }
                        ui::startup::StartupAction::OpenLocation { command } => {
                            let _ = self
                                .command_tx
                                .send(GuiCommand::OpenStartupLocation { command });
                        }
                    }
                }
            }
        }
    }

    /// Search bar, warnings, empty states, and the virtualized table shared by the
    /// Applications and Hidden views.
    fn app_table(&mut self, ui: &mut egui::Ui) {
        let tokens = *theme::tokens(ui);
        let selected = self.model.selected_count();
        let toolbar = ui::toolbar::show(
            ui,
            &mut self.model,
            self.search_id,
            &mut self.focus_search,
            ui::toolbar::CommandBar {
                scanning: self.scanning,
                selected,
                actions: self.tab == Tab::Applications,
            },
        );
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
    fn hidden_header(&mut self, ui: &mut egui::Ui) {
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

    fn apply_actions(&mut self, ctx: &egui::Context, actions: Vec<RowAction>) {
        for action in actions {
            match action {
                RowAction::ToggleSelection { id, extend } => {
                    if extend {
                        // A Shift+Click on the row is still a row click: it takes the
                        // keyboard back from the search field.
                        ctx.memory_mut(|memory| memory.stop_text_input());
                        self.model.extend_selection_to(&id);
                    } else {
                        self.model.toggle_selection(&id);
                    }
                }
                RowAction::SelectAllFiltered => {
                    self.model.select_all_filtered();
                }
                RowAction::ClearSelection => {
                    self.model.clear_selection();
                }
                RowAction::Focus(id) => {
                    // Clicking a row hands the keyboard back to the table, so the
                    // arrows work right after typing in the search field.
                    ctx.memory_mut(|memory| memory.stop_text_input());
                    self.model.focus(&id);
                }
                RowAction::ClearFocus => {
                    self.model.focused = None;
                }
                RowAction::Sort(key) => {
                    self.model.sort_by(key);
                    self.settings_dirty = true;
                }
                RowAction::VerifySignature(id) => {
                    if self.model.has_uninstaller(&id) && !self.model.is_verifying(&id) {
                        self.model.mark_verifying(&id);
                        let name = self
                            .model
                            .app(&id)
                            .map(|app| app.display_name.clone())
                            .unwrap_or_else(|| id.clone());
                        self.set_status(format!("Verifying the signature of {name}…"));
                        let _ = self
                            .command_tx
                            .send(GuiCommand::VerifySignature { app_id: id });
                    }
                }
                RowAction::CopyUninstallerDigest(id) => {
                    if self.model.has_uninstaller(&id) {
                        self.set_status("Computing the uninstaller SHA-256…");
                        let _ = self
                            .command_tx
                            .send(GuiCommand::CopyUninstallerDigest { app_id: id });
                    }
                }
                RowAction::SearchWeb(id) => {
                    if let Some(app) = self.model.app(&id) {
                        let url = crate::state::view_model::web_search_url(app);
                        // Same browser-launch helper the update modal uses.
                        ctx.open_url(egui::OpenUrl::new_tab(url));
                    }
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
                RowAction::Copy { label, text } => {
                    ctx.copy_text(text);
                    self.set_status(format!("Copied {label} to clipboard"));
                }
                RowAction::HideApps(ids) => self.apply_hide(ids),
                RowAction::UnhideApps(ids) => self.apply_unhide(ids),
                RowAction::RemoveDeadRegistry(id) => {
                    let ids: Vec<String> = if self.model.selected.contains(&id) {
                        self.model
                            .selected
                            .iter()
                            .filter(|selected| self.model.is_dead_registry(selected))
                            .cloned()
                            .collect()
                    } else {
                        vec![id]
                    };
                    self.open_dead_registry_for(ids);
                }
            }
        }
    }

    fn set_status(&mut self, text: impl Into<String>) {
        self.status = Some(StatusMessage {
            text: text.into(),
            error: false,
            at: Instant::now(),
        });
    }

    fn apply_hide(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.model.hide_apps(&ids);
        self.settings_dirty = true;
        let count = ids.len();
        self.set_status(if count == 1 {
            "App hidden".to_owned()
        } else {
            format!("{count} apps hidden")
        });
    }

    fn apply_unhide(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.model.unhide_apps(&ids);
        self.settings_dirty = true;
        let count = ids.len();
        self.set_status(if count == 1 {
            "App unhidden".to_owned()
        } else {
            format!("{count} apps unhidden")
        });
    }

    /// The Hidden tab and the Applications tab share one model; the view flag flips
    /// which side of `hidden` the table, selection, and treemap see.
    fn sync_hidden_view(&mut self) {
        let show_hidden = self.tab == Tab::Hidden;
        if self.model.show_hidden != show_hidden {
            self.model.show_hidden = show_hidden;
            self.model.recompute();
        }
    }

    fn open_dead_registry_for(&mut self, ids: Vec<String>) {
        let targets: Vec<DeadRegistryTarget> = ids
            .iter()
            .filter(|id| self.model.is_dead_registry(id))
            .filter_map(|id| self.model.app(id))
            .filter_map(DeadRegistryTarget::from_app)
            .collect();
        self.dead_registry.begin(targets);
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
        self.sync_hidden_view();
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
        self.flush_persist(true);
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
            show_treemap: self.show_treemap,
            treemap_scale: self.treemap_scale,
            treemap_hide_games: self.treemap_hide_games,
            hidden_app_ids: self.model.hidden.clone(),
            window: self.window,
        }
    }

    /// Tracks the live window rectangle so the next launch restores it. Minimized
    /// frames report ~-32000 on Windows, so they never reach the saved rect.
    fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, inner, maximized, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.inner_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        let mut placement = self.window.unwrap_or_default();
        if !maximized {
            if let (Some(outer), Some(inner)) = (outer, inner) {
                placement.x = outer.min.x;
                placement.y = outer.min.y;
                placement.width = inner.width();
                placement.height = inner.height();
            }
        }
        placement.maximized = maximized;
        if Some(placement) != self.window {
            self.window = Some(placement);
            self.window_dirty_at = Some(Instant::now());
            // An idle window draws no further frames, so the debounced save needs a nudge.
            ctx.request_repaint_after(WINDOW_SAVE_DEBOUNCE);
        }
        if self
            .window_dirty_at
            .is_some_and(|at| at.elapsed() >= WINDOW_SAVE_DEBOUNCE)
        {
            self.window_dirty_at = None;
            self.settings_dirty = true;
        }
    }

    /// Append the finished wizard run to the history log, once.
    fn record_wizard_history(&mut self) {
        let entries = self.wizard.take_history();
        if entries.is_empty() {
            return;
        }
        if let Some(history) = self.history.as_mut() {
            if let Err(error) = history.record(entries) {
                self.set_error(format!("Could not save uninstall history: {error}"));
            }
        }
    }

    /// Dead registry keys remove no files, so their entries reclaim zero bytes.
    fn record_dead_registry_history(&mut self, results: &[rbu_core::DeadRegistryRemovalResult]) {
        let timestamp = now_seconds();
        let entries: Vec<UninstallHistoryEntry> = results
            .iter()
            .filter(|result| result.error.is_none())
            .map(|result| {
                let app = self.model.app(&result.app_id);
                UninstallHistoryEntry {
                    timestamp,
                    display_name: result.display_name.clone(),
                    publisher: app.and_then(|app| app.publisher.clone()),
                    version: app.and_then(|app| app.version.clone()),
                    source: app.map_or_else(
                        || source_label(rbu_core::AppSource::Registry).to_owned(),
                        |app| source_label(app.source).to_owned(),
                    ),
                    reclaimed_bytes: 0,
                    outcome: RemovalOutcome::DeadEntryRemoved,
                }
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        if let Some(history) = self.history.as_mut() {
            if let Err(error) = history.record(entries) {
                self.set_error(format!("Could not save uninstall history: {error}"));
            }
        }
    }

    fn flush_persist(&mut self, closing: bool) {
        if let Some(error) = self
            .persist
            .as_ref()
            .and_then(|persist| persist.poll_error())
        {
            self.set_error(format!("Could not save settings: {error}"));
        }
        let mut save_error = None;
        if self.settings_dirty {
            if let Some(persist) = &self.persist {
                let state = self.snapshot();
                if closing {
                    // A closing window gets no further frame, so the background
                    // writer may never run: write through synchronously.
                    save_error = persist.save_now(&state).err();
                } else {
                    persist.save(state);
                }
                self.settings_dirty = false;
            }
        }
        if let Some(error) = save_error {
            self.set_error(format!("Could not save settings: {error}"));
        }
        if let Some(status) = &self.status {
            if status.at.elapsed() > Duration::from_secs(12) {
                self.status = None;
            }
        }
    }
    fn footprint(&mut self, root: &mut egui::Ui) {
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
                output = ui::treemap::show(
                    ui,
                    &self.model,
                    &mut self.treemap,
                    self.show_treemap,
                    self.treemap_scale,
                    self.treemap_hide_games,
                );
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
    fn inspector_panel(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        let Some(app) = self.model.focused_app() else {
            return;
        };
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
                ui::inspector::show(
                    ui,
                    app,
                    &self.model,
                    &mut self.icons,
                    &self.icon_service.requests,
                    self.apps_loaded && !self.scanning,
                    &mut actions,
                );
            });
        self.apply_actions(&ctx, actions);
    }
}

impl eframe::App for RbuApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let closing = ctx.input(|input| input.viewport().close_requested());
        self.drain_events(&ctx);
        self.record_wizard_history();
        self.sync_hidden_view();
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
        self.track_window(&ctx);
        self.top_bar(ui);
        self.bottom_bar(ui);
        let has_sized = self.tab == Tab::Applications
            && self
                .model
                .filtered_indices
                .iter()
                .any(|index| self.model.apps[*index].estimated_size_bytes.unwrap_or(0) > 0);
        if has_sized && !self.wizard.open {
            self.footprint(ui);
        }
        if matches!(self.tab, Tab::Applications | Tab::Hidden)
            && !self.wizard.open
            && self.model.focused_app().is_some()
        {
            self.inspector_panel(ui);
        }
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

        let tool_restart = if self.wizard.open {
            false
        } else {
            ui::tools::show(
                &ctx,
                &mut self.tools,
                &self.command_tx,
                self.elevated,
                self.apps_loaded && !self.scanning,
            )
        };
        if tool_restart {
            self.restart_elevated();
        }

        let dead_restart = ui::dead_registry::show(
            &ctx,
            &mut self.dead_registry,
            &self.command_tx,
            self.elevated,
            self.apps_loaded && !self.scanning,
        );
        if dead_restart {
            self.restart_elevated();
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
        if let Some(history) = self.history.as_mut() {
            ui::history::show(&ctx, &mut self.history_ui, history);
        }
        ui::update::show(&ctx, &mut self.update_ui, &self.command_tx);
        // Closing the wizard happens inside this frame; record it before the
        // frame ends so a quick window close cannot drop the entry.
        self.record_wizard_history();
        if closing && self.window_dirty_at.is_some() {
            // Skip the debounce: the frame after this one may never come.
            self.settings_dirty = true;
        }
        self.flush_persist(closing);

        if self.scanning || self.wizard.open || self.startup.loading || self.startup.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

/// Ghost button with a 12px painted shield glyph before its label.
fn admin_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        tokens.text_muted
    } else {
        tokens.text_faint
    };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.0), color);
    let shield = 12.0;
    let width = (10.0 + shield + 6.0 + galley.size().x + 10.0).ceil();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
    if enabled && (response.hovered() || response.is_pointer_button_down_on()) {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(6),
            if response.is_pointer_button_down_on() {
                tokens.overlay_pressed
            } else {
                tokens.overlay_hover
            },
        );
    }
    let center = egui::pos2(rect.left() + 10.0 + shield / 2.0, rect.center().y);
    paint_shield(ui, center, color);
    ui.painter().galley(
        egui::pos2(
            rect.left() + 10.0 + shield + 6.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            egui::CornerRadius::same(5),
            egui::Stroke::new(1.5, tokens.focus),
            egui::StrokeKind::Inside,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    response
}

fn paint_shield(ui: &egui::Ui, center: egui::Pos2, color: egui::Color32) {
    let width = 4.4;
    let height = 5.4;
    let points = vec![
        center + egui::vec2(0.0, -height),
        center + egui::vec2(width, -height + 1.5),
        center + egui::vec2(width, 1.0),
        center + egui::vec2(0.0, height),
        center + egui::vec2(-width, 1.0),
        center + egui::vec2(-width, -height + 1.5),
    ];
    ui.painter().add(egui::Shape::closed_line(
        points,
        egui::Stroke::new(1.1, color),
    ));
}

/// Painted sun / moon / auto glyph for the theme trigger.
fn paint_theme_glyph(ui: &egui::Ui, center: egui::Pos2, theme: ThemeSetting) {
    let tokens = *theme::tokens(ui);
    let color = tokens.text_muted;
    let painter = ui.painter();
    match theme {
        ThemeSetting::Light => {
            painter.circle_stroke(center, 2.9, egui::Stroke::new(1.2, color));
            for ray in 0..8 {
                let angle = ray as f32 * std::f32::consts::TAU / 8.0;
                let direction = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + direction * 4.1, center + direction * 5.6],
                    egui::Stroke::new(1.0, color),
                );
            }
        }
        ThemeSetting::Dark => {
            painter.circle_filled(center + egui::vec2(-0.7, 0.0), 4.4, color);
            // The bar is canvas-filled, so the cut-out matches the real backdrop.
            painter.circle_filled(center + egui::vec2(1.8, -1.2), 3.9, tokens.canvas);
        }
        ThemeSetting::System => {
            painter.circle_stroke(center, 4.0, egui::Stroke::new(1.1, color));
            let mut half = Vec::with_capacity(14);
            for step in 0..=13 {
                let angle =
                    -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (step as f32 / 13.0);
                half.push(center + egui::vec2(angle.cos() * 4.0, angle.sin() * 4.0));
            }
            painter.add(egui::Shape::convex_polygon(half, color, egui::Stroke::NONE));
        }
    }
}

/// Width at which the version label fits next to the full product name.
const FULL_TOP_BAR_WIDTH: f32 = 1180.0;
/// Width at which the full product name still fits without the version label.
const TIGHT_TOP_BAR_WIDTH: f32 = 1080.0;
/// Debounce before a moved or resized window is written to disk.
const WINDOW_SAVE_DEBOUNCE: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TopBarDensity {
    /// Product name, version, and every control.
    Full,
    /// Product name, no version label.
    Compact,
    /// Product monogram, for the 960px minimum window width.
    Tight,
}

/// Startup status line. A filtered view leads with how many rows survived the
/// chips and the search; an unfiltered one keeps the plain totals.
fn startup_summary(shown: usize, total: usize, enabled: usize, filtered: bool) -> String {
    if filtered {
        format!("{shown} shown / {total} startup items · {enabled} enabled")
    } else {
        format!("{enabled} enabled · {total} startup items")
    }
}

fn top_bar_density(width: f32) -> TopBarDensity {
    if width >= FULL_TOP_BAR_WIDTH {
        TopBarDensity::Full
    } else if width >= TIGHT_TOP_BAR_WIDTH {
        TopBarDensity::Compact
    } else {
        TopBarDensity::Tight
    }
}

/// Compact-mode predicate; production reads [`TopBarDensity`] directly, the
/// threshold tests use this name.
#[cfg(test)]
fn compact_top_bar(width: f32) -> bool {
    top_bar_density(width) != TopBarDensity::Full
}

/// Approximate width of the title bar at each density, in points, including the
/// worst-case update pill. The tests keep it under the width it claims to fit so a
/// new tab or control cannot silently clip the 960px window.
#[cfg(test)]
fn top_bar_budget(density: TopBarDensity) -> f32 {
    let brand = match density {
        TopBarDensity::Tight => 56.0,
        TopBarDensity::Compact => 188.0,
        TopBarDensity::Full => 188.0,
    };
    let version = if density == TopBarDensity::Full {
        44.0
    } else {
        0.0
    };
    let update_pill = if density == TopBarDensity::Full {
        90.0
    } else {
        72.0
    };
    let chrome = 10.0 + 1.0 + 10.0;
    let tabs = 74.0 + 56.0 + 74.0;
    let tools = 58.0;
    // Window controls, theme trigger, admin control, plus their gaps.
    let right_group = 138.0 + 8.0 + 100.0 + 8.0 + 140.0 + 8.0;
    brand + version + chrome + tabs + tools + right_group + update_pill
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_bar_goes_compact_below_1180() {
        assert!(compact_top_bar(960.0));
        assert!(compact_top_bar(1179.9));
        assert!(!compact_top_bar(1180.0));
    }

    #[test]
    fn startup_summary_leads_with_shown_rows_only_when_filtered() {
        // Unfiltered keeps the documented total.
        assert_eq!(
            startup_summary(50, 50, 44, false),
            "44 enabled · 50 startup items"
        );
        // Filtered leads with what survived the chips and search.
        assert_eq!(
            startup_summary(12, 50, 44, true),
            "12 shown / 50 startup items · 44 enabled"
        );
        // A filtered view that matches nothing still states the totals.
        assert_eq!(
            startup_summary(0, 50, 44, true),
            "0 shown / 50 startup items · 44 enabled"
        );
    }

    #[test]
    fn minimum_window_width_uses_the_tight_bar() {
        assert_eq!(top_bar_density(960.0), TopBarDensity::Tight);
        assert_eq!(top_bar_density(1079.9), TopBarDensity::Tight);
        assert_eq!(top_bar_density(1080.0), TopBarDensity::Compact);
        assert_eq!(top_bar_density(1180.0), TopBarDensity::Full);
    }

    #[test]
    fn hidden_tab_fits_every_density_budget() {
        // Applications | Startup | Hidden · N plus the full right group at 960px.
        assert!(
            top_bar_budget(TopBarDensity::Tight) <= 960.0,
            "tight bar needs {:.0}px",
            top_bar_budget(TopBarDensity::Tight)
        );
        assert!(
            top_bar_budget(TopBarDensity::Compact) <= TIGHT_TOP_BAR_WIDTH,
            "compact bar needs {:.0}px",
            top_bar_budget(TopBarDensity::Compact)
        );
        assert!(
            top_bar_budget(TopBarDensity::Full) <= FULL_TOP_BAR_WIDTH,
            "full bar needs {:.0}px",
            top_bar_budget(TopBarDensity::Full)
        );
    }
}
