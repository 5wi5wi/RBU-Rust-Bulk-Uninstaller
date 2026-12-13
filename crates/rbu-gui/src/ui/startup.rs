use std::sync::mpsc::Sender;

// Imports are the shared prelude for `chrome`, `table`, and `confirm`: each
// panel module starts with `use super::*;` so the three see one vocabulary.
use egui::{Align, Context, CornerRadius, Layout, Margin, Rect, RichText, Sense, Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use rbu_core::util::InstallOwnerIndex;
use rbu_core::{StartupEntry, StartupListing, StartupScope, StartupSource};

use crate::state::startup::{
    plan_bulk, scope_label, source_label, BulkAction, BulkPlan, StartupFilters, StartupSelection,
    StartupSort, StartupSortColumn, StartupView,
};
use crate::theme::{self, PillTone};
use crate::ui::toolbar::search_field;
use crate::ui::{
    badge, category_pill, danger_button, danger_ghost_button, fluent_checkbox, ghost_button,
    neutral_toggle_chip, notice, secondary_button, sort_chevron, Tone,
};
use crate::worker::GuiCommand;

/// Row cell height. `egui_extras` adds `item_spacing.y`, which the table scope
/// zeroes, so this is the exact 34px pitch the Applications table uses.
mod chrome;
mod confirm;
mod table;

pub use confirm::show_delete_confirm;

const ROW_HEIGHT: f32 = 34.0;
const HEADER_HEIGHT: f32 = 32.0;
const AVATAR_SIZE: f32 = 20.0;
const COLUMN_GAP: f32 = 8.0;
/// Multi-select column: the 16px box centered in its own gutter.
const SELECT_WIDTH: f32 = 34.0;
const ENABLED_WIDTH: f32 = 70.0;
/// Left inset that keeps the row checkbox off the card's rounded corner.
const CHECKBOX_INSET: f32 = 10.0;
const NAME_MIN: f32 = 130.0;
const COMMAND_MIN: f32 = 220.0;
const SOURCE_MIN: f32 = 76.0;
const SCOPE_MIN: f32 = 82.0;
/// Owning application, shown when a startup command resolves into an install.
const APP_MIN: f32 = 96.0;
const DELETE_WIDTH: f32 = 80.0;
/// Narrowest table this layout needs, inter-column gaps included. The central
/// panel gives 936px at the 960px minimum window width.
pub const MIN_TABLE_WIDTH: f32 = SELECT_WIDTH
    + ENABLED_WIDTH
    + NAME_MIN
    + COMMAND_MIN
    + SOURCE_MIN
    + SCOPE_MIN
    + APP_MIN
    + DELETE_WIDTH
    + 7.0 * COLUMN_GAP;

/// Why a machine-wide entry cannot be changed while RBU runs unelevated.
pub const MACHINE_ELEVATION_REASON: &str =
    "Restart RBU as administrator to change machine-wide entries";

/// Actions the Startup view hands back to `App` so this module stays free of
/// clipboard, status-bar and worker plumbing.
pub enum StartupAction {
    Copy {
        label: String,
        text: String,
    },
    OpenLocation {
        command: String,
    },
    /// Switch to Applications, reveal the app and open it in the Inspector.
    GoToApp {
        app_id: String,
    },
    /// Put a bulk-action summary in the status bar.
    Status(String),
    /// Relaunch RBU elevated so machine-wide entries become reachable.
    RestartAsAdmin,
}

/// Row-level requests collected during a paint, applied once the table is done.
#[derive(Default)]
struct RowOutcome {
    focus: Option<String>,
    toggle: Option<(String, bool)>,
    /// Selection checkbox click. `extend` is the `Shift` state at click time.
    select: Option<(String, bool)>,
    select_all: bool,
    clear_selection: bool,
    /// "Go to app" from the ownership cell or the context menu.
    go_to_app: Option<String>,
    /// Entries the row control asked to delete.
    delete: Vec<String>,
    refresh: bool,
    sort: Option<StartupSortColumn>,
}

#[derive(Default)]
pub struct StartupUiState {
    pub listing: Option<StartupListing>,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// Entries the delete confirmation covers: one from a row, many from the bar.
    pub delete_targets: Vec<String>,
    pub query: String,
    pub filters: StartupFilters,
    pub sort: StartupSort,
    pub focus_search: bool,
    /// Multi-select over the rows, driving the bulk action bar.
    pub selection: StartupSelection,
    /// Keyboard row focus. Distinct from the search field's `focus_search`.
    pub focused: Option<String>,
    /// One-shot request to scroll the table to this row, set by keyboard stepping
    /// so a mouse scroll is never fought.
    pub scroll_to: Option<String>,
    /// Bumped whenever the listing is replaced so [`StartupView`] invalidates.
    revision: u64,
    view: StartupView,
}

impl StartupUiState {
    /// Installs a freshly loaded listing and invalidates the cached row order.
    pub fn set_listing(&mut self, listing: StartupListing) {
        self.listing = Some(listing);
        self.revision += 1;
        self.loading = false;
        self.busy = false;
        self.error = None;
    }

    /// Re-filters and re-sorts only when the listing, query, chips or sort
    /// changed; a plain repaint reuses the cached row order.
    fn sync_view(&mut self) {
        let entries: &[StartupEntry] = self
            .listing
            .as_ref()
            .map_or(&[], |listing| listing.entries.as_slice());
        self.view
            .sync(self.revision, entries, &self.query, self.filters, self.sort);
    }

    /// Rows that survive the chips and the search.
    pub fn row_count(&mut self) -> usize {
        self.sync_view();
        self.view.indices().len()
    }

    /// Row position of the keyboard-focused entry inside the visible order.
    pub fn focused_row(&mut self) -> Option<usize> {
        self.sync_view();
        let id = self.focused.as_deref()?;
        self.view
            .indices()
            .iter()
            .position(|index| self.entry_id(*index) == Some(id))
    }

    fn entry_id(&self, index: usize) -> Option<&str> {
        self.listing
            .as_ref()?
            .entries
            .get(index)
            .map(|entry| entry.id.as_str())
    }

    /// Ids of the rows the chips and the search left on screen, in table order.
    fn visible_ids(&self) -> Vec<String> {
        let Some(listing) = &self.listing else {
            return Vec::new();
        };
        self.view
            .indices()
            .iter()
            .filter_map(|index| listing.entries.get(*index))
            .map(|entry| entry.id.clone())
            .collect()
    }

    /// What a bulk action may change right now, split by elevation.
    pub fn bulk_plan(&self, elevated: bool) -> BulkPlan {
        let Some(listing) = &self.listing else {
            return BulkPlan::default();
        };
        plan_bulk(listing.entries.iter(), &self.selection, elevated)
    }

    /// `Ctrl+A`: selects every row the chips and the search left on screen.
    pub fn select_all_visible(&mut self) {
        self.sync_view();
        let visible = self.visible_ids();
        self.selection.select_all(&visible);
    }

    /// Move the keyboard focus by `delta` visible rows.
    ///
    /// Returns the new entry id; `scroll_to` is set so the caller's frame scrolls
    /// exactly once. Stepping clamps at both ends, matching the app table.
    pub fn step_focus(&mut self, delta: i32) -> Option<String> {
        self.sync_view();
        let indices: Vec<usize> = self.view.indices().to_vec();
        let current = self.focused.as_deref().and_then(|id| {
            indices
                .iter()
                .position(|index| self.entry_id(*index) == Some(id))
        });
        let row = crate::state::table_nav::step_row(current, indices.len(), delta)?;
        let id = self.entry_id(*indices.get(row)?)?.to_owned();
        self.focused = Some(id.clone());
        self.scroll_to = Some(id.clone());
        Some(id)
    }

    /// Drop a focus target that the current filter no longer shows.
    fn prune_focus(&mut self) {
        if self.focused.is_some() && self.focused_row().is_none() {
            self.focused = None;
            self.scroll_to = None;
        }
    }
}

/// Category tone for a source pill. Registry-backed Run keys stay quiet; the
/// folder and task variants carry the accent wash.
pub fn show(
    ui: &mut Ui,
    state: &mut StartupUiState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    owners: &InstallOwnerIndex,
    actions: &mut Vec<StartupAction>,
) {
    let tokens = *theme::tokens(ui);
    chrome::header(ui, state, commands, &tokens);
    ui.add_space(8.0);

    if let Some(error) = &state.error {
        notice(ui, Tone::Danger, error);
        ui.add_space(8.0);
    }

    let Some(listing) = &state.listing else {
        chrome::loading_card(ui, &tokens);
        return;
    };
    if !listing.failures.is_empty() {
        chrome::warnings(ui, listing, &tokens);
        ui.add_space(8.0);
    }

    chrome::toolbar(ui, state);

    let total = state
        .listing
        .as_ref()
        .map_or(0, |listing| listing.entries.len());
    if total == 0 {
        chrome::empty_hint(ui);
        return;
    }

    state.sync_view();
    if state.view.indices().is_empty() {
        chrome::filtered_empty(ui, state, &tokens);
        return;
    }
    // A refresh or a chip change re-derives the row set: drop the ids and the
    // anchor it no longer shows so the bar can never act on an unseen entry.
    if !state.selection.is_empty() {
        let visible = state.visible_ids();
        state.selection.retain_visible(&visible);
    }
    state.prune_focus();

    let plan = state.bulk_plan(elevated);
    let bulk = chrome::bulk_bar(ui, state, &plan);
    if !bulk.drawn {
        ui.add_space(6.0);
    }
    if let Some(action) = bulk.action {
        match action {
            BulkAction::Delete => state.delete_targets = plan.ids.clone(),
            BulkAction::Enable | BulkAction::Disable => {
                if !plan.is_empty() {
                    state.busy = true;
                    state.error = None;
                    for id in &plan.ids {
                        let _ = commands.send(GuiCommand::SetStartup {
                            id: id.clone(),
                            enabled: action == BulkAction::Enable,
                        });
                    }
                }
                actions.push(StartupAction::Status(plan.summary(action, elevated)));
            }
        }
    }
    if bulk.restart_as_admin {
        actions.push(StartupAction::RestartAsAdmin);
    }

    let indices = state.view.indices();
    let entries: &[StartupEntry] = state
        .listing
        .as_ref()
        .map_or(&[], |listing| listing.entries.as_slice());
    // One-shot: a keyboard step scrolls this frame and never again, so a manual
    // mouse scroll is not immediately undone.
    let scroll_to = state.scroll_to.take();
    let focused = state.focused.clone();
    let outcome = table::table(
        ui,
        TableView {
            indices,
            entries,
            sort: state.sort,
            busy: state.busy,
            elevated,
            owners,
            selection: &state.selection,
            focused: focused.as_deref(),
            scroll_to: scroll_to.as_deref(),
        },
        actions,
    );

    if let Some(id) = outcome.focus {
        state.focused = Some(id);
    }
    if let Some(column) = outcome.sort {
        state.sort.toggle(column);
    }
    if outcome.refresh {
        state.loading = true;
        let _ = commands.send(GuiCommand::LoadStartup);
    }
    if let Some((id, extend)) = outcome.select {
        if extend {
            let visible = state.visible_ids();
            state.selection.extend_to(&id, &visible);
        } else {
            state.selection.toggle(&id);
        }
    }
    if outcome.select_all {
        let visible = state.visible_ids();
        state.selection.select_all(&visible);
    }
    if outcome.clear_selection {
        state.selection.clear();
    }
    if let Some(app_id) = outcome.go_to_app {
        actions.push(StartupAction::GoToApp { app_id });
    }
    if let Some((id, enabled)) = outcome.toggle {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::SetStartup { id, enabled });
    }
    if !outcome.delete.is_empty() {
        state.delete_targets = outcome.delete;
    }
}

