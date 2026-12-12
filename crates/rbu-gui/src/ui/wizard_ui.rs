use std::collections::BTreeSet;
use std::sync::mpsc::Sender;

use egui::{Align, Layout, Margin, RichText, ScrollArea, Ui};
use rbu_core::{AppEntry, AppSource, CleanupStatus, QueueControl, QueueItemStatus};

use crate::state::view_model::{format_size, installer_label, quiet_label};
use crate::state::wizard::{
    is_machine_wide, is_selectable, WizardOptions, WizardState, WizardStep,
};
use crate::theme;
use crate::ui::{
    badge, cleanup_status_label, cleanup_status_tone, confidence_tone, danger_button, ghost_button,
    notice, primary_button, secondary_button, section_title, status_label, status_tone, Tone,
};
use crate::worker::GuiCommand;

mod consent;
mod done;
mod leftovers;
mod options;
mod review;
mod running;

const STEPS: [(WizardStep, &str); 4] = [
    (WizardStep::Review, "Review"),
    (WizardStep::Options, "Options"),
    (WizardStep::Running, "Progress"),
    (WizardStep::Leftovers, "Leftovers"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepState {
    Complete,
    Current,
    Upcoming,
}

fn step_state(step: WizardStep, candidate: WizardStep) -> StepState {
    if step == WizardStep::Done {
        return StepState::Complete;
    }
    let current = STEPS
        .iter()
        .position(|(value, _)| *value == step)
        .unwrap_or(0);
    let index = STEPS
        .iter()
        .position(|(value, _)| *value == candidate)
        .unwrap_or(0);
    match index.cmp(&current) {
        std::cmp::Ordering::Less => StepState::Complete,
        std::cmp::Ordering::Equal => StepState::Current,
        std::cmp::Ordering::Greater => StepState::Upcoming,
    }
}

pub struct WizardOutput {
    pub restart: bool,
    pub remove_dead: Vec<String>,
    /// `Some` when the Options or Safety card changed a persisted choice,
    /// carrying the run's full options so the app can save them as defaults.
    pub saved_options: Option<WizardOptions>,
}

pub fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    dead: &BTreeSet<String>,
) -> WizardOutput {
    let tokens = *theme::tokens(ui);
    ui.set_max_width(980.0);
    ui.horizontal(|ui| {
        ui.label(theme::semibold("Bulk Uninstall", 16.0));
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "{} app(s) · {}",
                wizard.apps.len(),
                format_size(Some(
                    wizard
                        .apps
                        .iter()
                        .filter_map(|app| app.estimated_size_bytes)
                        .sum()
                ))
            ))
            .size(11.0)
            .color(tokens.text_muted),
        );
    });
    if let Some(error) = &wizard.error {
        ui.add_space(6.0);
        notice(ui, Tone::Danger, error);
    }
    ui.add_space(10.0);
    step_indicator(ui, wizard.step);
    ui.add_space(12.0);

    let mut output = WizardOutput {
        restart: false,
        remove_dead: Vec::new(),
        saved_options: None,
    };
    let options = wizard.options;
    match wizard.step {
        WizardStep::Review => {
            output.restart = review::show(ui, wizard, elevated, dead, &mut output.remove_dead)
        }
        WizardStep::Options => output.restart = options::show(ui, wizard, commands, elevated),
        WizardStep::Running => {
            output.remove_dead = running::show(ui, wizard, commands, dead).unwrap_or_default()
        }
        WizardStep::Leftovers => leftovers::show(ui, wizard, commands),
        WizardStep::Done => output.remove_dead = done::show(ui, wizard, dead).unwrap_or_default(),
    }
    if wizard.options != options {
        output.saved_options = Some(wizard.options);
    }

    consent::show(ui.ctx(), wizard, commands);
    output
}

