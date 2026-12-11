use std::borrow::Cow;
use std::path::{Path, PathBuf};

use time::{Date, Month};

/// Lowercase path used as a deduplication key.
/// Case- and separator-insensitive key for a Windows path.
///
/// The key is a *lexical* identity, so it must not be fooled by alternate
/// spellings of the same path: Win32 namespace prefixes (`\\?\`, `\\.\`,
/// `\\?\UNC\`), forward slashes, repeated separators, `.`/`..` segments, and
/// the trailing dots or spaces that Win32 strips from each component are all
/// normalized away without touching the filesystem.
pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let raw: Cow<'_, str> = if raw.contains('/') {
        Cow::Owned(raw.replace('/', "\\"))
    } else {
        raw
    };
    let mut key = resolve_key(&strip_win32_namespace_borrowed(&raw));
    while key.ends_with('\\') && key.len() > 3 {
        key.pop();
    }
    key
}

/// Remove a Win32 namespace prefix when it names the same file as a normal path.
///
/// `\\?\C:\x` and `\\.\C:\x` are both `C:\x`; `\\?\UNC\server\share` is
/// `\\server\share`. Device paths such as `\\?\Volume{...}` have no normal-path
/// equivalent and are left intact so callers can recognize and reject them.
pub(crate) fn strip_win32_namespace(path: &str) -> String {
    strip_win32_namespace_borrowed(path).into_owned()
}

/// Borrowing form of [`strip_win32_namespace`]: the common case allocates nothing.
fn strip_win32_namespace_borrowed(path: &str) -> Cow<'_, str> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        return Cow::Owned(format!(r"\\{rest}"));
    }
    for prefix in [r"\\?\", r"\\.\"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let bytes = rest.as_bytes();
            if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
                return Cow::Borrowed(rest);
            }
            return Cow::Borrowed(path);
        }
    }
    Cow::Borrowed(path)
}

/// Collapse `.`/`..` and redundant separators, keeping the root prefix intact.
///
/// The key is written straight into one buffer, so a call costs a single
/// allocation instead of a prefix copy, a component list, and a full-string
/// `to_lowercase` copy.
fn resolve_key(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let rest: &str = if let Some(after) = path.strip_prefix(r"\\") {
        let mut parts = after.splitn(3, '\\');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        out.push_str(r"\\");
        out.push_str(server);
        if !share.is_empty() {
            out.push('\\');
            out.push_str(share);
        }
        parts.next().unwrap_or_default()
    } else if path.len() >= 2
        && path.as_bytes()[1] == b':'
        && path.as_bytes()[0].is_ascii_alphabetic()
    {
        out.push_str(&path[..2]);
        out.push('\\');
        path[2..].trim_start_matches('\\')
    } else if let Some(after) = path.strip_prefix('\\') {
        out.push('\\');
        after
    } else {
        path
    };

    let base = out.len();
    for component in rest.split('\\') {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            // Pop the trailing component, never the root prefix written above.
            let pop_to = out[base..].rfind('\\').map(|index| base + index);
            out.truncate(pop_to.unwrap_or(base));
            continue;
        }
        let component = component.trim_end_matches([' ', '.']);
        if component.is_empty() {
            continue;
        }
        if !out.is_empty() && !out.ends_with('\\') {
            out.push('\\');
        }
        out.push_str(component);
    }

    if out.is_ascii() {
        out.make_ascii_lowercase();
        out
    } else {
        out.to_lowercase()
    }
}

/// Case- and whitespace-insensitive name used for conservative matching.
pub fn normalize_name_key(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for word in name.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_ascii() {
        out.make_ascii_lowercase();
        out
    } else {
        out.to_lowercase()
    }
}

/// Whether two normalized paths are equal or one contains the other.
pub fn paths_overlap(left: &str, right: &str) -> bool {
    left == right || is_path_child(left, right) || is_path_child(right, left)
}

/// Whether a normalized path is equal to or below another normalized path.
pub fn path_is_within(path: &str, parent: &str) -> bool {
    path == parent || is_path_child(path, parent)
}