struct TableView<'a> {
    indices: &'a [usize],
    entries: &'a [StartupEntry],
    sort: StartupSort,
    busy: bool,
    elevated: bool,
    owners: &'a InstallOwnerIndex,
    selection: &'a StartupSelection,
    focused: Option<&'a str>,
    scroll_to: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::{show, StartupAction, StartupUiState, MIN_TABLE_WIDTH};
    use crate::state::settings::ThemeSetting;
    use crate::state::startup::{StartupFilters, StartupSort, StartupSortColumn};
    use crate::theme;
    use crate::worker::GuiCommand;
    use rbu_core::util::InstallOwnerIndex;
    use rbu_core::{StartupEntry, StartupListing, StartupScope, StartupSource};
    use std::sync::mpsc;

    /// Central panel inner width at the 960px minimum window (two 12px margins).
    const NARROWEST: f32 = 960.0 - 24.0;

    fn listing() -> StartupListing {
        let rows = [
            (
                "Spotify",
                r#""C:\Users\azizm\AppData\Roaming\Spotify\Spotify.exe" --autostart"#,
                StartupSource::Run,
                StartupScope::User,
                true,
            ),
            (
                "OneDrive",
                r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#,
                StartupSource::RunOnce,
                StartupScope::Machine,
                true,
            ),
            (
                "Teams",
                r#""C:\Program Files\Teams\Update.exe" --processStart Teams.exe"#,
                StartupSource::StartupFolder,
                StartupScope::User,
                false,
            ),
            (
                // Unquoted path with spaces: the tokenizer must not split it.
                "Adobe Update",
                r#"C:\Program Files (x86)\Common Files\Adobe\ARM\1.0\AdobeARM.exe"#,
                StartupSource::ScheduledTask,
                StartupScope::Machine,
                false,
            ),
        ];
        StartupListing {
            entries: rows
                .into_iter()
                .map(|(name, command, source, scope, enabled)| {
                    let location = format!("{}:{}", source.tag(), name);
                    StartupEntry::new(name, command, source, scope, enabled, location)
                })
                .collect(),
            failures: Vec::new(),
        }
    }

    struct Painted {
        available: f32,
        rows: usize,
        /// Text runs painted outside the panel, with no clip to stop them.
        escaped: Vec<String>,
        /// Text runs a clip box cuts short: the zero-clipping check.
        clipped: Vec<String>,
    }

    /// Paints the real view headlessly and reports what actually reached the
    /// screen. A clipped cell is fine; text painting past the panel is not.
    fn paint(
        width: f32,
        height: f32,
        theme_setting: ThemeSetting,
        state: &mut StartupUiState,
    ) -> Painted {
        paint_with(
            width,
            height,
            theme_setting,
            state,
            &InstallOwnerIndex::default(),
        )
    }

    /// Installed-application index for the fixture: Spotify owns its autostart
    /// command and nothing owns the rest.
    fn owners() -> InstallOwnerIndex {
        InstallOwnerIndex::build([(
            "app:spotify".to_owned(),
            "Spotify".to_owned(),
            Some(std::path::PathBuf::from(
                r"C:\Users\azizm\AppData\Roaming\Spotify",
            )),
        )])
    }

    fn paint_with(
        width: f32,
        height: f32,
        theme_setting: ThemeSetting,
        state: &mut StartupUiState,
        owners: &InstallOwnerIndex,
    ) -> Painted {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        theme::apply(&ctx, theme_setting, &mut applied_theme, &mut applied_dark);
        let (commands, _events) = mpsc::channel();
        let mut actions: Vec<StartupAction> = Vec::new();
        let mut available = 0.0;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..Default::default()
            };
            output = Some(ctx.run_ui(input, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        available = ui.available_width();
                        show(ui, state, &commands, false, owners, &mut actions);
                    });
            }));
        }
        let output = output.expect("two passes paint the view");
        assert!(actions.is_empty(), "a static render requests no actions");

        let panel_right = width - 12.0;
        let mut escaped = Vec::new();
        let mut clipped = Vec::new();
        for shape in &output.shapes {
            let egui::Shape::Text(text) = &shape.shape else {
                continue;
            };
            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
            let label = text.galley.text().to_owned();
            if rect.right() > panel_right + 0.5 && shape.clip_rect.right() > panel_right + 0.5 {
                escaped.push(format!("{label:?} at {:.1}", rect.right()));
            }
            if rect.right() > shape.clip_rect.right() + 0.5 {
                clipped.push(format!(
                    "{label:?} ends {:.1} past its clip at {:.1}",
                    rect.right() - shape.clip_rect.right(),
                    shape.clip_rect.right()
                ));
            }
        }
        Painted {
            available,
            rows: state.row_count(),
            escaped,
            clipped,
        }
    }

    #[test]
    fn minimum_columns_fit_the_narrowest_window() {
        let mut state = StartupUiState::default();
        state.set_listing(listing());
        let painted = paint(960.0, 600.0, ThemeSetting::Light, &mut state);
        assert_eq!(painted.available, NARROWEST);
        assert!(
            MIN_TABLE_WIDTH <= painted.available,
            "startup table needs {MIN_TABLE_WIDTH} but the window gives {}",
            painted.available
        );
        assert_eq!(painted.rows, 4);
    }

    #[test]
    fn nothing_paints_outside_the_panel_at_either_window_size() {
        for theme_setting in [ThemeSetting::Light, ThemeSetting::Dark] {
            for (width, height) in [(1280.0, 800.0), (960.0, 600.0)] {
                let mut state = StartupUiState::default();
                state.set_listing(listing());
                let painted = paint(width, height, theme_setting, &mut state);
                assert!(
                    painted.escaped.is_empty(),
                    "{theme_setting:?} {width}x{height} painted outside the panel: {:?}",
                    painted.escaped
                );
                assert!(
                    painted.clipped.is_empty(),
                    "{theme_setting:?} {width}x{height} clipped text: {:?}",
                    painted.clipped
                );
                assert_eq!(painted.rows, 4);
            }
        }
    }

    #[test]
    fn nothing_clips_with_search_and_chips_active() {
        for theme_setting in [ThemeSetting::Light, ThemeSetting::Dark] {
            let mut state = StartupUiState::default();
            state.set_listing(listing());
            state.query = "adobe".to_owned();
            state.filters = StartupFilters {
                enabled: Some(false),
                scope: Some(StartupScope::Machine),
            };
            state.sort = StartupSort {
                column: StartupSortColumn::Command,
                direction: crate::state::sort::SortDirection::Desc,
            };
            let painted = paint(960.0, 600.0, theme_setting, &mut state);
            assert!(
                painted.escaped.is_empty(),
                "{theme_setting:?} painted outside the panel with filters active: {:?}",
                painted.escaped
            );
            assert!(
                painted.clipped.is_empty(),
                "{theme_setting:?} clipped text with filters active: {:?}",
                painted.clipped
            );
            // One Machine + disabled row survives the chips and matches "adobe".
            assert_eq!(painted.rows, 1);
        }
    }

    #[test]
    fn a_query_that_matches_nothing_paints_the_empty_state() {
        let mut state = StartupUiState::default();
        state.set_listing(listing());
        state.query = "no-such-entry".to_owned();
        let painted = paint(960.0, 600.0, ThemeSetting::Light, &mut state);
        assert_eq!(painted.rows, 0);
        assert!(painted.escaped.is_empty());
    }

    fn select_first(state: &mut StartupUiState, count: usize) -> Vec<String> {
        let ids: Vec<String> = state
            .listing
            .as_ref()
            .expect("a listing")
            .entries
            .iter()
            .take(count)
            .map(|entry| entry.id.clone())
            .collect();
        for id in &ids {
            state.selection.toggle(id);
        }
        ids
    }

    #[test]
    fn selection_bar_and_ownership_link_paint_in_both_themes() {
        for theme_setting in [ThemeSetting::Light, ThemeSetting::Dark] {
            let mut state = StartupUiState::default();
            state.set_listing(listing());
            // Spotify (User) and OneDrive (Machine): the skip line is live.
            select_first(&mut state, 2);
            assert_eq!(state.selection.count(), 2);

            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            let mut applied_theme = None;
            let mut applied_dark = None;
            theme::apply(&ctx, theme_setting, &mut applied_theme, &mut applied_dark);
            let (commands, _events) = mpsc::channel();
            let mut actions: Vec<StartupAction> = Vec::new();
            let index = owners();
            let mut output = None;
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 600.0),
                    )),
                    ..Default::default()
                };
                output = Some(ctx.run_ui(input, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            show(ui, &mut state, &commands, false, &index, &mut actions);
                        });
                }));
            }
            let output = output.expect("two passes paint the view");
            let labels: Vec<String> = crate::test_support::texts(&output.shapes)
                .into_iter()
                .map(|(label, _)| label)
                .collect();
            for expected in [
                "2 selected",
                "Enable selected",
                "Disable selected",
                "Delete selected",
                "Clear",
                "Restart as admin",
            ] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "{theme_setting:?} did not paint {expected:?}: {labels:?}"
                );
            }
            assert!(
                labels.iter().any(|label| label == "Spotify"),
                "{theme_setting:?} did not paint the owning app: {labels:?}"
            );
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("machine-wide entry needs administrator")),
                "{theme_setting:?} did not state the elevation skip: {labels:?}"
            );
            // Nothing runs away from the panel with the bar on screen.
            let escaped = crate::test_support::text_past(&output.shapes, 948.0);
            assert!(
                escaped.is_empty(),
                "{theme_setting:?} painted past the panel: {escaped:?}"
            );
            assert_eq!(state.selection.count(), 2, "a repaint keeps the selection");
        }
    }

    /// Clicks the first painted control whose label matches, returning the events
    /// the view pushed and the commands it sent.
    fn click_label(
        state: &mut StartupUiState,
        label: &str,
    ) -> (Vec<StartupAction>, Vec<GuiCommand>) {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let index = owners();
        let (commands, sent) = mpsc::channel();
        let mut actions: Vec<StartupAction> = Vec::new();

        let mut frame = |state: &mut StartupUiState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        show(ui, state, &commands, false, &index, &mut actions);
                    });
            })
        };

        let output = frame(state, Vec::new());
        let position = crate::test_support::texts(&output.shapes)
            .into_iter()
            .find(|(text, _)| text == label)
            .map(|(_, rect)| rect.center())
            .expect("the control paints its label");
        frame(state, vec![egui::Event::PointerMoved(position)]);
        for pressed in [true, false] {
            frame(
                state,
                vec![egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        (actions, sent.try_iter().collect())
    }

    #[test]
    fn enabling_the_selection_sends_one_command_per_permitted_row() {
        let mut state = StartupUiState::default();
        state.set_listing(listing());
        let ids = select_first(&mut state, 2);

        let (actions, commands) = click_label(&mut state, "Enable selected");

        // Spotify only: OneDrive is machine-wide and RBU is not elevated here.
        assert_eq!(commands.len(), 1, "one command per permitted row");
        match &commands[0] {
            GuiCommand::SetStartup { id, enabled } => {
                assert_eq!(id, &ids[0]);
                assert!(enabled, "Enable selected must ask for enabled = true");
            }
            _ => panic!("only SetStartup may be sent by a bulk enable"),
        }
        assert!(state.busy, "the bar locks the rows while the worker runs");
        let summary = actions
            .iter()
            .find_map(|action| match action {
                StartupAction::Status(text) => Some(text.clone()),
                _ => None,
            })
            .expect("the click reports what it did");
        assert_eq!(
            summary,
            "Enabled 1 · skipped 1 machine-wide entry, restart as administrator to change them"
        );
    }

    #[test]
    fn deleting_the_selection_asks_the_confirmation_for_permitted_rows_only() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut state = StartupUiState::default();
        state.set_listing(listing());
        let ids = select_first(&mut state, 2);
        let index = owners();
        let (commands, _events) = mpsc::channel();
        let mut actions: Vec<StartupAction> = Vec::new();

        let mut frame = |state: &mut StartupUiState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        show(ui, state, &commands, false, &index, &mut actions);
                    });
            })
        };

        let output = frame(&mut state, Vec::new());
        let position = crate::test_support::texts(&output.shapes)
            .into_iter()
            .find(|(label, _)| label == "Delete selected")
            .map(|(_, rect)| rect.center())
            .expect("the bar paints its delete action");
        frame(&mut state, vec![egui::Event::PointerMoved(position)]);
        for pressed in [true, false] {
            frame(
                &mut state,
                vec![egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }

        // OneDrive is machine-wide, so an unelevated RBU asks for Spotify alone.
        assert_eq!(
            state.delete_targets,
            vec![ids[0].clone()],
            "the confirmation covers only the rows this run may delete"
        );
    }

    #[test]
    fn an_empty_listing_paints_the_empty_hint() {
        let mut state = StartupUiState::default();
        state.set_listing(StartupListing::default());
        let painted = paint(960.0, 600.0, ThemeSetting::Dark, &mut state);
        assert_eq!(painted.rows, 0);
        assert!(painted.escaped.is_empty());
    }

    #[test]
    fn keyboard_focus_walks_the_visible_rows_and_clamps() {
        let mut state = StartupUiState::default();
        state.set_listing(listing());

        // Down from no focus starts on the first row and asks for a scroll each
        // step; four rows means four distinct landings.
        let mut seen = Vec::new();
        for _ in 0..4 {
            let id = state.step_focus(1).expect("a visible startup row");
            assert_eq!(
                state.scroll_to.as_deref(),
                Some(id.as_str()),
                "every keyboard step requests a one-shot scroll"
            );
            assert_eq!(state.focused.as_deref(), Some(id.as_str()));
            if seen.last() != Some(&id) {
                seen.push(id);
            }
        }
        assert_eq!(seen.len(), 4, "each step landed on a new row");

        let last = state.step_focus(1);
        assert_eq!(last, state.focused, "Down clamps on the last row");
        assert_eq!(
            state.focused_row(),
            Some(3),
            "the focus stays on the last of the four rows"
        );

        // Up clamps at the top the same way.
        for _ in 0..6 {
            state.step_focus(-1);
        }
        let top = state.focused.clone();
        assert_eq!(state.step_focus(-1), top, "Up clamps on the first row");
        assert_eq!(state.focused_row(), Some(0));
    }

    #[test]
    fn keyboard_focus_restarts_when_a_filter_hides_the_target() {
        let mut state = StartupUiState::default();
        state.set_listing(listing());
        state.step_focus(1).expect("first row focused");

        // Only the Adobe entry survives this query.
        state.query = "adobe".into();
        let id = state.step_focus(1).expect("the remaining row");
        assert_eq!(state.focused.as_deref(), Some(id.as_str()));
        assert_eq!(state.focused_row(), Some(0));
    }

    #[test]
    fn keyboard_focus_on_an_empty_listing_stays_absent() {
        let mut state = StartupUiState::default();
        assert_eq!(state.step_focus(1), None);
        state.set_listing(StartupListing::default());
        state.step_focus(1);
        assert_eq!(state.focused, None);
        assert_eq!(state.scroll_to, None);
    }

    #[test]
    fn the_keyboard_scroll_request_is_consumed_by_one_paint() {
        let mut state = StartupUiState::default();
        state.set_listing(listing());
        let id = state.step_focus(1).expect("row");
        assert_eq!(state.scroll_to.as_deref(), Some(id.as_str()));

        let _ = paint(960.0, 600.0, ThemeSetting::Light, &mut state);

        assert_eq!(
            state.scroll_to, None,
            "a manual scroll after the keyboard step must not be fought"
        );
        assert_eq!(state.focused.as_deref(), Some(id.as_str()));
    }
}
