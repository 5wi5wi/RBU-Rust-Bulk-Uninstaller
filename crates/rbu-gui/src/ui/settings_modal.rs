//! Dedicated Settings modal (Phase 1): the four persisted uninstall defaults
//! moved out of the Tools popup, plus the opt-in classic BCU row tint.

use std::path::PathBuf;

use egui::{Align, Context, Id, Label, Layout, RichText, Sense, TextEdit, Ui};

use crate::state::settings::SearchEngine;
use crate::state::wizard::WizardPreferences;
use crate::theme;
use crate::ui::{fluent_checkbox, modal, primary_button, secondary_button, section_title};

pub const SETTINGS_MODAL_ID: &str = "rbu.settings.modal";
pub const SETTINGS_MODAL_WIDTH: f32 = 600.0;

/// Values produced by one Settings modal frame. `dirty` is true when any
/// preference or the classic tint changed; the caller persists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsModalOutput {
    pub dirty: bool,
    pub preferences: WizardPreferences,
    pub classic_bcu_row_tint: bool,
    pub search_engine: SearchEngine,
    pub parallel_non_msi: usize,
    pub pre_uninstall_command: String,
    pub post_uninstall_command: String,
    pub flash_taskbar: bool,
    pub completion_chime: bool,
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

struct SettingsDraft {
    preferences: WizardPreferences,
    classic_bcu_row_tint: bool,
    search_engine: SearchEngine,
    parallel_non_msi: usize,
    pre_uninstall_command: String,
    post_uninstall_command: String,
    flash_taskbar: bool,
    completion_chime: bool,
}

fn hook_warning(ui: &mut Ui, label: &str, command: &str, tokens: &crate::theme::Tokens) {
    let raw = Some(command.trim()).filter(|value| !value.is_empty());
    if let Err(error) = rbu_core::validate_hook(raw, &rbu_core::RealFileSystem) {
        ui.label(
            RichText::new(format!("{label}: {error}"))
                .size(11.0)
                .color(tokens.warning),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn show_left_column(
    ui: &mut Ui,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    portable_folders: &mut Vec<PathBuf>,
    add_folder_pending: bool,
    add_folder: &mut bool,
    folders_changed: &mut bool,
    tokens: &crate::theme::Tokens,
) {
    section_title(ui, "Uninstall defaults");
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.preferences.quiet,
        "Quiet mode",
        "New uninstall runs start with this choice; the wizard's Options step changes it per run",
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.preferences.kill_locking,
        "Automatically end locking processes",
        "New uninstall runs start with this choice; the wizard's Options step changes it per run",
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.preferences.restore_point,
        "Create restore point",
        "New uninstall runs start with this choice; the wizard's Safety step changes it per run",
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.preferences.backup_registry,
        "Back up registry leftovers before cleanup",
        "New uninstall runs start with this choice; the wizard's Safety step changes it per run",
    ) {
        *dirty = true;
    }

    ui.add_space(12.0);
    section_title(ui, "Appearance");
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.classic_bcu_row_tint,
        "Classic BCU row tinting",
        "Tint whole rows by status instead of only the left rail; off keeps the calm default.",
    ) {
        *dirty = true;
    }
    ui.label(
        RichText::new(
            "Tint whole rows by status instead of only the left rail; off keeps the calm default.",
        )
        .size(11.0)
        .color(tokens.text_faint),
    );

    ui.add_space(12.0);
    ui.label(
        RichText::new("Web search engine")
            .size(12.0)
            .color(tokens.text),
    );
    ui.add_space(2.0);
    egui::ComboBox::from_id_salt("settings-web-search-engine")
        .selected_text(draft.search_engine.label())
        .width(ui.available_width().clamp(140.0, 240.0))
        .show_ui(ui, |ui| {
            for engine in SearchEngine::ALL {
                if ui
                    .selectable_label(draft.search_engine == engine, engine.label())
                    .clicked()
                {
                    if draft.search_engine != engine {
                        draft.search_engine = engine;
                        *dirty = true;
                    }
                    ui.close();
                }
            }
        });
    ui.label(
        RichText::new(
            "Auto uses your default browser's own search, with a Google fallback. Explicit engines open their encoded search URL.",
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
                        Label::new(RichText::new(&path).size(11.5).color(tokens.text)).truncate(),
                    )
                    .on_hover_text(path);
                });
            });
        }
        if let Some(index) = remove_index {
            if index < portable_folders.len() {
                portable_folders.remove(index);
                *folders_changed = true;
            }
        }
    }
    ui.add_space(4.0);
    let add = ui
        .add_enabled_ui(!add_folder_pending, |ui| {
            ui.horizontal(|ui| secondary_button(ui, "Add folder…"))
                .inner
        })
        .inner;
    let add = if add_folder_pending {
        add.on_disabled_hover_text("Choose a folder in the Windows dialog…")
    } else {
        add.on_hover_text("Choose a folder to scan for portable apps")
    };
    if add.clicked() {
        *add_folder = true;
    }
    if add_folder_pending {
        ui.label(
            RichText::new("Folder picker is open…")
                .size(11.0)
                .color(tokens.text_muted),
        );
    }
}

