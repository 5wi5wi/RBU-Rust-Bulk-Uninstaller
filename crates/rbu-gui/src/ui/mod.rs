pub mod chrome;
pub mod dead_registry;
pub mod export;
pub mod history;
pub mod inspector;
pub mod modal;
pub mod notes;
pub mod onboarding;
pub mod presets_modal;
pub mod selected_popover;
pub mod settings_modal;
pub mod sidebar;
pub mod startup;
pub mod table;
pub mod target_picker;
pub mod toolbar;
pub mod tools;
pub mod treemap;
pub mod update;
pub mod wizard_ui;

use std::sync::mpsc::Sender;

use egui::{
    pos2, Align2, Color32, CornerRadius, FontId, Frame, Key, Margin, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};
use rbu_core::{AppEntry, CleanupStatus, ConfidenceLevel, QueueItemStatus, StartupEntry};

use crate::theme;
use crate::worker::icons::{startup_icon_spec, IconCache, IconRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

pub fn tone_color(ui: &Ui, tone: Tone) -> Color32 {
    let tokens = theme::tokens(ui);
    match tone {
        Tone::Neutral => tokens.text_muted,
        Tone::Accent => tokens.accent_text,
        Tone::Success => tokens.success,
        Tone::Warning => tokens.warning,
        Tone::Danger => tokens.danger,
    }
}

pub fn tone_soft(ui: &Ui, tone: Tone) -> Color32 {
    let tokens = theme::tokens(ui);
    match tone {
        Tone::Neutral => tokens.sunken,
        Tone::Accent => tokens.accent_soft,
        Tone::Success => tokens.success_soft,
        Tone::Warning => tokens.warning_soft,
        Tone::Danger => tokens.danger_soft,
    }
}

/// Opaque hairline that pairs with [`tone_soft`] for toned chips and badges.
pub fn tone_border(ui: &Ui, tone: Tone) -> Color32 {
    let tokens = theme::tokens(ui);
    match tone {
        Tone::Neutral => tokens.border_strong,
        Tone::Accent => tokens.accent_border,
        Tone::Success => tokens.success_border,
        Tone::Warning => tokens.warning_border,
        Tone::Danger => tokens.danger_border,
    }
}

fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Paints the 1.5px keyboard focus ring after a widget is on screen.
///
/// `egui` only draws a focus indicator for text fields, and every control built
/// here replaces the stock widget painting, so each focusable control calls this
/// once it has been added. `radius` is the widget's own corner radius; the ring
/// sits one radius step outside it, matching [`fluent_checkbox`].
pub fn focus_ring(ui: &Ui, response: &Response, radius: u8) {
    if !response.has_focus() {
        return;
    }
    ui.painter().rect_stroke(
        response.rect.expand(1.5),
        CornerRadius::same(radius.saturating_add(1)),
        Stroke::new(1.5, theme::tokens(ui).focus),
        StrokeKind::Outside,
    );
}

/// Height of every painted badge or neutral pill.
///
/// Explicit because a `Frame` cannot keep this height inside a centered table
/// cell: `egui` grows a frame's content rect to the whole frame rect there,
/// which stretched the pill to the full 34px row.
const PILL_HEIGHT: f32 = 20.0;
/// Horizontal text padding inside a pill. With the 1px inside stroke this keeps
/// the outer width a 7px margin plus stroke produced before.
const PILL_PADDING_X: f32 = 8.0;

pub fn badge(ui: &mut Ui, text: &str, tone: Tone, tooltip: &str) -> Response {
    // Neutral states stay plain text: a pill would read as a status tone.
    if tone == Tone::Neutral {
        return ui
            .label(RichText::new(text).size(11.0).color(theme::faint(ui)))
            .on_hover_text(tooltip);
    }
    painted_pill(
        ui,
        text,
        tone_soft(ui, tone),
        tone_border(ui, tone),
        tone_color(ui, tone),
        tooltip,
    )
}

/// Compact painted pill with an explicit height and a width hugging the text.
///
/// Painted rather than framed so it stays [`PILL_HEIGHT`] tall and horizontally
/// centered inside a 34px table row.
fn painted_pill(
    ui: &mut Ui,
    text: &str,
    fill: Color32,
    border: Color32,
    color: Color32,
    tooltip: &str,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::new(11.0, theme::semibold_family()),
        color,
    );
    let width = (galley.size().x + 2.0 * PILL_PADDING_X).ceil();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, PILL_HEIGHT), Sense::hover());
    let radius = CornerRadius::same(9);
    ui.painter().rect_filled(rect, radius, fill);
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    ui.painter().galley(
        pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    response.on_hover_text(tooltip)
}

