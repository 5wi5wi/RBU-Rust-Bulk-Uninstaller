//! Uninstall History modal: recorded removals and the space they reclaimed.

use egui::{Align, CornerRadius, Id, Layout, Margin, Rect, RichText, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

use crate::state::history::{
    format_timestamp, RemovalOutcome, UninstallHistory, UninstallHistoryEntry,
};
use crate::state::view_model::format_size;
use crate::theme;
use crate::ui::toolbar::filter_field;
use crate::ui::{
    badge, danger_button, danger_ghost_button, ghost_button, hairline, notice, primary_button,
    secondary_button, Tone,
};

/// Wider than the other modals because the history table needs five columns.
const MODAL_MAX_WIDTH: f32 = 680.0;
const MODAL_MIN_WIDTH: f32 = 420.0;
const TABLE_HEIGHT: f32 = 300.0;
const HEADER_HEIGHT: f32 = 32.0;
const ROW_HEIGHT: f32 = 34.0;
const DATE_WIDTH: f32 = 108.0;
const SOURCE_WIDTH: f32 = 96.0;
const RECLAIMED_WIDTH: f32 = 92.0;
const OUTCOME_WIDTH: f32 = 122.0;
/// Leading inset of the first table column, shared with the app table's gutter.
const CELL_INSET: f32 = 10.0;

/// Open/closed state plus the transient bits the modal owns.
#[derive(Default)]
pub struct HistoryUiState {
    pub open: bool,
    pub query: String,
    /// First click on `Clear history` arms the inline confirmation.
    pub clear_armed: bool,
    pub error: Option<String>,
    /// Filtered row indices, rebuilt only when the query or the data changes.
    visible: Vec<usize>,
    visible_query: String,
    visible_generation: u64,
}

impl HistoryUiState {
    /// Open with a clean filter and an unarmed clear action.
    pub fn begin(&mut self) {
        self.open = true;
        self.query.clear();
        self.clear_armed = false;
        self.error = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.clear_armed = false;
    }

    /// Row indices that match `query`.
    ///
    /// The modal repaints on every pointer move, so the filter must not re-run
    /// unless the query or the history actually changed.
    fn visible(&mut self, history: &UninstallHistory) -> &[usize] {
        let stale =
            self.visible_generation != history.generation() || self.visible_query != self.query;
        if stale {
            let query = self.query.trim().to_lowercase();
            self.visible.clear();
            self.visible.extend(
                history
                    .entries()
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| entry.matches_lower(&query))
                    .map(|(index, _)| index),
            );
            self.visible_query = self.query.clone();
            self.visible_generation = history.generation();
        }
        &self.visible
    }
}

pub fn show(ctx: &egui::Context, state: &mut HistoryUiState, history: &mut UninstallHistory) {
    if !state.open {
        return;
    }
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(16.0);
    let viewport_width = ctx.content_rect().width();
    let width = (viewport_width - 96.0).clamp(MODAL_MIN_WIDTH, MODAL_MAX_WIDTH);

    let modal = egui::Modal::new(Id::new("rbu-uninstall-history-modal"))
        .frame(frame)
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.label(theme::semibold("Uninstall history", 16.0));

            ui.add_space(8.0);
            summary(ui, history, tokens);

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                filter_field(
                    ui,
                    Id::new("rbu-history-filter"),
                    &mut state.query,
                    "Filter history…",
                );
                if !state.query.is_empty() && ghost_button(ui, "Clear filter").clicked() {
                    state.query.clear();
                }
            });

            let indices: Vec<usize> = state.visible(history).to_vec();
            let entries = history.entries();
            let visible: Vec<&UninstallHistoryEntry> =
                indices.iter().map(|index| &entries[*index]).collect();

            ui.add_space(8.0);
            if visible.is_empty() {
                empty_state(ui, state, tokens);
            } else {
                table(ui, &visible, tokens);
            }

            if let Some(error) = &state.error {
                ui.add_space(6.0);
                notice(ui, Tone::Danger, error);
            }

            // Pinned footer: neither action scrolls with the table.
            ui.add_space(10.0);
            hairline(ui, tokens.divider);
            ui.add_space(8.0);
            footer(ui, state, history, tokens);
        });

    if modal.should_close() {
        state.close();
    }
}

