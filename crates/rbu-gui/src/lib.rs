#![forbid(unsafe_code)]

//! Native desktop frontend for Rust Bulk Uninstaller.

pub mod app;
pub mod persist;
pub mod state;
pub mod theme;
pub mod ui;
mod update;
pub mod worker;

pub use app::RbuApp;

/// Opt-in tracing: silent unless `RUST_LOG` is set.
fn init_tracing() {
    if std::env::var_os("RUST_LOG").is_none() {
        return;
    }
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE)
        .try_init();
}

pub fn run() -> eframe::Result {
    init_tracing();
    let restore = state::restart::restore_path_from_args(std::env::args_os().skip(1))
        .and_then(|path| state::restart::load_once(&path));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/rbu-256.png"))
        .expect("bundled app icon is valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_decorations(false)
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "RBU - Rust Bulk Uninstaller",
        options,
        Box::new(move |cc| Ok(Box::new(RbuApp::new(cc, restore)))),
    )
}
