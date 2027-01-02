use std::collections::BTreeSet;
use std::sync::mpsc::Sender;

use egui::{Align, Key, Layout, Margin, Modifiers, RichText, ScrollArea, Ui};
use rbu_core::{
    AppEntry, AppSource, CleanupStatus, JunkScanDepth, QueueControl, QueueItemStatus, QueueResult,
};

use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::view_model::{format_size, installer_label, quiet_label};
use crate::state::wizard::{is_machine_wide, is_risky, WizardOptions, WizardState, WizardStep};
use crate::theme;
use crate::ui::{
    badge, cleanup_status_label, cleanup_status_tone, danger_button, fluent_checkbox,
    fluent_checkbox_row, ghost_button, notice, primary_button, secondary_button, section_title,
    status_label, status_tone, Tone,
};
use crate::worker::GuiCommand;

mod consent;
mod done;
mod leftovers;
mod options;
mod review;
mod running;

const STEPS: [(WizardStep, TextKey); 4] = [
    (WizardStep::Review, TextKey::WizardStepReview),
    (WizardStep::Options, TextKey::WizardStepOptions),
    (WizardStep::Running, TextKey::WizardStepProgress),
    (WizardStep::Leftovers, TextKey::WizardStepLeftovers),
];

fn junk_kind_label(kind: rbu_core::JunkKind, lang: UiLanguage) -> &'static str {
    use rbu_core::JunkKind::*;
    i18n::raw_t(
        lang,
        match kind {
            InstallDirectory => TextKey::JunkKindInstallDirectory,
            PublisherDirectory => TextKey::JunkKindPublisherFolder,
            AppDataDirectory => TextKey::JunkKindApplicationData,
            StartMenuShortcut => TextKey::JunkKindStartMenuShortcut,
            DesktopShortcut => TextKey::JunkKindDesktopShortcut,
            UninstallRegistryKey => TextKey::JunkKindUninstallRegistryKey,
            AppRegistryKey => TextKey::JunkKindApplicationRegistryKey,
            EmptyRegistryKey => TextKey::JunkKindEmptyRegistryKey,
            RegisteredApplication => TextKey::JunkKindStaleRegistryValue,
            TaskFolder => TextKey::JunkKindEmptyTaskSchedulerFolder,
            ScheduledTask => TextKey::JunkKindScheduledTask,
            Service => TextKey::JunkKindWindowsService,
            CommonFilesDirectory => TextKey::JunkKindCommonFilesFolder,
            StartMenuFolder => TextKey::JunkKindStartMenuFolder,
            DesktopFolder => TextKey::JunkKindDesktopFolder,
            QuickLaunchFolder => TextKey::JunkKindQuickLaunchFolder,
            SendToFolder => TextKey::JunkKindSendToFolder,
            QuickLaunchShortcut => TextKey::JunkKindQuickLaunchShortcut,
            SendToShortcut => TextKey::JunkKindSendToShortcut,
            GameDataDirectory => TextKey::JunkKindSavedGameData,
        },
    )
}

pub(crate) const WIZARD_MAX_WIDTH: f32 = 760.0;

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

fn header_summary(apps: &[AppEntry], lang: UiLanguage) -> String {
    let count = apps.len();
    let known_size: u64 = apps.iter().filter_map(|app| app.footprint_bytes()).sum();
    let noun = i18n::noun(lang, count, i18n::NounKind::App);
    if known_size == 0 {
        i18n::fill(
            lang,
            TextKey::WizardText,
            &[("count", &count.to_string()), ("noun", noun)],
        )
    } else {
        i18n::fill(
            lang,
            TextKey::WizardText2,
            &[
                ("count", &count.to_string()),
                ("noun", noun),
                ("0", &format_size(Some(known_size))),
            ],
        )
    }
}

type IconResources<'a> = (
    &'a mut crate::worker::icons::IconCache,
    &'a Sender<crate::worker::icons::IconRequest>,
);

pub fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    dead: &BTreeSet<String>,
    lang: UiLanguage,
) -> WizardOutput {
    show_with_icons(ui, wizard, commands, elevated, dead, None, lang)
}

