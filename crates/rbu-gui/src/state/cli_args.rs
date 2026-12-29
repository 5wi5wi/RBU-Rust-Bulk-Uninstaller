//! GUI command-line parsing from `OsString` only. No shell is ever involved.

use std::ffi::{OsStr, OsString};
use std::path::{Component, PathBuf};

use crate::state::restart::RESTORE_FLAG;

pub const TARGET_FLAG: &str = "--target-path";
pub const NO_AUTO_ELEVATE_FLAG: &str = "--no-auto-elevate";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliArgs {
    pub restore_state: Option<PathBuf>,
    pub target_path: Option<PathBuf>,
    pub no_auto_elevate: bool,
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
                no_auto_elevate: false,
            }
        );
        assert_eq!(
            parse_cli_args(args(&["--target-path", r"C:\Apps\Foo.exe"])).unwrap(),
            CliArgs {
                restore_state: None,
                target_path: Some(PathBuf::from(r"C:\Apps\Foo.exe")),
                no_auto_elevate: false,
            }
        );
        assert_eq!(
            parse_cli_args(args(&["--restore-state", r"C:\tmp\state.json"])).unwrap(),
            CliArgs {
                restore_state: Some(PathBuf::from(r"C:\tmp\state.json")),
                target_path: None,
                no_auto_elevate: false,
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
            }
        );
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