fn step_indicator(ui: &mut Ui, step: WizardStep) {
    let tokens = *theme::tokens(ui);
    ui.horizontal(|ui| {
        for (index, (candidate, label)) in STEPS.iter().enumerate() {
            let state = step_state(step, *candidate);
            let (fill, stroke, color) = match state {
                StepState::Complete => (tokens.accent_soft, tokens.accent_text, tokens.accent_text),
                StepState::Current => (tokens.accent, tokens.accent, egui::Color32::WHITE),
                StepState::Upcoming => (tokens.surface, tokens.border, tokens.text_muted),
            };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 10.0, fill);
            ui.painter()
                .circle_stroke(rect.center(), 10.0, egui::Stroke::new(1.0, stroke));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{}", index + 1),
                egui::FontId::new(10.0, egui::FontFamily::Proportional),
                color,
            );
            ui.label(
                RichText::new(*label)
                    .size(12.0)
                    .color(if state == StepState::Upcoming {
                        tokens.text_faint
                    } else {
                        tokens.text
                    }),
            );
            if index + 1 < STEPS.len() {
                let (line, _) = ui.allocate_exact_size(egui::vec2(20.0, 1.0), egui::Sense::hover());
                ui.painter().rect_filled(line, 0.0, tokens.border);
            }
        }
        if step == WizardStep::Done {
            ui.add_space(6.0);
            badge(ui, "Complete", Tone::Success, "Bulk uninstall finished");
        }
    });
}

