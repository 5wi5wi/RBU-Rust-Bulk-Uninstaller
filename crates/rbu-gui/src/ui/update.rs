//! The in-app update modal: download, verify, then hand off.

use rbu_win32::update::AttestationOutcome;
use std::sync::mpsc::Sender;

use egui::{Align, Id, Layout, RichText, Stroke};

use crate::i18n::{self, TextKey, UiLanguage};
use crate::theme;
use crate::ui::{badge, ghost_button, modal, notice, primary_button, secondary_button, Tone};
use crate::update::{self, UpdateInfo, UpdateTarget};
use crate::worker::GuiCommand;

const MODAL_WIDTH: f32 = 500.0;
const NOTES_HEIGHT: f32 = 176.0;
const NOTES_LIMIT: usize = 4000;

/// What the modal is doing right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Downloading {
        downloaded: u64,
        total: u64,
    },
    Verifying,
    Review(AttestationOutcome),
    Applying,
    Failed(String),
    Cancelled,
}

impl UpdatePhase {
    fn busy(&self) -> bool {
        matches!(self, Self::Downloading { .. } | Self::Verifying)
    }
}

#[derive(Default)]
pub struct UpdateUiState {
    pub open: bool,
    pub info: Option<UpdateInfo>,
    pub target: Option<UpdateTarget>,
    pub phase: UpdatePhase,
    attestation: Option<AttestationOutcome>,
    link_copied: bool,
}

impl UpdateUiState {
    /// Open the modal for a newer release and forget the previous attempt.
    pub fn begin(&mut self, info: UpdateInfo) {
        if self.open
            && (self.phase.busy()
                || matches!(self.phase, UpdatePhase::Review(_) | UpdatePhase::Applying))
        {
            return;
        }
        self.target = update::detect_target().ok();
        self.link_copied = false;
        self.attestation = None;
        self.info = Some(info);
        self.phase = UpdatePhase::Idle;
        self.open = true;
    }

    pub fn start_download(&mut self, commands: &Sender<GuiCommand>) {
        let Some(info) = self.info.clone() else {
            return;
        };
        self.attestation = None;
        self.phase = UpdatePhase::Downloading {
            downloaded: 0,
            total: 0,
        };
        let _ = commands.send(GuiCommand::DownloadAndPrepareUpdate(Box::new(info)));
    }

    pub fn on_progress(&mut self, downloaded: u64, total: u64) {
        if !self.phase.busy() {
            return;
        }
        // The last tick of the byte stream is also the end of the download.
        self.phase = if total > 0 && downloaded >= total {
            UpdatePhase::Verifying
        } else {
            UpdatePhase::Downloading { downloaded, total }
        };
    }

    /// A failed auth probe needs review. Missing credentials and missing gh
    /// are informational. Strict refusals and mismatches never reach this event.
    ///
    /// Returns `false` when a cancelled download raced this event, so the caller
    /// must not apply a result the user gave up on.
    pub fn on_ready(&mut self, outcome: AttestationOutcome) -> bool {
        if !self.phase.busy() {
            return false;
        }
        self.attestation = Some(outcome);
        self.phase = match outcome {
            AttestationOutcome::AuthCheckFailed => UpdatePhase::Review(outcome),
            AttestationOutcome::Verified
            | AttestationOutcome::MissingCli
            | AttestationOutcome::Unauthenticated => UpdatePhase::Applying,
        };
        true
    }

    pub fn on_failed(&mut self, message: String) {
        if !matches!(self.phase, UpdatePhase::Cancelled) {
            self.phase = UpdatePhase::Failed(message);
        }
    }

    pub fn cancel(&mut self, commands: &Sender<GuiCommand>) {
        if self.phase.busy() || matches!(self.phase, UpdatePhase::Review(_)) {
            self.phase = UpdatePhase::Cancelled;
            let _ = commands.send(GuiCommand::CancelUpdateDownload);
        }
    }

    /// Esc and the backdrop must not dismiss a half-applied update.
    pub fn can_dismiss(&self) -> bool {
        !matches!(self.phase, UpdatePhase::Applying)
    }
}

pub fn show(
    ctx: &egui::Context,
    state: &mut UpdateUiState,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    if !state.open {
        return;
    }
    let Some(info) = state.info.clone() else {
        state.open = false;
        return;
    };
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = modal::frame(tokens);

    let dialog = egui::Modal::new(Id::new("rbu-update-modal"))
        .frame(frame)
        .backdrop_color(theme::SCRIM)
        .show(ctx, |ui| {
            ui.set_width(modal::clamped_width(ctx, MODAL_WIDTH));
            ui.vertical(|ui| {
                header(ui, &info, state, lang);
                ui.add_space(10.0);
                notes(ui, &info, tokens, lang);
                ui.add_space(10.0);
                status(ui, state, tokens, lang);
                if state.link_copied {
                    notice(
                        ui,
                        Tone::Success,
                        &i18n::fill(lang, TextKey::ActionsCopiedToClipboard, &[("label", "URL")]),
                    );
                }
                modal::footer(ui, |ui| footer(ui, state, &info, commands, lang));
            });
        });

    if dialog.should_close() && state.can_dismiss() {
        state.cancel(commands);
        state.open = false;
    }
}

