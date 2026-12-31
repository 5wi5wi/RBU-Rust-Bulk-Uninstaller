#![forbid(unsafe_code)]

//! End-to-end checks for the headless `--render-screens` PNG renderer.

use std::fs;
use std::path::Path;
use std::process::Command;

use rbu_gui::i18n::UiLanguage;
use rbu_gui::state::cli_args::{RenderDpi, RenderTheme};

const SCREENS: [&str; 6] = [
    "apps-main",
    "apps-inspector",
    "startup",
    "wizard-progress",
    "wizard-leftovers",
    "settings",
];

fn png_dimensions(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() > 24, "PNG shorter than signature + IHDR");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "PNG signature");
    assert_eq!(&bytes[12..16], b"IHDR", "PNG IHDR chunk");
    (
        u32::from_be_bytes(bytes[16..20].try_into().expect("width bytes")),
        u32::from_be_bytes(bytes[20..24].try_into().expect("height bytes")),
    )
}

/// Every file is a valid, non-blank PNG with the requested pixel dimensions.
fn assert_pngs(dir: &Path, theme: &str, width: u32, height: u32) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for screen in SCREENS {
        let path = dir.join(format!("{screen}-{theme}.png"));
        let bytes =
            fs::read(&path).unwrap_or_else(|error| panic!("missing {}: {error}", path.display()));
        assert_eq!(
            png_dimensions(&bytes),
            (width, height),
            "{}",
            path.display()
        );
        let (decoded_width, decoded_height, rgba) = rbu_win32::png::decode_png_rgba(&bytes)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!((decoded_width, decoded_height), (width, height));
        assert_eq!(rgba.len(), (width as usize) * (height as usize) * 4);
        let pixels = rgba.as_chunks::<4>().0;
        assert!(
            pixels.iter().all(|pixel| pixel[3] == 255),
            "{} is not opaque",
            path.display()
        );
        let first = &pixels[0][..3];
        assert!(
            pixels.iter().any(|pixel| &pixel[..3] != first),
            "{} is blank",
            path.display()
        );
        files.push(path);
    }
    files
}

#[test]
fn cli_renders_the_six_dark_screens_at_100_percent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let output = Command::new(env!("CARGO_BIN_EXE_rbu-gui"))
        .arg("--render-screens")
        .arg(dir.path())
        .arg("--theme")
        .arg("dark")
        .arg("--dpi")
        .arg("1.0")
        .output()
        .expect("rbu-gui should start");
    assert!(
        output.status.success(),
        "exit {:?}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let written = assert_pngs(dir.path(), "dark", 1280, 800);
    for path in &written {
        let name = path.file_name().expect("file name").to_string_lossy();
        assert!(
            stdout.lines().any(|line| line.ends_with(name.as_ref())),
            "stdout did not report {name}: {stdout}"
        );
    }
    // No stray light files when only dark was requested.
    for screen in SCREENS {
        assert!(!dir.path().join(format!("{screen}-light.png")).exists());
    }
}

#[test]
fn in_process_light_render_at_150_percent_is_scaled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let written = rbu_gui::render_screens::render_screens_to_dir(
        dir.path(),
        RenderTheme::Light,
        RenderDpi::OneHalf,
        UiLanguage::En,
    )
    .expect("light render");
    assert_eq!(written.len(), SCREENS.len());
    let expected_dir = fs::canonicalize(dir.path()).expect("canonical temp dir");
    for path in &written {
        assert!(path.is_file(), "{} missing", path.display());
        assert_eq!(
            fs::canonicalize(path).expect("canonical output").parent(),
            Some(expected_dir.as_path()),
            "{} is outside the render directory",
            path.display()
        );
    }
    assert_pngs(dir.path(), "light", 1920, 1200);
}

#[test]
fn renderer_only_flags_without_render_mode_exit_with_an_error() {
    for args in [["--theme", "dark"], ["--dpi", "1.5"], ["--lang", "tr"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_rbu-gui"))
            .args(args)
            .output()
            .expect("rbu-gui should start");
        assert!(
            !output.status.success(),
            "{args:?} must fail without --render-screens"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--render-screens"),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
