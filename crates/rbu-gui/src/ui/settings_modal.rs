//! Settings modal: viewport-responsive, categorized Fluent dialog with a
//! navigation rail, scrollable content pane, and pinned header/footer.

use egui::{
    Align, Align2, Color32, Context, CornerRadius, Frame, Id, Label, Layout, Margin, RichText,
    Sense, Stroke, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
};
use rbu_core::{JunkScanDepth, PortableFolderConfig};

use crate::i18n::{self, TextKey, UiLanguage, ALL as ALL_LANGUAGES};
use crate::state::settings::{SearchEngine, ThemeSetting};
use crate::state::wizard::WizardPreferences;
use crate::theme;
use crate::ui::{
    fluent_checkbox_row, ghost_button, hairline, primary_button, secondary_button, section_title,
};

pub const SETTINGS_MODAL_ID: &str = "rbu.settings.modal";

const MODAL_MIN_WIDTH: f32 = 480.0;
const MODAL_MAX_WIDTH: f32 = 720.0;
const MODAL_MIN_HEIGHT: f32 = 320.0;
const MODAL_MAX_HEIGHT: f32 = 540.0;
const MODAL_VIEWPORT_MARGIN: f32 = 64.0;
const MODAL_EDGE_MARGIN: f32 = 24.0;
const NAV_RAIL_WIDTH: f32 = 156.0;
const NAV_RAIL_COLLAPSE_WIDTH: f32 = 540.0;
const HEADER_HEIGHT: f32 = 52.0;
const FOOTER_HEIGHT: f32 = 56.0;
const NAV_ITEM_LEFT_PADDING: f32 = 12.0;

/// Values produced by one Settings modal frame. `dirty` is true when any
/// preference or the classic tint changed; the caller persists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsModalOutput {
    pub dirty: bool,
    pub theme: ThemeSetting,
    pub language: UiLanguage,
    pub preferences: WizardPreferences,
    pub classic_bcu_row_tint: bool,
    pub search_engine: SearchEngine,
    pub parallel_non_msi: usize,
    pub pre_uninstall_command: String,
    pub post_uninstall_command: String,
    pub flash_taskbar: bool,
    pub completion_chime: bool,
    /// Keep cleaned leftovers restorable from Uninstall History.
    pub quarantine_leftovers: bool,
    pub context_menu_enabled: bool,
    pub run_as_admin_by_default: bool,
    /// User clicked "Restart as admin now" inside Settings.
    pub restart_as_admin: bool,
    /// "Add folder…" was clicked; the app asks the worker to open the native
    /// folder picker.
    pub add_folder: bool,
    /// A folder row's Remove button was clicked; `portable_folders` was updated.
    pub folders_changed: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum SettingsCategory {
    #[default]
    General,
    Uninstall,
    LeftoversSafety,
    PortableHooks,
}

impl SettingsCategory {
    const ALL: [Self; 4] = [
        Self::General,
        Self::Uninstall,
        Self::LeftoversSafety,
        Self::PortableHooks,
    ];

    fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::General => i18n::t(lang, TextKey::SettingsGeneral),
            Self::Uninstall => i18n::t(lang, TextKey::CommonUninstall),
            Self::LeftoversSafety => i18n::t(lang, TextKey::SettingsLeftoversSafety),
            Self::PortableHooks => i18n::t(lang, TextKey::SettingsPortableHooks),
        }
    }
}

fn active_category_id() -> Id {
    Id::new(SETTINGS_MODAL_ID).with("active-category")
}

/// Computed from the current viewport so the modal never overflows it.
fn modal_size(viewport: egui::Rect) -> Vec2 {
    let width = (viewport.width() - MODAL_VIEWPORT_MARGIN)
        .clamp(MODAL_MIN_WIDTH, MODAL_MAX_WIDTH)
        .min((viewport.width() - MODAL_EDGE_MARGIN).max(0.0));
    let height = (viewport.height() - MODAL_VIEWPORT_MARGIN)
        .clamp(MODAL_MIN_HEIGHT, MODAL_MAX_HEIGHT)
        .min((viewport.height() - MODAL_EDGE_MARGIN).max(0.0));
    Vec2::new(width, height)
}

fn toggle_row(ui: &mut Ui, checked: &mut bool, label: &str, tooltip: &str) -> bool {
    let clicked = fluent_checkbox_row(ui, *checked, label, true)
        .on_hover_text(tooltip)
        .clicked();
    if clicked {
        *checked = !*checked;
    }
    clicked
}

/// New egui areas fade in from transparent; keep dialog popups solid while
/// rendering the Settings content, then restore the active animation time.
struct AreaFadeGuard {
    ctx: Context,
    restore: Option<f32>,
}

impl AreaFadeGuard {
    fn new(ctx: Context) -> Self {
        let animation_time = ctx.global_style().animation_time;
        if animation_time > 0.0 {
            ctx.global_style_mut(|style| style.animation_time = 0.0);
            Self {
                ctx,
                restore: Some(animation_time),
            }
        } else {
            Self { ctx, restore: None }
        }
    }
}

impl Drop for AreaFadeGuard {
    fn drop(&mut self) {
        if let Some(animation_time) = self.restore {
            self.ctx
                .global_style_mut(|style| style.animation_time = animation_time);
        }
    }
}

struct SettingsDraft {
    theme: ThemeSetting,
    language: UiLanguage,
    preferences: WizardPreferences,
    classic_bcu_row_tint: bool,
    search_engine: SearchEngine,
    parallel_non_msi: usize,
    pre_uninstall_command: String,
    post_uninstall_command: String,
    flash_taskbar: bool,
    completion_chime: bool,
    quarantine_leftovers: bool,
    context_menu_enabled: bool,
    run_as_admin_by_default: bool,
}

fn hook_error(command: &str) -> Option<String> {
    rbu_core::validate_hook(Some(command), &rbu_core::RealFileSystem).err()
}

fn hook_warning(
    ui: &mut Ui,
    label: &str,
    command: &str,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    if let Some(error) = hook_error(command) {
        ui.label(
            RichText::new(i18n::fill(
                lang,
                TextKey::SettingsText,
                &[("label", label), ("error", &error.to_string())],
            ))
            .size(11.0)
            .color(tokens.danger),
        );
    }
}

fn helper_text(ui: &mut Ui, text: &str, tokens: &crate::theme::Tokens) {
    ui.label(RichText::new(text).size(11.0).color(tokens.text_faint));
}

fn section_divider(ui: &mut Ui, tokens: &crate::theme::Tokens) {
    ui.add_space(12.0);
    hairline(ui, tokens.divider);
    ui.add_space(12.0);
}

/// Painted Fluent navigation item shared by the rail and the compact top strip.
fn category_item(ui: &mut Ui, label: &str, active: bool, width: f32, height: f32) -> bool {
    let tokens = *theme::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    let fill = if active {
        tokens.accent_soft
    } else if response.hovered() || response.is_pointer_button_down_on() {
        tokens.overlay_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    if active {
        let rail = egui::Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()));
        ui.painter()
            .rect_filled(rail, CornerRadius::same(2), tokens.accent_text);
    }
    let font = if active {
        egui::FontId::new(13.0, theme::semibold_family())
    } else {
        egui::FontId::proportional(13.0)
    };
    let color = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    ui.painter().text(
        egui::pos2(rect.left() + NAV_ITEM_LEFT_PADDING, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    crate::ui::focus_ring(ui, &response, 6);
    response.clicked()
}

fn category_item_width(ui: &Ui, label: &str) -> f32 {
    let font = egui::FontId::new(13.0, theme::semibold_family());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    (galley.size().x + NAV_ITEM_LEFT_PADDING * 2.0).max(64.0)
}

fn show_general(
    ui: &mut Ui,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    elevated: bool,
    restart_as_admin: &mut bool,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    let palette = *tokens;
    section_title(ui, i18n::t(lang, TextKey::SettingsAppearance));
    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::CommonTheme))
            .size(12.0)
            .color(palette.text),
    );
    ui.add_space(2.0);
    let mut selected_theme = draft.theme;
    ui.scope(|ui| {
        theme::style_combo_button(ui, palette);
        egui::ComboBox::from_id_salt("settings-theme")
            .selected_text(theme_label(selected_theme, lang))
            .width(ui.available_width().clamp(140.0, 240.0))
            .popup_style(egui::style::StyleModifier::new(move |style| {
                theme::style_combo_popup(style, palette)
            }))
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut selected_theme,
                    ThemeSetting::System,
                    i18n::t(lang, TextKey::CommonSystem),
                );
                ui.selectable_value(
                    &mut selected_theme,
                    ThemeSetting::Light,
                    i18n::t(lang, TextKey::CommonLight),
                );
                ui.selectable_value(
                    &mut selected_theme,
                    ThemeSetting::Dark,
                    i18n::t(lang, TextKey::CommonDark),
                );
            });
    });
    if selected_theme != draft.theme {
        draft.theme = selected_theme;
        *dirty = true;
        ui.ctx().request_repaint();
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::SettingsLanguage))
            .size(12.0)
            .color(palette.text),
    );
    ui.add_space(2.0);
    let mut selected_language = draft.language;
    ui.scope(|ui| {
        theme::style_combo_button(ui, palette);
        egui::ComboBox::from_id_salt("settings-language")
            .selected_text(selected_language.endonym())
            .width(ui.available_width().clamp(140.0, 240.0))
            .height(360.0)
            .popup_style(egui::style::StyleModifier::new(move |style| {
                theme::style_combo_popup(style, palette)
            }))
            .show_ui(ui, |ui| {
                for &language in ALL_LANGUAGES {
                    ui.selectable_value(&mut selected_language, language, language.endonym());
                }
            });
    });
    if selected_language != draft.language {
        draft.language = selected_language;
        *dirty = true;
        ui.ctx().request_repaint();
    }
    ui.add_space(8.0);
    if toggle_row(
        ui,
        &mut draft.classic_bcu_row_tint,
        i18n::t(lang, TextKey::SettingsClassicBCURowTinting),
        i18n::t(lang, TextKey::SettingsTintWholeRowsByStatusInsteadOf),
    ) {
        *dirty = true;
    }
    helper_text(
        ui,
        i18n::t(lang, TextKey::SettingsTintWholeRowsByStatusInsteadOf),
        &palette,
    );

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::SettingsWebSearch));
    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::SettingsWebSearchEngine))
            .size(12.0)
            .color(palette.text),
    );
    ui.add_space(2.0);
    ui.scope(|ui| {
        theme::style_combo_button(ui, palette);
        egui::ComboBox::from_id_salt("settings-web-search-engine")
            .selected_text(draft.search_engine.label(lang))
            .width(ui.available_width().clamp(140.0, 240.0))
            .popup_style(egui::style::StyleModifier::new(move |style| {
                theme::style_combo_popup(style, palette)
            }))
            .show_ui(ui, |ui| {
                for engine in SearchEngine::ALL {
                    if ui
                        .selectable_label(draft.search_engine == engine, engine.label(lang))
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
    });
    helper_text(
        ui,
        i18n::t(lang, TextKey::SettingsAutoUsesYourDefaultBrowserSOwn),
        &palette,
    );

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::SettingsExplorerIntegration));
    ui.add_space(6.0);
    if toggle_row(
        ui,
        &mut draft.context_menu_enabled,
        i18n::t(lang, TextKey::SettingsUninstallWithRBUInExplorer),
        i18n::t(lang, TextKey::SettingsPerUserOnlyHKCUAddsRBUS),
    ) {
        *dirty = true;
    }
    helper_text(
        ui,
        i18n::t(
            lang,
            TextKey::SettingsCurrentUserOnlyNoAdministratorRightsTurns,
        ),
        &palette,
    );

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::SettingsPrivileges));
    ui.add_space(6.0);
    if toggle_row(
        ui,
        &mut draft.run_as_admin_by_default,
        i18n::t(lang, TextKey::SettingsAlwaysLaunchAsAdministrator),
        i18n::t(
            lang,
            TextKey::SettingsRequestAdministratorPrivilegesAutomaticallyOnEveryLaunch,
        ),
    ) {
        *dirty = true;
    }
    helper_text(
        ui,
        i18n::t(
            lang,
            TextKey::SettingsPromptsForWindowsAdministratorApprovalWhenRBU,
        ),
        &palette,
    );
    if draft.run_as_admin_by_default && !elevated {
        ui.add_space(6.0);
        if ui
            .horizontal(|ui| {
                secondary_button(ui, i18n::t(lang, TextKey::SettingsRestartAsAdminNow))
            })
            .inner
            .on_hover_text(i18n::t(
                lang,
                TextKey::SettingsRelaunchThisSessionWithAdministratorRightsImmediately,
            ))
            .clicked()
        {
            *restart_as_admin = true;
        }
    }
}