/// Table/inspector status: quiet neutral text, compact pill only for real states.
pub fn status_cell(ui: &mut Ui, text: &str, tone: Tone, tooltip: &str) -> Response {
    badge(ui, text, tone, tooltip)
}

/// Painted sort arrow: a 7x4px triangle, never a font glyph.
pub fn sort_chevron(ui: &Ui, rect: Rect, ascending: bool, color: Color32) {
    let center = rect.center();
    let half_width = 3.5;
    let half_height = 2.0;
    let (tip_y, base_y) = if ascending {
        (center.y - half_height, center.y + half_height)
    } else {
        (center.y + half_height, center.y - half_height)
    };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos2(center.x - half_width, base_y),
            pos2(center.x + half_width, base_y),
            pos2(center.x, tip_y),
        ],
        color,
        Stroke::NONE,
    ));
}

/// App icon, or a tinted monogram tile while the real icon loads.
pub fn app_icon(
    ui: &mut Ui,
    app: &AppEntry,
    size: f32,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
) {
    if let Some(texture) = icons.texture(&app.id) {
        ui.add(egui::Image::new(texture).fit_to_exact_size(Vec2::splat(size)));
        return;
    }
    initial_tile(ui, &app.display_name, size, false).on_hover_text(&app.display_name);
    if !icons.is_known(&app.id) {
        icons.request(app, requests);
    }
}

/// Startup entry icon: the entry's own executable, else the linked app's icon,
/// else the 20px monogram tile.
pub fn startup_icon(
    ui: &mut Ui,
    entry: &StartupEntry,
    owner: Option<&AppEntry>,
    size: f32,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
    dim: bool,
) {
    if let Some(texture) = icons.texture(&entry.id) {
        ui.add(egui::Image::new(texture).fit_to_exact_size(Vec2::splat(size)));
    } else if let Some(texture) = owner.and_then(|app| icons.texture(&app.id)) {
        ui.add(egui::Image::new(texture).fit_to_exact_size(Vec2::splat(size)));
    } else {
        initial_tile(ui, &entry.name, size, dim).on_hover_text(&entry.name);
    }
    // Request both sources: a command whose own executable yields no icon still
    // picks up the owning app's icon once that texture arrives.
    if !icons.is_known(&entry.id) {
        icons.request_spec(&entry.id, startup_icon_spec(entry), requests);
    }
    if let Some(app) = owner {
        if !icons.is_known(&app.id) {
            icons.request(app, requests);
        }
    }
}

/// Deterministic monogram tile shared by both icon columns.
fn initial_tile(ui: &mut Ui, name: &str, size: f32, dim: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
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
        Align2::CENTER_CENTER,
        initial,
        FontId::new((size * 0.52).max(9.0), theme::semibold_family()),
        foreground,
    );
    response
}

