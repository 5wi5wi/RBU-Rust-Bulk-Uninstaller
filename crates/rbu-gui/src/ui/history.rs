//! Uninstall History modal: recorded removals, the space they reclaimed, and
//! the registry backups those runs left behind.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use egui::{Align, CornerRadius, Id, Layout, Margin, Rect, RichText, Stroke, Vec2};
use egui_extras::{Column, TableBuilder};

use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::history::{
    canonical_path_key, BackupFolder, HistoryView, QuarantineBatch, QuarantineCache,
    QuarantineUnavailable, RemovalOutcome, UninstallHistory, UninstallHistoryEntry,
};
use crate::state::view_model::format_size;
use crate::theme;
use crate::ui::toolbar::filter_field;
use crate::ui::{
    badge, danger_button, danger_ghost_button, ghost_button, modal, notice, primary_button,
    secondary_button, Tone,
};
use crate::worker::GuiCommand;
use rbu_core::junk::BackupHealth;
use rbu_core::quarantine::{PurgeReport, RestoreErrorReason, RestoreReport};

/// Wider than the other modals because the history table needs five columns.
const MODAL_MAX_WIDTH: f32 = 680.0;
const TABLE_HEIGHT: f32 = 300.0;
const HEADER_HEIGHT: f32 = 32.0;
const ROW_HEIGHT: f32 = 34.0;
const DATE_WIDTH: f32 = 108.0;
const SOURCE_WIDTH: f32 = 96.0;
const RECLAIMED_WIDTH: f32 = 92.0;
/// Wide enough for the longest localized "Est. size" header (Russian).
const RECLAIMED_WIDTH_LOCALIZED: f32 = 128.0;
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
    /// Selected row, by history index. The backup actions act on this entry.
    pub selected: Option<usize>,
    /// First click on `Restore .reg` arms the inline confirmation.
    pub restore_armed: bool,
    /// First click on `Delete quarantine` arms the inline confirmation.
    pub purge_armed: bool,
    /// The open modal already landed on its newest backup.
    preselected: bool,
    /// A restore is in flight; the actions stay disabled until it reports.
    pub restoring: bool,
    /// The in-flight action is a batch restore (subset of `restoring`).
    pub quarantine_restoring: bool,
    /// The in-flight action is a batch purge (subset of `restoring`).
    pub purging: bool,
    /// One-line result of the last restore, kept beside the path it touched.
    notice: Option<String>,
    /// Structured restore/purge result, so the notice keeps every conflict path
    /// and survives the worker's cache reload.
    pub quarantine_outcome: Option<QuarantineOutcome>,
    /// Backup folder, its `.reg` files, and trust health for each entry.
    backups: BTreeMap<usize, BackupFolder>,
    /// Validated quarantine batch summaries, inspected by the worker.
    quarantines: BTreeMap<usize, QuarantineBatch>,
    /// Why a recorded quarantine pointer has no batch summary.
    quarantine_unavailable: BTreeMap<usize, QuarantineUnavailable>,
    /// A worker snapshot has been installed since the last open/clear, so the
    /// modal may preselect from it. Painting never probes folders itself.
    backups_ready: bool,
    /// Memoized filtered rows and pre-formatted UTC timestamps.
    view: HistoryView,
}

/// Structured result of the last History batch operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuarantineOutcome {
    Restored {
        directory: PathBuf,
        result: Result<RestoreReport, String>,
    },
    Purged {
        directory: PathBuf,
        result: Result<PurgeReport, String>,
    },
}

impl HistoryUiState {
    /// Open with a clean filter and an unarmed clear action.
    pub fn begin(&mut self) {
        self.open = true;
        self.query.clear();
        self.clear_armed = false;
        self.restore_armed = false;
        self.purge_armed = false;
        self.restoring = false;
        self.quarantine_restoring = false;
        self.purging = false;
        self.preselected = false;
        self.error = None;
        self.notice = None;
        self.quarantine_outcome = None;
        self.selected = None;
        // The worker re-enumerates the folders on open: the user may have
        // deleted them since the last look, so the stale cache cannot select.
        self.backups.clear();
        self.quarantines.clear();
        self.quarantine_unavailable.clear();
        self.backups_ready = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.clear_armed = false;
        self.restore_armed = false;
        self.purge_armed = false;
    }

    /// Row indices that match `query`.
    ///
    /// The modal repaints on every pointer move, so the filter must not re-run
    /// unless the query or the history actually changed.
    fn sync(&mut self, history: &UninstallHistory, lang: UiLanguage) {
        self.view.sync(history, &self.query, lang);
        self.prune_selection(history);
    }

    /// Installs the backup and quarantine summaries the worker computed off the
    /// UI thread.
    ///
    /// Pruning runs here too: a legacy folder the worker no longer finds drops
    /// the selection (and any armed action) in the same drain that installs it.
    pub fn install_cache(
        &mut self,
        history: &UninstallHistory,
        backups: BTreeMap<usize, BackupFolder>,
        quarantines: QuarantineCache,
    ) {
        self.backups = backups;
        self.quarantines = quarantines.batches;
        self.quarantine_unavailable = quarantines.unavailable;
        self.backups_ready = true;
        self.prune_selection(history);
    }

    /// Drops the cache and selection immediately, before the worker's fresh
    /// snapshot (or lack of one) arrives.
    pub fn clear_backups(&mut self) {
        self.backups.clear();
        self.quarantines.clear();
        self.quarantine_unavailable.clear();
        self.backups_ready = false;
        self.preselected = false;
        self.selected = None;
        self.restore_armed = false;
        self.purge_armed = false;
    }

    /// Keeps the selection honest. An entry with a quarantine pointer stays
    /// selectable even when its manifest is unavailable (the strip explains
    /// why); a legacy-only entry drops once its folder is gone.
    pub fn prune_selection(&mut self, history: &UninstallHistory) {
        if let Some(index) = self.selected {
            let keep = history.entries().get(index).is_some_and(|entry| {
                entry.quarantine_dir.is_some()
                    || (entry.backup_dir.is_some()
                        && (!self.backups_ready || self.backups.contains_key(&index)))
            });
            if !keep {
                self.selected = None;
                self.restore_armed = false;
                self.purge_armed = false;
            }
        }
    }

    /// Selects the row a click landed on. Entries with a backup or a quarantine
    /// pointer are selectable before the worker cache arrives; others clear it.
    pub fn select(&mut self, history: &UninstallHistory, index: usize) {
        if self.selected == Some(index) {
            return;
        }
        self.selected = history
            .entries()
            .get(index)
            .is_some_and(|entry| entry.backup_dir.is_some() || entry.quarantine_dir.is_some())
            .then_some(index);
        self.restore_armed = false;
        self.purge_armed = false;
        self.notice = None;
        self.error = None;
        self.quarantine_outcome = None;
    }

    /// Folder and `.reg` files of the selected entry.
    pub fn selected_backup(&self) -> Option<(&Path, &[PathBuf])> {
        let index = self.selected?;
        let folder = self.backups.get(&index)?;
        Some((folder.directory.as_path(), folder.files.as_slice()))
    }

    /// Quarantine summary of the selected entry, when its manifest is valid.
    pub fn selected_quarantine(&self) -> Option<&QuarantineBatch> {
        let index = self.selected?;
        self.quarantines.get(&index)
    }

    /// Manifest trust state of the selected backup folder.
    pub fn selected_health(&self) -> Option<&BackupHealth> {
        let index = self.selected?;
        Some(&self.backups.get(&index)?.health)
    }

    /// Whether the worker's cache found a usable backup for this row.
    pub fn has_backup(&self, index: usize) -> bool {
        self.backups.contains_key(&index)
    }

    /// Esc and backdrop dismissal wait for an in-flight restore to report.
    pub fn can_dismiss(&self) -> bool {
        !self.restoring
    }

    /// Newest entry that still has a backup or quarantine batch, so opening
    /// History lands on something actionable.
    pub fn newest_backup(&self) -> Option<usize> {
        self.backups
            .keys()
            .chain(self.quarantines.keys())
            .chain(self.quarantine_unavailable.keys())
            .min()
            .copied()
    }

    /// Drop the memo when a reload replaces the backing history wholesale,
    /// because a fresh file starts at generation zero again.
    pub fn invalidate_view(&mut self) {
        self.view = HistoryView::default();
    }

    /// Folds a restore result back into the modal.
    pub fn on_restored(&mut self, result: Result<String, String>) {
        self.restoring = false;
        self.quarantine_restoring = false;
        self.purging = false;
        self.restore_armed = false;
        self.purge_armed = false;
        match result {
            Ok(message) => {
                self.error = None;
                self.notice = Some(message);
            }
            Err(message) => {
                self.notice = None;
                self.error = Some(message);
            }
        }
    }

    /// Folds a batch restore result into the modal. The strip stays until the
    /// worker reload reports the new manifest state.
    pub fn on_quarantine_restored(
        &mut self,
        directory: PathBuf,
        result: Result<RestoreReport, String>,
    ) {
        self.restoring = false;
        self.quarantine_restoring = false;
        self.purging = false;
        self.restore_armed = false;
        self.purge_armed = false;
        self.error = None;
        self.notice = None;
        self.quarantine_outcome = Some(QuarantineOutcome::Restored { directory, result });
    }

    /// Folds a batch purge result into the modal. A clean purge drops the
    /// cached summary at once, so the strip cannot outlive the batch.
    pub fn on_quarantine_purged(
        &mut self,
        directory: PathBuf,
        result: Result<PurgeReport, String>,
    ) {
        self.restoring = false;
        self.quarantine_restoring = false;
        self.purging = false;
        self.restore_armed = false;
        self.purge_armed = false;
        if result.as_ref().is_ok_and(|report| !report.has_failures()) {
            let directory_key = canonical_path_key(&directory);
            let purged: Vec<usize> = self
                .quarantines
                .iter()
                .filter_map(|(index, batch)| {
                    (canonical_path_key(&batch.directory) == directory_key).then_some(*index)
                })
                .collect();
            for index in purged {
                self.quarantines.remove(&index);
                self.quarantine_unavailable.remove(&index);
                // A nested registry backup lived inside the batch and went
                // with it; an external legacy backup keeps its cache.
                let nested = self.backups.get(&index).is_some_and(|folder| {
                    rbu_core::util::path_is_within(
                        &canonical_path_key(&folder.directory),
                        &directory_key,
                    )
                });
                if nested {
                    self.backups.remove(&index);
                }
            }
        }
        self.error = None;
        self.notice = None;
        self.quarantine_outcome = Some(QuarantineOutcome::Purged { directory, result });
    }

    /// The worker rejected a pending History operation before dispatch: clear
    /// every busy and armed flag so nothing keeps spinning.
    pub fn on_operation_failed(&mut self, message: String) {
        self.restoring = false;
        self.quarantine_restoring = false;
        self.purging = false;
        self.restore_armed = false;
        self.purge_armed = false;
        self.notice = None;
        self.error = Some(message);
    }
}

