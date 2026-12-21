//! Frame-cost benchmarks for the Applications view.
//!
//! egui repaints on pointer movement, so the paint path runs continuously while
//! the window is being used. These benches time whole headless frames through a
//! real `egui::Context`: a change that only moves work into `recompute` shows up
//! here as a paint win with no `model_recompute` regression.

use std::path::PathBuf;
use std::sync::mpsc;

use criterion::{criterion_group, criterion_main, Criterion};
use egui::{Pos2, RawInput, Rect};

use rbu_core::model::{AppEntry, AppSource};
use rbu_gui::state::settings::TreemapScale;
use rbu_gui::state::view_model::AppListModel;
use rbu_gui::ui::table;
use rbu_gui::ui::treemap::{self, TreemapCache};
use rbu_gui::worker::icons::{IconCache, IconRequest};

const APP_COUNT: usize = 500;

fn fixture() -> AppListModel {
    let mut apps = Vec::with_capacity(APP_COUNT);
    for index in 0..APP_COUNT {
        let name = format!("Vendor Suite {index:04}");
        let mut app = AppEntry::new(format!("bench:{index}"), name, AppSource::Registry);
        app.publisher = Some(format!("Publisher {}", index % 73));
        app.version = Some(format!("{}.{}.{}", index % 11, index % 7, index % 5));
        app.install_location = Some(PathBuf::from(format!(
            r"C:\Program Files\Vendor {}\VendorSuite{index:04}",
            index % 73
        )));
        app.uninstall_string = Some(format!(
            r#""C:\Program Files\Vendor {}\VendorSuite{index:04}\uninstall.exe" /S"#,
            index % 73
        ));
        app.estimated_size_bytes = Some(50_000_000 + index as u64 * 4096);
        app.install_date = rbu_core::util::parse_install_date("2024-03-15");
        apps.push(app);
    }
    let mut model = AppListModel::default();
    model.set_apps(apps);
    model
}

struct Frame {
    ctx: egui::Context,
    model: AppListModel,
    flat_rows: Vec<rbu_gui::state::grouping::FlatRow>,
    icons: IconCache,
    cache: TreemapCache,
    requests: mpsc::Sender<IconRequest>,
    actions: Vec<table::RowAction>,
    _sink: mpsc::Receiver<IconRequest>,
}

impl Frame {
    fn new() -> Self {
        let ctx = egui::Context::default();
        rbu_gui::theme::install_fonts(&ctx);
        let (requests, sink) = mpsc::channel();
        let model = fixture();
        let flat_rows = rbu_gui::state::grouping::flatten(
            &model.apps,
            &model.filtered_indices,
            rbu_gui::state::table_prefs::GroupBy::None,
            &std::collections::BTreeSet::new(),
        );
        Self {
            ctx,
            model,
            flat_rows,
            icons: IconCache::default(),
            cache: TreemapCache::default(),
            requests,
            actions: Vec::new(),
            _sink: sink,
        }
    }

    fn run(&mut self, treemap_panel: Option<(bool, bool)>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let model = &self.model;
        let flat_rows = &self.flat_rows;
        let icons = &mut self.icons;
        let cache = &mut self.cache;
        let requests = &self.requests;
        let actions = &mut self.actions;
        let _ = self.ctx.run_ui(input, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(1000.0);
                    let mut hover_sync = rbu_gui::state::table_prefs::HoverSync::default();
                    table::show(
                        ui,
                        model,
                        icons,
                        requests,
                        None,
                        false,
                        table::TableOptions {
                            group_by: rbu_gui::state::table_prefs::GroupBy::None,
                            collapsed_groups: &std::collections::BTreeSet::new(),
                            column_visibility:
                                rbu_gui::state::table_prefs::ColumnVisibility::default(),
                            inspector_open: false,
                            hover_sync: &mut hover_sync,
                            classic_row_tint: false,
                            flat_rows: Some(flat_rows),
                        },
                        actions,
                    );
                    if let Some((expanded, hide_games)) = treemap_panel {
                        treemap::show(
                            ui,
                            model,
                            cache,
                            expanded,
                            TreemapScale::Linear,
                            hide_games,
                            treemap::TREEMAP_DEFAULT_HEIGHT,
                            &mut hover_sync,
                        );
                    }
                });
        });
    }
}

fn warm(frame: &mut Frame, treemap_panel: Option<(bool, bool)>) {
    // Two passes: the first builds fonts and galleys, the second paints them.
    for _ in 0..2 {
        frame.run(treemap_panel);
    }
}

fn bench_frames(c: &mut Criterion) {
    let mut frame = Frame::new();
    warm(&mut frame, Some((true, false)));
    c.bench_function("paint_table_500_apps", |b| {
        b.iter(|| frame.run(None));
    });

    let mut frame = Frame::new();
    warm(&mut frame, Some((true, false)));
    c.bench_function("paint_treemap_500_apps", |b| {
        b.iter(|| frame.run(Some((true, false))));
    });

    let mut frame = Frame::new();
    warm(&mut frame, Some((true, true)));
    c.bench_function("paint_treemap_hide_games_500_apps", |b| {
        b.iter(|| frame.run(Some((true, true))));
    });
}

fn bench_recompute(c: &mut Criterion) {
    let mut model = fixture();
    c.bench_function("model_recompute_500_apps", |b| {
        b.iter(|| model.recompute());
    });
    c.bench_function("model_search_recompute_500_apps", |b| {
        b.iter(|| model.set_search("vendor".to_string()));
    });
}

criterion_group!(gui_frames, bench_frames, bench_recompute);
criterion_main!(gui_frames);
