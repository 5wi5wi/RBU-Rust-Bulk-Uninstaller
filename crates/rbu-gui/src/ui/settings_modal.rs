//! Dedicated Settings modal (Phase 1): the four persisted uninstall defaults
//! moved out of the Tools popup, plus the opt-in classic BCU row tint.

use std::path::PathBuf;

use egui::{Align, Context, Id, Label, Layout, RichText, Sense, Ui};

use crate::state::wizard::WizardPreferences;
use crate::theme;
use crate::ui::{fluent_checkbox, modal, primary_button, secondary_button, section_title};

pub const SETTINGS_MODAL_ID: &str = "rbu.settings.modal";
pub const SETTINGS_MODAL_WIDTH: f32 = 440.0;

/// Values produced by one Settings modal frame. `dirty` is true when any
/// preference or the classic tint changed; the caller persists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsModalOutput {
    pub dirty: bool,
    pub preferences: WizardPreferences,
    pub classic_bcu_row_tint: bool,
    /// "Add folder…" was clicked; the app asks the worker to open the native
    /// folder picker.
    pub add_folder: bool,
    /// A folder row's Remove button was clicked; `portable_folders` was updated.
    pub folders_changed: bool,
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
    portable_folders: &mut Vec<PathBuf>,
    add_folder_pending: bool,
) -> SettingsModalOutput {
    if !*open {
        return SettingsModalOutput {
            dirty: false,
            preferences: *preferences,
            classic_bcu_row_tint: *classic_bcu_row_tint,
            add_folder: false,
            folders_changed: false,
        };
    }
    let mut prefs = *preferences;
    let mut tint = *classic_bcu_row_tint;
    let mut dirty = false;
    let mut add_folder = false;
    let mut folders_changed = false;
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

            ui.add_space(12.0);
            section_title(ui, "Portable app folders");
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Extra folders scanned for portable apps. Removing a folder never deletes its files.",
                )
                .size(11.0)
                .color(tokens.text_faint),
            );
            ui.add_space(4.0);
            if portable_folders.is_empty() {
                ui.label(
                    RichText::new("No custom portable folders yet.")
                        .size(11.5)
                        .color(tokens.text_muted),
                );
            } else {
                let mut remove_index = None;
                for (index, folder) in portable_folders.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::ui::ghost_button(ui, "Remove").clicked() {
                                remove_index = Some(index);
                            }
                            let path = folder.display().to_string();
                            ui.add(
                                Label::new(RichText::new(&path).size(11.5).color(tokens.text))
                                    .truncate(),
                            )
                            .on_hover_text(path);
                        });
                    });
                }
                if let Some(index) = remove_index {
                    if index < portable_folders.len() {
                        portable_folders.remove(index);
                        folders_changed = true;
                    }
                }
            }
            ui.add_space(4.0);
            let add = ui
                .add_enabled_ui(!add_folder_pending, |ui| {
                    secondary_button(ui, "Add folder…")
                })
                .inner;
            let add = if add_folder_pending {
                add.on_disabled_hover_text("Choose a folder in the Windows dialog…")
            } else {
                add.on_hover_text("Choose a folder to scan for portable apps")
            };
            if add.clicked() {
                add_folder = true;
            }
            if add_folder_pending {
                ui.label(
                    RichText::new("Folder picker is open…")
                        .size(11.0)
                        .color(tokens.text_muted),
                );
            }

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
        add_folder,
        folders_changed,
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
        let mut folders = Vec::new();
        let out = show(&ctx, &mut open, &mut prefs, &mut tint, &mut folders, false);
        assert!(!out.dirty);
        assert_eq!(out.preferences, prefs);
        assert!(!out.classic_bcu_row_tint);
        assert!(!out.add_folder);
        assert!(!out.folders_changed);
    }

    #[test]
    fn settings_modal_paints_sections_and_toggles_in_both_themes() {
        for theme_setting in THEMES {
            let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                let mut open = true;
                let mut prefs = WizardPreferences::default();
                let mut tint = false;
                let mut folders = Vec::new();
                let _ = show(
                    ui.ctx(),
                    &mut open,
                    &mut prefs,
                    &mut tint,
                    &mut folders,
                    false,
                );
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
                "Portable app folders",
                "No custom portable folders yet.",
                "Add folder…",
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
    fn portable_folders_render_with_remove_and_picker_state() {
        let shapes = paint(960.0, 720.0, ThemeSetting::Light, |ui| {
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut folders = vec![PathBuf::from(r"D:\Portable")];
            let _ = show(
                ui.ctx(),
                &mut open,
                &mut prefs,
                &mut tint,
                &mut folders,
                true,
            );
        });
        let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
        for expected in [
            "Portable app folders",
            r"D:\Portable",
            "Remove",
            "Add folder…",
            "Folder picker is open…",
        ] {
            assert!(
                labels.iter().any(|label| label == expected),
                "missing portable folder UI {expected:?}"
            );
        }
    }

    #[test]
    fn settings_modal_card_fits_narrow_viewport() {
        let shapes = paint(480.0, 640.0, ThemeSetting::Light, |ui| {
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut folders = Vec::new();
            let _ = show(
                ui.ctx(),
                &mut open,
                &mut prefs,
                &mut tint,
                &mut folders,
                false,
            );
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
        let mut folders = Vec::new();
        let mut output = SettingsModalOutput::default();
        let mut full = None;
        for _ in 0..4 {
            full = Some(ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    output = show(
                        ui.ctx(),
                        &mut open,
                        &mut prefs,
                        &mut tint,
                        &mut folders,
                        false,
                    );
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
                    output = show(
                        ui.ctx(),
                        &mut open,
                        &mut prefs,
                        &mut tint,
                        &mut folders,
                        false,
                    );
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
        let mut folders = Vec::new();
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = show(
                    ui.ctx(),
                    &mut open,
                    &mut prefs,
                    &mut tint,
                    &mut folders,
                    false,
                );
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
                let _ = show(
                    ui.ctx(),
                    &mut open,
                    &mut prefs,
                    &mut tint,
                    &mut folders,
                    false,
                );
            },
        );
        assert!(!open);
    }
}
