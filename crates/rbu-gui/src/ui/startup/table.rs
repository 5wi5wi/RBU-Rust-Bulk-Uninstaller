//! Startup table: the virtualized rows, sortable headers, cells, and row actions.

use egui::{FontId, Response};

use super::confirm::copy_item;
use super::*;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::ui::column_resize::{self, ColumnSpec};

/// `Some(reason)` when an entry's Enabled state and row actions are blocked.
/// Machine-wide rows need administrator rights for both the status toggle and
/// the context-menu actions, so the widgets are disabled instead of failing later.
fn edit_block_reason(
    entry: &StartupEntry,
    elevated: bool,
    lang: UiLanguage,
) -> Option<&'static str> {
    (entry.scope == StartupScope::Machine && !elevated).then_some(machine_elevation_reason(lang))
}

/// Connected status rail: green for a healthy enabled entry, amber for an
/// enabled entry with a missing target, and no rail for a disabled entry.
fn startup_rail_color(
    entry: &StartupEntry,
    warning: bool,
    tokens: &theme::Tokens,
) -> Option<egui::Color32> {
    if !entry.enabled {
        None
    } else if warning {
        Some(tokens.rail_warning)
    } else {
        Some(tokens.rail_success)
    }
}

/// Optional startup columns for one table width. Narrowing a width only ever
/// clears flags, so the sets stay strictly nested like the Applications set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Columns {
    app: bool,
    source: bool,
    scope: bool,
    status: bool,
}

impl Columns {
    fn all() -> Self {
        Self {
            app: true,
            source: true,
            scope: true,
            status: true,
        }
    }

    fn min_width(self) -> f32 {
        let mut sum = SELECT_WIDTH + ICON_WIDTH + NAME_MIN + COMMAND_MIN;
        let mut count = 4;
        for (visible, width) in [
            (self.app, APP_MIN),
            (self.source, SOURCE_MIN),
            (self.scope, SCOPE_MIN),
            (self.status, STATUS_MIN),
        ] {
            if visible {
                sum += width;
                count += 1;
            }
        }
        sum + COLUMN_GAP * (count - 1) as f32
    }

    fn mask(self) -> u32 {
        1 | 1 << 1
            | u32::from(self.app) << 2
            | u32::from(self.source) << 3
            | u32::from(self.scope) << 4
            | u32::from(self.status) << 5
    }
}

/// Drop order: the linked app, then Scope, Source, and finally Status. `Name`
/// and `Command` never drop, so they keep the generous room the task asks for.
fn visible_columns(table_width: f32) -> Columns {
    let mut columns = Columns::all();
    if table_width >= columns.min_width() {
        return columns;
    }
    for next in [
        |c: &mut Columns| c.app = false,
        |c: &mut Columns| c.scope = false,
        |c: &mut Columns| c.source = false,
        |c: &mut Columns| c.status = false,
    ] {
        next(&mut columns);
        if table_width >= columns.min_width() {
            break;
        }
    }
    columns
}

/// Weighted column widths for one table width. Name stays bounded, secondary
/// columns absorb a small share of slack, and Command gets the rest so long
/// command lines are not unnecessarily truncated.
#[derive(Clone, Copy, Debug)]
struct ColumnWidths {
    name: f32,
    app: f32,
    source: f32,
    scope: f32,
    status: f32,
}

fn column_widths(available: f32, columns: Columns) -> ColumnWidths {
    let slack = (available - columns.min_width()).max(0.0);
    let name = (NAME_MIN + slack * 0.26).min(NAME_MAX);
    let app = if columns.app {
        (APP_MIN + slack * 0.12).min(APP_MAX)
    } else {
        0.0
    };
    let source = if columns.source {
        (SOURCE_MIN + slack * 0.03).min(SOURCE_MAX)
    } else {
        0.0
    };
    let scope = if columns.scope {
        (SCOPE_MIN + slack * 0.03).min(SCOPE_MAX)
    } else {
        0.0
    };
    let status = if columns.status {
        (STATUS_MIN + slack * 0.04).min(STATUS_MAX)
    } else {
        0.0
    };
    ColumnWidths {
        name,
        app,
        source,
        scope,
        status,
    }
}