pub fn nav_tab(ui: &mut Ui, selected: bool, text: &str, tooltip: &str) -> Response {
    let tokens = *theme::tokens(ui);
    let color = if selected {
        tokens.text
    } else {
        tokens.text_muted
    };
    let font = if selected {
        FontId::new(12.5, theme::semibold_family())
    } else {
        FontId::proportional(12.5)
    };
    let response = ui
        .scope(|ui| {
            ui.visuals_mut().selection.bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().selection.stroke = Stroke::NONE;
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.hovered.weak_bg_fill = tokens.overlay_hover;
            widgets.active.weak_bg_fill = tokens.overlay_pressed;
            for state in [&mut widgets.noninteractive, &mut widgets.inactive] {
                state.bg_stroke = Stroke::NONE;
            }
            widgets.hovered.bg_stroke = Stroke::NONE;
            widgets.active.bg_stroke = Stroke::NONE;
            ui.add(
                egui::Button::new(RichText::new(text).font(font).color(color))
                    .frame(true)
                    .corner_radius(CornerRadius::same(4))
                    .min_size(egui::vec2(0.0, 28.0))
                    .selected(selected),
            )
        })
        .inner;
    if selected && response.rect.width() > 20.0 {
        let rect = response.rect;
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(rect.left() + 8.0, rect.bottom() - 3.0),
                pos2(rect.right() - 8.0, rect.bottom() - 1.0),
            ),
            1.0,
            tokens.accent,
        );
    }
    focus_ring(ui, &response, 4);
    response.on_hover_text(tooltip)
}

/// Shared painted-chip shell: 26px capsule with an optional 8px leading check.
struct ChipVisual {
    active: bool,
    fill: Color32,
    hover_fill: Color32,
    border: Color32,
    hover_border: Color32,
    text: Color32,
    check: Option<Color32>,
}

fn paint_check(ui: &Ui, center: egui::Pos2, color: Color32, width: f32) {
    let stroke = Stroke::new(width, color);
    ui.painter().line_segment(
        [
            pos2(center.x - 3.6, center.y + 0.1),
            pos2(center.x - 1.0, center.y + 2.6),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [
            pos2(center.x - 1.0, center.y + 2.6),
            pos2(center.x + 3.8, center.y - 2.8),
        ],
        stroke,
    );
}

fn painted_chip(ui: &mut Ui, text: &str, tooltip: &str, visual: ChipVisual) -> Response {
    let font = if visual.active {
        FontId::new(12.0, theme::semibold_family())
    } else {
        FontId::proportional(12.0)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, visual.text);
    let check_width = visual.check.map_or(0.0, |_| 8.0 + 5.0);
    let width = (10.0 + check_width + galley.size().x + 10.0).ceil();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let hovered = response.hovered();
    let fill = if hovered {
        visual.hover_fill
    } else {
        visual.fill
    };
    let border = if hovered {
        visual.hover_border
    } else {
        visual.border
    };
    let radius = CornerRadius::same(13);
    ui.painter().rect_filled(rect, radius, fill);
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    let mut text_left = rect.left() + 10.0;
    if let Some(check_color) = visual.check {
        paint_check(ui, pos2(text_left + 4.0, rect.center().y), check_color, 1.4);
        text_left += 8.0 + 5.0;
    }
    ui.painter().galley(
        pos2(text_left, rect.center().y - galley.size().y / 2.0),
        galley,
        visual.text,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, visual.active, text));
    focus_ring(ui, &response, 13);
    response.on_hover_text(tooltip)
}

/// Fluent capsule chip for neutral boolean toggles (Hide system, Store apps…).
pub fn neutral_toggle_chip(ui: &mut Ui, active: bool, text: &str, tooltip: &str) -> Response {
    let tokens = *theme::tokens(ui);
    painted_chip(
        ui,
        text,
        tooltip,
        ChipVisual {
            active,
            fill: if active {
                tokens.chip_on_bg
            } else {
                Color32::TRANSPARENT
            },
            hover_fill: if active {
                tokens.chip_on_bg
            } else {
                tokens.overlay_hover
            },
            border: if active {
                tokens.chip_on_border
            } else {
                tokens.border
            },
            hover_border: tokens.control_border_hover,
            text: if active {
                tokens.text
            } else {
                tokens.text_muted
            },
            check: active.then_some(tokens.text_muted),
        },
    )
}