pub(crate) fn show_with_icons(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
    dead: &BTreeSet<String>,
    icons: Option<IconResources<'_>>,
    lang: UiLanguage,
) -> WizardOutput {
    let available = ui.available_rect_before_wrap();
    let width = available.width().min(WIZARD_MAX_WIDTH);
    let inset = ((available.height() - 540.0) * 0.12).clamp(0.0, 64.0);
    let mut bounds = available;
    bounds.min.y += inset;
    bounds.min.x = available.center().x - width * 0.5;
    bounds.max.x = bounds.min.x + width;
    let mut column = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bounds)
            .layout(Layout::top_down(Align::Min)),
    );
    let ui = &mut column;
    let tokens = *theme::tokens(ui);
    if wizard.step == WizardStep::Done
        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
    {
        wizard.close();
    }
    ui.set_width(width);
    ui.horizontal(|ui| {
        let title = if wizard.startup_review.is_some() {
            i18n::t(lang, TextKey::WizardStartupLeftovers)
        } else if wizard.finder_name.is_some() {
            i18n::t(lang, TextKey::CommonFindLeftovers)
        } else if wizard.is_force() {
            i18n::t(lang, TextKey::CommonForceUninstall)
        } else if wizard.apps.len() == 1 {
            i18n::t(lang, TextKey::WizardUninstallApp)
        } else {
            i18n::t(lang, TextKey::WizardBulkUninstall)
        };
        ui.label(theme::semibold(title, theme::TYPE_TITLE));
        ui.add_space(8.0);
        ui.label(
            RichText::new(wizard.startup_review.clone().unwrap_or_else(|| {
                wizard
                    .finder_name
                    .as_ref()
                    .map(|_| i18n::t(lang, TextKey::WizardFilesAndWindowsRegistrations).to_owned())
                    .unwrap_or_else(|| header_summary(&wizard.apps, lang))
            }))
            .size(11.0)
            .color(tokens.text_muted),
        );
    });
    if let Some(error) = &wizard.error {
        ui.add_space(6.0);
        notice(ui, Tone::Danger, error);
    }
    ui.add_space(10.0);
    if wizard.finder_name.is_none() && wizard.startup_review.is_none() {
        step_indicator(ui, wizard.step, lang);
    }
    ui.add_space(12.0);

    let mut output = WizardOutput {
        restart: false,
        remove_dead: Vec::new(),
        saved_options: None,
    };
    // Only the editable controls can change here. Avoid cloning hook strings
    // and the per-application quiet overrides on every frame.
    let controls = |o: &crate::state::wizard::WizardOptions| {
        (
            o.mode,
            o.quiet,
            o.kill_locking,
            o.restore_point,
            o.backup_registry,
            o.junk_scan_depth,
            o.parallel_non_msi,
            o.quarantine_leftovers,
        )
    };
    let options = controls(&wizard.options);
    let step = wizard.step;
    let setup = matches!(step, WizardStep::Review | WizardStep::Options);
    let review_leftovers =
        step == WizardStep::Leftovers && !wizard.leftover_scanning && !wizard.leftovers.is_empty();
    if review_leftovers {
        leftovers::toolbar(ui, wizard, lang);
    }
    let review_leftovers = review_leftovers && !wizard.leftovers.is_empty();
    let generation = if review_leftovers {
        wizard.tree_generation
    } else {
        0
    };
    let reserve = if setup || review_leftovers { 48.0 } else { 0.0 };
    ScrollArea::vertical()
        .id_salt(("uninstall-body", step as u8, generation))
        .auto_shrink([false, true])
        .max_height((ui.available_height() - reserve).max(48.0))
        .show(ui, |ui| match step {
            WizardStep::Review => {
                if wizard.is_force() && !wizard.apps.is_empty() && wizard.force_request.is_none() {
                    use std::sync::atomic::{AtomicU64, Ordering};
                    static NEXT: AtomicU64 = AtomicU64::new(1);
                    let request = NEXT.fetch_add(1, Ordering::Relaxed);
                    wizard.force_request = Some(request);
                    if commands
                        .send(GuiCommand::ReviewForce {
                            request,
                            apps: wizard.apps.clone(),
                        })
                        .is_err()
                    {
                        wizard.force_review = Some(Err(i18n::t(
                            lang,
                            TextKey::ActionsTheEngineWorkerIsNotRunning2,
                        )
                        .into()));
                    }
                }
                output.restart = review::show(
                    ui,
                    wizard,
                    elevated,
                    dead,
                    &mut output.remove_dead,
                    icons,
                    lang,
                )
            }
            WizardStep::Options => output.restart = options::show(ui, wizard, elevated, lang),
            WizardStep::Running => {
                output.remove_dead =
                    running::show(ui, wizard, commands, dead, lang).unwrap_or_default()
            }
            WizardStep::Leftovers => leftovers::show(ui, wizard, commands, elevated, lang),
            WizardStep::Done => {
                output.remove_dead =
                    done::show(ui, wizard, commands, elevated, dead, lang).unwrap_or_default()
            }
        });
    if review_leftovers {
        leftovers::actions(ui, wizard, commands, elevated, lang);
    }
    if setup {
        ui.add_space(8.0);
        ui.push_id(("wizard-actions", step as u8), |ui| {
            action_row(ui, |ui| {
                if step == WizardStep::Review {
                    review::actions(ui, wizard, lang);
                } else {
                    options::actions(ui, wizard, commands, lang);
                }
            })
        });
    }
    if controls(&wizard.options) != options {
        output.saved_options = Some(wizard.options.clone());
    }

    consent::show(ui.ctx(), wizard, commands, lang);
    output
}

fn record_advance(ui: &Ui, button: &egui::Response) {
    button.surrender_focus();
    let until = ui.input(|i| i.time) + rbu_win32::double_click_interval().as_secs_f64().max(0.5);
    ui.data_mut(|d| d.insert_temp(egui::Id::new("rbu.wizard-advance"), (button.rect, until)));
}

fn deliberate_click(ui: &Ui, button: &egui::Response) -> bool {
    if !button.clicked() || button.double_clicked() || button.triple_clicked() {
        return false;
    }
    if button.clicked_by(egui::PointerButton::Primary) {
        let previous =
            ui.data(|d| d.get_temp::<(egui::Rect, f64)>(egui::Id::new("rbu.wizard-advance")));
        if let Some((rect, until)) = previous {
            return ui.input(|i| i.time) > until
                || !button
                    .interact_pointer_pos()
                    .is_some_and(|p| rect.expand(5.0).contains(p));
        }
    }
    !ui.input(|i| {
        i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    repeat: true,
                    ..
                }
            )
        })
    })
}

fn action_row(ui: &mut Ui, actions: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 28.0),
        Layout::right_to_left(Align::Center),
        actions,
    );
}

fn step_indicator(ui: &mut Ui, step: WizardStep, lang: UiLanguage) {
    let tokens = *theme::tokens(ui);
    let label_width: f32 = STEPS
        .iter()
        .map(|(_, key)| {
            ui.painter()
                .layout_no_wrap(
                    i18n::t(lang, *key).into(),
                    egui::FontId::proportional(12.0),
                    tokens.text,
                )
                .size()
                .x
        })
        .sum();
    let badge_width = if step == WizardStep::Done { 96.0 } else { 0.0 };
    let fixed = label_width + 4.0 * 20.0 + 10.0 * ui.spacing().item_spacing.x + badge_width;
    let connector = ((ui.available_width() - fixed - 3.0) / 3.0).max(10.0);
    if ui.available_width() < 445.0 && step != WizardStep::Done {
        if let Some(i) = STEPS.iter().position(|(s, _)| *s == step) {
            ui.label(theme::semibold(
                i18n::fill(
                    lang,
                    TextKey::WizardStepOf4,
                    &[
                        ("0", &(i + 1).to_string()),
                        ("1", i18n::raw_t(lang, STEPS[i].1)),
                    ],
                ),
                12.0,
            ));
        }
        return;
    }
    ui.horizontal(|ui| {
        for (index, (candidate, key)) in STEPS.iter().enumerate() {
            let state = step_state(step, *candidate);
            let label = i18n::t(lang, *key);
            let (fill, stroke, color) = match state {
                StepState::Complete => (tokens.accent_soft, tokens.accent_text, tokens.accent_text),
                StepState::Current => (tokens.accent, tokens.accent, tokens.on_accent),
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
                RichText::new(label)
                    .size(12.0)
                    .color(if state == StepState::Upcoming {
                        tokens.text_faint
                    } else {
                        tokens.text
                    }),
            );
            if index + 1 < STEPS.len() {
                let (line, _) =
                    ui.allocate_exact_size(egui::vec2(connector, 1.0), egui::Sense::hover());
                ui.painter().rect_filled(line, 0.0, tokens.border);
            }
        }
        if step == WizardStep::Done {
            ui.add_space(6.0);
            badge(
                ui,
                i18n::t(lang, TextKey::WizardComplete),
                Tone::Success,
                i18n::t(lang, TextKey::WizardBulkUninstallFinished),
            );
        }
    });
}

