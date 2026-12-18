//! Keyboard: the shortcut gate, global shortcuts, and table navigation.

use super::*;

impl RbuApp {
    pub(super) fn modal_open(&self) -> bool {
        self.wizard.open
            || self.wizard.consent.is_some()
            || self.note_editor.is_some()
            || !self.startup.delete_targets.is_empty()
            || self.dead_registry.open
            || self.update_ui.open
            || self.history_ui.open
            || self.export.open
            || self.tools.modal_open()
    }

    /// Whether the table may act on keys this frame.
    ///
    /// See [`crate::state::table_nav::table_keys_available`]: no modal/wizard or
    /// popup, and no widget owning the keyboard (search field, note editor, a
    /// Tab-focused control).
    pub(super) fn table_keys_available(&self, ctx: &egui::Context) -> bool {
        crate::state::table_nav::table_keys_available(ctx, self.modal_open())
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.modal_open() {
            return;
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::F)) {
            // Ctrl+F searches the tab in front of the user. Applications and
            // Hidden share one command bar, so Hidden must not switch tabs.
            if self.tab == Tab::Startup {
                self.startup.focus_search = true;
            } else {
                self.focus_search = true;
            }
        }

        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F5)) {
            match self.tab {
                Tab::Startup => {
                    if !self.startup.busy {
                        self.request_startup_load();
                    }
                }
                Tab::Applications | Tab::Hidden => {
                    if !self.scanning {
                        self.request_rescan();
                    }
                }
            }
        }

        if !self.table_keys_available(ctx) {
            return;
        }
        self.table_keys(ctx);
    }

    /// Row navigation and selection for the table in front of the user.
    ///
    /// `Up`/`Down` step the visible rows and request a one-shot minimum scroll;
    /// `Space` toggles the focused row's selection checkbox; `Ctrl+A` selects
    /// every shown row; `Delete` keeps its tab-specific meaning. On Startup the
    /// keyboard never mutates Windows startup state: the status cell and the
    /// Inspector own enable/disable, so a stray keypress is harmless.
    pub(super) fn table_keys(&mut self, ctx: &egui::Context) {
        match self.tab {
            Tab::Startup => crate::ui::startup::handle_keys(&mut self.startup, ctx, self.elevated),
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
                // Select-all covers both list tabs; the Hidden view has its own
                // bulk Unhide action. Delete stays Applications-only: the Hidden
                // tab is a management view and never offers an uninstall.
                if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::A)) {
                    self.model.select_all_filtered();
                }
                if self.tab != Tab::Applications || self.scanning {
                    return;
                }
                if !self.model.selected.is_empty()
                    && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete))
                {
                    self.open_uninstall(None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::icons::{IconRequest, IconResult, IconService};

    fn test_app(ctx: &egui::Context) -> RbuApp {
        let (command_tx, _command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        let (_event_tx, event_rx) = std::sync::mpsc::channel::<GuiEvent>();
        let (requests, _request_rx) = std::sync::mpsc::channel::<IconRequest>();
        let (_result_tx, results) = std::sync::mpsc::channel::<IconResult>();
        let (_update_tx, update_rx) = std::sync::mpsc::channel::<UpdateInfo>();
        RbuApp {
            model: Default::default(),
            theme: ThemeSetting::System,
            tab: Tab::Applications,
            pending_restore: None,
            command_tx,
            event_rx,
            icons: Default::default(),
            icon_service: IconService { requests, results },
            update_rx,
            update: None,
            update_ui: Default::default(),
            app_icon: ctx.load_texture(
                "test-app-icon",
                egui::ColorImage::from_rgba_unmultiplied([1, 1], &[255, 255, 255, 255]),
                egui::TextureOptions::LINEAR,
            ),
            persist: None,
            history: None,
            history_ui: Default::default(),
            settings_dirty: false,
            applied_theme: None,
            applied_dark: None,
            scanning: false,
            engine_ready: false,
            elevated: false,
            warnings: Vec::new(),
            provider_failures: Vec::new(),
            status: None,
            startup: Default::default(),
            wizard: Default::default(),
            tools: Default::default(),
            export: Default::default(),
            dead_registry: Default::default(),
            apps_loaded: false,
            note_editor: None,
            quiet_edit: Default::default(),
            search_id: egui::Id::new("rbu-app-search"),
            focus_search: false,
            show_treemap: true,
            treemap_scale: Default::default(),
            treemap_hide_games: false,
            wizard_prefs: Default::default(),
            treemap: Default::default(),
            scroll_to_focused: None,
            window: None,
            window_dirty_at: None,
        }
    }

    #[test]
    fn export_modal_blocks_shortcuts() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        assert!(!app.modal_open());
        app.export.begin(vec!["alpha".to_owned()]);
        assert!(app.modal_open());
        assert!(!app.table_keys_available(&ctx));
    }

    #[test]
    fn pending_reboot_history_update_waits_for_history_and_retries_after_save_failure() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        let dir = tempfile::tempdir().unwrap();
        let history_dir = dir.path().join("history");
        let path = history_dir.join("uninstall-history.json");
        let mut history = UninstallHistory::load(path);
        history
            .record(vec![UninstallHistoryEntry {
                timestamp: 100,
                display_name: "Target".into(),
                publisher: None,
                version: None,
                source: "Registry".into(),
                reclaimed_bytes: 10,
                outcome: RemovalOutcome::PartialCleanup,
                backup_dir: None,
            }])
            .unwrap();
        app.wizard
            .set_pending_reboot_history_update_for_test(100, vec!["Target".into()]);

        // Without loaded history, the pending promotion must not be dropped.
        app.apply_pending_reboot_history_update();
        assert!(app.wizard.pending_reboot_history_update().is_some());

        // A failed save keeps the promotion queued and the entry unchanged.
        app.history = Some(history);
        std::fs::remove_dir_all(&history_dir).unwrap();
        std::fs::write(&history_dir, b"not a directory").unwrap();
        app.apply_pending_reboot_history_update();
        assert!(app.wizard.pending_reboot_history_update().is_some());
        assert_eq!(
            app.history.as_ref().unwrap().entries()[0].outcome,
            RemovalOutcome::PartialCleanup
        );

        // Once saving is possible again, the retry applies it exactly once.
        std::fs::remove_file(&history_dir).unwrap();
        app.apply_pending_reboot_history_update();
        assert!(app.wizard.pending_reboot_history_update().is_none());
        let history = app.history.as_ref().unwrap();
        assert_eq!(history.entries().len(), 1);
        assert_eq!(
            history.entries()[0].outcome,
            RemovalOutcome::RebootScheduled
        );
        let generation = history.generation();
        app.apply_pending_reboot_history_update();
        assert_eq!(
            app.history.as_ref().unwrap().generation(),
            generation,
            "a second call is a no-op"
        );
    }

    fn press_f5(app: &mut RbuApp, ctx: &egui::Context) {
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::F5,
                physical_key: Some(egui::Key::F5),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |_ui| app.handle_shortcuts(ctx));
    }

    #[test]
    fn f5_on_applications_rescans_once_and_is_suppressed_while_scanning() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        app.command_tx = command_tx;

        press_f5(&mut app, &ctx);
        assert!(app.scanning);
        assert!(
            matches!(command_rx.try_recv(), Ok(GuiCommand::Rescan)),
            "F5 on Applications rescans"
        );

        press_f5(&mut app, &ctx);
        assert!(
            command_rx.try_recv().is_err(),
            "F5 while scanning dispatches nothing"
        );
    }

    #[test]
    fn f5_on_hidden_rescans() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        app.tab = Tab::Hidden;
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        app.command_tx = command_tx;

        press_f5(&mut app, &ctx);
        assert!(app.scanning);
        assert!(
            matches!(command_rx.try_recv(), Ok(GuiCommand::Rescan)),
            "F5 on Hidden rescans"
        );
    }

    #[test]
    fn f5_on_startup_loads_startup_without_scanning() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        app.tab = Tab::Startup;
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        app.command_tx = command_tx;

        press_f5(&mut app, &ctx);
        assert!(app.startup.loading);
        assert!(!app.scanning);
        assert!(
            matches!(command_rx.try_recv(), Ok(GuiCommand::LoadStartup)),
            "F5 on Startup reloads startup entries"
        );
        assert!(
            command_rx.try_recv().is_err(),
            "F5 on Startup sends exactly one command"
        );
    }

    #[test]
    fn f5_on_startup_is_suppressed_while_busy() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        app.tab = Tab::Startup;
        app.startup.busy = true;
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        app.command_tx = command_tx;

        press_f5(&mut app, &ctx);
        assert!(!app.startup.loading);
        assert!(!app.scanning);
        assert!(
            command_rx.try_recv().is_err(),
            "F5 on Startup dispatches nothing while busy"
        );
    }

    #[test]
    fn dead_worker_channel_rolls_back_scanning_on_f5() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        drop(command_rx);
        app.command_tx = command_tx;

        press_f5(&mut app, &ctx);
        assert!(!app.scanning);
        assert!(app.status.as_ref().is_some_and(|status| status.error));
    }

    #[test]
    fn dead_worker_channel_rolls_back_startup_loading_on_f5() {
        let ctx = egui::Context::default();
        let mut app = test_app(&ctx);
        app.tab = Tab::Startup;
        let (command_tx, command_rx) = std::sync::mpsc::channel::<GuiCommand>();
        drop(command_rx);
        app.command_tx = command_tx;

        press_f5(&mut app, &ctx);
        assert!(!app.startup.loading);
        assert!(app.status.as_ref().is_some_and(|status| status.error));
    }
}
