//! Shared column-resize model for the Applications, Hidden, and Startup tables.
//!
//! Resizable columns keep an independent user width override in egui temp
//! state; only the flexible column is recomputed from the viewport. A drag
//! changes its own column, columns to the left stay put, and columns to the
//! right keep their widths and shift over cleanly. Overflow scrolls
//! horizontally instead of crushing neighbour minimums.

use std::collections::BTreeMap;

use egui::scroll_area::{ScrollAreaOutput, State as ScrollAreaState};
use egui::{pos2, CornerRadius, CursorIcon, Rect, Sense, Ui};

use crate::theme;

pub(crate) const GRAB_ZONE: f32 = 10.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ColumnSpec {
    pub id: &'static str,
    pub min: f32,
    pub default: f32,
    pub max: f32,
    pub resize_min: f32,
    pub resizable: bool,
    pub flexible: bool,
}

impl ColumnSpec {
    pub(crate) fn fixed(id: &'static str, width: f32) -> Self {
        Self {
            id,
            min: width,
            default: width,
            max: width,
            resize_min: width,
            resizable: false,
            flexible: false,
        }
    }

    pub(crate) fn resizable(id: &'static str, min: f32, default: f32, max: f32) -> Self {
        Self {
            id,
            min,
            default,
            max: max.max(min),
            resize_min: min,
            resizable: true,
            flexible: false,
        }
    }

