use std::sync::mpsc::Sender;

use egui::{Align, Context, CornerRadius, Layout, Margin, Rect, RichText, Sense, Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use rbu_core::{StartupEntry, StartupListing, StartupScope, StartupSource};

use crate::state::startup::{
    scope_label, source_label, StartupFilters, StartupSort, StartupSortColumn, StartupView,
};
use crate::theme::{self, PillTone};
use crate::ui::toolbar::search_field;
use crate::ui::{
    badge, category_pill, danger_button, danger_ghost_button, fluent_checkbox, ghost_button,
    neutral_toggle_chip, notice, sort_chevron, Tone,
};
use crate::worker::GuiCommand;

/// Row cell height. `egui_extras` adds `item_spacing.y`, which the table scope
/// zeroes, so this is the exact 34px pitch the Applications table uses.
const ROW_HEIGHT: f32 = 34.0;
const HEADER_HEIGHT: f32 = 32.0;
const AVATAR_SIZE: f32 = 20.0;
const COLUMN_GAP: f32 = 8.0;
const ENABLED_WIDTH: f32 = 70.0;
/// Left inset that keeps the row checkbox off the card's rounded corner.
const CHECKBOX_INSET: f32 = 10.0;
const NAME_MIN: f32 = 130.0;
const COMMAND_MIN: f32 = 220.0;
const SOURCE_MIN: f32 = 76.0;
const SCOPE_MIN: f32 = 82.0;
const DELETE_WIDTH: f32 = 80.0;
/// Narrowest table this layout needs, inter-column gaps included. The central
/// panel gives 936px at the 960px minimum window width.
pub const MIN_TABLE_WIDTH: f32 = ENABLED_WIDTH
    + NAME_MIN
    + COMMAND_MIN
    + SOURCE_MIN
    + SCOPE_MIN
    + DELETE_WIDTH
    + 5.0 * COLUMN_GAP;

/// Actions the Startup view hands back to `App` so this module stays free of
/// clipboard, status-bar and worker plumbing.
pub enum StartupAction {
    Copy { label: String, text: String },
    OpenLocation { command: String },
}

/// Row-level requests collected during a paint, applied once the table is done.
#[derive(Default)]
struct RowOutcome {
    focus: Option<String>,
    toggle: Option<(String, bool)>,
    delete: Option<String>,
    refresh: bool,
    sort: Option<StartupSortColumn>,
}

#[derive(Default)]
pub struct StartupUiState {
    pub listing: Option<StartupListing>,
    pub loading: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub delete_target: Option<String>,
    pub query: String,
    pub filters: StartupFilters,
    pub sort: StartupSort,
    pub focus_search: bool,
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
fn source_tone(source: StartupSource) -> PillTone {
    match source {
        StartupSource::Run | StartupSource::RunOnce => PillTone::Quiet,
        StartupSource::StartupFolder | StartupSource::ScheduledTask => PillTone::Accent,
    }
}

fn scope_tone(scope: StartupScope) -> PillTone {
    match scope {
        StartupScope::User => PillTone::Quiet,
        StartupScope::Machine => PillTone::Accent,
    }
}

pub fn show(
    ui: &mut Ui,
    state: &mut StartupUiState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    actions: &mut Vec<StartupAction>,
) {
    let tokens = *theme::tokens(ui);
    header(ui, state, commands, &tokens);
    ui.add_space(8.0);

    if let Some(error) = &state.error {
        notice(ui, Tone::Danger, error);
        ui.add_space(8.0);
    }

    let Some(listing) = &state.listing else {
        loading_card(ui, &tokens);
        return;
    };
    if !listing.failures.is_empty() {
        warnings(ui, listing, &tokens);
        ui.add_space(8.0);
    }

    toolbar(ui, state);

    let total = state
        .listing
        .as_ref()
        .map_or(0, |listing| listing.entries.len());
    if total == 0 {
        empty_hint(ui);
        return;
    }

    state.sync_view();
    if state.view.indices().is_empty() {
        filtered_empty(ui, state, &tokens);
        return;
    }
    state.prune_focus();

    ui.add_space(6.0);
    let indices = state.view.indices();
    let entries: &[StartupEntry] = state
        .listing
        .as_ref()
        .map_or(&[], |listing| listing.entries.as_slice());
    // One-shot: a keyboard step scrolls this frame and never again, so a manual
    // mouse scroll is not immediately undone.
    let scroll_to = state.scroll_to.take();
    let focused = state.focused.clone();
    let outcome = table(
        ui,
        TableView {
            indices,
            entries,
            sort: state.sort,
            busy: state.busy,
            elevated,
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
    if let Some((id, enabled)) = outcome.toggle {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::SetStartup { id, enabled });
    }
    if let Some(id) = outcome.delete {
        state.delete_target = Some(id);
    }
}

fn header(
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

fn loading_card(ui: &mut Ui, tokens: &theme::Tokens) {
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

fn warnings(ui: &mut Ui, listing: &StartupListing, tokens: &theme::Tokens) {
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

fn toolbar(ui: &mut Ui, state: &mut StartupUiState) {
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

fn filtered_empty(ui: &mut Ui, state: &mut StartupUiState, tokens: &theme::Tokens) {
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

/// Everything one paint of the startup table needs, grouped so the signature
/// stays readable.
struct TableView<'a> {
    indices: &'a [usize],
    entries: &'a [StartupEntry],
    sort: StartupSort,
    busy: bool,
    elevated: bool,
    focused: Option<&'a str>,
    scroll_to: Option<&'a str>,
}

fn table(ui: &mut Ui, view: TableView<'_>, actions: &mut Vec<StartupAction>) -> RowOutcome {
    let TableView {
        indices,
        entries,
        sort,
        busy,
        elevated,
        focused,
        scroll_to,
    } = view;
    let tokens = *theme::tokens(ui);
    let mut outcome = RowOutcome::default();
    let mut header_bottom = None;

    // Rows are click targets, not text: dragging must never select cell text.
    ui.style_mut().interaction.selectable_labels = false;

    let card = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::ZERO);
    card.show(ui, |ui| {
        // Flush rows: the 34px cell height is the whole row pitch.
        ui.spacing_mut().item_spacing.y = 0.0;
        // Content rect, already 1px inside the card stroke: the header band and
        // every divider stay off the rounded border.
        let table_rect = ui.max_rect();
        // Header band sits inside the card stroke; only its top corners round.
        ui.painter().rect_filled(
            Rect::from_min_size(table_rect.min, Vec2::new(table_rect.width(), HEADER_HEIGHT)),
            egui::CornerRadius {
                nw: 7,
                ne: 7,
                sw: 0,
                se: 0,
            },
            tokens.surface_subtle,
        );

        let scroll_row =
            scroll_to.and_then(|id| indices.iter().position(|index| entries[*index].id == id));
        let mut builder = TableBuilder::new(ui)
            .id_salt("startup-table")
            .striped(false)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(ENABLED_WIDTH))
            .column(Column::initial(190.0).at_least(NAME_MIN).clip(true))
            .column(Column::remainder().at_least(COMMAND_MIN).clip(true))
            .column(Column::initial(96.0).at_least(SOURCE_MIN))
            .column(Column::initial(92.0).at_least(SCOPE_MIN))
            .column(Column::exact(DELETE_WIDTH));
        // `None` keeps a keyboard step from re-centering the view; only an
        // off-screen row scrolls.
        if let Some(row) = scroll_row {
            builder = builder.scroll_to_row(row, None);
        }
        builder
            .header(HEADER_HEIGHT, |mut header| {
                for column in [
                    StartupSortColumn::Enabled,
                    StartupSortColumn::Name,
                    StartupSortColumn::Command,
                    StartupSortColumn::Source,
                    StartupSortColumn::Scope,
                ] {
                    header.col(|ui| {
                        if sortable_header(ui, column, sort) {
                            outcome.sort = Some(column);
                        }
                    });
                }
                header.col(|_| {});
                header_bottom = Some(header.response().rect.bottom());
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, indices.len(), |mut row| {
                    let entry = &entries[indices[row.index()]];
                    let id = entry.id.clone();
                    let dim = !entry.enabled;
                    // The focused row renders with the same selection fill the
                    // Applications table uses, so Up/Down has a visible target.
                    row.set_selected(focused == Some(id.as_str()));

                    row.col(|ui| {
                        divider(ui, table_rect, &tokens);
                        ui.add_space(CHECKBOX_INSET);
                        let response = ui
                            .add_enabled_ui(!busy, |ui| {
                                fluent_checkbox(ui, entry.enabled, false, "Enable startup entry")
                            })
                            .inner;
                        if response.clicked() {
                            outcome.toggle = Some((id.clone(), !entry.enabled));
                        }
                    });
                    row.col(|ui| {
                        avatar(ui, &entry.name, dim);
                        // Disabled rows drop weight and the tinted tile rather than
                        // the text color, which would fail 4.5:1 on row hover.
                        let text = if dim {
                            RichText::new(&entry.name)
                                .size(12.5)
                                .color(tokens.text_muted)
                        } else {
                            theme::semibold(&entry.name, 12.5)
                        };
                        ui.add(egui::Label::new(text).truncate())
                            .on_hover_text(name_tooltip(entry));
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&entry.command)
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text_muted),
                            )
                            .wrap_mode(egui::TextWrapMode::Truncate),
                        )
                        .on_hover_text(&entry.command);
                    });
                    row.col(|ui| {
                        category_pill(
                            ui,
                            source_label(entry.source),
                            source_tone(entry.source),
                            entry.source.label(),
                        );
                    });
                    row.col(|ui| {
                        category_pill(
                            ui,
                            scope_label(entry.scope),
                            scope_tone(entry.scope),
                            if entry.scope == StartupScope::Machine {
                                "Applies to every user"
                            } else {
                                "Applies to this user"
                            },
                        );
                    });
                    row.col(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            delete_button(ui, entry, busy, elevated);
                        });
                    });

                    let response = row.response();
                    if response.clicked() {
                        // Clicking a row seats the keyboard focus there, so the
                        // arrows continue from what the user last touched.
                        outcome.focus = Some(id.clone());
                    }
                    response.context_menu(|ui| {
                        let label = if entry.enabled { "Disable" } else { "Enable" };
                        if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                            outcome.toggle = Some((id.clone(), !entry.enabled));
                            ui.close();
                        }
                        ui.menu_button("Copy", |ui| {
                            copy_item(ui, "Name", "name", Some(&entry.name), actions);
                            copy_item(ui, "Command", "command", Some(&entry.command), actions);
                            copy_item(
                                ui,
                                "Location / Key",
                                "location",
                                Some(&entry.location),
                                actions,
                            );
                        });
                        if ui.button("Open file location").clicked() {
                            actions.push(StartupAction::OpenLocation {
                                command: entry.command.clone(),
                            });
                            ui.close();
                        }
                        if ui.button("Reload list").clicked() {
                            outcome.refresh = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(!busy, egui::Button::new("Delete entry…"))
                            .clicked()
                        {
                            outcome.delete = Some(id.clone());
                            ui.close();
                        }
                    });
                });
            });

        if let Some(bottom) = header_bottom {
            let y = (bottom - 0.5).round();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(table_rect.left(), y),
                    egui::pos2(table_rect.right(), y + 1.0),
                ),
                0.0,
                tokens.border,
            );
        }
    });

    outcome
}