fn dead_action_label(count: usize) -> String {
    if count == 1 {
        "Remove dead registry entry…".to_string()
    } else {
        format!("Remove {count} dead registry entries…")
    }
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    crate::ui::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

fn elevation_notice(ui: &mut Ui, wizard: &mut WizardState, elevated: bool) -> bool {
    if elevated || !wizard.options.quiet {
        return false;
    }
    let per_machine = wizard
        .apps
        .iter()
        .filter(|app| is_machine_wide(app))
        .count();
    if per_machine == 0 {
        return false;
    }
    notice(
        ui,
        Tone::Warning,
        &format!(
            "{per_machine} selected app(s) are per-machine installs. Quiet uninstall likely needs administrator rights; msiexec /qn cannot show an elevation prompt."
        ),
    );
    ui.add_space(4.0);
    let mut restart = false;
    ui.horizontal(|ui| {
        if secondary_button(ui, "Restart as admin").clicked() {
            restart = true;
        }
        if secondary_button(ui, "Use interactive mode").clicked() {
            wizard.options.quiet = false;
        }
    });
    ui.add_space(8.0);
    restart
}

#[cfg(test)]
mod tests {
    use super::{step_state, StepState};
    use crate::state::wizard::WizardStep;
    use rbu_core::{AppEntry, AppSource};

    #[test]
    fn step_states_track_current_progress() {
        assert_eq!(
            step_state(WizardStep::Review, WizardStep::Review),
            StepState::Current
        );
        assert_eq!(
            step_state(WizardStep::Options, WizardStep::Review),
            StepState::Complete
        );
        assert_eq!(
            step_state(WizardStep::Options, WizardStep::Running),
            StepState::Upcoming
        );
        assert_eq!(
            step_state(WizardStep::Leftovers, WizardStep::Running),
            StepState::Complete
        );
        assert_eq!(
            step_state(WizardStep::Leftovers, WizardStep::Leftovers),
            StepState::Current
        );
    }

    #[test]
    fn done_marks_every_step_complete() {
        for (step, _) in super::STEPS {
            assert_eq!(
                step_state(WizardStep::Done, step),
                StepState::Complete,
                "done state should complete {step:?}"
            );
        }
    }

    fn sample_apps() -> Vec<AppEntry> {
        let mut alpha = AppEntry::new("alpha", "Alpha Suite", AppSource::Registry);
        alpha.publisher = Some("Alpha Corp".into());
        alpha.version = Some("1.2.3".into());
        alpha.install_location = Some(std::path::PathBuf::from(r"C:\Program Files\Alpha"));
        alpha.uninstall_string = Some(r#""C:\Program Files\Alpha\unins000.exe" /S"#.into());
        alpha.estimated_size_bytes = Some(48_000_000);
        let mut beta = AppEntry::new("beta", "Beta Tools", AppSource::Msi);
        beta.install_location = Some(std::path::PathBuf::from(r"C:\Program Files\Beta"));
        beta.uninstall_string = Some(r"msiexec.exe /X{GUID}".into());
        vec![alpha, beta]
    }

    /// Painted audit of the wizard: no text escapes the 980px content column, the
    /// step indicator and cards paint, and every structural hairline is opaque in
    /// both themes.
    #[test]
    fn wizard_review_and_options_paint_inside_the_content_column() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{
            clipped_text, hairline_rects, is_opaque, paint, text_color, text_past, THEMES,
        };
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        for theme_setting in THEMES {
            for options in [false, true] {
                let mut wizard = WizardState::default();
                wizard.open(sample_apps());
                if options {
                    wizard.begin_options();
                }
                let (commands, _rx) = mpsc::channel();
                let dead = BTreeSet::new();
                let shapes = paint(1100.0, 900.0, theme_setting, |ui| {
                    super::show(ui, &mut wizard, &commands, true, &dead);
                });

                assert!(
                    text_color(&shapes, "Bulk Uninstall").is_some(),
                    "{theme_setting:?}: the wizard header is missing"
                );
                for label in ["Review", "Options", "Progress", "Leftovers"] {
                    assert!(
                        text_color(&shapes, label).is_some(),
                        "{theme_setting:?}: step {label} is missing"
                    );
                }
                // The footer primary belongs to the current step.
                let primary = if options { "Start uninstall" } else { "Next" };
                assert!(
                    text_color(&shapes, primary).is_some(),
                    "{theme_setting:?}: {primary} is missing from the footer"
                );
                if options {
                    // Both option cards carry the persistent rows.
                    for label in [
                        "Quiet mode",
                        "Automatically end locking processes",
                        "Create restore point",
                        "Back up registry leftovers before cleanup",
                    ] {
                        assert!(
                            text_color(&shapes, label).is_some(),
                            "{theme_setting:?}: the {label} row is missing"
                        );
                    }
                }
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme_setting:?}: a row was clipped: {:?}",
                    clipped_text(&shapes)
                );
                assert!(
                    text_past(&shapes, 1100.0).is_empty(),
                    "{theme_setting:?}: text escaped the wizard column"
                );
                for (rect, color) in hairline_rects(&shapes) {
                    assert!(
                        is_opaque(color),
                        "{theme_setting:?}: translucent hairline {color:?} at {rect:?}"
                    );
                }
            }
        }
    }

    /// The consent modal is part of the wizard and uses the shared modal chrome at
    /// the documented scrim alpha.
    #[test]
    fn consent_modal_paints_over_the_wizard() {
        use crate::state::wizard::{ConsentPrompt, WizardState};
        use crate::test_support::{paint, text_color, THEMES};
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            wizard.open(sample_apps());
            wizard.consent = Some(ConsentPrompt {
                app_id: "alpha".into(),
                processes: vec![rbu_core::runner::LockingProcess {
                    name: "alpha.exe".into(),
                    pid: 4242,
                }],
                timeout_ms: 30_000,
            });
            let (commands, _rx) = mpsc::channel();
            let dead = BTreeSet::new();
            let shapes = paint(1100.0, 900.0, theme_setting, |ui| {
                super::show(ui, &mut wizard, &commands, true, &dead);
            });
            assert!(
                text_color(&shapes, "Processes are locking files").is_some(),
                "{theme_setting:?}: the consent modal did not paint"
            );
            assert!(
                text_color(&shapes, "End processes and continue").is_some(),
                "{theme_setting:?}: the destructive consent action is missing"
            );
        }
    }
}