    pub(crate) fn flexible(id: &'static str, min: f32, resize_min: f32, max: f32) -> Self {
        Self {
            id,
            min,
            default: min,
            max: max.max(min),
            resize_min: resize_min.clamp(0.0, max.max(min)),
            resizable: true,
            flexible: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct ResizeState {
    widths: BTreeMap<&'static str, f32>,
    drag: Option<DragState>,
}

#[derive(Clone, Debug)]
struct DragState {
    id: &'static str,
    start_pointer_x: f32,
    initial_widths: Vec<f32>,
}

impl DragState {
    fn widths_at(&self, specs: &[ColumnSpec], index: usize, pointer_x: f32) -> Vec<f32> {
        let mut widths = self.initial_widths.clone();
        if index >= specs.len() || widths.len() != specs.len() {
            return widths;
        }
        let spec = &specs[index];
        let desired = (widths[index] + pointer_x - self.start_pointer_x)
            .clamp(spec.resize_min, spec.max.max(spec.resize_min));
        widths[index] = desired;
        widths
    }
}

fn state_id(key: &'static str) -> egui::Id {
    egui::Id::new(("rbu-table-column-resize", key))
}

fn divider_id(key: &'static str, column: &'static str) -> egui::Id {
    egui::Id::new(("rbu-table-column-divider", key, column))
}

fn read_state(ui: &Ui, key: &'static str) -> ResizeState {
    ui.data(|data| data.get_temp::<ResizeState>(state_id(key)))
        .unwrap_or_default()
}

pub(crate) fn is_dragging(ui: &Ui, key: &'static str) -> bool {
    let raw = egui::util::id_type_map::RawKey::new::<ResizeState>(state_id(key));
    ui.data(|data| {
        data.get_temp_raw(raw)
            .and_then(|value| value.downcast_ref::<ResizeState>())
            .is_some_and(|state| state.drag.is_some())
    })
}

#[cfg(test)]
pub(crate) fn stored_width(
    ctx: &egui::Context,
    key: &'static str,
    column: &'static str,
) -> Option<f32> {
    ctx.data(|data| data.get_temp::<ResizeState>(state_id(key)))
        .and_then(|state| state.widths.get(column).copied())
}

fn resolve_drag(
    state: &ResizeState,
    specs: &[ColumnSpec],
    index: usize,
    pointer_x: f32,
) -> Option<(&'static str, f32)> {
    let drag = state.drag.as_ref()?;
    if drag.initial_widths.len() != specs.len() {
        return None;
    }
    let adjusted = drag.widths_at(specs, index, pointer_x);
    let target_width = adjusted.get(index).copied()?;
    Some((specs[index].id, target_width))
}

/// Resolve this frame's widths. User overrides survive viewport changes; the
/// flexible column absorbs all remaining width (or sits at its minimum while
/// the caller auto-hides optional columns that no longer fit).
pub(crate) fn layout(
    ui: &Ui,
    key: &'static str,
    specs: &[ColumnSpec],
    available: f32,
    gap: f32,
) -> Vec<f32> {
    let id = state_id(key);
    let mut state = read_state(ui, key);
    let primary_down = ui.input(|input| input.pointer.primary_down());
    let mut state_changed = false;
    if primary_down {
        let update = state.drag.as_ref().and_then(|drag| {
            let index = specs.iter().position(|spec| spec.id == drag.id)?;
            let pointer_x = ui.input(|input| input.pointer.latest_pos().map(|pos| pos.x))?;
            resolve_drag(&state, specs, index, pointer_x)
        });
        if let Some((column, width)) = update {
            if state.widths.get(column).copied() != Some(width) {
                state.widths.insert(column, width);
                state_changed = true;
            }
        }
    } else if state.drag.take().is_some() {
        state_changed = true;
    }
    if state_changed {
        ui.data_mut(|data| data.insert_temp(id, state.clone()));
    }
    let mut widths: Vec<f32> = specs
        .iter()
        .map(|spec| {
            state
                .widths
                .get(spec.id)
                .copied()
                .unwrap_or(spec.default)
                .clamp(spec.resize_min, spec.max.max(spec.resize_min))
        })
        .collect();
    let gaps = gap * specs.len().saturating_sub(1) as f32;
    let Some(flex_index) = specs.iter().position(|spec| spec.flexible) else {
        return widths;
    };
    if state.widths.contains_key(specs[flex_index].id) {
        return widths;
    }
    // The flex column's share is based on the uncustomized defaults, so a user
    // drag on another column overflows instead of stealing flex space.
    let fixed_sum: f32 = specs
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != flex_index)
        .map(|(_, spec)| spec.default)
        .sum();
    widths[flex_index] = (available - gaps - fixed_sum).max(specs[flex_index].min);
    widths
}

/// Register the 10px grab zones on every resizable column boundary, update the
/// dragged width, and paint the hover/drag guide. Call after the table body has
/// been laid out so the guide sits on top of the rows.
pub(crate) fn dividers(
    ui: &mut Ui,
    key: &'static str,
    table_rect: Rect,
    specs: &[ColumnSpec],
    widths: &[f32],
    gap: f32,
) {
    let tokens = *theme::tokens(ui);
    let id = state_id(key);
    let mut state = read_state(ui, key);
    let primary_down = ui.input(|input| input.pointer.primary_down());

    let mut prefix = 0.0;
    let mut hover_guide = None;
    let mut active_guide = None;

    for (index, spec) in specs.iter().enumerate() {
        prefix += widths.get(index).copied().unwrap_or(0.0);
        if !spec.resizable || index + 1 == specs.len() {
            continue;
        }
        let x = table_rect.left() + prefix + gap * (index as f32 + 0.5);
        let x = clamp_range(x, table_rect.left() + 4.0, table_rect.right() - 4.0);
        let grab = Rect::from_min_max(
            pos2(x - GRAB_ZONE * 0.5, table_rect.top()),
            pos2(x + GRAB_ZONE * 0.5, table_rect.bottom()),
        )
        .intersect(ui.clip_rect());
        if grab.width() <= 0.0 || grab.height() <= 0.0 {
            continue;
        }
        let response = ui.interact(grab, divider_id(key, spec.id), Sense::click_and_drag());
        let is_active = state.drag.as_ref().is_some_and(|drag| drag.id == spec.id);

        if response.double_clicked() {
            state.widths.remove(spec.id);
            state.drag = None;
            ui.ctx().request_repaint();
        }

        if response.drag_started() {
            let pointer_x = ui
                .input(|input| input.pointer.press_origin().map(|p| p.x))
                .or_else(|| response.interact_pointer_pos().map(|position| position.x))
                .unwrap_or(x);
            state.drag = Some(DragState {
                id: spec.id,
                start_pointer_x: pointer_x,
                initial_widths: widths.to_vec(),
            });
        }

        if response.dragged() {
            if let Some(drag) = state.drag.as_ref().filter(|drag| drag.id == spec.id) {
                let pointer_x = ui
                    .input(|input| input.pointer.latest_pos().map(|p| p.x))
                    .or_else(|| response.interact_pointer_pos().map(|position| position.x))
                    .unwrap_or(drag.start_pointer_x);
                let initial_prefix: f32 = drag.initial_widths.iter().take(index + 1).sum();
                let initial_width = drag
                    .initial_widths
                    .get(index)
                    .copied()
                    .unwrap_or(spec.default);
                let Some((column, width)) = resolve_drag(&state, specs, index, pointer_x) else {
                    continue;
                };
                state.widths.insert(column, width);
                let boundary_x = table_rect.left()
                    + initial_prefix
                    + gap * (index as f32 + 0.5)
                    + (width - initial_width);
                active_guide = Some(clamp_range(
                    boundary_x,
                    table_rect.left() + 4.0,
                    table_rect.right() - 4.0,
                ));
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                ui.ctx().request_repaint();
            }
        }

        if response.drag_stopped() && is_active {
            state.drag = None;
        }
        if response.hovered() && state.drag.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            hover_guide = Some(x);
        }
    }

    if state.drag.is_some() && primary_down {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    } else if state.drag.is_some() {
        state.drag = None;
    }

    if let Some(guide_x) = active_guide.or(hover_guide) {
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(guide_x - 1.0, table_rect.top()),
                pos2(guide_x + 1.0, table_rect.bottom()),
            ),
            0.0,
            tokens.accent,
        );
    }

    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Paint and drive a vertical scrollbar pinned to the viewport gutter while the
