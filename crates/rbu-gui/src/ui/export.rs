//! "Export selected apps" modal: the format toggle, the target path, and the
//! result notice.

use std::sync::mpsc::Sender;

use egui::{Align, CornerRadius, Id, Layout, RichText, Stroke};

use crate::state::export::{ExportFormat, ExportState};
use crate::theme;
use crate::ui::toolbar::path_field;
use crate::ui::{notice, primary_button, secondary_button, segmented_toggle, Tone};
use crate::worker::GuiCommand;

const MODAL_WIDTH: f32 = 520.0;

/// Paints the modal when `state.open`. Returns nothing: the result arrives as a
/// worker event, because writing the file must not block the frame.
pub fn show(ctx: &egui::Context, state: &mut ExportState, commands: &Sender<GuiCommand>) {
    if !state.open {
        return;
    }
    let tokens = theme::tokens_for(ctx.style_of(ctx.theme()).visuals.dark_mode);
    let frame = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(16.0);

    let modal = egui::Modal::new(Id::new("rbu-export-modal"))
        .frame(frame)
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .show(ctx, |ui| {
            ui.set_width(MODAL_WIDTH);
            ui.label(theme::semibold("Export selected apps", 16.0));
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!(
                    "{} app{} selected",
                    state.count(),
                    if state.count() == 1 { "" } else { "s" }
                ))
                .size(12.0)
                .color(tokens.text_muted),
            );

            ui.add_space(12.0);
            let mut picked = None;
            if let Some(format) = segmented_toggle(ui, state.format, &ExportFormat::all()) {
                picked = Some(format);
            }
            if let Some(format) = picked {
                state.set_format(format);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(state.format.tooltip())
                    .size(12.0)
                    .color(tokens.text_faint),
            );

            ui.add_space(12.0);
            ui.label(theme::semibold("Save to", 13.0));
            ui.add_space(4.0);
            path_field(
                ui,
                Id::new("rbu-export-path"),
                &mut state.path,
                r"%USERPROFILE%\Desktop\rbu-selected.txt",
            );

            if let Some(error) = &state.error {
                ui.add_space(8.0);
                notice(ui, Tone::Danger, error);
            } else if let Some(done) = &state.done {
                ui.add_space(8.0);
                notice(ui, Tone::Success, done);
            }

            ui.add_space(12.0);
            let finished = state.done.is_some();
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if finished {
                        if primary_button(ui, "Close").clicked() {
                            state.close();
                        }
                    } else if primary_button(ui, "Export")
                        .on_hover_text("Write the selection to this file")
                        .clicked()
                    {
                        export(ui, state, commands);
                    }
                    if !finished && secondary_button(ui, "Cancel").clicked() {
                        state.close();
                    }
                });
            });
        });

    if modal.should_close() {
        state.close();
    }
}