/// One sortable header cell.
///
/// Built on [`egui::Button`] so the header keeps the platform's keyboard focus,
/// Space/Enter activation and AccessKit role; the active column adds a painted
/// chevron so the arrow never depends on a glyph being present in the font.
fn sortable_header(ui: &mut Ui, column: StartupSortColumn, sort: StartupSort) -> bool {
    let tokens = *theme::tokens(ui);
    let active = sort.column == column;
    let color = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    let label = RichText::new(column.label())
        .font(egui::FontId::new(11.0, theme::semibold_family()))
        .color(color);
    let response = ui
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
            ui.spacing_mut().button_padding = Vec2::new(4.0, 3.0);
            ui.add(
                egui::Button::new(label)
                    .frame(true)
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(0.0, 22.0)),
            )
        })
        .inner;
    if active {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover());
        sort_chevron(ui, rect, sort.direction.is_ascending(), tokens.text);
    }
    response
        .on_hover_text(format!("Sort by {}", column.label()))
        .clicked()
}

fn name_tooltip(entry: &StartupEntry) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        entry.name,
        entry.source.label(),
        scope_label(entry.scope),
        entry.location
    )
}

/// Tinted initial tile, matching the Applications table's fallback icon. The
/// disabled variant drops to a neutral tile so enabled rows stay scannable.
fn avatar(ui: &mut Ui, name: &str, dim: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(AVATAR_SIZE), Sense::hover());
    let tokens = theme::tokens(ui);
    let (background, foreground) = if dim {
        (tokens.sunken, tokens.text_muted)
    } else {
        theme::icon_tint(ui.visuals().dark_mode, name)
    };
    ui.painter().rect_filled(rect, 6.0, background);
    let initial = name
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::new(AVATAR_SIZE * 0.52, theme::semibold_family()),
        foreground,
    );
}