fn dead_action_label(count: usize, lang: UiLanguage) -> String {
    if count == 1 {
        i18n::t(lang, TextKey::TableMenuRemoveDeadRegistryEntry).to_string()
    } else {
        i18n::fill(
            lang,
            TextKey::TableMenuRemoveDeadRegistryEntries,
            &[("selected_dead", &count.to_string())],
        )
    }
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    crate::ui::card_frame(ui).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

fn elevation_notice(
    ui: &mut Ui,
    wizard: &mut WizardState,
    elevated: bool,
    lang: UiLanguage,
) -> bool {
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
        &i18n::fill(
            lang,
            TextKey::WizardSelectedAppSArePerMachineInstalls,
            &[("per_machine", &per_machine.to_string())],
        ),
    );
    ui.add_space(4.0);
    let mut restart = false;
    ui.horizontal(|ui| {
        if secondary_button(ui, i18n::t(lang, TextKey::CommonRestartAsAdmin)).clicked() {
            restart = true;
        }
        if secondary_button(ui, i18n::t(lang, TextKey::WizardUseInteractiveMode)).clicked() {
            wizard.options.quiet = false;
        }
    });
    ui.add_space(8.0);
    restart
}

#[cfg(test)]
mod tests {
    use super::{step_state, StepState, WIZARD_MAX_WIDTH};
    use crate::i18n::UiLanguage;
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

    /// Painted audit of the wizard: no text escapes the setup column, the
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
                    super::show(ui, &mut wizard, &commands, true, &dead, UiLanguage::En);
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
                        "Clean up registry leftovers",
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

