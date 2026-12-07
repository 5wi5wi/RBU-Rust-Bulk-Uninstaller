pub mod chrome;
pub mod inspector;
pub mod notes;
pub mod startup;
pub mod table;
pub mod toolbar;
pub mod wizard_ui;

use std::sync::mpsc::Sender;

use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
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

pub fn badge(ui: &mut Ui, text: &str, tone: Tone, tooltip: &str) {
    let color = tone_color(ui, tone);
    let background = tone_soft(ui, tone);
    let border = if tone == Tone::Neutral {
        theme::tokens(ui).border
    } else {
        color.gamma_multiply(0.45)
    };
    Frame::new()
        .fill(background)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(color));
        })
        .response
        .on_hover_text(tooltip);
}

/// App icon, or a neutral monogram tile while the real icon loads.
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
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let tokens = *theme::tokens(ui);
    ui.painter().rect(
        rect,
        4.0,
        tokens.sunken,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    let initial = app
        .display_name
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        FontId::new((size * 0.54).max(9.0), theme::semibold_family()),
        tokens.text_muted,
    );
    icons.request(app, requests);
}

/// Compact row status: tone dot plus label, no fill. Pills stay in dialogs.
pub fn status_mark(ui: &mut Ui, text: &str, tone: Tone, tooltip: &str) {
    let color = tone_color(ui, tone);
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 2.5, color);
            ui.label(RichText::new(text).size(11.0).color(color));
        })
        .response;
    response.on_hover_text(tooltip);
}

pub fn nav_tab(ui: &mut Ui, selected: bool, text: &str, tooltip: &str) -> Response {
    let tokens = *theme::tokens(ui);
    let (fill, color, font) = if selected {
        (
            tokens.accent_soft,
            tokens.accent_text,
            FontId::new(12.5, theme::semibold_family()),
        )
    } else {
        (
            Color32::TRANSPARENT,
            tokens.text_muted,
            FontId::proportional(12.5),
        )
    };
    ui.add(
        egui::Button::new(RichText::new(text).font(font).color(color))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(egui::vec2(0.0, 26.0))
            .selected(selected),
    )
    .on_hover_text(tooltip)
}

pub fn chip(ui: &mut Ui, selected: bool, text: &str, tooltip: &str) -> Response {
    let tokens = theme::tokens(ui);
    let (fill, stroke, color) = if selected {
        (
            tokens.accent_soft,
            Stroke::new(1.0, tokens.accent_text),
            tokens.accent_text,
        )
    } else {
        (
            Color32::TRANSPARENT,
            Stroke::new(1.0, tokens.border),
            tokens.text_muted,
        )
    };
    ui.add(
        egui::Button::new(RichText::new(text).size(12.0).color(color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(12))
            .min_size(egui::vec2(0.0, 24.0))
            .selected(selected),
    )
    .on_hover_text(tooltip)
}

pub fn primary_button(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let tokens = theme::tokens(ui);
    egui::Button::new(RichText::new(text.into()).size(13.0).color(Color32::WHITE))
        .fill(tokens.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(4))
        .min_size(egui::vec2(0.0, 26.0))
}

pub fn secondary_button(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let tokens = theme::tokens(ui);
    egui::Button::new(RichText::new(text.into()).size(13.0).color(tokens.text))
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(4))
        .min_size(egui::vec2(0.0, 26.0))
}

pub fn ghost_button(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let tokens = theme::tokens(ui);
    egui::Button::new(
        RichText::new(text.into())
            .size(13.0)
            .color(tokens.text_muted),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(4))
    .min_size(egui::vec2(0.0, 26.0))
}

pub fn danger_button(ui: &Ui, text: impl Into<String>) -> egui::Button<'static> {
    let tokens = theme::tokens(ui);
    egui::Button::new(RichText::new(text.into()).size(13.0).color(tokens.danger))
        .fill(tokens.danger_soft)
        .stroke(Stroke::new(1.0, tokens.danger.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(4))
        .min_size(egui::vec2(0.0, 26.0))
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
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(4))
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