/// Whether `child` sits strictly below `parent` in the component tree.
///
/// Allocation-free replacement for `child.starts_with(&format!("{parent}\\"))`.
pub(crate) fn is_path_child(child: &str, parent: &str) -> bool {
    child.len() > parent.len()
        && child.as_bytes()[parent.len()] == b'\\'
        && child.as_bytes().starts_with(parent.as_bytes())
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

/// Windows forbids these characters in a single file or directory name, and
/// treats control characters the same way.
fn is_illegal_segment_char(ch: char) -> bool {
    ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// [`stable_id`] formatted as one Windows-safe file or directory name.
///
/// The `prefix:hash` separator is illegal in a Windows path segment (it makes
/// `CreateDirectoryW`/`CreateFileW` fail with `os error 267`), so this sibling
/// uses `-` instead and replaces every character Windows rejects in a name.
/// The trailing hash keeps the segment clear of the trailing dot and space
/// rules. Identifiers that never reach disk must keep using [`stable_id`].
pub fn stable_path_id(prefix: &str, parts: &[&str]) -> String {
    let prefix: String = prefix
        .chars()
        .map(|ch| if is_illegal_segment_char(ch) { '-' } else { ch })
        .collect();
    format!("{prefix}-{:016x}", stable_hash(parts))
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
    fn normalizes_win32_namespace_and_traversal_forms() {
        // A verbatim prefix must not disguise a protected path.
        assert_eq!(
            normalize_path_key(Path::new(r"\\?\C:\Windows\System32")),
            r"c:\windows\system32"
        );
        assert_eq!(
            normalize_path_key(Path::new(r"\\?\UNC\server\share\folder")),
            r"\\server\share\folder"
        );
        // Dot segments resolve lexically, without touching the filesystem.
        assert_eq!(
            normalize_path_key(Path::new(r"C:\Windows\..\Users")),
            r"c:\users"
        );
        assert_eq!(
            normalize_path_key(Path::new(r"C:\Windows\.\System32\")),
            r"c:\windows\system32"
        );
        // Win32 strips trailing dots and spaces from each component.
        assert_eq!(
            normalize_path_key(Path::new(r"C:\Windows.\System32 ")),
            r"c:\windows\system32"
        );
        // Repeated separators collapse.
        assert_eq!(
            normalize_path_key(Path::new(r"C:\\Windows\\System32")),
            r"c:\windows\system32"
        );
        // Roots keep their shape.
        assert_eq!(normalize_path_key(Path::new(r"C:\")), r"c:\");
        assert_eq!(
            normalize_path_key(Path::new(r"\\server\share\")),
            r"\\server\share"
        );
        // A volume name has no normal-path equivalent; keep it visible.
        assert_eq!(
            normalize_path_key(Path::new(
                r"\\?\Volume{00000000-0000-0000-0000-000000000000}\"
            )),
            r"\\?\volume{00000000-0000-0000-0000-000000000000}"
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
    fn stable_path_ids_never_carry_windows_illegal_characters() {
        // Windows rejects these in one path segment; a directory named after the
        // identifier would fail with os error 267.
        const ILLEGAL: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

        let id = stable_path_id("dead", &["reg:test", "a/b\\c"]);
        assert!(!id.contains(':'), "{id}");
        assert!(id.starts_with("dead-"), "{id}");
        assert_eq!(id, stable_path_id("dead", &["reg:test", "a/b\\c"]));
        assert_ne!(id, stable_path_id("dead", &["reg:other", "a/b\\c"]));

        let hostile = stable_path_id("<a:b/\\\\c|d?*e", &["x"]);
        assert!(
            !hostile.chars().any(|ch| ILLEGAL.contains(&ch)),
            "{hostile}"
        );
        assert!(!hostile.contains(char::is_control));
        assert!(
            !hostile.ends_with('.') && !hostile.ends_with(' '),
            "{hostile}"
        );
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
