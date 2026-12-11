//! Options stage: uninstall behavior and safety switches.

use super::*;

fn option_row(ui: &mut Ui, value: &mut bool, label: &str, description: &str, tooltip: &str) {
    let tokens = *theme::tokens(ui);
    ui.checkbox(value, label).on_hover_text(tooltip);
    ui.label(
        RichText::new(description)
            .size(11.0)
            .color(tokens.text_muted),
    );
    ui.add_space(4.0);
}

pub(super) fn show(
    ui: &mut Ui,
    wizard: &mut WizardState,
    commands: &Sender<GuiCommand>,
    elevated: bool,
) -> bool {
    card(ui, |ui| {
        section_title(ui, "Uninstall behavior");
        ui.add_space(4.0);
        option_row(
            ui,
            &mut wizard.options.quiet,
            "Quiet mode",
            "Use silent commands when available; otherwise run interactively.",
            "Use silent uninstall commands when available; otherwise run interactively",
        );
        option_row(
            ui,
            &mut wizard.options.kill_locking,
            "Automatically end locking processes",
            "When off, each locked app asks for consent before processes are ended.",
            "When off, each locked app asks for consent before processes are ended",
        );
    });
    ui.add_space(8.0);
    let restart = elevation_notice(ui, wizard, elevated);
    card(ui, |ui| {
        section_title(ui, "Safety");
        ui.add_space(4.0);
        option_row(
            ui,
            &mut wizard.options.restore_point,
            "Create restore point",
            "Needs elevation. If creation fails, the bulk run aborts.",
            "Restore point creation needs elevation; failure aborts the bulk run",
        );
        option_row(
            ui,
            &mut wizard.options.backup_registry,
            "Back up registry leftovers before cleanup",
            "Registry leftovers always need a .reg backup; otherwise they are kept.",
            "Registry leftovers always need a .reg backup. If this is off, registry leftovers are kept and only files are cleaned.",
        );
    });

    let missing_quiet = wizard
        .apps
        .iter()
        .filter(|app| {
            app.quiet_uninstall_string
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        })
        .count();
    if missing_quiet > 0 {
        ui.add_space(8.0);
        notice(
            ui,
            Tone::Warning,
            &format!(
                "{missing_quiet} app(s) have no quiet command and may show an interactive uninstaller."
            ),
        );
    }
    if !wizard.options.backup_registry {
        ui.add_space(8.0);
        notice(
            ui,
            Tone::Warning,
            "Backup is off: registry leftover keys will not be deleted.",
        );
    }

    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if primary_button(ui, "Start uninstall").clicked() {
            let ids = wizard.start();
            if commands
                .send(GuiCommand::StartUninstall {
                    app_ids: ids,
                    options: wizard.options,
                })
                .is_err()
            {
                wizard.error = Some("The engine worker is not running".into());
            }
        }
        if secondary_button(ui, "Back").clicked() {
            wizard.back_to_review();
        }
        if ghost_button(ui, "Cancel").clicked() {
            wizard.close();
        }
    });
    restart
}