pub fn show(
    ctx: &egui::Context,
    state: &mut HistoryUiState,
    history: &mut UninstallHistory,
    commands: &Sender<GuiCommand>,
    restore_blocked: bool,
    lang: UiLanguage,
) {
    if !state.open {
        return;
    }
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = modal::frame(tokens);
    let width = modal::clamped_width(ctx, MODAL_MAX_WIDTH);
    let modal_id = Id::new("rbu-uninstall-history-modal");
    // The footer carries two-step destructive actions (Clear history, Restore
    // .reg). Consume plain Enter before the body so a focused danger button
    // can never fire accidentally; text-field focus is exempt by the helper.
    let _ = crate::ui::modal::primary_enter(ctx, modal_id, false, true);

    let dialog = egui::Modal::new(modal_id)
        .frame(frame)
        .backdrop_color(theme::SCRIM)
        .show(ctx, |ui| {
            ui.set_width(width);
            modal::title_row(ui, i18n::t(lang, TextKey::HistoryUninstallHistory), |_| {});

            ui.add_space(8.0);
            summary(ui, history, tokens, lang);

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                filter_field(
                    ui,
                    Id::new("rbu-history-filter"),
                    &mut state.query,
                    i18n::t(lang, TextKey::HistoryFilterHistory),
                    lang,
                );
                if !state.query.is_empty()
                    && ghost_button(ui, i18n::t(lang, TextKey::HistoryClearFilter)).clicked()
                {
                    state.query.clear();
                }
            });

            state.sync(history, lang);
            // Land once on the newest run that still has a backup, so the
            // actions below start with a target; after that the selection is
            // the user's, including a deliberate "no backup" row.
            // Wait for the worker's fresh cache: preselecting from an empty
            // pre-load cache would miss the newest backup entirely.
            if !state.preselected && state.backups_ready {
                state.preselected = true;
                state.selected = state.newest_backup();
            }

            ui.add_space(8.0);
            if state.view.is_empty() {
                empty_state(ui, state, tokens, lang);
            } else {
                // Short windows lose table rows first: the strip, notice and
                // pinned footer must all stay inside a 960x600 viewport.
                let table_height = (ctx.content_rect().height() - 400.0).clamp(140.0, TABLE_HEIGHT);
                table(ui, history, state, tokens, table_height, lang);
            }

            if state.selected.is_some() {
                ui.add_space(8.0);
                details_strip(ui, history, state, tokens, commands, restore_blocked, lang);
            }

            if state.quarantine_outcome.is_some() {
                ui.add_space(6.0);
                quarantine_outcome_notice(ui, state, lang);
            } else if let Some(error) = &state.error {
                ui.add_space(6.0);
                bounded_notice(ui, Tone::Danger, error);
            } else if let Some(message) = &state.notice {
                ui.add_space(6.0);
                bounded_notice(ui, Tone::Success, message);
            }

            // Pinned footer: neither action scrolls with the table.
            modal::footer(ui, |ui| footer(ui, state, history, tokens, commands, lang));
        });

    if dialog.should_close() && state.can_dismiss() {
        state.close();
    }
}

/// Keep long restore/purge notices off the pinned footer. The notice still
/// names every conflict path, but it scrolls instead of growing without bound.
fn bounded_notice(ui: &mut egui::Ui, tone: Tone, text: &str) {
    egui::ScrollArea::vertical()
        .id_salt("rbu-history-notice")
        .max_height(72.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            notice(ui, tone, text);
        });
}

fn summary(
    ui: &mut egui::Ui,
    history: &UninstallHistory,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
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
                    i18n::t(lang, TextKey::HistoryRecordedRemovals),
                    tokens,
                );
                ui.add_space(24.0);
                stat(
                    ui,
                    format_size(Some(history.total_reclaimed())),
                    i18n::t(lang, TextKey::HistoryEstimatedSizeRemoved),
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

fn table(
    ui: &mut egui::Ui,
    history: &UninstallHistory,
    state: &mut HistoryUiState,
    tokens: &theme::Tokens,
    table_height: f32,
    lang: UiLanguage,
) {
    let compact = ui.available_width() < 600.0;
    let reclaimed_width = if lang == UiLanguage::En {
        if compact {
            76.0
        } else {
            RECLAIMED_WIDTH
        }
    } else {
        RECLAIMED_WIDTH_LOCALIZED
    };
    let (date, source, reclaimed, outcome, gap) = if compact {
        (92.0, 72.0, reclaimed_width, 96.0, 6.0)
    } else {
        (
            DATE_WIDTH,
            SOURCE_WIDTH,
            reclaimed_width,
            OUTCOME_WIDTH,
            10.0,
        )
    };
    let view = &state.view;
    let mut clicked_row = None;
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(gap, 0.0);
            ui.spacing_mut().scroll = theme::gutter_scroll_style();
            ui.style_mut().interaction.selectable_labels = false;

            let card = ui.max_rect();
            let content_width = (card.width() - ui.spacing().scroll.allocated_width()).max(0.0);
            let content_rect = Rect::from_min_max(
                card.min,
                egui::pos2(
                    (card.right() - ui.spacing().scroll.allocated_width()).max(card.left()),
                    card.bottom(),
                ),
            );
            let app_width =
                (content_width - date - source - reclaimed - outcome - gap * 4.0).max(0.0);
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
                .max_scroll_height(table_height)
                .sense(egui::Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::exact(date))
                .column(Column::exact(app_width).clip(true))
                .column(Column::exact(source))
                .column(Column::exact(reclaimed))
                .column(Column::exact(outcome))
                .header(HEADER_HEIGHT, |mut header| {
                    header.col(|ui| {
                        // Match the app table's leading inset so the first column
                        // never starts on the card stroke.
                        ui.add_space(CELL_INSET);
                        header_label(ui, i18n::t(lang, TextKey::HistoryDateUTC), tokens, false);
                    });
                    header.col(|ui| {
                        header_label(ui, i18n::t(lang, TextKey::CommonApplication), tokens, false)
                    });
                    header.col(|ui| {
                        header_label(ui, i18n::t(lang, TextKey::CommonSource), tokens, false)
                    });
                    header.col(|ui| {
                        header_label(ui, i18n::t(lang, TextKey::HistoryEstSize), tokens, true)
                    });
                    header.col(|ui| {
                        header_label(ui, i18n::t(lang, TextKey::HistoryOutcome), tokens, false)
                    });
                })
                .body(|body| {
                    body.rows(ROW_HEIGHT, view.indices().len(), |mut row| {
                        let index = view.indices()[row.index()];
                        // Only a row that carries a backup is a selection
                        // target: the strip below it would have nothing to act on.
                        row.set_selected(state.selected == Some(index));
                        let entry = &history.entries()[index];
                        row.col(|ui| {
                            row_divider(ui, content_rect, tokens);
                            ui.add_space(CELL_INSET);
                            ui.label(
                                RichText::new(view.timestamp(index))
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text_muted),
                            );
                        });
                        row.col(|ui| {
                            let details = details(entry, lang);
                            let name = || {
                                egui::Label::new(
                                    RichText::new(&entry.display_name)
                                        .size(12.5)
                                        .color(tokens.text),
                                )
                                .truncate()
                            };
                            if state.has_backup(index) {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    badge(
                                        ui,
                                        i18n::t(lang, TextKey::HistoryBackup),
                                        Tone::Success,
                                        i18n::t(
                                            lang,
                                            TextKey::HistoryACachedRegistryBackupIsAvailableFor,
                                        ),
                                    );
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        ui.add(name()).on_hover_text(details);
                                    });
                                });
                            } else {
                                ui.add(name()).on_hover_text(details);
                            }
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
                        row.col(|ui| outcome_cell(ui, entry.outcome, tokens, lang));

                        // A click selects the run; an entry whose folder no
                        // longer holds `.reg` files simply has no strip.
                        if row.response().clicked() {
                            clicked_row = Some(index);
                        }
                    });
                });
        });
    if let Some(index) = clicked_row {
        state.select(history, index);
    }
}

/// The strip under the table: a unified quarantine card when the selected
/// entry's batch manifest is valid, otherwise the legacy `.reg` strip.
fn details_strip(
    ui: &mut egui::Ui,
    history: &UninstallHistory,
    state: &mut HistoryUiState,
    tokens: &theme::Tokens,
    commands: &Sender<GuiCommand>,
    restore_blocked: bool,
    lang: UiLanguage,
) {
    let Some(index) = state.selected else {
        return;
    };
    let Some(entry) = history.entries().get(index) else {
        return;
    };
    let batch = state
        .quarantines
        .get(&index)
        .filter(|batch| entry.quarantine_dir.as_deref() == Some(batch.directory.as_path()))
        .cloned();
    if let Some(batch) = batch {
        quarantine_strip(ui, state, &batch, tokens, commands, restore_blocked, lang);
    } else if state.selected_backup().is_some() {
        // A tampered or unreadable manifest keeps the legacy `.reg` backup
        // usable, exactly as before quarantine existed.
        backup_strip(ui, state, tokens, commands, restore_blocked, lang);
    } else if entry.quarantine_dir.is_some() && state.backups_ready {
        let reason = state
            .quarantine_unavailable
            .get(&index)
            .copied()
            .unwrap_or(QuarantineUnavailable::Invalid);
        quarantine_unavailable(ui, reason, tokens, lang);
    }
}

/// The selected run has a quarantine pointer without a usable batch: explain
/// whether the folder is missing, inaccessible, or invalid and offer no
/// restore action.
fn quarantine_unavailable(
    ui: &mut egui::Ui,
    reason: QuarantineUnavailable,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(theme::semibold(
                i18n::t(lang, TextKey::HistoryQuarantineBatch),
                12.0,
            ));
            ui.add_space(4.0);
            let key = match reason {
                QuarantineUnavailable::Missing => {
                    TextKey::HistoryThisQuarantineBatchIsMissingItsDirectoryNo
                }
                QuarantineUnavailable::Inaccessible => {
                    TextKey::HistoryThisQuarantineBatchIsNotAccessibleRunRbu
                }
                QuarantineUnavailable::Invalid => {
                    TextKey::HistoryThisQuarantineBatchIsUnavailableItsManifest
                }
            };
            notice(ui, Tone::Warning, i18n::t(lang, key));
        });
}