fn show_right_column(
    ui: &mut Ui,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    tokens: &crate::theme::Tokens,
) {
    section_title(ui, "Uninstall execution");
    ui.add_space(4.0);
    ui.label(RichText::new("Parallel non-MSI uninstallers").size(12.0));
    ui.add_space(2.0);
    if let Some(picked) = crate::ui::segmented_toggle(
        ui,
        draft.parallel_non_msi,
        &[
            (1, "1", "One uninstaller at a time"),
            (2, "2", "Two non-MSI uninstallers in parallel"),
            (3, "3", "Three non-MSI uninstallers in parallel"),
            (4, "4", "Four non-MSI uninstallers in parallel"),
        ],
    ) {
        if picked != draft.parallel_non_msi {
            draft.parallel_non_msi = picked;
            *dirty = true;
        }
    }
    ui.label(
        RichText::new("MSI installers always run one at a time.")
            .size(11.0)
            .color(tokens.text_faint),
    );

    ui.add_space(12.0);
    section_title(ui, "Uninstall hooks");
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Runs only when you configure a command; executed directly without a shell. Env: RBU_APP_ID, RBU_APP_NAME, RBU_PHASE.",
        )
        .size(11.0)
        .color(tokens.text_faint),
    );
    ui.add_space(4.0);
    ui.label(RichText::new("Pre-uninstall command").size(12.0));
    let pre = ui.add(
        TextEdit::singleline(&mut draft.pre_uninstall_command)
            .desired_width(ui.available_width())
            .hint_text("powershell.exe -File before.ps1"),
    );
    if pre.changed() {
        *dirty = true;
    }
    hook_warning(
        ui,
        "Pre-uninstall command",
        &draft.pre_uninstall_command,
        tokens,
    );
    ui.add_space(6.0);
    ui.label(RichText::new("Post-uninstall command").size(12.0));
    let post = ui.add(
        TextEdit::singleline(&mut draft.post_uninstall_command)
            .desired_width(ui.available_width())
            .hint_text("powershell.exe -File after.ps1"),
    );
    if post.changed() {
        *dirty = true;
    }
    hook_warning(
        ui,
        "Post-uninstall command",
        &draft.post_uninstall_command,
        tokens,
    );

    ui.add_space(12.0);
    section_title(ui, "Completion alerts");
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.flash_taskbar,
        "Flash taskbar when finished",
        "Flashes the RBU taskbar button once when a non-dry-run queue finishes.",
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.completion_chime,
        "Play completion chime",
        "Plays the Windows notification sound once when a non-dry-run queue finishes.",
    ) {
        *dirty = true;
    }
    ui.label(
        RichText::new("Triggered once when a non-dry-run uninstall queue finishes.")
            .size(11.0)
            .color(tokens.text_faint),
    );
}