fn header(ui: &mut egui::Ui, info: &UpdateInfo, state: &UpdateUiState, lang: UiLanguage) {
    modal::title_row(ui, i18n::t(lang, TextKey::UpdateUpdateAvailable), |ui| {
        if let Some(target) = &state.target {
            badge(
                ui,
                &target.label(),
                Tone::Accent,
                i18n::t(lang, TextKey::UpdateDetectedInstallType),
            );
        }
    });
    ui.add_space(2.0);
    ui.label(
        RichText::new(i18n::fill(
            lang,
            TextKey::UpdateVV,
            &[
                ("0", &(update::current_version()).to_string()),
                ("1", &(info.latest).to_string()),
            ],
        ))
        .font(egui::FontId::monospace(theme::TYPE_MONO))
        .color(theme::tokens(ui).text_muted),
    );
}

fn notes(ui: &mut egui::Ui, info: &UpdateInfo, tokens: &theme::Tokens, lang: UiLanguage) {
    let summary = info.summary(NOTES_LIMIT);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::UpdateReleaseNotes))
            .size(11.5)
            .color(tokens.text_faint),
    );
    ui.add_space(4.0);
    if summary.is_empty() {
        // A missing section reads as a rendering bug; say there is nothing.
        ui.label(
            RichText::new(i18n::t(
                lang,
                TextKey::UpdateNoReleaseNotesWereProvidedForThis,
            ))
            .size(12.0)
            .color(tokens.text_muted),
        );
        return;
    }
    egui::Frame::new()
        .fill(tokens.sunken)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(NOTES_HEIGHT)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.label(RichText::new(summary).size(12.0).color(tokens.text_muted));
                });
        });
}

fn status(ui: &mut egui::Ui, state: &UpdateUiState, tokens: &theme::Tokens, lang: UiLanguage) {
    match &state.phase {
        UpdatePhase::Idle | UpdatePhase::Cancelled => {}
        UpdatePhase::Downloading { downloaded, total } => {
            stage(ui, i18n::t(lang, TextKey::UpdateDownloading), tokens);
            progress(ui, *downloaded, *total, tokens, lang);
        }
        UpdatePhase::Verifying => stage(ui, i18n::t(lang, TextKey::UpdateVerifyingSHA256), tokens),
        UpdatePhase::Review(_) => notice(
            ui,
            Tone::Warning,
            i18n::t(lang, TextKey::UpdateAuthCheckFailed),
        ),
        UpdatePhase::Applying => {
            let key = match state.attestation {
                Some(AttestationOutcome::MissingCli) => TextKey::UpdateMissingCli,
                Some(AttestationOutcome::Unauthenticated) => TextKey::UpdateUnauthenticated,
                Some(AttestationOutcome::Verified) => TextKey::UpdateVerified,
                _ => TextKey::UpdateLaunchingUpdater,
            };
            stage(ui, i18n::t(lang, key), tokens);
        }
        UpdatePhase::Failed(message) => {
            notice(ui, Tone::Danger, message);
        }
    }
}

fn stage(ui: &mut egui::Ui, label: &str, tokens: &theme::Tokens) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(RichText::new(label).size(12.0).color(tokens.text_muted));
    });
    ui.add_space(4.0);
}

fn progress(
    ui: &mut egui::Ui,
    downloaded: u64,
    total: u64,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    let fraction = if total > 0 {
        (downloaded as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ui.add(egui::ProgressBar::new(fraction).desired_width(ui.available_width()));
    let label = if total > 0 {
        i18n::fill(
            lang,
            TextKey::UpdateProgress,
            &[
                ("done", &megabytes(downloaded, lang)),
                ("total", &megabytes(total, lang)),
                ("percent", &((fraction * 100.0).round() as u32).to_string()),
            ],
        )
    } else {
        megabytes(downloaded, lang)
    };
    ui.label(RichText::new(label).size(11.5).color(tokens.text_faint));
}

fn megabytes(bytes: u64, lang: UiLanguage) -> String {
    i18n::fill(
        lang,
        TextKey::UpdateMB,
        &[(
            "megabytes",
            &format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)),
        )],
    )
}

