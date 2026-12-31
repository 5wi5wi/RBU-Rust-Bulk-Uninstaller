//! Consent modal: the processes that must end before an uninstall can continue.

use crate::i18n::{self, TextKey, UiLanguage};

use super::*;

pub(super) fn show(
    ctx: &egui::Context,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    show_at(ctx, wizard, commands, std::time::Instant::now(), lang);
}

pub(super) fn show_at(
    ctx: &egui::Context,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    now: std::time::Instant,
    lang: UiLanguage,
) {
    wizard.consent.retain(|p| p.remaining_seconds(now) > 0);
    let Some(prompt) = wizard.consent.front().cloned() else {
        return;
    };
    // The queue owns the real timeout; the modal only mirrors it, so a live
    // countdown needs its own repaint cadence.
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let mut action = None;
    egui::Modal::new(egui::Id::new(("rbu-consent-modal", prompt.request_id)))
        .backdrop_color(egui::Color32::from_black_alpha(140))
        .frame(
            egui::Frame::new()
                .fill(tokens.surface)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(8)
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(i18n::fill(
                lang,
                TextKey::WizardConsentRequestPending,
                &[
                    ("0", &(prompt.request_id).to_string()),
                    ("1", &(prompt.app_id).to_string()),
                    ("2", &(wizard.consent.len()).to_string()),
                ],
            ));
            ui.label(theme::semibold(
                i18n::t(lang, TextKey::WizardConsentProcessesAreLockingFiles),
                16.0,
            ));
            ui.add_space(4.0);
            ui.label(
                RichText::new(i18n::fill(
                    lang,
                    TextKey::WizardConsentTheUninstallerForIsWaitingForProcess,
                    &[
                        ("0", &(prompt.display_name).to_string()),
                        ("1", &(prompt.processes.len()).to_string()),
                    ],
                ))
                .size(12.0)
                .color(tokens.text_muted),
            );
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(tokens.sunken)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(6)
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                        for process in &prompt.processes {
                            ui.label(
                                RichText::new(i18n::fill(
                                    lang,
                                    TextKey::WizardConsentPid,
                                    &[
                                        ("0", &(process.name).to_string()),
                                        ("1", &(process.pid).to_string()),
                                    ],
                                ))
                                .font(egui::FontId::monospace(11.5))
                                .color(tokens.text),
                            );
                        }
                    });
                });
            ui.add_space(8.0);
            let remaining = prompt.remaining_seconds(now);
            ui.label(
                RichText::new(if remaining == 0 {
                    i18n::t(lang, TextKey::WizardConsentConsentIsAboutToTimeOut).to_owned()
                } else {
                    i18n::fill(
                        lang,
                        TextKey::WizardConsentConsentTimesOutInSeconds,
                        &[("remaining", &remaining.to_string())],
                    )
                })
                .size(11.0)
                .color(tokens.text_muted),
            );
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(
                    ui,
                    i18n::t(lang, TextKey::WizardConsentEndProcessesAndContinue),
                )
                .clicked()
                {
                    action = Some(QueueControl::AllowKill {
                        app_id: prompt.app_id.clone(),
                        request_id: prompt.request_id,
                    });
                }
                // `Skip current` lives on the Progress step; offering two near
                // identical skips next to the danger action only adds doubt.
                if secondary_button(ui, i18n::t(lang, TextKey::WizardConsentSkipApp)).clicked() {
                    action = Some(QueueControl::DenyKill {
                        app_id: prompt.app_id.clone(),
                        request_id: prompt.request_id,
                    });
                }
            });
        });
    if let Some(control) = action {
        let _ = commands.send(GuiCommand::QueueControl(control));
        wizard.consent.pop_front();
    }
}