/// Renders the Settings modal while `*open` is true. Esc/backdrop/Done closes it.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &Context,
    open: &mut bool,
    preferences: &mut WizardPreferences,
    classic_bcu_row_tint: &mut bool,
    search_engine: &mut SearchEngine,
    portable_folders: &mut Vec<PathBuf>,
    add_folder_pending: bool,
    parallel_non_msi: &mut usize,
    pre_uninstall_command: &mut String,
    post_uninstall_command: &mut String,
    flash_taskbar: &mut bool,
    completion_chime: &mut bool,
) -> SettingsModalOutput {
    if !*open {
        return SettingsModalOutput {
            dirty: false,
            preferences: *preferences,
            classic_bcu_row_tint: *classic_bcu_row_tint,
            search_engine: *search_engine,
            parallel_non_msi: *parallel_non_msi,
            pre_uninstall_command: pre_uninstall_command.clone(),
            post_uninstall_command: post_uninstall_command.clone(),
            flash_taskbar: *flash_taskbar,
            completion_chime: *completion_chime,
            add_folder: false,
            folders_changed: false,
        };
    }
    let mut draft = SettingsDraft {
        preferences: *preferences,
        classic_bcu_row_tint: *classic_bcu_row_tint,
        search_engine: *search_engine,
        parallel_non_msi: (*parallel_non_msi).clamp(1, 4),
        pre_uninstall_command: pre_uninstall_command.clone(),
        post_uninstall_command: post_uninstall_command.clone(),
        flash_taskbar: *flash_taskbar,
        completion_chime: *completion_chime,
    };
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
            let tokens = *theme::tokens(ui);
            let wide = ui.available_width() >= 500.0;
            if wide {
                ui.columns(2, |columns| {
                    show_left_column(
                        &mut columns[0],
                        &mut draft,
                        &mut dirty,
                        portable_folders,
                        add_folder_pending,
                        &mut add_folder,
                        &mut folders_changed,
                        &tokens,
                    );
                    show_right_column(&mut columns[1], &mut draft, &mut dirty, &tokens);
                });
            } else {
                let max_height = (ctx.content_rect().height() - 190.0).clamp(200.0, 560.0);
                egui::ScrollArea::vertical()
                    .max_height(max_height)
                    .show(ui, |ui| {
                        show_left_column(
                            ui,
                            &mut draft,
                            &mut dirty,
                            portable_folders,
                            add_folder_pending,
                            &mut add_folder,
                            &mut folders_changed,
                            &tokens,
                        );
                        ui.add_space(12.0);
                        show_right_column(ui, &mut draft, &mut dirty, &tokens);
                    });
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
        *preferences = draft.preferences;
        *classic_bcu_row_tint = draft.classic_bcu_row_tint;
        *search_engine = draft.search_engine;
        *parallel_non_msi = draft.parallel_non_msi;
        *pre_uninstall_command = draft.pre_uninstall_command.clone();
        *post_uninstall_command = draft.post_uninstall_command.clone();
        *flash_taskbar = draft.flash_taskbar;
        *completion_chime = draft.completion_chime;
    }
    if close_requested || close_clicked {
        *open = false;
    }
    SettingsModalOutput {
        dirty,
        preferences: *preferences,
        classic_bcu_row_tint: *classic_bcu_row_tint,
        search_engine: *search_engine,
        parallel_non_msi: *parallel_non_msi,
        pre_uninstall_command: pre_uninstall_command.clone(),
        post_uninstall_command: post_uninstall_command.clone(),
        flash_taskbar: *flash_taskbar,
        completion_chime: *completion_chime,
        add_folder,
        folders_changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{clipped_text, paint, rects_with_radius, texts, THEMES};

    fn show_modal(
        ctx: &Context,
        open: &mut bool,
        prefs: &mut WizardPreferences,
        tint: &mut bool,
        folders: &mut Vec<PathBuf>,
        add_folder_pending: bool,
    ) -> SettingsModalOutput {
        let mut parallel = 1;
        let mut engine = SearchEngine::default();
        let mut pre = String::new();
        let mut post = String::new();
        let mut flash = true;
        let mut chime = false;
        show(
            ctx,
            open,
            prefs,
            tint,
            &mut engine,
            folders,
            add_folder_pending,
            &mut parallel,
            &mut pre,
            &mut post,
            &mut flash,
            &mut chime,
        )
    }

    #[test]
    fn closed_modal_is_inert_and_returns_current_values() {
        let ctx = Context::default();
        let mut open = false;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut folders = Vec::new();
        let out = show_modal(&ctx, &mut open, &mut prefs, &mut tint, &mut folders, false);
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
                let _ = show_modal(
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
    fn add_folder_button_is_a_compact_secondary_action() {
        for theme_setting in THEMES {
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                let mut open = true;
                let mut prefs = WizardPreferences::default();
                let mut tint = false;
                let mut folders = Vec::new();
                let _ = show_modal(
                    ui.ctx(),
                    &mut open,
                    &mut prefs,
                    &mut tint,
                    &mut folders,
                    false,
                );
            });
            let label = texts(&shapes)
                .into_iter()
                .find(|(text, _)| text == "Add folder…")
                .map(|(_, rect)| rect)
                .expect("Add folder label was painted");
            let button = shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.corner_radius.nw == 6
                            && rect.fill == tokens.surface
                            && rect.stroke.color == tokens.control_border
                            && (rect.stroke.width - 1.0).abs() < f32::EPSILON
                            && rect.rect.contains(label.center()) =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    panic!("{theme_setting:?}: Add folder painted no secondary button")
                });
            assert!(
                button.width() <= label.width() + 40.0 && button.width() < 220.0,
                "{theme_setting:?}: Add folder button stretched to {}px (label {}px)",
                button.width(),
                label.width()
            );
        }
    }

    #[test]
    fn portable_folders_render_with_remove_and_picker_state() {
        let shapes = paint(960.0, 720.0, ThemeSetting::Light, |ui| {
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut folders = vec![PathBuf::from(r"D:\Portable")];
            let _ = show_modal(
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
            let _ = show_modal(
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
                    output = show_modal(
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
                    output = show_modal(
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
                let _ = show_modal(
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
                let _ = show_modal(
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

    #[test]
    fn phase4_controls_and_hook_validation_render_in_both_themes() {
        for theme in THEMES {
            let shapes = paint(960.0, 720.0, theme, |ui| {
                let mut open = true;
                let mut prefs = WizardPreferences::default();
                let mut tint = false;
                let mut engine = SearchEngine::default();
                let mut folders = Vec::new();
                let mut parallel = 3usize;
                let mut pre = "powershell.exe\ncalc.exe".to_string();
                let mut post = "powershell.exe -File after.ps1".to_string();
                let mut flash = true;
                let mut chime = true;
                let _ = show(
                    ui.ctx(),
                    &mut open,
                    &mut prefs,
                    &mut tint,
                    &mut engine,
                    &mut folders,
                    false,
                    &mut parallel,
                    &mut pre,
                    &mut post,
                    &mut flash,
                    &mut chime,
                );
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            for expected in [
                "Uninstall execution",
                "Parallel non-MSI uninstallers",
                "MSI installers always run one at a time.",
                "Uninstall hooks",
                "Pre-uninstall command",
                "Post-uninstall command",
                "Completion alerts",
                "Flash taskbar when finished",
                "Play completion chime",
            ] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "{theme:?}: missing {expected:?}"
                );
            }
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("Pre-uninstall command:")),
                "{theme:?}: invalid pre-hook must show inline warning"
            );
            assert!(clipped_text(&shapes).is_empty());
        }
    }

    #[test]
    fn web_search_engine_dropdown_renders_in_both_themes_and_modal_fits_640x400() {
        for theme in THEMES {
            let shapes = paint(960.0, 720.0, theme, |ui| {
                let mut open = true;
                let mut prefs = WizardPreferences::default();
                let mut tint = false;
                let mut folders = Vec::new();
                let _ = show_modal(
                    ui.ctx(),
                    &mut open,
                    &mut prefs,
                    &mut tint,
                    &mut folders,
                    false,
                );
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            assert!(
                labels.iter().any(|label| label == "Web search engine"),
                "{theme:?}: missing Web search engine label"
            );
            assert!(
                labels.iter().any(|label| label == "Default browser (auto)"),
                "{theme:?}: missing default engine selection: {labels:?}"
            );
            assert!(clipped_text(&shapes).is_empty());
        }

        let shapes = paint(640.0, 400.0, ThemeSetting::Light, |ui| {
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut folders = Vec::new();
            let _ = show_modal(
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
        assert!(cards.iter().all(|rect| rect.width() <= 640.0));
        let bounds = shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .fold(egui::Rect::NOTHING, |acc, rect| acc.union(rect));
        assert!(
            bounds.right() <= 640.5,
            "settings modal overflowed 640x400: {bounds:?}"
        );
    }
}