/// Toned capsule chip; `chip` keeps the accent tone for legacy callers.
pub fn chip_toned(ui: &mut Ui, active: bool, tone: Tone, text: &str, tooltip: &str) -> Response {
    let tokens = *theme::tokens(ui);
    let tone_color = tone_color(ui, tone);
    let dark = ui.visuals().dark_mode;
    let active_fill = match tone {
        Tone::Neutral => tokens.sunken,
        _ => tint(tone_color, if dark { 42 } else { 24 }),
    };
    let active_hover_fill = match tone {
        Tone::Neutral => tokens.sunken,
        _ => tint(tone_color, if dark { 56 } else { 34 }),
    };
    let active_border = tokens.hairline;
    painted_chip(
        ui,
        text,
        tooltip,
        ChipVisual {
            active,
            fill: if active {
                active_fill
            } else {
                Color32::TRANSPARENT
            },
            hover_fill: if active {
                active_hover_fill
            } else {
                tokens.overlay_hover
            },
            border: if active { active_border } else { tokens.border },
            hover_border: if active {
                active_border
            } else {
                tokens.control_border_hover
            },
            text: if active {
                tone_color
            } else {
                tokens.text_muted
            },
            check: None,
        },
    )
}

pub fn chip(ui: &mut Ui, selected: bool, text: &str, tooltip: &str) -> Response {
    chip_toned(ui, selected, Tone::Accent, text, tooltip)
}

/// Sunken two-segment track; returns the option the user picked this frame.
pub fn segmented_toggle<T: PartialEq + Copy>(
    ui: &mut Ui,
    current: T,
    options: &[(T, &str, &str)],
) -> Option<T> {
    let tokens = *theme::tokens(ui);
    let mut picked = None;
    Frame::new()
        .fill(tokens.sunken)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (value, label, tooltip) in options {
                    let active = *value == current;
                    let response = ui
                        .scope(|ui| {
                            let widgets = &mut ui.style_mut().visuals.widgets;
                            for state in [
                                &mut widgets.noninteractive,
                                &mut widgets.inactive,
                                &mut widgets.hovered,
                                &mut widgets.active,
                            ] {
                                state.weak_bg_fill = if active {
                                    tokens.raised
                                } else {
                                    Color32::TRANSPARENT
                                };
                                state.bg_stroke = if active {
                                    Stroke::new(1.0, tokens.border)
                                } else {
                                    Stroke::NONE
                                };
                                state.corner_radius = CornerRadius::same(4);
                            }
                            widgets.hovered.weak_bg_fill = if active {
                                tokens.raised
                            } else {
                                tokens.overlay_hover
                            };
                            widgets.active.weak_bg_fill = tokens.pressed;
                            ui.spacing_mut().button_padding = Vec2::new(10.0, 0.0);
                            let text = if active {
                                theme::semibold(*label, 11.5).color(tokens.text)
                            } else {
                                RichText::new(*label).size(11.5).color(tokens.text_muted)
                            };
                            ui.add(
                                egui::Button::new(text)
                                    .frame(true)
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(0.0, 22.0)),
                            )
                        })
                        .inner;
                    focus_ring(ui, &response, 4);
                    if response.on_hover_text(*tooltip).clicked() {
                        picked = Some(*value);
                    }
                }
            });
        });
    picked
}

/// Small tone dot with a text label; status is never dot-only.
pub fn status_dot_label(
    ui: &mut Ui,
    dot_color: Color32,
    text: &str,
    text_color: Color32,
    tooltip: &str,
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.0, dot_color);
        ui.label(RichText::new(text).size(11.5).color(text_color));
    })
    .response
    .on_hover_text(tooltip);
}

