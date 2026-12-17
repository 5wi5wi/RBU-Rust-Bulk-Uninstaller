//! Review stage: the selected apps, their warnings, and the remove action.

use super::*;

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    elevated: bool,
    dead: &BTreeSet<String>,
    remove_dead: &mut Vec<String>,
) -> bool {
    let tokens = *theme::tokens(ui);
    let restart = elevation_notice(ui, wizard, elevated);
    let mut remove = None;
    card(ui, |ui| {
        section_title(ui, "Selected apps");
        ui.add_space(4.0);
        ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
            for (index, app) in wizard.apps.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(theme::semibold(&app.display_name, 13.0));
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {}",
                                installer_label(app.installer_type),
                                quiet_label(app.quiet_support),
                                app.source_label()
                            ))
                            .size(11.0)
                            .color(tokens.text_muted),
                        );
                        for warning in app_warnings(app) {
                            ui.label(RichText::new(warning).size(11.0).color(tokens.warning));
                        }
                        if wizard.options.quiet_overrides.contains_key(&app.id) {
                            ui.label(
                                RichText::new("Custom quiet flags")
                                    .size(11.0)
                                    .color(tokens.accent_text),
                            );
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ghost_button(ui, "Remove").clicked() {
                            remove = Some(index);
                        }
                    });
                });
                if index + 1 < wizard.apps.len() {
                    crate::ui::hairline(ui, tokens.divider);
                }
            }
        });
    });
    if let Some(index) = remove {
        wizard.remove_app(index);
    }
    let dead_ids = wizard.dead_registry_queued_ids(dead);
    if !dead_ids.is_empty() {
        ui.add_space(6.0);
        notice(
            ui,
            Tone::Warning,
            "Some selected apps have no uninstaller executable and cannot run normally.",
        );
        if secondary_button(ui, "Remove dead entries instead…").clicked() {
            remove_dead.extend(dead_ids);
            wizard.close();
        }
    }
    if !wizard.protected_skipped.is_empty() {
        ui.add_space(6.0);
        let names = wizard
            .protected_skipped
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = wizard.protected_skipped.len().saturating_sub(3);
        let suffix = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        notice(
            ui,
            Tone::Neutral,
            &format!(
                "Skipped {} protected app(s): {names}{suffix}. Unprotect an app to include it.",
                wizard.protected_skipped.len()
            ),
        );
    }
    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui
            .add_enabled_ui(!wizard.apps.is_empty(), |ui| primary_button(ui, "Next"))
            .inner
            .clicked()
        {
            wizard.begin_options();
        }
        if ghost_button(ui, "Cancel").clicked() {
            wizard.close();
        }
    });
    restart
}

fn app_warnings(app: &AppEntry) -> Vec<String> {
    let mut warnings = Vec::new();
    if app.source == AppSource::Steam {
        warnings.push("Steam apps must be uninstalled through Steam.".into());
    }
    if app.source != AppSource::AppX
        && app
            .uninstall_string
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        && app
            .quiet_uninstall_string
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        warnings.push("No uninstall command; this app will fail.".into());
    }
    if app.is_system_component {
        warnings.push("System component selected.".into());
    }
    if app.quiet_support == rbu_core::QuietSupport::Unsupported {
        warnings.push("Installer is known to be interactive.".into());
    }
    if app
        .uninstaller_command()
        .is_some_and(rbu_core::util::is_launcher_protocol)
    {
        warnings.push(
            "Uninstall hands off to an external launcher and cannot run unattended; RBU will skip it."
                .into(),
        );
    }
    warnings
}

trait AppSourceLabel {
    fn source_label(&self) -> &'static str;
}

impl AppSourceLabel for AppEntry {
    fn source_label(&self) -> &'static str {
        crate::state::sort::source_label(self.source)
    }
}