/// Compact ghost-danger row action. Machine-wide entries cannot be deleted
/// without administrator rights, so the button says so instead of failing.
fn delete_button(ui: &mut Ui, entry: &StartupEntry, busy: bool, elevated: bool) {
    let blocked = entry.scope == StartupScope::Machine && !elevated;
    let tooltip = if blocked {
        "Restart RBU as administrator to delete machine-wide entries"
    } else {
        "Delete this startup entry"
    };
    ui.add_enabled_ui(!busy && !blocked, |ui| danger_ghost_button(ui, "Delete"))
        .inner
        .on_hover_text(tooltip)
        .on_disabled_hover_text(tooltip);
}

fn divider(ui: &Ui, table_rect: Rect, tokens: &theme::Tokens) {
    let rect = ui.max_rect();
    let clip = ui.clip_rect();
    let y = (rect.bottom() - 1.0).round();
    let line = Rect::from_min_max(
        egui::pos2(table_rect.left(), y),
        egui::pos2(table_rect.right(), y + 1.0),
    );
    let viewport = Rect::from_min_max(
        egui::pos2(table_rect.left(), clip.top()),
        egui::pos2(table_rect.right(), clip.bottom()),
    );
    if line.intersects(viewport) {
        ui.painter()
            .with_clip_rect(viewport)
            .rect_filled(line, 0.0, tokens.divider);
    }
}