/// 16px Fluent checkbox with an explicit indeterminate state.
///
/// Painted rather than themed so the box keeps a 4px radius, a 1.25px control
/// outline and a crisp vector checkmark in both themes.
pub fn fluent_checkbox(
    ui: &mut Ui,
    checked: bool,
    indeterminate: bool,
    access_label: &str,
) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let hovered = response.hovered();
    let radius = CornerRadius::same(4);
    let marked = checked || indeterminate;
    if marked {
        let fill = if hovered {
            tokens.accent_hover
        } else {
            tokens.accent
        };
        ui.painter().rect_filled(rect, radius, fill);
    } else {
        ui.painter().rect_filled(
            rect,
            radius,
            if hovered {
                tokens.hover
            } else {
                tokens.surface
            },
        );
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(
                1.25,
                if hovered {
                    tokens.control_border_hover
                } else {
                    tokens.control_border
                },
            ),
            StrokeKind::Inside,
        );
    }
    if checked && !indeterminate {
        paint_check(ui, rect.center(), Color32::WHITE, 1.6);
    } else if indeterminate {
        ui.painter().line_segment(
            [
                pos2(rect.center().x - 4.0, rect.center().y),
                pos2(rect.center().x + 4.0, rect.center().y),
            ],
            Stroke::new(1.6, Color32::WHITE),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(5),
            Stroke::new(1.5, tokens.focus),
            StrokeKind::Outside,
        );
    }
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, marked, access_label));
    if response.has_focus() && enabled && ui.input(|input| input.key_pressed(Key::Space)) {
        response.mark_changed();
    }
    response
}

/// Widget visuals for a row of secondary buttons, applied to `ui` in place.
///
/// The stateful helpers below wrap their work in `ui.scope`, and a `scope` claims
/// the remaining width of a wrapping row — so a `horizontal_wrapped` row built
/// from them never wraps and its tail is culled past the panel edge. A row that
/// must wrap applies this once and then adds [`row_action_button`]s, which report
/// their true size and therefore wrap.
pub fn secondary_visuals(ui: &mut Ui) {
    let tokens = *theme::tokens(ui);
    // DESIGN.md: the secondary outline is the opaque `control_border` token, which
    // is the one that clears 3:1 on both elevations. A translucent tint of
    // `border` composites to ~1.19:1 and reads as a ghost button.
    let border = tokens.control_border;
    let border_hover = tokens.control_border_hover;
    let widgets = &mut ui.style_mut().visuals.widgets;
    widgets.noninteractive.weak_bg_fill = tokens.sunken;
    widgets.noninteractive.bg_stroke = Stroke::NONE;
    widgets.inactive.weak_bg_fill = tokens.surface;
    widgets.inactive.bg_stroke = Stroke::new(1.0, border);
    widgets.hovered.weak_bg_fill = tokens.hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0, border_hover);
    widgets.active.weak_bg_fill = tokens.pressed;
    widgets.active.bg_stroke = Stroke::new(1.0, border_hover);
}

/// Widget visuals for ghost controls, applied to `ui` in place.
pub fn ghost_visuals(ui: &mut Ui) {
    let tokens = *theme::tokens(ui);
    let widgets = &mut ui.style_mut().visuals.widgets;
    widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.hovered.weak_bg_fill = tokens.overlay_hover;
    widgets.active.weak_bg_fill = tokens.overlay_pressed;
    for state in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.bg_stroke = Stroke::NONE;
    }
}

/// The shared 28px / radius-6 / padding-10x4 button shape.
fn button_28(text: String, color: Color32) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).size(13.0).color(color))
        .frame(true)
        .corner_radius(CornerRadius::same(6))
        .wrap_mode(egui::TextWrapMode::Extend)
        .min_size(egui::vec2(0.0, 28.0))
}

/// Secondary-shaped button that reports its true size to a wrapping row.
pub fn row_action_button(ui: &Ui, text: impl Into<String>, enabled: bool) -> egui::Button<'static> {
    let tokens = theme::tokens(ui);
    let color = if enabled {
        tokens.text
    } else {
        tokens.text_faint
    };
    button_28(text.into(), color)
}

