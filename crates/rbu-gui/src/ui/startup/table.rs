//! Startup table: the virtualized rows, sortable headers, cells, and row actions.

use super::confirm::copy_item;
use super::*;

fn source_tone(source: StartupSource) -> PillTone {
    match source {
        StartupSource::Run | StartupSource::RunOnce => PillTone::Quiet,
        StartupSource::StartupFolder | StartupSource::ScheduledTask => PillTone::Accent,
    }
}

fn scope_tone(scope: StartupScope) -> PillTone {
    match scope {
        StartupScope::User => PillTone::Quiet,
        StartupScope::Machine => PillTone::Accent,
    }
}

pub(super) fn table(
    ui: &mut Ui,
    view: TableView<'_>,
    actions: &mut Vec<StartupAction>,
) -> RowOutcome {
    let TableView {
        indices,
        entries,
        sort,
        busy,
        elevated,
        focused,
        scroll_to,
    } = view;
    let tokens = *theme::tokens(ui);
    let mut outcome = RowOutcome::default();
    let mut header_bottom = None;

    // Rows are click targets, not text: dragging must never select cell text.
    ui.style_mut().interaction.selectable_labels = false;

    let card = egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::ZERO);
    card.show(ui, |ui| {
        // Flush rows: the 34px cell height is the whole row pitch.
        ui.spacing_mut().item_spacing.y = 0.0;
        // Content rect, already 1px inside the card stroke: the header band and
        // every divider stay off the rounded border.
        let table_rect = ui.max_rect();
        // Header band sits inside the card stroke; only its top corners round.
        ui.painter().rect_filled(
            Rect::from_min_size(table_rect.min, Vec2::new(table_rect.width(), HEADER_HEIGHT)),
            egui::CornerRadius {
                nw: 7,
                ne: 7,
                sw: 0,
                se: 0,
            },
            tokens.surface_subtle,
        );

        let scroll_row =
            scroll_to.and_then(|id| indices.iter().position(|index| entries[*index].id == id));
        let mut builder = TableBuilder::new(ui)
            .id_salt("startup-table")
            .striped(false)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(ENABLED_WIDTH))
            .column(Column::initial(190.0).at_least(NAME_MIN).clip(true))
            .column(Column::remainder().at_least(COMMAND_MIN).clip(true))
            .column(Column::initial(96.0).at_least(SOURCE_MIN))
            .column(Column::initial(92.0).at_least(SCOPE_MIN))
            .column(Column::exact(DELETE_WIDTH));
        // `None` keeps a keyboard step from re-centering the view; only an
        // off-screen row scrolls.
        if let Some(row) = scroll_row {
            builder = builder.scroll_to_row(row, None);
        }
        builder
            .header(HEADER_HEIGHT, |mut header| {
                for column in [
                    StartupSortColumn::Enabled,
                    StartupSortColumn::Name,
                    StartupSortColumn::Command,
                    StartupSortColumn::Source,
                    StartupSortColumn::Scope,
                ] {
                    header.col(|ui| {
                        if sortable_header(ui, column, sort) {
                            outcome.sort = Some(column);
                        }
                    });
                }
                header.col(|_| {});
                header_bottom = Some(header.response().rect.bottom());
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, indices.len(), |mut row| {
                    let entry = &entries[indices[row.index()]];
                    let id = entry.id.clone();
                    let dim = !entry.enabled;
                    // The focused row renders with the same selection fill the
                    // Applications table uses, so Up/Down has a visible target.
                    row.set_selected(focused == Some(id.as_str()));

                    row.col(|ui| {
                        divider(ui, table_rect, &tokens);
                        ui.add_space(CHECKBOX_INSET);
                        let response = ui
                            .add_enabled_ui(!busy, |ui| {
                                fluent_checkbox(ui, entry.enabled, false, "Enable startup entry")
                            })
                            .inner;
                        if response.clicked() {
                            outcome.toggle = Some((id.clone(), !entry.enabled));
                        }
                    });
                    row.col(|ui| {
                        avatar(ui, &entry.name, dim);
                        // Disabled rows drop weight and the tinted tile rather than
                        // the text color, which would fail 4.5:1 on row hover.
                        let text = if dim {
                            RichText::new(&entry.name)
                                .size(12.5)
                                .color(tokens.text_muted)
                        } else {
                            theme::semibold(&entry.name, 12.5)
                        };
                        ui.add(egui::Label::new(text).truncate())
                            .on_hover_text(name_tooltip(entry));
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&entry.command)
                                    .font(egui::FontId::monospace(11.5))
                                    .color(tokens.text_muted),
                            )
                            .wrap_mode(egui::TextWrapMode::Truncate),
                        )
                        .on_hover_text(&entry.command);
                    });
                    row.col(|ui| {
                        category_pill(
                            ui,
                            source_label(entry.source),
                            source_tone(entry.source),
                            entry.source.label(),
                        );
                    });
                    row.col(|ui| {
                        category_pill(
                            ui,
                            scope_label(entry.scope),
                            scope_tone(entry.scope),
                            if entry.scope == StartupScope::Machine {
                                "Applies to every user"
                            } else {
                                "Applies to this user"
                            },
                        );
                    });
                    row.col(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            delete_button(ui, entry, busy, elevated);
                        });
                    });

                    let response = row.response();
                    if response.clicked() {
                        // Clicking a row seats the keyboard focus there, so the
                        // arrows continue from what the user last touched.
                        outcome.focus = Some(id.clone());
                    }
                    response.context_menu(|ui| {
                        let label = if entry.enabled { "Disable" } else { "Enable" };
                        if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                            outcome.toggle = Some((id.clone(), !entry.enabled));
                            ui.close();
                        }
                        ui.menu_button("Copy", |ui| {
                            copy_item(ui, "Name", "name", Some(&entry.name), actions);
                            copy_item(ui, "Command", "command", Some(&entry.command), actions);
                            copy_item(
                                ui,
                                "Location / Key",
                                "location",
                                Some(&entry.location),
                                actions,
                            );
                        });
                        if ui.button("Open file location").clicked() {
                            actions.push(StartupAction::OpenLocation {
                                command: entry.command.clone(),
                            });
                            ui.close();
                        }
                        if ui.button("Reload list").clicked() {
                            outcome.refresh = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(!busy, egui::Button::new("Delete entry…"))
                            .clicked()
                        {
                            outcome.delete = Some(id.clone());
                            ui.close();
                        }
                    });
                });
            });

        if let Some(bottom) = header_bottom {
            let y = (bottom - 0.5).round();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(table_rect.left(), y),
                    egui::pos2(table_rect.right(), y + 1.0),
                ),
                0.0,
                tokens.border,
            );
        }
    });

    outcome
}

