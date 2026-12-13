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

/// Why a machine-wide entry cannot be changed while RBU runs unelevated.
const MACHINE_ELEVATION_REASON: &str =
    "Restart RBU as administrator to change machine-wide entries";

/// `Some(reason)` when an entry's Enabled state and row actions are blocked.
/// Machine-wide rows need administrator rights for both the checkbox and the
/// context-menu actions, so the widgets are disabled instead of failing later.
fn edit_block_reason(entry: &StartupEntry, elevated: bool) -> Option<&'static str> {
    (entry.scope == StartupScope::Machine && !elevated).then_some(MACHINE_ELEVATION_REASON)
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
        owners,
        selection,
        focused,
        scroll_to,
    } = view;
    let tokens = *theme::tokens(ui);
    let mut outcome = RowOutcome::default();
    let mut header_bottom = None;

    let total = indices.len();
    let selected = selection.count();
    // The selection is pruned to the visible rows on every refresh and filter
    // change, so the count is the on-screen count.
    let all_selected = total > 0 && selected == total;
    let some_selected = selected > 0 && selected < total;
    // Read the modifier once: `ui` is mutably borrowed by the builder below, so
    // the row closures cannot query input themselves.
    let shift_held = ui.input(|input| input.modifiers.shift);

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
            .column(Column::exact(SELECT_WIDTH))
            .column(Column::exact(ENABLED_WIDTH))
            .column(Column::initial(190.0).at_least(NAME_MIN).clip(true))
            .column(Column::remainder().at_least(COMMAND_MIN).clip(true))
            .column(Column::initial(96.0).at_least(SOURCE_MIN))
            .column(Column::initial(92.0).at_least(SCOPE_MIN))
            .column(Column::initial(APP_MIN).at_least(APP_MIN).clip(true))
            .column(Column::exact(DELETE_WIDTH));
        // `None` keeps a keyboard step from re-centering the view; only an
        // off-screen row scrolls.
        if let Some(row) = scroll_row {
            builder = builder.scroll_to_row(row, None);
        }
        builder
            .header(HEADER_HEIGHT, |mut header| {
                header.col(|ui| {
                    divider(ui, table_rect, &tokens);
                    ui.add_space(((SELECT_WIDTH - 16.0) * 0.5).max(0.0));
                    let label = if all_selected {
                        "Clear selection"
                    } else {
                        "Select all shown startup entries"
                    };
                    if fluent_checkbox(ui, all_selected, some_selected, label).clicked() {
                        if all_selected {
                            outcome.clear_selection = true;
                        } else {
                            outcome.select_all = true;
                        }
                    }
                });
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
                header.col(|ui| {
                    ui.label(
                        RichText::new("App")
                            .font(egui::FontId::new(11.0, theme::semibold_family()))
                            .color(tokens.text_muted),
                    )
                    .on_hover_text("Application whose install folder contains this command");
                });
                header.col(|_| {});
                header_bottom = Some(header.response().rect.bottom());
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, indices.len(), |mut row| {
                    let entry = &entries[indices[row.index()]];
                    let id = entry.id.clone();
                    let dim = !entry.enabled;
                    let owner = owners.owner_of_command(&entry.command);
                    // The focused row renders with the same selection fill the
                    // Applications table uses, so Up/Down has a visible target.
                    row.set_selected(focused == Some(id.as_str()));

                    row.col(|ui| {
                        divider(ui, table_rect, &tokens);
                        ui.add_space(((SELECT_WIDTH - 16.0) * 0.5).max(0.0));
                        let is_selected = selection.contains(&id);
                        if is_selected {
                            // Inset 1px so the accent rail never covers the card
                            // stroke; `accent_text` clears 3:1 in both themes.
                            let rect = ui.max_rect();
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(table_rect.left() + 1.0, rect.top()),
                                    Vec2::new(3.0, rect.height()),
                                ),
                                0.0,
                                tokens.accent_text,
                            );
                        }
                        let response =
                            fluent_checkbox(ui, is_selected, false, "Select startup entry");
                        if response.clicked() {
                            outcome.select = Some((id.clone(), shift_held));
                        }
                    });
                    row.col(|ui| {
                        ui.add_space(CHECKBOX_INSET);
                        let block = edit_block_reason(entry, elevated);
                        let response = ui
                            .add_enabled_ui(!busy && block.is_none(), |ui| {
                                fluent_checkbox(ui, entry.enabled, false, "Enable startup entry")
                            })
                            .inner;
                        let response = match block {
                            Some(reason) => response.on_disabled_hover_text(reason),
                            None => response,
                        };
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
                        ui.add(egui::Label::new(text).truncate()).on_hover_ui(|ui| {
                            ui.set_max_width(ui.spacing().tooltip_width);
                            ui.add(egui::Label::new(name_tooltip(
                                entry,
                                owner.map(|(_, name)| name),
                            )));
                        });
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
                        .on_hover_ui(|ui| {
                            ui.set_max_width(ui.spacing().tooltip_width);
                            ui.add(egui::Label::new(entry.command.as_str()));
                        });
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
                    row.col(|ui| match owner {
                        Some((app_id, name)) => {
                            if owner_cell(ui, name, dim) {
                                outcome.go_to_app = Some(app_id.to_owned());
                            }
                        }
                        None => {
                            ui.label(RichText::new("—").size(11.0).color(tokens.text_faint))
                                .on_hover_text("No installed application owns this command");
                        }
                    });
                    row.col(|ui| {
                        let clicked = ui
                            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                delete_button(ui, entry, busy, elevated)
                            })
                            .inner;
                        if clicked {
                            outcome.delete.push(id.clone());
                        }
                    });

                    let response = row.response();
                    if response.clicked() {
                        // A Shift+Click anywhere on the row extends the selection
                        // from the anchor, like the Applications table; a plain
                        // click seats the keyboard focus there, so the arrows
                        // continue from what the user last touched.
                        if shift_held {
                            outcome.select = Some((id.clone(), true));
                        }
                        outcome.focus = Some(id.clone());
                    }
                    response.context_menu(|ui| {
                        let block = edit_block_reason(entry, elevated);
                        let editable = block.is_none();
                        let label = if entry.enabled { "Disable" } else { "Enable" };
                        let toggle = ui.add_enabled(!busy && editable, egui::Button::new(label));
                        let toggle = match block {
                            Some(reason) => toggle.on_disabled_hover_text(reason),
                            None => toggle,
                        };
                        if toggle.clicked() {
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
                        if let Some((app_id, name)) = owner {
                            if ui.button(format!("Go to app: {name}")).clicked() {
                                outcome.go_to_app = Some(app_id.to_owned());
                                ui.close();
                            }
                        }
                        if ui.button("Reload list").clicked() {
                            outcome.refresh = true;
                            ui.close();
                        }
                        ui.separator();
                        let delete =
                            ui.add_enabled(!busy && editable, egui::Button::new("Delete entry…"));
                        let delete = match block {
                            Some(reason) => delete.on_disabled_hover_text(reason),
                            None => delete,
                        };
                        if delete.clicked() {
                            outcome.delete.push(id.clone());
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
    let response = quiet_text_button(ui, label);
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

/// Borderless 22px button used by the sort headers and the ownership cell.
///
/// One definition so the two surfaces can never drift: same padding, radius and
/// hover washes, and the caller paints the shared focus ring.
fn quiet_text_button(ui: &mut Ui, label: RichText) -> egui::Response {
    let tokens = *theme::tokens(ui);
    ui.scope(|ui| {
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
    .inner
}

/// The owning app, as a quiet button that opens it in Applications.
fn owner_cell(ui: &mut Ui, name: &str, dim: bool) -> bool {
    let tokens = *theme::tokens(ui);
    let color = if dim {
        tokens.text_faint
    } else {
        tokens.accent_text
    };
    let label = RichText::new(name).size(11.0).color(color);
    let response = quiet_text_button(ui, label);
    crate::ui::focus_ring(ui, &response, 4);
    response
        .on_hover_text(format!("Go to {name} in Applications"))
        .clicked()
}

fn name_tooltip(entry: &StartupEntry, owner: Option<&str>) -> String {
    let base = format!(
        "{}\n{}\n{}\n{}",
        entry.name,
        entry.source.label(),
        scope_label(entry.scope),
        entry.location
    );
    match owner {
        Some(name) => format!("{base}\nOwned by {name}"),
        None => base,
    }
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
/// Returns whether the user clicked it.
fn delete_button(ui: &mut Ui, entry: &StartupEntry, busy: bool, elevated: bool) -> bool {
    let blocked = entry.scope == StartupScope::Machine && !elevated;
    let tooltip = if blocked {
        "Restart RBU as administrator to delete machine-wide entries"
    } else {
        "Delete this startup entry"
    };
    ui.add_enabled_ui(!busy && !blocked, |ui| danger_ghost_button(ui, "Delete"))
        .inner
        .on_hover_text(tooltip)
        .on_disabled_hover_text(tooltip)
        .clicked()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::texts;
    use egui::{Event, Modifiers, PointerButton, Pos2};

    fn entry() -> StartupEntry {
        StartupEntry::new(
            "Acme Updater",
            r"C:\Program Files\Acme\updater.exe",
            StartupSource::Run,
            StartupScope::User,
            true,
            r"Software\Microsoft\Windows\CurrentVersion\Run\Acme",
        )
    }

    #[test]
    fn machine_entries_block_edits_without_elevation() {
        let machine = StartupEntry::new(
            "Acme Service",
            r"C:\Program Files\Acme\agent.exe",
            StartupSource::ScheduledTask,
            StartupScope::Machine,
            true,
            r"\Acme\Agent",
        );
        assert_eq!(
            edit_block_reason(&machine, false),
            Some(MACHINE_ELEVATION_REASON)
        );
        assert_eq!(edit_block_reason(&machine, true), None);
        assert_eq!(edit_block_reason(&entry(), false), None);
    }

    /// The row's 16px boxes in paint order: the selector first, then the Enabled
    /// toggle. The header's select-all box sits above them and is skipped, and a
    /// checkbox paints its fill and its outline as two rects at the same spot.
    fn checkbox_centers(shapes: &[egui::epaint::ClippedShape]) -> Vec<Pos2> {
        let mut boxes: Vec<Pos2> = Vec::new();
        for clipped in shapes {
            let egui::Shape::Rect(rect) = &clipped.shape else {
                continue;
            };
            let size = rect.rect.size();
            if !(14.0..=18.0).contains(&size.x) || !(14.0..=18.0).contains(&size.y) {
                continue;
            }
            let center = rect.rect.center();
            if center.y <= HEADER_HEIGHT || boxes.contains(&center) {
                continue;
            }
            boxes.push(center);
        }
        boxes
    }

    fn checkbox_center(shapes: &[egui::epaint::ClippedShape]) -> Pos2 {
        let boxes = checkbox_centers(shapes);
        assert!(
            boxes.len() >= 2,
            "the selector and the Enabled box both paint"
        );
        boxes[1]
    }

    fn selection_checkbox_center(shapes: &[egui::epaint::ClippedShape]) -> Pos2 {
        checkbox_centers(shapes)
            .first()
            .copied()
            .expect("the row selector paints a 16px box")
    }

    #[test]
    fn machine_entry_checkbox_is_blocked_without_elevation() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let entries = vec![StartupEntry::new(
            "Acme Service",
            r"C:\Program Files\Acme\agent.exe",
            StartupSource::ScheduledTask,
            StartupScope::Machine,
            true,
            r"\Acme\Agent",
        )];
        let indices = vec![0usize];
        let mut actions = Vec::new();
        let mut outcome = RowOutcome::default();
        let owners = InstallOwnerIndex::default();
        let selection = StartupSelection::default();

        let mut frame = |events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(960.0, 400.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                outcome = table(
                    ui,
                    TableView {
                        indices: &indices,
                        entries: &entries,
                        sort: StartupSort::default(),
                        busy: false,
                        elevated: false,
                        owners: &owners,
                        selection: &selection,
                        focused: None,
                        scroll_to: None,
                    },
                    &mut actions,
                );
            })
        };

        let position = checkbox_center(&frame(Vec::new()).shapes);
        frame(vec![Event::PointerMoved(position)]);
        frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);

        assert_eq!(
            outcome.toggle, None,
            "an unelevated machine entry cannot be enabled or disabled inline"
        );
    }

    #[test]
    fn user_entry_checkbox_still_toggles_unelevated() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let entries = vec![entry()];
        let id = entries[0].id.clone();
        let indices = vec![0usize];
        let mut actions = Vec::new();
        let mut outcome = RowOutcome::default();
        let owners = InstallOwnerIndex::default();
        let selection = StartupSelection::default();

        let mut frame = |events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(960.0, 400.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                outcome = table(
                    ui,
                    TableView {
                        indices: &indices,
                        entries: &entries,
                        sort: StartupSort::default(),
                        busy: false,
                        elevated: false,
                        owners: &owners,
                        selection: &selection,
                        focused: None,
                        scroll_to: None,
                    },
                    &mut actions,
                );
            })
        };

        let position = checkbox_center(&frame(Vec::new()).shapes);
        frame(vec![Event::PointerMoved(position)]);
        frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);

        assert_eq!(outcome.toggle, Some((id, false)));
    }

    #[test]
    fn the_selector_reports_plain_and_shift_clicks() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let entries = vec![entry()];
        let id = entries[0].id.clone();
        let indices = vec![0usize];
        let owners = InstallOwnerIndex::default();
        let selection = StartupSelection::default();
        let mut actions = Vec::new();
        // Every click the table reported, in frame order.
        let mut recorded: Vec<(String, bool)> = Vec::new();

        let mut frame = |events: Vec<Event>, modifiers: Modifiers| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(960.0, 400.0),
                )),
                events,
                modifiers,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let outcome = table(
                    ui,
                    TableView {
                        indices: &indices,
                        entries: &entries,
                        sort: StartupSort::default(),
                        busy: false,
                        elevated: true,
                        owners: &owners,
                        selection: &selection,
                        focused: None,
                        scroll_to: None,
                    },
                    &mut actions,
                );
                if let Some(select) = outcome.select {
                    recorded.push(select);
                }
            })
        };

        let shapes = frame(Vec::new(), Modifiers::NONE).shapes;
        let selector = selection_checkbox_center(&shapes);
        let name = crate::test_support::texts(&shapes)
            .into_iter()
            .find(|(label, _)| label == "Acme Updater")
            .map(|(_, rect)| rect.center())
            .expect("the row paints its name");
        let mut click = |position: Pos2, modifiers: Modifiers| {
            frame(vec![Event::PointerMoved(position)], modifiers);
            for pressed in [true, false] {
                frame(
                    vec![Event::PointerButton {
                        pos: position,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers,
                    }],
                    modifiers,
                );
            }
        };

        click(selector, Modifiers::NONE);
        // Holding Shift asks the state for the visible range instead.
        click(selector, Modifiers::SHIFT);
        // A Shift+Click anywhere on the row extends the same way.
        click(name, Modifiers::SHIFT);
        drop(click);

        assert_eq!(
            recorded,
            vec![(id.clone(), false), (id.clone(), true), (id, true)],
            "a plain click toggles one row; Shift+Click extends from the anchor"
        );
    }

    #[test]
    fn inline_delete_button_reports_the_entry() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let entries = vec![entry()];
        let id = entries[0].id.clone();
        let indices = vec![0usize];
        let mut actions = Vec::new();
        let mut outcome = RowOutcome::default();
        let owners = InstallOwnerIndex::default();
        let selection = StartupSelection::default();

        let mut frame = |events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(960.0, 400.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                outcome = table(
                    ui,
                    TableView {
                        indices: &indices,
                        entries: &entries,
                        sort: StartupSort::default(),
                        busy: false,
                        elevated: true,
                        owners: &owners,
                        selection: &selection,
                        focused: None,
                        scroll_to: None,
                    },
                    &mut actions,
                );
            })
        };

        let output = frame(Vec::new());
        let position = texts(&output.shapes)
            .into_iter()
            .find(|(label, _)| label == "Delete")
            .map(|(_, rect)| rect.center())
            .expect("the inline Delete button paints");

        frame(vec![Event::PointerMoved(position)]);
        frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);

        assert_eq!(
            outcome.delete.as_slice(),
            &[id],
            "clicking the inline Delete button must request that entry"
        );
    }
}