fn summary(ui: &mut egui::Ui, history: &UninstallHistory, tokens: &theme::Tokens) {
    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                stat(
                    ui,
                    history.total_removals().to_string(),
                    "recorded removals",
                    tokens,
                );
                ui.add_space(32.0);
                stat(
                    ui,
                    format_size(Some(history.total_reclaimed())),
                    "estimated space reclaimed",
                    tokens,
                );
            });
        });
}

fn stat(ui: &mut egui::Ui, value: String, label: &str, tokens: &theme::Tokens) {
    ui.vertical(|ui| {
        ui.label(theme::semibold(value, 16.0).color(tokens.text));
        ui.label(RichText::new(label).size(11.0).color(tokens.text_faint));
    });
}

fn table(ui: &mut egui::Ui, entries: &[&UninstallHistoryEntry], tokens: &theme::Tokens) {
    let compact = ui.available_width() < 600.0;
    let (date, source, reclaimed, outcome, gap) = if compact {
        (92.0, 72.0, 76.0, 96.0, 6.0)
    } else {
        (
            DATE_WIDTH,
            SOURCE_WIDTH,
            RECLAIMED_WIDTH,
            OUTCOME_WIDTH,
            10.0,
        )
    };
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(gap, 0.0);
            ui.style_mut().interaction.selectable_labels = false;

            let card = ui.max_rect();
            let band = Rect::from_min_size(card.min, Vec2::new(card.width(), HEADER_HEIGHT));
            ui.painter().rect_filled(
                band,
                CornerRadius {
                    nw: 7,
                    ne: 7,
                    sw: 0,
                    se: 0,
                },
                tokens.surface_subtle,
            );

            TableBuilder::new(ui)
                .id_salt("uninstall-history-table")
                .striped(false)
                .resizable(false)
                .auto_shrink([false, true])
                .max_scroll_height(TABLE_HEIGHT)
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::exact(date))
                .column(Column::remainder().clip(true))
                .column(Column::exact(source))
                .column(Column::exact(reclaimed))
                .column(Column::exact(outcome))
                .header(HEADER_HEIGHT, |mut header| {
                    header.col(|ui| {
                        // Match the app table's leading inset so the first column
                        // never starts on the card stroke.
                        ui.add_space(CELL_INSET);
                        header_label(ui, "Date (UTC)", tokens, false);
                    });
                    header.col(|ui| header_label(ui, "Application", tokens, false));
                    header.col(|ui| header_label(ui, "Source", tokens, false));
                    header.col(|ui| header_label(ui, "Reclaimed", tokens, true));
                    header.col(|ui| header_label(ui, "Outcome", tokens, false));
                })
                .body(|body| {
                    body.rows(ROW_HEIGHT, entries.len(), |mut row| {
                        let entry = entries[row.index()];
                        row.col(|ui| {
                            row_divider(ui, card, tokens);
                            ui.add_space(CELL_INSET);
                            ui.label(
                                RichText::new(format_timestamp(entry.timestamp))
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text_muted),
                            );
                        });
                        row.col(|ui| {
                            let details = details(entry);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&entry.display_name)
                                        .size(12.5)
                                        .color(tokens.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(details);
                        });
                        row.col(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&entry.source)
                                        .size(11.5)
                                        .color(tokens.text_muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&entry.source);
                        });
                        row.col(|ui| {
                            // Right-aligned numeric cell painted exactly, with the
                            // same gutter as its header; an RTL label would overshoot
                            // the cell clip.
                            let text = format_size(Some(entry.reclaimed_bytes));
                            let galley = ui.painter().layout_no_wrap(
                                text,
                                egui::FontId::monospace(11.5),
                                tokens.text,
                            );
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 16.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().galley(
                                egui::pos2(
                                    rect.right() - crate::ui::table::SIZE_GUTTER - galley.size().x,
                                    rect.center().y - galley.size().y / 2.0,
                                ),
                                galley,
                                tokens.text,
                            );
                        });
                        row.col(|ui| outcome_cell(ui, entry.outcome, tokens));
                    });
                });
        });
}