fn footer(
    ui: &mut egui::Ui,
    state: &mut UpdateUiState,
    info: &UpdateInfo,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match state.phase.clone() {
                UpdatePhase::Idle | UpdatePhase::Cancelled => {
                    let label = match state.target.as_ref().map(|target| target.mode) {
                        Some(rbu_core::update::InstallMode::Portable) => {
                            i18n::t(lang, TextKey::UpdateDownloadRestart)
                        }
                        _ => i18n::t(lang, TextKey::UpdateDownloadInstall),
                    };
                    if primary_button(ui, label).clicked() {
                        state.start_download(commands);
                    }
                    if secondary_button(ui, i18n::t(lang, TextKey::UpdateOpenOnGitHub)).clicked() {
                        state.link_copied = update::open_release(ui.ctx(), &info.html_url);
                    }
                    if ghost_button(ui, i18n::t(lang, TextKey::UpdateLater)).clicked() {
                        state.open = false;
                    }
                }
                UpdatePhase::Downloading { .. } | UpdatePhase::Verifying => {
                    if ghost_button(ui, i18n::t(lang, TextKey::CommonCancel)).clicked() {
                        state.cancel(commands);
                    }
                    if secondary_button(ui, i18n::t(lang, TextKey::UpdateOpenOnGitHub)).clicked() {
                        state.link_copied = update::open_release(ui.ctx(), &info.html_url);
                    }
                }
                UpdatePhase::Review(_) => {
                    if primary_button(ui, i18n::t(lang, TextKey::UpdateProceed)).clicked() {
                        state.phase = UpdatePhase::Applying;
                        let _ = commands.send(GuiCommand::ApplyPreparedUpdate);
                    }
                    if ghost_button(ui, i18n::t(lang, TextKey::CommonCancel)).clicked() {
                        state.cancel(commands);
                    }
                }
                UpdatePhase::Applying => {
                    ui.add_enabled_ui(false, |ui| {
                        let _ = primary_button(ui, i18n::t(lang, TextKey::UpdateLaunchingUpdater));
                    });
                }
                UpdatePhase::Failed(_) => {
                    if primary_button(ui, i18n::t(lang, TextKey::CommonRetry)).clicked() {
                        state.start_download(commands);
                    }
                    if secondary_button(ui, i18n::t(lang, TextKey::UpdateOpenOnGitHub)).clicked() {
                        state.link_copied = update::open_release(ui.ctx(), &info.html_url);
                    }
                    if ghost_button(ui, i18n::t(lang, TextKey::CommonClose)).clicked() {
                        state.open = false;
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;
    use crate::update::Version;
    use std::sync::mpsc::channel;

    fn info() -> UpdateInfo {
        UpdateInfo {
            latest: Version::parse("0.4.0").expect("version"),
            html_url: "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/tag/v0.4.0"
                .to_owned(),
            notes: "Notes".to_owned(),
            assets: Vec::new(),
        }
    }

    fn state() -> UpdateUiState {
        let mut state = UpdateUiState::default();
        state.begin(info());
        state
    }

    #[test]
    fn begins_idle_and_open() {
        let state = state();
        assert!(state.open);
        assert_eq!(state.phase, UpdatePhase::Idle);
        assert!(state.can_dismiss());
    }

    #[test]
    fn download_moves_idle_to_downloading_to_verifying() {
        let (commands, _rx) = channel();
        let mut state = state();
        state.start_download(&commands);
        assert!(matches!(
            state.phase,
            UpdatePhase::Downloading {
                downloaded: 0,
                total: 0
            }
        ));

        state.on_progress(512, 4096);
        assert_eq!(
            state.phase,
            UpdatePhase::Downloading {
                downloaded: 512,
                total: 4096
            }
        );

        state.on_progress(4096, 4096);
        assert_eq!(state.phase, UpdatePhase::Verifying);
    }

    #[test]
    fn missing_cli_and_signed_out_are_informational() {
        for outcome in [
            AttestationOutcome::MissingCli,
            AttestationOutcome::Unauthenticated,
        ] {
            let mut state = state();
            let (tx, _rx) = channel();
            state.start_download(&tx);
            assert!(state.on_ready(outcome));
            assert_eq!(state.phase, UpdatePhase::Applying);
            assert_eq!(state.attestation, Some(outcome));
            assert!(!state.on_ready(outcome));
        }
    }

    #[test]
    fn auth_probe_error_requires_confirmation_and_can_be_cancelled() {
        let mut state = state();
        let (tx, rx) = channel();
        state.start_download(&tx);
        let _ = rx.recv().unwrap();
        assert!(state.on_ready(AttestationOutcome::AuthCheckFailed));
        state.on_progress(99, 100);
        assert!(matches!(
            state.phase,
            UpdatePhase::Review(AttestationOutcome::AuthCheckFailed)
        ));
        state.cancel(&tx);
        assert!(matches!(
            rx.recv().unwrap(),
            GuiCommand::CancelUpdateDownload
        ));
        assert!(!state.on_ready(AttestationOutcome::Verified));
    }

    #[test]
    fn verified_download_moves_to_applying_and_blocks_dismissal() {
        let (commands, _rx) = channel();
        let mut state = state();
        state.start_download(&commands);
        state.on_progress(10, 10);
        state.on_ready(AttestationOutcome::Verified);
        assert_eq!(state.phase, UpdatePhase::Applying);
        assert!(!state.can_dismiss());
    }

    #[test]
    fn progress_before_a_download_is_ignored() {
        let mut state = state();
        state.on_progress(1, 2);
        assert_eq!(state.phase, UpdatePhase::Idle);
    }

    #[test]
    fn failure_after_verification_reports_the_reason() {
        let (commands, _rx) = channel();
        let mut state = state();
        state.start_download(&commands);
        state.on_progress(10, 10);
        state.on_ready(AttestationOutcome::Verified);
        state.on_failed("SHA-256 mismatch".to_owned());
        assert_eq!(
            state.phase,
            UpdatePhase::Failed("SHA-256 mismatch".to_owned())
        );
        assert!(state.can_dismiss());
    }

    #[test]
    fn cancel_stops_a_download_and_ignores_late_events() {
        let (commands, rx) = channel();
        let mut state = state();
        state.start_download(&commands);
        let _ = rx.try_recv().expect("download command was sent");
        state.cancel(&commands);
        assert_eq!(state.phase, UpdatePhase::Cancelled);
        assert!(matches!(
            rx.try_recv(),
            Ok(GuiCommand::CancelUpdateDownload)
        ));

        state.on_progress(10, 10);
        assert!(
            !state.on_ready(AttestationOutcome::Verified),
            "cancelled update must not apply"
        );
        state.on_failed("late failure".to_owned());
        assert_eq!(state.phase, UpdatePhase::Cancelled);
    }

    #[test]
    fn applying_cannot_be_cancelled() {
        let (commands, _rx) = channel();
        let mut state = state();
        state.start_download(&commands);
        state.on_ready(AttestationOutcome::Verified);
        state.cancel(&commands);
        assert_eq!(state.phase, UpdatePhase::Applying);
    }

    /// Painted audit against DESIGN.md § Modals: 500px surface card, radius 8,
    /// 16px padding, a sunken well for the notes, an opaque footer hairline, and
    /// the three footer actions at 28px.
    #[test]
    fn update_modal_matches_the_modal_spec_in_both_themes() {
        use crate::test_support::{
            hairline_rects, is_opaque, paint, rects_with_radius, text_color, texts, THEMES,
        };

        for theme_setting in THEMES {
            let mut state = state();
            let (commands, _rx) = channel();
            let shapes = paint(900.0, 700.0, theme_setting, |ui| {
                super::show(ui.ctx(), &mut state, &commands, UiLanguage::En);
            });

            // The 500px modal plus 16px padding on both sides.
            let cards = rects_with_radius(&shapes, 8);
            assert!(
                cards.iter().any(|rect| (rect.width() - 532.0).abs() <= 2.0),
                "{theme_setting:?}: no 500px radius-8 modal card, got {cards:?}"
            );
            // The notes block is a radius-6 well.
            assert!(
                !rects_with_radius(&shapes, 6).is_empty(),
                "{theme_setting:?}: the notes well is missing"
            );

            // Structural lines are opaque tokens.
            let hairlines = hairline_rects(&shapes);
            assert!(
                !hairlines.is_empty(),
                "{theme_setting:?}: the footer hairline is missing"
            );
            for (rect, color) in hairlines {
                assert!(
                    is_opaque(color),
                    "{theme_setting:?}: translucent hairline {color:?} at {rect:?}"
                );
            }

            // Title is 16 semibold: taller than the 12px body text.
            let title = texts(&shapes)
                .into_iter()
                .find(|(text, _)| text == "Update available")
                .expect("modal title painted");
            assert!(
                title.1.height() > 16.0,
                "{theme_setting:?}: title is only {:.1}px tall",
                title.1.height()
            );

            // Footer actions. The primary label follows the detected install mode,
            // which is "Portable" when the tests run straight out of target/.
            let primary = match state.target.as_ref().map(|target| target.mode) {
                Some(rbu_core::update::InstallMode::Portable) => "Download & Restart",
                _ => "Download & Install",
            };
            for label in [primary, "Open on GitHub", "Later"] {
                assert!(
                    text_color(&shapes, label).is_some(),
                    "{theme_setting:?}: {label} is missing from the footer"
                );
            }
        }
    }
}
