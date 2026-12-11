//! Persistence: the debounced window write, history recording, and the
//! settings flush at the end of a frame.

use super::*;

impl RbuApp {
    pub(super) fn snapshot(&self) -> PersistedState {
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
    pub(super) fn track_window(&mut self, ctx: &egui::Context) {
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
    pub(super) fn record_wizard_history(&mut self) {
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
    pub(super) fn record_dead_registry_history(
        &mut self,
        results: &[rbu_core::DeadRegistryRemovalResult],
    ) {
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

    pub(super) fn flush_persist(&mut self, closing: bool) {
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
}

const WINDOW_SAVE_DEBOUNCE: Duration = Duration::from_millis(600);