fn show_uninstall(
    ui: &mut Ui,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    let palette = *tokens;
    section_title(ui, i18n::t(lang, TextKey::CommonUninstallDefaults));
    ui.add_space(6.0);
    if toggle_row(
        ui,
        &mut draft.preferences.quiet,
        i18n::t(lang, TextKey::CommonQuietMode),
        i18n::t(lang, TextKey::SettingsNewUninstallRunsStartWithThisChoice),
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.preferences.kill_locking,
        i18n::t(lang, TextKey::SettingsAutomaticallyEndLockingProcesses),
        i18n::t(lang, TextKey::SettingsNewUninstallRunsStartWithThisChoice),
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.preferences.restore_point,
        i18n::t(lang, TextKey::CommonCreateRestorePoint),
        i18n::t(lang, TextKey::SettingsNewUninstallRunsStartWithThisChoice2),
    ) {
        *dirty = true;
    }

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::SettingsUninstallExecution));
    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::SettingsParallelNonMSIUninstallers))
            .size(12.0)
            .color(palette.text),
    );
    ui.add_space(2.0);
    if let Some(picked) = crate::ui::segmented_toggle(
        ui,
        draft.parallel_non_msi,
        &[
            (
                1,
                "1",
                i18n::t(lang, TextKey::SettingsOneUninstallerAtATime),
            ),
            (
                2,
                "2",
                i18n::t(lang, TextKey::SettingsTwoNonMSIUninstallersInParallel),
            ),
            (
                3,
                "3",
                i18n::t(lang, TextKey::SettingsThreeNonMSIUninstallersInParallel),
            ),
            (
                4,
                "4",
                i18n::t(lang, TextKey::SettingsFourNonMSIUninstallersInParallel),
            ),
        ],
    ) {
        if picked != draft.parallel_non_msi {
            draft.parallel_non_msi = picked;
            *dirty = true;
        }
    }
    helper_text(
        ui,
        i18n::t(lang, TextKey::SettingsMSIInstallersAlwaysRunOneAtA),
        &palette,
    );

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::SettingsCompletionAlerts));
    ui.add_space(6.0);
    if toggle_row(
        ui,
        &mut draft.flash_taskbar,
        i18n::t(lang, TextKey::SettingsFlashTaskbarWhenFinished),
        i18n::t(lang, TextKey::SettingsFlashesTheRBUTaskbarButtonOnceWhen),
    ) {
        *dirty = true;
    }
    ui.add_space(4.0);
    if toggle_row(
        ui,
        &mut draft.completion_chime,
        i18n::t(lang, TextKey::SettingsPlayCompletionChime),
        i18n::t(
            lang,
            TextKey::SettingsPlaysTheWindowsNotificationSoundOnceWhen,
        ),
    ) {
        *dirty = true;
    }
    helper_text(
        ui,
        i18n::t(lang, TextKey::SettingsTriggeredOnceWhenANonDryRun),
        &palette,
    );
}

fn show_leftovers_safety(
    ui: &mut Ui,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    let palette = *tokens;
    section_title(ui, i18n::t(lang, TextKey::SettingsRegistryCleanup));
    ui.add_space(6.0);
    if toggle_row(
        ui,
        &mut draft.preferences.backup_registry,
        i18n::t(lang, TextKey::SettingsCleanUpRegistryLeftovers),
        i18n::t(
            lang,
            TextKey::SettingsBackUpSelectedRegistryKeysBeforeDeletion,
        ),
    ) {
        *dirty = true;
    }
    helper_text(
        ui,
        i18n::t(
            lang,
            TextKey::SettingsBackUpSelectedRegistryKeysBeforeDeletion,
        ),
        &palette,
    );

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::SettingsLeftoverDisposal));
    ui.add_space(6.0);
    if toggle_row(
        ui,
        &mut draft.quarantine_leftovers,
        i18n::t(lang, TextKey::SettingsKeepUndoCopiesInQuarantine),
        i18n::t(
            lang,
            TextKey::SettingsCleanedLeftoversCanBeRestoredFromUninstall,
        ),
    ) {
        *dirty = true;
    }
    helper_text(
        ui,
        i18n::t(lang, TextKey::SettingsLetsYouRestoreAllFromUninstallHistory),
        &palette,
    );

    section_divider(ui, &palette);

    section_title(ui, i18n::t(lang, TextKey::CommonLeftoverScanDepth));
    ui.add_space(6.0);
    let depth = draft.preferences.junk_scan_depth;
    if let Some(picked) = crate::ui::segmented_toggle(
        ui,
        depth,
        &[
            (
                JunkScanDepth::Safe,
                i18n::t(lang, TextKey::CommonSafe),
                i18n::t(
                    lang,
                    TextKey::SettingsOnlyExactInstallFoldersAndExactUninstall,
                ),
            ),
            (
                JunkScanDepth::Moderate,
                i18n::t(lang, TextKey::CommonModerate),
                i18n::t(
                    lang,
                    TextKey::SettingsTheStandardAppDataShortcutTaskAndPublisher,
                ),
            ),
            (
                JunkScanDepth::Advanced,
                i18n::t(lang, TextKey::CommonAdvanced),
                i18n::t(lang, TextKey::SettingsAlsoCheckCommonFilesShellFoldersAnd),
            ),
        ],
    ) {
        if picked != draft.preferences.junk_scan_depth {
            draft.preferences.junk_scan_depth = picked;
            *dirty = true;
        }
    }
    helper_text(
        ui,
        i18n::t(
            lang,
            TextKey::SettingsAdvancedLocationsAreAlwaysListedForReview,
        ),
        &palette,
    );
}

fn show_hooks(
    ui: &mut Ui,
    draft: &mut SettingsDraft,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    let palette = *tokens;
    section_title(ui, i18n::t(lang, TextKey::SettingsUninstallHooks));
    ui.add_space(6.0);
    helper_text(
        ui,
        i18n::t(lang, TextKey::SettingsRunsOnlyWhenYouConfigureACommand),
        &palette,
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::SettingsPreUninstallCommand))
            .size(12.0)
            .color(palette.text),
    );
    ui.add(
        TextEdit::singleline(&mut draft.pre_uninstall_command)
            .desired_width(ui.available_width())
            .hint_text(i18n::t(lang, TextKey::SettingsPowershellExeFileBeforePs1)),
    );
    hook_warning(
        ui,
        i18n::t(lang, TextKey::SettingsPreUninstallCommand),
        &draft.pre_uninstall_command,
        &palette,
        lang,
    );
    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::t(lang, TextKey::SettingsPostUninstallCommand))
            .size(12.0)
            .color(palette.text),
    );
    ui.add(
        TextEdit::singleline(&mut draft.post_uninstall_command)
            .desired_width(ui.available_width())
            .hint_text(i18n::t(lang, TextKey::SettingsPowershellExeFileAfterPs1)),
    );
    hook_warning(
        ui,
        i18n::t(lang, TextKey::SettingsPostUninstallCommand),
        &draft.post_uninstall_command,
        &palette,
        lang,
    );
}