/// table itself scrolls horizontally inside the adjacent viewport.
pub(crate) fn pinned_vertical_scrollbar(
    ui: &mut Ui,
    key: &'static str,
    gutter: Rect,
    table: &ScrollAreaOutput<()>,
) {
    let viewport_height = table.inner_rect.height();
    let content_height = table.content_size.y;
    if viewport_height <= 0.0 || content_height <= viewport_height + 0.5 {
        return;
    }
    let tokens = *theme::tokens(ui);
    let track = Rect::from_min_max(
        pos2(gutter.left() + 3.0, gutter.top()),
        pos2(
            (gutter.right() - 3.0).max(gutter.left() + 3.0),
            gutter.bottom(),
        ),
    );
    if track.width() <= 0.0 || track.height() <= 0.0 {
        return;
    }
    let max_offset = (content_height - viewport_height).max(0.0);
    let handle_height = (track.height() * viewport_height / content_height)
        .clamp(24.0_f32.min(track.height()), track.height());
    let travel = (track.height() - handle_height).max(0.0);
    let offset = table.state.offset.y.clamp(0.0, max_offset);
    let handle_top = track.top() + offset / max_offset * travel;
    let handle = Rect::from_min_size(
        pos2(track.left(), handle_top),
        egui::vec2(track.width(), handle_height),
    );

    let response = ui.interact(
        gutter,
        egui::Id::new(("rbu-table-vscroll", key)),
        Sense::click_and_drag(),
    );
    let drag_pointer = if response.dragged() || response.clicked() {
        response.interact_pointer_pos()
    } else {
        None
    };
    if let Some(pointer) = drag_pointer {
        let fraction = ((pointer.y - track.top() - handle_height * 0.5) / travel.max(f32::EPSILON))
            .clamp(0.0, 1.0);
        let mut scroll = ScrollAreaState::load(ui.ctx(), table.id).unwrap_or_default();
        scroll.offset.y = fraction * max_offset;
        scroll.store(ui.ctx(), table.id);
        ui.ctx().request_repaint();
    }

    ui.painter()
        .rect_filled(track, CornerRadius::same(3), tokens.sunken);
    let visuals = ui.visuals();
    let handle_color = if response.is_pointer_button_down_on() {
        visuals.widgets.active.fg_stroke.color
    } else if response.hovered() {
        visuals.widgets.hovered.fg_stroke.color
    } else {
        visuals.widgets.inactive.fg_stroke.color
    };
    ui.painter()
        .rect_filled(handle, CornerRadius::same(3), handle_color);
}