/// Opaque per-row hairline, painted inside the first cell so it spans the card.
fn row_divider(ui: &egui::Ui, card: Rect, tokens: &theme::Tokens) {
    let rect = ui.max_rect();
    let clip = ui.clip_rect();
    let y = (rect.bottom() - 1.0).round();
    let line = Rect::from_min_max(
        egui::pos2(card.left(), y),
        egui::pos2(card.right(), y + 1.0),
    );
    let viewport = Rect::from_min_max(
        egui::pos2(card.left(), clip.top()),
        egui::pos2(card.right(), clip.bottom()),
    );
    if line.intersects(viewport) {
        ui.painter()
            .with_clip_rect(viewport)
            .rect_filled(line, 0.0, tokens.divider);
    }
}

fn header_label(ui: &mut egui::Ui, text: &str, tokens: &theme::Tokens, right: bool) {
    let font = egui::FontId::new(11.0, theme::semibold_family());
    if right {
        // Painted right-aligned: an RTL label inside a table cell overshoots
        // the cell clip.
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, tokens.text_muted);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), egui::Sense::hover());
        ui.painter().galley(
            egui::pos2(
                rect.right() - crate::ui::table::SIZE_GUTTER - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            tokens.text_muted,
        );
    } else {
        ui.label(RichText::new(text).font(font).color(tokens.text_muted));
    }
}

fn outcome_cell(ui: &mut egui::Ui, outcome: RemovalOutcome, tokens: &theme::Tokens) {
    // Exception-only badges: a normal removal stays quiet text.
    match outcome {
        RemovalOutcome::Uninstalled => {
            ui.label(
                RichText::new(outcome.label())
                    .size(11.0)
                    .color(tokens.text_faint),
            );
        }
        RemovalOutcome::DeadEntryRemoved => {
            ui.label(
                RichText::new("Dead entry")
                    .size(11.0)
                    .color(tokens.text_faint),
            )
            .on_hover_text("Dead uninstall registry key removed; no app bytes to reclaim");
        }
        RemovalOutcome::PartialCleanup => {
            badge(
                ui,
                outcome.label(),
                Tone::Warning,
                "The app uninstalled, but at least one leftover could not be removed",
            );
        }
        RemovalOutcome::Failed => {
            badge(
                ui,
                outcome.label(),
                Tone::Danger,
                "The uninstaller failed; nothing was reclaimed",
            );
        }
    }
}

fn details(entry: &UninstallHistoryEntry) -> String {
    let mut parts = vec![entry.display_name.clone()];
    if let Some(publisher) = &entry.publisher {
        parts.push(publisher.clone());
    }
    if let Some(version) = &entry.version {
        parts.push(format!("v{version}"));
    }
    parts.push(format!(
        "{} reclaimed",
        format_size(Some(entry.reclaimed_bytes))
    ));
    parts.join(" · ")
}

fn empty_state(ui: &mut egui::Ui, state: &mut HistoryUiState, tokens: &theme::Tokens) {
    let filtered = !state.query.trim().is_empty();
    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(132.0);
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                ui.label(theme::semibold(
                    if filtered {
                        "No entries match this filter"
                    } else {
                        "No uninstall history yet"
                    },
                    14.0,
                ));
                ui.add_space(2.0);
                if filtered {
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Try a different application, publisher, source, or outcome.",
                            )
                            .size(12.0)
                            .color(tokens.text_muted),
                        )
                        .wrap(),
                    );
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Completed uninstalls and dead registry removals appear here.",
                            )
                            .size(12.0)
                            .color(tokens.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("Stored beside gui-state.json.")
                                .size(12.0)
                                .color(tokens.text_faint),
                        )
                        .wrap(),
                    );
                }
                if filtered {
                    ui.add_space(10.0);
                    if secondary_button(ui, "Clear filter").clicked() {
                        state.query.clear();
                    }
                }
            });
        });
}