/// One quarantine batch: counts, aggregate state, and the single restore
/// action with the same inline two-step confirmation as the legacy strip.
fn quarantine_strip(
    ui: &mut egui::Ui,
    state: &mut HistoryUiState,
    batch: &QuarantineBatch,
    tokens: &theme::Tokens,
    commands: &Sender<GuiCommand>,
    restore_blocked: bool,
    lang: UiLanguage,
) {
    let directory = batch.directory.clone();
    let can_restore = batch.can_restore();
    let busy = state.restoring;
    let blocked_tip = i18n::t(lang, TextKey::TopBarWaitForTheCurrentUninstallRunTo);
    let mut restore = false;
    let mut purge = false;

    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let heading = ui.label(theme::semibold(
                    i18n::t(lang, TextKey::HistoryQuarantineBatch),
                    12.0,
                ));
                heading.on_hover_text(directory.display().to_string());
                ui.label(
                    RichText::new(batch.state_label(lang))
                        .size(11.0)
                        .color(tokens.text_faint),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if busy {
                        ui.spinner();
                        ui.label(
                            RichText::new(if state.purging {
                                i18n::t(lang, TextKey::HistoryDeleting)
                            } else {
                                i18n::t(lang, TextKey::HistoryRestoring)
                            })
                            .size(11.0)
                            .color(tokens.text_muted),
                        );
                    }
                    // Right-to-left layout: first added is rightmost. Only the
                    // armed pair, or the idle trio, is ever on screen.
                    if !busy && state.restore_armed {
                        let confirm = ui
                            .add_enabled_ui(!restore_blocked, |ui| {
                                danger_button(ui, restore_confirmation(lang))
                            })
                            .inner;
                        if confirm
                            .on_hover_text(if restore_blocked {
                                blocked_tip
                            } else {
                                i18n::t(
                                    lang,
                                    TextKey::HistoryRestoreEveryQuarantinedItemNowExistingFiles,
                                )
                            })
                            .clicked()
                        {
                            restore = true;
                        }
                        if ghost_button(ui, i18n::t(lang, TextKey::CommonKeep)).clicked() {
                            state.restore_armed = false;
                        }
                        open_folder_button(ui, commands, &directory, lang);
                    } else if !busy && state.purge_armed {
                        let confirm = ui
                            .add_enabled_ui(!restore_blocked, |ui| {
                                danger_button(ui, i18n::t(lang, TextKey::HistoryConfirmDelete))
                            })
                            .inner;
                        if confirm
                            .on_hover_text(if restore_blocked {
                                blocked_tip
                            } else {
                                i18n::t(
                                    lang,
                                    TextKey::HistoryPermanentlyDeleteThisBatchNothingCanBe,
                                )
                            })
                            .clicked()
                        {
                            purge = true;
                        }
                        if ghost_button(ui, i18n::t(lang, TextKey::CommonKeep)).clicked() {
                            state.purge_armed = false;
                        }
                        open_folder_button(ui, commands, &directory, lang);
                    } else {
                        let restore_enabled = !busy && can_restore && !restore_blocked;
                        let restore_tip = if restore_blocked {
                            blocked_tip
                        } else if !can_restore {
                            i18n::t(lang, TextKey::HistoryNothingIsLeftToRestoreInThis)
                        } else if busy {
                            i18n::t(lang, TextKey::HistoryWaitingForTheCurrentOperationToFinish)
                        } else {
                            i18n::t(
                                lang,
                                TextKey::HistoryRestoreEveryQuarantinedItemFilesAlreadyAt,
                            )
                        };
                        let response = ui
                            .add_enabled_ui(restore_enabled, |ui| {
                                secondary_button(ui, i18n::t(lang, TextKey::HistoryRestoreAll))
                            })
                            .inner
                            .on_hover_text(restore_tip);
                        if response.clicked() {
                            state.restore_armed = true;
                            state.purge_armed = false;
                            state.quarantine_outcome = None;
                            state.error = None;
                        }
                        open_folder_button(ui, commands, &directory, lang);
                        let delete_enabled = !busy && !restore_blocked;
                        let delete_tip = if restore_blocked {
                            blocked_tip
                        } else if busy {
                            i18n::t(lang, TextKey::HistoryWaitingForTheCurrentOperationToFinish)
                        } else {
                            i18n::t(lang, TextKey::HistoryPermanentlyDeleteThisBatchNothingCanBe)
                        };
                        let response = ui
                            .add_enabled_ui(delete_enabled, |ui| {
                                danger_ghost_button(
                                    ui,
                                    i18n::t(lang, TextKey::HistoryDeleteQuarantine),
                                )
                            })
                            .inner
                            .on_hover_text(delete_tip);
                        if response.clicked() {
                            state.purge_armed = true;
                            state.restore_armed = false;
                            state.quarantine_outcome = None;
                            state.error = None;
                        }
                    }
                });
            });

            ui.add_space(4.0);
            ui.label(
                RichText::new(&batch.summary)
                    .size(11.0)
                    .color(tokens.text_muted),
            );
            if batch.recycle_bin > 0 {
                ui.add_space(2.0);
                let message = if batch.recycle_bin == 1 {
                    i18n::t(lang, TextKey::History1ItemWentToTheRecycleBin).to_owned()
                } else {
                    i18n::count(
                        lang,
                        TextKey::HistoryItemsWentToTheRecycleBinAnd,
                        batch.recycle_bin,
                    )
                };
                ui.label(RichText::new(message).size(11.0).color(tokens.text_faint));
            }
        });

    if restore && !restore_blocked && !state.restoring {
        state.restoring = true;
        state.quarantine_restoring = true;
        state.restore_armed = false;
        state.purge_armed = false;
        if commands
            .send(GuiCommand::RestoreQuarantine {
                directory: directory.clone(),
            })
            .is_err()
        {
            state.restoring = false;
            state.quarantine_restoring = false;
            state.error =
                Some(i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).to_owned());
        }
    }
    if purge && !restore_blocked && !state.restoring {
        state.restoring = true;
        state.purging = true;
        state.restore_armed = false;
        state.purge_armed = false;
        if commands
            .send(GuiCommand::PurgeQuarantine {
                directory,
                integrity: batch.integrity.clone(),
            })
            .is_err()
        {
            state.restoring = false;
            state.purging = false;
            state.error =
                Some(i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).to_owned());
        }
    }
}

fn open_folder_button(
    ui: &mut egui::Ui,
    commands: &Sender<GuiCommand>,
    directory: &Path,
    lang: UiLanguage,
) {
    if secondary_button(ui, i18n::t(lang, TextKey::CommonOpenFolder))
        .on_hover_text(i18n::t(
            lang,
            TextKey::HistoryOpenTheQuarantineBatchFolderInExplorer,
        ))
        .clicked()
    {
        let _ = commands.send(GuiCommand::OpenFolder {
            path: directory.to_path_buf(),
        });
    }
}

/// Renders the structured batch result that outlives the worker cache reload.
fn quarantine_outcome_notice(ui: &mut egui::Ui, state: &HistoryUiState, lang: UiLanguage) {
    let Some(outcome) = &state.quarantine_outcome else {
        return;
    };
    match outcome {
        QuarantineOutcome::Restored { result, .. } => match result {
            Ok(report) => {
                let (tone, message) = restore_notice(report, lang);
                bounded_notice(ui, tone, &message);
            }
            Err(message) => bounded_notice(
                ui,
                Tone::Danger,
                &i18n::error(
                    lang,
                    TextKey::HistoryCouldNotRestoreThisQuarantineBatch,
                    message,
                ),
            ),
        },
        QuarantineOutcome::Purged { result, .. } => match result {
            Ok(report) => {
                let (tone, message) = purge_notice(report, lang);
                bounded_notice(ui, tone, &message);
            }
            Err(message) => bounded_notice(
                ui,
                Tone::Danger,
                &i18n::error(
                    lang,
                    TextKey::HistoryCouldNotDeleteThisQuarantineBatch,
                    message,
                ),
            ),
        },
    }
}

/// Message and tone for a restore report: counts every category, names every
/// `ConflictExists` path that was safely kept in quarantine, and never claims
/// a failed item was restored.
fn restore_notice(report: &RestoreReport, lang: UiLanguage) -> (Tone, String) {
    let mut message = i18n::fill(
        lang,
        TextKey::HistoryRestoredFileSRegistryBackupSStartup,
        &[
            ("0", &report.files_restored.to_string()),
            ("1", &report.registry_restored.to_string()),
            ("2", &report.startup_restored.to_string()),
        ],
    );
    if report.files_in_recycle_bin > 0 {
        message.push_str(&i18n::count(
            lang,
            TextKey::HistoryRecycleBinItemSCannotBeRestored,
            report.files_in_recycle_bin,
        ));
    }
    let conflicts: Vec<&str> = report
        .errors
        .iter()
        .filter(|error| error.reason == RestoreErrorReason::ConflictExists)
        .map(|error| error.path.as_str())
        .collect();
    let other = report.errors.len() - conflicts.len();
    if !conflicts.is_empty() {
        message.push_str(&i18n::fill(
            lang,
            TextKey::HistoryItemSAlreadyExistAtTheDestination,
            &[
                ("0", &conflicts.len().to_string()),
                ("1", &conflicts.join("; ")),
            ],
        ));
    }
    if other > 0 {
        message.push_str(&i18n::count(
            lang,
            TextKey::HistoryOtherItemSCouldNotBeRestored,
            other,
        ));
        // Include the reason for registry failures, especially a value that
        // has changed since capture. The summary alone cannot explain a retry.
        for error in report.errors.iter().filter(|e| {
            e.reason == RestoreErrorReason::Platform
                && matches!(
                    e.category,
                    rbu_core::quarantine::RestoreCategory::Registry
                        | rbu_core::quarantine::RestoreCategory::Startup
                )
        }) {
            message.push('\n');
            message.push_str(&error.message);
        }
    }
    let tone = if report.has_failures() {
        Tone::Warning
    } else {
        Tone::Success
    };
    (tone, message)
}

fn purge_notice(report: &PurgeReport, lang: UiLanguage) -> (Tone, String) {
    if report.has_failures() {
        (
            Tone::Danger,
            i18n::fill(
                lang,
                TextKey::HistoryDeletedFileSRegistryBackupSStartup,
                &[
                    ("0", &report.files_purged.to_string()),
                    ("1", &report.registry_purged.to_string()),
                    ("2", &report.startup_purged.to_string()),
                    ("3", &report.errors.len().to_string()),
                ],
            ),
        )
    } else {
        (
            Tone::Success,
            i18n::fill(
                lang,
                TextKey::HistoryPermanentlyDeletedFileSRegistryBackupS,
                &[
                    ("0", &report.files_purged.to_string()),
                    ("1", &report.registry_purged.to_string()),
                    ("2", &report.startup_purged.to_string()),
                ],
            ),
        )
    }
}

fn restore_confirmation(lang: UiLanguage) -> String {
    let label = i18n::t(lang, TextKey::HistoryConfirmRestore);
    if rbu_win32::recovery::elevated() {
        format!("{label} (HKLM)")
    } else {
        label.to_owned()
    }
}