pub(super) fn table(
    ui: &mut Ui,
    view: TableView<'_>,
    icons: &mut IconCache,
    requests: &Sender<IconRequest>,
    actions: &mut Vec<StartupAction>,
    lang: UiLanguage,
) -> RowOutcome {
    let TableView {
        model,
        indices,
        entries,
        sort,
        busy,
        elevated,
        selection,
        focused,
        scroll_to,
        warnings,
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
        ui.spacing_mut().item_spacing = Vec2::new(COLUMN_GAP, 0.0);
        ui.spacing_mut().scroll = theme::gutter_scroll_style();
        ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, tokens.text);
        // Content rect, already 1px inside the card stroke: the header band and
        // every divider stay off the rounded border.
        let table_rect = ui.max_rect();
        let available = ui.available_width();
        let gutter = ui.spacing().scroll.allocated_width();
        let layout_width = (available - gutter).max(0.0);
        let content_rect = Rect::from_min_max(
            table_rect.min,
            egui::pos2(
                (table_rect.right() - gutter).max(table_rect.left()),
                table_rect.bottom(),
            ),
        );
        let columns = visible_columns(layout_width);
        let widths = column_widths(layout_width, columns);
        let specs_for = |columns: Columns| {
            let mut specs = vec![
                ColumnSpec::fixed("select", SELECT_WIDTH),
                ColumnSpec::fixed("icon", ICON_WIDTH),
                ColumnSpec::resizable("name", NAME_MIN, widths.name, NAME_MAX),
                ColumnSpec::flexible(
                    "command",
                    COMMAND_MIN,
                    COMMAND_RESIZE_MIN,
                    COMMAND_MAX,
                ),
            ];
            if columns.app {
                specs.push(ColumnSpec::resizable("app", APP_MIN, widths.app, APP_MAX));
            }
            if columns.source {
                specs.push(ColumnSpec::resizable(
                    "source",
                    SOURCE_MIN,
                    widths.source,
                    SOURCE_MAX,
                ));
            }
            if columns.scope {
                specs.push(ColumnSpec::resizable(
                    "scope",
                    SCOPE_MIN,
                    widths.scope,
                    SCOPE_MAX,
                ));
            }
            if columns.status {
                specs.push(ColumnSpec::resizable(
                    "status",
                    STATUS_MIN,
                    widths.status,
                    STATUS_MAX,
                ));
            }
            specs
        };
        let specs = specs_for(columns);
        let resolved = column_resize::layout(ui, "startup", &specs, layout_width, COLUMN_GAP);
        let mut resolved_index = 4;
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

        let content_width = (resolved.iter().sum::<f32>()
            + COLUMN_GAP * resolved.len().saturating_sub(1) as f32)
            .max(layout_width);
        let mut table_scroll = None;
        let mut scrolled_rect = content_rect;
        let _ = ui.allocate_ui_with_layout(
            Vec2::new(table_rect.width(), table_rect.height()),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_min_width(table_rect.width());
                ui.set_min_height(table_rect.height());
                let viewport = Rect::from_min_size(
                    table_rect.min,
                    Vec2::new(layout_width, table_rect.height()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(viewport), |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt(("startup-table-hscroll", columns.mask()))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_min_width(content_width);
                            ui.set_max_width(content_width);
                            let scroll_left = ui.max_rect().left();
                            scrolled_rect = Rect::from_min_max(
                                egui::pos2(scroll_left, content_rect.top()),
                                egui::pos2(scroll_left + content_width, content_rect.bottom()),
                            );
                            let row_rect = scrolled_rect;
                            let table_id = ("startup-table", columns.mask());
            let scroll_row =
                scroll_to.and_then(|id| indices.iter().position(|index| entries[*index].id == id));
            let mut builder = TableBuilder::new(ui)
                .id_salt(table_id)
                .striped(false)
                .resizable(false)
                .auto_shrink([false, false])
                .scroll_bar_visibility(
                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                )
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::exact(resolved[0]))
                .column(Column::exact(resolved[1]))
                .column(Column::exact(resolved[2]).clip(true))
                .column(Column::exact(resolved[3]).clip(true));
            if columns.app {
                builder = builder.column(Column::exact(resolved[resolved_index]).clip(true));
                resolved_index += 1;
            }
            if columns.source {
                builder = builder.column(Column::exact(resolved[resolved_index]).clip(true));
                resolved_index += 1;
            }
            if columns.scope {
                builder = builder.column(Column::exact(resolved[resolved_index]).clip(true));
                resolved_index += 1;
            }
            if columns.status {
                builder = builder.column(Column::exact(resolved[resolved_index]).clip(true));
            }
            // `None` keeps a keyboard step from re-centering the view; only an
            // off-screen row scrolls.
            if let Some(row) = scroll_row {
                builder = builder.scroll_to_row(row, None);
            }
            let output = builder
                .header(HEADER_HEIGHT, |mut header| {
                    header.col(|ui| {
                        divider(ui, row_rect, &tokens);
                        pad_checkbox(ui);
                        let label = if all_selected {
                            i18n::t(lang, TextKey::CommonClearSelection)
                        } else {
                            i18n::t(lang, TextKey::StartupTableSelectAllShownStartupEntries)
                        };
                        if fluent_checkbox(ui, all_selected, some_selected, label).clicked() {
                            if all_selected {
                                outcome.clear_selection = true;
                            } else {
                                outcome.select_all = true;
                            }
                        }
                    });
                    header.col(|_ui| {});
                    for column in [StartupSortColumn::Name, StartupSortColumn::Command] {
                        header.col(|ui| {
                            if sortable_header(ui, column, sort, lang) {
                                outcome.sort = Some(column);
                            }
                        });
                    }
                    if columns.app {
                        header.col(|ui| {
                            ui.label(
                                RichText::new(i18n::t(lang, TextKey::StartupTableApp))
                                    .font(egui::FontId::new(11.0, theme::semibold_family()))
                                    .color(tokens.text_muted),
                            )
                            .on_hover_text(i18n::t(lang, TextKey::StartupTableApplicationWhoseInstallFolderContainsThisCommand));
                        });
                    }
                    for column in [StartupSortColumn::Source, StartupSortColumn::Scope] {
                        let visible = match column {
                            StartupSortColumn::Source => columns.source,
                            _ => columns.scope,
                        };
                        if visible {
                            header.col(|ui| {
                                if sortable_header(ui, column, sort, lang) {
                                    outcome.sort = Some(column);
                                }
                            });
                        }
                    }
                    if columns.status {
                        header.col(|ui| {
                            if sortable_header(ui, StartupSortColumn::Enabled, sort, lang) {
                                outcome.sort = Some(StartupSortColumn::Enabled);
                            }
                        });
                    }
                    header_bottom = Some(header.response().rect.bottom());
                })
                .body(|body| {
                    body.rows(ROW_HEIGHT, indices.len(), |mut row| {
                        let entry = &entries[indices[row.index()]];
                        let id = entry.id.as_str();
                        let dim = !entry.enabled;
                        let owner = model.startup_links().owner_for_entry(id);
                        let owner_app = owner.and_then(|(app_id, _)| model.app(app_id));
                        // The focused row renders with the same selection fill the
                        // Applications table uses, so Up/Down has a visible target.
                        row.set_selected(focused == Some(id));

                        row.col(|ui| {
                            let rect = ui.max_rect();
                            let clip = ui.clip_rect();
                            let viewport = Rect::from_min_max(
                                egui::pos2(row_rect.left(), clip.top()),
                                egui::pos2(row_rect.right(), clip.bottom()),
                            );
                            let row_painter = ui
                                .ctx()
                                .layer_painter(ui.layer_id())
                                .with_clip_rect(viewport);
                            let warning = warnings.contains(id);
                            if entry.enabled {
                                let tint = if warning {
                                    tokens.warning_soft
                                } else {
                                    tokens.success_soft
                                };
                                row_painter.rect_filled(
                                    Rect::from_min_max(
                                        egui::pos2(row_rect.left(), rect.top()),
                                        egui::pos2(row_rect.right(), rect.bottom()),
                                    ),
                                    0.0,
                                    tint,
                                );
                            }
                            divider(ui, row_rect, &tokens);
                            if let Some(color) = startup_rail_color(entry, warning, &tokens) {
                                row_painter.rect_filled(
                                    Rect::from_min_size(
                                        egui::pos2(row_rect.left(), rect.top()),
                                        Vec2::new(3.0, rect.height()),
                                    ),
                                    CornerRadius::ZERO,
                                    color,
                                );
                            }
                            let is_selected = selection.contains(id);
                            if is_selected {
                                // Inset 5px beside the 3px status rail, matching
                                // the Applications selection rail geometry.
                                row_painter.rect_filled(
                                    Rect::from_min_size(
                                        egui::pos2(row_rect.left() + 3.0 + 2.0, rect.top()),
                                        Vec2::new(3.0, rect.height()),
                                    ),
                                    CornerRadius::ZERO,
                                    tokens.accent_text,
                                );
                            }
                            pad_checkbox(ui);
                            let response =
                                fluent_checkbox(ui, is_selected, false, i18n::t(lang, TextKey::StartupTableSelectStartupEntry));
                            if response.clicked() {
                                outcome.select = Some((id.to_owned(), shift_held));
                            }
                        });
                        row.col(|ui| {
                            startup_icon(ui, entry, owner_app, ICON_SIZE, icons, requests, dim, lang);
                        });
                        row.col(|ui| {
                            // Disabled rows drop weight and colour rather than the
                            // tile, which keeps the row scannable.
                            let text = if dim {
                                RichText::new(&entry.name)
                                    .size(theme::TYPE_SECONDARY)
                                    .color(tokens.text_muted)
                            } else {
                                theme::semibold(&entry.name, 12.5)
                            };
                            if let Some(path) = &entry.missing_target {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(i18n::t(lang, TextKey::CommonTargetMissing))
                                            .size(11.0)
                                            .color(tokens.warning),
                                    )
                                    .on_hover_text(path.display().to_string());
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        ui.add(egui::Label::new(text).truncate())
                                            .on_hover_text(&entry.name);
                                    });
                                });
                                return;
                            }
                            ui.add(egui::Label::new(text).truncate()).on_hover_ui(|ui| {
                                ui.set_max_width(ui.spacing().tooltip_width);
                                ui.add(egui::Label::new(name_tooltip(
                                    entry,
                                    owner.map(|(_, name)| name),
                                 lang)));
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
                        if columns.app {
                            row.col(|ui| match owner {
                                Some((app_id, name)) => {
                                    if owner_cell(ui, name, dim, lang) {
                                        outcome.go_to_app = Some(app_id.to_owned());
                                    }
                                }
                                None => {
                                    ui.label(RichText::new("—").size(12.0).color(tokens.text_faint))
                                        .on_hover_text(i18n::t(lang, TextKey::StartupInspectorNoInstalledAppCouldBeMatched));
                                }
                            });
                        }
                        if columns.source {
                            row.col(|ui| {
                                crate::ui::table_pill_colored(
                                    ui,
                                    source_label(entry.source, lang),
                                    tokens.startup_source_pill(entry.source),
                                    &i18n::fill(lang, TextKey::StartupTableStartupSource, &[("0", (entry.source.label()))]),
                                );
                            });
                        }
                        if columns.scope {
                            row.col(|ui| {
                                crate::ui::table_pill_colored(
                                    ui,
                                    scope_label(entry.scope, lang),
                                    tokens.startup_scope_pill(entry.scope),
                                    if entry.scope == StartupScope::Machine {
                                        i18n::t(lang, TextKey::StartupTableAppliesToEveryUser)
                                    } else {
                                        i18n::t(lang, TextKey::StartupTableAppliesToThisUser)
                                    },
                                );
                            });
                        }
                        if columns.status {
                            row.col(|ui| {
                                if status_cell(ui, entry, busy, elevated, lang).clicked() {
                                    outcome.toggle = Some((id.to_owned(), !entry.enabled));
                                }
                            });
                        }

                        let response = row.response();
                        if response.clicked() {
                            // A Shift+Click anywhere on the row extends the selection
                            // from the anchor, like the Applications table; a plain
                            // click seats the keyboard focus there, so the arrows
                            // continue from what the user last touched.
                            if shift_held {
                                outcome.select = Some((id.to_owned(), true));
                            }
                            outcome.focus = Some(id.to_owned());
                        }
                        response.context_menu(|ui| {
        let block = edit_block_reason(entry, elevated, lang);
                            let editable = block.is_none();
                            let label = if entry.enabled { i18n::t(lang, TextKey::CommonDisable) } else { i18n::t(lang, TextKey::CommonEnable) };
                            let toggle = ui.add_enabled(!busy && editable, egui::Button::new(label));
                            let toggle = match block {
                                Some(reason) => toggle.on_disabled_hover_text(reason),
                                None => toggle,
                            };
                            if toggle.clicked() {
                                outcome.toggle = Some((id.to_owned(), !entry.enabled));
                                ui.close();
                            }
                            ui.menu_button(i18n::t(lang, TextKey::CommonCopy), |ui| {
                                copy_item(ui, i18n::t(lang, TextKey::CommonName), "name", Some(&entry.name), actions);
                                copy_item(ui, i18n::t(lang, TextKey::CommonCommand), "command", Some(&entry.command), actions);
                                copy_item(
                                    ui,
                                    i18n::t(lang, TextKey::StartupTableLocationKey),
                                    "location",
                                    Some(&entry.location),
                                    actions,
                                );
                            });
                            if ui.button(i18n::t(lang, TextKey::StartupTableOpenFileLocation)).clicked() {
                                actions.push(StartupAction::OpenLocation {
                                    command: entry.location_command(),
                                });
                                ui.close();
                            }
                            if let Some((app_id, name)) = owner {
                                if ui.button(i18n::fill(lang, TextKey::StartupTableGoToApp, &[("name", name)])).clicked() {
                                    outcome.go_to_app = Some(app_id.to_owned());
                                    ui.close();
                                }
                            }
                            if let Some(app) = uninstall_owner(entry, model) {
                                if ui
                                    .add_enabled(
                                        !busy,
                                        egui::Button::new(i18n::fill(lang, TextKey::StartupTableUninstall, &[("0", &(app.display_name).to_string())])),
                                    )
                                    .on_hover_text(i18n::fill(lang, TextKey::CommonReviewUninstalling, &[("0", &(app.display_name).to_string())]))
                                    .clicked()
                                {
                                    actions.push(StartupAction::UninstallApp {
                                        app_id: app.id.clone(),
                                    });
                                    ui.close();
                                }
                            }
                            if ui.button(i18n::t(lang, TextKey::StartupTableReloadList)).clicked() {
                                outcome.refresh = true;
                                ui.close();
                            }
                            ui.separator();
                            let delete = ui.add_enabled(
                                !busy && editable,
                                egui::Button::new(i18n::t(lang, TextKey::StartupTableRemoveStartupEntry)),
                            );
                            let delete = match block {
                                Some(reason) => delete.on_disabled_hover_text(reason),
                                None => delete,
                            };
                            if delete.clicked() {
                                outcome.delete.push(id.to_owned());
                                ui.close();
                            }
                        });
                    });
                });
                            table_scroll = Some(output);
                        });
                });
                if let Some(output) = table_scroll.as_ref() {
                    let gutter_rect = Rect::from_min_max(
                        egui::pos2(
                            (table_rect.right() - gutter).max(table_rect.left()),
                            table_rect.top(),
                        ),
                        egui::pos2(table_rect.right(), table_rect.bottom()),
                    );
                    column_resize::pinned_vertical_scrollbar(
                        ui,
                        "startup",
                        gutter_rect,
                        output,
                    );
                }
            },
        );

        if let Some(bottom) = header_bottom {
            let y = (bottom - 0.5).round();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(content_rect.left(), y),
                    egui::pos2(content_rect.right(), y + 1.0),
                ),
                0.0,
                tokens.border,
            );
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(content_rect), |ui| {
            ui.set_clip_rect(content_rect);
            column_resize::dividers(
                ui,
                "startup",
                scrolled_rect,
                &specs,
                &resolved,
                COLUMN_GAP,
            );
        });
    });

    outcome
}