    #[test]
    fn setup_uses_a_centered_column_and_a_content_height_footer() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts, THEMES};

        for theme in THEMES {
            for (width, height) in [(960.0, 520.0), (1974.0, 1060.0), (2960.0, 1696.0)] {
                let (commands, _rx) = std::sync::mpsc::channel();
                let mut wizard = WizardState::default();
                wizard.open(vec![sample_apps().remove(0)]);
                let shapes = paint(width, height, theme, |ui| {
                    ui.set_min_size(ui.available_size());
                    super::show(
                        ui,
                        &mut wizard,
                        &commands,
                        true,
                        &Default::default(),
                        UiLanguage::En,
                    );
                });
                let labels = texts(&shapes);
                let rect = |s: &str| {
                    labels
                        .iter()
                        .find(|(label, _)| label.starts_with(s))
                        .unwrap()
                        .1
                };
                assert!(
                    (rect("Uninstall app").left() - (width - WIZARD_MAX_WIDTH) / 2.0).abs() < 3.0
                );
                let next = rect("Next");
                assert!(next.right() < (width + WIZARD_MAX_WIDTH) / 2.0);
                assert!((0.0..48.0).contains(&(next.top() - rect("After uninstall").bottom())));
                assert!(rect("Remove from list").right() <= next.right());
                assert!(labels
                    .iter()
                    .any(|(s, _)| s.contains("Alpha Corp") && s.contains("1.2.3")));
                assert!(!labels.iter().any(|(s, _)| s.contains("Unknown")));
            }
        }
    }

    #[test]
    fn review_shows_local_uninstaller_candidate_and_reason() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{clipped_text, paint, texts, THEMES};
        use rbu_core::{AppSource, InstallerType, LocalUninstallerCandidate};
        use std::path::PathBuf;

        for theme in THEMES {
            for (width, height) in [(1280.0, 800.0), (960.0, 600.0)] {
                let path = PathBuf::from(r"D:\Portable\Portable Tool\unins000.exe");
                let candidate = LocalUninstallerCandidate {
                    path: path.clone(),
                    match_reason: "Matched Inno Setup pair: unins000.exe + unins000.dat".into(),
                    high_confidence: true,
                };
                let mut app = AppEntry::new("orphan:local", "Portable Tool", AppSource::Orphaned);
                app.install_location = Some(path.parent().unwrap().to_path_buf());
                app.uninstall_string = Some(format!("\"{}\"", path.display()));
                app.installer_type = InstallerType::InnoSetup;
                app.is_orphaned = true;
                app.local_uninstaller = Some(candidate.clone());
                app.local_uninstaller_candidates = vec![candidate];

                let mut wizard = WizardState::default();
                wizard.open(vec![app]);
                let (commands, _rx) = std::sync::mpsc::channel();
                let shapes = paint(width, height, theme, |ui| {
                    super::show(
                        ui,
                        &mut wizard,
                        &commands,
                        true,
                        &Default::default(),
                        UiLanguage::En,
                    );
                });
                let labels: Vec<String> =
                    texts(&shapes).into_iter().map(|(text, _)| text).collect();
                assert!(
                    labels
                        .iter()
                        .any(|label| label.contains("Local uninstaller:")),
                    "{theme:?} {width}x{height}: selected local uninstaller heading is missing"
                );
                assert!(
                    labels.iter().any(|label| label.contains("unins000.exe")),
                    "{theme:?} {width}x{height}: selected local uninstaller path is missing"
                );
                assert!(
                    labels
                        .iter()
                        .any(|label| label.contains("Matched Inno Setup pair")),
                    "{theme:?} {width}x{height}: local uninstaller reason is missing"
                );
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme:?} {width}x{height}: local uninstaller text was clipped: {:?}",
                    clipped_text(&shapes)
                );
            }
        }
    }

    #[test]
    fn enter_cannot_carry_focus_from_next_to_start() {
        use crate::state::wizard::{UninstallMode, WizardState};
        use crate::test_support::texts;
        for force in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let (commands, rx) = std::sync::mpsc::channel();
            let mut wizard = WizardState::default();
            wizard.open(sample_apps());
            if force {
                wizard.set_mode(UninstallMode::Force);
                wizard.confirm_test_review();
            }
            let frame = |wizard: &mut WizardState, events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(960.0, 530.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        super::show(
                            ui,
                            wizard,
                            &commands,
                            true,
                            &Default::default(),
                            UiLanguage::En,
                        );
                    },
                )
            };
            let key = |key, pressed, repeat| egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&mut wizard, vec![]);
            let output = frame(&mut wizard, vec![]);
            let next = texts(&output.shapes)
                .into_iter()
                .find(|(s, _)| s == "Next")
                .unwrap()
                .1
                .center();
            let mut focused = false;
            for _ in 0..16 {
                frame(&mut wizard, vec![key(egui::Key::Tab, true, false)]);
                frame(&mut wizard, vec![key(egui::Key::Tab, false, false)]);
                if ctx
                    .memory(|m| m.focused())
                    .and_then(|id| ctx.read_response(id))
                    .is_some_and(|r| r.rect.contains(next))
                {
                    focused = true;
                    break;
                }
            }
            assert!(focused, "Next must be keyboard reachable");
            let enter = egui::Key::Enter;
            frame(&mut wizard, vec![key(enter, true, false)]);
            assert_eq!(wizard.step, WizardStep::Options);
            frame(&mut wizard, vec![key(enter, false, false)]);
            frame(&mut wizard, vec![key(enter, true, false)]);
            frame(&mut wizard, vec![key(enter, true, true)]);
            assert_eq!(wizard.step, WizardStep::Options);
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn double_click_on_next_never_starts_the_run() {
        use crate::state::wizard::WizardState;
        use crate::test_support::texts;

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let (commands, rx) = std::sync::mpsc::channel();
        let mut wizard = WizardState::default();
        wizard.open(
            (0..18)
                .map(|i| {
                    let mut app = sample_apps().remove(0);
                    app.id = i.to_string();
                    app
                })
                .collect(),
        );
        let frame = |wizard: &mut WizardState, time, events| {
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 380.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    super::show(
                        ui,
                        wizard,
                        &commands,
                        true,
                        &Default::default(),
                        UiLanguage::En,
                    );
                },
            )
        };
        let button = |frame: egui::FullOutput, text: &str| {
            texts(&frame.shapes)
                .into_iter()
                .find(|(s, _)| s == text)
                .unwrap()
                .1
        };
        let click = |wizard: &mut WizardState, pos, time: f64| {
            frame(wizard, time, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    wizard,
                    time + if pressed { 0.01 } else { 0.02 },
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        };
        frame(&mut wizard, 0.0, vec![]);
        let next = button(frame(&mut wizard, 0.1, vec![]), "Next").center();
        assert!(next.y < 380.0);
        click(&mut wizard, next, 0.2);
        assert_eq!(wizard.step, WizardStep::Options);
        frame(&mut wizard, 0.23, vec![]);
        let start = button(frame(&mut wizard, 0.24, vec![]), "Start uninstall");
        assert!(start.contains(next), "{start:?} did not overlap {next:?}");
        click(&mut wizard, next, 0.26);
        assert_eq!(wizard.step, WizardStep::Options);
        assert!(rx.try_recv().is_err());
        click(&mut wizard, next, 0.62);
        assert_eq!(wizard.step, WizardStep::Options);
        assert!(rx.try_recv().is_err());
        click(&mut wizard, start.center(), 6.0);
        assert!(matches!(
            rx.try_recv(),
            Ok(crate::worker::GuiCommand::StartUninstall { .. })
        ));
    }

    /// The consent modal shows the app's display name and a live remaining
    /// seconds countdown instead of the raw app id and a static total.
    #[test]
    fn consent_modal_shows_the_display_name_and_live_countdown() {
        use crate::state::wizard::{ConsentPrompt, WizardState};
        use crate::test_support::{paint, text_color, texts, THEMES};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            wizard.open(sample_apps());
            let requested_at = Instant::now();
            wizard.consent.push_back(ConsentPrompt {
                request_id: 1,
                app_id: "alpha".into(),
                display_name: "Alpha Suite".into(),
                processes: vec![rbu_core::runner::LockingProcess {
                    kind: rbu_core::runner::LockingProcessKind::MainWindow,
                    started_at: 1,
                    name: "alpha.exe".into(),
                    pid: 4242,
                }],
                timeout_ms: 30_000,
                requested_at,
            });
            let (commands, _rx) = mpsc::channel();
            // Two seconds into the prompt the label must count down to 28.
            let now = requested_at + Duration::from_secs(2);
            let shapes = paint(1100.0, 900.0, theme_setting, |ui| {
                super::consent::show_at(ui.ctx(), &mut wizard, &commands, now, UiLanguage::En);
            });
            assert!(
                text_color(&shapes, "Processes are locking files").is_some(),
                "{theme_setting:?}: the consent modal did not paint"
            );
            assert!(
                text_color(&shapes, "End processes and continue").is_some(),
                "{theme_setting:?}: the destructive consent action is missing"
            );
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(label, _)| label).collect();
            assert!(
                labels.iter().any(|label| label
                    == "The uninstaller for Alpha Suite is waiting for 1 process(es)."),
                "{theme_setting:?}: the modal must show the display name, not the app id: {labels:?}"
            );
            assert!(
                labels
                    .iter()
                    .any(|label| label == "Consent times out in 28 seconds."),
                "{theme_setting:?}: the countdown must show live remaining time: {labels:?}"
            );
        }
    }

    #[test]
    fn cleanup_results_use_the_readable_kind_label() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts, THEMES};
        use rbu_core::{CleanupReport, CleanupResult, CleanupStatus, JunkKind};
        use std::collections::BTreeSet;

        let report = CleanupReport {
            recovery_notice: None,
            results: vec![CleanupResult {
                candidate_id: "junk:1".into(),
                kind: JunkKind::InstallDirectory,
                display: r"C:\Program Files\Demo".into(),
                status: CleanupStatus::Cleaned,
                message: "removed".into(),
            }],
            backup_directory: None,
            aborted: false,
            locked_paths: Vec::new(),
            scheduled_on_reboot_paths: Vec::new(),
            quarantine_directory: None,
        };

        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            wizard.on_cleanup(report.clone(), UiLanguage::En);
            let dead = BTreeSet::new();
            let (commands, _inbox) = std::sync::mpsc::channel();
            let shapes = paint(900.0, 700.0, theme_setting, |ui| {
                let _ = super::done::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(label, _)| label).collect();
            assert!(
                labels.iter().any(|label| label == "install directory"),
                "{theme_setting:?}: the readable kind label is missing: {labels:?}"
            );
            assert!(
                !labels.iter().any(|label| label == "InstallDirectory"),
                "{theme_setting:?}: Debug formatting leaked into the UI"
            );
        }
    }

    /// The Done screen points at Uninstall History only when the run saved a
    /// quarantine batch; a legacy run gets no misleading undo line.
    #[test]
    fn done_screen_shows_the_undo_line_only_with_a_quarantine_batch() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts, THEMES};
        use rbu_core::{
            CleanupReport, CleanupResult, CleanupStatus, InstallerType, JunkKind, QueueItemStatus,
            QueueResult,
        };
        use std::collections::BTreeSet;

        let report = |quarantine: Option<&str>| CleanupReport {
            recovery_notice: None,
            results: vec![CleanupResult {
                candidate_id: "junk:1".into(),
                kind: JunkKind::InstallDirectory,
                display: r"C:\Program Files\Demo".into(),
                status: CleanupStatus::Quarantined,
                message: "quarantined".into(),
            }],
            backup_directory: None,
            aborted: false,
            locked_paths: Vec::new(),
            scheduled_on_reboot_paths: Vec::new(),
            quarantine_directory: quarantine.map(std::path::PathBuf::from),
        };
        for theme_setting in THEMES {
            let dead = BTreeSet::new();
            let (commands, _inbox) = std::sync::mpsc::channel();
            let mut wizard = WizardState::default();
            wizard.results = vec![QueueResult {
                app_id: "demo".into(),
                display_name: "Demo".into(),
                installer_type: InstallerType::Unknown,
                status: QueueItemStatus::Succeeded,
                exit_code: None,
                attempts: 1,
                message: None,
            }];
            wizard.on_cleanup(
                report(Some(
                    r"C:\Users\Test\AppData\Local\rbu\quarantine\20261230T155021Z-0123456789abcdef",
                )),
                UiLanguage::En,
            );
            assert!(wizard.cleanup_quarantine_dir().is_some());
            let shapes = paint(900.0, 700.0, theme_setting, |ui| {
                let _ = super::done::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            assert!(
                labels
                    .iter()
                    .any(|label| label == "Undo available in Uninstall History"),
                "{theme_setting:?}: the quarantine undo line is missing: {labels:?}"
            );

            let mut legacy = WizardState::default();
            legacy.on_cleanup(report(None), UiLanguage::En);
            assert!(legacy.cleanup_quarantine_dir().is_none());
            let shapes = paint(900.0, 700.0, theme_setting, |ui| {
                let _ = super::done::show(ui, &mut legacy, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            assert!(
                !labels
                    .iter()
                    .any(|label| label == "Undo available in Uninstall History"),
                "{theme_setting:?}: a legacy run must not claim undo is available"
            );

            // Finder-only cleanups now record a synthetic History entry with
            // the batch pointer, so the Done screen must offer undo.
            let mut finder = WizardState::default();
            finder.finder_name = Some("Demo".into());
            finder.on_cleanup(
                report(Some(
                    r"C:\Users\Test\AppData\Local\rbu\quarantine\20261230T155021Z-0123456789abcdef",
                )),
                UiLanguage::En,
            );
            assert!(finder.cleanup_quarantine_dir().is_some());
            let shapes = paint(900.0, 700.0, theme_setting, |ui| {
                let _ = super::done::show(ui, &mut finder, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            assert!(
                labels
                    .iter()
                    .any(|label| label == "Undo available in Uninstall History"),
                "{theme_setting:?}: a finder-only cleanup must point at Uninstall History"
            );
            assert!(labels.iter().any(|label| label == "Quarantined"));
        }
    }

    #[test]
    fn done_screen_counts_quarantined_and_fits_at_960x600() {
        use crate::state::wizard::WizardState;
        use crate::test_support::{clipped_text, paint, texts, THEMES};
        use rbu_core::{CleanupReport, CleanupResult, CleanupStatus, JunkKind};
        use std::collections::BTreeSet;

        let result = |id: &str, status: CleanupStatus| CleanupResult {
            candidate_id: id.into(),
            kind: JunkKind::InstallDirectory,
            display: format!(r"C:\Program Files\Demo\{id}"),
            status,
            message: "done".into(),
        };
        let report = CleanupReport {
            recovery_notice: None,
            results: vec![
                result("a", CleanupStatus::Cleaned),
                result("b", CleanupStatus::Recycled),
                result("c", CleanupStatus::Quarantined),
                result("d", CleanupStatus::ScheduledOnReboot),
                result("e", CleanupStatus::Failed),
            ],
            backup_directory: None,
            aborted: false,
            locked_paths: Vec::new(),
            scheduled_on_reboot_paths: Vec::new(),
            quarantine_directory: Some(std::path::PathBuf::from(
                r"C:\Users\Test\AppData\Local\rbu\quarantine\batch-1",
            )),
        };
        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            wizard.on_cleanup(report.clone(), UiLanguage::En);
            let dead = BTreeSet::new();
            let (commands, _inbox) = std::sync::mpsc::channel();
            let shapes = paint(960.0, 600.0, theme_setting, |ui| {
                let _ = super::done::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(text, _)| text).collect();
            for expected in [
                "Deleted",
                "Recycled",
                "Quarantined",
                "Scheduled for reboot",
                "Failed",
                "Undo available in Uninstall History",
            ] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "{theme_setting:?}: missing {expected:?} in {labels:?}"
                );
            }
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: Done text is clipped: {:?}",
                clipped_text(&shapes)
            );
            for (text, rect) in texts(&shapes) {
                assert!(
                    rect.left() >= -0.5
                        && rect.right() <= 960.5
                        && rect.top() >= -0.5
                        && rect.bottom() <= 600.5,
                    "{theme_setting:?}: {text:?} paints outside 960x600: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn the_done_screen_offers_the_reboot_action_with_its_count_and_elevation() {
        use crate::state::wizard::{sample_candidate, WizardState};
        use crate::test_support::{paint, texts, THEMES};
        use rbu_core::{CleanupReport, CleanupResult, CleanupStatus, ConfidenceLevel, JunkKind};
        use std::collections::BTreeSet;

        let path = r"C:\Program Files\Demo";
        let mut candidate = sample_candidate(
            "junk:locked",
            JunkKind::InstallDirectory,
            ConfidenceLevel::Good,
            false,
            UiLanguage::En,
        );
        candidate.path = Some(path.into());

        for theme_setting in THEMES {
            let mut wizard = WizardState::default();
            wizard.on_leftovers(vec![candidate.clone()], Vec::new());
            wizard.on_cleanup(
                CleanupReport {
                    recovery_notice: None,
                    results: vec![CleanupResult {
                        candidate_id: "junk:locked".into(),
                        kind: JunkKind::InstallDirectory,
                        display: path.into(),
                        status: CleanupStatus::Failed,
                        message: "sharing violation".into(),
                    }],
                    backup_directory: None,
                    aborted: false,
                    locked_paths: vec![std::path::PathBuf::from(path)],
                    scheduled_on_reboot_paths: Vec::new(),
                    quarantine_directory: None,
                },
                UiLanguage::En,
            );

            let dead = BTreeSet::new();
            let (commands, _inbox) = std::sync::mpsc::channel();
            let shapes = paint(1200.0, 900.0, theme_setting, |ui| {
                let _ = super::done::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(label, _)| label).collect();
            assert!(
                labels
                    .iter()
                    .any(|label| label == "Schedule 1 locked file(s) for deletion on reboot"),
                "{theme_setting:?}: the opt-in action must name the exact count: {labels:?}"
            );
            assert!(
                labels.iter().any(|label| label.contains("administrator")),
                "{theme_setting:?}: the elevation requirement must be visible: {labels:?}"
            );
        }
    }

    /// The manual-review actions in both themes: services can jump to their
    /// registry key or open the Services console, and a scheduled task can be
    /// disabled unless it is machine-wide on an unelevated run.
    #[test]
    fn manual_review_actions_paint_and_gate_in_both_themes() {
        use crate::state::settings::ThemeSetting;
        use crate::state::wizard::{sample_candidate, WizardState};
        use crate::test_support::{clipped_text, paint, text_color, text_runs, THEMES};
        use rbu_core::{
            ConfidenceLevel, JunkKind, RegistryHive, RegistryKey, RegistryView, StartupScope,
        };
        use std::collections::BTreeMap;
        use std::sync::mpsc;

        fn leftovers() -> (WizardState, BTreeMap<String, StartupScope>) {
            let mut wizard = WizardState::default();
            wizard.open(sample_apps());
            wizard.start(UiLanguage::En);
            let mut task = sample_candidate(
                "task",
                JunkKind::ScheduledTask,
                ConfidenceLevel::Good,
                true,
                UiLanguage::En,
            );
            task.path = Some(std::path::PathBuf::from(
                r"C:\Windows\System32\Tasks\Vendor\Updater",
            ));
            task.display = "Vendor\\Updater".into();
            let mut service = sample_candidate(
                "service",
                JunkKind::Service,
                ConfidenceLevel::Good,
                true,
                UiLanguage::En,
            );
            service.registry_key = Some(RegistryKey::new(
                RegistryHive::Hklm,
                RegistryView::Native64,
                r"SYSTEM\CurrentControlSet\Services\AcmeSvc",
            ));
            service.display = r"SYSTEM\CurrentControlSet\Services\AcmeSvc".into();
            wizard.on_leftovers(vec![task, service], Vec::new());
            let scopes = BTreeMap::from([("task".to_string(), StartupScope::Machine)]);
            wizard.set_task_scopes(scopes.clone());
            (wizard, scopes)
        }

        for theme_setting in THEMES {
            let tokens = crate::theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let (mut wizard, _) = leftovers();
            let (commands, _rx) = mpsc::channel();
            let dead = std::collections::BTreeSet::new();
            let shapes = paint(1100.0, 900.0, theme_setting, |ui| {
                super::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
            });
            for label in [
                "Disable task",
                "Open in Regedit",
                "Open Services",
                "Manual review",
            ] {
                assert!(
                    text_color(&shapes, label).is_some(),
                    "{theme_setting:?}: {label:?} is not painted"
                );
            }
            // A machine-wide task on an unelevated run is gated, not offered:
            // its label is painted below full strength, the enabled one is not.
            let blocked = text_runs(&shapes, "Disable task");
            let enabled = text_runs(&shapes, "Open in Regedit");
            assert_eq!(blocked.len(), 1, "{theme_setting:?}: {blocked:?}");
            assert_eq!(enabled.len(), 1, "{theme_setting:?}: {enabled:?}");
            assert!(
                blocked[0].opacity < 0.999 || blocked[0].color != tokens.text,
                "{theme_setting:?}: the blocked action must read as disabled, got {:?}",
                blocked[0]
            );
            assert!(
                enabled[0].is_exactly(tokens.text),
                "{theme_setting:?}: the Regedit action must stay enabled, got {:?}",
                enabled[0]
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: manual-review rows are clipped: {:?}",
                clipped_text(&shapes)
            );
        }

        // Elevated, the same row offers the action.
        let (mut wizard, _) = leftovers();
        let (commands, _rx) = mpsc::channel();
        let dead = std::collections::BTreeSet::new();
        let shapes = paint(1100.0, 900.0, ThemeSetting::Light, |ui| {
            super::show(ui, &mut wizard, &commands, true, &dead, UiLanguage::En);
        });
        let runs = text_runs(&shapes, "Disable task");
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert!(
            runs[0].is_exactly(crate::theme::tokens_for(false).text),
            "an elevated run may disable a machine-wide task, got {:?}",
            runs[0]
        );
    }

    /// The row reports the action's progress and outcome, in tone.
    #[test]
    fn manual_review_row_reports_progress_and_result() {
        use crate::state::settings::ThemeSetting;
        use crate::state::wizard::{sample_candidate, WizardState};
        use crate::test_support::{paint, text_runs};
        use rbu_core::{ConfidenceLevel, JunkKind};
        use std::sync::mpsc;

        let mut wizard = WizardState::default();
        wizard.open(sample_apps());
        wizard.start(UiLanguage::En);
        let mut task = sample_candidate(
            "task",
            JunkKind::ScheduledTask,
            ConfidenceLevel::Good,
            true,
            UiLanguage::En,
        );
        task.path = Some(std::path::PathBuf::from(
            r"C:\Windows\System32\Tasks\Vendor\Updater",
        ));
        wizard.on_leftovers(vec![task], Vec::new());
        let (commands, _rx) = mpsc::channel();
        let dead = std::collections::BTreeSet::new();
        let tokens = crate::theme::tokens_for(false);

        wizard.begin_manual_action("task");
        let shapes = paint(1100.0, 900.0, ThemeSetting::Light, |ui| {
            super::show(ui, &mut wizard, &commands, true, &dead, UiLanguage::En);
        });
        let busy = text_runs(&shapes, "Disabling…");
        assert_eq!(busy.len(), 1, "{busy:?}");
        assert!(
            busy[0].is_exactly(tokens.text_muted),
            "an in-flight action names itself, got {:?}",
            busy[0]
        );
        // The button keeps one label and is blocked while the action runs.
        let gated = text_runs(&shapes, "Disable task");
        assert!(
            gated
                .first()
                .is_some_and(|run| !run.is_exactly(tokens.text)),
            "an in-flight action may not be started twice, got {gated:?}"
        );

        wizard.finish_manual_action("task", Ok("Task disabled: \\Vendor\\Updater".into()));
        let shapes = paint(1100.0, 900.0, ThemeSetting::Light, |ui| {
            super::show(ui, &mut wizard, &commands, true, &dead, UiLanguage::En);
        });
        let done = text_runs(&shapes, "Task disabled: \\Vendor\\Updater");
        assert_eq!(done.len(), 1, "{done:?}");
        assert!(
            done[0].is_exactly(tokens.success),
            "a finished action reports in the success tone, got {:?}",
            done[0]
        );
        let retry = text_runs(&shapes, "Disable task");
        assert!(
            retry.first().is_some_and(|run| run.is_exactly(tokens.text)),
            "the row stays retryable after a success, got {retry:?}"
        );

        wizard.finish_manual_action("task", Err("Access is denied.".into()));
        let shapes = paint(1100.0, 900.0, ThemeSetting::Light, |ui| {
            super::show(ui, &mut wizard, &commands, true, &dead, UiLanguage::En);
        });
        let refused = text_runs(&shapes, "Access is denied.");
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(
            refused[0].is_exactly(tokens.danger),
            "a refused action reports in the danger tone, got {:?}",
            refused[0]
        );
    }

    #[test]
    fn review_warns_about_launcher_protocol_apps() {
        use crate::state::settings::ThemeSetting;
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts};
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        let mut launcher = AppEntry::new("launcher", "Launcher Game", AppSource::Registry);
        launcher.uninstall_string = Some("steam://uninstall/123".into());
        let mut normal = AppEntry::new("normal", "Normal App", AppSource::Registry);
        normal.uninstall_string = Some(r#""C:\Program Files\Normal\unins000.exe" /S"#.into());

        for (app, expected) in [(launcher, true), (normal, false)] {
            let mut wizard = WizardState::default();
            wizard.open(vec![app]);
            let (commands, _rx) = mpsc::channel();
            let dead = BTreeSet::new();
            let shapes = paint(1100.0, 900.0, ThemeSetting::Light, |ui| {
                let _ = super::show(ui, &mut wizard, &commands, true, &dead, UiLanguage::En);
            });
            let labels = texts(&shapes);
            let warned = labels
                .iter()
                .any(|(label, _)| label.contains("external launcher and cannot run unattended"));
            assert_eq!(
                warned, expected,
                "launcher-protocol warning mismatch for the review row: {labels:?}"
            );
        }
    }

    #[test]
    fn done_offers_open_backup_folder_only_when_a_backup_exists() {
        use crate::state::settings::ThemeSetting;
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts};
        use rbu_core::CleanupReport;
        use std::collections::BTreeSet;

        let dir = tempfile::tempdir().unwrap();
        for backup in [Some(dir.path().to_path_buf()), None] {
            let mut wizard = WizardState::default();
            wizard.cleanup = Some(CleanupReport {
                recovery_notice: None,
                results: Vec::new(),
                backup_directory: backup.clone(),
                aborted: false,
                locked_paths: Vec::new(),
                scheduled_on_reboot_paths: Vec::new(),
                quarantine_directory: None,
            });
            let dead = BTreeSet::new();
            let (commands, _rx) = std::sync::mpsc::channel();
            let shapes = paint(900.0, 700.0, ThemeSetting::Light, |ui| {
                let _ = super::done::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
            });
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(label, _)| label).collect();
            assert_eq!(
                labels.iter().any(|label| label == "Open backup folder"),
                backup.is_some(),
                "backup button presence mismatch for {backup:?}: {labels:?}"
            );
        }
    }

    #[test]
    fn done_renders_scheduled_for_reboot_badge_and_completion_notice() {
        use crate::state::settings::ThemeSetting;
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts};
        use rbu_core::{CleanupReport, CleanupResult, CleanupStatus, JunkKind};
        use std::collections::BTreeSet;

        let mut wizard = WizardState::default();
        wizard.cleanup = Some(CleanupReport {
            recovery_notice: None,
            results: vec![CleanupResult {
                candidate_id: "junk:locked".into(),
                kind: JunkKind::InstallDirectory,
                display: r"C:\Program Files\Demo".into(),
                status: CleanupStatus::ScheduledOnReboot,
                message: "locked; 2 path(s) scheduled for deletion on reboot".into(),
            }],
            scheduled_on_reboot_paths: vec![
                std::path::PathBuf::from(r"C:\Program Files\Demo\demo.exe"),
                std::path::PathBuf::from(r"C:\Program Files\Demo"),
            ],
            ..CleanupReport::default()
        });
        let dead = BTreeSet::new();
        let (commands, _rx) = std::sync::mpsc::channel();
        let shapes = paint(900.0, 700.0, ThemeSetting::Light, |ui| {
            let _ = super::done::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
        });
        let labels: Vec<String> = texts(&shapes).into_iter().map(|(label, _)| label).collect();
        let joined = labels.join(" ");
        assert!(
            labels.iter().any(|label| label == "Scheduled for reboot"),
            "the scheduled status badge must render: {labels:?}"
        );
        assert!(
            joined.contains("1 locked item(s) will be removed on the next restart"),
            "the completion notice must state how many items wait for restart: {labels:?}"
        );
        assert!(
            joined.contains("RBU will not reboot automatically"),
            "the notice must not imply an automatic reboot: {labels:?}"
        );
    }

    #[test]
    fn running_step_copies_the_live_log_to_the_clipboard() {
        use crate::state::settings::ThemeSetting;
        use crate::state::wizard::WizardState;
        use crate::test_support::texts;
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        crate::theme::apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        let mut wizard = WizardState::default();
        wizard.open(sample_apps());
        wizard.start(UiLanguage::En);
        let (commands, _rx) = mpsc::channel();
        let dead = BTreeSet::new();
        let frame = |wizard: &mut WizardState, events: Vec<egui::Event>| -> egui::FullOutput {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 900.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let _ = super::running::show(ui, wizard, &commands, &dead, UiLanguage::En);
            })
        };

        let _ = frame(&mut wizard, vec![]);
        let output = frame(&mut wizard, vec![]);
        let copy = texts(&output.shapes)
            .into_iter()
            .find(|(label, _)| label == "Copy log")
            .map(|(_, rect)| rect.center())
            .expect("Copy log button");
        let mut commands_seen = Vec::new();
        let output = frame(&mut wizard, vec![egui::Event::PointerMoved(copy)]);
        commands_seen.extend(output.platform_output.commands);
        for pressed in [true, false] {
            let output = frame(
                &mut wizard,
                vec![egui::Event::PointerButton {
                    pos: copy,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            commands_seen.extend(output.platform_output.commands);
        }
        let output = frame(&mut wizard, vec![]);
        let expected = wizard.log.export();
        assert!(
            commands_seen.iter().any(|command| {
                matches!(command, egui::OutputCommand::CopyText(text) if *text == expected)
            }),
            "Copy log did not copy the live log: {commands_seen:?}"
        );
        assert!(wizard.log_copied_at.is_some());
        assert!(
            texts(&output.shapes)
                .iter()
                .any(|(label, _)| label == "Copied"),
            "the copied confirmation is missing"
        );
    }

    #[test]
    fn escape_on_done_closes_an_executed_wizard_and_requests_rescan() {
        use crate::state::wizard::{WizardState, WizardStep};
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut wizard = WizardState::default();
        wizard.open(sample_apps());
        wizard.start(UiLanguage::En);
        wizard.close();
        assert!(wizard.open, "the running queue must keep its wizard");
        wizard.apply_event(
            rbu_core::QueueEvent::Finished {
                summary: Default::default(),
            },
            UiLanguage::En,
        );
        wizard.step = WizardStep::Done;
        let (commands, _rx) = mpsc::channel();
        let dead = BTreeSet::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 900.0),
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
        let _ = ctx.run_ui(input, |ui| {
            let _ = super::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
        });
        assert!(!wizard.open, "Escape on Done must close the wizard");
        assert!(wizard.should_rescan());
    }

    #[test]
    fn wizard_header_uses_plain_pluralization_and_omits_zero_size() {
        use crate::state::view_model::format_size;
        use crate::state::wizard::WizardState;
        use crate::test_support::{paint, texts, THEMES};
        use std::collections::BTreeSet;
        use std::sync::mpsc;

        let mut unknown = AppEntry::new("unknown", "Unknown Size", AppSource::Registry);
        unknown.estimated_size_bytes = None;
        let mut known_a = AppEntry::new("known-a", "Known A", AppSource::Registry);
        known_a.estimated_size_bytes = Some(24_000_000);
        let mut known_b = AppEntry::new("known-b", "Known B", AppSource::Registry);
        known_b.estimated_size_bytes = Some(24_000_000);

        for theme in THEMES {
            for (apps, expected) in [
                (vec![unknown.clone()], "1 app".to_string()),
                (vec![unknown.clone(), unknown.clone()], "2 apps".to_string()),
                (
                    vec![known_a.clone(), known_b.clone()],
                    format!("2 apps · {}", format_size(Some(48_000_000))),
                ),
            ] {
                let mut wizard = WizardState::default();
                wizard.open(apps);
                let (commands, _rx) = mpsc::channel();
                let dead = BTreeSet::new();
                let shapes = paint(1100.0, 900.0, theme, |ui| {
                    super::show(ui, &mut wizard, &commands, false, &dead, UiLanguage::En);
                });
                let labels: Vec<String> =
                    texts(&shapes).into_iter().map(|(text, _)| text).collect();
                assert!(
                    labels.iter().any(|label| label == &expected),
                    "{theme:?}: expected header {expected:?}, got {labels:?}"
                );
                assert!(
                    !labels
                        .iter()
                        .any(|label| label.contains("app(s)") || label.contains("0 B")),
                    "{theme:?}: header leaked placeholder grammar or zero size: {labels:?}"
                );
            }
        }
    }
}