/// The selected run's registry backup, with the two actions that use it.
///
/// Shown only when the run actually wrote `.reg` files: an entry recorded
/// before RBU backed up registry keys, or whose folder was deleted afterwards,
/// has nothing to restore and gets no dead controls.
fn backup_strip(
    ui: &mut egui::Ui,
    state: &mut HistoryUiState,
    tokens: &theme::Tokens,
    commands: &Sender<GuiCommand>,
    restore_blocked: bool,
    lang: UiLanguage,
) {
    if let Some(folder) = state.selected.and_then(|i| state.backups.get_mut(&i)) {
        if !folder.others.is_empty()
            && ui
                .add_enabled(
                    !state.restoring,
                    egui::Button::new(i18n::t(lang, TextKey::HistoryNextBackupStage)),
                )
                .clicked()
        {
            let mut rest = std::mem::take(&mut folder.others);
            let next = rest.remove(0);
            rest.push(std::mem::replace(folder, next));
            folder.others = rest;
            state.restore_armed = false;
        }
        if !folder.scope.is_empty() {
            ui.label(i18n::fill(
                lang,
                TextKey::HistoryRestoresTheEntireSet,
                &[("0", &folder.scope)],
            ));
        }
    }
    if let Some(BackupHealth::Invalid(message)) = state.selected_health() {
        ui.colored_label(ui.visuals().warn_fg_color, message);
        return;
    }
    let Some((directory, files)) = state.selected_backup() else {
        return;
    };
    let directory = directory.to_path_buf();
    let path_text = directory.display().to_string();
    let count = files.len();
    let unverified = matches!(
        state.selected_health(),
        Some(BackupHealth::LegacyUnverified)
    );
    let restore_label = if unverified {
        i18n::t(lang, TextKey::HistoryRestoreUnverifiedReg)
    } else {
        i18n::t(lang, TextKey::HistoryRestoreReg)
    };
    let verified_label = state.restore_armed.then(|| restore_confirmation(lang));
    let confirm_label = if unverified {
        i18n::t(lang, TextKey::HistoryConfirmUnverifiedRestore)
    } else {
        verified_label.as_deref().unwrap_or_default()
    };

    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let mut restore = false;
            ui.horizontal(|ui| {
                ui.label(theme::semibold(
                    i18n::t(lang, TextKey::HistoryRegistryBackup),
                    12.0,
                ));
                ui.add(
                    egui::Label::new(
                        RichText::new(&path_text)
                            .font(egui::FontId::monospace(11.0))
                            .color(tokens.text_muted),
                    )
                    .truncate(),
                )
                .on_hover_text(&path_text);
                ui.label(
                    RichText::new(i18n::fill(
                        lang,
                        TextKey::HistoryRegFile,
                        &[
                            ("count", &count.to_string()),
                            ("0", if count == 1 { "" } else { "s" }),
                        ],
                    ))
                    .size(11.0)
                    .color(tokens.text_faint),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.restoring {
                        ui.spinner();
                        ui.label(
                            RichText::new(i18n::t(lang, TextKey::HistoryRestoring))
                                .size(11.0)
                                .color(tokens.text_muted),
                        );
                    } else if state.restore_armed {
                        if restore_blocked {
                            ui.add_enabled_ui(false, |ui| danger_button(ui, confirm_label))
                                .inner
                                .on_hover_text(i18n::t(
                                    lang,
                                    TextKey::TopBarWaitForTheCurrentUninstallRunTo,
                                ));
                        } else if danger_button(ui, confirm_label).clicked() {
                            restore = true;
                        }
                        if ghost_button(ui, i18n::t(lang, TextKey::CommonKeep)).clicked() {
                            state.restore_armed = false;
                        }
                    } else if restore_blocked {
                        // Reading history and opening the backup folder stay
                        // available mid-run; only the restore is gated, since
                        // the worker rejects it while a queue is active.
                        ui.add_enabled_ui(false, |ui| secondary_button(ui, restore_label))
                            .inner
                            .on_hover_text(i18n::t(
                                lang,
                                TextKey::TopBarWaitForTheCurrentUninstallRunTo,
                            ));
                        if secondary_button(ui, i18n::t(lang, TextKey::HistoryOpenBackup))
                            .on_hover_text(i18n::t(
                                lang,
                                TextKey::HistoryOpenTheBackupFolderInExplorer,
                            ))
                            .clicked()
                        {
                            let _ = commands.send(GuiCommand::OpenFolder {
                                path: directory.clone(),
                            });
                        }
                    } else {
                        if secondary_button(ui, restore_label)
                            .on_hover_text(if unverified {
                                i18n::t(
                                    lang,
                                    TextKey::HistoryUnverifiedLegacyBackupNoSHA256Manifest,
                                )
                            } else {
                                i18n::t(
                                    lang,
                                    TextKey::HistoryImportManifestVerifiedRegistryBackupsWithReg,
                                )
                            })
                            .clicked()
                        {
                            state.restore_armed = true;
                            state.notice = None;
                        }
                        if secondary_button(ui, i18n::t(lang, TextKey::HistoryOpenBackup))
                            .on_hover_text(i18n::t(
                                lang,
                                TextKey::HistoryOpenTheBackupFolderInExplorer,
                            ))
                            .clicked()
                        {
                            let _ = commands.send(GuiCommand::OpenFolder {
                                path: directory.clone(),
                            });
                        }
                    }
                });
            });

            if unverified {
                ui.add_space(4.0);
                notice(
                    ui,
                    Tone::Warning,
                    i18n::t(lang, TextKey::HistoryUnverifiedBackupThisFolderHasNoSHA),
                );
            }

            if restore && !restore_blocked {
                state.restoring = true;
                state.restore_armed = false;
                if commands
                    .send(GuiCommand::RestoreRegistryBackup {
                        directory: directory.clone(),
                        allow_legacy_unverified: unverified,
                    })
                    .is_err()
                {
                    state.restoring = false;
                    state.error = Some(
                        i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning2).to_owned(),
                    );
                }
            }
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

fn outcome_cell(
    ui: &mut egui::Ui,
    outcome: RemovalOutcome,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    // Exception-only badges: a normal removal stays quiet text.
    match outcome {
        RemovalOutcome::BackupCreated | RemovalOutcome::Uninstalled => {
            ui.label(
                RichText::new(outcome.label(lang))
                    .size(11.0)
                    .color(tokens.text_faint),
            );
        }
        RemovalOutcome::DeadEntryRemoved => {
            ui.label(
                RichText::new(i18n::t(lang, TextKey::HistoryDeadEntry))
                    .size(11.0)
                    .color(tokens.text_faint),
            )
            .on_hover_text(i18n::t(
                lang,
                TextKey::HistoryDeadUninstallRegistryKeyRemovedNoApp,
            ));
        }
        RemovalOutcome::PartialCleanup => {
            badge(
                ui,
                outcome.label(lang),
                Tone::Warning,
                i18n::t(lang, TextKey::HistoryTheAppUninstalledButAtLeastOne),
            );
        }
        RemovalOutcome::RebootScheduled => {
            badge(
                ui,
                outcome.label(lang),
                Tone::Warning,
                i18n::t(lang, TextKey::HistoryLockedLeftoversAreQueuedForDeletionAt),
            );
        }
        RemovalOutcome::Unconfirmed => {
            badge(
                ui,
                outcome.label(lang),
                Tone::Warning,
                i18n::t(lang, TextKey::CommonRemovalUnconfirmed),
            );
        }
        RemovalOutcome::Failed => {
            badge(
                ui,
                outcome.label(lang),
                Tone::Danger,
                i18n::t(
                    lang,
                    TextKey::HistoryTheUninstallerFailedNothingWasReclaimed,
                ),
            );
        }
    }
}

fn details(entry: &UninstallHistoryEntry, lang: UiLanguage) -> String {
    let mut parts = vec![entry.display_name.clone()];
    if let Some(publisher) = &entry.publisher {
        parts.push(publisher.clone());
    }
    if let Some(version) = &entry.version {
        parts.push(format!("v{version}"));
    }
    parts.push(i18n::fill(
        lang,
        TextKey::HistoryEstimatedSize,
        &[("0", &format_size(Some(entry.reclaimed_bytes)))],
    ));
    parts.join(" · ")
}