/// Centers the 16px checkbox in its 42px gutter.
fn pad_checkbox(ui: &mut Ui) {
    ui.add_space(((ui.available_width() - 16.0) * 0.5).max(0.0));
}

fn sortable_header(
    ui: &mut Ui,
    column: StartupSortColumn,
    sort: StartupSort,
    lang: UiLanguage,
) -> bool {
    let tokens = *theme::tokens(ui);
    let active = sort.column == column;
    let color = if active {
        tokens.text
    } else {
        tokens.text_muted
    };
    let label = RichText::new(column.label(lang))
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
        .on_hover_text(i18n::fill(
            lang,
            TextKey::StartupTableSortBy,
            &[("0", (column.label(lang)))],
        ))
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
fn owner_cell(ui: &mut Ui, name: &str, dim: bool, lang: UiLanguage) -> bool {
    let tokens = *theme::tokens(ui);
    let color = if dim {
        theme::dimmed_accent_text(&tokens)
    } else {
        tokens.accent_text
    };
    let label = RichText::new(name).size(12.0).color(color);
    let response = quiet_text_button(ui, label);
    crate::ui::focus_ring(ui, &response, 4);
    response
        .on_hover_ui(|ui| {
            ui.label(i18n::fill(
                lang,
                TextKey::StartupInspectorGoToInApplications,
                &[("name", name)],
            ));
        })
        .clicked()
}

fn name_tooltip(entry: &StartupEntry, owner: Option<&str>, lang: UiLanguage) -> String {
    let base = format!(
        "{}\n{}\n{}\n{}",
        entry.name,
        entry.source.label(),
        scope_label_raw(entry.scope, lang),
        entry.location
    );
    match owner {
        Some(name) => i18n::fill(
            lang,
            TextKey::StartupTableOwnedBy,
            &[("base", &base), ("name", name)],
        ),
        None => i18n::display_text(lang, &base),
    }
}

/// `● Enabled` / `Disabled`, in the Applications status-cell style.
///
/// The label is the control: clicking it toggles the entry, so there is no
/// second checkbox column. Pending operations and machine-wide rows an
/// unelevated RBU cannot change render disabled with the reason on hover.
fn status_cell(
    ui: &mut Ui,
    entry: &StartupEntry,
    busy: bool,
    elevated: bool,
    lang: UiLanguage,
) -> Response {
    let tokens = *theme::tokens(ui);
    let block = edit_block_reason(entry, elevated, lang);
    let enabled = entry.enabled;
    let label = if enabled {
        i18n::t(lang, TextKey::CommonEnabled)
    } else {
        i18n::t(lang, TextKey::CommonDisabled)
    };
    let color = if enabled {
        tokens.text_muted
    } else {
        tokens.text_faint
    };
    let response = ui
        .add_enabled_ui(!busy && block.is_none(), |ui| {
            let galley =
                ui.painter()
                    .layout_no_wrap(label.to_owned(), FontId::proportional(11.5), color);
            let track_width = 26.0;
            let track_height = 14.0;
            let gap = 6.0;
            let width = track_width + gap + galley.size().x;
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::click());
            if response.hovered() && ui.is_enabled() {
                ui.painter().rect_filled(
                    rect.expand2(Vec2::new(4.0, 2.0)),
                    CornerRadius::same(4),
                    tokens.overlay_hover,
                );
            }
            // Painted inline toggle switch: the knob slides between off and on
            // over 120ms with the stable per-entry animation id.
            let progress = ui.ctx().animate_bool_with_time(
                egui::Id::new(("rbu.startup.toggle", entry.id.as_str())),
                enabled,
                0.12,
            );
            let eased = 1.0 - (1.0 - progress).powi(3);
            let track = Rect::from_min_size(
                egui::pos2(rect.left(), rect.center().y - track_height / 2.0),
                Vec2::new(track_width, track_height),
            );
            let track_fill = if !enabled {
                tokens.control_border
            } else if ui.is_enabled() {
                tokens.success
            } else {
                tokens.control_border_hover
            };
            ui.painter()
                .rect_filled(track, CornerRadius::same(7), track_fill);
            let knob_radius = 5.0;
            let knob_x = track.left()
                + knob_radius
                + 2.0
                + eased * (track_width - 2.0 * (knob_radius + 2.0));
            ui.painter().circle_filled(
                egui::pos2(knob_x, track.center().y),
                knob_radius,
                tokens.on_accent,
            );
            ui.painter().galley(
                egui::pos2(
                    rect.left() + track_width + gap,
                    rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                color,
            );
            response
        })
        .inner;
    let response = match block {
        Some(reason) => response.on_disabled_hover_text(reason),
        None if busy => response.on_disabled_hover_text(i18n::t(
            lang,
            TextKey::StartupTableAnEntryOperationIsAlreadyRunning,
        )),
        None => response.on_hover_text(if enabled {
            i18n::t(lang, TextKey::StartupTableDisableThisStartupEntry)
        } else {
            i18n::t(lang, TextKey::StartupTableEnableThisStartupEntry)
        }),
    };
    crate::ui::focus_ring(ui, &response, 4);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), enabled, label)
    });
    response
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
    use crate::i18n::UiLanguage;
    use crate::test_support::{rects_with_radius, texts};
    use egui::{Event, Modifiers, PointerButton, Pos2};
    use std::sync::mpsc::{self, Receiver};

    fn entry() -> StartupEntry {
        StartupEntry::new(
            "Acme Updater",
            r"C:\Program Files\Acme\updater.exe",
            StartupSource::Run,
            StartupScope::User,
            true,
            r"HKLM64\Software\Microsoft\Windows\CurrentVersion\Run",
        )
    }

    fn machine_entry() -> StartupEntry {
        StartupEntry::new(
            "Acme Service",
            r"C:\Program Files\Acme\agent.exe",
            StartupSource::ScheduledTask,
            StartupScope::Machine,
            true,
            r"\Acme\Agent",
        )
    }

    /// Runs the real table headlessly, so cell geometry and click reporting are
    /// asserted on what reached the screen.
    struct Harness {
        ctx: egui::Context,
        entries: Vec<StartupEntry>,
        indices: Vec<usize>,
        model: AppListModel,
        selection: StartupSelection,
        actions: Vec<StartupAction>,
        icons: IconCache,
        requests: mpsc::Sender<IconRequest>,
        _request_rx: Receiver<IconRequest>,
        warnings: BTreeSet<String>,
        outcome: RowOutcome,
    }

    impl Harness {
        fn new(entries: Vec<StartupEntry>) -> Self {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let (requests, _request_rx) = mpsc::channel();
            let warnings = crate::state::startup::startup_warning_ids(&entries);
            Self {
                ctx,
                indices: (0..entries.len()).collect(),
                entries,
                model: AppListModel::default(),
                selection: StartupSelection::default(),
                actions: Vec::new(),
                icons: IconCache::default(),
                requests,
                _request_rx,
                warnings,
                outcome: RowOutcome::default(),
            }
        }

        fn run(
            &mut self,
            events: Vec<Event>,
            modifiers: Modifiers,
            elevated: bool,
        ) -> Vec<egui::epaint::ClippedShape> {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(960.0, 400.0),
                )),
                events,
                modifiers,
                ..Default::default()
            };
            let Self {
                ctx,
                entries,
                indices,
                model,
                selection,
                actions,
                icons,
                requests,
                outcome,
                warnings,
                ..
            } = self;
            ctx.run_ui(input, |ui| {
                *outcome = table(
                    ui,
                    TableView {
                        model,
                        indices,
                        entries,
                        sort: StartupSort::default(),
                        busy: false,
                        elevated,
                        selection,
                        focused: None,
                        scroll_to: None,
                        warnings,
                    },
                    icons,
                    requests,
                    actions,
                    UiLanguage::En,
                );
            })
            .shapes
        }

        fn click(&mut self, position: Pos2, modifiers: Modifiers, elevated: bool) {
            self.run(vec![Event::PointerMoved(position)], modifiers, elevated);
            for pressed in [true, false] {
                self.run(
                    vec![Event::PointerButton {
                        pos: position,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers,
                    }],
                    modifiers,
                    elevated,
                );
            }
        }

        fn label_center(shapes: &[egui::epaint::ClippedShape], label: &str) -> Pos2 {
            texts(shapes)
                .into_iter()
                .find(|(text, _)| text == label)
                .map(|(_, rect)| rect.center())
                .unwrap_or_else(|| panic!("the table paints {label:?}"))
        }
    }

    /// The row selector's 16px box, skipping the header's select-all box.
    fn selection_checkbox_center(shapes: &[egui::epaint::ClippedShape]) -> Pos2 {
        for clipped in shapes {
            let egui::Shape::Rect(rect) = &clipped.shape else {
                continue;
            };
            let size = rect.rect.size();
            if !(14.0..=18.0).contains(&size.x) || !(14.0..=18.0).contains(&size.y) {
                continue;
            }
            if rect.rect.center().y > HEADER_HEIGHT {
                return rect.rect.center();
            }
        }
        panic!("the row selector paints a 16px box");
    }

    #[test]
    fn machine_entries_block_edits_without_elevation() {
        let machine = machine_entry();
        assert_eq!(
            edit_block_reason(&machine, false, UiLanguage::En),
            Some(machine_elevation_reason(UiLanguage::En))
        );
        assert_eq!(edit_block_reason(&machine, true, UiLanguage::En), None);
        assert_eq!(edit_block_reason(&entry(), false, UiLanguage::En), None);
    }

    #[test]
    fn visible_columns_drop_in_the_documented_order() {
        // The full set fits the 960px window even with the 240px sidebar open.
        assert_eq!(visible_columns(936.0), Columns::all());
        assert_eq!(visible_columns(Columns::all().min_width()), Columns::all());
        // Narrower widths drop App, Scope, Source, then Status; Name and Command
        // are always visible.
        let all_min = Columns::all().min_width();
        let below_all = visible_columns(all_min - 1.0);
        assert!(!below_all.app && below_all.scope && below_all.source && below_all.status);
        let without_app = Columns {
            app: false,
            ..Columns::all()
        };
        let without_app = visible_columns(without_app.min_width());
        assert!(!without_app.app && without_app.scope && without_app.source && without_app.status);
        let without_scope_spec = Columns {
            scope: false,
            ..Columns {
                app: false,
                ..Columns::all()
            }
        };
        let without_scope = visible_columns(without_scope_spec.min_width());
        assert!(
            !without_scope.app
                && !without_scope.scope
                && without_scope.source
                && without_scope.status
        );
        let without_source_spec = Columns {
            source: false,
            ..without_scope_spec
        };
        let without_source = visible_columns(without_source_spec.min_width());
        assert!(
            !without_source.app
                && !without_source.scope
                && !without_source.source
                && without_source.status
        );
        let without_status_spec = Columns {
            status: false,
            ..without_source_spec
        };
        let without_status = visible_columns(without_status_spec.min_width());
        assert!(
            !without_status.app
                && !without_status.scope
                && !without_status.source
                && !without_status.status
        );
        for width in [
            936.0,
            all_min,
            without_app.min_width(),
            without_scope.min_width(),
            without_source.min_width(),
            without_status.min_width(),
        ] {
            assert!(
                visible_columns(width).min_width() <= width,
                "columns do not fit {width}"
            );
        }
        assert_eq!(
            visible_columns(without_status_spec.min_width()).min_width(),
            without_status_spec.min_width()
        );
    }

    #[test]
    fn the_selector_reports_plain_and_shift_clicks() {
        let mut harness = Harness::new(vec![entry()]);
        let shapes = harness.run(Vec::new(), Modifiers::NONE, true);
        let selector = selection_checkbox_center(&shapes);
        let name = Harness::label_center(&shapes, "Acme Updater");

        harness.click(selector, Modifiers::NONE, true);
        let plain = harness.outcome.select.clone();
        harness.run(Vec::new(), Modifiers::NONE, true);
        harness.click(name, Modifiers::SHIFT, true);
        let shifted = harness.outcome.select.clone();

        assert_eq!(plain, Some((entry().id.clone(), false)));
        assert_eq!(shifted, Some((entry().id, true)));
    }

    #[test]
    fn user_status_cell_toggles_unelevated() {
        let mut harness = Harness::new(vec![entry()]);
        let shapes = harness.run(Vec::new(), Modifiers::NONE, false);
        let position = Harness::label_center(&shapes, "Enabled");
        harness.click(position, Modifiers::NONE, false);
        assert_eq!(harness.outcome.toggle, Some((entry().id, false)));
    }

    #[test]
    fn machine_status_cell_is_blocked_without_elevation() {
        let mut harness = Harness::new(vec![machine_entry()]);
        let shapes = harness.run(Vec::new(), Modifiers::NONE, false);
        let position = Harness::label_center(&shapes, "Enabled");
        harness.click(position, Modifiers::NONE, false);
        assert_eq!(
            harness.outcome.toggle, None,
            "an unelevated machine entry cannot be toggled"
        );
    }

    #[test]
    fn the_icon_column_paints_the_fallback_tile_before_the_name() {
        let mut harness = Harness::new(vec![entry()]);
        let shapes = harness.run(Vec::new(), Modifiers::NONE, true);
        // The 20px monogram tile is a radius-6 fill; buttons are taller, so the
        // size pins the icon cell.
        let tile = rects_with_radius(&shapes, 6)
            .into_iter()
            .find(|rect| (rect.width() - 20.0).abs() < 0.5 && (rect.height() - 20.0).abs() < 0.5)
            .expect("the icon column paints its 20px fallback tile");
        assert!(
            (45.0..=65.0).contains(&tile.center().x),
            "the tile sits in the 26px icon column: {tile:?}"
        );
    }

    #[test]
    fn source_and_scope_paint_the_shared_compact_pills_in_both_themes() {
        for theme_setting in [
            crate::state::settings::ThemeSetting::Light,
            crate::state::settings::ThemeSetting::Dark,
        ] {
            let mut harness = Harness::new(vec![entry(), machine_entry()]);
            let mut applied_theme = None;
            let mut applied_dark = None;
            theme::apply(
                &harness.ctx,
                theme_setting,
                &mut applied_theme,
                &mut applied_dark,
            );
            let shapes = harness.run(Vec::new(), Modifiers::NONE, true);
            let pills = rects_with_radius(&shapes, 9);
            let tokens =
                *theme::tokens_for(theme_setting == crate::state::settings::ThemeSetting::Dark);
            for (label, expected) in [
                ("Run", tokens.startup_source_pill(StartupSource::Run)),
                (
                    "Task",
                    tokens.startup_source_pill(StartupSource::ScheduledTask),
                ),
                ("User", tokens.startup_scope_pill(StartupScope::User)),
                ("Machine", tokens.startup_scope_pill(StartupScope::Machine)),
            ] {
                assert!(
                    shapes.iter().any(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect) =>
                            rect.fill == expected.fill
                                && rect.corner_radius.nw == 9
                                && (rect.rect.height() - 20.0).abs() < 0.1,
                        _ => false,
                    }),
                    "{theme_setting:?}: missing {label} startup pill fill {:?} (pills: {pills:?})",
                    expected.fill
                );
            }
            let labels: Vec<String> = texts(&shapes).into_iter().map(|(label, _)| label).collect();
            for expected in [
                "Source", "Scope", "Status", "Enabled", "Run", "Task", "User", "Machine",
            ] {
                assert!(
                    labels.iter().any(|label| label == expected),
                    "the table does not paint {expected:?}: {labels:?}"
                );
            }
        }
    }

    #[test]
    fn status_toggle_switch_paints_track_knob_and_animates_between_states() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut applied_theme = None;
        let mut applied_dark = None;
        theme::apply(
            &ctx,
            crate::state::settings::ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        let mut state = entry();
        let mut run = |enabled: bool, time: f64| -> (Rect, Pos2, Vec<String>) {
            state.enabled = enabled;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 80.0))),
                time: Some(time),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                theme::apply(
                    ui.ctx(),
                    crate::state::settings::ThemeSetting::Light,
                    &mut None,
                    &mut None,
                );
                let tokens = *theme::tokens(ui);
                let _ = ui.allocate_ui(Vec2::new(200.0, 24.0), |ui| {
                    let _ = status_cell(ui, &state, false, true, UiLanguage::En);
                });
                let _ = tokens;
            });
            let mut track = None;
            let mut knob = None;
            let mut labels = Vec::new();
            for clipped in &output.shapes {
                match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if (rect.rect.width() - 26.0).abs() < 0.5
                            && (rect.rect.height() - 14.0).abs() < 0.5 =>
                    {
                        track = Some(rect.rect);
                    }
                    egui::Shape::Circle(circle) if (circle.radius - 5.0).abs() < 0.01 => {
                        knob = Some(circle.center);
                    }
                    egui::Shape::Text(text) => labels.push(text.galley.text().to_owned()),
                    _ => {}
                }
            }
            (
                track.expect("toggle paints a 26x14 track"),
                knob.expect("toggle paints a 10px knob"),
                labels,
            )
        };

        let (track_left, off_knob, labels) = run(false, 0.0);
        assert!(labels.iter().any(|label| label == "Disabled"));
        let (_, on_knob_init, _) = run(true, 0.016);
        // Halfway through the 120ms slide the knob has started moving but has
        // not reached the enabled end yet.
        let (_, mid_knob, labels) = run(true, 0.076);
        assert!(labels.iter().any(|label| label == "Enabled"));
        let (_, on_knob, _) = run(true, 0.3);
        assert!(
            (off_knob.x - (track_left.left() + 7.0)).abs() < 0.6,
            "disabled knob sits at the left end: {off_knob:?} in {track_left:?}"
        );
        assert!(
            (on_knob.x - (track_left.right() - 7.0)).abs() < 0.6,
            "enabled knob sits at the right end: {on_knob:?} in {track_left:?}"
        );
        assert!(
            mid_knob.x > off_knob.x && mid_knob.x < on_knob.x,
            "knob must slide between the ends: off={off_knob:?} mid={mid_knob:?} on={on_knob:?} init={on_knob_init:?}"
        );
    }

    #[test]
    fn status_rails_and_row_tints_are_connected_and_warning_aware_in_both_themes() {
        let exe = std::env::current_exe().expect("current exe");
        let healthy = StartupEntry::new(
            "Healthy",
            format!("\"{}\" --autostart", exe.display()),
            StartupSource::Run,
            StartupScope::User,
            true,
            r"run:healthy",
        );
        let warning = StartupEntry::new(
            "Missing target",
            r"C:\__rbu_missing__\gone.exe",
            StartupSource::RunOnce,
            StartupScope::User,
            true,
            r"run_once:warning",
        );
        let disabled = StartupEntry::new(
            "Off",
            r"C:\__rbu_missing__\off.exe",
            StartupSource::StartupFolder,
            StartupScope::Machine,
            false,
            r"startup_folder:off",
        );
        for theme_setting in [
            crate::state::settings::ThemeSetting::Light,
            crate::state::settings::ThemeSetting::Dark,
        ] {
            let mut harness =
                Harness::new(vec![healthy.clone(), warning.clone(), disabled.clone()]);
            let mut applied_theme = None;
            let mut applied_dark = None;
            theme::apply(
                &harness.ctx,
                theme_setting,
                &mut applied_theme,
                &mut applied_dark,
            );
            let tokens =
                *theme::tokens_for(theme_setting == crate::state::settings::ThemeSetting::Dark);
            let shapes = harness.run(Vec::new(), Modifiers::NONE, true);
            let rects: Vec<egui::epaint::RectShape> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => Some(rect.clone()),
                    _ => None,
                })
                .collect();
            let rail_success = rects
                .iter()
                .filter(|rect| {
                    rect.fill == tokens.rail_success
                        && (rect.rect.width() - 3.0).abs() < 0.1
                        && (rect.rect.height() - ROW_HEIGHT).abs() < 0.1
                })
                .collect::<Vec<_>>();
            let rail_warning = rects
                .iter()
                .filter(|rect| {
                    rect.fill == tokens.rail_warning
                        && (rect.rect.width() - 3.0).abs() < 0.1
                        && (rect.rect.height() - ROW_HEIGHT).abs() < 0.1
                })
                .collect::<Vec<_>>();
            assert_eq!(rail_success.len(), 1, "{theme_setting:?}: one green rail");
            assert_eq!(rail_warning.len(), 1, "{theme_setting:?}: one amber rail");
            for rail in [rail_success[0], rail_warning[0]] {
                assert_eq!(
                    rail.corner_radius,
                    egui::CornerRadius::ZERO,
                    "{theme_setting:?}: rails are square"
                );
            }
            let tint_success = rects
                .iter()
                .filter(|rect| {
                    rect.fill == tokens.success_soft
                        && rect.rect.width() > 300.0
                        && (rect.rect.height() - ROW_HEIGHT).abs() < 0.1
                })
                .collect::<Vec<_>>();
            let tint_warning = rects
                .iter()
                .filter(|rect| {
                    rect.fill == tokens.warning_soft
                        && rect.rect.width() > 300.0
                        && (rect.rect.height() - ROW_HEIGHT).abs() < 0.1
                })
                .collect::<Vec<_>>();
            assert_eq!(tint_success.len(), 1, "{theme_setting:?}: one green tint");
            assert_eq!(tint_warning.len(), 1, "{theme_setting:?}: one amber tint");
            assert!(
                (rail_success[0].rect.top() - tint_success[0].rect.top()).abs() < 0.1,
                "{theme_setting:?}: success rail spans its tinted row"
            );
            assert!(
                (rail_warning[0].rect.top() - tint_warning[0].rect.top()).abs() < 0.1,
                "{theme_setting:?}: warning rail spans its tinted row"
            );
        }
    }

    #[test]
    fn disabled_app_link_stays_a_dimmed_accent_and_clickable_in_both_themes() {
        use std::path::PathBuf;

        let command = r"C:\__rbu_missing__\OwnerApp\off.exe";
        let disabled = StartupEntry::new(
            "Off",
            command,
            StartupSource::Run,
            StartupScope::Machine,
            false,
            r"run:off",
        );
        for theme_setting in [
            crate::state::settings::ThemeSetting::Light,
            crate::state::settings::ThemeSetting::Dark,
        ] {
            let dark = theme_setting == crate::state::settings::ThemeSetting::Dark;
            let tokens = *theme::tokens_for(dark);
            let mut app =
                rbu_core::AppEntry::new("app:owner", "OwnerApp", rbu_core::AppSource::Registry);
            app.install_location = Some(PathBuf::from(r"C:\__rbu_missing__\OwnerApp"));
            let mut model = AppListModel::default();
            model.set_apps(vec![app], UiLanguage::En);
            assert_eq!(
                model.install_owners().owner_of_command(command),
                Some(("app:owner", "OwnerApp"))
            );
            model.set_startup_links(
                crate::state::startup::StartupLinkIndex::build(
                    std::slice::from_ref(&disabled),
                    model.install_owners(),
                    UiLanguage::En,
                ),
                UiLanguage::En,
            );
            let mut harness = Harness::new(vec![disabled.clone()]);
            harness.model = model;
            let mut applied_theme = None;
            let mut applied_dark = None;
            theme::apply(
                &harness.ctx,
                theme_setting,
                &mut applied_theme,
                &mut applied_dark,
            );
            let shapes = harness.run(Vec::new(), Modifiers::NONE, true);
            let link = shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == "OwnerApp" => {
                        let color = text
                            .galley
                            .job
                            .sections
                            .first()
                            .map(|section| section.format.color)
                            .unwrap_or(text.fallback_color);
                        Some((
                            egui::Rect::from_min_size(text.pos, text.galley.size()),
                            color,
                        ))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    panic!(
                        "disabled row still paints its App link: {:?}",
                        texts(&shapes)
                    )
                });
            assert_eq!(
                link.1,
                theme::dimmed_accent_text(&tokens),
                "{theme_setting:?}: disabled App link keeps a dimmed accent"
            );
            assert_ne!(link.1, tokens.text_faint);
            harness.click(link.0.center(), Modifiers::NONE, true);
            assert_eq!(
                harness.outcome.go_to_app.as_deref(),
                Some("app:owner"),
                "{theme_setting:?}: disabled App link stays clickable"
            );
        }
    }

    #[test]
    fn scrollbar_gutter_clears_startup_columns_at_both_viewports() {
        use crate::state::settings::ThemeSetting;
        use crate::test_support::{paint_at_scale, texts, THEMES};
        use crate::worker::icons::{IconCache, IconRequest};
        use std::sync::mpsc;

        let entries: Vec<StartupEntry> = (0..120)
            .map(|index| {
                StartupEntry::new(
                    format!("Acme Updater {index}"),
                    format!(r"C:\Program Files\Acme\updater{index}.exe"),
                    StartupSource::Run,
                    StartupScope::User,
                    true,
                    format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Updater{index}"),
                )
            })
            .collect();
        let indices: Vec<usize> = (0..entries.len()).collect();

        for theme_setting in THEMES {
            let dark = theme_setting == ThemeSetting::Dark;
            let tokens = theme::tokens_for(dark);
            for (width, height) in [(1280.0, 800.0), (960.0, 600.0)] {
                let mut model = AppListModel::default();
                let selection = StartupSelection::default();
                let mut actions = Vec::new();
                let mut icons = IconCache::default();
                let (requests, _service) = mpsc::channel::<IconRequest>();
                let mut warnings = BTreeSet::new();
                let shapes = paint_at_scale(width, height, theme_setting, 1.0, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            let _ = table(
                                ui,
                                TableView {
                                    model: &mut model,
                                    indices: &indices,
                                    entries: &entries,
                                    sort: StartupSort::default(),
                                    busy: false,
                                    elevated: false,
                                    selection: &selection,
                                    focused: None,
                                    scroll_to: None,
                                    warnings: &mut warnings,
                                },
                                &mut icons,
                                &requests,
                                &mut actions,
                                UiLanguage::En,
                            );
                        });
                });

                let card = shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect)
                            if rect.fill == tokens.surface
                                && rect.corner_radius.nw == 8
                                && rect.rect.width() > width * 0.6 =>
                        {
                            Some(rect.rect)
                        }
                        _ => None,
                    })
                    .max_by(|a, b| a.width().total_cmp(&b.width()))
                    .expect("startup table card");
                let tracks: Vec<_> = shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect)
                            if rect.fill == tokens.sunken
                                && (rect.rect.width() - 6.0).abs() < 0.01
                                && rect.rect.height() > 40.0 =>
                        {
                            Some(rect.rect)
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(tracks.len(), 1, "{theme_setting:?} {width}x{height}");
                let track = tracks[0];
                let gutter = theme::gutter_scroll_style().allocated_width();
                let content_right = card.right() - 1.0 - gutter;
                assert!(
                    track.left() >= content_right + 2.0 && track.left() <= content_right + 4.0,
                    "track gap {theme_setting:?} {width}x{height}: \
                     content_right={content_right}, track={track:?}"
                );
                assert!(card.right() - track.right() >= 2.0);
                let max_text_right = texts(&shapes)
                    .into_iter()
                    .filter(|(_, rect)| rect.top() >= card.top() && rect.bottom() <= card.bottom())
                    .map(|(_, rect)| rect.right())
                    .fold(f32::MIN, f32::max);
                assert!(
                    max_text_right <= track.left() - 1.5,
                    "text overlapped scrollbar at {theme_setting:?} {width}x{height}: \
                     text_right={max_text_right}, track_left={}",
                    track.left()
                );
            }
        }
    }
}