/// Ghost-shaped button that reports its true size to a wrapping row.
pub fn row_ghost_button(ui: &Ui, text: impl Into<String>, enabled: bool) -> egui::Button<'static> {
    let tokens = theme::tokens(ui);
    let color = if enabled {
        tokens.text_muted
    } else {
        tokens.text_faint
    };
    button_28(text.into(), color)
}

pub fn primary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        Color32::WHITE
    } else {
        tokens.text_faint
    };
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.noninteractive.weak_bg_fill = tokens.sunken;
            widgets.inactive.weak_bg_fill = if enabled {
                tokens.accent
            } else {
                tokens.sunken
            };
            widgets.hovered.weak_bg_fill = if enabled {
                tokens.accent_hover
            } else {
                tokens.sunken
            };
            widgets.active.weak_bg_fill = if enabled {
                tokens.accent_pressed
            } else {
                tokens.sunken
            };
            for state in [
                &mut widgets.noninteractive,
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_stroke = Stroke::NONE;
            }
            ui.add(
                egui::Button::new(RichText::new(text.into()).size(13.0).color(color))
                    .frame(true)
                    .corner_radius(CornerRadius::same(6))
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .min_size(egui::vec2(0.0, 28.0)),
            )
        })
        .inner;
    focus_ring(ui, &response, 6);
    response
}

pub fn secondary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        tokens.text
    } else {
        tokens.text_faint
    };
    let text = text.into();
    let response = ui
        .scope(|ui| {
            secondary_visuals(ui);
            ui.add(button_28(text, color))
        })
        .inner;
    focus_ring(ui, &response, 6);
    response
}

pub fn ghost_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let color = if ui.is_enabled() {
        tokens.text_muted
    } else {
        tokens.text_faint
    };
    let text = text.into();
    let response = ui
        .scope(|ui| {
            ghost_visuals(ui);
            ui.add(button_28(text, color))
        })
        .inner;
    focus_ring(ui, &response, 6);
    response
}

pub fn danger_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        tokens.danger
    } else {
        tokens.text_faint
    };
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.noninteractive.weak_bg_fill = tokens.sunken;
            widgets.inactive.weak_bg_fill = if enabled {
                tint(tokens.danger, 28)
            } else {
                tokens.sunken
            };
            // Above 44 the danger label drops under 4.5:1 on the light canvas
            // once the tint composites over it; 28/36/44 is the readable range.
            widgets.hovered.weak_bg_fill = tint(tokens.danger, 36);
            widgets.active.weak_bg_fill = tint(tokens.danger, 44);
            for state in [
                &mut widgets.noninteractive,
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_stroke = Stroke::NONE;
            }
            ui.add(
                egui::Button::new(RichText::new(text.into()).size(13.0).color(color))
                    .frame(true)
                    .corner_radius(CornerRadius::same(6))
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .min_size(egui::vec2(0.0, 28.0)),
            )
        })
        .inner;
    focus_ring(ui, &response, 6);
    response
}

pub fn danger_ghost_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let response = ui
        .scope(|ui| {
            let visuals = &mut ui.style_mut().visuals;
            visuals.override_text_color = (!enabled).then_some(tokens.text_faint);
            let widgets = &mut visuals.widgets;
            widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.hovered.weak_bg_fill = tint(tokens.danger, 22);
            widgets.active.weak_bg_fill = tint(tokens.danger, 26);
            if enabled {
                widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.text_muted);
                widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text_muted);
                widgets.hovered.fg_stroke = Stroke::new(1.0, tokens.danger);
                widgets.active.fg_stroke = Stroke::new(1.0, tokens.danger);
            }
            for state in [
                &mut widgets.noninteractive,
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_stroke = Stroke::NONE;
            }
            ui.add(
                egui::Button::new(RichText::new(text.into()).size(13.0))
                    .frame(true)
                    .corner_radius(CornerRadius::same(6))
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .min_size(egui::vec2(0.0, 28.0)),
            )
        })
        .inner;
    focus_ring(ui, &response, 6);
    response
}

