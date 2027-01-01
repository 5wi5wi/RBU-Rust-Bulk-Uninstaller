//! Header row: the tri-state select-all box and one sortable, draggable button
//! per visible column, sharing the painted 7x4 chevron with the Startup table.

use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::table_prefs::{ColumnOrder, TableColumn};

use super::columns::*;
use super::*;

const REORDER_STATE_ID: &str = "rbu-apps-table-column-reorder";
const REORDER_DRAG_THRESHOLD: f32 = 6.0;

#[derive(Clone, Debug)]
struct ColumnDragState {
    column: TableColumn,
    press_x: f32,
    active: bool,
}

fn reorder_id() -> egui::Id {
    egui::Id::new(REORDER_STATE_ID)
}

fn load_drag(ui: &Ui) -> Option<ColumnDragState> {
    ui.data(|data| data.get_temp::<Option<ColumnDragState>>(reorder_id()))
        .flatten()
}

fn store_drag(ui: &Ui, state: Option<ColumnDragState>) {
    ui.data_mut(|data| {
        data.insert_temp(reorder_id(), state);
    });
}

/// Paints the header and returns its bottom edge, row response, and the painted
/// screen rectangles of each visible data column for drag-and-drop reordering.
#[allow(clippy::too_many_arguments)]
pub(super) fn header(
    header: &mut egui_extras::TableRow<'_, '_>,
    ordered: &[TableColumn],
    sorted: SortKey,
    ascending: bool,
    all_selected: bool,
    some_selected: bool,
    actions: &mut Vec<RowAction>,
    lang: UiLanguage,
) -> (f32, egui::Response, Vec<(TableColumn, Rect)>) {
    header.col(|ui| {
        pad_checkbox(ui);
        let response = fluent_checkbox(
            ui,
            all_selected,
            some_selected,
            if all_selected {
                i18n::t(lang, TextKey::CommonClearSelection)
            } else {
                i18n::t(lang, TextKey::TableHeaderSelectAllShownApplications)
            },
        );
        if response.clicked() {
            actions.push(if all_selected {
                RowAction::DeselectVisible
            } else {
                RowAction::SelectAllFiltered
            });
        }
    });
    header.col(|_ui| {});

    let mut column_rects = Vec::with_capacity(ordered.len());
    for (index, &column) in ordered.iter().enumerate() {
        let is_last = index + 1 == ordered.len();
        let rect = sortable_header(header, column, sorted, ascending, is_last, actions, lang);
        column_rects.push((column, rect));
    }

    let response = header.response();
    (response.rect.bottom(), response, column_rects)
}

#[allow(clippy::too_many_arguments)]
fn sortable_header(
    header: &mut egui_extras::TableRow<'_, '_>,
    column: TableColumn,
    current: SortKey,
    ascending: bool,
    is_last: bool,
    actions: &mut Vec<RowAction>,
    lang: UiLanguage,
) -> Rect {
    let mut cell_rect = Rect::NOTHING;
    header.col(|ui| {
        cell_rect = ui.max_rect();
        let tokens = *theme::tokens(ui);
        let drag_state = load_drag(ui);
        let being_dragged = drag_state
            .as_ref()
            .is_some_and(|drag| drag.active && drag.column == column);
        if being_dragged {
            ui.painter()
                .rect_filled(cell_rect, CornerRadius::same(4), tokens.accent_soft);
        }

        // Keep an inset drag target on the empty header area so users can drag
        // from anywhere on the header while leaving the 10px resize divider
        // boundary untouched for `column_resize::dividers`.
        let half_grab = crate::ui::column_resize::GRAB_ZONE * 0.5;
        let drag_rect = Rect::from_min_max(
            pos2(cell_rect.left() + half_grab, cell_rect.top()),
            pos2(
                (cell_rect.right() - if is_last { 0.0 } else { half_grab })
                    .max(cell_rect.left() + half_grab),
                cell_rect.bottom(),
            ),
        );
        let bg_drag = ui.interact(
            drag_rect,
            egui::Id::new(("apps-col-drag-bg", column.id())),
            Sense::drag(),
        );

        let text = column.label(lang);
        let key = column.sort_key();
        let right_aligned = column.right_aligned();
        let active = current == key;
        let color = if active {
            tokens.text
        } else {
            tokens.text_muted
        };
        let label = RichText::new(text)
            .font(FontId::new(11.0, theme::semibold_family()))
            .color(color);
        let button = egui::Button::new(label)
            .frame(false)
            .sense(Sense::click_and_drag());
        // The chevron is painted in the same 7x4 triangle the Startup table
        // uses, so both tables share one sort indicator and no font glyph.
        let mut chevron = None;
        let response = if right_aligned {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Gutter and chevron gap are explicit: the automatic 8px item
                // spacing would push the label 16px off the numbers it heads.
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(SIZE_GUTTER);
                if active {
                    chevron = Some(
                        ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover())
                            .0,
                    );
                    ui.add_space(4.0);
                }
                ui.add(button)
            })
            .inner
        } else {
            let response = ui.add(button);
            if active {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(4.0);
                chevron = Some(
                    ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover())
                        .0,
                );
            }
            response
        };
        if let Some(rect) = chevron {
            sort_chevron(ui, rect, ascending, color);
        }
        crate::ui::focus_ring(ui, &response, 4);

        let resizing = crate::ui::column_resize::is_dragging(ui, "applications");
        if !resizing && (response.drag_started() || bg_drag.drag_started()) {
            let press_x = ui
                .input(|input| input.pointer.press_origin().map(|pos| pos.x))
                .or_else(|| {
                    response
                        .interact_pointer_pos()
                        .or_else(|| bg_drag.interact_pointer_pos())
                        .map(|pos| pos.x)
                })
                .unwrap_or(cell_rect.center().x);
            store_drag(
                ui,
                Some(ColumnDragState {
                    column,
                    press_x,
                    active: false,
                }),
            );
        }

        let any_active_drag = drag_state.as_ref().is_some_and(|drag| drag.active);
        if response
            .on_hover_text(if key == SortKey::Size {
                i18n::t(
                    lang,
                    TextKey::TableHeaderSortByPrivateDiskUseIncludingMatched,
                )
                .to_owned()
            } else {
                i18n::fill(
                    lang,
                    TextKey::TableHeaderSortByDragToReorder,
                    &[("text", text)],
                )
            })
            .clicked()
            && !any_active_drag
        {
            actions.push(RowAction::Sort(key));
        }
    });
    cell_rect
}

