//! GUI command-line parsing from `OsString` only. No shell is ever involved.

use std::ffi::{OsStr, OsString};
use std::path::{Component, PathBuf};

use crate::i18n::{self, UiLanguage};
use crate::state::restart::RESTORE_FLAG;
use crate::state::settings::ThemeSetting;

pub const TARGET_FLAG: &str = "--target-path";
pub const NO_AUTO_ELEVATE_FLAG: &str = "--no-auto-elevate";
pub const FIXTURE_FLAG: &str = "--fixture";
pub const RENDER_SCREENS_FLAG: &str = "--render-screens";
pub const THEME_FLAG: &str = "--theme";
pub const DPI_FLAG: &str = "--dpi";
pub const LANG_FLAG: &str = "--lang";

/// Palettes the headless renderer emits. Defaults to both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RenderTheme {
    Dark,
    Light,
    #[default]
    Both,
}

impl RenderTheme {
    pub fn themes(self) -> &'static [ThemeSetting] {
        match self {
            Self::Dark => &[ThemeSetting::Dark],
            Self::Light => &[ThemeSetting::Light],
            Self::Both => &[ThemeSetting::Dark, ThemeSetting::Light],
        }
    }
}

/// Output scale for the headless renderer. Only 100% and 150% are supported.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RenderDpi {
    #[default]
    One,
    OneHalf,
}

