//! Dedicated Settings modal (Phase 1): the four persisted uninstall defaults
//! moved out of the Tools popup, plus the opt-in classic BCU row tint.

use egui::{Align, Context, Id, Label, Layout, RichText, Sense, Ui};

use crate::state::wizard::WizardPreferences;
use crate::theme;
use crate::ui::{fluent_checkbox, modal, primary_button, section_title};

pub const SETTINGS_MODAL_ID: &str = "rbu.settings.modal";
pub const SETTINGS_MODAL_WIDTH: f32 = 440.0;

/// Values produced by one Settings modal frame. `dirty` is true when any
/// preference or the classic tint changed; the caller persists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsModalOutput {
    pub dirty: bool,
    pub preferences: WizardPreferences,
    pub classic_bcu_row_tint: bool,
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

/// Renders the Settings modal while `*open` is true. Esc/backdrop/Done closes it.
pub fn show(
    ctx: &Context,
    open: &mut bool,
    preferences: &mut WizardPreferences,
    classic_bcu_row_tint: &mut bool,
) -> SettingsModalOutput {
    if !*open {
        return SettingsModalOutput {
            dirty: false,
            preferences: *preferences,
            classic_bcu_row_tint: *classic_bcu_row_tint,
        };
    }
    let mut prefs = *preferences;
    let mut tint = *classic_bcu_row_tint;
    let mut dirty = false;
    let mut close_clicked = false;
    let close_requested = modal::show(
        ctx,
        Id::new(SETTINGS_MODAL_ID),
        "Settings",
        SETTINGS_MODAL_WIDTH,
        |_ui| {},
        |ui| {
            section_title(ui, "Uninstall defaults");
            ui.add_space(4.0);
            if toggle_row(
                ui,
                &mut prefs.quiet,
                "Quiet mode",
                "New uninstall runs start with this choice; the wizard's Options step changes it per run",
            ) {
                dirty = true;
            }
            ui.add_space(4.0);
            if toggle_row(
                ui,
                &mut prefs.kill_locking,
                "Automatically end locking processes",
                "New uninstall runs start with this choice; the wizard's Options step changes it per run",
            ) {
                dirty = true;
            }
            ui.add_space(4.0);
            if toggle_row(
                ui,
                &mut prefs.restore_point,
                "Create restore point",
                "New uninstall runs start with this choice; the wizard's Safety step changes it per run",
            ) {
                dirty = true;
            }
            ui.add_space(4.0);
            if toggle_row(
                ui,
                &mut prefs.backup_registry,
                "Back up registry leftovers before cleanup",
                "New uninstall runs start with this choice; the wizard's Safety step changes it per run",
            ) {
                dirty = true;
            }

            ui.add_space(12.0);
            section_title(ui, "Appearance");
            ui.add_space(4.0);
            if toggle_row(
                ui,
                &mut tint,
                "Classic BCU row tinting",
                "Tint whole rows by status instead of only the left rail; off keeps the calm default.",
            ) {
                dirty = true;
            }
            let tokens = *theme::tokens(ui);
            ui.label(
                RichText::new(
                    "Tint whole rows by status instead of only the left rail; off keeps the calm default.",
                )
                .size(11.0)
                .color(tokens.text_faint),
            );

            modal::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "Done").clicked() {
                        close_clicked = true;
                    }
                });
            });
        },
    );

    if dirty {
        *preferences = prefs;
        *classic_bcu_row_tint = tint;
    }
    if close_requested || close_clicked {
        *open = false;
    }
    SettingsModalOutput {
        dirty,
        preferences: *preferences,
        classic_bcu_row_tint: *classic_bcu_row_tint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{clipped_text, paint, rects_with_radius, texts, THEMES};

    #[test]
    fn closed_modal_is_inert_and_returns_current_values() {
        let ctx = Context::default();
        let mut open = false;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let out = show(&ctx, &mut open, &mut prefs, &mut tint);
        assert!(!out.dirty);
        assert_eq!(out.preferences, prefs);
        assert!(!out.classic_bcu_row_tint);
    }

    #[test]
    fn settings_modal_paints_sections_and_toggles_in_both_themes() {
        for theme_setting in THEMES {
            let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                let mut open = true;
                let mut prefs = WizardPreferences::default();
                let mut tint = false;
                let _ = show(ui.ctx(), &mut open, &mut prefs, &mut tint);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            for expected in [
                "Settings",
                "Uninstall defaults",
                "Quiet mode",
                "Automatically end locking processes",
                "Create restore point",
                "Back up registry leftovers before cleanup",
                "Appearance",
                "Classic BCU row tinting",
                "Done",
            ] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "{theme_setting:?}: missing {expected:?}"
                );
            }
            assert!(clipped_text(&shapes).is_empty());
        }
    }

    #[test]
    fn settings_modal_card_fits_narrow_viewport() {
        let shapes = paint(480.0, 640.0, ThemeSetting::Light, |ui| {
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let _ = show(ui.ctx(), &mut open, &mut prefs, &mut tint);
        });
        let cards = rects_with_radius(&shapes, 8);
        assert!(!cards.is_empty());
        assert!(cards.iter().all(|rect| rect.width() <= 480.0));
    }

    #[test]
    fn clicking_quiet_mode_flips_the_saved_default_and_marks_dirty() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0));
        let mut open = true;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut output = SettingsModalOutput::default();
        let mut full = None;
        for _ in 0..4 {
            full = Some(ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    output = show(ui.ctx(), &mut open, &mut prefs, &mut tint);
                },
            ));
        }
        let full = full.expect("two warm-up frames");
        let mut boxes: Vec<egui::Rect> = rects_with_radius(&full.shapes, 4)
            .into_iter()
            .filter(|rect| rect.width() == 16.0 && rect.height() == 16.0)
            .collect();
        boxes.sort_by(|a, b| a.top().total_cmp(&b.top()));
        boxes.dedup_by(|a, b| (a.top() - b.top()).abs() < 0.5);
        let pos = boxes
            .first()
            .map(|rect| rect.center())
            .expect("the Quiet mode checkbox paints");
        let click = |pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut dirty_any = false;
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![click(true)],
            vec![click(false)],
            vec![],
        ] {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    output = show(ui.ctx(), &mut open, &mut prefs, &mut tint);
                },
            );
            dirty_any |= output.dirty;
        }
        assert!(dirty_any);
        assert!(!prefs.quiet);
        assert!(!output.preferences.quiet);
        assert!(open);
    }

    #[test]
    fn escape_closes_the_settings_modal() {
        let ctx = Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0));
        let mut open = true;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = show(ui.ctx(), &mut open, &mut prefs, &mut tint);
            },
        );
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                let _ = show(ui.ctx(), &mut open, &mut prefs, &mut tint);
            },
        );
        assert!(!open);
    }
}