/// Clamp `value` within `[min, max]` without panicking when a narrow viewport
/// makes `min > max`.
pub(crate) fn clamp_range(value: f32, min: f32, max: f32) -> f32 {
    if min >= max {
        (min + max) * 0.5
    } else {
        value.clamp(min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r26_clamp_range_never_panics_for_narrow_widths_zero_to_eight_px() {
        for width in 0..=8 {
            let w = width as f32;
            let clamped = clamp_range(w * 0.5, 4.0, w - 4.0);
            assert!(clamped.is_finite(), "width={width} clamped={clamped}");
        }
        assert_eq!(clamp_range(100.0, 4.0, 50.0), 50.0);
        assert_eq!(clamp_range(-5.0, 4.0, 50.0), 4.0);
    }

    fn specs() -> Vec<ColumnSpec> {
        vec![
            ColumnSpec::fixed("select", 42.0),
            ColumnSpec::flexible("name", 160.0, 120.0, 800.0),
            ColumnSpec::resizable("size", 64.0, 90.0, 480.0),
            ColumnSpec::resizable("source", 64.0, 128.0, 480.0),
            ColumnSpec::resizable("quiet", 64.0, 84.0, 480.0),
        ]
    }

    fn initial_widths() -> Vec<f32> {
        vec![42.0, 300.0, 90.0, 128.0, 84.0]
    }

    #[test]
    fn anchored_drag_tracks_pointer_one_to_one() {
        let specs = specs();
        let initial = initial_widths();
        let drag = DragState {
            id: "source",
            start_pointer_x: 500.0,
            initial_widths: initial.clone(),
        };
        for dx in [0.0, 1.0, 17.5, 120.0] {
            let widths = drag.widths_at(&specs, 3, 500.0 + dx);
            assert!((widths[3] - (initial[3] + dx)).abs() < 0.001);
            assert_eq!(widths[0], initial[0], "columns to the left stay fixed");
            assert_eq!(widths[1], initial[1], "preceding flex stays fixed");
            assert_eq!(widths[2], initial[2], "preceding metadata stays fixed");
            assert_eq!(widths[4], initial[4], "following metadata keeps its width");
        }
        let shrunk = drag.widths_at(&specs, 3, 500.0 - 50.0);
        assert_eq!(shrunk[3], initial[3] - 50.0);
        assert_eq!(shrunk[4], initial[4]);
    }

    #[test]
    fn every_resizable_column_grows_by_150px() {
        let specs = specs();
        let initial: Vec<f32> = specs
            .iter()
            .map(|spec| if spec.flexible { 300.0 } else { spec.min })
            .collect();
        for (index, spec) in specs.iter().enumerate().filter(|(_, spec)| spec.resizable) {
            let drag = DragState {
                id: spec.id,
                start_pointer_x: 0.0,
                initial_widths: initial.clone(),
            };
            let widths = drag.widths_at(&specs, index, 150.0);
            assert!(
                (widths[index] - (initial[index] + 150.0)).abs() < 0.001,
                "{} grew only to {}",
                spec.id,
                widths[index]
            );
            for (other, width) in widths.iter().enumerate().filter(|(j, _)| *j != index) {
                assert_eq!(*width, initial[other], "{} moved {}", spec.id, other);
            }
        }
    }

    #[test]
    fn anchored_drag_clamps_only_to_its_own_bounds() {
        let specs = specs();
        let initial = initial_widths();
        let drag = DragState {
            id: "size",
            start_pointer_x: 500.0,
            initial_widths: initial.clone(),
        };
        let shrunk = drag.widths_at(&specs, 2, -500.0);
        assert_eq!(shrunk[2], 64.0, "own minimum");
        assert_eq!(shrunk[3], initial[3], "following column is not borrowed");
        assert_eq!(shrunk[4], initial[4]);
        let grown = drag.widths_at(&specs, 2, 5_000.0);
        assert_eq!(grown[2], 480.0, "own maximum");
        assert_eq!(grown[3], initial[3]);
        assert_eq!(grown[4], initial[4]);
    }

    #[test]
    fn flexible_column_drags_anchored_through_its_wide_resize_bounds() {
        let specs = specs();
        let initial = initial_widths();
        let drag = DragState {
            id: "name",
            start_pointer_x: 500.0,
            initial_widths: initial.clone(),
        };
        for dx in [0.0, 120.0, -80.0] {
            let widths = drag.widths_at(&specs, 1, 500.0 + dx);
            assert!((widths[1] - (initial[1] + dx)).abs() < 0.001);
            assert_eq!(widths[0], initial[0]);
            assert_eq!(widths[2], initial[2]);
            assert_eq!(widths[3], initial[3]);
            assert_eq!(widths[4], initial[4]);
        }
        let narrowed = drag.widths_at(&specs, 1, -5_000.0);
        assert_eq!(narrowed[1], 120.0, "flexible drag floor");
        let widened = drag.widths_at(&specs, 1, 5_000.0);
        assert_eq!(widened[1], 800.0, "flexible drag ceiling");
        assert_eq!(widened[2], initial[2], "neighbor keeps its width");
    }

    #[test]
    fn multi_frame_drag_uses_anchor_not_previous_frame_width() {
        let specs = specs();
        let mut state = ResizeState::default();
        let start_pointer_x = 600.0;
        let initial = initial_widths();
        state.drag = Some(DragState {
            id: "size",
            start_pointer_x,
            initial_widths: initial.clone(),
        });
        let mut widths = initial.clone();
        for (frame, pointer_x) in [620.0, 660.0, 640.0, 650.0].into_iter().enumerate() {
            let drag = state.drag.as_ref().unwrap();
            let adjusted = drag.widths_at(&specs, 2, pointer_x);
            state.widths.insert("size", adjusted[2]);
            widths[2] = adjusted[2];
            assert_eq!(widths[2], 90.0 + (pointer_x - start_pointer_x));
            assert_eq!(
                state.drag.as_ref().unwrap().initial_widths,
                initial,
                "frame {frame} must not overwrite the anchor"
            );
        }
    }

    #[test]
    fn resolved_divider_follows_pointer_without_moving_neighbors() {
        let gap = 8.0;
        let specs = specs();
        let initial = initial_widths();
        let before_prefix = initial[..=2].iter().sum::<f32>() + gap * 2.5;
        let drag = DragState {
            id: "size",
            start_pointer_x: 500.0,
            initial_widths: initial.clone(),
        };
        for dx in [5.0, 20.0, 120.0] {
            let widths = drag.widths_at(&specs, 2, 500.0 + dx);
            let after_prefix = widths[..=2].iter().sum::<f32>() + gap * 2.5;
            assert!(
                (after_prefix - before_prefix - dx).abs() < 0.001,
                "divider moved {} for pointer dx {dx}",
                after_prefix - before_prefix
            );
            assert_eq!(widths[1], initial[1]);
            assert_eq!(widths[3], initial[3]);
            assert_eq!(widths[4], initial[4]);
        }
    }

    #[test]
    fn layout_fills_slack_then_allows_overflow() {
        let specs = specs();
        let ctx = egui::Context::default();
        let ui = &mut egui::Ui::new(
            ctx.clone(),
            egui::Id::new("layout"),
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(0.0, 0.0),
                egui::vec2(800.0, 300.0),
            )),
        );
        let wide = layout(ui, "layout-table", &specs, 800.0, 8.0);
        assert!((wide[1] - (800.0 - 42.0 - 90.0 - 128.0 - 84.0 - 32.0)).abs() < 0.001);
        assert!((wide.iter().sum::<f32>() + 32.0 - 800.0).abs() < 0.001);

        let tight = layout(ui, "layout-table", &specs, 400.0, 8.0);
        assert_eq!(tight[1], 160.0);
        assert_eq!(tight[2], 90.0);
        assert_eq!(tight[3], 128.0);
        assert_eq!(tight[4], 84.0);
        let total = tight.iter().sum::<f32>() + 32.0;
        assert!(total > 400.0, "overflow is kept for horizontal scrolling");
    }

    #[test]
    fn flex_override_replaces_autofill_and_reset_restores_fill() {
        let ctx = egui::Context::default();
        let ui = &mut egui::Ui::new(
            ctx.clone(),
            egui::Id::new("flex-layout"),
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(0.0, 0.0),
                egui::vec2(800.0, 300.0),
            )),
        );
        ctx.data_mut(|data| {
            data.insert_temp(
                state_id("flex-layout"),
                ResizeState {
                    widths: [("name", 520.0)].into_iter().collect(),
                    drag: None,
                },
            );
        });
        let overridden = layout(ui, "flex-layout", &specs(), 800.0, 8.0);
        assert_eq!(overridden[1], 520.0);
        assert_eq!(overridden[2], 90.0);
        assert_eq!(overridden[3], 128.0);
        assert_eq!(overridden[4], 84.0);
        assert!(overridden.iter().sum::<f32>() + 32.0 > 800.0);

        let automatic = layout(ui, "flex-auto", &specs(), 800.0, 8.0);
        assert!((automatic[1] - 424.0).abs() < 0.001);
        assert!((automatic.iter().sum::<f32>() + 32.0 - 800.0).abs() < 0.001);
    }

    #[test]
    fn ten_pixel_grab_zone_hovers_and_paints_the_rule() {
        let ctx = egui::Context::default();
        let table = Rect::from_min_size(pos2(40.0, 20.0), egui::vec2(600.0, 200.0));
        let specs = specs();
        let widths = [42.0, 224.0, 90.0, 128.0, 84.0];
        let divider_x = table.left() + widths[0] + widths[1] + widths[2] + 8.0 * 2.5;
        let inside = divider_x + 4.5;
        let outside = divider_x + 12.0;
        let cursor_at = |x: f32| {
            let mut cursor = None;
            for _ in 0..2 {
                cursor = Some(
                    ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                pos2(0.0, 0.0),
                                egui::vec2(800.0, 300.0),
                            )),
                            events: vec![egui::Event::PointerMoved(pos2(x, 80.0))],
                            ..Default::default()
                        },
                        |ui| {
                            let widths = layout(ui, "hit-table", &specs, table.width(), 8.0);
                            dividers(ui, "hit-table", table, &specs, &widths, 8.0);
                        },
                    )
                    .platform_output
                    .cursor_icon,
                );
            }
            cursor.unwrap()
        };
        assert_eq!(cursor_at(inside), CursorIcon::ResizeHorizontal);
        assert_ne!(cursor_at(outside), CursorIcon::ResizeHorizontal);
    }

    #[test]
    fn dividers_have_stable_unique_ids_and_skip_the_trailing_edge() {
        let ctx = egui::Context::default();
        let mut painted = None;
        for _ in 0..2 {
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        egui::vec2(800.0, 300.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let specs = specs();
                    let table = Rect::from_min_size(pos2(40.0, 20.0), egui::vec2(600.0, 200.0));
                    let widths = layout(ui, "test-table", &specs, table.width(), 8.0);
                    dividers(ui, "test-table", table, &specs, &widths, 8.0);
                    painted = Some(table);
                },
            );
            let _ = output;
        }
        let table = painted.unwrap();
        let ids: Vec<_> = specs()
            .iter()
            .take(specs().len() - 1)
            .filter(|spec| spec.resizable)
            .map(|spec| divider_id("test-table", spec.id))
            .collect();
        assert_eq!(ids[0], divider_id("test-table", "name"));
        assert_eq!(ids[1], divider_id("test-table", "size"));
        assert_ne!(ids[0], ids[1]);
        assert_ne!(ids[0], divider_id("other-table", "size"));

        let trailing = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    egui::vec2(800.0, 300.0),
                )),
                events: vec![egui::Event::PointerMoved(pos2(table.right() - 1.0, 80.0))],
                ..Default::default()
            },
            |ui| {
                let specs = specs();
                let widths = layout(ui, "test-table", &specs, table.width(), 8.0);
                dividers(ui, "test-table", table, &specs, &widths, 8.0);
            },
        );
        assert_ne!(
            trailing.platform_output.cursor_icon,
            CursorIcon::ResizeHorizontal
        );
    }

    #[test]
    fn double_clicking_a_divider_resets_only_that_column() {
        let ctx = egui::Context::default();
        let table = Rect::from_min_size(pos2(40.0, 20.0), egui::vec2(600.0, 200.0));
        let specs = specs();
        ctx.data_mut(|data| {
            data.insert_temp(
                state_id("test-table"),
                ResizeState {
                    widths: [("size", 150.0), ("source", 200.0)].into_iter().collect(),
                    drag: None,
                },
            );
        });
        let mut time = 0.0;
        let mut run = |events: Vec<egui::Event>| {
            time += 0.05;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        egui::vec2(800.0, 300.0),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let widths = layout(ui, "test-table", &specs, table.width(), 8.0);
                    dividers(ui, "test-table", table, &specs, &widths, 8.0);
                },
            )
        };
        let _ = run(vec![]);
        let widths = [42.0, 224.0, 150.0, 200.0, 84.0];
        let point = pos2(
            table.left() + widths[0] + widths[1] + widths[2] + 8.0 * 2.5,
            80.0,
        );
        let _ = run(vec![egui::Event::PointerMoved(point)]);
        let _ = run(vec![]);
        for _ in 0..2 {
            let _ = run(vec![
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            let _ = run(vec![]);
        }
        let _ = run(vec![]);
        let _ = run(vec![]);
        let after: ResizeState = ctx
            .data(|data| data.get_temp(state_id("test-table")))
            .unwrap_or_default();
        assert_eq!(after.widths.get("size"), None);
        assert_eq!(after.widths.get("source"), Some(&200.0));
    }

    #[test]
    fn double_clicking_the_flex_divider_restores_autofill() {
        let ctx = egui::Context::default();
        let table = Rect::from_min_size(pos2(40.0, 20.0), egui::vec2(600.0, 200.0));
        let specs = specs();
        ctx.data_mut(|data| {
            data.insert_temp(
                state_id("flex-reset"),
                ResizeState {
                    widths: [("name", 300.0)].into_iter().collect(),
                    drag: None,
                },
            );
        });
        let mut time = 0.0;
        let mut run = |events: Vec<egui::Event>| {
            time += 0.05;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        egui::vec2(800.0, 300.0),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let widths = layout(ui, "flex-reset", &specs, table.width(), 8.0);
                    dividers(ui, "flex-reset", table, &specs, &widths, 8.0);
                },
            )
        };
        let _ = run(vec![]);
        let point = pos2(table.left() + 42.0 + 300.0 + 8.0 * 1.5, 80.0);
        let _ = run(vec![egui::Event::PointerMoved(point)]);
        let _ = run(vec![]);
        for _ in 0..2 {
            let _ = run(vec![
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            let _ = run(vec![]);
        }
        let _ = run(vec![]);
        let _ = run(vec![]);
        let after: ResizeState = ctx
            .data(|data| data.get_temp(state_id("flex-reset")))
            .unwrap_or_default();
        assert_eq!(after.widths.get("name"), None);

        let mut automatic = Vec::new();
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    egui::vec2(800.0, 300.0),
                )),
                ..Default::default()
            },
            |ui| {
                automatic = layout(ui, "flex-reset", &specs, table.width(), 8.0);
            },
        );
        assert!((automatic[1] - 224.0).abs() < 0.001);
    }
}
