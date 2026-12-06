pub mod notes;
pub mod startup;
pub mod table;
pub mod toolbar;
pub mod wizard_ui;

use bcu_core::{CleanupStatus, ConfidenceLevel, QueueItemStatus};
use egui::{Color32, RichText, Ui};

use crate::theme;

pub fn badge(ui: &mut Ui, text: &str, color: Color32, tooltip: &str) {
    let background = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 34);
    ui.label(
        RichText::new(text)
            .small()
            .color(color)
            .background_color(background),
    )
    .on_hover_text(tooltip);
}

pub fn certificate_color(ui: &Ui, status: bcu_core::CertificateStatus) -> Color32 {
    use bcu_core::CertificateStatus;
    match status {
        CertificateStatus::Valid => theme::success(ui),
        CertificateStatus::Invalid => theme::danger(ui),
        CertificateStatus::Unsigned => theme::warning(ui),
        CertificateStatus::Unchecked => theme::muted(ui),
    }
}

pub fn quiet_color(ui: &Ui, support: bcu_core::QuietSupport) -> Color32 {
    use bcu_core::QuietSupport;
    match support {
        QuietSupport::Supported => theme::success(ui),
        QuietSupport::Uncertain => theme::warning(ui),
        QuietSupport::Unsupported => theme::danger(ui),
        QuietSupport::Unknown => theme::muted(ui),
    }
}

pub fn status_color(ui: &Ui, status: QueueItemStatus) -> Color32 {
    match status {
        QueueItemStatus::Succeeded | QueueItemStatus::DryRun => theme::success(ui),
        QueueItemStatus::RebootRequired => theme::warning(ui),
        QueueItemStatus::Failed | QueueItemStatus::TimedOut => theme::danger(ui),
        QueueItemStatus::Skipped | QueueItemStatus::Cancelled | QueueItemStatus::Pending => {
            theme::muted(ui)
        }
        QueueItemStatus::Running => theme::accent(ui),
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

pub fn confidence_color(ui: &Ui, confidence: ConfidenceLevel) -> Color32 {
    match confidence {
        ConfidenceLevel::VeryGood => theme::success(ui),
        ConfidenceLevel::Good => theme::accent(ui),
        ConfidenceLevel::Questionable => theme::warning(ui),
        ConfidenceLevel::Bad => theme::danger(ui),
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
