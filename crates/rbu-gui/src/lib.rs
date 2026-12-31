#![forbid(unsafe_code)]

//! Native desktop frontend for Rust Bulk Uninstaller.

pub mod app;
pub mod fixture;
pub mod i18n;
#[cfg(test)]
mod locale_layout_tests;
pub mod persist;
pub mod render_screens;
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
    let Some(raw) = std::env::var("RUST_LOG").ok() else {
        return;
    };
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::prelude::*;

    let mut filter = Targets::new().with_default(LevelFilter::ERROR);
    for directive in raw
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        if let Ok(level) = directive.parse::<LevelFilter>() {
            filter = filter.with_default(level);
        } else if let Ok(parsed) = directive.parse::<Targets>() {
            filter.extend(parsed);
        }
    }
    let _ = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_span_events(tracing_subscriber::fmt::format::FmtSpan::CLOSE),
        )
        .with(filter)
        .try_init();
}

pub fn run() -> eframe::Result {
    init_tracing();
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let strict_cli = raw_args.iter().any(|arg| {
        matches!(
            arg.to_str(),
            Some(
                state::cli_args::FIXTURE_FLAG
                    | state::cli_args::RENDER_SCREENS_FLAG
                    | state::cli_args::THEME_FLAG
                    | state::cli_args::DPI_FLAG
                    | state::cli_args::LANG_FLAG
            )
        )
    });
    let render_requested = raw_args
        .iter()
        .any(|arg| arg.to_str() == Some(state::cli_args::RENDER_SCREENS_FLAG));
    let parsed = state::cli_args::parse_cli_args(raw_args);
    if render_requested {
        // Headless path: never touch saved state, the icon service, or eframe.
        return match parsed {
            Ok(args) => {
                let Some(dir) = args.render_screens else {
                    eprintln!("rbu-gui: --render-screens requires a directory");
                    std::process::exit(2);
                };
                match render_screens::render_screens_to_dir(
                    &dir,
                    args.theme.unwrap_or_default(),
                    args.dpi.unwrap_or_default(),
                    args.lang.unwrap_or_default(),
                ) {
                    Ok(paths) => {
                        for path in paths {
                            println!("{}", path.display());
                        }
                        Ok(())
                    }
                    Err(error) => {
                        eprintln!("rbu-gui: {error}");
                        std::process::exit(1);
                    }
                }
            }
            Err(error) => {
                eprintln!("rbu-gui: {error}");
                std::process::exit(2);
            }
        };
    }
    if strict_cli {
        // A malformed fixture or renderer invocation must not fall back to the
        // live GUI; the ordinary app keeps its "Ignored command line" banner.
        if let Err(error) = &parsed {
            eprintln!("rbu-gui: {error}");
            std::process::exit(2);
        }
    }
    let fixture_mode = matches!(&parsed, Ok(args) if args.fixture);
    // The window is created before the engine worker exists, so its placement is
    // read here and applied to the viewport builder. The rest of the saved UI
    // state is read here too and handed to `RbuApp`, so the first frame already
    // shows the user's choices instead of waiting for the worker thread.
    let saved = if fixture_mode {
        fixture::persisted_state(fixture::Screen::AppsMain)
    } else {
        state::settings::load_state(&state::settings::state_path(), i18n::UiLanguage::En).state
    };
    let mut auto_elevate_notice = None;
    if !fixture_mode {
        if let Ok(cli_args) = &parsed {
            if saved.run_as_admin_by_default {
                match std::env::current_exe() {
                    Ok(exe) => {
                        let elevation = rbu_win32::Win32Elevation::new();
                        match state::restart::try_auto_elevate(
                            saved.run_as_admin_by_default,
                            cli_args,
                            &exe,
                            &elevation,
                        ) {
                            state::restart::AutoElevateOutcome::Elevated => return Ok(()),
                            state::restart::AutoElevateOutcome::Cancelled => {
                                auto_elevate_notice = Some(
                                    "Administrator prompt was cancelled; running without administrator rights."
                                        .to_owned(),
                                );
                            }
                            state::restart::AutoElevateOutcome::Failed(error) => {
                                auto_elevate_notice =
                                    Some(format!("Could not launch as administrator: {error}"));
                            }
                            state::restart::AutoElevateOutcome::NotNeeded => {}
                        }
                    }
                    Err(error) => {
                        auto_elevate_notice = Some(format!(
                            "Could not resolve rbu-gui.exe for administrator launch: {error}"
                        ));
                    }
                }
            }
        }
    }
    let (restore, target, launch_error) = match parsed {
        Ok(args) if args.fixture => (None, None, None),
        Ok(args) => {
            let restore = args
                .restore_state
                .as_deref()
                .and_then(state::restart::load_once);
            let error=(args.restore_state.is_some() && restore.is_none()).then(||"Invalid or expired restart state, or different Windows account. Select the apps again.".to_string());
            (restore, args.target_path, error.or(auto_elevate_notice))
        }
        Err(error) => (None, None, Some(format!("Ignored command line: {error}"))),
    };
    let window = if fixture_mode {
        None
    } else {
        saved
            .window
            .and_then(state::settings::WindowPlacement::sanitized)
    };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/rbu-256.png"))
        .expect("bundled app icon is valid PNG");
    let size = if fixture_mode {
        // Seed a fixed viewport instead of consulting the host's monitors.
        [1280.0, 800.0]
    } else {
        window.map_or_else(
            || {
                rbu_win32::monitor::primary_work_area().map_or([1280.0, 800.0], |area| {
                    let rect =
                        area.in_points(rbu_win32::monitor::scale_for_rect(area).unwrap_or(1.0));
                    [
                        (rect.width() as f32).clamp(960.0, 1280.0),
                        (rect.height() as f32).clamp(600.0, 800.0),
                    ]
                })
            },
            |window| [window.width, window.height],
        )
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size([960.0, 600.0])
        .with_decorations(false)
        .with_visible(false)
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
        Box::new(move |cc| {
            if fixture_mode {
                theme::install_fonts(&cc.egui_ctx);
                Ok(Box::new(RbuApp::fixture(
                    &cc.egui_ctx,
                    fixture::Screen::AppsMain,
                    state::settings::ThemeSetting::Dark,
                    i18n::UiLanguage::En,
                )))
            } else {
                Ok(Box::new(RbuApp::new(
                    cc,
                    restore,
                    window,
                    saved,
                    target,
                    launch_error,
                )))
            }
        }),
    )
}
