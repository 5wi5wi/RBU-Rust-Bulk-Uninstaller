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
    pub(super) fn table_keys(&mut self, ctx: &egui::Context) {
        match self.tab {
            Tab::Startup => {
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                    let _ = self.startup.step_focus(1);
                }
                if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                    let _ = self.startup.step_focus(-1);
                }
                // `Ctrl+A` selects what the chips and search left on screen, the
                // same rule the Applications table uses. Enable/disable and delete
                // stay click-only: a stray key must never change what starts with
                // Windows.
                if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::A)) {
                    self.startup.select_all_visible();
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