/// Complete an active header drag-and-drop: paint the insertion guide and ghost
/// label while held, cancel on Escape, and emit `RowAction::SetColumnOrder` on
/// release when the target slot changed.
pub(super) fn finish_column_drag(
    ui: &mut Ui,
    content_rect: Rect,
    header_band: Rect,
    column_rects: &[(TableColumn, Rect)],
    current_order: ColumnOrder,
    actions: &mut Vec<RowAction>,
    lang: UiLanguage,
) {
    let Some(mut drag) = load_drag(ui) else {
        return;
    };
    let pointer_pos = ui.input(|input| {
        input
            .pointer
            .latest_pos()
            .or_else(|| input.pointer.interact_pos())
    });
    let cancel = crate::ui::column_resize::is_dragging(ui, "applications")
        || column_rects.len() < 2
        || ui.input(|input| {
            input.key_pressed(egui::Key::Escape)
                || !input.focused
                || input.pointer.latest_pos().is_none()
        })
        || ui.ctx().memory(|memory| memory.top_modal_layer().is_some())
        || pointer_pos.is_some_and(|pos| !ui.ctx().content_rect().contains(pos));
    if cancel {
        store_drag(ui, None);
        return;
    }

    let primary_down = ui.input(|input| input.pointer.primary_down());
    let pointer_x = pointer_pos.map(|pos| pos.x);

    if let Some(x) = pointer_x {
        if !drag.active && (x - drag.press_x).abs() >= REORDER_DRAG_THRESHOLD {
            drag.active = true;
        }
    }

    if primary_down {
        store_drag(ui, Some(drag.clone()));
        if !drag.active {
            return;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.ctx().request_repaint();

        let Some(x) = pointer_x else {
            return;
        };
        let target_slot = drop_slot_for_x(column_rects, x);
        let guide_x = crate::ui::column_resize::clamp_range(
            drop_guide_x(column_rects, target_slot),
            content_rect.left() + 2.0,
            content_rect.right() - 2.0,
        );
        let tokens = *theme::tokens(ui);
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("apps-column-reorder-overlay"),
            ))
            .with_clip_rect(content_rect);

        // Vertical drop insertion rule across the header band.
        painter.rect_filled(
            Rect::from_min_max(
                pos2(guide_x - 1.5, header_band.top() + 2.0),
                pos2(guide_x + 1.5, header_band.bottom() - 2.0),
            ),
            CornerRadius::same(1),
            tokens.accent,
        );

        // Floating pill ghost showing the dragged column's label.
        let font = FontId::new(11.0, theme::semibold_family());
        let galley = painter.layout_no_wrap(drag.column.label(lang).to_owned(), font, tokens.text);
        let pill_width = galley.size().x + 18.0;
        let pill_height = 24.0;
        let pill_x = (x - pill_width * 0.5).clamp(
            content_rect.left() + 4.0,
            (content_rect.right() - pill_width - 4.0).max(content_rect.left() + 4.0),
        );
        let pill_rect = Rect::from_min_size(
            pos2(pill_x, header_band.center().y - pill_height * 0.5),
            Vec2::new(pill_width, pill_height),
        );
        painter.rect(
            pill_rect,
            CornerRadius::same(6),
            tokens.surface,
            Stroke::new(1.0, tokens.accent),
            StrokeKind::Inside,
        );
        painter.galley(
            pos2(
                pill_rect.center().x - galley.size().x * 0.5,
                pill_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            tokens.text,
        );
    } else {
        store_drag(ui, None);
        if drag.active {
            if let Some(x) = pointer_x {
                let target_slot = drop_slot_for_x(column_rects, x);
                let visible: Vec<TableColumn> = column_rects.iter().map(|(col, _)| *col).collect();
                let next = current_order.move_visible(drag.column, target_slot, &visible);
                if next != current_order {
                    actions.push(RowAction::SetColumnOrder(next));
                }
            }
        }
    }
}

pub(super) fn drop_slot_for_x(column_rects: &[(TableColumn, Rect)], pointer_x: f32) -> usize {
    column_rects
        .iter()
        .filter(|(_, rect)| pointer_x >= rect.center().x)
        .count()
}

fn drop_guide_x(column_rects: &[(TableColumn, Rect)], slot: usize) -> f32 {
    if column_rects.is_empty() {
        return 0.0;
    }
    if slot == 0 {
        column_rects[0].1.left()
    } else if slot >= column_rects.len() {
        column_rects[column_rects.len() - 1].1.right()
    } else {
        (column_rects[slot - 1].1.right() + column_rects[slot].1.left()) * 0.5
    }
}