/// Opaque 1px structural hairline across the available width.
///
/// `ui.separator()` paints with the theme's non-interactive stroke, which is
/// translucent; DESIGN.md requires opaque `tokens.divider`/`tokens.border` for
/// every structural line, so separators inside cards and modals use this instead.
pub fn hairline(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

pub fn card_frame(ui: &Ui) -> Frame {
    let tokens = theme::tokens(ui);
    Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(theme::semibold(text, 13.0));
}

pub fn notice(ui: &mut Ui, tone: Tone, text: &str) {
    let color = tone_color(ui, tone);
    Frame::new()
        .fill(tone_soft(ui, tone))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            let mut job = egui::text::LayoutJob::simple(
                text.to_owned(),
                FontId::proportional(12.0),
                color,
                ui.available_width(),
            );
            // Paths and other clipboard values can be one long unbroken token.
            job.wrap.break_anywhere = true;
            ui.add(egui::Label::new(job));
        });
}

pub fn certificate_tone(status: rbu_core::CertificateStatus) -> Tone {
    use rbu_core::CertificateStatus;
    match status {
        CertificateStatus::Valid => Tone::Success,
        CertificateStatus::Invalid => Tone::Danger,
        CertificateStatus::Unsigned => Tone::Warning,
        CertificateStatus::Unchecked => Tone::Neutral,
    }
}

pub fn quiet_tone(support: rbu_core::QuietSupport) -> Tone {
    use rbu_core::QuietSupport;
    match support {
        QuietSupport::Supported => Tone::Success,
        QuietSupport::Uncertain => Tone::Warning,
        QuietSupport::Unsupported => Tone::Danger,
        QuietSupport::Unknown => Tone::Neutral,
    }
}

pub fn status_tone(status: QueueItemStatus) -> Tone {
    match status {
        QueueItemStatus::Succeeded | QueueItemStatus::DryRun => Tone::Success,
        QueueItemStatus::RebootRequired => Tone::Warning,
        QueueItemStatus::Failed | QueueItemStatus::TimedOut => Tone::Danger,
        QueueItemStatus::Skipped | QueueItemStatus::Cancelled | QueueItemStatus::Pending => {
            Tone::Neutral
        }
        QueueItemStatus::Running => Tone::Accent,
    }
}

pub fn status_label(status: QueueItemStatus) -> &'static str {
    match status {
        QueueItemStatus::Pending => "Pending",
        QueueItemStatus::Running => "Running",
        QueueItemStatus::Succeeded => "Succeeded",
        QueueItemStatus::RebootRequired => "Reboot required",
        QueueItemStatus::Failed => "Failed",
        QueueItemStatus::TimedOut => "Timed out",
        QueueItemStatus::Skipped => "Skipped",
        QueueItemStatus::DryRun => "Dry run",
        QueueItemStatus::Cancelled => "Cancelled",
    }
}

pub fn confidence_tone(confidence: ConfidenceLevel) -> Tone {
    match confidence {
        ConfidenceLevel::VeryGood => Tone::Success,
        ConfidenceLevel::Good => Tone::Accent,
        ConfidenceLevel::Questionable => Tone::Warning,
        ConfidenceLevel::Bad => Tone::Danger,
    }
}

pub fn cleanup_status_tone(status: CleanupStatus) -> Tone {
    match status {
        CleanupStatus::Cleaned | CleanupStatus::Recycled => Tone::Success,
        CleanupStatus::ScheduledForReboot => Tone::Warning,
        CleanupStatus::Failed => Tone::Danger,
        CleanupStatus::Skipped | CleanupStatus::DryRun => Tone::Neutral,
    }
}