impl RenderDpi {
    pub fn pixels_per_point(self) -> f32 {
        match self {
            Self::One => 1.0,
            Self::OneHalf => 1.5,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliArgs {
    pub restore_state: Option<PathBuf>,
    pub target_path: Option<PathBuf>,
    /// Internal guard passed on automatic elevation relaunches to prevent loops.
    pub no_auto_elevate: bool,
    /// Deterministic interactive fixture mode: no host data, worker, or saves.
    pub fixture: bool,
    /// Headless render directory. Implies fixture mode and never opens a window.
    pub render_screens: Option<PathBuf>,
    /// Renderer palette selection; defaults to both when omitted.
    pub theme: Option<RenderTheme>,
    /// Renderer output scale; defaults to 1.0 when omitted.
    pub dpi: Option<RenderDpi>,
    /// Renderer UI language; defaults to English when omitted.
    pub lang: Option<UiLanguage>,
}

fn language_codes() -> String {
    i18n::ALL
        .iter()
        .map(|language| language.code())
        .collect::<Vec<_>>()
        .join(", ")
}

fn has_bad_path_chars(path: &OsStr) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        path.encode_wide()
            .any(|unit| unit == 0 || unit < 0x20 || unit == 0x7f || unit == b'"' as u16)
    }
    #[cfg(not(windows))]
    {
        let bytes = path.as_encoded_bytes();
        bytes
            .iter()
            .any(|byte| *byte == 0 || *byte < 0x20 || *byte == 0x7f || *byte == b'"')
    }
}

fn validate_path(raw: OsString, what: &str) -> Result<PathBuf, String> {
    if raw.is_empty() {
        return Err(format!("{what} path is empty"));
    }
    if raw.to_str().is_some_and(|text| text.starts_with('-')) {
        return Err(format!("{what} is missing its path value"));
    }
    if has_bad_path_chars(&raw) {
        return Err(format!(
            "{what} path contains NUL, quotes, or control characters"
        ));
    }
    let path = PathBuf::from(raw);
    if rbu_core::util::is_non_disk_path(&path) {
        return Err(format!("{what} path must be a local drive path"));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(format!("{what} path must not contain '..'"));
    }
    Ok(path)
}

/// Parse `<path>`, `--target-path <path>`, or the existing `--restore-state
/// <path>` handoff. Duplicate targets/flags, unknown flags and malformed paths
/// are rejected with a clear error.
pub fn parse_cli_args<I>(args: I) -> Result<CliArgs, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut parsed = CliArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_str();
        if arg.as_os_str() == OsStr::new(RESTORE_FLAG) {
            if parsed.restore_state.is_some() {
                return Err(format!("duplicate option {RESTORE_FLAG}"));
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("{RESTORE_FLAG} requires a path"))?;
            parsed.restore_state = Some(validate_path(value, RESTORE_FLAG)?);
        } else if arg.as_os_str() == OsStr::new(TARGET_FLAG) {
            if parsed.target_path.is_some() {
                return Err("duplicate target path".to_owned());
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("{TARGET_FLAG} requires a path"))?;
            parsed.target_path = Some(validate_path(value, TARGET_FLAG)?);
        } else if arg.as_os_str() == OsStr::new(NO_AUTO_ELEVATE_FLAG) {
            if parsed.no_auto_elevate {
                return Err(format!("duplicate option {NO_AUTO_ELEVATE_FLAG}"));
            }
            parsed.no_auto_elevate = true;
        } else if arg.as_os_str() == OsStr::new(FIXTURE_FLAG) {
            if parsed.fixture {
                return Err(format!("duplicate option {FIXTURE_FLAG}"));
            }
            parsed.fixture = true;
        } else if arg.as_os_str() == OsStr::new(RENDER_SCREENS_FLAG) {
            if parsed.render_screens.is_some() {
                return Err(format!("duplicate option {RENDER_SCREENS_FLAG}"));
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("{RENDER_SCREENS_FLAG} requires a directory"))?;
            parsed.render_screens = Some(validate_path(value, RENDER_SCREENS_FLAG)?);
        } else if arg.as_os_str() == OsStr::new(THEME_FLAG) {
            if parsed.theme.is_some() {
                return Err(format!("duplicate option {THEME_FLAG}"));
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("{THEME_FLAG} requires dark, light, or both"))?;
            parsed.theme = Some(match value.to_str() {
                Some("dark") => RenderTheme::Dark,
                Some("light") => RenderTheme::Light,
                Some("both") => RenderTheme::Both,
                _ => return Err(format!("{THEME_FLAG} must be dark, light, or both")),
            });
        } else if arg.as_os_str() == OsStr::new(DPI_FLAG) {
            if parsed.dpi.is_some() {
                return Err(format!("duplicate option {DPI_FLAG}"));
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("{DPI_FLAG} requires 1.0 or 1.5"))?;
            parsed.dpi = Some(match value.to_str() {
                Some("1.0") => RenderDpi::One,
                Some("1.5") => RenderDpi::OneHalf,
                _ => return Err(format!("{DPI_FLAG} must be 1.0 or 1.5")),
            });
        } else if arg.as_os_str() == OsStr::new(LANG_FLAG) {
            if parsed.lang.is_some() {
                return Err(format!("duplicate option {LANG_FLAG}"));
            }
            let value = iter.next().ok_or_else(|| {
                format!(
                    "{LANG_FLAG} requires a language code ({})",
                    language_codes()
                )
            })?;
            parsed.lang = Some(
                value
                    .to_str()
                    .and_then(UiLanguage::from_code)
                    .ok_or_else(|| format!("{LANG_FLAG} must be one of: {}", language_codes()))?,
            );
        } else if text.is_some_and(|text| text.starts_with('-')) {
            return Err(format!("unknown option: {}", text.unwrap_or_default()));
        } else {
            if parsed.target_path.is_some() {
                return Err("duplicate target path".to_owned());
            }
            parsed.target_path = Some(validate_path(arg, "target")?);
        }
    }
    if parsed.restore_state.is_some() && parsed.target_path.is_some() {
        return Err(format!(
            "{RESTORE_FLAG} and a target path cannot be combined"
        ));
    }
    if parsed.render_screens.is_some() {
        if parsed.target_path.is_some() || parsed.restore_state.is_some() {
            return Err(format!(
                "{RENDER_SCREENS_FLAG} cannot be combined with a target path or {RESTORE_FLAG}"
            ));
        }
    } else {
        if parsed.theme.is_some() {
            return Err(format!("{THEME_FLAG} requires {RENDER_SCREENS_FLAG}"));
        }
        if parsed.dpi.is_some() {
            return Err(format!("{DPI_FLAG} requires {RENDER_SCREENS_FLAG}"));
        }
        if parsed.lang.is_some() {
            return Err(format!("{LANG_FLAG} requires {RENDER_SCREENS_FLAG}"));
        }
    }
    if parsed.fixture && (parsed.target_path.is_some() || parsed.restore_state.is_some()) {
        return Err(format!(
            "{FIXTURE_FLAG} cannot be combined with a target path or {RESTORE_FLAG}"
        ));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_positional_target_and_flag() {
        assert_eq!(
            parse_cli_args(args(&[r"C:\Apps\Foo.lnk"])).unwrap(),
            CliArgs {
                restore_state: None,
                target_path: Some(PathBuf::from(r"C:\Apps\Foo.lnk")),
                ..Default::default()
            }
        );
        assert_eq!(
            parse_cli_args(args(&["--target-path", r"C:\Apps\Foo.exe"])).unwrap(),
            CliArgs {
                restore_state: None,
                target_path: Some(PathBuf::from(r"C:\Apps\Foo.exe")),
                ..Default::default()
            }
        );
        assert_eq!(
            parse_cli_args(args(&["--restore-state", r"C:\tmp\state.json"])).unwrap(),
            CliArgs {
                restore_state: Some(PathBuf::from(r"C:\tmp\state.json")),
                target_path: None,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_cli_args(args(&[
                "--no-auto-elevate",
                "--target-path",
                r"C:\Apps\Foo.exe"
            ]))
            .unwrap(),
            CliArgs {
                restore_state: None,
                target_path: Some(PathBuf::from(r"C:\Apps\Foo.exe")),
                no_auto_elevate: true,
                ..Default::default()
            }
        );
    }

    #[test]
    fn parses_fixture_and_render_options() {
        let fixture = parse_cli_args(args(&["--fixture"])).unwrap();
        assert!(fixture.fixture);
        assert!(fixture.target_path.is_none());
        assert!(fixture.restore_state.is_none());
        assert!(fixture.render_screens.is_none());
        assert!(fixture.theme.is_none());
        assert!(fixture.dpi.is_none());
        assert!(fixture.lang.is_none());

        let rendered = parse_cli_args(args(&[
            "--render-screens",
            r"C:\tmp\shots",
            "--theme",
            "light",
            "--dpi",
            "1.5",
            "--lang",
            "tr",
        ]))
        .unwrap();
        assert_eq!(
            rendered.render_screens,
            Some(PathBuf::from(r"C:\tmp\shots"))
        );
        assert_eq!(rendered.theme, Some(RenderTheme::Light));
        assert_eq!(rendered.dpi, Some(RenderDpi::OneHalf));
        assert_eq!(rendered.lang, Some(UiLanguage::Tr));
        assert!(
            !rendered.fixture,
            "--render-screens implies fixture in run()"
        );

        let defaults = parse_cli_args(args(&["--render-screens", r"C:\tmp\shots"])).unwrap();
        assert!(defaults.theme.is_none());
        assert!(defaults.dpi.is_none());
        assert!(defaults.lang.is_none());
        assert_eq!(RenderTheme::default(), RenderTheme::Both);
        assert_eq!(RenderDpi::default(), RenderDpi::One);
        assert_eq!(RenderDpi::One.pixels_per_point(), 1.0);
        assert_eq!(RenderDpi::OneHalf.pixels_per_point(), 1.5);

        for (value, expected) in [
            ("dark", RenderTheme::Dark),
            ("light", RenderTheme::Light),
            ("both", RenderTheme::Both),
        ] {
            let parsed = parse_cli_args(args(&[
                "--render-screens",
                r"C:\tmp\shots",
                "--theme",
                value,
            ]))
            .unwrap();
            assert_eq!(parsed.theme, Some(expected));
        }
        for (value, expected) in [("1.0", RenderDpi::One), ("1.5", RenderDpi::OneHalf)] {
            let parsed =
                parse_cli_args(args(&["--render-screens", r"C:\tmp\shots", "--dpi", value]))
                    .unwrap();
            assert_eq!(parsed.dpi, Some(expected));
        }
    }

    #[test]
    fn parses_every_language_code_and_rejects_bad_values() {
        for &language in i18n::ALL {
            let parsed = parse_cli_args(args(&[
                "--render-screens",
                r"C:\tmp\shots",
                "--lang",
                language.code(),
            ]))
            .unwrap();
            assert_eq!(parsed.lang, Some(language));
        }
        // Persistence codes are parsed through the same case-insensitive helper.
        let parsed = parse_cli_args(args(&[
            "--render-screens",
            r"C:\tmp\shots",
            "--lang",
            "ZH-CN",
        ]))
        .unwrap();
        assert_eq!(parsed.lang, Some(UiLanguage::ZhCn));

        let code_list = language_codes();
        for bad in [
            vec!["--render-screens", r"C:\tmp\shots", "--lang", "de"],
            vec!["--render-screens", r"C:\tmp\shots", "--lang"],
        ] {
            let error = parse_cli_args(args(&bad)).unwrap_err();
            assert!(error.contains(LANG_FLAG), "{bad:?}: {error}");
            assert!(error.contains(&code_list), "{bad:?}: {error}");
        }
        let error = parse_cli_args(args(&[
            "--render-screens",
            r"C:\tmp\shots",
            "--lang",
            "en",
            "--lang",
            "ru",
        ]))
        .unwrap_err();
        assert!(error.contains("duplicate option --lang"), "{error}");

        for bad in [vec!["--lang", "tr"], vec!["--fixture", "--lang", "tr"]] {
            let error = parse_cli_args(args(&bad)).unwrap_err();
            assert!(error.contains("--render-screens"), "{bad:?}: {error}");
        }
    }

    #[test]
    fn rejects_bad_render_values_and_conflicts() {
        for bad in [
            vec!["--theme", "dark"],
            vec!["--dpi", "1.5"],
            vec!["--lang", "tr"],
            vec!["--fixture", "--theme", "dark"],
            vec!["--fixture", "--dpi", "1.0"],
            vec!["--fixture", "--lang", "tr"],
            vec!["--render-screens"],
            vec!["--render-screens", "--theme", "dark"],
            vec!["--render-screens", r"C:\tmp\s", "--theme"],
            vec!["--render-screens", r"C:\tmp\s", "--theme", "neon"],
            vec!["--render-screens", r"C:\tmp\s", "--theme", "DARK"],
            vec!["--render-screens", r"C:\tmp\s", "--dpi"],
            vec!["--render-screens", r"C:\tmp\s", "--dpi", "1"],
            vec!["--render-screens", r"C:\tmp\s", "--dpi", "2.0"],
            vec!["--render-screens", r"C:\tmp\s", "--dpi", "100%"],
            vec!["--render-screens", r"C:\tmp\s", "--lang"],
            vec!["--render-screens", r"C:\tmp\s", "--lang", "de"],
            vec!["--render-screens", r"C:\tmp\s", "--lang", "EN-US"],
            vec![
                "--render-screens",
                r"C:\tmp\s",
                "--render-screens",
                r"C:\tmp\t",
            ],
            vec![
                "--render-screens",
                r"C:\tmp\s",
                "--theme",
                "dark",
                "--theme",
                "light",
            ],
            vec![
                "--render-screens",
                r"C:\tmp\s",
                "--dpi",
                "1.0",
                "--dpi",
                "1.5",
            ],
            vec![
                "--render-screens",
                r"C:\tmp\s",
                "--lang",
                "en",
                "--lang",
                "de",
            ],
            vec!["--render-screens", r"C:\tmp\s", "--fixture", "--fixture"],
            vec!["--fixture", "--fixture"],
            vec!["--render-screens", r"C:\tmp\s", r"C:\Apps\Foo.exe"],
            vec![
                "--render-screens",
                r"C:\tmp\s",
                "--target-path",
                r"C:\Apps\Foo.exe",
            ],
            vec![
                "--render-screens",
                r"C:\tmp\s",
                "--restore-state",
                r"C:\tmp\state.json",
            ],
            vec!["--fixture", r"C:\Apps\Foo.exe"],
            vec!["--fixture", "--target-path", r"C:\Apps\Foo.exe"],
            vec!["--fixture", "--restore-state", r"C:\tmp\state.json"],
        ] {
            let input: Vec<OsString> = bad.iter().map(OsString::from).collect();
            assert!(parse_cli_args(input).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn rejects_duplicates_unknown_flags_and_missing_values() {
        for bad in [
            vec![r"C:\a", r"C:\b"],
            vec!["--target-path", r"C:\a", "--target-path", r"C:\b"],
            vec!["--target-path", r"C:\a", r"C:\b"],
            vec!["--bogus"],
            vec!["-x"],
            vec!["--target-path"],
            vec!["--restore-state"],
            vec!["--target-path", "--bogus"],
            vec!["--target-path", r"C:\a", "--restore-state", r"C:\b"],
            vec!["--restore-state", r"C:\a", "--restore-state", r"C:\b"],
            vec!["--no-auto-elevate", "--no-auto-elevate"],
            vec![r"C:\a\..\b"],
        ] {
            let input: Vec<OsString> = bad.iter().map(OsString::from).collect();
            assert!(parse_cli_args(input).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn rejects_empty_nul_and_control_paths() {
        for bad in ["", "C:\\a\0b", "C:\\a\nb", "C:\\a\x1fb", "C:\\a\"b"] {
            let input = vec![OsString::from(bad)];
            assert!(parse_cli_args(input).is_err(), "accepted {bad:?}");
        }
        let empty = vec![OsString::from("--target-path"), OsString::from("")];
        assert!(parse_cli_args(empty).is_err());
    }

    #[test]
    fn rejects_forward_slash_unc_and_device_paths() {
        for bad in [
            r"//server/share/x",
            r"//?/C:/x",
            r"\\server\share\x",
            r"\\?\C:\x",
        ] {
            let input = vec![OsString::from("--restore-state"), OsString::from(bad)];
            let error = parse_cli_args(input).unwrap_err();
            assert!(error.contains("local drive"), "{bad}: {error}");
            let input = vec![OsString::from(bad)];
            let error = parse_cli_args(input).unwrap_err();
            assert!(error.contains("local drive"), "{bad}: {error}");
        }
    }
}
