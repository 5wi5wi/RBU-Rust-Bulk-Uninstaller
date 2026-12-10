pub mod chrome;
pub mod dead_registry;
pub mod inspector;
pub mod notes;
pub mod startup;
pub mod table;
pub mod toolbar;
pub mod tools;
pub mod treemap;
pub mod update;
pub mod wizard_ui;

use std::sync::mpsc::Sender;

use egui::{
    pos2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Response, RichText, Sense,
    Stroke, Ui, Vec2,
};
use rbu_core::{AppEntry, CleanupStatus, ConfidenceLevel, QueueItemStatus};

use crate::theme;
use crate::worker::icons::{IconCache, IconRequest};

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

fn tint(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn badge(ui: &mut Ui, text: &str, tone: Tone, tooltip: &str) -> Response {
    if tone == Tone::Neutral {
        return ui
            .label(RichText::new(text).size(11.0).color(theme::faint(ui)))
            .on_hover_text(tooltip);
    }
    let color = tone_color(ui, tone);
    let alpha = if ui.visuals().dark_mode { 44 } else { 16 };
    Frame::new()
        .fill(tint(color, alpha))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(color));
        })
        .response
        .on_hover_text(tooltip)
}

/// Table/inspector status: quiet neutral text, compact pill only for real states.
pub fn status_cell(ui: &mut Ui, text: &str, tone: Tone, tooltip: &str) -> Response {
    badge(ui, text, tone, tooltip)
}

/// Muted category pill for startup metadata (source, scope).
///
/// Uses [`theme::PillTone`] rather than [`Tone`] so a category never reads as a
/// status color; the tooltip carries the full label.
pub fn category_pill(ui: &mut Ui, text: &str, tone: theme::PillTone, tooltip: &str) -> Response {
    let (fill, color) = theme::pill(theme::tokens(ui), tone);
    Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(color));
        })
        .response
        .on_hover_text(tooltip)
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
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let (background, foreground) = theme::icon_tint(ui.visuals().dark_mode, &app.display_name);
    ui.painter().rect_filled(rect, 6.0, background);
    let initial = app
        .display_name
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
    response.on_hover_text(&app.display_name);
    icons.request(app, requests);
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
    response.on_hover_text(tooltip)
}

pub fn chip(ui: &mut Ui, selected: bool, text: &str, tooltip: &str) -> Response {
    let tokens = *theme::tokens(ui);
    let color = if selected {
        tokens.accent_text
    } else {
        tokens.text_muted
    };
    let font = if selected {
        FontId::new(12.0, theme::semibold_family())
    } else {
        FontId::proportional(12.0)
    };
    ui.scope(|ui| {
        ui.visuals_mut().selection.bg_fill = tokens.accent_tint;
        ui.visuals_mut().selection.stroke = Stroke::NONE;
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.noninteractive.weak_bg_fill = tokens.sunken;
        widgets.inactive.weak_bg_fill = tokens.sunken;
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
        ui.add(
            egui::Button::new(RichText::new(text).font(font).color(color))
                .frame(true)
                .corner_radius(CornerRadius::same(12))
                .min_size(egui::vec2(0.0, 24.0))
                .selected(selected),
        )
    })
    .inner
    .on_hover_text(tooltip)
}

pub fn primary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        Color32::WHITE
    } else {
        tokens.text_faint
    };
    ui.scope(|ui| {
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
                .corner_radius(CornerRadius::same(4))
                .wrap_mode(egui::TextWrapMode::Extend)
                .min_size(egui::vec2(0.0, 26.0)),
        )
    })
    .inner
}

pub fn secondary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        tokens.text
    } else {
        tokens.text_faint
    };
    let border = tint(tokens.border, 170);
    let border_hover = tint(tokens.border_strong, 210);
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.noninteractive.weak_bg_fill = tokens.sunken;
        widgets.noninteractive.bg_stroke = Stroke::NONE;
        widgets.inactive.weak_bg_fill = if enabled {
            tokens.surface
        } else {
            tokens.sunken
        };
        widgets.inactive.bg_stroke = if enabled {
            Stroke::new(1.0, border)
        } else {
            Stroke::NONE
        };
        widgets.hovered.weak_bg_fill = tokens.hover;
        widgets.hovered.bg_stroke = Stroke::new(1.0, border_hover);
        widgets.active.weak_bg_fill = tokens.pressed;
        widgets.active.bg_stroke = Stroke::new(1.0, border_hover);
        ui.add(
            egui::Button::new(RichText::new(text.into()).size(13.0).color(color))
                .frame(true)
                .corner_radius(CornerRadius::same(4))
                .wrap_mode(egui::TextWrapMode::Extend)
                .min_size(egui::vec2(0.0, 26.0)),
        )
    })
    .inner
}

pub fn ghost_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let color = if ui.is_enabled() {
        tokens.text_muted
    } else {
        tokens.text_faint
    };
    ui.scope(|ui| {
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
        ui.add(
            egui::Button::new(RichText::new(text.into()).size(13.0).color(color))
                .frame(true)
                .corner_radius(CornerRadius::same(4))
                .wrap_mode(egui::TextWrapMode::Extend)
                .min_size(egui::vec2(0.0, 26.0)),
        )
    })
    .inner
}

pub fn danger_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    let color = if enabled {
        tokens.danger
    } else {
        tokens.text_faint
    };
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.noninteractive.weak_bg_fill = tokens.sunken;
        widgets.inactive.weak_bg_fill = if enabled {
            tint(tokens.danger, 30)
        } else {
            tokens.sunken
        };
        widgets.hovered.weak_bg_fill = tint(tokens.danger, 48);
        widgets.active.weak_bg_fill = tint(tokens.danger, 64);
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
                .corner_radius(CornerRadius::same(4))
                .wrap_mode(egui::TextWrapMode::Extend)
                .min_size(egui::vec2(0.0, 26.0)),
        )
    })
    .inner
}

pub fn danger_ghost_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let tokens = *theme::tokens(ui);
    let enabled = ui.is_enabled();
    ui.scope(|ui| {
        let visuals = &mut ui.style_mut().visuals;
        visuals.override_text_color = (!enabled).then_some(tokens.text_faint);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.hovered.weak_bg_fill = tint(tokens.danger, 28);
        widgets.active.weak_bg_fill = tint(tokens.danger, 44);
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
                .corner_radius(CornerRadius::same(4))
                .wrap_mode(egui::TextWrapMode::Extend)
                .min_size(egui::vec2(0.0, 26.0)),
        )
    })
    .inner
}

pub fn card_frame(ui: &Ui) -> Frame {
    let tokens = theme::tokens(ui);
    Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tint(tokens.border, 170)))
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
            ui.label(RichText::new(text).size(12.0).color(color));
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
        CleanupStatus::Failed => Tone::Danger,
        CleanupStatus::Skipped | CleanupStatus::DryRun => Tone::Neutral,
    }
}

pub fn cleanup_status_label(status: CleanupStatus) -> &'static str {
    match status {
        CleanupStatus::Cleaned => "Deleted",
        CleanupStatus::Recycled => "Recycled",
        CleanupStatus::Skipped => "Skipped",
        CleanupStatus::Failed => "Failed",
        CleanupStatus::DryRun => "Dry run",
    }
}
