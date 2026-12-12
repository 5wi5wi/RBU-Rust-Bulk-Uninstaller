#![forbid(unsafe_code)]

//! Native desktop frontend for Rust Bulk Uninstaller.

pub mod app;
pub mod persist;
pub mod state;
#[cfg(test)]
pub(crate) mod test_support;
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
    // The window is created before the engine worker exists, so its placement is
    // read here and applied to the viewport builder; the worker loads the rest.
    // The saved wizard preferences are read here too, so the first frame already
    // shows the user's choices instead of waiting for the worker thread.
    let saved = state::settings::load_state(&state::settings::state_path()).state;
    let wizard_prefs = state::wizard::WizardPreferences::from_persisted(&saved);
    let window = saved
        .window
        .and_then(state::settings::WindowPlacement::sanitized);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/rbu-256.png"))
        .expect("bundled app icon is valid PNG");
    let size = window.map_or([1280.0, 800.0], |window| [window.width, window.height]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([960.0, 600.0])
        .with_maximized(window.is_some_and(|window| window.maximized))
        .with_decorations(false)
        .with_icon(icon);
    if let Some(window) = window {
        viewport = viewport.with_position([window.x, window.y]);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "RBU - Rust Bulk Uninstaller",
        options,
        Box::new(move |cc| Ok(Box::new(RbuApp::new(cc, restore, window, wizard_prefs)))),
    )
}