/// Menu entry that copies one value; empty values stay visible but disabled.
fn copy_item(
    ui: &mut Ui,
    label: &str,
    noun: &str,
    value: Option<&str>,
    actions: &mut Vec<StartupAction>,
) {
    let value = value.filter(|value| !value.trim().is_empty());
    if ui
        .add_enabled(value.is_some(), egui::Button::new(label))
        .clicked()
    {
        if let Some(value) = value {
            actions.push(StartupAction::Copy {
                label: noun.to_owned(),
                text: value.to_owned(),
            });
        }
        ui.close();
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
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let name = state
        .listing
        .as_ref()
        .and_then(|listing| listing.entries.iter().find(|entry| entry.id == id))
        .map(|entry| entry.name.clone());
    let mut confirm = false;
    let modal = egui::Modal::new(egui::Id::new("rbu-startup-delete-modal"))
        .backdrop_color(egui::Color32::from_black_alpha(120))
        .frame(
            egui::Frame::new()
                .fill(tokens.surface)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(8)
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(theme::semibold("Delete startup entry?", 16.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new("This removes the entry from the system.")
                    .size(12.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(6.0);
            if let Some(name) = &name {
                ui.label(theme::semibold(name, 13.0));
                ui.add_space(2.0);
            }
            ui.label(
                RichText::new(&id)
                    .font(egui::FontId::monospace(11.5))
                    .color(tokens.text_muted),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "Delete").clicked() {
                    confirm = true;
                }
                if ghost_button(ui, "Cancel").clicked() {
                    ui.close();
                }
            });
        });
    if confirm {
        state.busy = true;
        state.error = None;
        let _ = commands.send(GuiCommand::DeleteStartup { id });
        state.delete_target = None;
    } else if modal.should_close() {
        state.delete_target = None;
    }
}

pub fn empty_hint(ui: &mut Ui) {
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

#[cfg(test)]
mod tests {
    use super::{show, StartupAction, StartupUiState, MIN_TABLE_WIDTH};
    use crate::state::settings::ThemeSetting;
    use crate::state::startup::{StartupFilters, StartupSort, StartupSortColumn};
    use crate::theme;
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
                        show(ui, state, &commands, false, &mut actions);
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
