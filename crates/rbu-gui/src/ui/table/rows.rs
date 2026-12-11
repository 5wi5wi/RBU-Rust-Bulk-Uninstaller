//! One painted table row: the selection column, the icon, and every cell.

use super::columns::*;
use super::*;

/// A row plus the table state it reads. Bundled because the row needs eleven
/// values, and a positional argument list that long stops being readable.
pub(super) struct RowView<'a> {
    pub model: &'a AppListModel,
    pub app: &'a AppEntry,
    pub app_id: String,
    pub columns: TableColumns,
    pub table_rect: Rect,
    pub tokens: theme::Tokens,
    pub shift_held: bool,
    pub can_remove: bool,
    pub actions: &'a mut Vec<RowAction>,
}

pub(super) fn row(
    row: &mut egui_extras::TableRow<'_, '_>,
    view: &mut RowView<'_>,
    icons: &mut IconCache,
    icon_requests: &Sender<IconRequest>,
) {
    row.col(|ui| {
        let rect = ui.max_rect();
        let clip = ui.clip_rect();
        let y = (rect.bottom() - 1.0).round();
        let line = Rect::from_min_max(
            pos2(view.table_rect.left(), y),
            pos2(view.table_rect.right(), y + 1.0),
        );
        let viewport = Rect::from_min_max(
            pos2(view.table_rect.left(), clip.top()),
            pos2(view.table_rect.right(), clip.bottom()),
        );
        if line.intersects(viewport) {
            ui.painter()
                .with_clip_rect(viewport)
                .rect_filled(line, 0.0, view.tokens.divider);
        }
        let selected = view.model.selected.contains(&view.app_id);
        if selected {
            // Inset 1px so the accent rail never covers the card stroke.
            // `accent_text` clears 3:1 on the selected fill in both
            // themes; `accent` only reaches 2.31:1 on the dark one.
            ui.painter().rect_filled(
                Rect::from_min_size(
                    pos2(view.table_rect.left() + 1.0, rect.top()),
                    Vec2::new(3.0, rect.height()),
                ),
                0.0,
                view.tokens.accent_text,
            );
        }
        pad_checkbox(ui);
        let response = fluent_checkbox(ui, selected, false, "Select application");
        if response.clicked() {
            view.actions.push(RowAction::ToggleSelection {
                id: view.app_id.clone(),
                extend: view.shift_held,
            });
        }
    });
    row.col(|ui| {
        app_icon(ui, view.app, 20.0, icons, icon_requests);
    });
    row.col(|ui| {
        name_cell(ui, view.app, view.model);
    });
    if view.columns.publisher {
        row.col(|ui| {
            match view
                .app
                .publisher
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                Some(publisher) => {
                    ui.add(
                        egui::Label::new(
                            RichText::new(publisher)
                                .size(12.0)
                                .color(view.tokens.text_muted),
                        )
                        .truncate(),
                    )
                    .on_hover_text(publisher);
                }
                None => {
                    ui.label(RichText::new("—").size(12.0).color(view.tokens.text_faint));
                }
            }
        });
    }
    if view.columns.version {
        row.col(|ui| {
            match view
                .app
                .version
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                Some(version) => {
                    let color = view.tokens.text_muted;
                    // A long dotted version ("26.20.26316.0352") is
                    // wider than the 104px column minimum. DESIGN.md
                    // forbids truncating a version mid-number, so
                    // step down to the 10.5px mono size first and
                    // clip only a value that still cannot fit.
                    let mut font = FontId::monospace(11.5);
                    let measured = ui
                        .painter()
                        .layout_no_wrap(version.to_owned(), font.clone(), color)
                        .size()
                        .x;
                    if measured > ui.available_width() {
                        font = FontId::monospace(10.5);
                    }
                    ui.add(
                        egui::Label::new(RichText::new(version).font(font).color(color)).truncate(),
                    )
                    .on_hover_text(version);
                }
                None => {
                    ui.label(RichText::new("—").size(11.5).color(view.tokens.text_faint));
                }
            }
        });
    }
    row.col(|ui| {
        // Right-aligned numeric cell painted exactly, with the same
        // gutter as its header; an RTL label would overshoot the cell
        // clip.
        let (color, font, text, tip) = match view.app.estimated_size_bytes {
            Some(_) => (
                view.tokens.text,
                FontId::monospace(11.5),
                format_size(view.app.estimated_size_bytes),
                "Estimated installed size",
            ),
            None => (
                view.tokens.text_faint,
                FontId::proportional(11.5),
                "—".to_owned(),
                "No size reported",
            ),
        };
        let galley = ui.painter().layout_no_wrap(text, font, color);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
        ui.painter().galley(
            pos2(
                rect.right() - SIZE_GUTTER - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
        response.on_hover_text(tip);
    });
    if view.columns.install_date {
        row.col(|ui| {
            if view.app.install_date.is_some() {
                ui.label(mono(
                    ui,
                    &format_date(view.app.install_date),
                    view.tokens.text_muted,
                ));
            } else {
                ui.label(
                    RichText::new(format_date(view.app.install_date))
                        .size(11.5)
                        .color(view.tokens.text_faint),
                );
            }
        });
    }
    if view.columns.source {
        row.col(|ui| {
            ui.label(
                RichText::new(source_label(view.app.source))
                    .size(11.5)
                    .color(view.tokens.text_muted),
            )
            .on_hover_text(source_label(view.app.source));
        });
    }
    if view.columns.certificate {
        row.col(|ui| {
            certificate_cell(
                ui,
                view.app.certificate_status,
                view.model.is_verifying(&view.app_id),
            );
        });
    }
    if view.columns.quiet {
        row.col(|ui| {
            quiet_cell(ui, view.app.quiet_support);
        });
    }

    let response = row.response();
    if response.clicked() || response.secondary_clicked() {
        // A Shift+Click anywhere on the row extends the range from
        // the anchor; a plain click only moves the inspector.
        if view.shift_held {
            view.actions.push(RowAction::ToggleSelection {
                id: view.app_id.clone(),
                extend: true,
            });
        } else {
            view.actions.push(RowAction::Focus(view.app_id.clone()));
        }
    }
    super::menu::show(response, view);
}

fn certificate_cell(ui: &mut Ui, status: CertificateStatus, verifying: bool) {
    let tokens = *theme::tokens(ui);
    // Inline progress for the one row being checked; the tone dot keeps the cell
    // readable while the worker runs WinVerifyTrust off the UI thread.
    if verifying {
        status_dot_label(
            ui,
            tokens.accent,
            "Checking…",
            tokens.text_muted,
            "Verifying the Authenticode signature of the uninstaller",
        );
        return;
    }
    match status {
        CertificateStatus::Valid => status_dot_label(
            ui,
            tokens.success,
            "Signed",
            tokens.text_muted,
            "Authenticode status of the uninstaller",
        ),
        CertificateStatus::Unsigned => {
            badge(
                ui,
                "Unsigned",
                Tone::Warning,
                "The uninstaller is not code-signed",
            );
        }
        CertificateStatus::Invalid => {
            badge(
                ui,
                "Invalid",
                Tone::Danger,
                "The uninstaller signature is invalid",
            );
        }
        CertificateStatus::Unchecked => {
            ui.label(
                RichText::new("Unchecked")
                    .size(11.0)
                    .color(tokens.text_faint),
            )
            .on_hover_text("Authenticode status has not been checked yet");
        }
    }
}

fn quiet_cell(ui: &mut Ui, support: QuietSupport) {
    let tokens = *theme::tokens(ui);
    match support {
        QuietSupport::Supported => {
            ui.label(RichText::new("Quiet").size(11.5).color(tokens.text_muted))
                .on_hover_text("A silent uninstall command is known");
        }
        QuietSupport::Uncertain => {
            badge(
                ui,
                "Maybe",
                Tone::Warning,
                "A silent uninstall command may work",
            );
        }
        QuietSupport::Unsupported => {
            // A category, not a status: recessed neutral pill, no tone.
            painted_pill(
                ui,
                "Interactive",
                tokens.surface_subtle,
                tokens.border,
                tokens.text_muted,
                "The uninstaller requires interaction",
            );
        }
        QuietSupport::Unknown => {
            ui.label(RichText::new("Unknown").size(11.0).color(tokens.text_faint))
                .on_hover_text(quiet_label(support));
        }
    }
}

fn mono(_ui: &Ui, text: &str, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::monospace(11.5))
        .color(color)
}