fn footer(
    ui: &mut egui::Ui,
    state: &mut HistoryUiState,
    history: &mut UninstallHistory,
    tokens: &theme::Tokens,
) {
    ui.horizontal(|ui| {
        if state.clear_armed {
            if danger_button(ui, "Confirm clear").clicked() {
                match history.clear() {
                    Ok(()) => {
                        state.clear_armed = false;
                        state.error = None;
                        state.query.clear();
                    }
                    Err(error) => {
                        state.clear_armed = false;
                        state.error = Some(format!("Could not clear uninstall history: {error}"));
                    }
                }
            }
            if ghost_button(ui, "Keep").clicked() {
                state.clear_armed = false;
            }
        } else if ui
            .add_enabled_ui(!history.entries().is_empty(), |ui| {
                danger_ghost_button(ui, "Clear history")
            })
            .inner
            .on_hover_text("Delete every recorded removal; the apps are not affected")
            .clicked()
        {
            state.clear_armed = true;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, "Close").clicked() {
                state.close();
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new("Esc")
                    .font(egui::FontId::monospace(10.5))
                    .color(tokens.text_faint),
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{
        clipped_text, hairline_rects, is_opaque, paint, rects_with_radius, text_color, texts,
        THEMES,
    };
    use std::path::Path;

    fn entry(
        name: &str,
        timestamp: u64,
        bytes: u64,
        outcome: RemovalOutcome,
    ) -> UninstallHistoryEntry {
        UninstallHistoryEntry {
            timestamp,
            display_name: name.to_owned(),
            publisher: Some("Example Publisher".to_owned()),
            version: Some("1.2.3".to_owned()),
            source: "Registry".to_owned(),
            reclaimed_bytes: bytes,
            outcome,
        }
    }

    fn populated(dir: &Path) -> UninstallHistory {
        let mut history = UninstallHistory::load(dir.join("uninstall-history.json"));
        history
            .record(vec![
                entry(
                    "Ghost App",
                    1_700_000_000,
                    3_072,
                    RemovalOutcome::Uninstalled,
                ),
                entry("Broken Tool", 1_700_050_000, 0, RemovalOutcome::Failed),
                entry(
                    "Dead Key",
                    1_700_100_000,
                    0,
                    RemovalOutcome::DeadEntryRemoved,
                ),
            ])
            .unwrap();
        history
    }

    fn empty(dir: &Path) -> UninstallHistory {
        UninstallHistory::load(dir.join("uninstall-history.json"))
    }

    fn paint_modal(
        theme: ThemeSetting,
        history: &mut UninstallHistory,
        state: &mut HistoryUiState,
    ) -> Vec<egui::epaint::ClippedShape> {
        paint(900.0, 760.0, theme, |ui| {
            super::show(ui.ctx(), state, history);
        })
    }

    /// Painted audit of the populated modal in both themes: 680px radius-10 card,
    /// opaque hairlines, summary totals, tabular reclaimed column, and only the
    /// failing row carrying a toned outcome badge.
    #[test]
    fn populated_modal_matches_the_history_spec_in_both_themes() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let mut history = populated(dir.path());
            let mut state = HistoryUiState {
                open: true,
                ..HistoryUiState::default()
            };
            let shapes = paint_modal(theme_setting, &mut history, &mut state);
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let painted = texts(&shapes);
            let has = |label: &str| painted.iter().any(|(text, _)| text == label);

            let cards = rects_with_radius(&shapes, 10);
            assert!(
                cards
                    .iter()
                    .any(|rect| (rect.width() - (MODAL_MAX_WIDTH + 32.0)).abs() <= 2.0),
                "{theme_setting:?}: no 680px radius-10 modal card, got {cards:?}"
            );

            for label in [
                "Uninstall history",
                "recorded removals",
                "estimated space reclaimed",
                "3.0 KB",
                "Date (UTC)",
                "Application",
                "Source",
                "Reclaimed",
                "Outcome",
                "Ghost App",
                "Broken Tool",
                "Dead Key",
                "2023-11-14 22:13",
                "Clear history",
                "Close",
            ] {
                assert!(has(label), "{theme_setting:?}: {label:?} is not painted");
            }

            // Exception-only outcome colours: only Failed is a danger badge.
            assert_eq!(
                text_color(&shapes, "Failed"),
                Some(tokens.danger),
                "{theme_setting:?}: Failed is not a danger badge"
            );
            let quiet = text_color(&shapes, "Uninstalled")
                .unwrap_or_else(|| panic!("{theme_setting:?}: the normal outcome is missing"));
            assert_ne!(
                quiet, tokens.danger,
                "{theme_setting:?}: a normal removal must not be a danger badge"
            );
            assert_ne!(
                quiet, tokens.warning,
                "{theme_setting:?}: a normal removal must not be a warning badge"
            );

            let hairlines = hairline_rects(&shapes);
            assert!(
                !hairlines.is_empty(),
                "{theme_setting:?}: no row or footer hairlines"
            );
            for (rect, color) in hairlines {
                assert!(
                    is_opaque(color),
                    "{theme_setting:?}: translucent hairline {color:?} at {rect:?}"
                );
            }

            let clipped = clipped_text(&shapes);
            assert!(
                clipped.is_empty(),
                "{theme_setting:?}: modal text is clipped: {clipped:?}"
            );
        }
    }

    #[test]
    fn empty_modal_shows_the_empty_state_in_both_themes() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let mut history = empty(dir.path());
            let mut state = HistoryUiState {
                open: true,
                ..HistoryUiState::default()
            };
            let shapes = paint_modal(theme_setting, &mut history, &mut state);
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let painted = texts(&shapes);
            let has = |label: &str| painted.iter().any(|(text, _)| text == label);

            assert!(
                has("No uninstall history yet"),
                "{theme_setting:?}: empty state is missing"
            );
            assert!(has("Close"));
            assert!(
                !has("Reclaimed"),
                "{theme_setting:?}: no table header without rows"
            );
            let clear = text_color(&shapes, "Clear history")
                .unwrap_or_else(|| panic!("{theme_setting:?}: Clear history is missing"));
            assert!(
                clear.a() < 255 || clear == tokens.text_faint,
                "{theme_setting:?}: Clear history must be disabled on an empty log, got {clear:?}"
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: empty state text is clipped: {:?}",
                clipped_text(&shapes)
            );
        }
    }

    #[test]
    fn the_filter_narrows_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = populated(dir.path());
        let mut state = HistoryUiState {
            open: true,
            query: "broken".to_owned(),
            ..HistoryUiState::default()
        };
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        let painted = texts(&shapes);
        assert!(painted.iter().any(|(text, _)| text == "Broken Tool"));
        assert!(!painted.iter().any(|(text, _)| text == "Ghost App"));
    }

    #[test]
    fn clear_history_needs_a_second_click() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = populated(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        // The first activation only arms the confirmation.
        state.clear_armed = true;
        assert_eq!(history.total_removals(), 3);
        let shapes = paint(900.0, 760.0, ThemeSetting::Light, |ui| {
            super::show(ui.ctx(), &mut state, &mut history);
        });
        let painted = texts(&shapes);
        assert!(painted.iter().any(|(text, _)| text == "Confirm clear"));
        assert!(painted.iter().any(|(text, _)| text == "Keep"));
        assert_eq!(history.total_removals(), 3, "painting never clears the log");
    }

    #[test]
    fn modal_width_caps_to_the_viewport() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = populated(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        let shapes = paint(560.0, 700.0, ThemeSetting::Light, |ui| {
            super::show(ui.ctx(), &mut state, &mut history);
        });
        let cards = rects_with_radius(&shapes, 10);
        assert!(
            cards
                .iter()
                .any(|rect| rect.width() < 520.0 && rect.width() > 400.0),
            "the modal must shrink with the viewport, got {cards:?}"
        );
    }
}
