//! Startup delete confirmation and its row-menu copy actions.

use super::*;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::ui::modal;

pub(super) fn copy_item(
    ui: &mut Ui,
    label: &str,
    noun: &str,
    value: Option<&str>,
    actions: &mut Vec<StartupAction>,
) {
    let value = value.filter(|value| !value.trim().is_empty());
    if ui
        .add_enabled(value.is_some(), egui::Button::new(label))
        .clicked()
    {
        if let Some(value) = value {
            actions.push(StartupAction::Copy {
                label: noun.to_owned(),
                text: value.to_owned(),
            });
        }
        ui.close();
    }
}

pub fn show_delete_confirm(
    ctx: &Context,
    state: &mut StartupUiState,
    commands: &Sender<GuiCommand>,
    lang: UiLanguage,
) {
    // Defensively reconcile even if targets were mutated elsewhere: a stale
    // id must never reach the heading, summary or a delete command.
    {
        let entries: &[StartupEntry] = state
            .listing
            .as_ref()
            .map_or(&[], |listing| listing.entries.as_slice());
        retain_present_delete_targets(&mut state.delete_targets, entries);
    }
    if state.delete_targets.is_empty() {
        return;
    }
    let targets = state.delete_targets.clone();
    let multiple = targets.len() > 1;
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let entries: Vec<_> = targets
        .iter()
        .filter_map(|id| {
            state
                .entries()
                .iter()
                .find(|entry| entry.id.eq_ignore_ascii_case(id))
                .cloned()
        })
        .collect();
    let names: Vec<_> = entries.iter().map(|entry| entry.name.clone()).collect();
    let effect = if entries
        .iter()
        .any(|e| e.source == StartupSource::StartupFolder)
    {
        i18n::t(
            lang,
            TextKey::StartupConfirmThisRemovesTheSelectedEntriesIncludingStartup,
        )
    } else {
        i18n::t(lang, TextKey::StartupConfirmRBUSavesACopyInLOCALAPPDATABu)
    };
    let title = if multiple {
        i18n::fill(
            lang,
            TextKey::StartupConfirmRemoveStartupEntries,
            &[("0", &(targets.len()).to_string())],
        )
    } else {
        i18n::t(lang, TextKey::StartupConfirmRemoveStartupEntry).to_owned()
    };
    let mut confirm = false;
    let keys = modal::show_with_keys(
        ctx,
        egui::Id::new("rbu-startup-delete-modal"),
        &title,
        420.0,
        false,
        true,
        |_| {},
        |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(effect).size(12.0).color(tokens.text_muted));
            if entries.iter().any(|e| e.missing_target.is_some()) {
                ui.label(i18n::t(
                    lang,
                    TextKey::StartupConfirmAfterRemovalRBUScansForUnusedLaunchers,
                ));
            }
            ui.add_space(6.0);
            match names.len() {
                1 => {
                    ui.label(theme::semibold(&names[0], 13.0));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&entries[0].location)
                            .font(egui::FontId::monospace(11.5))
                            .color(tokens.text_muted),
                    );
                }
                _ => {
                    for name in names.iter().take(3) {
                        ui.label(theme::semibold(name, 13.0));
                    }
                    if names.len() > 3 {
                        ui.label(
                            RichText::new(i18n::fill(
                                lang,
                                TextKey::StartupConfirmAndMore,
                                &[("0", &(names.len() - 3).to_string())],
                            ))
                            .size(12.0)
                            .color(tokens.text_muted),
                        );
                    }
                }
            }
            modal::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if multiple {
                        i18n::fill(
                            lang,
                            TextKey::StartupConfirmRemove,
                            &[("0", &(targets.len()).to_string())],
                        )
                    } else {
                        i18n::t(lang, TextKey::CommonRemove).to_owned()
                    };
                    if danger_button(ui, label).clicked() {
                        confirm = true;
                    }
                    if ghost_button(ui, i18n::t(lang, TextKey::CommonCancel)).clicked() {
                        ui.close();
                    }
                });
            });
        },
    );
    if confirm {
        state.busy = true;
        state.batch_pending = true;
        state.error = None;
        if commands
            .send(GuiCommand::DeleteStartupBatch { entries })
            .is_err()
        {
            state.busy = false;
            state.batch_pending = false;
            state.error =
                Some(i18n::t(lang, TextKey::ActionsTheEngineWorkerIsNotRunning).to_owned());
        }
        state.delete_targets.clear();
    } else if keys.close_requested && !state.busy {
        state.delete_targets.clear();
    }
}