fn name_cell(ui: &mut Ui, app: &AppEntry, model: &AppListModel) {
    let tokens = *theme::tokens(ui);
    let pill_width = 58.0;
    let reserved = if app.is_orphaned {
        pill_width + 6.0
    } else {
        0.0
    };
    let available = ui.available_width();
    let font = FontId::new(12.5, theme::semibold_family());
    let measured = ui
        .painter()
        .layout_no_wrap(app.display_name.clone(), font, tokens.text)
        .size()
        .x;
    let text_width = measured.min((available - reserved).max(20.0));
    let response = ui.add_sized(
        [text_width, 18.0],
        egui::Label::new(theme::semibold(&app.display_name, 12.5).color(tokens.text)).truncate(),
    );
    if app.is_orphaned {
        // Compact amber pill inline after the truncated name, never a suffix.
        let pill = Rect::from_min_size(
            pos2(response.rect.right() + 6.0, response.rect.center().y - 8.5),
            Vec2::new(pill_width, 17.0),
        );
        ui.painter()
            .rect_filled(pill, CornerRadius::same(4), tokens.warning_soft);
        ui.painter().rect_stroke(
            pill,
            CornerRadius::same(4),
            Stroke::new(1.0, tokens.warning_border),
            StrokeKind::Inside,
        );
        ui.painter().text(
            pill.center(),
            Align2::CENTER_CENTER,
            "Orphaned",
            FontId::new(10.0, theme::semibold_family()),
            tokens.warning,
        );
    }
    if model.note_for(app).is_some() {
        let cell = ui.max_rect();
        ui.painter().circle_filled(
            pos2(cell.right() - 5.0, cell.center().y),
            2.0,
            tokens.accent_text,
        );
    }
    // The name is the one value this cell truncates, so it leads the tooltip:
    // without it the full label would be unrecoverable.
    let mut tooltip = app.display_name.clone();
    tooltip.push('\n');
    match app.install_location.as_ref() {
        Some(path) => tooltip.push_str(&path.display().to_string()),
        None => tooltip.push_str(&app.id),
    }
    if app.is_orphaned {
        tooltip.push_str("\nNo registered install location");
    }
    if app.is_system_component {
        tooltip.push_str("\nSystem component");
    }
    if app.source == AppSource::AppX {
        tooltip.push_str("\nStore app");
    }
    tooltip.push_str(&format!(
        "\n{}\n{}",
        installer_label(app.installer_type),
        architecture_label(app.architecture)
    ));
    if let Some(note) = model.note_for(app) {
        tooltip.push_str("\nNote: ");
        tooltip.push_str(note);
    }
    response.on_hover_text(tooltip);
}
