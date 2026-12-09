use std::path::{Path, PathBuf};

use time::{Date, Month};

/// Lowercase path used as a deduplication key.
pub fn normalize_path_key(path: &Path) -> String {
    let mut key = path.to_string_lossy().replace('/', "\\").to_lowercase();
    while key.ends_with('\\') && key.len() > 3 {
        key.pop();
    }
    key
}

/// Case- and whitespace-insensitive name used for conservative matching.
pub fn normalize_name_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether two normalized paths are equal or one contains the other.
pub fn paths_overlap(left: &str, right: &str) -> bool {
    left == right
        || left.starts_with(&format!("{right}\\"))
        || right.starts_with(&format!("{left}\\"))
}

/// Whether a normalized path is equal to or below another normalized path.
pub fn path_is_within(path: &str, parent: &str) -> bool {
    path == parent || path.starts_with(&format!("{parent}\\"))
}

/// FNV-1a over length-delimited parts. Stable across runs and platforms.
pub fn stable_hash(parts: &[&str]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Provider-prefixed stable identifier, e.g. `reg:0123456789abcdef`.
pub fn stable_id(prefix: &str, parts: &[&str]) -> String {
    format!("{prefix}:{:016x}", stable_hash(parts))
}

/// Expand `%VAR%` references, leaving unknown variables untouched.
pub fn expand_env_vars(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let variable = &after[..end];
                match std::env::var_os(variable) {
                    Some(value) => output.push_str(&value.to_string_lossy()),
                    None => {
                        output.push('%');
                        output.push_str(variable);
                        output.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                output.push('%');
                rest = after;
            }
        }
    }

    output.push_str(rest);
    output
}

/// Parse an install date in either `YYYYMMDD` or `YYYY-MM-DD` form.
pub fn parse_install_date(raw: &str) -> Option<Date> {
    let trimmed = raw.trim();
    let (year, month, day) = if trimmed.len() == 8 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        (
            trimmed[0..4].parse::<i32>().ok()?,
            trimmed[4..6].parse::<u8>().ok()?,
            trimmed[6..8].parse::<u8>().ok()?,
        )
    } else {
        let mut parts = trimmed.split('-');
        (
            parts.next()?.parse::<i32>().ok()?,
            parts.next()?.parse::<u8>().ok()?,
            parts.next()?.parse::<u8>().ok()?,
        )
    };
    Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()
}

/// Best-effort extraction of an executable path from an uninstall command.
/// Quoted commands are respected; unquoted commands are cut at `.exe`.
pub fn exe_path_from_command(command: &str) -> Option<PathBuf> {
    let expanded = expand_env_vars(command.trim());
    if expanded.is_empty() {
        return None;
    }

    if let Some(rest) = expanded.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        let quoted = rest[..end].trim();
        return (!quoted.is_empty()).then(|| PathBuf::from(quoted));
    }

    let lower = expanded.to_lowercase();
    let end = lower.find(".exe")? + 4;
    let path = expanded[..end].trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Case-insensitive string comparison without allocating in the common ASCII case.
pub fn cmp_ignore_case(left: &str, right: &str) -> std::cmp::Ordering {
    if left.is_ascii() && right.is_ascii() {
        for (a, b) in left.bytes().zip(right.bytes()) {
            let ord = a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        return left.len().cmp(&right.len());
    }
    left.to_lowercase().cmp(&right.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths() {
        assert_eq!(
            normalize_path_key(Path::new(r"C:\Program Files\App\")),
            r"c:\program files\app"
        );
        assert_eq!(
            normalize_path_key(Path::new("D:/Games/App")),
            r"d:\games\app"
        );
    }

    #[test]
    fn expands_known_and_unknown_variables() {
        std::env::set_var("RBU_TEST_ENV_VAR", "expanded");
        assert_eq!(expand_env_vars(r"%RBU_TEST_ENV_VAR%\bin"), r"expanded\bin");
        assert_eq!(expand_env_vars("%RBU_MISSING_VAR%"), "%RBU_MISSING_VAR%");
        assert_eq!(expand_env_vars("plain"), "plain");
    }

    #[test]
    fn parses_both_date_forms() {
        let compact = parse_install_date("20240315").unwrap();
        let dashed = parse_install_date("2024-03-15").unwrap();
        assert_eq!(compact, dashed);
        assert!(parse_install_date("not a date").is_none());
        assert!(parse_install_date("2024-13-01").is_none());
    }

    #[test]
    fn extracts_quoted_and_unquoted_exe_paths() {
        assert_eq!(
            exe_path_from_command(r#""C:\Program Files\App\uninstall.exe" /S"#),
            Some(PathBuf::from(r"C:\Program Files\App\uninstall.exe"))
        );
        assert_eq!(
            exe_path_from_command(r"C:\Program Files\App\unins000.exe /SILENT"),
            Some(PathBuf::from(r"C:\Program Files\App\unins000.exe"))
        );
        assert_eq!(
            exe_path_from_command(r"MsiExec.exe /X{00000000-0000-0000-0000-000000000000}"),
            Some(PathBuf::from("MsiExec.exe"))
        );
        assert_eq!(exe_path_from_command("no executable here"), None);
    }

    #[test]
    fn stable_ids_are_deterministic_and_separated() {
        assert_eq!(stable_id("x", &["a", "b"]), stable_id("x", &["a", "b"]));
        assert_ne!(stable_id("x", &["a", "b"]), stable_id("x", &["ab"]));
    }

    #[test]
    fn cmp_ignore_case_matches_lowercase_order() {
        use std::cmp::Ordering;
        assert_eq!(cmp_ignore_case("Alpha", "alpha"), Ordering::Equal);
        assert_eq!(cmp_ignore_case("app", "AppB"), Ordering::Less);
        assert_eq!(cmp_ignore_case("Zebra", "apple"), Ordering::Greater);
        assert_eq!(cmp_ignore_case("Über", "über"), Ordering::Equal);
    }
}
