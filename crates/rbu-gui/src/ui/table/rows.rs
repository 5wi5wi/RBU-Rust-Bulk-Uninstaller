//! One painted table row: the selection column, the icon, and every cell.

use super::columns::*;
use super::*;

/// A row plus the table state it reads. Bundled because the row needs eleven
/// values, and a positional argument list that long stops being readable.
pub(super) struct RowView<'a> {
    pub model: &'a AppListModel,
    pub app: &'a AppEntry,
    pub app_id: String,
    /// Pre-formatted cells, cached by [`AppListModel`] between repaints.
    pub size_text: &'a str,
    pub date_text: &'a str,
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
                    let available = ui.available_width();
                    let measured = ui.painter().layout_no_wrap(
                        version.to_owned(),
                        FontId::monospace(11.5),
                        color,
                    );
                    let response = if measured.size().x <= available {
                        // Paint the galley we already measured instead of
                        // shaping the same string a second time.
                        let (rect, mut response) =
                            ui.allocate_exact_size(measured.size(), label_sense(ui));
                        response.set_intrinsic_size(measured.intrinsic_size());
                        ui.painter().galley(rect.left_top(), measured, color);
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Label,
                                ui.is_enabled(),
                                version,
                            )
                        });
                        response
                    } else {
                        ui.add(
                            egui::Label::new(
                                RichText::new(version)
                                    .font(FontId::monospace(10.5))
                                    .color(color),
                            )
                            .truncate(),
                        )
                    };
                    response.on_hover_ui(|ui| {
                        ui.set_max_width(ui.spacing().tooltip_width);
                        ui.add(egui::Label::new(version));
                    });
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
                view.size_text.to_owned(),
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
                ui.label(mono(ui, view.date_text, view.tokens.text_muted));
            } else {
                ui.label(
                    RichText::new(view.date_text)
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

/// Same interaction sense a non-selectable [`egui::Label`] uses, so a painted
/// galley stays as accessible as the widget it replaces.
fn label_sense(ui: &Ui) -> Sense {
    if ui.memory(|memory| memory.options.screen_reader) {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    }
}

fn mono(_ui: &Ui, text: &str, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::monospace(11.5))
        .color(color)
}

fn name_cell(ui: &mut Ui, app: &AppEntry, model: &AppListModel) {
    let tokens = *theme::tokens(ui);
    let pills: Vec<NamePill> = name_pills(app, model, &tokens);
    let reserved: f32 = pills.iter().map(|pill| pill.width + 6.0).sum();
    let available = ui.available_width();
    let font = FontId::new(12.5, theme::semibold_family());
    let measured = ui
        .painter()
        .layout_no_wrap(app.display_name.clone(), font, tokens.text);
    let max_width = (available - reserved).max(20.0);
    let text_width = measured.size().x.min(max_width);
    let response = if measured.size().x <= max_width {
        // A name that fits is already shaped; paint that galley instead of
        // asking `Label` to shape the same string again.
        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(text_width, 18.0), label_sense(ui));
        response.set_intrinsic_size(measured.intrinsic_size());
        ui.painter().galley(
            pos2(rect.left(), rect.center().y - measured.size().y / 2.0),
            measured,
            tokens.text,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Label,
                ui.is_enabled(),
                app.display_name.as_str(),
            )
        });
        response
    } else {
        // Only an overlong name needs the truncating shape.
        ui.add_sized(
            [text_width, 18.0],
            egui::Label::new(theme::semibold(&app.display_name, 12.5).color(tokens.text))
                .truncate(),
        )
    };
    // Compact inline pills after the truncated name, never a suffix.
    let mut left = response.rect.right();
    for pill in pills {
        let rect = Rect::from_min_size(
            pos2(left + 6.0, response.rect.center().y - 8.5),
            Vec2::new(pill.width, 17.0),
        );
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), pill.fill);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, pill.border),
            StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            pill.text,
            FontId::new(10.0, theme::semibold_family()),
            pill.color,
        );
        left = rect.right();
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
    // without it the full label would be unrecoverable. Build it only when the
    // tooltip is shown: this cell repaints on every pointer move.
    response.on_hover_ui(|ui| {
        ui.set_max_width(ui.spacing().tooltip_width);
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
        if model.is_protected(&app.id) {
            tooltip.push_str("\nProtected from bulk uninstall");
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
        ui.add(egui::Label::new(tooltip));
    });
}

/// One compact pill painted inline after the app name.
struct NamePill {
    text: &'static str,
    width: f32,
    fill: Color32,
    border: Color32,
    color: Color32,
}

/// The exception states a row names beside the app: orphaned, protected.
///
/// `DESIGN.md` allows a badge only for the exception, so neither pill appears
/// for the default state.
fn name_pills(app: &AppEntry, model: &AppListModel, tokens: &theme::Tokens) -> Vec<NamePill> {
    let mut pills = Vec::new();
    if app.is_orphaned {
        pills.push(NamePill {
            text: "Orphaned",
            width: 58.0,
            fill: tokens.warning_soft,
            border: tokens.warning_border,
            color: tokens.warning,
        });
    }
    if model.is_protected(&app.id) {
        pills.push(NamePill {
            text: "Protected",
            width: 62.0,
            fill: tokens.accent_soft,
            border: tokens.accent_border,
            color: tokens.accent_text,
        });
    }
    pills
}