fn empty_state(
    ui: &mut egui::Ui,
    state: &mut HistoryUiState,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    let filtered = !state.query.trim().is_empty();
    egui::Frame::new()
        .fill(tokens.well)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(132.0);
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                ui.label(theme::semibold(
                    if filtered {
                        i18n::t(lang, TextKey::HistoryNoEntriesMatchThisFilter)
                    } else {
                        i18n::t(lang, TextKey::HistoryNoUninstallHistoryYet)
                    },
                    theme::TYPE_SECTION,
                ));
                ui.add_space(2.0);
                if filtered {
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::t(
                                lang,
                                TextKey::HistoryTryADifferentApplicationPublisherSourceOr,
                            ))
                            .size(12.0)
                            .color(tokens.text_muted),
                        )
                        .wrap(),
                    );
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::t(
                                lang,
                                TextKey::HistoryCompletedUninstallsAndDeadRegistryRemovalsAppear,
                            ))
                            .size(12.0)
                            .color(tokens.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::t(lang, TextKey::HistoryStoredBesideGuiStateJson))
                                .size(12.0)
                                .color(tokens.text_faint),
                        )
                        .wrap(),
                    );
                }
                if filtered {
                    ui.add_space(10.0);
                    if secondary_button(ui, i18n::t(lang, TextKey::HistoryClearFilter)).clicked() {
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
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    ui.horizontal(|ui| {
        if state.clear_armed {
            if danger_button(ui, i18n::t(lang, TextKey::HistoryConfirmClear)).clicked() {
                match history.clear() {
                    Ok(()) => {
                        state.clear_armed = false;
                        state.error = None;
                        state.query.clear();
                        state.clear_backups();
                        let _ = commands.send(GuiCommand::LoadHistory);
                    }
                    Err(error) => {
                        state.clear_armed = false;
                        state.error = Some(i18n::fill(
                            lang,
                            TextKey::HistoryCouldNotClearUninstallHistory,
                            &[("error", &error.to_string())],
                        ));
                    }
                }
            }
            if ghost_button(ui, i18n::t(lang, TextKey::CommonKeep)).clicked() {
                state.clear_armed = false;
            }
        } else if ui
            .add_enabled_ui(!history.entries().is_empty(), |ui| {
                danger_ghost_button(ui, i18n::t(lang, TextKey::HistoryClearHistory))
            })
            .inner
            .on_hover_text(i18n::t(
                lang,
                TextKey::HistoryDeleteEveryRecordedRemovalTheAppsAre,
            ))
            .clicked()
        {
            state.clear_armed = true;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, i18n::t(lang, TextKey::CommonClose)).clicked() {
                state.close();
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new(i18n::t(lang, TextKey::HistoryEsc))
                    .font(egui::FontId::monospace(theme::TYPE_MONO))
                    .color(tokens.text_faint),
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;
    use crate::state::history::test_fixture;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{
        clipped_text, contrast_ratio, hairline_rects, is_opaque, paint, rects_with_radius,
        text_color, text_runs, texts, THEMES,
    };
    use rbu_core::quarantine::{BatchState, RestoreCategory, RestoreItemError};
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
            backup_dir: None,
            ..Default::default()
        }
    }

    fn populated(dir: &Path) -> UninstallHistory {
        let mut history = UninstallHistory::load_for_test(dir.join("uninstall-history.json"));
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
        UninstallHistory::load_for_test(dir.join("uninstall-history.json"))
    }

    fn paint_modal(
        theme: ThemeSetting,
        history: &mut UninstallHistory,
        state: &mut HistoryUiState,
    ) -> Vec<egui::epaint::ClippedShape> {
        paint_modal_at(900.0, 760.0, theme, history, state)
    }

    fn paint_modal_at(
        width: f32,
        height: f32,
        theme: ThemeSetting,
        history: &mut UninstallHistory,
        state: &mut HistoryUiState,
    ) -> Vec<egui::epaint::ClippedShape> {
        let (commands, _commands_rx) = std::sync::mpsc::channel();
        paint(width, height, theme, |ui| {
            super::show(ui.ctx(), state, history, &commands, false, UiLanguage::En);
        })
    }

    fn write_manifest(backup: &Path) {
        let mut entries = Vec::new();
        for name in ["key-1.reg", "key-2.reg"] {
            let bytes = std::fs::read(backup.join(name)).unwrap();
            entries.push(serde_json::json!({
                "hive": "hkcu",
                "view": "native64",
                "key": "Software\\Acme",
                "file": name,
                "note": "",
                "bytes": bytes.len(),
                "sha256": rbu_core::update::sha256_bytes(&bytes),
            }));
        }
        let manifest = serde_json::json!({
            "version": 2,
            "created_unix": 1_700_000_000i64,
            "entries": entries,
        });
        std::fs::write(
            backup.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
    }

    /// A history whose newest run wrote two manifest-verified `.reg` backups.
    fn with_backup(dir: &Path) -> (UninstallHistory, std::path::PathBuf) {
        let backup = dir.join("backups").join("gui-uninstall-1700000000");
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("key-1.reg"), b"Windows Registry Editor").unwrap();
        std::fs::write(backup.join("key-2.reg"), b"Windows Registry Editor").unwrap();
        write_manifest(&backup);
        let mut history = UninstallHistory::load_for_test(dir.join("uninstall-history.json"));
        // `record` reverses the batch, so the last entry becomes row 0.
        history
            .record(vec![
                entry(
                    "Dead Key",
                    1_700_100_000,
                    0,
                    RemovalOutcome::DeadEntryRemoved,
                ),
                UninstallHistoryEntry {
                    backup_dir: Some(backup.clone()),
                    ..entry(
                        "Ghost App",
                        1_700_000_000,
                        3_072,
                        RemovalOutcome::Uninstalled,
                    )
                },
            ])
            .unwrap();
        (history, backup)
    }

    /// Simulates the worker snapshot: enumerates folders/manifests here
    /// (test-only) and hands the result to the modal as `HistoryLoaded` would.
    fn install_cache(state: &mut HistoryUiState, history: &UninstallHistory) {
        let backups = history
            .entries()
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let directory = entry.backup_dir.as_deref()?;
                crate::state::history::inspect_backup_folder(directory, UiLanguage::En)
                    .map(|folder| (index, folder))
            })
            .collect();
        let quarantines =
            crate::state::history::quarantine_cache(history.entries(), UiLanguage::En);
        state.install_cache(history, backups, quarantines);
    }

    /// Painted audit of the populated modal in both themes: 680px radius-8 card,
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

            let cards = rects_with_radius(&shapes, 8);
            assert!(
                cards
                    .iter()
                    .any(|rect| (rect.width() - (MODAL_MAX_WIDTH + 32.0)).abs() <= 2.0),
                "{theme_setting:?}: no 680px radius-8 modal card, got {cards:?}"
            );

            for label in [
                "Uninstall history",
                "recorded removals",
                "estimated size removed",
                "3.0 KB",
                "Date (UTC)",
                "Application",
                "Source",
                "Est. size",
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
                Some(tokens.badge_invalid_fg),
                "{theme_setting:?}: Failed is not a danger badge"
            );
            let quiet = text_color(&shapes, "Uninstalled")
                .unwrap_or_else(|| panic!("{theme_setting:?}: the normal outcome is missing"));
            assert_ne!(
                quiet, tokens.badge_invalid_fg,
                "{theme_setting:?}: a normal removal must not be a danger badge"
            );
            assert_ne!(
                quiet, tokens.badge_unsigned_fg,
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
                !has("Est. size"),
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
        let (commands, _commands_rx) = std::sync::mpsc::channel();
        let shapes = paint(900.0, 760.0, ThemeSetting::Light, |ui| {
            super::show(
                ui.ctx(),
                &mut state,
                &mut history,
                &commands,
                false,
                UiLanguage::En,
            );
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
        let (commands, _commands_rx) = std::sync::mpsc::channel();
        let shapes = paint(560.0, 700.0, ThemeSetting::Light, |ui| {
            super::show(
                ui.ctx(),
                &mut state,
                &mut history,
                &commands,
                false,
                UiLanguage::En,
            );
        });
        let cards = rects_with_radius(&shapes, 8);
        assert!(
            cards
                .iter()
                .any(|rect| rect.width() < 520.0 && rect.width() > 400.0),
            "the modal must shrink with the viewport, got {cards:?}"
        );
    }

    /// The backup strip in both themes: the two actions, the `.reg` count, an
    /// opaque panel hairline, and no text cut by a clip box.
    #[test]
    fn backup_strip_paints_both_actions_in_both_themes() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let (mut history, backup) = with_backup(dir.path());
            let mut state = HistoryUiState {
                open: true,
                ..HistoryUiState::default()
            };
            install_cache(&mut state, &history);
            let shapes = paint_modal(theme_setting, &mut history, &mut state);
            let painted = texts(&shapes);
            let has = |label: &str| painted.iter().any(|(text, _)| text == label);

            // Opening the modal lands on the newest run that has a backup.
            assert_eq!(
                state
                    .selected
                    .and_then(|index| history.entries().get(index))
                    .map(|entry| entry.display_name.as_str()),
                Some("Ghost App"),
                "the strip opens on the run whose backups still exist"
            );
            for label in [
                "Registry backup",
                "Open backup",
                "Restore .reg",
                "2 .reg files",
                "Ghost App",
            ] {
                assert!(has(label), "{theme_setting:?}: {label:?} is not painted");
            }
            // The full path is in the tooltip, not squeezed into the strip.
            assert!(
                painted
                    .iter()
                    .any(|(text, _)| text.contains("gui-uninstall-1700000000")),
                "{theme_setting:?}: the backup folder is not named"
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: backup strip text is clipped: {:?}",
                clipped_text(&shapes)
            );
            // Secondary buttons carry the 3:1 control outline in both themes.
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            assert!(
                shapes.iter().any(|clipped| matches!(
                    &clipped.shape,
                    egui::Shape::Rect(rect)
                        if rect.stroke.color == tokens.control_border
                            && (rect.stroke.width - 1.0).abs() < f32::EPSILON
                )),
                "{theme_setting:?}: the strip buttons have no control outline"
            );
            // The restored path is the folder the run recorded.
            let canonical_backup =
                rbu_core::FileSystem::canonicalize(&rbu_core::RealFileSystem, &backup).unwrap();
            assert_eq!(
                state
                    .selected_backup()
                    .map(|(dir, files)| (dir, files.len())),
                Some((canonical_backup.as_path(), 2))
            );
        }
    }

    /// While an uninstall run is active the restore controls stay visible
    /// (disabled) and Open backup keeps working; nothing arms or dispatches.
    #[test]
    fn backup_strip_stays_visible_but_blocked_during_a_run() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, _backup) = with_backup(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        let (commands, _commands_rx) = std::sync::mpsc::channel();
        let shapes = paint(900.0, 760.0, ThemeSetting::Light, |ui| {
            super::show(
                ui.ctx(),
                &mut state,
                &mut history,
                &commands,
                true,
                UiLanguage::En,
            );
        });
        let painted = texts(&shapes);
        for label in ["Registry backup", "Restore .reg", "Open backup"] {
            assert!(
                painted.iter().any(|(text, _)| text == label),
                "{label:?} is not painted"
            );
        }
        assert!(!state.restore_armed, "a blocked restore must not arm");
        assert!(!state.restoring, "a blocked restore must not start");
    }

    /// A stale folder leaves no action on screen; a fresh result turns into a
    /// success notice, and the confirm step never fires twice.
    #[test]
    fn backup_actions_track_the_folder_and_the_confirmation() {
        let expected = if rbu_win32::recovery::elevated() {
            "Confirm restore (HKLM)"
        } else {
            "Confirm restore"
        };
        let dir = tempfile::tempdir().unwrap();
        let (mut history, backup) = with_backup(dir.path());
        std::fs::remove_dir_all(&backup).unwrap();

        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        // The worker snapshot after the deletion carries no cache entry.
        install_cache(&mut state, &history);
        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        let painted = texts(&shapes);
        assert!(!painted.iter().any(|(text, _)| text == "Restore .reg"));
        assert_eq!(state.selected, None, "a deleted folder is not selectable");

        // With the folder back, arming swaps the pair for a confirmation.
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("key-1.reg"), b"x").unwrap();
        std::fs::write(backup.join("key-2.reg"), b"x").unwrap();
        write_manifest(&backup);
        let mut state = HistoryUiState {
            open: true,
            selected: Some(0),
            restore_armed: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        let painted = texts(&shapes);
        assert!(painted.iter().any(|(text, _)| text == expected));
        assert!(painted.iter().any(|(text, _)| text == "Keep"));
        assert!(!painted.iter().any(|(text, _)| text == "Restore .reg"));

        state.on_restored(Ok("Restored 1 registry backup(s)".into()));
        assert!(!state.restoring);
        assert!(!state.restore_armed);
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        let painted = texts(&shapes);
        assert!(
            painted
                .iter()
                .any(|(text, _)| text.starts_with("Restored 1 registry backup")),
            "the success notice is painted"
        );
        assert!(
            !painted.iter().any(|(text, _)| text == expected),
            "a finished restore disarms the confirmation"
        );

        // Selecting a run with no backups drops the strip instead of acting on
        // the previous run's folder.
        state.select(&history, 1);
        assert_eq!(state.selected, None);
        assert!(state.selected_backup().is_none());
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        let painted = texts(&shapes);
        assert!(!painted.iter().any(|(text, _)| text == "Restore .reg"));
        assert!(!painted.iter().any(|(text, _)| text == "Registry backup"));
    }

    /// Painting renders only from the installed cache: deleting the folder
    /// underneath changes nothing until the worker installs a fresh snapshot,
    /// and a fresh empty snapshot prunes the vanished selection.
    #[test]
    fn cached_backups_render_without_probing_and_fresh_cache_prunes() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, backup) = with_backup(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        std::fs::remove_dir_all(&backup).unwrap();

        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        let painted = texts(&shapes);
        assert!(painted.iter().any(|(text, _)| text == "2 .reg files"));
        assert_eq!(
            painted.iter().filter(|(text, _)| text == "Backup").count(),
            1,
            "only the cached row carries the backup badge"
        );
        assert!(state.has_backup(0));
        assert!(!state.has_backup(1));
        assert_eq!(
            state.selected_backup().map(|(_, files)| files.len()),
            Some(2)
        );

        // The worker's fresh snapshot (folder gone) prunes the selection.
        state.restore_armed = true;
        state.install_cache(&history, BTreeMap::new(), QuarantineCache::default());
        assert_eq!(state.selected, None);
        assert!(!state.restore_armed);
        assert!(state.selected_backup().is_none());
        assert!(!state.has_backup(0));
    }

    #[test]
    fn legacy_unhashed_backup_shows_unverified_warning_and_requires_confirmation() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let (mut history, backup) = with_backup(dir.path());
            std::fs::remove_file(backup.join("manifest.json")).unwrap();
            let mut state = HistoryUiState {
                open: true,
                ..HistoryUiState::default()
            };
            install_cache(&mut state, &history);
            let shapes = paint_modal(theme_setting, &mut history, &mut state);
            assert_eq!(
                state.selected_health(),
                Some(&BackupHealth::LegacyUnverified)
            );
            let painted = texts(&shapes);
            let has = |needle: &str| painted.iter().any(|(text, _)| text.contains(needle));
            assert!(
                has("Unverified backup"),
                "{theme_setting:?}: legacy backup missing unverified warning: {painted:?}"
            );
            assert!(
                painted
                    .iter()
                    .any(|(text, _)| text == "Restore unverified .reg"),
                "{theme_setting:?}: legacy restore action must be labelled unverified"
            );

            state.restore_armed = true;
            let shapes = paint_modal(theme_setting, &mut history, &mut state);
            let painted = texts(&shapes);
            assert!(
                painted
                    .iter()
                    .any(|(text, _)| text == "Confirm unverified restore"),
                "{theme_setting:?}: unverified restore needs explicit confirmation"
            );
        }
    }

    #[test]
    fn backup_badge_stays_inside_the_narrow_modal() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, _backup) = with_backup(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        let (commands, _commands_rx) = std::sync::mpsc::channel();
        let shapes = paint(560.0, 700.0, ThemeSetting::Light, |ui| {
            super::show(
                ui.ctx(),
                &mut state,
                &mut history,
                &commands,
                false,
                UiLanguage::En,
            );
        });
        let painted = texts(&shapes);
        assert!(painted.iter().any(|(text, _)| text == "Backup"));
        assert!(
            clipped_text(&shapes).is_empty(),
            "the backup badge clips in a narrow modal: {:?}",
            clipped_text(&shapes)
        );
    }

    #[test]
    fn esc_dismissal_waits_for_an_in_flight_restore() {
        let mut state = HistoryUiState::default();
        assert!(state.can_dismiss());
        state.restoring = true;
        assert!(!state.can_dismiss());
        state.restoring = false;
        assert!(state.can_dismiss());
    }

    /// Before any worker snapshot lands, painting selects nothing rather than
    /// locking in an empty preselection.
    #[test]
    fn preselection_waits_for_the_worker_cache() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, _backup) = with_backup(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        let _ = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        assert_eq!(state.selected, None);
        assert!(!state.preselected);
    }

    #[test]
    fn history_scrollbar_uses_a_dedicated_right_gutter() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let mut history = empty(dir.path());
            let entries: Vec<_> = (0..40)
                .map(|index| {
                    entry(
                        &format!("App {index}"),
                        1_700_000_000 + index * 3600,
                        4096,
                        RemovalOutcome::Uninstalled,
                    )
                })
                .collect();
            history.record(entries).unwrap();
            let mut state = HistoryUiState {
                open: true,
                ..HistoryUiState::default()
            };
            let shapes = paint_modal(theme_setting, &mut history, &mut state);
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let card = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == tokens.surface
                            && rect.corner_radius.nw == 8
                            && rect.rect.width() > 300.0 =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .max_by(|a, b| a.width().total_cmp(&b.width()))
                .expect("history table card");
            let tracks: Vec<_> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == tokens.sunken
                            && (rect.rect.width() - 6.0).abs() < 0.01
                            && rect.rect.height() > 20.0 =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .collect();
            let track = tracks
                .first()
                .copied()
                .unwrap_or_else(|| panic!("history scrollbar missing for {theme_setting:?}"));
            assert!(
                track.left() >= card.left() + card.width() * 0.7,
                "history scrollbar is not in the right gutter: {track:?} in {card:?}"
            );
            assert!(card.right() - track.right() >= 2.0);
        }
    }

    const VIEWPORTS: [(f32, f32); 2] = [(1280.0, 800.0), (960.0, 600.0)];

    /// A history whose only entry owns a valid active quarantine batch.
    /// The batch also holds a verified nested `.reg` backup, so the unified
    /// strip must win over the legacy registry controls.
    fn with_quarantine(dir: &Path) -> (UninstallHistory, PathBuf) {
        let batch = test_fixture::write_batch(&dir.join("quarantine"), BatchState::Active);
        let backup = batch.join("registry-backup");
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("key-1.reg"), b"Windows Registry Editor").unwrap();
        std::fs::write(backup.join("key-2.reg"), b"Windows Registry Editor").unwrap();
        write_manifest(&backup);
        let mut history = empty(dir);
        history
            .record(vec![UninstallHistoryEntry {
                backup_dir: Some(backup),
                quarantine_dir: Some(batch.clone()),
                ..entry(
                    "Ghost App",
                    1_700_000_000,
                    3_072,
                    RemovalOutcome::Uninstalled,
                )
            }])
            .unwrap();
        (history, batch)
    }

    fn assert_fits(shapes: &[egui::epaint::ClippedShape], width: f32, height: f32) {
        let clipped = clipped_text(shapes);
        assert!(clipped.is_empty(), "modal text is clipped: {clipped:?}");
        for (text, rect) in texts(shapes) {
            assert!(
                rect.left() >= -0.5
                    && rect.right() <= width + 0.5
                    && rect.top() >= -0.5
                    && rect.bottom() <= height + 0.5,
                "{text:?} paints outside the {width}x{height} viewport: {rect:?}"
            );
        }
    }

    /// WCAG AA for every text/background pair the History strip and notices use.
    fn assert_history_contrast(tokens: &theme::Tokens, label: &str) {
        for (name, fg, bg) in [
            ("text on well", tokens.text, tokens.well),
            ("muted on well", tokens.text_muted, tokens.well),
            ("faint on well", tokens.text_faint, tokens.well),
            ("text on surface", tokens.text, tokens.surface),
            ("success notice", tokens.success, tokens.success_soft),
            ("warning notice", tokens.warning, tokens.warning_soft),
            ("danger notice", tokens.danger, tokens.danger_soft),
        ] {
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.5,
                "{label}: {name} contrast {ratio:.2} is below 4.5"
            );
        }
    }

    fn partial_conflict_report() -> RestoreReport {
        RestoreReport {
            already_restored: 0,
            files_restored: 1,
            files_conflicted: 2,
            files_in_recycle_bin: 1,
            registry_restored: 1,
            startup_restored: 1,
            errors: vec![
                RestoreItemError {
                    category: RestoreCategory::File,
                    id: "file-0002".to_owned(),
                    path: r"C:\Program Files (x86)\Example Corporation\Ghost App\data\resources\ghost.bin".to_owned(),
                    reason: RestoreErrorReason::ConflictExists,
                    message: "destination exists".to_owned(),
                },
                RestoreItemError {
                    category: RestoreCategory::File,
                    id: "dir-0001".to_owned(),
                    path: r"C:\Users\someuser\AppData\Local\Packages\ExampleCorporation.GhostApp_8wekyb3d8bbwe\LocalState\ghost.db".to_owned(),
                    reason: RestoreErrorReason::ConflictExists,
                    message: "destination exists".to_owned(),
                },
            ],
        }
    }

    struct Harness {
        ctx: egui::Context,
        commands: Sender<GuiCommand>,
        rx: std::sync::mpsc::Receiver<GuiCommand>,
        width: f32,
        height: f32,
    }

    impl Harness {
        fn new(theme: ThemeSetting, width: f32, height: f32) -> Self {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut applied_theme = None;
            let mut applied_dark = None;
            crate::theme::apply(&ctx, theme, &mut applied_theme, &mut applied_dark);
            let active = ctx.theme();
            let mut style = (*ctx.style_of(active)).clone();
            style.animation_time = 0.0;
            ctx.set_style_of(active, style);
            let (commands, rx) = std::sync::mpsc::channel();
            Self {
                ctx,
                commands,
                rx,
                width,
                height,
            }
        }

        fn frame_blocked(
            &self,
            history: &mut UninstallHistory,
            state: &mut HistoryUiState,
            events: Vec<egui::Event>,
            restore_blocked: bool,
        ) -> Vec<egui::epaint::ClippedShape> {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(self.width, self.height),
                )),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(1.0);
            let commands = self.commands.clone();
            self.ctx
                .run_ui(input, |ui| {
                    super::show(
                        ui.ctx(),
                        state,
                        history,
                        &commands,
                        restore_blocked,
                        UiLanguage::En,
                    );
                })
                .shapes
        }

        fn frame(
            &self,
            history: &mut UninstallHistory,
            state: &mut HistoryUiState,
        ) -> Vec<egui::epaint::ClippedShape> {
            self.frame_blocked(history, state, vec![], false)
        }

        fn click_blocked(
            &self,
            history: &mut UninstallHistory,
            state: &mut HistoryUiState,
            label: &str,
            restore_blocked: bool,
        ) -> Vec<egui::epaint::ClippedShape> {
            let _ = self.frame_blocked(history, state, vec![], restore_blocked);
            let shapes = self.frame_blocked(history, state, vec![], restore_blocked);
            let pos = texts(&shapes)
                .into_iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label:?} is not painted"))
                .1
                .center();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for events in [
                vec![egui::Event::PointerMoved(pos)],
                vec![button(true)],
                vec![button(false)],
                vec![],
            ] {
                self.frame_blocked(history, state, events, restore_blocked);
            }
            self.frame_blocked(history, state, vec![], restore_blocked)
        }

        fn click(
            &self,
            history: &mut UninstallHistory,
            state: &mut HistoryUiState,
            label: &str,
        ) -> Vec<egui::epaint::ClippedShape> {
            self.click_blocked(history, state, label, false)
        }

        fn take_commands(&self) -> Vec<GuiCommand> {
            let mut commands = Vec::new();
            while let Ok(command) = self.rx.try_recv() {
                commands.push(command);
            }
            commands
        }
    }

    fn has_label(shapes: &[egui::epaint::ClippedShape], label: &str) -> bool {
        texts(shapes).iter().any(|(text, _)| text == label)
    }

    fn has_text(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
        texts(shapes).iter().any(|(text, _)| text.contains(needle))
    }

    /// Active mixed batch: counts, actions, recycle-bin note, AA contrast and
    /// zero clipping at both viewports in both themes.
    #[test]
    fn quarantine_strip_paints_counts_actions_and_fits_both_viewports() {
        for theme_setting in THEMES {
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            assert_history_contrast(tokens, &format!("{theme_setting:?}"));
            for (width, height) in VIEWPORTS {
                let dir = tempfile::tempdir().unwrap();
                let (mut history, _batch) = with_quarantine(dir.path());
                let mut state = HistoryUiState {
                    open: true,
                    ..HistoryUiState::default()
                };
                install_cache(&mut state, &history);
                let shapes = paint_modal_at(width, height, theme_setting, &mut history, &mut state);
                let painted = texts(&shapes);
                let has = |label: &str| painted.iter().any(|(text, _)| text == label);

                assert_eq!(state.selected, Some(0));
                assert!(
                    state.has_backup(0),
                    "the nested backup is cached, so hiding its controls proves priority"
                );
                for label in [
                    "Quarantine batch",
                    "Active",
                    "2 files · 1 folder · 1 registry backup · 1 startup item · 14.0 KB",
                    "Restore all",
                    "Open folder",
                    "Delete quarantine",
                    "Restore 1 item from the Windows Recycle Bin.",
                ] {
                    assert!(
                        has(label),
                        "{theme_setting:?} {width}x{height}: {label:?} is not painted"
                    );
                }
                assert!(
                    !painted
                        .iter()
                        .any(|(text, _)| text == "Restore .reg" || text == "Registry backup"),
                    "{theme_setting:?} {width}x{height}: legacy controls shown beside quarantine"
                );
                assert_fits(&shapes, width, height);
            }
        }
    }

    /// A legacy `.reg`-only entry keeps the original strip untouched.
    #[test]
    fn legacy_reg_strip_is_unchanged_at_both_viewports() {
        for theme_setting in THEMES {
            for (width, height) in VIEWPORTS {
                let dir = tempfile::tempdir().unwrap();
                let (mut history, _backup) = with_backup(dir.path());
                let mut state = HistoryUiState {
                    open: true,
                    ..HistoryUiState::default()
                };
                install_cache(&mut state, &history);
                let shapes = paint_modal_at(width, height, theme_setting, &mut history, &mut state);
                assert_eq!(state.selected, Some(0));
                for label in [
                    "Registry backup",
                    "Restore .reg",
                    "Open backup",
                    "2 .reg files",
                ] {
                    assert!(
                        has_label(&shapes, label),
                        "{theme_setting:?} {width}x{height}: {label:?} is missing"
                    );
                }
                assert!(!has_text(&shapes, "Quarantine batch"));
                assert!(!has_label(&shapes, "Restore all"));
                assert_fits(&shapes, width, height);
            }
        }
    }

    /// A partial restore names every conflicting path, keeps the warning tone,
    /// and survives the cache reload that flips the batch to Partially restored.
    #[test]
    fn partial_conflict_notice_names_every_path_and_survives_reload() {
        let mut report = partial_conflict_report();
        report.errors.push(RestoreItemError {
            category: RestoreCategory::Registry,
            id: "backup-0001".into(),
            path: "registry".into(),
            reason: RestoreErrorReason::Platform,
            message: "Registry conflict: preserved Number".into(),
        });
        let (expected_tone, expected_message) = super::restore_notice(&report, UiLanguage::En);
        assert_eq!(expected_tone, Tone::Warning);
        for theme_setting in THEMES {
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            for (width, height) in VIEWPORTS {
                let dir = tempfile::tempdir().unwrap();
                let (mut history, batch) = with_quarantine(dir.path());
                let mut state = HistoryUiState {
                    open: true,
                    ..HistoryUiState::default()
                };
                install_cache(&mut state, &history);
                state.on_quarantine_restored(batch.clone(), Ok(report.clone()));
                let shapes = paint_modal_at(width, height, theme_setting, &mut history, &mut state);
                let message = &expected_message;
                for needle in [
                    "Restored 1 file(s), 1 registry backup(s), 1 startup item(s).",
                    r"C:\Program Files (x86)\Example Corporation\Ghost App\data\resources\ghost.bin",
                    r"C:\Users\someuser\AppData\Local\Packages\ExampleCorporation.GhostApp_8wekyb3d8bbwe\LocalState\ghost.db",
                    "already exist at the destination and were kept in quarantine",
                    "Registry conflict: preserved Number",
                    "Recycle Bin",
                ] {
                    assert!(
                        message.contains(needle),
                        "notice is missing {needle:?}: {message}"
                    );
                }
                let runs = text_runs(&shapes, message);
                assert_eq!(
                    runs.len(),
                    1,
                    "{theme_setting:?}: conflict notice not painted"
                );
                assert!(
                    runs[0].is_exactly(tokens.warning),
                    "{theme_setting:?}: conflict notice is not warning-toned: {:?}",
                    runs[0]
                );
                // Reload after the worker re-inspects the now-partial manifest.
                test_fixture::write_batch(
                    &dir.path().join("quarantine"),
                    BatchState::PartiallyRestored,
                );
                install_cache(&mut state, &history);
                let shapes = paint_modal_at(width, height, theme_setting, &mut history, &mut state);
                assert!(has_label(&shapes, "Partially restored"));
                assert!(has_label(&shapes, "Restore all"));
                assert!(has_label(&shapes, "Delete quarantine"));
                assert!(
                    text_runs(&shapes, message).len() == 1,
                    "the restore notice must survive the reload"
                );
                assert_fits(&shapes, width, height);
            }
        }
    }

    #[test]
    fn many_long_conflict_paths_scroll_without_pushing_the_footer_off_960x600() {
        let mut report = partial_conflict_report();
        report.errors = (0..4)
            .map(|index| RestoreItemError {
                category: RestoreCategory::File,
                id: format!("file-{index:04}"),
                path: format!(
                    r"C:\Users\someuser\AppData\Local\Packages\ExampleCorporation.GhostApp_8wekyb3d8bbwe\LocalState\deeply\nested\folder-{index}\ghost-data-file-with-a-long-name.bin"
                ),
                reason: RestoreErrorReason::ConflictExists,
                message: "destination exists".to_owned(),
            })
            .collect();
        report.files_conflicted = 4;
        let (_, message) = super::restore_notice(&report, UiLanguage::En);
        for index in 0..4 {
            assert!(message.contains(&format!("folder-{index}")));
        }
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let (mut history, batch) = with_quarantine(dir.path());
            let mut state = HistoryUiState {
                open: true,
                ..HistoryUiState::default()
            };
            install_cache(&mut state, &history);
            state.on_quarantine_restored(batch.clone(), Ok(report.clone()));
            let shapes = paint_modal_at(960.0, 600.0, theme_setting, &mut history, &mut state);
            assert!(has_text(&shapes, &message));
            assert!(has_label(&shapes, "Close"));
            assert!(has_label(&shapes, "Clear history"));
            assert_fits(&shapes, 960.0, 600.0);
        }
    }

    #[test]
    fn synthetic_cleanup_only_history_entry_is_selectable() {
        let dir = tempfile::tempdir().unwrap();
        let batch = test_fixture::write_batch(&dir.path().join("quarantine"), BatchState::Active);
        let mut history =
            UninstallHistory::load_for_test(dir.path().join("uninstall-history.json"));
        history
            .record(vec![UninstallHistoryEntry {
                display_name: "Leftover cleanup".to_owned(),
                timestamp: 1_700_000_000,
                publisher: None,
                version: None,
                source: "Leftovers".to_owned(),
                reclaimed_bytes: 0,
                outcome: RemovalOutcome::PartialCleanup,
                backup_dir: None,
                quarantine_dir: Some(batch.clone()),
                ..Default::default()
            }])
            .unwrap();
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        state.select(&history, 0);
        assert_eq!(state.selected, Some(0));
        assert!(state.selected_quarantine().is_some());
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        assert!(has_text(&shapes, "Leftover cleanup"));
        assert!(has_label(&shapes, "Restore all"));
    }

    /// Click-driven two-step restore/purge: first click arms, Keep cancels,
    /// confirmation dispatches once, and busy disables further clicks.
    #[test]
    fn quarantine_actions_arm_cancel_confirm_and_lock_while_busy() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, batch) = with_quarantine(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        let harness = Harness::new(ThemeSetting::Light, 1280.0, 800.0);
        let _ = harness.frame(&mut history, &mut state);
        assert_eq!(state.selected, Some(0));

        // Delete: first click only arms; Keep cancels without a command.
        let _ = harness.click(&mut history, &mut state, "Delete quarantine");
        assert!(state.purge_armed);
        assert!(!state.restore_armed);
        assert!(harness.take_commands().is_empty(), "arming must not purge");
        let shapes = harness.frame(&mut history, &mut state);
        assert!(has_label(&shapes, "Confirm delete"));
        assert!(has_label(&shapes, "Keep"));
        assert!(!has_label(&shapes, "Delete quarantine"));
        let _ = harness.click(&mut history, &mut state, "Keep");
        assert!(!state.purge_armed);
        assert!(harness.take_commands().is_empty());
        let shapes = harness.frame(&mut history, &mut state);
        assert!(has_label(&shapes, "Delete quarantine"));

        // Restore: arm, cancel, arm again and confirm.
        let confirm = if rbu_win32::recovery::elevated() {
            "Confirm restore (HKLM)"
        } else {
            "Confirm restore"
        };
        let _ = harness.click(&mut history, &mut state, "Restore all");
        assert!(state.restore_armed);
        assert!(
            harness.take_commands().is_empty(),
            "arming must not restore"
        );
        let shapes = harness.frame(&mut history, &mut state);
        assert!(has_label(&shapes, confirm));
        assert!(has_label(&shapes, "Keep"));
        assert!(!has_label(&shapes, "Restore all"));
        let _ = harness.click(&mut history, &mut state, "Keep");
        assert!(!state.restore_armed);

        let _ = harness.click(&mut history, &mut state, "Restore all");
        let _ = harness.click(&mut history, &mut state, confirm);
        let commands = harness.take_commands();
        assert_eq!(commands.len(), 1, "confirm dispatches exactly one restore");
        match &commands[0] {
            GuiCommand::RestoreQuarantine { directory } => assert_eq!(directory, &batch),
            _ => panic!("expected RestoreQuarantine"),
        }
        assert!(state.restoring && state.quarantine_restoring);
        assert!(!state.restore_armed);
        let shapes = harness.frame(&mut history, &mut state);
        assert!(has_label(&shapes, "Restoring…"));
        assert!(!has_label(&shapes, confirm));
        // Busy: Restore all is painted but disabled, so clicking it is inert.
        let _ = harness.click(&mut history, &mut state, "Restore all");
        assert!(!state.restore_armed);
        assert!(
            harness.take_commands().is_empty(),
            "busy must not re-dispatch"
        );

        state.on_quarantine_restored(
            batch.clone(),
            Ok(RestoreReport {
                already_restored: 0,
                files_restored: 2,
                registry_restored: 1,
                ..RestoreReport::default()
            }),
        );
        assert!(!state.restoring && !state.quarantine_restoring);
        let shapes = harness.frame(&mut history, &mut state);
        assert!(!has_label(&shapes, "Restoring…"));
        assert!(has_text(
            &shapes,
            "Restored 2 file(s), 1 registry backup(s), 0 startup item(s)."
        ));

        // Delete: confirm dispatches, busy locks, clean purge clears the strip.
        let _ = harness.click(&mut history, &mut state, "Delete quarantine");
        let _ = harness.click(&mut history, &mut state, "Confirm delete");
        let commands = harness.take_commands();
        assert_eq!(commands.len(), 1, "confirm dispatches exactly one purge");
        match &commands[0] {
            GuiCommand::PurgeQuarantine { directory, .. } => assert_eq!(directory, &batch),
            _ => panic!("expected PurgeQuarantine"),
        }
        assert!(state.restoring && state.purging);
        let shapes = harness.frame(&mut history, &mut state);
        assert!(has_label(&shapes, "Deleting…"));
        state.on_quarantine_purged(
            batch.clone(),
            Ok(rbu_core::quarantine::PurgeReport {
                already_absent: 0,
                files_purged: 3,
                registry_purged: 1,
                startup_purged: 1,
                errors: Vec::new(),
            }),
        );
        // What app/events.rs does on a clean purge: clear the pointer, prune,
        // then reload the history.
        assert_eq!(history.clear_quarantine_dir(&batch).unwrap(), 1);
        state.prune_selection(&history);
        assert_eq!(
            state.selected, None,
            "a purged entry must not stay selected"
        );
        assert!(state.selected_quarantine().is_none());
        let shapes = harness.frame(&mut history, &mut state);
        assert!(!has_text(&shapes, "Quarantine batch"));
        assert!(!has_label(&shapes, "Delete quarantine"));
        assert!(!has_label(&shapes, "Restore all"));
        let message = "Permanently deleted 3 file(s), 1 registry backup(s), 1 startup item(s) from this batch.";
        assert!(
            text_runs(&shapes, message).len() == 1,
            "clean purge keeps its success notice"
        );
    }

    /// A clean purge must match the batch and evict its nested backup cache even
    /// when the worker canonicalized the paths and the batch is already gone.
    #[test]
    fn purge_evicts_nested_backup_across_canonical_forms_and_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let (history, batch) = with_quarantine(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        assert!(state.quarantines.contains_key(&0));
        assert!(state.backups.contains_key(&0));
        // Canonical long form vs the raw tempdir spelling (8.3 short on CI).
        state.quarantines.get_mut(&0).unwrap().directory = std::fs::canonicalize(&batch).unwrap();
        state.backups.get_mut(&0).unwrap().directory =
            std::fs::canonicalize(batch.join("registry-backup")).unwrap();
        // The clean purge removes the batch before the UI folds in the report.
        std::fs::remove_dir_all(&batch).unwrap();
        state.on_quarantine_purged(
            batch,
            Ok(rbu_core::quarantine::PurgeReport {
                already_absent: 0,
                files_purged: 1,
                registry_purged: 1,
                startup_purged: 0,
                errors: Vec::new(),
            }),
        );
        assert!(!state.quarantines.contains_key(&0), "batch matched");
        assert!(!state.backups.contains_key(&0), "nested backup evicted");
    }

    /// While a run is active both destructive actions stay visible, disabled,
    /// and a batch that is already fully restored cannot arm.
    #[test]
    fn quarantine_actions_are_disabled_during_a_run_and_after_restore() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, _batch) = with_quarantine(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        let harness = Harness::new(ThemeSetting::Dark, 960.0, 600.0);
        let _ = harness.frame_blocked(&mut history, &mut state, vec![], true);
        let shapes = harness.frame_blocked(&mut history, &mut state, vec![], true);
        for label in [
            "Quarantine batch",
            "Restore all",
            "Open folder",
            "Delete quarantine",
        ] {
            assert!(has_label(&shapes, label), "blocked strip hides {label:?}");
        }
        let _ = harness.click_blocked(&mut history, &mut state, "Restore all", true);
        let _ = harness.click_blocked(&mut history, &mut state, "Delete quarantine", true);
        assert!(!state.restore_armed && !state.purge_armed);
        assert!(harness.take_commands().is_empty());
        assert_fits(&shapes, 960.0, 600.0);

        let restored_dir = tempfile::tempdir().unwrap();
        let batch = test_fixture::write_batch(
            &restored_dir.path().join("quarantine"),
            BatchState::Restored,
        );
        let mut restored = empty(restored_dir.path());
        restored
            .record(vec![UninstallHistoryEntry {
                quarantine_dir: Some(batch),
                ..entry(
                    "Restored App",
                    1_700_000_000,
                    0,
                    RemovalOutcome::Uninstalled,
                )
            }])
            .unwrap();
        let mut restored_state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut restored_state, &restored);
        let harness = Harness::new(ThemeSetting::Light, 960.0, 600.0);
        let _ = harness.frame(&mut restored, &mut restored_state);
        let shapes = harness.frame(&mut restored, &mut restored_state);
        assert!(has_label(&shapes, "Restored"));
        assert_eq!(
            restored_state
                .selected_quarantine()
                .map(|b| b.can_restore()),
            Some(false)
        );
        let _ = harness.click(&mut restored, &mut restored_state, "Restore all");
        assert!(!restored_state.restore_armed, "Restored batch cannot arm");
        assert!(harness.take_commands().is_empty());
    }

    /// Quarantine-only rows are selectable before caches finish, survive the
    /// cache install, and show why when the manifest is unavailable.
    #[test]
    fn quarantine_only_entry_selects_before_cache_and_explains_unavailable_batch() {
        let dir = tempfile::tempdir().unwrap();
        let newer = test_fixture::write_batch(&dir.path().join("newer"), BatchState::Active);
        let older = test_fixture::write_batch(&dir.path().join("older"), BatchState::Active);
        let mut history = empty(dir.path());
        // record() reverses, so the last entry becomes row 0.
        history
            .record(vec![
                UninstallHistoryEntry {
                    quarantine_dir: Some(older.clone()),
                    ..entry("Older Batch", 1_700_000_000, 0, RemovalOutcome::Uninstalled)
                },
                UninstallHistoryEntry {
                    quarantine_dir: Some(newer.clone()),
                    ..entry("Newer Batch", 1_700_000_100, 0, RemovalOutcome::Uninstalled)
                },
                entry("Plain Tool", 1_700_000_200, 0, RemovalOutcome::Uninstalled),
            ])
            .unwrap();
        // Rows: 0 Plain Tool, 1 Newer Batch, 2 Older Batch.
        let mut state = HistoryUiState {
            open: true,
            preselected: true,
            ..HistoryUiState::default()
        };
        state.select(&history, 1);
        assert_eq!(
            state.selected,
            Some(1),
            "quarantine row selects before cache"
        );
        state.select(&history, 0);
        assert_eq!(
            state.selected, None,
            "row without backups or batch clears it"
        );
        state.select(&history, 1);
        install_cache(&mut state, &history);
        assert_eq!(
            state.selected,
            Some(1),
            "cache install must not drop a quarantine-only selection"
        );
        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        assert!(has_label(&shapes, "Quarantine batch"));
        assert!(has_label(&shapes, "Restore all"));

        // A fresh cache without the manifest keeps the row selected and shows
        // an explicit unavailable note instead of a restore button.
        state.install_cache(&history, BTreeMap::new(), QuarantineCache::default());
        assert_eq!(state.selected, Some(1));
        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        assert!(has_text(
            &shapes,
            "This quarantine batch is unavailable: its manifest is missing or failed verification."
        ));
        assert!(!has_label(&shapes, "Restore all"));
        assert!(!has_label(&shapes, "Delete quarantine"));
        assert!(!has_label(&shapes, "Restore .reg"));

        // Missing and inaccessible batches get distinct guidance.
        let missing_message = "This quarantine batch is missing: its folder is no longer at the recorded path. Nothing can be restored from it.";
        state.install_cache(
            &history,
            BTreeMap::new(),
            QuarantineCache {
                batches: BTreeMap::new(),
                unavailable: BTreeMap::from([(1, QuarantineUnavailable::Missing)]),
            },
        );
        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        assert!(has_text(&shapes, missing_message));
        assert!(!has_text(
            &shapes,
            "This quarantine batch is not accessible to this session. It may be stored in the administrator-only recovery store; run RBU as administrator with the same Windows account to inspect or restore it."
        ));

        let inaccessible_message = "This quarantine batch is not accessible to this session. It may be stored in the administrator-only recovery store; run RBU as administrator with the same Windows account to inspect or restore it.";
        state.install_cache(
            &history,
            BTreeMap::new(),
            QuarantineCache {
                batches: BTreeMap::new(),
                unavailable: BTreeMap::from([(1, QuarantineUnavailable::Inaccessible)]),
            },
        );
        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        assert!(has_text(&shapes, inaccessible_message));
        assert!(!has_text(&shapes, missing_message));
        assert!(!has_label(&shapes, "Restore all"));
    }

    /// An unreadable manifest falls back to a still-valid legacy `.reg` backup.
    #[test]
    fn invalid_manifest_falls_back_to_legacy_reg_strip() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("backups").join("gui-uninstall-1700000000");
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("key-1.reg"), b"Windows Registry Editor").unwrap();
        std::fs::write(backup.join("key-2.reg"), b"Windows Registry Editor").unwrap();
        write_manifest(&backup);
        let mut batch =
            test_fixture::write_batch(&dir.path().join("quarantine"), BatchState::Active);
        std::fs::write(batch.join("manifest.json"), b"{not json").unwrap();
        batch.push("manifest.json");
        let batch_dir = batch.parent().unwrap();
        let mut history = empty(dir.path());
        history
            .record(vec![UninstallHistoryEntry {
                backup_dir: Some(backup),
                quarantine_dir: Some(batch_dir.to_path_buf()),
                ..entry("Ghost App", 1_700_000_000, 0, RemovalOutcome::Uninstalled)
            }])
            .unwrap();
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);
        let shapes = paint_modal(ThemeSetting::Light, &mut history, &mut state);
        assert_eq!(state.selected, Some(0));
        assert!(has_label(&shapes, "Registry backup"));
        assert!(has_label(&shapes, "Restore .reg"));
        assert!(has_label(&shapes, "Open backup"));
        assert!(!has_text(&shapes, "Quarantine batch"));
        assert!(!has_label(&shapes, "Restore all"));
    }

    /// Restore/purge errors and partial purges keep the strip and never claim
    /// success; failed purge leaves the batch actionable for retry.
    #[test]
    fn quarantine_error_and_partial_purge_notices_keep_the_strip() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, batch) = with_quarantine(dir.path());
        let mut state = HistoryUiState {
            open: true,
            ..HistoryUiState::default()
        };
        install_cache(&mut state, &history);

        state.on_quarantine_restored(batch.clone(), Err("manifest is missing".to_owned()));
        assert!(!state.restoring && !state.quarantine_restoring);
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        assert!(has_text(
            &shapes,
            "Could not restore this quarantine batch: manifest is missing"
        ));
        assert!(!has_text(&shapes, "Restored "));
        assert!(has_label(&shapes, "Restore all"));

        let partial = rbu_core::quarantine::PurgeReport {
            already_absent: 0,
            files_purged: 1,
            registry_purged: 0,
            startup_purged: 0,
            errors: vec![RestoreItemError {
                category: RestoreCategory::File,
                id: "file-0002".to_owned(),
                path: r"C:\Program Files\Ghost\data.bin".to_owned(),
                reason: RestoreErrorReason::Locked,
                message: "file is in use".to_owned(),
            }],
        };
        state.on_quarantine_purged(batch.clone(), Ok(partial));
        assert!(!state.restoring && !state.purging);
        assert!(
            state.selected_quarantine().is_some(),
            "a partial purge keeps the batch and its summary"
        );
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        assert!(has_text(
            &shapes,
            "1 item(s) could not be deleted; the batch was kept"
        ));
        assert!(has_label(&shapes, "Delete quarantine"));
        assert!(has_label(&shapes, "Restore all"));

        state.on_quarantine_purged(batch, Err("directory is gone".to_owned()));
        let shapes = paint_modal(ThemeSetting::Dark, &mut history, &mut state);
        assert!(has_text(
            &shapes,
            "Could not delete this quarantine batch: directory is gone"
        ));
        assert!(state.selected_quarantine().is_some());
    }

    #[test]
    fn r19_on_quarantine_purged_evicts_all_rows_sharing_the_batch() {
        use rbu_core::quarantine::{BatchState, PurgeReport};
        let dir = tempfile::tempdir().unwrap();
        let batch_dir = test_fixture::write_batch(dir.path(), BatchState::Active);
        let summary =
            crate::state::history::inspect_quarantine_batch(&batch_dir, UiLanguage::En).unwrap();
        let mut state = HistoryUiState::default();
        state.quarantines.insert(0, summary.clone());
        state.quarantines.insert(1, summary);

        let report = PurgeReport {
            already_absent: 0,
            files_purged: 1,
            registry_purged: 0,
            startup_purged: 0,
            errors: Vec::new(),
        };
        state.on_quarantine_purged(batch_dir, Ok(report));
        assert!(
            state.quarantines.is_empty(),
            "all rows pointing to the purged batch must be evicted"
        );
    }
}