fn sortable_header(ui: &mut Ui, column: StartupSortColumn, sort: StartupSort) -> bool {
    let tokens = *theme::tokens(ui);
    let active = sort.column == column;
    let color = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    let label = RichText::new(column.label())
        .font(egui::FontId::new(11.0, theme::semibold_family()))
        .color(color);
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
            widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            widgets.hovered.weak_bg_fill = tokens.overlay_hover;
            widgets.active.weak_bg_fill = tokens.overlay_pressed;
            for state in [
                &mut widgets.noninteractive,
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_stroke = egui::Stroke::NONE;
            }
            ui.spacing_mut().button_padding = Vec2::new(4.0, 3.0);
            ui.add(
                egui::Button::new(label)
                    .frame(true)
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(0.0, 22.0)),
            )
        })
        .inner;
    if active {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover());
        sort_chevron(ui, rect, sort.direction.is_ascending(), tokens.text);
    }
    crate::ui::focus_ring(ui, &response, 4);
    response
        .on_hover_text(format!("Sort by {}", column.label()))
        .clicked()
}

fn name_tooltip(entry: &StartupEntry) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        entry.name,
        entry.source.label(),
        scope_label(entry.scope),
        entry.location
    )
}

/// Tinted initial tile, matching the Applications table's fallback icon. The
/// disabled variant drops to a neutral tile so enabled rows stay scannable.
fn avatar(ui: &mut Ui, name: &str, dim: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(AVATAR_SIZE), Sense::hover());
    let tokens = theme::tokens(ui);
    let (background, foreground) = if dim {
        (tokens.sunken, tokens.text_muted)
    } else {
        theme::icon_tint(ui.visuals().dark_mode, name)
    };
    ui.painter().rect_filled(rect, 6.0, background);
    let initial = name
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::new(AVATAR_SIZE * 0.52, theme::semibold_family()),
        foreground,
    );
}

/// Compact ghost-danger row action. Machine-wide entries cannot be deleted
/// without administrator rights, so the button says so instead of failing.
fn delete_button(ui: &mut Ui, entry: &StartupEntry, busy: bool, elevated: bool) {
    let blocked = entry.scope == StartupScope::Machine && !elevated;
    let tooltip = if blocked {
        "Restart RBU as administrator to delete machine-wide entries"
    } else {
        "Delete this startup entry"
    };
    ui.add_enabled_ui(!busy && !blocked, |ui| danger_ghost_button(ui, "Delete"))
        .inner
        .on_hover_text(tooltip)
        .on_disabled_hover_text(tooltip);
}

fn divider(ui: &Ui, table_rect: Rect, tokens: &theme::Tokens) {
    let rect = ui.max_rect();
    let clip = ui.clip_rect();
    let y = (rect.bottom() - 1.0).round();
    let line = Rect::from_min_max(
        egui::pos2(table_rect.left(), y),
        egui::pos2(table_rect.right(), y + 1.0),
    );
    let viewport = Rect::from_min_max(
        egui::pos2(table_rect.left(), clip.top()),
        egui::pos2(table_rect.right(), clip.bottom()),
    );
    if line.intersects(viewport) {
        ui.painter()
            .with_clip_rect(viewport)
            .rect_filled(line, 0.0, tokens.divider);
    }
}