fn show_portable_folders(
    ui: &mut Ui,
    portable_folders: &mut Vec<PortableFolderConfig>,
    add_folder_pending: bool,
    add_folder: &mut bool,
    folders_changed: &mut bool,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    let palette = *tokens;
    section_title(ui, i18n::t(lang, TextKey::SettingsPortableAppFolders));
    ui.add_space(6.0);
    helper_text(
        ui,
        i18n::t(
            lang,
            TextKey::SettingsExtraFoldersScannedForPortableAppsRemoving,
        ),
        &palette,
    );
    ui.add_space(6.0);
    if portable_folders.is_empty() {
        ui.label(
            RichText::new(i18n::t(lang, TextKey::SettingsNoCustomPortableFoldersYet))
                .size(11.5)
                .color(palette.text_muted),
        );
    } else {
        let mut remove_index = None;
        let folder_count = portable_folders.len();
        for (index, folder) in portable_folders.iter_mut().enumerate() {
            let before = folder.clone();
            ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, i18n::t(lang, TextKey::CommonRemove)).clicked() {
                            remove_index = Some(index);
                        }
                        let path = folder.path.display().to_string();
                        ui.add(
                            Label::new(RichText::new(&path).size(11.5).color(palette.text))
                                .truncate(),
                        )
                        .on_hover_text(path);
                    });
                });
                if toggle_row(
                    ui,
                    &mut folder.include_subfolders,
                    i18n::t(lang, TextKey::SettingsIncludeSubfolders),
                    i18n::t(lang, TextKey::SettingsScanFoldersBelowThisRootAsApp),
                ) {
                    *folders_changed = true;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::t(lang, TextKey::SettingsMaximumDepth))
                            .size(11.5)
                            .color(palette.text_muted),
                    );
                    egui::ComboBox::from_id_salt(("portable-depth", index))
                        .selected_text(folder.max_depth.to_string())
                        .width(64.0)
                        .show_ui(ui, |ui| {
                            for depth in 1..=rbu_core::PORTABLE_MAX_DEPTH {
                                ui.selectable_value(
                                    &mut folder.max_depth,
                                    depth,
                                    depth.to_string(),
                                );
                            }
                        })
                        .response
                        .on_hover_text(i18n::t(
                            lang,
                            TextKey::SettingsFoldersToDescendBelowTheRoot1,
                        ));
                });
                ui.label(
                    RichText::new(i18n::t(lang, TextKey::SettingsExcludeFolders))
                        .size(11.5)
                        .color(palette.text_muted),
                );
                let mut exclusions = folder.exclusions.join("; ");
                let response = ui
                    .add(
                        TextEdit::singleline(&mut exclusions)
                            .id_salt(("portable-exclusions", index))
                            .hint_text(i18n::t(lang, TextKey::SettingsFolderNameOrGamesOld))
                            .desired_width(f32::INFINITY),
                    )
                    .on_hover_text(i18n::t(
                        lang,
                        TextKey::SettingsCommaOrSemicolonSeparatedFolderNamesOr,
                    ));
                if response.changed() {
                    folder.exclusions = exclusions
                        .split([',', ';'])
                        .map(str::trim)
                        .filter(|item| !item.is_empty())
                        .map(str::to_string)
                        .collect();
                }
            });
            if *folder != before {
                *folders_changed = true;
            }
            if index + 1 < folder_count {
                ui.add_space(8.0);
                hairline(ui, palette.divider);
                ui.add_space(8.0);
            }
        }
        if let Some(index) = remove_index {
            if index < portable_folders.len() {
                portable_folders.remove(index);
                *folders_changed = true;
            }
        }
    }
    ui.add_space(8.0);
    let add = ui
        .add_enabled_ui(!add_folder_pending, |ui| {
            ui.horizontal(|ui| secondary_button(ui, i18n::t(lang, TextKey::SettingsAddFolder)))
                .inner
        })
        .inner;
    let add = if add_folder_pending {
        add.on_disabled_hover_text(i18n::t(
            lang,
            TextKey::SettingsChooseAFolderInTheWindowsDialog,
        ))
    } else {
        add.on_hover_text(i18n::t(
            lang,
            TextKey::SettingsChooseAFolderToScanForPortable,
        ))
    };
    if add.clicked() {
        *add_folder = true;
    }
    if add_folder_pending {
        ui.label(
            RichText::new(i18n::t(lang, TextKey::SettingsFolderPickerIsOpen))
                .size(11.0)
                .color(palette.text_muted),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn show_category(
    ui: &mut Ui,
    category: SettingsCategory,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    portable_folders: &mut Vec<PortableFolderConfig>,
    add_folder_pending: bool,
    add_folder: &mut bool,
    folders_changed: &mut bool,
    elevated: bool,
    restart_as_admin: &mut bool,
    tokens: &crate::theme::Tokens,
    lang: UiLanguage,
) {
    match category {
        SettingsCategory::General => {
            show_general(ui, draft, dirty, elevated, restart_as_admin, tokens, lang)
        }
        SettingsCategory::Uninstall => show_uninstall(ui, draft, dirty, tokens, lang),
        SettingsCategory::LeftoversSafety => show_leftovers_safety(ui, draft, dirty, tokens, lang),
        SettingsCategory::PortableHooks => {
            show_portable_folders(
                ui,
                portable_folders,
                add_folder_pending,
                add_folder,
                folders_changed,
                tokens,
                lang,
            );
            section_divider(ui, tokens);
            show_hooks(ui, draft, tokens, lang);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_content(
    ui: &mut Ui,
    height: f32,
    category: SettingsCategory,
    draft: &mut SettingsDraft,
    dirty: &mut bool,
    portable_folders: &mut Vec<PortableFolderConfig>,
    add_folder_pending: bool,
    add_folder: &mut bool,
    folders_changed: &mut bool,
    elevated: bool,
    restart_as_admin: &mut bool,
    lang: UiLanguage,
) {
    let tokens = *theme::tokens(ui);
    ui.spacing_mut().scroll = theme::gutter_scroll_style();
    let gutter = ui.spacing().scroll.allocated_width();
    let content_width = (ui.available_width() - gutter).max(0.0);
    egui::ScrollArea::vertical()
        .id_salt("rbu-settings-content")
        .auto_shrink([false, false])
        .max_height(height)
        .show(ui, |ui| {
            ui.set_min_width(content_width);
            ui.set_max_width(content_width);
            Frame::new()
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_min_width((content_width - 40.0).max(0.0));
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    show_category(
                        ui,
                        category,
                        draft,
                        dirty,
                        portable_folders,
                        add_folder_pending,
                        add_folder,
                        folders_changed,
                        elevated,
                        restart_as_admin,
                        &tokens,
                        lang,
                    );
                });
        });
}

/// Renders the Settings modal while `*open` is true. Esc/backdrop/Done closes it.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &Context,
    open: &mut bool,
    preferences: &mut WizardPreferences,
    classic_bcu_row_tint: &mut bool,
    search_engine: &mut SearchEngine,
    portable_folders: &mut Vec<PortableFolderConfig>,
    add_folder_pending: bool,
    parallel_non_msi: &mut usize,
    pre_uninstall_command: &mut String,
    post_uninstall_command: &mut String,
    flash_taskbar: &mut bool,
    completion_chime: &mut bool,
    quarantine_leftovers: &mut bool,
    context_menu_enabled: &mut bool,
    run_as_admin_by_default: &mut bool,
    elevated: bool,
    theme: ThemeSetting,
    language: UiLanguage,
    lang: UiLanguage,
) -> SettingsModalOutput {
    let pre_draft_id = Id::new(SETTINGS_MODAL_ID).with("pre-hook-draft");
    let post_draft_id = Id::new(SETTINGS_MODAL_ID).with("post-hook-draft");
    if !*open {
        ctx.data_mut(|data| {
            let _ = data.remove_temp::<String>(pre_draft_id);
            let _ = data.remove_temp::<String>(post_draft_id);
        });
        return SettingsModalOutput {
            dirty: false,
            theme,
            language,
            preferences: *preferences,
            classic_bcu_row_tint: *classic_bcu_row_tint,
            search_engine: *search_engine,
            parallel_non_msi: *parallel_non_msi,
            pre_uninstall_command: pre_uninstall_command.clone(),
            post_uninstall_command: post_uninstall_command.clone(),
            flash_taskbar: *flash_taskbar,
            completion_chime: *completion_chime,
            quarantine_leftovers: *quarantine_leftovers,
            context_menu_enabled: *context_menu_enabled,
            run_as_admin_by_default: *run_as_admin_by_default,
            restart_as_admin: false,
            add_folder: false,
            folders_changed: false,
        };
    }
    let (pre_draft, post_draft) = ctx.data_mut(|data| {
        (
            data.get_temp_mut_or(pre_draft_id, pre_uninstall_command.clone())
                .clone(),
            data.get_temp_mut_or(post_draft_id, post_uninstall_command.clone())
                .clone(),
        )
    });
    let mut draft = SettingsDraft {
        theme,
        language,
        preferences: *preferences,
        classic_bcu_row_tint: *classic_bcu_row_tint,
        search_engine: *search_engine,
        parallel_non_msi: (*parallel_non_msi).clamp(1, 4),
        pre_uninstall_command: pre_draft,
        post_uninstall_command: post_draft,
        flash_taskbar: *flash_taskbar,
        completion_chime: *completion_chime,
        quarantine_leftovers: *quarantine_leftovers,
        context_menu_enabled: *context_menu_enabled,
        run_as_admin_by_default: *run_as_admin_by_default,
    };
    let category_id = active_category_id();
    let mut category = ctx
        .data(|data| data.get_temp::<SettingsCategory>(category_id))
        .unwrap_or_default();
    let mut dirty = false;
    let mut add_folder = false;
    let mut folders_changed = false;
    let mut restart_as_admin = false;
    let mut close_clicked = false;
    let size = modal_size(ctx.content_rect());
    // The 1px frame stroke is part of egui's frame size, so keep the painted
    // card itself at the computed viewport-responsive dimensions.
    let inner = Vec2::new((size.x - 2.0).max(0.0), (size.y - 2.0).max(0.0));
    let palette = *theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(Margin::ZERO);
    let modal = egui::Modal::new(Id::new(SETTINGS_MODAL_ID))
        .frame(frame)
        .backdrop_color(theme::SCRIM)
        .show(ctx, |ui| {
            let _fade_guard = AreaFadeGuard::new(ui.ctx().clone());
            let tokens = *theme::tokens(ui);
            ui.set_min_size(inner);
            ui.set_max_size(inner);
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            ui.allocate_ui_with_layout(
                Vec2::new(inner.x, HEADER_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(16.0);
                    ui.label(theme::semibold(
                        i18n::t(lang, TextKey::CommonSettings),
                        theme::TYPE_TITLE,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(16.0);
                        let close = ghost_button(ui, "×");
                        close.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                i18n::t(lang, TextKey::SettingsCloseSettings),
                            )
                        });
                        if close
                            .on_hover_text(i18n::t(lang, TextKey::SettingsCloseSettingsEsc))
                            .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                },
            );
            hairline(ui, tokens.divider);

            let body_height = (inner.y - HEADER_HEIGHT - 2.0 - FOOTER_HEIGHT).max(0.0);
            ui.allocate_ui_with_layout(
                Vec2::new(inner.x, body_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if size.x < NAV_RAIL_COLLAPSE_WIDTH {
                        Frame::new()
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width((inner.x - 20.0).max(0.0));
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                    for candidate in SettingsCategory::ALL {
                                        let width = category_item_width(ui, candidate.label(lang));
                                        if category_item(
                                            ui,
                                            candidate.label(lang),
                                            candidate == category,
                                            width,
                                            28.0,
                                        ) {
                                            category = candidate;
                                        }
                                    }
                                });
                            });
                        hairline(ui, tokens.divider);
                        let pane_height = ui.available_height();
                        show_content(
                            ui,
                            pane_height,
                            category,
                            &mut draft,
                            &mut dirty,
                            portable_folders,
                            add_folder_pending,
                            &mut add_folder,
                            &mut folders_changed,
                            elevated,
                            &mut restart_as_admin,
                            lang,
                        );
                    } else {
                        ui.allocate_ui_with_layout(
                            Vec2::new(inner.x, body_height),
                            Layout::left_to_right(Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                ui.allocate_ui_with_layout(
                                    Vec2::new(NAV_RAIL_WIDTH, body_height),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                                            ui.add_space(10.0);
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                                                for candidate in SettingsCategory::ALL {
                                                    if category_item(
                                                        ui,
                                                        candidate.label(lang),
                                                        candidate == category,
                                                        NAV_RAIL_WIDTH - 20.0,
                                                        32.0,
                                                    ) {
                                                        category = candidate;
                                                    }
                                                }
                                            });
                                        });
                                    },
                                );
                                let (divider, _) = ui.allocate_exact_size(
                                    Vec2::new(1.0, body_height),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(divider, 0.0, tokens.divider);
                                let pane_width = (inner.x - NAV_RAIL_WIDTH - 1.0).max(0.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(pane_width, body_height),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                        show_content(
                                            ui,
                                            body_height,
                                            category,
                                            &mut draft,
                                            &mut dirty,
                                            portable_folders,
                                            add_folder_pending,
                                            &mut add_folder,
                                            &mut folders_changed,
                                            elevated,
                                            &mut restart_as_admin,
                                            lang,
                                        );
                                    },
                                );
                            },
                        );
                    }
                },
            );
            hairline(ui, tokens.divider);

            let hooks_valid = hook_error(&draft.pre_uninstall_command).is_none()
                && hook_error(&draft.post_uninstall_command).is_none();
            ui.allocate_ui_with_layout(
                Vec2::new(inner.x, FOOTER_HEIGHT),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.add_space(16.0);
                    let done = ui
                        .add_enabled_ui(hooks_valid, |ui| {
                            primary_button(ui, i18n::t(lang, TextKey::SettingsDone))
                        })
                        .inner;
                    let done = if hooks_valid {
                        done
                    } else {
                        done.on_disabled_hover_text(i18n::t(
                            lang,
                            TextKey::SettingsFixTheInvalidUninstallHookBeforeClosing,
                        ))
                    };
                    if done.clicked() {
                        close_clicked = true;
                    }
                },
            );
        });

    ctx.data_mut(|data| data.insert_temp(category_id, category));
    let close_requested = modal.should_close();
    let hooks_valid = hook_error(&draft.pre_uninstall_command).is_none()
        && hook_error(&draft.post_uninstall_command).is_none();
    let hook_dirty = hooks_valid
        && (draft.pre_uninstall_command != *pre_uninstall_command
            || draft.post_uninstall_command != *post_uninstall_command);
    let dirty = dirty || hook_dirty;
    if dirty {
        *preferences = draft.preferences;
        *classic_bcu_row_tint = draft.classic_bcu_row_tint;
        *search_engine = draft.search_engine;
        *parallel_non_msi = draft.parallel_non_msi;
        if hooks_valid {
            *pre_uninstall_command = draft.pre_uninstall_command.clone();
            *post_uninstall_command = draft.post_uninstall_command.clone();
        }
        *flash_taskbar = draft.flash_taskbar;
        *completion_chime = draft.completion_chime;
        *quarantine_leftovers = draft.quarantine_leftovers;
        *context_menu_enabled = draft.context_menu_enabled;
        *run_as_admin_by_default = draft.run_as_admin_by_default;
    }
    if close_requested || close_clicked {
        *open = false;
        ctx.data_mut(|data| {
            let _ = data.remove_temp::<String>(pre_draft_id);
            let _ = data.remove_temp::<String>(post_draft_id);
        });
    } else {
        ctx.data_mut(|data| {
            data.insert_temp(pre_draft_id, draft.pre_uninstall_command.clone());
            data.insert_temp(post_draft_id, draft.post_uninstall_command.clone());
        });
    }
    SettingsModalOutput {
        dirty,
        theme: draft.theme,
        language: draft.language,
        preferences: *preferences,
        classic_bcu_row_tint: *classic_bcu_row_tint,
        search_engine: *search_engine,
        parallel_non_msi: *parallel_non_msi,
        pre_uninstall_command: pre_uninstall_command.clone(),
        post_uninstall_command: post_uninstall_command.clone(),
        flash_taskbar: *flash_taskbar,
        completion_chime: *completion_chime,
        quarantine_leftovers: *quarantine_leftovers,
        context_menu_enabled: *context_menu_enabled,
        run_as_admin_by_default: *run_as_admin_by_default,
        restart_as_admin,
        add_folder,
        folders_changed,
    }
}

