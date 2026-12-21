//! First-run three-step setup modal. Every control writes a real persisted
//! preference; there are no demo-only or click-to-select placeholder settings.

use egui::{Align, Context, Id, Label, Layout, RichText, Sense, Ui};

use crate::theme;
use crate::ui::{
    fluent_checkbox, ghost_button, modal, primary_button, secondary_button, section_title,
};

pub const ONBOARDING_MODAL_ID: &str = "rbu.onboarding.modal";
pub const ONBOARDING_MODAL_WIDTH: f32 = 520.0;
pub const ONBOARDING_STEP_COUNT: usize = 3;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnboardingState {
    pub step: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OnboardingOutput {
    pub dirty: bool,
    pub completed: bool,
}

fn toggle_row(ui: &mut Ui, checked: &mut bool, label: &str, tooltip: &str) -> bool {
    let tokens = *theme::tokens(ui);
    let mut toggled = false;
    ui.horizontal(|ui| {
        let cb = fluent_checkbox(ui, *checked, false, label).on_hover_text(tooltip);
        if cb.clicked() {
            toggled = true;
        }
        let response = ui.add(
            Label::new(RichText::new(label).size(12.5).color(tokens.text)).sense(Sense::click()),
        );
        if response.clicked() {
            toggled = true;
        }
        response.on_hover_text(tooltip);
    });
    if toggled {
        *checked = !*checked;
    }
    toggled
}

/// Renders the first-run modal while the caller has `onboarding_completed = false`.
/// Esc, Skip, and Finish all return `completed = true` so the caller persists it.
pub fn show(
    ctx: &Context,
    state: &mut OnboardingState,
    quiet: &mut bool,
    restore_point: &mut bool,
    show_treemap: &mut bool,
    classic_row_tint: &mut bool,
) -> OnboardingOutput {
    let mut dirty = false;
    let mut completed = false;
    let mut advance = false;
    let mut back = false;
    if state.step >= ONBOARDING_STEP_COUNT {
        state.step = ONBOARDING_STEP_COUNT - 1;
    }
    let step = state.step;
    let dark = ctx.style_of(ctx.theme()).visuals.dark_mode;
    let tokens = *theme::tokens_for(dark);

    let keys = modal::show_with_keys(
        ctx,
        Id::new(ONBOARDING_MODAL_ID),
        "Set up RBU",
        ONBOARDING_MODAL_WIDTH,
        true,
        false,
        |_| {},
        |ui| {
            ui.label(
                RichText::new(format!("Step {} of {}", step + 1, ONBOARDING_STEP_COUNT))
                    .size(11.0)
                    .color(tokens.text_muted),
            );
            ui.add_space(8.0);
            match step {
                0 => {
                    section_title(ui, "Make RBU yours");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "These choices are saved now and can be changed later in Settings in the top bar.",
                        )
                        .size(11.5)
                        .color(tokens.text_muted),
                    );
                    ui.add_space(10.0);
                    if toggle_row(
                        ui,
                        show_treemap,
                        "Show the Disk Footprint treemap",
                        "Displays the proportional disk-usage strip above the Applications table.",
                    ) {
                        dirty = true;
                    }
                    ui.add_space(6.0);
                    if toggle_row(
                        ui,
                        classic_row_tint,
                        "Use classic BCU row tinting",
                        "Tints whole rows by status instead of only the left rail.",
                    ) {
                        dirty = true;
                    }
                }
                1 => {
                    section_title(ui, "Uninstall defaults");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "New uninstall runs start with these choices. You can change them per run.",
                        )
                        .size(11.5)
                        .color(tokens.text_muted),
                    );
                    ui.add_space(10.0);
                    if toggle_row(
                        ui,
                        quiet,
                        "Quiet mode by default",
                        "Uses silent uninstall flags when the installer supports them.",
                    ) {
                        dirty = true;
                    }
                    ui.add_space(6.0);
                    if toggle_row(
                        ui,
                        restore_point,
                        "Create a restore point by default",
                        "Requests a Windows restore point before a native uninstall run.",
                    ) {
                        dirty = true;
                    }
                }
                _ => {
                    section_title(ui, "Ready when you are");
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Your starting setup:")
                            .size(12.0)
                            .color(tokens.text_muted),
                    );
                    ui.add_space(6.0);
                    let summary = format!(
                        "Quiet mode: {}\nRestore point: {}\nTreemap: {}\nClassic row tint: {}",
                        if *quiet { "on" } else { "off" },
                        if *restore_point { "on" } else { "off" },
                        if *show_treemap { "shown" } else { "hidden" },
                        if *classic_row_tint { "on" } else { "off" },
                    );
                    ui.label(RichText::new(summary).size(12.0).color(tokens.text));
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            "Local safety tags live in an app's note editor; presets, hooks, and completion alerts live in Tools and Settings.",
                        )
                        .size(11.0)
                        .color(tokens.text_faint),
                    );
                }
            }
            modal::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let primary_label = if step + 1 == ONBOARDING_STEP_COUNT {
                        "Finish"
                    } else {
                        "Next"
                    };
                    if primary_button(ui, primary_label).clicked() {
                        advance = true;
                    }
                    if step > 0 && secondary_button(ui, "Back").clicked() {
                        back = true;
                    }
                    if ghost_button(ui, "Skip").clicked() {
                        completed = true;
                    }
                });
            });
        },
    );

    if keys.confirm {
        advance = true;
    }
    if keys.close_requested {
        completed = true;
    }
    if back && state.step > 0 {
        state.step -= 1;
    }
    if advance {
        if state.step + 1 >= ONBOARDING_STEP_COUNT {
            completed = true;
        } else {
            state.step += 1;
        }
    }
    OnboardingOutput { dirty, completed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{clipped_text, paint, texts, THEMES};

    #[test]
    fn onboarding_paints_all_three_steps_in_both_themes_without_clipping() {
        for theme in THEMES {
            for step in 0..ONBOARDING_STEP_COUNT {
                let mut state = OnboardingState { step };
                let mut quiet = true;
                let mut restore = true;
                let mut treemap = true;
                let mut tint = false;
                let shapes = paint(960.0, 720.0, theme, |ui| {
                    let _ = show(
                        ui.ctx(),
                        &mut state,
                        &mut quiet,
                        &mut restore,
                        &mut treemap,
                        &mut tint,
                    );
                });
                let labels: Vec<String> =
                    texts(&shapes).into_iter().map(|(text, _)| text).collect();
                assert!(labels.iter().any(|label| label == "Set up RBU"));
                assert!(labels
                    .iter()
                    .any(|label| label == &format!("Step {} of 3", step + 1)));
                if step == 0 {
                    assert!(
                        labels
                            .iter()
                            .any(|label| { label.contains("Settings in the top bar") }),
                        "{theme:?}: onboarding step 1 points at the top-bar Settings button"
                    );
                    assert!(
                        !labels
                            .iter()
                            .any(|label| label.contains("Tools > Settings")),
                        "{theme:?}: stale Tools > Settings copy returned"
                    );
                }
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme:?} step {step}: onboarding text clipped"
                );
            }
        }
    }

    fn key_context() -> Context {
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        ctx
    }

    #[test]
    fn escape_completes_and_skips_onboarding() {
        let ctx = key_context();
        let mut state = OnboardingState::default();
        let mut quiet = true;
        let mut restore = true;
        let mut treemap = true;
        let mut tint = false;
        // Warm up the modal layer/id before delivering the Escape key.
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 720.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = show(
                    ui.ctx(),
                    &mut state,
                    &mut quiet,
                    &mut restore,
                    &mut treemap,
                    &mut tint,
                );
            },
        );
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960.0, 720.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = OnboardingOutput::default();
        let _ = ctx.run_ui(input, |ui| {
            output = show(
                ui.ctx(),
                &mut state,
                &mut quiet,
                &mut restore,
                &mut treemap,
                &mut tint,
            );
        });
        assert!(output.completed);
    }
}
