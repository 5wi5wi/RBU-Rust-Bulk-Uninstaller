//! Consent modal: the processes that must end before an uninstall can continue.

use super::*;

pub(super) fn show(ctx: &egui::Context, wizard: &mut WizardState, commands: &Sender<GuiCommand>) {
    let Some(prompt) = wizard.consent.clone() else {
        return;
    };
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let mut action = None;
    egui::Modal::new(egui::Id::new("rbu-consent-modal"))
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
            ui.label(theme::semibold("Processes are locking files", 16.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "The uninstaller for {} is waiting for {} process(es).",
                    prompt.app_id,
                    prompt.processes.len()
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
                                RichText::new(format!("{} (pid {})", process.name, process.pid))
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text),
                            );
                        }
                    });
                });
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "Consent times out in about {} seconds.",
                    prompt.timeout_ms / 1000
                ))
                .size(11.0)
                .color(tokens.text_muted),
            );
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "End processes and continue").clicked() {
                    action = Some(QueueControl::AllowKill {
                        app_id: prompt.app_id.clone(),
                    });
                }
                // `Skip current` lives on the Progress step; offering two near
                // identical skips next to the danger action only adds doubt.
                if secondary_button(ui, "Skip app").clicked() {
                    action = Some(QueueControl::SkipApp {
                        app_id: prompt.app_id.clone(),
                    });
                }
                if ghost_button(ui, "Abort").clicked() {
                    action = Some(QueueControl::Abort);
                }
            });
        });
    if let Some(control) = action {
        let _ = commands.send(GuiCommand::QueueControl(control));
        wizard.consent = None;
    }
}