fn theme_label(theme: ThemeSetting, lang: UiLanguage) -> &'static str {
    match theme {
        ThemeSetting::System => i18n::t(lang, TextKey::CommonSystem),
        ThemeSetting::Light => i18n::t(lang, TextKey::CommonLight),
        ThemeSetting::Dark => i18n::t(lang, TextKey::CommonDark),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLanguage;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{
        clipped_text, hairline_rects, is_opaque, paint, paint_at_scale, rects_with_radius,
        text_past, text_runs, texts, THEMES,
    };

    fn preselect_category(ctx: &Context, category: SettingsCategory) {
        ctx.data_mut(|data| data.insert_temp(active_category_id(), category));
    }

    fn show_modal(
        ctx: &Context,
        open: &mut bool,
        prefs: &mut WizardPreferences,
        tint: &mut bool,
        folders: &mut Vec<PortableFolderConfig>,
        add_folder_pending: bool,
    ) -> SettingsModalOutput {
        let mut parallel = 1;
        let mut engine = SearchEngine::default();
        let mut pre = String::new();
        let mut post = String::new();
        let mut flash = true;
        let mut chime = false;
        let mut quarantine = true;
        let mut context_menu = false;
        let mut run_as_admin = false;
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
            &mut quarantine,
            &mut context_menu,
            &mut run_as_admin,
            false,
            ThemeSetting::System,
            UiLanguage::En,
            UiLanguage::En,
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
        let expected: [(SettingsCategory, &[&str]); 4] = [
            (
                SettingsCategory::General,
                &[
                    "Appearance",
                    "Theme",
                    "Classic BCU row tinting",
                    "Web search",
                    "Web search engine",
                    "Default browser (auto)",
                    "Explorer integration",
                    "Uninstall with RBU in Explorer",
                ],
            ),
            (
                SettingsCategory::Uninstall,
                &[
                    "Uninstall defaults",
                    "Quiet mode",
                    "Automatically end locking processes",
                    "Create restore point",
                    "Uninstall execution",
                    "Parallel non-MSI uninstallers",
                    "MSI installers always run one at a time.",
                    "Completion alerts",
                    "Flash taskbar when finished",
                    "Play completion chime",
                ],
            ),
            (
                SettingsCategory::LeftoversSafety,
                &[
                    "Registry cleanup",
                    "Clean up registry leftovers",
                    "Leftover scan depth",
                    "Safe",
                    "Moderate",
                    "Advanced",
                ],
            ),
            (
                SettingsCategory::PortableHooks,
                &[
                    "Portable app folders",
                    r"D:\Portable",
                    "Include subfolders",
                    "Maximum depth",
                    "Exclude folders",
                    "Old; Games/Skip",
                    "Remove",
                    "Add folder…",
                    "Uninstall hooks",
                    "Pre-uninstall command",
                    "Post-uninstall command",
                ],
            ),
        ];
        for theme_setting in THEMES {
            for (category, category_labels) in expected {
                let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                    preselect_category(ui.ctx(), category);
                    let mut open = true;
                    let mut prefs = WizardPreferences::default();
                    let mut tint = false;
                    let mut folders = vec![{
                        let mut folder = PortableFolderConfig::new(r"D:\Portable");
                        folder.include_subfolders = true;
                        folder.max_depth = 3;
                        folder.exclusions = vec!["Old".into(), "Games/Skip".into()];
                        folder
                    }];
                    let _ = show_modal(
                        ui.ctx(),
                        &mut open,
                        &mut prefs,
                        &mut tint,
                        &mut folders,
                        false,
                    );
                });
                let labels: Vec<String> =
                    texts(&shapes).into_iter().map(|(text, _)| text).collect();
                for expected in [
                    "Settings",
                    "General",
                    "Uninstall",
                    "Leftovers & Safety",
                    "Portable & Hooks",
                    "Done",
                ] {
                    assert!(
                        labels.iter().any(|label| label == expected),
                        "{theme_setting:?} {category:?}: missing {expected:?}"
                    );
                }
                for &expected in category_labels {
                    assert!(
                        labels.iter().any(|label| label == expected),
                        "{theme_setting:?} {category:?}: missing {expected:?}"
                    );
                }
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme_setting:?} {category:?}: clipped {:?}",
                    clipped_text(&shapes)
                );
            }
        }
    }

    #[test]
    fn add_folder_button_is_a_compact_secondary_action() {
        for theme_setting in THEMES {
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                preselect_category(ui.ctx(), SettingsCategory::PortableHooks);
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
            preselect_category(ui.ctx(), SettingsCategory::PortableHooks);
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut folders = vec![PortableFolderConfig::new(r"D:\Portable")];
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
            "Include subfolders",
            "Maximum depth",
            "Exclude folders",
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
    fn portable_folder_controls_fit_both_themes_and_target_viewports() {
        for theme_setting in THEMES {
            for (width, height) in [(1280.0, 800.0), (960.0, 600.0)] {
                let shapes = paint(width, height, theme_setting, |ui| {
                    let mut folders = vec![{
                        let mut folder = PortableFolderConfig::new(r"D:\Portable");
                        folder.include_subfolders = true;
                        folder.max_depth = 3;
                        folder.exclusions = vec!["Old".into(), "Games/Skip".into()];
                        folder
                    }];
                    let mut add = false;
                    let mut changed = false;
                    let tokens = *theme::tokens(ui);
                    show_portable_folders(
                        ui,
                        &mut folders,
                        false,
                        &mut add,
                        &mut changed,
                        &tokens,
                        UiLanguage::En,
                    );
                });
                let labels: Vec<String> =
                    texts(&shapes).into_iter().map(|(text, _)| text).collect();
                for expected in [
                    "Portable app folders",
                    r"D:\Portable",
                    "Include subfolders",
                    "Maximum depth",
                    "Exclude folders",
                    "Old; Games/Skip",
                ] {
                    assert!(
                        labels.iter().any(|label| label == expected),
                        "{theme_setting:?} {width}x{height}: missing {expected:?}"
                    );
                }
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme_setting:?} {width}x{height}: clipped {:?}",
                    clipped_text(&shapes)
                );
                assert!(text_past(&shapes, width).is_empty());
            }
        }
    }

    #[test]
    fn include_subfolders_toggle_updates_config_and_marks_changed() {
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
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0));
        let mut folders = vec![PortableFolderConfig::new(r"D:\Portable")];
        let mut add = false;
        let mut changed = false;
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let tokens = *theme::tokens(ui);
                    show_portable_folders(
                        ui,
                        &mut folders,
                        false,
                        &mut add,
                        &mut changed,
                        &tokens,
                        UiLanguage::En,
                    );
                },
            )
        };
        frame(vec![]);
        let output = frame(vec![]);
        let label = texts(&output.shapes)
            .into_iter()
            .find(|(text, _)| text == "Include subfolders")
            .expect("Include subfolders label paints")
            .1;
        let pos = label.center();
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![click(true)],
            vec![click(false)],
            vec![],
        ] {
            frame(events);
        }
        assert!(folders[0].include_subfolders);
        assert!(changed);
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
        preselect_category(&ctx, SettingsCategory::Uninstall);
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
        let pos = texts(&full.shapes)
            .into_iter()
            .find(|(text, _)| text == "Quiet mode")
            .map(|(_, rect)| rect.center())
            .expect("the Quiet mode row paints");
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

    /// The Quarantine undo toggle defaults on, sits in Leftovers & Safety with
    /// quiet copy, and a click persists the opt-out the wizard captures.
    #[test]
    fn clicking_keep_undo_copies_in_quarantine_persists_the_opt_out() {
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
        preselect_category(&ctx, SettingsCategory::LeftoversSafety);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0));
        let mut open = true;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut engine = SearchEngine::default();
        let mut folders = Vec::new();
        let mut parallel = 1;
        let mut pre = String::new();
        let mut post = String::new();
        let mut flash = true;
        let mut chime = false;
        let mut quarantine = true;
        let mut context_menu = false;
        let mut run_as_admin = false;
        let mut output = SettingsModalOutput::default();
        let mut paint =
            |events: Vec<egui::Event>, output: &mut SettingsModalOutput, quarantine: &mut bool| {
                let full = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(rect),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        *output = show(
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
                            &mut *quarantine,
                            &mut context_menu,
                            &mut run_as_admin,
                            false,
                            ThemeSetting::Light,
                            UiLanguage::En,
                            UiLanguage::En,
                        );
                    },
                );
                full.shapes
            };
        let mut shapes = Vec::new();
        for _ in 0..6 {
            shapes = paint(vec![], &mut output, &mut quarantine);
        }
        assert!(quarantine, "undo copies are kept by default");
        let painted = texts(&shapes);
        for label in [
            "Keep undo copies in Quarantine",
            "Lets you Restore all from Uninstall History. Quarantined copies use disk space until restored or deleted.",
        ] {
            assert!(
                painted.iter().any(|(text, _)| text == label),
                "{label:?} is not painted"
            );
        }
        assert!(clipped_text(&shapes).is_empty());
        let pos = painted
            .iter()
            .find(|(text, _)| text == "Keep undo copies in Quarantine")
            .expect("toggle label paints")
            .1
            .center();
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
            let _ = paint(events, &mut output, &mut quarantine);
            dirty_any |= output.dirty;
        }
        assert!(dirty_any);
        assert!(!quarantine, "clicking the toggle opts out of Quarantine");
        assert!(!output.quarantine_leftovers);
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
        let expected: [(SettingsCategory, &[&str]); 2] = [
            (
                SettingsCategory::Uninstall,
                &[
                    "Uninstall execution",
                    "Parallel non-MSI uninstallers",
                    "MSI installers always run one at a time.",
                    "Completion alerts",
                    "Flash taskbar when finished",
                    "Play completion chime",
                ],
            ),
            (
                SettingsCategory::PortableHooks,
                &[
                    "Uninstall hooks",
                    "Pre-uninstall command",
                    "Post-uninstall command",
                ],
            ),
        ];
        for theme in THEMES {
            for (category, category_labels) in expected {
                let shapes = paint(960.0, 720.0, theme, |ui| {
                    preselect_category(ui.ctx(), category);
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
                    let mut context_menu = false;
                    let mut quarantine = true;
                    let mut run_as_admin = false;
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
                        &mut quarantine,
                        &mut context_menu,
                        &mut run_as_admin,
                        false,
                        theme,
                        UiLanguage::En,
                        UiLanguage::En,
                    );
                });
                let labels: Vec<String> =
                    texts(&shapes).into_iter().map(|(text, _)| text).collect();
                for &expected in category_labels {
                    assert!(
                        labels.iter().any(|label| label == expected),
                        "{theme:?} {category:?}: missing {expected:?}"
                    );
                }
                if category == SettingsCategory::PortableHooks {
                    assert!(
                        labels
                            .iter()
                            .any(|label| label.contains("Pre-uninstall command:")),
                        "{theme:?}: invalid pre-hook must show inline warning"
                    );
                }
                assert!(
                    clipped_text(&shapes).is_empty(),
                    "{theme:?} {category:?}: clipped {:?}",
                    clipped_text(&shapes)
                );
            }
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

    #[test]
    fn invalid_hook_draft_is_never_committed_or_persisted_on_close() {
        use crate::test_support::texts;
        use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};

        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 720.0));
        let invalid = r"C:\rbu-missing-hook-program\tool.exe";
        let initial_pre = "powershell.exe -File before.ps1".to_string();
        let initial_post = "powershell.exe -File after.ps1".to_string();

        for target in ["pre", "post"] {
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
            preselect_category(&ctx, SettingsCategory::PortableHooks);

            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut engine = SearchEngine::default();
            let mut folders = Vec::new();
            let mut parallel = 1usize;
            let mut pre = initial_pre.clone();
            let mut post = initial_post.clone();
            let mut flash = true;
            let mut chime = false;
            let mut context_menu = false;
            let mut quarantine = true;

            let mut run = |ctx: &Context,
                           events: Vec<Event>|
             -> (egui::FullOutput, SettingsModalOutput, bool) {
                let mut output = SettingsModalOutput::default();
                let full = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(rect),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut run_as_admin = false;
                        output = show(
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
                            &mut quarantine,
                            &mut context_menu,
                            &mut run_as_admin,
                            false,
                            ThemeSetting::Light,
                            UiLanguage::En,
                            UiLanguage::En,
                        );
                    },
                );
                (full, output, open)
            };
            let pointer = |pressed: bool, pos: Pos2| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let key = |key: Key, modifiers: Modifiers| Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            };

            for _ in 0..4 {
                let _ = run(&ctx, vec![]);
            }
            let (first, _, _) = run(&ctx, vec![]);
            let target_text = if target == "pre" {
                &initial_pre
            } else {
                &initial_post
            };
            let painted_texts = texts(&first.shapes);
            let field_pos = painted_texts
                .iter()
                .find(|(text, _)| text == target_text)
                .map(|(_, rect)| rect.center())
                .unwrap_or_else(|| {
                    panic!(
                        "{target}: hook text field was not painted: {:?}",
                        painted_texts
                            .iter()
                            .map(|(text, _)| text.as_str())
                            .collect::<Vec<_>>()
                    )
                });

            let _ = run(&ctx, vec![Event::PointerMoved(field_pos)]);
            let _ = run(&ctx, vec![pointer(true, field_pos)]);
            let _ = run(&ctx, vec![pointer(false, field_pos)]);
            let _ = run(&ctx, vec![]);
            let _ = run(&ctx, vec![key(Key::A, Modifiers::COMMAND)]);
            let _ = run(&ctx, vec![]);
            let _ = run(&ctx, vec![Event::Paste(invalid.to_string())]);
            let _ = run(&ctx, vec![]);
            let (invalid_frame, invalid_output, still_open) = run(&ctx, vec![]);
            let labels: Vec<String> = texts(&invalid_frame.shapes)
                .into_iter()
                .map(|(text, _)| text)
                .collect();
            let prefix = if target == "pre" {
                "Pre-uninstall command:"
            } else {
                "Post-uninstall command:"
            };
            assert!(
                labels.iter().any(|label| label.starts_with(prefix)),
                "{target}: invalid hook must show inline validation feedback: {labels:?}"
            );
            assert!(
                !invalid_output.dirty,
                "{target}: an invalid hook draft must not mark settings dirty"
            );
            assert!(
                still_open,
                "{target}: invalid draft must keep Settings open"
            );
            assert_eq!(invalid_output.pre_uninstall_command, initial_pre);
            assert_eq!(invalid_output.post_uninstall_command, initial_post);

            // Done is disabled while invalid: clicking it must leave the modal open.
            let done_pos = texts(&invalid_frame.shapes)
                .into_iter()
                .find(|(text, _)| text == "Done")
                .map(|(_, rect)| rect.center())
                .expect("Done button painted");
            let _ = run(&ctx, vec![Event::PointerMoved(done_pos)]);
            let _ = run(&ctx, vec![pointer(true, done_pos)]);
            let _ = run(&ctx, vec![pointer(false, done_pos)]);
            let (_, _, open_after_done) = run(&ctx, vec![]);
            assert!(
                open_after_done,
                "{target}: Done must be disabled while the hook draft is invalid"
            );

            // Escape still dismisses, reverting the invalid draft to the saved hook.
            let (_, _, open_after_escape) = run(&ctx, vec![key(Key::Escape, Modifiers::NONE)]);
            assert!(
                !open_after_escape,
                "{target}: Escape must close Settings with an invalid draft"
            );
            let _ = run(&ctx, vec![]);
            drop(run);

            assert_eq!(pre, initial_pre, "{target}: invalid pre hook leaked");
            assert_eq!(post, initial_post, "{target}: invalid post hook leaked");
            assert!(rbu_core::validate_hook(Some(&pre), &rbu_core::RealFileSystem).is_ok());
            assert!(rbu_core::validate_hook(Some(&post), &rbu_core::RealFileSystem).is_ok());
        }
    }

    #[test]
    fn unclosed_hook_quote_drafts_show_inline_error_disable_done_and_never_persist() {
        use crate::test_support::texts;
        use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};

        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 720.0));
        let initial_pre = "powershell.exe -File before.ps1".to_string();
        let initial_post = "powershell.exe -File after.ps1".to_string();
        let pointer = |pressed: bool, pos: Pos2| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        for invalid in [r#""foo"#, r#"'foo"#, r#"""#, r#"C:\tools\hook.exe "arg"#] {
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
            preselect_category(&ctx, SettingsCategory::PortableHooks);
            ctx.data_mut(|data| {
                data.insert_temp(
                    Id::new(SETTINGS_MODAL_ID).with("pre-hook-draft"),
                    invalid.to_string(),
                );
            });

            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut engine = SearchEngine::default();
            let mut folders = Vec::new();
            let mut parallel = 1usize;
            let mut pre = initial_pre.clone();
            let mut post = initial_post.clone();
            let mut flash = true;
            let mut chime = false;
            let mut context_menu = false;
            let mut quarantine = true;
            let mut run = |ctx: &Context,
                           events: Vec<Event>|
             -> (egui::FullOutput, SettingsModalOutput, bool) {
                let mut output = SettingsModalOutput::default();
                let full = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(rect),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut run_as_admin = false;
                        output = show(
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
                            &mut quarantine,
                            &mut context_menu,
                            &mut run_as_admin,
                            false,
                            ThemeSetting::Light,
                            UiLanguage::En,
                            UiLanguage::En,
                        );
                    },
                );
                (full, output, open)
            };
            for _ in 0..4 {
                let _ = run(&ctx, vec![]);
            }
            let (invalid_frame, invalid_output, still_open) = run(&ctx, vec![]);
            let labels: Vec<String> = texts(&invalid_frame.shapes)
                .into_iter()
                .map(|(text, _)| text)
                .collect();
            assert!(
                labels.iter().any(|label| {
                    label.starts_with("Pre-uninstall command:")
                        && label.contains("unclosed quote in hook command")
                }),
                "{invalid:?}: missing explicit unclosed-quote inline error: {labels:?}"
            );
            assert!(
                still_open,
                "{invalid:?}: invalid draft must keep Settings open"
            );
            assert!(
                !invalid_output.dirty,
                "{invalid:?}: invalid draft must not mark settings dirty"
            );
            assert_eq!(invalid_output.pre_uninstall_command, initial_pre);
            assert_eq!(invalid_output.post_uninstall_command, initial_post);

            let done_pos = texts(&invalid_frame.shapes)
                .into_iter()
                .find(|(text, _)| text == "Done")
                .map(|(_, rect)| rect.center())
                .expect("Done button painted");
            let _ = run(&ctx, vec![Event::PointerMoved(done_pos)]);
            let _ = run(&ctx, vec![pointer(true, done_pos)]);
            let _ = run(&ctx, vec![pointer(false, done_pos)]);
            let (_, _, open_after_done) = run(&ctx, vec![]);
            assert!(
                open_after_done,
                "{invalid:?}: Done must stay disabled for an unclosed quote"
            );

            let (_, _, open_after_escape) = run(
                &ctx,
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            assert!(
                !open_after_escape,
                "{invalid:?}: Escape must close Settings"
            );
            let _ = run(&ctx, vec![]);
            drop(run);
            assert_eq!(pre, initial_pre, "{invalid:?}: invalid pre hook leaked");
            assert_eq!(post, initial_post, "{invalid:?}: invalid post hook leaked");
            assert!(rbu_core::validate_hook(Some(&pre), &rbu_core::RealFileSystem).is_ok());
            assert!(rbu_core::validate_hook(Some(&post), &rbu_core::RealFileSystem).is_ok());
        }
    }

    #[test]
    fn quoted_hook_path_with_spaces_is_valid_and_commits_on_done() {
        use crate::test_support::texts;
        use egui::{Event, PointerButton, Pos2, RawInput, Rect};

        let dir = tempfile::tempdir().unwrap();
        let program_dir = dir.path().join("Program Files");
        std::fs::create_dir_all(&program_dir).unwrap();
        let program = program_dir.join("tool.exe");
        std::fs::write(&program, b"MZ").unwrap();
        let command = format!("\"{}\" --flag", program.display());
        assert!(rbu_core::validate_hook(Some(&command), &rbu_core::RealFileSystem).is_ok());

        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 720.0));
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
        preselect_category(&ctx, SettingsCategory::PortableHooks);
        ctx.data_mut(|data| {
            data.insert_temp(
                Id::new(SETTINGS_MODAL_ID).with("pre-hook-draft"),
                command.clone(),
            );
        });

        let mut open = true;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut engine = SearchEngine::default();
        let mut folders = Vec::new();
        let mut parallel = 1usize;
        let mut pre = "powershell.exe -File before.ps1".to_string();
        let mut post = String::new();
        let mut flash = true;
        let mut chime = false;
        let mut context_menu = false;
        let mut quarantine = true;
        let mut run =
            |ctx: &Context, events: Vec<Event>| -> (egui::FullOutput, SettingsModalOutput, bool) {
                let mut output = SettingsModalOutput::default();
                let full = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(rect),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut run_as_admin = false;
                        output = show(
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
                            &mut quarantine,
                            &mut context_menu,
                            &mut run_as_admin,
                            false,
                            ThemeSetting::Light,
                            UiLanguage::En,
                            UiLanguage::En,
                        );
                    },
                );
                (full, output, open)
            };
        for _ in 0..4 {
            let _ = run(&ctx, vec![]);
        }
        let (frame, _, still_open) = run(&ctx, vec![]);
        assert!(still_open);
        let labels: Vec<String> = texts(&frame.shapes)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("unclosed quote in hook command")),
            "valid quoted path must not report an unclosed quote: {labels:?}"
        );
        let done_pos = texts(&frame.shapes)
            .into_iter()
            .find(|(text, _)| text == "Done")
            .map(|(_, rect)| rect.center())
            .expect("Done button painted");
        let pointer = |pressed: bool, pos: Pos2| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = run(&ctx, vec![Event::PointerMoved(done_pos)]);
        let _ = run(&ctx, vec![pointer(true, done_pos)]);
        let (_, release_output, open_after_release) = run(&ctx, vec![pointer(false, done_pos)]);
        let (_, _, open_after_followup) = run(&ctx, vec![]);
        drop(run);
        assert!(
            !open_after_release || !open_after_followup,
            "Done must close Settings for a valid quoted hook path"
        );
        assert!(release_output.dirty || pre == command);
        assert_eq!(pre, command);
        assert_eq!(post, String::new());
        assert!(rbu_core::validate_hook(Some(&pre), &rbu_core::RealFileSystem).is_ok());
    }

    #[test]
    fn combo_popup_is_an_opaque_raised_surface_in_both_themes() {
        fn collect_rects(shape: &egui::Shape, out: &mut Vec<egui::epaint::RectShape>) {
            match shape {
                egui::Shape::Rect(rect) => out.push(rect.clone()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect_rects(shape, out);
                    }
                }
                _ => {}
            }
        }

        for theme_setting in THEMES {
            let ctx = Context::default();
            crate::theme::install_fonts(&ctx);
            let mut applied_theme = None;
            let mut applied_dark = None;
            crate::theme::apply(&ctx, theme_setting, &mut applied_theme, &mut applied_dark);
            ctx.all_styles_mut(|style| style.animation_time = 0.2);

            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut engine = SearchEngine::default();
            let mut folders = Vec::new();
            let mut time = 0.0_f64;
            let mut run = |events: Vec<egui::Event>| {
                time += 0.05;
                let mut parallel = 1;
                let mut pre = String::new();
                let mut post = String::new();
                let mut flash = true;
                let mut chime = false;
                let mut context_menu = false;
                let mut quarantine = true;
                let mut run_as_admin = false;
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(960.0, 720.0),
                        )),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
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
                            &mut quarantine,
                            &mut context_menu,
                            &mut run_as_admin,
                            false,
                            theme_setting,
                            UiLanguage::En,
                            UiLanguage::En,
                        );
                    },
                )
                .shapes
            };

            let mut settled = Vec::new();
            for _ in 0..6 {
                settled = run(Vec::new());
            }
            let combo = texts(&settled)
                .into_iter()
                .find(|(text, _)| text == SearchEngine::default().label(UiLanguage::En))
                .map(|(_, rect)| rect.center())
                .expect("settings search-engine combo paints");
            let _ = run(vec![egui::Event::PointerMoved(combo)]);
            let _ = run(vec![egui::Event::PointerButton {
                pos: combo,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            let release = run(vec![egui::Event::PointerButton {
                pos: combo,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            let opened = run(Vec::new());
            let painted = texts(&opened);
            painted
                .iter()
                .find(|(text, _)| text == "Google")
                .unwrap_or_else(|| {
                    panic!(
                        "{theme_setting:?}: popup did not paint: {:?}",
                        painted.iter().map(|(text, _)| text).collect::<Vec<_>>()
                    )
                });
            for option in ["Google", "DuckDuckGo", "Brave", "Bing"] {
                assert!(
                    painted.iter().any(|(text, _)| text == option),
                    "{theme_setting:?}: missing {option:?}"
                );
            }

            let tokens = crate::theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let mut closed_rects = Vec::new();
            for clipped in &settled {
                collect_rects(&clipped.shape, &mut closed_rects);
            }
            let combo_surface = closed_rects
                .into_iter()
                .filter(|rect| {
                    rect.rect.contains(combo)
                        && rect.corner_radius.nw == 4
                        && rect.rect.width() <= 300.0
                        && rect.rect.height() <= 40.0
                })
                .max_by(|a, b| a.rect.width().total_cmp(&b.rect.width()))
                .expect("combo button surface");
            assert_eq!(combo_surface.fill, tokens.raised, "{theme_setting:?}");
            assert_eq!(combo_surface.fill.a(), 255, "{theme_setting:?}");
            assert_eq!(combo_surface.stroke.width, 1.0, "{theme_setting:?}");
            assert_eq!(
                combo_surface.stroke.color, tokens.control_border_hover,
                "{theme_setting:?}"
            );

            let mut saw_popup = false;
            for (frame, shapes) in [("release", &release), ("opened", &opened)] {
                let frame_texts = texts(shapes);
                let Some(google) = frame_texts
                    .iter()
                    .find(|(text, _)| text == "Google")
                    .map(|(_, rect)| *rect)
                else {
                    continue;
                };
                let mut rects = Vec::new();
                for clipped in shapes {
                    collect_rects(&clipped.shape, &mut rects);
                }
                let popup = rects
                    .into_iter()
                    .filter(|rect| {
                        rect.rect.contains(google.center())
                            && rect.corner_radius.nw == 6
                            && rect.rect.width() <= 300.0
                            && rect.rect.height() >= 100.0
                            && rect.stroke.width > 0.0
                    })
                    .max_by(|a, b| a.rect.width().total_cmp(&b.rect.width()))
                    .unwrap_or_else(|| panic!("{theme_setting:?}: {frame} popup surface"));
                assert_eq!(popup.fill, tokens.raised, "{theme_setting:?} {frame}");
                assert_eq!(popup.fill.a(), 255, "{theme_setting:?} {frame}");
                assert_eq!(popup.stroke.width, 1.0, "{theme_setting:?} {frame}");
                assert_eq!(
                    popup.stroke.color, tokens.control_border_hover,
                    "{theme_setting:?} {frame}"
                );
                saw_popup = true;
            }
            assert!(saw_popup, "{theme_setting:?}: popup never painted");
        }
    }

    #[test]
    fn junk_depth_options_paint_in_both_themes() {
        for theme_setting in THEMES {
            let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                preselect_category(ui.ctx(), SettingsCategory::LeftoversSafety);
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
            for expected in ["Leftover scan depth", "Safe", "Moderate", "Advanced"] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "{theme_setting:?}: missing {expected:?}"
                );
            }
            assert!(clipped_text(&shapes).is_empty());
        }
    }

    #[test]
    fn clicking_advanced_depth_updates_preferences() {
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
        preselect_category(&ctx, SettingsCategory::LeftoversSafety);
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
        let full = full.expect("warm-up frames");
        let pos = texts(&full.shapes)
            .into_iter()
            .find(|(text, _)| text == "Advanced")
            .map(|(_, rect)| rect.center())
            .expect("Advanced option paints");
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
        assert_eq!(prefs.junk_scan_depth, JunkScanDepth::Advanced);
        assert_eq!(output.preferences.junk_scan_depth, JunkScanDepth::Advanced);
        assert!(open);
    }

    #[test]
    fn language_selector_offers_every_endonym_and_updates_the_draft() {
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
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 600.0));
        let open_state = std::cell::Cell::new(true);
        let pending_language = std::cell::Cell::new(None::<UiLanguage>);
        let last_language = std::cell::Cell::new(UiLanguage::En);
        let dirty_seen = std::cell::Cell::new(false);
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut engine = SearchEngine::default();
        let mut folders = Vec::new();
        let mut parallel = 1usize;
        let mut pre = String::new();
        let mut post = String::new();
        let mut flash = true;
        let mut chime = false;
        let mut quarantine = true;
        let mut context_menu = false;
        let mut run_as_admin = false;
        let mut run = |events: Vec<egui::Event>| -> (egui::FullOutput, bool) {
            let mut open = open_state.get();
            let language = pending_language.get().unwrap_or(UiLanguage::En);
            let full = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let output = show(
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
                        &mut quarantine,
                        &mut context_menu,
                        &mut run_as_admin,
                        false,
                        ThemeSetting::Light,
                        language,
                        UiLanguage::En,
                    );
                    last_language.set(output.language);
                    if output.dirty {
                        dirty_seen.set(true);
                        if output.language != language {
                            pending_language.set(Some(output.language));
                        }
                    }
                },
            );
            open_state.set(open);
            (full, open)
        };

        let (mut frame, mut open) = run(Vec::new());
        for _ in 0..3 {
            let (next, still_open) = run(Vec::new());
            frame = next;
            open = still_open;
        }
        assert!(open);
        assert!(has_text(&frame.shapes, "Language"));
        assert!(has_text(&frame.shapes, UiLanguage::En.endonym()));

        let (next, still_open) = click_text(&mut run, &frame.shapes, UiLanguage::En.endonym());
        frame = next;
        open = still_open;
        assert!(open);
        for &language in crate::i18n::ALL {
            assert!(
                has_text(&frame.shapes, language.endonym()),
                "language selector is missing {:?}",
                language.endonym()
            );
        }
        let clipped = clipped_text(&frame.shapes);
        assert!(
            clipped.is_empty(),
            "open language selector at 960x600 clipped: {clipped:?}"
        );
        let past = text_past(&frame.shapes, 960.0);
        assert!(
            past.is_empty(),
            "open language selector at 960x600 paints outside the viewport: {past:?}"
        );

        let (next, still_open) = click_text(&mut run, &frame.shapes, UiLanguage::Ru.endonym());
        frame = next;
        open = still_open;
        assert!(open);
        assert_eq!(last_language.get(), UiLanguage::Ru);
        assert_eq!(pending_language.get(), Some(UiLanguage::Ru));
        assert!(
            dirty_seen.get(),
            "changing the language must mark Settings dirty"
        );
        assert!(has_text(&frame.shapes, UiLanguage::Ru.endonym()));
        assert!(!has_text(&frame.shapes, UiLanguage::En.endonym()));
    }

    fn has_text(shapes: &[egui::epaint::ClippedShape], label: &str) -> bool {
        texts(shapes).iter().any(|(text, _)| text == label)
    }

    fn painted_text_rect(shapes: &[egui::epaint::ClippedShape], label: &str) -> egui::Rect {
        texts(shapes)
            .into_iter()
            .find(|(text, _)| text == label)
            .map(|(_, rect)| rect)
            .unwrap_or_else(|| panic!("missing painted text {label:?}"))
    }

    fn modal_card(shapes: &[egui::epaint::ClippedShape]) -> egui::Rect {
        rects_with_radius(shapes, 8)
            .into_iter()
            .filter(|rect| rect.width() > 200.0 && rect.height() > 150.0)
            .max_by(|a, b| (a.width() * a.height()).total_cmp(&(b.width() * b.height())))
            .expect("settings modal card paints")
    }

    fn click_events(pos: egui::Pos2) -> [Vec<egui::Event>; 3] {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        [
            vec![egui::Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
        ]
    }

    fn click_text(
        run: &mut impl FnMut(Vec<egui::Event>) -> (egui::FullOutput, bool),
        shapes: &[egui::epaint::ClippedShape],
        label: &str,
    ) -> (egui::FullOutput, bool) {
        let pos = painted_text_rect(shapes, label).center();
        let (mut frame, mut still_open) = run(Vec::new());
        for events in click_events(pos) {
            let (next, open) = run(events);
            frame = next;
            still_open = open;
        }
        for _ in 0..2 {
            let (next, open) = run(Vec::new());
            frame = next;
            still_open = open;
        }
        (frame, still_open)
    }

    #[test]
    fn portable_folders_empty_state_paints_in_both_themes() {
        for theme_setting in THEMES {
            let shapes = paint(960.0, 720.0, theme_setting, |ui| {
                preselect_category(ui.ctx(), SettingsCategory::PortableHooks);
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
            assert!(has_text(&shapes, "No custom portable folders yet."));
            assert!(clipped_text(&shapes).is_empty());
        }
    }

    #[test]
    fn settings_category_tabs_switch_content_and_remember_in_session() {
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
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let open_state = std::cell::Cell::new(true);
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut folders = vec![{
            let mut folder = PortableFolderConfig::new(r"D:\Portable");
            folder.include_subfolders = true;
            folder.max_depth = 3;
            folder.exclusions = vec!["Old".into(), "Games/Skip".into()];
            folder
        }];
        let mut run = |events: Vec<egui::Event>| -> (egui::FullOutput, bool) {
            let mut open = open_state.get();
            let full = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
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
            open_state.set(open);
            (full, open)
        };
        let (mut frame, mut still_open) = run(Vec::new());
        for _ in 0..3 {
            let (next, open) = run(Vec::new());
            frame = next;
            still_open = open;
        }
        assert!(still_open);
        assert!(has_text(&frame.shapes, "Theme"));
        for expected in [
            "General",
            "Uninstall",
            "Leftovers & Safety",
            "Portable & Hooks",
        ] {
            assert!(has_text(&frame.shapes, expected));
        }

        let (next, open) = click_text(&mut run, &frame.shapes, "Uninstall");
        frame = next;
        still_open = open;
        assert!(still_open);
        assert!(has_text(&frame.shapes, "Quiet mode"));
        assert!(!has_text(&frame.shapes, "Theme"));

        let (next, open) = run(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        frame = next;
        still_open = open;
        assert!(!still_open, "Escape must close the Settings modal");
        open_state.set(true);
        for _ in 0..2 {
            let (next, open) = run(Vec::new());
            frame = next;
            still_open = open;
        }
        assert!(still_open);
        assert!(
            has_text(&frame.shapes, "Quiet mode"),
            "the active category must be remembered while the session is open"
        );

        let (next, open) = click_text(&mut run, &frame.shapes, "Leftovers & Safety");
        frame = next;
        still_open = open;
        assert!(still_open);
        assert!(has_text(&frame.shapes, "Leftover scan depth"));
        assert!(!has_text(&frame.shapes, "Quiet mode"));

        let (next, open) = click_text(&mut run, &frame.shapes, "Portable & Hooks");
        frame = next;
        still_open = open;
        assert!(still_open);
        for expected in [
            "Portable app folders",
            r"D:\Portable",
            "Include subfolders",
            "Maximum depth",
            "Exclude folders",
            "Old; Games/Skip",
            "Remove",
            "Add folder…",
            "Uninstall hooks",
            "Pre-uninstall command",
            "Post-uninstall command",
        ] {
            assert!(
                has_text(&frame.shapes, expected),
                "Portable & Hooks missing {expected:?}"
            );
        }
        assert!(clipped_text(&frame.shapes).is_empty());

        let (next, open) = click_text(&mut run, &frame.shapes, "General");
        frame = next;
        still_open = open;
        for expected in [
            "Theme",
            "Classic BCU row tinting",
            "Web search engine",
            "Uninstall with RBU in Explorer",
        ] {
            assert!(has_text(&frame.shapes, expected));
        }
        assert!(!has_text(&frame.shapes, "Quiet mode"));
        assert!(still_open);
        let (_, open_after_close) = click_text(&mut run, &frame.shapes, "×");
        assert!(
            !open_after_close,
            "the header close button must close the Settings modal"
        );
    }

    #[test]
    fn settings_modal_stays_inside_viewport_at_target_sizes() {
        for theme_setting in THEMES {
            for (viewport_w, viewport_h, scale) in [
                (1280.0_f32, 800.0_f32, 1.0_f32),
                (960.0, 600.0, 1.0),
                (640.0, 400.0, 1.5),
            ] {
                let viewport =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(viewport_w, viewport_h));
                let expected_size = modal_size(viewport);
                for category in SettingsCategory::ALL {
                    let shapes =
                        paint_at_scale(viewport_w, viewport_h, theme_setting, scale, |ui| {
                            preselect_category(ui.ctx(), category);
                            let mut open = true;
                            let mut prefs = WizardPreferences::default();
                            let mut tint = false;
                            let mut folders = vec![{
                                let mut folder = PortableFolderConfig::new(r"D:\Portable");
                                folder.include_subfolders = true;
                                folder.max_depth = 3;
                                folder.exclusions = vec!["Old".into(), "Games/Skip".into()];
                                folder
                            }];
                            let _ = show_modal(
                                ui.ctx(),
                                &mut open,
                                &mut prefs,
                                &mut tint,
                                &mut folders,
                                false,
                            );
                        });
                    let card = modal_card(&shapes);
                    let context = format!(
                        "{theme_setting:?} {viewport_w}x{viewport_h}@{scale}x {category:?}"
                    );
                    assert!(
                        card.width() <= viewport_w - 32.0 + 0.5,
                        "{context}: modal width {} leaves less than 32px margin",
                        card.width()
                    );
                    assert!(
                        card.height() <= viewport_h - 32.0 + 0.5,
                        "{context}: modal height {} leaves less than 32px margin",
                        card.height()
                    );
                    assert!(
                        (card.width() - expected_size.x).abs() <= 2.0
                            && (card.height() - expected_size.y).abs() <= 2.0,
                        "{context}: modal is {:?}, expected {expected_size:?}",
                        card.size()
                    );
                    assert!(
                        card.left() >= 0.0
                            && card.top() >= 0.0
                            && card.right() <= viewport_w
                            && card.bottom() <= viewport_h,
                        "{context}: modal escapes viewport: {card:?}"
                    );

                    let title = painted_text_rect(&shapes, "Settings");
                    assert!(
                        title.top() >= card.top()
                            && title.bottom() <= card.top() + HEADER_HEIGHT + 0.5,
                        "{context}: header title is not pinned in the header band: {title:?}"
                    );
                    let done = painted_text_rect(&shapes, "Done");
                    assert!(
                        done.top() >= card.bottom() - FOOTER_HEIGHT - 0.5
                            && done.bottom() <= card.bottom() + 0.5,
                        "{context}: Done is not pinned in the footer band: {done:?}"
                    );
                    assert!(
                        clipped_text(&shapes).is_empty(),
                        "{context}: clipped text {:?}",
                        clipped_text(&shapes)
                    );
                    for (label, text_rect) in texts(&shapes) {
                        assert!(
                            text_rect.left() >= card.left() - 0.5
                                && text_rect.right() <= card.right() + 0.5,
                            "{context}: {label:?} escapes the card horizontally: {text_rect:?}"
                        );
                    }
                    for clipped in &shapes {
                        let bounds = clipped.shape.visual_bounding_rect();
                        if !bounds.width().is_finite() || !bounds.height().is_finite() {
                            continue;
                        }
                        if bounds.width() >= viewport_w - 1.0 && bounds.height() >= viewport_h - 1.0
                        {
                            continue;
                        }
                        assert!(
                            bounds.left() >= card.left() - 2.0
                                && bounds.right() <= card.right() + 2.0,
                            "{context}: a control escapes the card horizontally: {bounds:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn settings_modal_collapses_navigation_below_540px() {
        for theme_setting in THEMES {
            let shapes = paint(500.0, 600.0, theme_setting, |ui| {
                preselect_category(ui.ctx(), SettingsCategory::General);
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
            let card = modal_card(&shapes);
            assert!(
                card.width() < NAV_RAIL_COLLAPSE_WIDTH,
                "{theme_setting:?}: compact modal width {} did not collapse the rail",
                card.width()
            );
            for expected in [
                "General",
                "Uninstall",
                "Leftovers & Safety",
                "Portable & Hooks",
                "Theme",
            ] {
                assert!(
                    has_text(&shapes, expected),
                    "{theme_setting:?}: compact navigation missing {expected:?}"
                );
            }
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: compact navigation clipped {:?}",
                clipped_text(&shapes)
            );
        }
    }

    #[test]
    fn settings_header_and_footer_stay_pinned_while_content_scrolls() {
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
        preselect_category(&ctx, SettingsCategory::PortableHooks);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 400.0));
        let mut open = true;
        let mut prefs = WizardPreferences::default();
        let mut tint = false;
        let mut folders = vec![{
            let mut folder = PortableFolderConfig::new(r"D:\Portable");
            folder.include_subfolders = true;
            folder.max_depth = 3;
            folder.exclusions = vec!["Old".into(), "Games/Skip".into()];
            folder
        }];
        let mut run = |events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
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
            )
        };
        for _ in 0..3 {
            let _ = run(Vec::new());
        }
        let before = run(Vec::new());
        let card = modal_card(&before.shapes);
        let title_before = painted_text_rect(&before.shapes, "Settings");
        let done_before = painted_text_rect(&before.shapes, "Done");
        let anchor_before = painted_text_rect(&before.shapes, "Maximum depth");
        let pointer = egui::Pos2::new(card.right() - 90.0, card.top() + HEADER_HEIGHT + 90.0);
        let scroll = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -80.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = run(vec![egui::Event::PointerMoved(pointer), scroll.clone()]);
        let after = run(vec![egui::Event::PointerMoved(pointer), scroll]);
        let title_after = painted_text_rect(&after.shapes, "Settings");
        let done_after = painted_text_rect(&after.shapes, "Done");
        let anchor_after = painted_text_rect(&after.shapes, "Maximum depth");
        assert!(
            (title_after.top() - title_before.top()).abs() <= 0.5
                && (title_after.left() - title_before.left()).abs() <= 0.5,
            "header moved while scrolling: {title_before:?} -> {title_after:?}"
        );
        assert!(
            (done_after.top() - done_before.top()).abs() <= 0.5
                && (done_after.left() - done_before.left()).abs() <= 0.5,
            "footer moved while scrolling: {done_before:?} -> {done_after:?}"
        );
        assert!(
            anchor_after.center().y < anchor_before.center().y - 20.0,
            "content did not scroll: {anchor_before:?} -> {anchor_after:?}"
        );
    }

    fn srgb_channel(value: u8) -> f32 {
        let value = f32::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(color: Color32) -> f32 {
        0.2126 * srgb_channel(color.r())
            + 0.7152 * srgb_channel(color.g())
            + 0.0722 * srgb_channel(color.b())
    }

    fn contrast_ratio(first: Color32, second: Color32) -> f32 {
        let first = relative_luminance(first);
        let second = relative_luminance(second);
        let (light, dark) = if first > second {
            (first, second)
        } else {
            (second, first)
        };
        (light + 0.05) / (dark + 0.05)
    }

    fn composite_over(foreground: Color32, background: Color32) -> Color32 {
        let alpha = f32::from(foreground.a()) / 255.0;
        let mix = |front: u8, back: u8| -> u8 {
            (f32::from(front) * alpha + f32::from(back) * (1.0 - alpha)).round() as u8
        };
        Color32::from_rgb(
            mix(foreground.r(), background.r()),
            mix(foreground.g(), background.g()),
            mix(foreground.b(), background.b()),
        )
    }

    #[test]
    fn settings_palette_meets_wcag_aa_in_both_themes() {
        for dark in [false, true] {
            let tokens = theme::tokens_for(dark);
            let hover_surface = composite_over(tokens.overlay_hover, tokens.surface);
            let pairs = [
                ("body text on surface", tokens.text, tokens.surface, 4.5),
                (
                    "active nav text on accent_soft",
                    tokens.text,
                    tokens.accent_soft,
                    4.5,
                ),
                (
                    "idle nav text on surface",
                    tokens.text_muted,
                    tokens.surface,
                    4.5,
                ),
                (
                    "idle nav text on hover",
                    tokens.text_muted,
                    hover_surface,
                    4.5,
                ),
                (
                    "helper text on surface",
                    tokens.text_faint,
                    tokens.surface,
                    4.5,
                ),
                (
                    "active nav rail",
                    tokens.accent_text,
                    tokens.accent_soft,
                    3.0,
                ),
                ("focus ring on surface", tokens.focus, tokens.surface, 3.0),
                ("primary button", Color32::WHITE, tokens.accent, 4.5),
                (
                    "primary button hover",
                    Color32::WHITE,
                    tokens.accent_hover,
                    4.5,
                ),
            ];
            for (name, foreground, background, minimum) in pairs {
                let ratio = contrast_ratio(foreground, background);
                assert!(
                    ratio >= minimum,
                    "{name} ({}) is {ratio:.2}:1 in {} theme, needs {minimum}:1",
                    if dark { "dark" } else { "light" },
                    if dark { "dark" } else { "light" }
                );
            }
        }
    }

    #[test]
    fn settings_navigation_paints_fluent_tokens_in_both_themes() {
        for theme_setting in THEMES {
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let shapes = paint(1280.0, 800.0, theme_setting, |ui| {
                preselect_category(ui.ctx(), SettingsCategory::General);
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
            let general = painted_text_rect(&shapes, "General");
            assert!(
                text_runs(&shapes, "General")
                    .iter()
                    .any(|run| run.is_exactly(tokens.text)),
                "{theme_setting:?}: active nav text is not tokens.text"
            );
            assert!(
                text_runs(&shapes, "Uninstall")
                    .iter()
                    .any(|run| run.is_exactly(tokens.text_muted)),
                "{theme_setting:?}: idle nav text is not tokens.text_muted"
            );
            let active_fill = shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => {
                    rect.fill == tokens.accent_soft && rect.rect.contains(general.center())
                }
                _ => false,
            });
            assert!(
                active_fill,
                "{theme_setting:?}: active nav item has no accent_soft fill"
            );
            let rail = shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => {
                    rect.fill == tokens.accent_text
                        && (rect.rect.width() - 3.0).abs() <= 0.1
                        && rect
                            .rect
                            .contains(egui::pos2(rect.rect.left() + 1.0, general.center().y))
                }
                _ => false,
            });
            assert!(
                rail,
                "{theme_setting:?}: active nav item has no 3px accent_text rail"
            );
            assert!(
                hairline_rects(&shapes)
                    .iter()
                    .any(|(_, color)| *color == tokens.divider && is_opaque(*color)),
                "{theme_setting:?}: no opaque tokens.divider hairline"
            );
            let active_semibold = shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "General" => {
                    text.galley.job.sections.first().is_some_and(|section| {
                        section.format.font_id.family == theme::semibold_family()
                    })
                }
                _ => false,
            });
            assert!(
                active_semibold,
                "{theme_setting:?}: active nav label is not semibold"
            );
        }
    }

    #[test]
    fn settings_nav_keyboard_focus_paints_focus_ring() {
        for theme_setting in THEMES {
            let ctx = Context::default();
            crate::theme::install_fonts(&ctx);
            let mut applied_theme = None;
            let mut applied_dark = None;
            crate::theme::apply(&ctx, theme_setting, &mut applied_theme, &mut applied_dark);
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
            preselect_category(&ctx, SettingsCategory::General);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
            let mut open = true;
            let mut prefs = WizardPreferences::default();
            let mut tint = false;
            let mut folders = Vec::new();
            let mut run = |events: Vec<egui::Event>| -> Vec<egui::epaint::ClippedShape> {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(rect),
                        events,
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
                )
                .shapes
            };
            let mut shapes = run(Vec::new());
            for _ in 0..3 {
                shapes = run(Vec::new());
            }
            let general = painted_text_rect(&shapes, "General");
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            let tab = egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: Some(egui::Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let mut focused = false;
            for _ in 0..8 {
                shapes = run(vec![tab.clone()]);
                focused = shapes.iter().any(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => {
                        (rect.stroke.width - 1.5).abs() < 0.01
                            && rect.stroke.color == tokens.focus
                            && rect.rect.contains(general.center())
                    }
                    _ => false,
                });
                if focused {
                    break;
                }
            }
            assert!(
                focused,
                "{theme_setting:?}: keyboard focus never painted the 1.5px nav focus ring"
            );
        }
    }

    #[test]
    fn backdrop_click_closes_the_settings_modal() {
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
        let mut run = |events: Vec<egui::Event>| {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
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
        };
        for _ in 0..3 {
            run(Vec::new());
        }
        for events in click_events(egui::Pos2::new(8.0, 8.0)) {
            run(events);
        }
        run(Vec::new());
        assert!(!open, "clicking the backdrop must close the Settings modal");
    }

    #[test]
    fn privileges_section_renders_toggles_and_shows_restart_button_when_unelevated() {
        for theme_setting in THEMES {
            for (run_as_admin_initial, elevated, expect_button) in [
                (false, false, false),
                (true, false, true),
                (true, true, false),
            ] {
                let ctx = Context::default();
                crate::theme::install_fonts(&ctx);
                let mut applied_theme = None;
                let mut applied_dark = None;
                crate::theme::apply(&ctx, theme_setting, &mut applied_theme, &mut applied_dark);
                ctx.all_styles_mut(|style| style.animation_time = 0.0);
                preselect_category(&ctx, SettingsCategory::General);
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0));
                let mut open = true;
                let mut prefs = WizardPreferences::default();
                let mut tint = false;
                let mut engine = SearchEngine::default();
                let mut folders = Vec::new();
                let mut parallel = 1usize;
                let mut pre = String::new();
                let mut post = String::new();
                let mut flash = true;
                let mut chime = false;
                let mut quarantine = true;
                let mut context_menu = false;
                let mut run_as_admin = run_as_admin_initial;
                let mut run = |events: Vec<egui::Event>| {
                    let mut output = SettingsModalOutput::default();
                    let full = ctx.run_ui(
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
                                &mut engine,
                                &mut folders,
                                false,
                                &mut parallel,
                                &mut pre,
                                &mut post,
                                &mut flash,
                                &mut chime,
                                &mut quarantine,
                                &mut context_menu,
                                &mut run_as_admin,
                                elevated,
                                theme_setting,
                                UiLanguage::En,
                                UiLanguage::En,
                            );
                        },
                    );
                    (full, output)
                };
                for _ in 0..3 {
                    let _ = run(Vec::new());
                }
                let (before, _) = run(Vec::new());
                let card = modal_card(&before.shapes);
                let pointer =
                    egui::Pos2::new(card.right() - 90.0, card.top() + HEADER_HEIGHT + 90.0);
                let scroll = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -400.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                };
                for _ in 0..3 {
                    let _ = run(vec![egui::Event::PointerMoved(pointer), scroll.clone()]);
                }
                let (after, _) = run(vec![egui::Event::PointerMoved(pointer)]);
                let labels: Vec<String> = texts(&after.shapes)
                    .into_iter()
                    .map(|(text, _)| text)
                    .collect();
                assert!(
                    labels.iter().any(|label| label == "Privileges"),
                    "{theme_setting:?}: missing Privileges header: {labels:?}"
                );
                assert!(
                    labels
                        .iter()
                        .any(|label| label == "Always launch as administrator"),
                    "{theme_setting:?}: missing Always launch as administrator toggle: {labels:?}"
                );
                assert!(
                    clipped_text(&after.shapes).is_empty(),
                    "{theme_setting:?}: clipped text in Privileges section: {:?}",
                    clipped_text(&after.shapes)
                );
                let button_pos = texts(&after.shapes)
                    .into_iter()
                    .find(|(text, _)| text == "Restart as admin now")
                    .map(|(_, rect)| rect.center());
                assert_eq!(
                    button_pos.is_some(),
                    expect_button,
                    "{theme_setting:?}: run_as_admin={run_as_admin_initial}, elevated={elevated}"
                );
                if let Some(pos) = button_pos {
                    let mut triggered = false;
                    for events in click_events(pos) {
                        let (_, out) = run(events);
                        triggered |= out.restart_as_admin;
                    }
                    assert!(
                        triggered,
                        "{theme_setting:?}: clicking Restart as admin now must set restart_as_admin"
                    );
                }
            }
        }
    }
}
