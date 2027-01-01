//! Startup chrome: the action toolbar, warning banner, loading card, and empty
//! states. Search and filters live in the collapsible left sidebar.

use super::*;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::ui::toolbar::{rescan_button, sidebar_toggle_button};

/// What the command bar asked the view to apply after the paint.
#[derive(Default)]
pub(super) struct BarOutput {
    pub rescan: bool,
    pub uninstall: bool,
    pub action: Option<BulkAction>,
    pub restart_as_admin: bool,
    pub toggle_sidebar: bool,
}

pub(super) fn loading_card(ui: &mut Ui, tokens: &theme::Tokens, lang: UiLanguage) {
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(6)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(i18n::t(lang, TextKey::CommonLoadingStartupEntries))
                        .size(12.0)
                        .color(tokens.text_muted),
                );
            });
        });
}

pub(super) fn warnings(
    ui: &mut Ui,
    listing: &StartupListing,
    warning_ids: &BTreeSet<String>,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) -> bool {
    let missing: Vec<&StartupEntry> = listing
        .entries
        .iter()
        .filter(|entry| warning_ids.contains(&entry.id))
        .collect();
    let total = listing.failures.len() + missing.len();
    if total == 0 {
        return false;
    }
    egui::Frame::new()
        .fill(tokens.warning_soft)
        .stroke(egui::Stroke::new(1.0, tokens.warning_border))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(i18n::fill(
                    lang,
                    TextKey::StartupChromeStartupWarnings,
                    &[("total", &total.to_string())],
                ))
                .size(12.0)
                .strong()
                .color(tokens.warning),
            )
            .id_salt("startup-warnings")
            .default_open(false)
            .show_background(false)
            .show(ui, |ui| {
                for failure in &listing.failures {
                    ui.label(
                        RichText::new(i18n::fill(
                            lang,
                            TextKey::EventsText,
                            &[
                                ("name", (failure.source.label())),
                                ("0", &(failure.message).to_string()),
                            ],
                        ))
                        .size(12.0)
                        .color(tokens.text),
                    );
                }
                for entry in &missing {
                    let target = entry
                        .missing_target
                        .clone()
                        .or_else(|| rbu_core::util::exe_path_from_command(&entry.command));
                    let reason = match target {
                        Some(path) => i18n::fill(
                            lang,
                            TextKey::StartupChromeTargetNotFound,
                            &[
                                ("0", &(entry.name).to_string()),
                                ("1", &(path.display()).to_string()),
                            ],
                        ),
                        None => i18n::fill(
                            lang,
                            TextKey::StartupChromeMissingStartupCommand,
                            &[("0", &(entry.name).to_string())],
                        ),
                    };
                    ui.label(RichText::new(reason).size(12.0).color(tokens.text));
                }
            });
        });
    true
}

/// Applications-style action bar: the sidebar collapse toggle on the left and
/// the Startup actions right-aligned, matching the Applications toolbars.
pub(super) fn toolbar(
    ui: &mut Ui,
    state: &mut StartupUiState,
    plan: &BulkPlan,
    sidebar_collapsed: bool,
    owner: Option<&str>,
    lang: UiLanguage,
) -> BarOutput {
    let mut output = BarOutput::default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if sidebar_toggle_button(ui, sidebar_collapsed, lang).clicked() {
            output.toggle_sidebar = true;
        }
        action_cluster(ui, state, plan, owner, &mut output, lang);
    });

    if plan.skipped > 0 {
        elevation_notice(ui, plan, &mut output, lang);
    }
    output
}