pub fn cleanup_status_label(status: CleanupStatus) -> &'static str {
    match status {
        CleanupStatus::Cleaned => "Deleted",
        CleanupStatus::Recycled => "Recycled",
        CleanupStatus::ScheduledForReboot => "On reboot",
        CleanupStatus::Skipped => "Skipped",
        CleanupStatus::Failed => "Failed",
        CleanupStatus::DryRun => "Dry run",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{paint, THEMES};

    /// Widths of the painted strokes in `color`, so a test can prove a ring or a
    /// hairline actually reached the screen instead of trusting the call site.
    fn stroke_widths(shapes: &[egui::epaint::ClippedShape], color: Color32) -> Vec<f32> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.stroke.color == color => Some(rect.stroke.width),
                _ => None,
            })
            .collect()
    }

    fn fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<(Color32, Color32, f32)> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => Some((rect.fill, rect.stroke.color, rect.stroke.width)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn focused_controls_paint_the_shared_ring() {
        for theme in THEMES {
            let dark = theme == crate::state::settings::ThemeSetting::Dark;
            let focus = theme::tokens_for(dark).focus;
            // Each control is painted alone: egui keeps one focused widget.
            let chip = paint(600.0, 200.0, theme, |ui| {
                let response = neutral_toggle_chip(ui, false, "Store apps", "tip");
                response.request_focus();
            });
            assert!(
                stroke_widths(&chip, focus)
                    .iter()
                    .any(|width| *width >= 1.5),
                "{theme:?}: the focused chip painted no 1.5px focus ring"
            );

            let button = paint(600.0, 200.0, theme, |ui| {
                let response = secondary_button(ui, "Rescan");
                response.request_focus();
            });
            assert!(
                stroke_widths(&button, focus)
                    .iter()
                    .any(|width| *width >= 1.5),
                "{theme:?}: the focused button painted no 1.5px focus ring"
            );
        }
    }

    #[test]
    fn secondary_buttons_use_the_opaque_control_outline() {
        for theme in THEMES {
            let dark = theme == crate::state::settings::ThemeSetting::Dark;
            let tokens = theme::tokens_for(dark);
            let shapes = paint(600.0, 200.0, theme, |ui| {
                secondary_button(ui, "Rescan");
            });
            assert!(
                fills(&shapes)
                    .iter()
                    .any(|(fill, stroke, width)| *fill == tokens.surface
                        && *stroke == tokens.control_border
                        && (*width - 1.0).abs() < f32::EPSILON),
                "{theme:?}: the secondary button has no opaque control_border hairline"
            );
        }
    }

    #[test]
    fn active_toned_chips_use_translucent_fills_and_hairline_borders() {
        for theme in THEMES {
            let dark = theme == crate::state::settings::ThemeSetting::Dark;
            let tokens = theme::tokens_for(dark);
            let shapes = paint(600.0, 200.0, theme, |ui| {
                for (tone, label) in [
                    (Tone::Danger, "Invalid uninstallers"),
                    (Tone::Warning, "Unsigned"),
                    (Tone::Accent, "Protected"),
                ] {
                    chip_toned(ui, true, tone, label, "tip");
                }
            });
            let chips: Vec<Color32> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.corner_radius.nw == 13
                            && (rect.rect.height() - 26.0).abs() < 0.1
                            && rect.fill.a() > 0 =>
                    {
                        Some(rect.fill)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(chips.len(), 3, "{theme:?}: expected three active chips");
            for fill in chips {
                assert!(
                    fill.a() < 255,
                    "{theme:?}: active chip fill must be a soft translucent tint, got {fill:?}"
                );
            }
            let strokes: Vec<(Color32, f32)> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.corner_radius.nw == 13
                            && (rect.rect.height() - 26.0).abs() < 0.1
                            && rect.stroke.width > 0.0 =>
                    {
                        Some((rect.stroke.color, rect.stroke.width))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(strokes.len(), 3, "{theme:?}: expected three chip outlines");
            for (stroke, width) in strokes {
                assert_eq!(stroke, tokens.hairline);
                assert!((width - 1.0).abs() < f32::EPSILON);
            }
        }
    }
}