/// Validates the path, clears the previous notice, and hands the write to the
/// worker. Errors stay inline so the dialog never closes on a bad path.
fn export(ui: &egui::Ui, state: &mut ExportState, commands: &Sender<GuiCommand>) {
    let path = match state.target_path() {
        Ok(path) => path,
        Err(message) => {
            state.error = Some(message);
            state.done = None;
            return;
        }
    };
    if state.app_ids.is_empty() {
        state.error = Some("Select one or more apps first.".to_owned());
        return;
    }
    state.error = None;
    state.done = None;
    if commands
        .send(GuiCommand::ExportSelection {
            path,
            format: state.format,
            app_ids: state.app_ids.clone(),
        })
        .is_err()
    {
        state.error = Some("The engine worker is not running".to_owned());
        return;
    }
    // Focus leaves the text field so the modal's own keyboard handling applies.
    ui.ctx().memory_mut(|memory| memory.stop_text_input());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::ThemeSetting;
    use crate::test_support::{clipped_text, paint, texts, THEMES};
    use std::path::Path;

    fn path_in(dir: &Path) -> String {
        dir.join("rbu-selected.txt").display().to_string()
    }

    fn state_for(dir: &Path) -> ExportState {
        let mut state = ExportState::default();
        state.begin(vec!["app:1".into(), "app:2".into()]);
        state.path = path_in(dir);
        state
    }

    fn paint_modal(
        theme: ThemeSetting,
        state: &mut ExportState,
    ) -> Vec<egui::epaint::ClippedShape> {
        let (commands, _commands_rx) = std::sync::mpsc::channel();
        paint(900.0, 700.0, theme, |ui| {
            super::show(ui.ctx(), state, &commands);
        })
    }

    /// Both themes paint the whole dialog without clipping a label.
    #[test]
    fn export_modal_matches_the_spec_in_both_themes() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let mut state = state_for(dir.path());
            let shapes = paint_modal(theme_setting, &mut state);
            let painted = texts(&shapes);
            let has = |label: &str| painted.iter().any(|(text, _)| text == label);
            for label in [
                "Export selected apps",
                "2 apps selected",
                "App IDs",
                "CSV",
                "JSON",
                state.format.tooltip(),
                "Save to",
                "Cancel",
                "Export",
            ] {
                assert!(has(label), "{theme_setting:?}: {label:?} is not painted");
            }
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: export text is clipped: {:?}",
                clipped_text(&shapes)
            );
            // The primary is the accent fill the design system specifies, so a
            // theme that lost the token would fail here.
            let tokens = theme::tokens_for(theme_setting == ThemeSetting::Dark);
            assert!(
                shapes.iter().any(|clipped| matches!(
                    &clipped.shape,
                    egui::Shape::Rect(rect) if rect.fill == tokens.accent
                )),
                "{theme_setting:?}: the Export primary has no accent fill"
            );
        }
    }

    /// A successful write swaps the primary to Close and keeps the path.
    #[test]
    fn a_finished_export_reports_the_path_in_both_themes() {
        for theme_setting in THEMES {
            let dir = tempfile::tempdir().unwrap();
            let mut state = state_for(dir.path());
            state.on_finished(Ok("Exported 2 app(s) to C:\\out.txt".into()));
            let shapes = paint_modal(theme_setting, &mut state);
            let painted = texts(&shapes);
            assert!(
                painted
                    .iter()
                    .any(|(text, _)| text == "Exported 2 app(s) to C:\\out.txt"),
                "{theme_setting:?}: the success notice is not painted"
            );
            assert!(
                painted.iter().any(|(text, _)| text == "Close"),
                "{theme_setting:?}: a finished export must offer Close"
            );
            assert!(
                !painted.iter().any(|(text, _)| text == "Cancel"),
                "{theme_setting:?}: a finished export has nothing to cancel"
            );
            assert!(
                clipped_text(&shapes).is_empty(),
                "{theme_setting:?}: the notice is clipped: {:?}",
                clipped_text(&shapes)
            );
        }
    }

    /// A bad path keeps the dialog open with the reason, without writing.
    #[test]
    fn an_invalid_path_reports_inline() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = state_for(dir.path());
        let (commands, commands_rx) = std::sync::mpsc::channel();
        state.path = "relative.txt".to_owned();
        let ui_ctx = egui::Context::default();
        let _ = ui_ctx.run_ui(egui::RawInput::default(), |ui| {
            export(ui, &mut state, &commands);
        });
        assert_eq!(
            state.error.as_deref(),
            Some("The export path must be absolute.")
        );
        assert!(commands_rx.try_recv().is_err(), "nothing is written");
        assert!(state.done.is_none());
    }

    /// A locked-down worker reports instead of panicking.
    #[test]
    fn a_stopped_worker_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = state_for(dir.path());
        let (commands, commands_rx) = std::sync::mpsc::channel::<GuiCommand>();
        drop(commands_rx);
        let ui_ctx = egui::Context::default();
        let _ = ui_ctx.run_ui(egui::RawInput::default(), |ui| {
            export(ui, &mut state, &commands);
        });
        assert_eq!(
            state.error.as_deref(),
            Some("The engine worker is not running")
        );
    }
}
