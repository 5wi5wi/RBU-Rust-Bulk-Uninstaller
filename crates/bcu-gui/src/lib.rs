#![forbid(unsafe_code)]

//! Native desktop frontend for bcu-rs.

pub mod app;
pub mod persist;
pub mod state;
pub mod theme;
pub mod ui;
pub mod worker;

pub use app::BcuApp;

pub fn run() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/bcu-256.png"))
        .expect("bundled app icon is valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "Bulk Crap Uninstaller (Rust)",
        options,
        Box::new(|cc| Ok(Box::new(BcuApp::new(cc)))),
    )
}
