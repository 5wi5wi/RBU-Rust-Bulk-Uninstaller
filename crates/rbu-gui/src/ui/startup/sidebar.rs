//! Collapsible left sidebar for the Startup tab. Shares the Applications
//! panel shell, section typography, pill button geometry, and source-row
//! layout; Startup search and filters live here so the action toolbar only
//! carries commands.

use super::*;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::startup::{scope_label_raw, source_label, startup_source_index, STARTUP_SOURCES};
use crate::ui::sidebar::{legend_row_optional, section_title, show_panel_shell, source_row_colors};
use crate::ui::{chip_toned, pill_button};

fn inactive_pill(tokens: &theme::Tokens, included: bool) -> theme::PillColors {
    if !included {
        return theme::PillColors {
            fill: tokens.surface_subtle,
            border: tokens.border,
            text: tokens.text_faint,
        };
    }
    theme::PillColors {
        fill: egui::Color32::TRANSPARENT,
        border: tokens.border,
        text: tokens.text_muted,
    }
}

pub(crate) fn show_panel(
    root: &mut Ui,
    state: &mut StartupUiState,
    width: &mut f32,
    collapsed: &mut bool,
    force_collapsed: bool,
    lang: UiLanguage,
) -> bool {
    let (layout_changed, _) = show_panel_shell(
        root,
        width,
        collapsed,
        force_collapsed,
        |ui, tokens, row_width| {
            ui.scope(|ui| {
                ui.set_width(row_width);
                let total = state.entries().len();
                let shown = state.row_count(lang);
                let _ = crate::ui::toolbar::sidebar_search_field_with(
                    ui,
                    egui::Id::new("rbu-startup-search"),
                    &mut state.query,
                    [
                        i18n::t(lang, TextKey::StartupSidebarSearchStartupEntries),
                        i18n::t(lang, TextKey::StartupSidebarSearchStartupEntries),
                        i18n::t(lang, TextKey::StartupSidebarSearchStartup),
                    ],
                    &mut state.focus_search,
                    Some((shown, total)),
                    lang,
                );
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(row_width);
                    ui.set_max_width(row_width);
                    let counts = state.sidebar_counts(lang);

                    section_title(ui, i18n::t(lang, TextKey::StartupSidebarStatus));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if chip_toned(
                            ui,
                            state.filters.enabled == Some(true),
                            Tone::Success,
                            &i18n::fill(
                                lang,
                                TextKey::StartupSidebarEnabled,
                                &[("0", &(counts.enabled).to_string())],
                            ),
                            i18n::t(
                                lang,
                                TextKey::StartupSidebarShowOnlyEntriesThatStartWithWindows,
                            ),
                        )
                        .clicked()
                        {
                            state.filters.enabled =
                                (state.filters.enabled != Some(true)).then_some(true);
                        }
                        if chip_toned(
                            ui,
                            state.filters.enabled == Some(false),
                            Tone::Neutral,
                            &i18n::fill(
                                lang,
                                TextKey::StartupSidebarDisabled,
                                &[("0", &(counts.disabled).to_string())],
                            ),
                            i18n::t(
                                lang,
                                TextKey::StartupSidebarShowOnlyEntriesThatAreSwitchedOff,
                            ),
                        )
                        .clicked()
                        {
                            state.filters.enabled =
                                (state.filters.enabled != Some(false)).then_some(false);
                        }
                        if state.warning_count() > 0
                            && chip_toned(
                                ui,
                                state.filters.warnings_only,
                                Tone::Warning,
                                &i18n::fill(
                                    lang,
                                    TextKey::StartupSidebarWarnings,
                                    &[("0", &(counts.warnings).to_string())],
                                ),
                                i18n::t(
                                    lang,
                                    TextKey::StartupSidebarShowOnlyEntriesWithStartupWarnings,
                                ),
                            )
                            .clicked()
                        {
                            state.filters.warnings_only = !state.filters.warnings_only;
                        }
                    });

                    section_title(ui, i18n::t(lang, TextKey::StartupSidebarScope));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let filter_active = state.filters.scope.is_some();
                        for (scope, count, tooltip) in [
                            (
                                StartupScope::User,
                                counts.user,
                                i18n::t(lang, TextKey::StartupSidebarShowOnlyCurrentUserEntries),
                            ),
                            (
                                StartupScope::Machine,
                                counts.machine,
                                i18n::t(lang, TextKey::StartupSidebarShowOnlyMachineWideEntries),
                            ),
                        ] {
                            let active = state.filters.scope == Some(scope);
                            let included = !filter_active || active;
                            let colors = if active {
                                tokens.startup_scope_pill(scope)
                            } else {
                                inactive_pill(tokens, included)
                            };
                            if pill_button(
                                ui,
                                &i18n::fill(
                                    lang,
                                    TextKey::CommonText2,
                                    &[
                                        ("0", scope_label_raw(scope, lang)),
                                        ("count", &count.to_string()),
                                    ],
                                ),
                                colors,
                                active,
                                tooltip,
                            )
                            .clicked()
                            {
                                state.filters.scope =
                                    (state.filters.scope != Some(scope)).then_some(scope);
                            }
                        }
                    });

                    let active = state.filters.active_count();
                    if active > 0 {
                        ui.add_space(4.0);
                        if ghost_button(
                            ui,
                            i18n::fill(
                                lang,
                                TextKey::SidebarClearFilters,
                                &[("0", &active.to_string())],
                            ),
                        )
                        .on_hover_text(i18n::t(
                            lang,
                            TextKey::StartupSidebarShowEveryStartupEntryAgain,
                        ))
                        .clicked()
                        {
                            state.filters = StartupFilters::default();
                        }
                    }

                    let _ = ui.push_id("startup-sidebar-sources", |ui| {
                        section_title(ui, i18n::t(lang, TextKey::SidebarSources));
                        for source in STARTUP_SOURCES {
                            let label = source_label(source, lang);
                            let full = source.label();
                            let filter_active = state.filters.sources != 0;
                            let active = state.filters.source_active(source);
                            let included = !filter_active || active;
                            let only_active = state.filters.source_is_only(source);
                            let count = counts.sources[startup_source_index(source)];
                            let (toggled, only) = source_row_colors(
                                ui,
                                label,
                                tokens.startup_source_pill(source),
                                included,
                                filter_active,
                                only_active,
                                count,
                                &i18n::fill(
                                    lang,
                                    TextKey::SidebarToggleTheSourceFilter,
                                    &[("label", full)],
                                ),
                                &i18n::fill(
                                    lang,
                                    TextKey::SidebarIsExcludedClickToIncludeIt,
                                    &[("label", full)],
                                ),
                                &i18n::fill(lang, TextKey::SidebarShowOnly, &[("label", full)]),
                                &i18n::fill(
                                    lang,
                                    TextKey::StartupSidebarStartupEntriesMatchTheCurrentSearchAnd,
                                    &[("count", &count.to_string()), ("full", full)],
                                ),
                                lang,
                            );
                            if toggled {
                                state.filters.toggle_source(source);
                            }
                            if only {
                                if state.filters.source_is_only(source) {
                                    state.filters.clear_sources();
                                } else {
                                    state.filters.only_source(source);
                                }
                            }
                        }
                    });

                    let _ = ui.push_id("startup-sidebar-legend", |ui| {
                        section_title(ui, i18n::t(lang, TextKey::CommonCOLORLEGEND));
                        legend_row_optional(
                            ui,
                            i18n::t(lang, TextKey::CommonEnabled),
                            Some(tokens.rail_success),
                            i18n::t(
                                lang,
                                TextKey::StartupSidebarEnabledEntriesCarryAGreenStatusRail,
                            ),
                        );
                        legend_row_optional(
                            ui,
                            i18n::t(lang, TextKey::StartupSidebarWarning),
                            Some(tokens.rail_warning),
                            i18n::t(
                                lang,
                                TextKey::StartupSidebarEnabledEntriesWithMissingTargetsCarryAn,
                            ),
                        );
                        legend_row_optional(
                            ui,
                            i18n::t(lang, TextKey::CommonDisabled),
                            None,
                            i18n::t(
                                lang,
                                TextKey::StartupSidebarDisabledEntriesCarryNoStatusRail,
                            ),
                        );
                    });
                });
        },
    );
    layout_changed
}