fn action_cluster(
    ui: &mut Ui,
    state: &mut StartupUiState,
    plan: &BulkPlan,
    owner: Option<&str>,
    output: &mut BarOutput,
    lang: UiLanguage,
) {
    let selected = state.selection.count();
    let busy = state.busy;
    let blocked = selected > 0 && plan.is_empty();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let label = if selected == 1 {
            i18n::t(lang, TextKey::CommonRemoveEntry).to_owned()
        } else if selected > 0 {
            i18n::fill(
                lang,
                TextKey::StartupChromeRemoveEntries,
                &[("selected", &selected.to_string())],
            )
        } else {
            i18n::t(lang, TextKey::CommonRemoveEntries).to_owned()
        };
        let delete = ui
            .add_enabled_ui(!busy && selected > 0 && !blocked, |ui| {
                danger_button(ui, label)
            })
            .inner;
        let delete = if blocked {
            delete.on_disabled_hover_text(machine_elevation_reason(lang))
        } else if selected == 0 {
            delete.on_disabled_hover_text(i18n::t(
                lang,
                TextKey::StartupChromeSelectStartupEntriesToRemove,
            ))
        } else {
            delete.on_hover_text(i18n::t(
                lang,
                TextKey::StartupChromeReviewRemovalOfStartupEntriesWithoutRunning,
            ))
        };
        if delete.clicked() {
            output.action = Some(BulkAction::Delete);
        }

        let rescan = ui
            .add_enabled_ui(!state.loading, |ui| rescan_button(ui, state.loading, lang))
            .inner;
        if rescan
            .on_hover_text(if state.loading {
                i18n::t(lang, TextKey::StartupChromeReloadingStartupEntries)
            } else {
                i18n::t(lang, TextKey::StartupChromeReloadStartupEntriesF5)
            })
            .clicked()
        {
            output.rescan = true;
        }

        if let Some(name) = owner {
            output.uninstall = ui
                .add_enabled_ui(!busy && !state.loading, |ui| {
                    secondary_button(ui, i18n::t(lang, TextKey::CommonUninstallApp))
                })
                .inner
                .on_hover_text(i18n::fill(
                    lang,
                    TextKey::CommonReviewUninstalling,
                    &[("0", name)],
                ))
                .clicked();
        }

        // Present only with a selection, mirroring `Export selected` next to the
        // Applications Rescan.
        if selected > 0 {
            for (action, label) in [
                (BulkAction::Disable, i18n::t(lang, TextKey::CommonDisable)),
                (BulkAction::Enable, i18n::t(lang, TextKey::CommonEnable)),
            ] {
                let button = ui
                    .add_enabled_ui(!busy && !blocked, |ui| secondary_button(ui, label))
                    .inner;
                let button = if blocked {
                    button.on_disabled_hover_text(machine_elevation_reason(lang))
                } else {
                    button.on_hover_text(match action {
                        BulkAction::Enable => i18n::t(
                            lang,
                            TextKey::StartupChromeStartEverySelectedEntryWithWindows,
                        ),
                        _ => i18n::t(
                            lang,
                            TextKey::StartupChromeStopEverySelectedEntryFromStartingWith,
                        ),
                    })
                };
                if button.clicked() {
                    output.action = Some(action);
                }
            }
        }
    });
}

/// Compact administration notice under the bar, never a banner over the table.
fn elevation_notice(ui: &mut Ui, plan: &BulkPlan, output: &mut BarOutput, lang: UiLanguage) {
    let tokens = *theme::tokens(ui);
    let text = if plan.skipped == 1 {
        i18n::t(
            lang,
            TextKey::StartupChrome1MachineWideEntryNeedsAdministrator,
        )
        .to_owned()
    } else {
        i18n::fill(
            lang,
            TextKey::StartupChromeMachineWideEntriesNeedAdministrator,
            &[("0", &(plan.skipped).to_string())],
        )
    };
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(tokens.warning_soft)
        .stroke(egui::Stroke::new(1.0, tokens.warning_border))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).size(11.5).color(tokens.warning))
                    .on_hover_text(machine_elevation_reason(lang));
                if ghost_button(ui, i18n::t(lang, TextKey::CommonRestartAsAdmin))
                    .on_hover_text(i18n::t(
                        lang,
                        TextKey::StartupChromeRelaunchRBUElevatedToReachMachineWide,
                    ))
                    .clicked()
                {
                    output.restart_as_admin = true;
                }
            });
        });
}

pub(super) fn filtered_empty(
    ui: &mut Ui,
    state: &mut StartupUiState,
    tokens: &theme::Tokens,
    lang: UiLanguage,
) {
    let mut cleared = false;
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(120.0);
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                ui.label(theme::semibold(
                    i18n::t(lang, TextKey::StartupChromeNoStartupEntriesMatch),
                    13.0,
                ));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(i18n::t(
                        lang,
                        TextKey::StartupChromeAdjustTheSearchOrClearTheFilter,
                    ))
                    .size(12.0)
                    .color(tokens.text_muted),
                );
                ui.add_space(8.0);
                if ghost_button(
                    ui,
                    i18n::t(lang, TextKey::StartupChromeClearSearchAndFilters),
                )
                .clicked()
                {
                    cleared = true;
                }
            });
        });
    if cleared {
        state.query.clear();
        state.filters = StartupFilters::default();
    }
}

pub(super) fn empty_hint(ui: &mut Ui, lang: UiLanguage) {
    let tokens = *theme::tokens(ui);
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(140.0);
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.label(theme::semibold(
                    i18n::t(lang, TextKey::StartupChromeNoStartupEntriesFound),
                    theme::TYPE_SECTION,
                ));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(i18n::t(
                        lang,
                        TextKey::StartupChromeNoRunKeysStartupFolderItemsOr,
                    ))
                    .size(12.0)
                    .color(tokens.text_muted),
                );
            });
        });
}
