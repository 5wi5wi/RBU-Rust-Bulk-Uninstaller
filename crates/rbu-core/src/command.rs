//! Robust parsing and rebuilding of Windows command lines.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::AppEntry;
use crate::ports::FileSystem;
use crate::util::{expand_env_vars, normalize_path_key};

/// A parsed uninstall command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedCommand {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub program_exists: bool,
}

/// An argument that must be passed through verbatim, without quoting.
///
/// NSIS requires a trailing `_?=<directory>` argument to stay unquoted even
/// when the directory contains spaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandArgument {
    Quoted(String),
    Raw(String),
}

impl CommandArgument {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Quoted(value) | Self::Raw(value) => value,
        }
    }

    pub fn render(&self) -> String {
        match self {
            Self::Quoted(value) => quote_argument(value),
            Self::Raw(value) => value.clone(),
        }
    }
}

/// A fully resolved command ready for a process launcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: PathBuf,
    pub arguments: Vec<CommandArgument>,
    pub working_directory: Option<PathBuf>,
    /// Additional environment variables for the launched process only.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl CommandSpec {
    pub fn from_parsed(parsed: &ParsedCommand) -> Self {
        let mut spec = Self {
            program: parsed.program.clone(),
            arguments: Vec::new(),
            working_directory: None,
            env: BTreeMap::new(),
        };
        spec.push_arguments(parsed.arguments.clone());
        spec
    }

    /// Append already-tokenized arguments, applying the same `_?=` rule as
    /// [`Self::from_parsed`]: NSIS treats everything after it as a raw target
    /// directory and breaks if the token is quoted. Any new flag is inserted
    /// before an existing `_?=` suffix so the suffix stays last.
    pub fn push_arguments(&mut self, tokens: impl IntoIterator<Item = String>) {
        for token in tokens {
            let argument = if token.trim_start().starts_with("_?=") {
                CommandArgument::Raw(token)
            } else {
                CommandArgument::Quoted(token)
            };
            self.push_argument(argument);
        }
    }

    /// Append one argument while keeping a raw NSIS `_?=` suffix last.
    pub fn push_argument(&mut self, argument: CommandArgument) {
        let is_nsis_suffix = |candidate: &CommandArgument| matches!(candidate, CommandArgument::Raw(value) if value.trim_start().starts_with("_?="));
        if is_nsis_suffix(&argument) {
            self.arguments.retain(|existing| !is_nsis_suffix(existing));
            self.arguments.push(argument);
            return;
        }
        if let Some(index) = self.arguments.iter().position(is_nsis_suffix) {
            self.arguments.insert(index, argument);
        } else {
            self.arguments.push(argument);
        }
    }

    /// Rebuild a Windows command line. The program is always quoted when needed.
    pub fn command_line(&self) -> String {
        let mut parts = Vec::with_capacity(self.arguments.len() + 1);
        parts.push(quote_argument(&self.program.to_string_lossy()));
        parts.extend(self.arguments.iter().map(CommandArgument::render));
        parts.join(" ")
    }
}

/// Parse a raw `UninstallString` / `QuietUninstallString`.
///
/// Quoted programs are taken literally. For unquoted input, the longest
/// whitespace-delimited prefix that exists on disk is the program; this handles
/// the common `C:\Program Files\Foo\unins000.exe /S` case. If nothing exists,
/// the parser falls back to the first `.exe`/`.bat`/`.cmd`/`.msi` boundary and
/// then to the first whitespace token.
pub fn parse_command(raw: &str, fs: &dyn FileSystem) -> ParsedCommand {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedCommand {
            program: PathBuf::new(),
            arguments: Vec::new(),
            program_exists: false,
        };
    }

    let expanded = expand_env_vars(trimmed);

    if expanded.starts_with('"') {
        return parse_quoted(&expanded, fs);
    }

    let whole = Path::new(&expanded);
    if fs.exists(whole) && !fs.is_dir(whole) {
        return ParsedCommand {
            program: whole.to_path_buf(),
            arguments: Vec::new(),
            program_exists: true,
        };
    }

    if let Some((program, remainder)) = longest_existing_prefix(&expanded, fs) {
        return ParsedCommand {
            program: PathBuf::from(program),
            arguments: tokenize_arguments(remainder),
            program_exists: true,
        };
    }

    if let Some((program, remainder)) = extension_boundary(&expanded) {
        return ParsedCommand {
            program: PathBuf::from(program),
            program_exists: fs.exists(Path::new(program)) && !fs.is_dir(Path::new(program)),
            arguments: tokenize_arguments(remainder),
        };
    }

    let mut tokens = tokenize_windows(&expanded);
    if tokens.is_empty() {
        return ParsedCommand {
            program: PathBuf::new(),
            arguments: Vec::new(),
            program_exists: false,
        };
    }
    let program = PathBuf::from(tokens.remove(0));
    ParsedCommand {
        program_exists: fs.exists(&program) && !fs.is_dir(&program),
        program,
        arguments: tokens,
    }
}

/// Validate a metadata-supplied uninstall command before it reaches a process
/// launcher. RBU never routes the command through `cmd.exe`, so shell
/// metacharacters in arguments are rejected rather than interpreted, and known
/// command interpreters or disk tools are refused outright.
pub fn validate_uninstall_command(raw: &str, fs: &dyn FileSystem) -> Result<ParsedCommand, String> {
    if raw.chars().any(char::is_control) {
        return Err("uninstall command contains control characters".into());
    }
    let mut parsed = parse_command(raw, fs);
    if parsed.program.as_os_str().is_empty() {
        return Err("uninstall command has no executable".into());
    }
    let resolved = resolve_native_program(&parsed.program, fs)?;
    let names = [&parsed.program, &resolved].map(|program| {
        let name = program
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .trim_matches('"')
            .to_ascii_lowercase();
        let name = name.split(':').next().unwrap_or_default();
        name.trim_end_matches([' ', '.']).to_string()
    });
    let stems: Vec<&str> = names
        .iter()
        .map(|name| {
            name.strip_suffix(".exe")
                .or_else(|| name.strip_suffix(".com"))
                .unwrap_or(name)
        })
        .collect();
    if stems.contains(&"cmd")
        || stems.contains(&"powershell")
        || stems.contains(&"pwsh")
        || stems.contains(&"wscript")
        || stems.contains(&"cscript")
        || stems.contains(&"mshta")
        || stems.contains(&"reg")
        || stems.contains(&"regedit")
        || stems.contains(&"bcdedit")
        || stems.contains(&"diskpart")
        || stems.contains(&"format")
        || stems.contains(&"rundll32")
        || stems.contains(&"regsvr32")
        || stems.contains(&"certutil")
        || stems.contains(&"wsl")
        || stems.contains(&"schtasks")
        || stems.contains(&"wmic")
        || stems.contains(&"explorer")
        || stems.contains(&"shutdown")
    {
        return Err(format!(
            "refusing shell or disk utility uninstaller: {}",
            parsed.program.display()
        ));
    }
    let is_msiexec = stems.contains(&"msiexec");
    if is_msiexec && (!is_system32_msiexec(&parsed.program) || !is_system32_msiexec(&resolved)) {
        return Err(format!(
            "msiexec must be pinned to System32: {}",
            parsed.program.display()
        ));
    }
    validate_final_arguments(is_msiexec, &parsed.arguments)?;
    if resolved != parsed.program {
        parsed.program_exists = fs.exists(&resolved) && !fs.is_dir(&resolved);
        parsed.program = resolved;
    }
    Ok(parsed)
}

/// Validate tokenized arguments again after quiet-mode transformations.
pub(crate) fn validate_final_arguments(
    is_msiexec: bool,
    arguments: &[String],
) -> Result<(), String> {
    if is_msiexec {
        validate_msiexec_arguments(arguments)?;
    }
    for argument in arguments {
        let lower = argument.trim_matches('"').trim().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "/c" | "/k"
                | "-command"
                | "-encodedcommand"
                | "-enc"
                | "-file"
                | "-executionpolicy"
                | "-noprofile"
        ) {
            return Err(format!(
                "uninstall command argument requests shell execution: {argument}"
            ));
        }
        let bare = argument.trim_matches('"').trim();
        if argument
            .chars()
            .any(|character| matches!(character, '|' | ';' | '<' | '>' | '^'))
            || argument.contains("&&")
            || bare.starts_with('&')
            || bare.ends_with('&')
        {
            return Err(format!(
                "uninstall command argument contains a shell metacharacter: {argument}"
            ));
        }
    }
    Ok(())
}

/// Strict allowlist for `msiexec.exe` uninstall commands.
///
/// Windows `msiexec.exe` treats `-` and `/` identically, accepts package paths
/// or URLs on `/x`, `/i`, `/a`, `/p`, `/j`, registers DLLs on `/y`/`/z`, and
/// loads remote transforms via `TRANSFORMS=`. Only `/x` or `/i` paired with a
/// `{ProductCode}` GUID plus explicit safe UI/restart switches and properties
/// are permitted.
fn validate_msiexec_arguments(arguments: &[String]) -> Result<(), String> {
    let mut has_product_action = false;
    let mut index = 0usize;
    while index < arguments.len() {
        let argument = &arguments[index];
        let trimmed = argument.trim_matches('"').trim();
        let lower = trimmed.to_ascii_lowercase();
        if names_package(trimmed) {
            return Err(format!(
                "msiexec uninstall must not reference a package, transform, or network path: {argument}"
            ));
        }
        if let Some(rest) = strip_msi_switch(&lower) {
            if let Some(tail) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('i')) {
                let target = if tail.is_empty() {
                    index += 1;
                    arguments
                        .get(index)
                        .map(|next| next.trim_matches('"').trim())
                        .unwrap_or_default()
                } else {
                    tail.trim_matches('"').trim()
                };
                if !is_product_code(target) {
                    return Err(format!(
                        "msiexec uninstall action only accepts a {{ProductCode}} GUID: {argument}"
                    ));
                }
                if has_product_action {
                    return Err("only one MSI product action is allowed".into());
                }
                has_product_action = true;
                index += 1;
                continue;
            }
            if is_allowed_msi_switch(rest) {
                index += 1;
                continue;
            }
            return Err(format!(
                "msiexec switch is not permitted for uninstall: {argument}"
            ));
        }
        if is_allowed_msi_property(&lower) {
            index += 1;
            continue;
        }
        return Err(format!(
            "msiexec argument is not permitted for uninstall: {argument}"
        ));
    }
    if !has_product_action {
        return Err("msiexec uninstall requires /x or /i with a {ProductCode} GUID".into());
    }
    Ok(())
}

fn strip_msi_switch(lower: &str) -> Option<&str> {
    lower.strip_prefix('/').or_else(|| lower.strip_prefix('-'))
}

fn is_allowed_msi_switch(switch: &str) -> bool {
    matches!(
        switch,
        "q" | "qn"
            | "qb"
            | "qr"
            | "qf"
            | "qn+"
            | "qb+"
            | "qb-"
            | "qb!"
            | "qb-!"
            | "qb!-"
            | "quiet"
            | "passive"
            | "norestart"
            | "promptrestart"
            | "forcerestart"
    )
}

fn is_allowed_msi_property(lower: &str) -> bool {
    let Some((key, value)) = lower.split_once('=') else {
        return false;
    };
    let value = value.trim_matches('"');
    match key {
        "reboot" => matches!(value, "reallysuppress" | "suppress" | "force"),
        "msirestartmanagercontrol" => matches!(value, "disable" | "disableshutdown"),
        "allusers" => matches!(value, "0" | "1" | "2"),
        _ => false,
    }
}

fn is_system32_msiexec(program: &Path) -> bool {
    if program.components().count() <= 1 {
        return true;
    }
    let key = normalize_path_key(program);
    key == normalize_path_key(&pinned_msiexec())
}

/// Absolute System32 msiexec path used in synthesized silent commands. The
/// Win32 process launcher pins the actual executable with GetSystemDirectoryW.
pub fn pinned_msiexec() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("msiexec.exe")
}

/// Rewrite a recorded Windows Installer install/modify switch (`/I{GUID}` or
/// `/i {GUID}`) to the uninstall switch while preserving every other argument.
/// Non-msiexec programs and non-product-code targets are returned unchanged.
pub fn normalize_msiexec_uninstall_switch(parsed: &ParsedCommand) -> ParsedCommand {
    let is_msiexec = parsed
        .program
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case("msiexec"));
    if !is_msiexec {
        return parsed.clone();
    }
    let mut normalized = parsed.clone();
    normalized.program = pinned_msiexec();
    let mut index = 0;
    while index < normalized.arguments.len() {
        let argument = normalized.arguments[index].trim();
        let Some(rest) = argument
            .strip_prefix("/i")
            .or_else(|| argument.strip_prefix("/I"))
        else {
            index += 1;
            continue;
        };
        let attached = rest.trim_matches('"').trim();
        let target = if attached.is_empty() {
            normalized
                .arguments
                .get(index + 1)
                .map(|next| next.trim_matches('"').trim())
                .unwrap_or_default()
        } else {
            attached
        };
        if is_product_code(target) {
            normalized.arguments[index] = format!("/X{}", rest.trim_matches('"'));
        }
        index += 1;
    }
    normalized
}

/// A brace-wrapped Windows ProductCode: `{8-4-4-4-12}` hex, 38 characters.
fn is_product_code(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 38
        && bytes.iter().enumerate().all(|(index, &byte)| match index {
            0 => byte == b'{',
            37 => byte == b'}',
            9 | 14 | 19 | 24 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// A package, patch, transform, URL, or UNC path that `msiexec` could load.
fn names_package(argument: &str) -> bool {
    let lower = argument.trim_matches('"').to_ascii_lowercase();
    lower.contains(".msi")
        || lower.contains(".msp")
        || lower.contains(".mst")
        || lower.contains("://")
        || lower.contains(r"\\")
        || lower.contains("//")
}

/// Resolve an EXE consistently for preview, explicit hooks and CreateProcessW.
/// Never try PATHEXT script handlers or the working directory for a bare name.
pub fn resolve_native_program(program: &Path, fs: &dyn FileSystem) -> Result<PathBuf, String> {
    let exe = |p: &Path| {
        p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    };
    let implicit = program.extension().is_none();
    if !implicit && !exe(program) {
        return Err(format!(
            "unsupported command type (expected .exe): {}",
            program.display()
        ));
    }
    let name = if implicit {
        program.with_extension("exe")
    } else {
        program.to_owned()
    };
    let resolve = |path: PathBuf| -> Result<PathBuf, String> {
        let resolved = fs
            .canonicalize(&path)
            .map_err(|error| format!("cannot resolve executable: {error}"))?;
        if !exe(&resolved) {
            return Err("unsupported resolved command type (expected .exe)".into());
        }
        Ok(resolved)
    };
    if name.components().count() > 1 {
        if fs.exists(&name) && !fs.is_dir(&name) {
            return resolve(name);
        }
    } else {
        let root = std::env::var_os("SystemRoot").map(|p| PathBuf::from(p).join("System32"));
        let path = std::env::var_os("PATH").unwrap_or_default();
        for dir in root
            .into_iter()
            .chain(std::env::split_paths(&path))
            .filter(|dir| dir.is_absolute())
        {
            let candidate = dir.join(&name);
            if fs.exists(&candidate) && !fs.is_dir(&candidate) {
                return resolve(candidate);
            }
        }
    }
    if implicit {
        return Err(format!(
            "no native {} found. Script shims are unsupported",
            name.display()
        ));
    }
    Ok(name)
}

/// Resolve the executable a command line would start, if it exists on disk.
///
/// The tokenizer owns the quoting and path-with-space rules; the extra
/// `exe_path_from_command` pass covers commands whose program token is missing
/// or is a bare wrapper (for example a `QuietUninstallString` that only names
/// the uninstaller further along the line). Both paths must be a real file.
pub fn resolve_executable(command: &str, fs: &dyn FileSystem) -> Option<PathBuf> {
    let parsed = parse_command(command, fs);
    if parsed.program_exists && !parsed.program.as_os_str().is_empty() {
        return Some(parsed.program);
    }
    let candidate = crate::util::exe_path_from_command(command)?;
    (fs.exists(&candidate) && !fs.is_dir(&candidate)).then_some(candidate)
}

/// The executable behind an app's uninstaller, resolved through the tokenizer.
pub fn uninstaller_executable(app: &AppEntry, fs: &dyn FileSystem) -> Option<PathBuf> {
    resolve_executable(app.uninstaller_command()?, fs)
}

fn parse_quoted(expanded: &str, fs: &dyn FileSystem) -> ParsedCommand {
    let after_quote = &expanded[1..];
    if let Some(end) = after_quote.find('"') {
        let program = PathBuf::from(&after_quote[..end]);
        let remainder = after_quote[end + 1..].trim();
        return ParsedCommand {
            program_exists: fs.exists(&program) && !fs.is_dir(&program),
            program,
            arguments: tokenize_arguments(remainder),
        };
    }

    // Keep legacy uninstaller strings permissive here; user-configured hook
    // commands are rejected by `has_unclosed_quote` before reaching this path.
    let program = PathBuf::from(after_quote.trim());
    ParsedCommand {
        program_exists: fs.exists(&program) && !fs.is_dir(&program),
        program,
        arguments: Vec::new(),
    }
}

fn longest_existing_prefix<'a>(input: &'a str, fs: &dyn FileSystem) -> Option<(&'a str, &'a str)> {
    let mut boundaries: Vec<usize> = input
        .char_indices()
        .filter_map(|(index, ch)| ch.is_whitespace().then_some(index))
        .collect();
    boundaries.reverse();

    for index in boundaries {
        let candidate = input[..index].trim_end();
        if candidate.is_empty() {
            continue;
        }
        if fs.exists(Path::new(candidate)) && !fs.is_dir(Path::new(candidate)) {
            return Some((candidate, input[index..].trim_start()));
        }
    }
    None
}

fn extension_boundary(input: &str) -> Option<(&str, &str)> {
    let lower = input.to_ascii_lowercase();
    let mut best: Option<usize> = None;
    for extension in [".exe", ".bat", ".cmd", ".msi"] {
        if let Some(index) = lower.find(extension) {
            let end = index + extension.len();
            best = Some(best.map_or(end, |current| current.min(end)));
        }
    }
    let end = best?;
    let program = input[..end].trim();
    let remainder = input[end..].trim_start();
    (!program.is_empty()).then_some((program, remainder))
}

/// Longest custom quiet-flag string the settings file accepts.
///
/// A pasted command is a realistic mistake; the cap keeps it out of the state
/// file without rejecting ordinary flag sets.
pub const MAX_QUIET_OVERRIDE_LEN: usize = 512;

/// Split user-entered silent flags into process arguments.
///
/// The tokens are handed to `CreateProcessW` as argv entries; they never pass
/// through `cmd.exe`, so shell metacharacters are inert data rather than
/// syntax. An empty string yields no tokens (the caller clears the override).
pub fn quiet_override_tokens(input: &str) -> Result<Vec<String>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.chars().count() > MAX_QUIET_OVERRIDE_LEN {
        return Err(format!(
            "Custom quiet flags are limited to {MAX_QUIET_OVERRIDE_LEN} characters"
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Custom quiet flags cannot contain control characters".into());
    }
    let tokens = tokenize_arguments(trimmed);
    if tokens.is_empty() {
        return Err("No arguments were found".into());
    }
    Ok(tokens)
}

/// Rebuild the command line the Inspector previews: the resolved executable,
/// the app's recorded arguments, then the user's override tokens.
///
/// `base_command` is the app's raw uninstall string. Recovering its arguments
/// without touching the filesystem is best-effort; when the recorded path
/// cannot be matched against `program` (env vars, a provider rewrite) the first
/// token is dropped and the rest is kept.
pub fn preview_with_override(
    program: &Path,
    base_command: Option<&str>,
    overrides: &[String],
) -> String {
    let mut spec = CommandSpec {
        program: program.to_path_buf(),
        arguments: Vec::new(),
        working_directory: None,
        env: BTreeMap::new(),
    };
    spec.push_arguments(base_arguments(base_command, program));
    spec.push_arguments(overrides.iter().cloned());
    spec.command_line()
}

fn base_arguments(raw: Option<&str>, program: &Path) -> Vec<String> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Vec::new();
    };
    if let Some(remainder) = quoted_program_remainder(raw) {
        return tokenize_arguments(remainder);
    }
    let tokens = tokenize_windows(raw);
    let program_text = program.to_string_lossy();
    let mut joined = String::new();
    for (index, token) in tokens.iter().enumerate() {
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(token);
        if joined.eq_ignore_ascii_case(&program_text) {
            return tokens[index + 1..].to_vec();
        }
        if joined.chars().count() >= program_text.chars().count() {
            break;
        }
    }
    tokens.into_iter().skip(1).collect()
}

fn quoted_program_remainder(raw: &str) -> Option<&str> {
    let rest = raw.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(&rest[end + 1..])
}

/// Split a command-line argument string with Windows `CommandLineToArgvW`
/// rules. A trailing unquoted `_?=<dir>` is kept whole, spaces included.
pub fn tokenize_arguments(input: &str) -> Vec<String> {
    if let Some(index) = nsis_raw_argument_start(input) {
        let mut arguments = tokenize_windows(input[..index].trim_end());
        arguments.push(input[index..].trim().to_string());
        return arguments;
    }
    tokenize_windows(input)
}

fn nsis_raw_argument_start(input: &str) -> Option<usize> {
    let mut in_quotes = false;
    let mut escaped = false;
    let mut previous_is_space = true;
    for (index, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            previous_is_space = ch.is_whitespace();
            continue;
        }
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                previous_is_space = false;
            }
            '\\' if in_quotes => escaped = true,
            _ if previous_is_space && !in_quotes && input[index..].starts_with("_?=") => {
                return Some(index);
            }
            _ => previous_is_space = ch.is_whitespace(),
        }
    }
    None
}

/// Tokenize with the same backslash and quote rules used by Windows.
pub fn tokenize_windows(input: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let mut count = 1;
                while chars.peek() == Some(&'\\') {
                    chars.next();
                    count += 1;
                }
                if chars.peek() == Some(&'"') {
                    current.push_str(&"\\".repeat(count / 2));
                    if count % 2 == 0 {
                        chars.next();
                        in_quotes = !in_quotes;
                    } else {
                        chars.next();
                        current.push('"');
                    }
                } else {
                    current.push_str(&"\\".repeat(count));
                }
                // A run of bare backslashes is an argument even without quotes.
                has_token = true;
            }
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
                has_token = true;
            }
            ch if ch.is_whitespace() && !in_quotes => {
                if has_token {
                    arguments.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            ch => {
                current.push(ch);
                has_token = true;
            }
        }
    }

    if has_token {
        arguments.push(current);
    }
    arguments
}

/// True when a double or token-leading single quote is never closed.
///
/// Double quotes follow the same backslash-escape rules as [`tokenize_windows`].
/// Single quotes are treated as delimiters only at the start of a token, so an
/// apostrophe inside a path such as `C:\Users\O'Brien\tool.exe` stays literal.
pub(crate) fn has_unclosed_quote(input: &str) -> bool {
    let mut in_double = false;
    let mut in_single = false;
    let mut token_start = true;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_double {
            match ch {
                '\\' => {
                    let mut count = 1;
                    while chars.peek() == Some(&'\\') {
                        chars.next();
                        count += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        if count % 2 == 0 {
                            in_double = false;
                        }
                    }
                }
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                    } else {
                        in_double = false;
                    }
                }
                _ => {}
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '\\' => {
                    let mut count = 1;
                    while chars.peek() == Some(&'\\') {
                        chars.next();
                        count += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        if count % 2 == 0 {
                            in_double = true;
                        }
                    }
                    token_start = false;
                }
                '"' => {
                    in_double = true;
                    token_start = false;
                }
                '\'' if token_start => {
                    in_single = true;
                    token_start = false;
                }
                ch if ch.is_whitespace() => token_start = true,
                _ => token_start = false,
            }
        }
    }

    in_double || in_single
}

/// Quote one argument for `CreateProcessW` / Windows `CommandLineToArgvW`.
pub fn quote_argument(argument: &str) -> String {
    if !argument.is_empty() && !argument.chars().any(|ch| ch.is_whitespace() || ch == '"') {
        return argument.to_string();
    }

    let mut quoted = String::with_capacity(argument.len() + 2);
    quoted.push('"');
    let mut backslashes = 0;
    for ch in argument.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                quoted.push(ch);
            }
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::InMemoryFileSystem;

    fn fs_with(paths: &[&str]) -> InMemoryFileSystem {
        let mut fs = InMemoryFileSystem::new();
        for path in paths {
            fs = fs.with_file(path, b"MZ");
        }
        fs
    }

    #[test]
    fn directory_named_like_an_executable_is_not_a_program() {
        let fs = InMemoryFileSystem::new().with_dir(r"C:\Program Files\Demo\setup.exe");
        let parsed = parse_command(r"C:\Program Files\Demo\setup.exe /S", &fs);
        assert!(
            !parsed.program_exists,
            "a directory must never be reported as a runnable program"
        );
    }

    #[test]
    fn parses_quoted_program() {
        let fs = fs_with(&[r"C:\Program Files\Demo\unins000.exe"]);
        let parsed = parse_command(r#""C:\Program Files\Demo\unins000.exe" /S"#, &fs);
        assert_eq!(
            parsed.program,
            PathBuf::from(r"C:\Program Files\Demo\unins000.exe")
        );
        assert_eq!(parsed.arguments, vec!["/S"]);
        assert!(parsed.program_exists);
    }

    #[test]
    fn env_expansion_introducing_leading_quote_uses_quoted_parsing() {
        let var = "RBU_TEST_L1_QUOTED_ENV_CMD";
        std::env::set_var(var, r#""C:\Program Files\Demo\unins000.exe" /S"#);
        let fs = fs_with(&[r"C:\Program Files\Demo\unins000.exe"]);
        let parsed = parse_command(&format!("%{var}%"), &fs);
        std::env::remove_var(var);
        assert_eq!(
            parsed.program,
            PathBuf::from(r"C:\Program Files\Demo\unins000.exe")
        );
        assert_eq!(parsed.arguments, vec!["/S"]);
        assert!(parsed.program_exists);
    }

    #[test]
    fn quoted_env_expansion_inside_quotes_uses_expanded_program() {
        let var = "RBU_TEST_L1_QUOTED_ENV_PATH";
        std::env::set_var(var, r"C:\Program Files\Demo\unins000.exe");
        let fs = fs_with(&[r"C:\Program Files\Demo\unins000.exe"]);
        let parsed = parse_command(&format!(r#""%{var}%" /S"#), &fs);
        std::env::remove_var(var);
        assert_eq!(
            parsed.program,
            PathBuf::from(r"C:\Program Files\Demo\unins000.exe")
        );
        assert_eq!(parsed.arguments, vec!["/S"]);
        assert!(parsed.program_exists);
    }

    #[test]
    fn resolves_unquoted_path_with_spaces_using_filesystem() {
        let fs = fs_with(&[r"C:\Program Files\Demo\uninstall.exe"]);
        let parsed = parse_command(r"C:\Program Files\Demo\uninstall.exe --flag value", &fs);
        assert_eq!(
            parsed.program,
            PathBuf::from(r"C:\Program Files\Demo\uninstall.exe")
        );
        assert_eq!(parsed.arguments, vec!["--flag", "value"]);
        assert!(parsed.program_exists);
    }

    #[test]
    fn falls_back_to_extension_boundary_without_filesystem() {
        let fs = InMemoryFileSystem::new();
        let parsed = parse_command(r"C:\Missing Folder\uninstall.exe /S", &fs);
        assert_eq!(
            parsed.program,
            PathBuf::from(r"C:\Missing Folder\uninstall.exe")
        );
        assert_eq!(parsed.arguments, vec!["/S"]);
        assert!(!parsed.program_exists);
    }

    #[test]
    fn tokenizes_escaped_quotes_and_dotted_arguments() {
        let arguments = tokenize_windows(r#"--flag "say \"hi\"" -Dfoo.bar=baz"#);
        assert_eq!(arguments, vec!["--flag", "say \"hi\"", "-Dfoo.bar=baz"]);
    }

    #[test]
    fn tokenizes_empty_quoted_argument() {
        assert_eq!(
            tokenize_windows(r#"app.exe "" --x"#),
            vec!["app.exe", "", "--x"]
        );
    }

    #[test]
    fn detects_unclosed_quotes_with_windows_escapes() {
        for invalid in [
            r#""foo"#,
            r#"'foo"#,
            r#"""#,
            r#"' "#,
            r#"C:\tools\hook.exe "arg"#,
        ] {
            assert!(has_unclosed_quote(invalid), "{invalid:?} is unclosed");
        }
        for valid in [
            r#""C:\Program Files\tool.exe" --flag"#,
            r#"app.exe "" --x"#,
            r#"--flag "say \"hi\"" -Dfoo.bar=baz"#,
            r#"C:\Users\O'Brien\tool.exe"#,
            r#"tool.exe -Command "Write-Host 'hi'""#,
        ] {
            assert!(!has_unclosed_quote(valid), "{valid:?} is balanced");
        }
    }

    #[test]
    fn parses_msiexec_guid_command() {
        let fs = InMemoryFileSystem::new();
        let parsed = parse_command(r"MsiExec.exe /X{11111111-2222-3333-4444-555555555555}", &fs);
        assert_eq!(parsed.program, PathBuf::from("MsiExec.exe"));
        assert_eq!(
            parsed.arguments,
            vec!["/X{11111111-2222-3333-4444-555555555555}"]
        );
    }

    #[test]
    fn msiexec_product_code_install_is_accepted_only_as_a_guid() {
        let fs = InMemoryFileSystem::new();
        let guid = "{11111111-2222-3333-4444-555555555555}";
        for command in [
            format!("MsiExec.exe /i {guid} /qn"),
            format!("MsiExec.exe /I{guid} /quiet"),
        ] {
            assert!(
                validate_uninstall_command(&command, &fs).is_ok(),
                "{command}"
            );
        }
        for command in [
            r"msiexec.exe /i foo.msi",
            r"msiexec.exe /i http://example.com/a.msi",
            r"msiexec.exe /i \\server\share\a.msi",
            r"msiexec.exe /i {1111-2222}",
            r"msiexec.exe /i",
            "msiexec.exe /i {11111111-2222-3333-4444-555555555555} /a",
            "msiexec.exe /i {11111111-2222-3333-4444-555555555555} /f",
            "msiexec.exe /i {11111111-2222-3333-4444-555555555555} /p x.msp",
            "msiexec.exe /i {11111111-2222-3333-4444-555555555555} /package x",
            "msiexec.exe /i {11111111-2222-3333-4444-555555555555} C:\\x\\a.msi",
        ] {
            assert!(
                validate_uninstall_command(command, &fs).is_err(),
                "{command}"
            );
        }
    }

    #[test]
    fn msiexec_must_resolve_inside_system32() {
        assert!(!is_system32_msiexec(Path::new(
            r"D:\archive\windows\system32\msiexec.exe"
        )));
        let fs = InMemoryFileSystem::new();
        assert!(validate_uninstall_command(
            "msiexec.exe /x {11111111-2222-3333-4444-555555555555}",
            &fs
        )
        .is_ok());
        assert!(validate_uninstall_command(
            r"C:\Temp\msiexec.exe /x {11111111-2222-3333-4444-555555555555}",
            &fs,
        )
        .is_err());
    }

    #[test]
    fn msiexec_install_switches_rewrite_to_uninstall_without_dropping_arguments() {
        let parsed = ParsedCommand {
            program: PathBuf::from("MsiExec.exe"),
            arguments: vec![
                "/I{11111111-2222-3333-4444-555555555555}".into(),
                "/quiet".into(),
            ],
            program_exists: true,
        };
        assert_eq!(
            normalize_msiexec_uninstall_switch(&parsed).arguments,
            vec![
                "/X{11111111-2222-3333-4444-555555555555}".to_string(),
                "/quiet".to_string()
            ]
        );
        let spaced = ParsedCommand {
            program: PathBuf::from(r"C:\Windows\System32\MSIEXEC.EXE"),
            arguments: vec![
                "/i".into(),
                "{11111111-2222-3333-4444-555555555555}".into(),
                "/qn".into(),
            ],
            program_exists: true,
        };
        assert_eq!(
            normalize_msiexec_uninstall_switch(&spaced).arguments,
            vec![
                "/X".to_string(),
                "{11111111-2222-3333-4444-555555555555}".to_string(),
                "/qn".to_string()
            ]
        );
        let other = ParsedCommand {
            program: PathBuf::from(r"C:\Demo\setup.exe"),
            arguments: vec!["/i".into(), "{11111111-2222-3333-4444-555555555555}".into()],
            program_exists: true,
        };
        assert_eq!(normalize_msiexec_uninstall_switch(&other), other);
    }

    #[test]
    fn msiexec_repair_flags_are_refused_but_passive_uninstall_is_allowed() {
        let fs = InMemoryFileSystem::new();
        let guid = "{11111111-2222-3333-4444-555555555555}";
        for command in [
            format!("msiexec.exe /fa {guid}"),
            format!("msiexec.exe /fvomus {guid}"),
            format!("msiexec.exe /x {guid} /fa"),
        ] {
            assert!(
                validate_uninstall_command(&command, &fs).is_err(),
                "{command}"
            );
        }
        assert!(
            validate_uninstall_command(&format!("msiexec.exe /x {guid} /passive"), &fs).is_ok()
        );
        assert!(
            validate_uninstall_command(&format!("msiexec.exe /x {guid} /forcerestart"), &fs)
                .is_ok()
        );
        for command in [
            format!(r#"msiexec.exe /x {guid} /p"C:\x.msp""#),
            format!(r#"msiexec.exe /x {guid} /a"C:\x.msi""#),
            r"msiexec.exe -i \\host\share\evil.msi /qn".to_owned(),
            format!("msiexec.exe -f {guid}"),
            format!("msiexec.exe -p C:\\x.msp {guid}"),
            r"msiexec.exe /x C:\evil.msi /qn".to_owned(),
            r"msiexec.exe /x https://example.com/evil.msi /qn".to_owned(),
            format!(r"msiexec.exe /x {guid} TRANSFORMS=\\host\share\evil.mst"),
            r"msiexec.exe /y C:\evil.dll".to_owned(),
            r"msiexec.exe /z C:\evil.dll".to_owned(),
            r"msiexec.exe /j C:\evil.msi".to_owned(),
        ] {
            assert!(
                validate_uninstall_command(&command, &fs).is_err(),
                "{command}"
            );
        }
    }

    #[test]
    fn ampersand_inside_a_name_is_literal_but_chaining_is_refused() {
        let fs = InMemoryFileSystem::new();
        for command in [
            r#""C:\Program Files\B&O\App\unins.exe" /S"#,
            r"C:\Program Files\AT&T\App\unins.exe /S _?=C:\Program Files\AT&T\App",
        ] {
            assert!(
                validate_uninstall_command(command, &fs).is_ok(),
                "{command}"
            );
        }
        for command in [
            r"C:\Apps\unins.exe & calc",
            r"C:\Apps\unins.exe &calc",
            r"C:\Apps\unins.exe /S && calc",
            r"C:\Apps\unins.exe /S&&calc",
        ] {
            assert!(
                validate_uninstall_command(command, &fs).is_err(),
                "{command}"
            );
        }
    }

    #[test]
    fn keeps_whole_existing_unquoted_path() {
        let fs = fs_with(&[r"C:\Program Files\Demo\uninstall.exe"]);
        let parsed = parse_command(r"C:\Program Files\Demo\uninstall.exe", &fs);
        assert_eq!(
            parsed.program,
            PathBuf::from(r"C:\Program Files\Demo\uninstall.exe")
        );
        assert!(parsed.arguments.is_empty());
    }

    #[test]
    fn nsis_question_mark_argument_stays_raw_and_unquoted() {
        let fs = fs_with(&[r"C:\Program Files\Demo\uninstall.exe"]);
        let parsed = parse_command(
            r#""C:\Program Files\Demo\uninstall.exe" /S _?=C:\Program Files\Demo"#,
            &fs,
        );
        assert_eq!(
            parsed.arguments,
            vec!["/S".to_string(), r"_?=C:\Program Files\Demo".to_string()]
        );

        let spec = CommandSpec::from_parsed(&parsed);
        assert_eq!(
            spec.arguments[1],
            CommandArgument::Raw(r"_?=C:\Program Files\Demo".to_string())
        );
        assert!(spec
            .command_line()
            .ends_with(r"/S _?=C:\Program Files\Demo"));
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(quote_argument("--flag"), "--flag");
        assert_eq!(quote_argument("two words"), "\"two words\"");
        assert_eq!(quote_argument("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(
            quote_argument("C:\\path with space\\"),
            "\"C:\\path with space\\\\\""
        );
    }

    #[test]
    fn empty_input_has_no_program() {
        let fs = InMemoryFileSystem::new();
        let parsed = parse_command("   ", &fs);
        assert!(parsed.program.as_os_str().is_empty());
        assert!(parsed.arguments.is_empty());
    }

    #[test]
    fn resolves_the_executable_behind_an_uninstall_command() {
        let fs = fs_with(&[r"C:\Program Files\Demo\unins000.exe"]);
        assert_eq!(
            resolve_executable(r#""C:\Program Files\Demo\unins000.exe" /S"#, &fs),
            Some(PathBuf::from(r"C:\Program Files\Demo\unins000.exe"))
        );
        // No quoting: the tokenizer still has to find the longest existing prefix.
        assert_eq!(
            resolve_executable(r"C:\Program Files\Demo\unins000.exe /SILENT", &fs),
            Some(PathBuf::from(r"C:\Program Files\Demo\unins000.exe"))
        );
    }

    #[test]
    fn resolve_executable_reports_a_missing_program() {
        let fs = InMemoryFileSystem::new();
        assert_eq!(
            resolve_executable(r#""C:\Gone\uninstall.exe" /S"#, &fs),
            None
        );
        assert_eq!(resolve_executable("", &fs), None);
    }

    #[test]
    fn resolve_executable_never_returns_a_directory() {
        let fs = InMemoryFileSystem::new()
            .with_file(r"C:\Demo\uninstall.exe", b"MZ")
            .with_dir(r"C:\Demo\uninstall.d");
        assert_eq!(
            resolve_executable(r#""C:\Demo\uninstall.exe""#, &fs),
            Some(PathBuf::from(r"C:\Demo\uninstall.exe"))
        );
        assert_eq!(
            resolve_executable(r#""C:\Demo\uninstall.d""#, &fs),
            None,
            "a directory is not an uninstaller"
        );
    }

    #[test]
    fn uninstaller_executable_prefers_the_quiet_command() {
        let fs = fs_with(&[r"C:\Demo\uninstall.exe", r"C:\Demo\quiet-uninstall.exe"]);
        let mut app = AppEntry::new("demo", "Demo", crate::AppSource::Registry);
        app.uninstall_string = Some(r#""C:\Demo\uninstall.exe""#.to_owned());
        assert_eq!(
            uninstaller_executable(&app, &fs),
            Some(PathBuf::from(r"C:\Demo\uninstall.exe"))
        );

        app.quiet_uninstall_string = Some(r#""C:\Demo\quiet-uninstall.exe" /S"#.to_owned());
        assert_eq!(
            uninstaller_executable(&app, &fs),
            Some(PathBuf::from(r"C:\Demo\quiet-uninstall.exe")),
            "the silent command is what RBU would run"
        );
    }

    #[test]
    fn uninstaller_executable_is_none_without_a_command() {
        let fs = InMemoryFileSystem::new();
        let app = AppEntry::new("demo", "Demo", crate::AppSource::Registry);
        assert_eq!(uninstaller_executable(&app, &fs), None);
    }

    #[test]
    fn quiet_override_tokens_follow_windows_quoting() {
        assert_eq!(
            quiet_override_tokens(r#"/VERYSILENT /DIR="C:\Program Files\Demo""#).unwrap(),
            vec![r"/VERYSILENT", r"/DIR=C:\Program Files\Demo"]
        );
        assert_eq!(quiet_override_tokens("   ").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn quiet_override_rejects_control_characters_and_runaway_input() {
        assert!(quiet_override_tokens("/S\r\ncalc").is_err());
        assert!(quiet_override_tokens(&"/S".repeat(MAX_QUIET_OVERRIDE_LEN)).is_err());
    }

    #[test]
    fn push_arguments_keeps_the_nsis_raw_suffix_unquoted() {
        let mut spec = CommandSpec {
            program: PathBuf::from(r"C:\Demo\unins000.exe"),
            arguments: Vec::new(),
            working_directory: None,
            env: BTreeMap::new(),
        };
        spec.push_arguments(vec!["/S".into(), "_?=C:\\Program Files\\Demo".into()]);
        assert_eq!(
            spec.command_line(),
            r#"C:\Demo\unins000.exe /S _?=C:\Program Files\Demo"#
        );
    }

    #[test]
    fn push_arguments_keeps_extra_flags_before_the_nsis_raw_suffix() {
        let mut spec = CommandSpec {
            program: PathBuf::from(r"C:\Demo\unins000.exe"),
            arguments: Vec::new(),
            working_directory: None,
            env: BTreeMap::new(),
        };
        spec.push_arguments(vec!["/S".into(), "_?=C:\\Program Files\\Demo".into()]);
        spec.push_arguments(vec!["/SUPPRESSMSGBOXES".into(), "/NORESTART".into()]);
        assert_eq!(
            spec.command_line(),
            r#"C:\Demo\unins000.exe /S /SUPPRESSMSGBOXES /NORESTART _?=C:\Program Files\Demo"#
        );

        let preview = preview_with_override(
            Path::new(r"C:\Demo\unins000.exe"),
            Some(r#""C:\Demo\unins000.exe" /S _?=C:\Program Files\Demo"#),
            &["/SUPPRESSMSGBOXES".to_owned()],
        );
        assert_eq!(
            preview,
            r#"C:\Demo\unins000.exe /S /SUPPRESSMSGBOXES _?=C:\Program Files\Demo"#
        );

        // Other installers keep their existing flag order.
        let other = preview_with_override(
            Path::new(r"C:\Demo\setup.exe"),
            Some(r#""C:\Demo\setup.exe" /VERYSILENT"#),
            &["/NORESTART".to_owned()],
        );
        assert_eq!(other, r"C:\Demo\setup.exe /VERYSILENT /NORESTART");
    }

    #[test]
    fn preview_appends_override_tokens_after_the_recorded_flags() {
        let program = Path::new(r"C:\Demo\unins000.exe");
        let preview = preview_with_override(
            program,
            Some(r#""C:\Demo\unins000.exe" /S"#),
            &["/SUPPRESSMSGBOXES".to_owned()],
        );
        assert_eq!(preview, r#"C:\Demo\unins000.exe /S /SUPPRESSMSGBOXES"#);
    }

    #[test]
    fn preview_recovers_flags_from_an_unquoted_raw_command() {
        let program = Path::new(r"C:\Program Files\Demo\unins000.exe");
        let preview = preview_with_override(
            program,
            Some(r"C:\Program Files\Demo\unins000.exe /S"),
            &["/NORESTART".to_owned()],
        );
        assert_eq!(
            preview,
            r#""C:\Program Files\Demo\unins000.exe" /S /NORESTART"#
        );
    }

    #[test]
    fn crosscheck_script_types_in_validation_only() {
        let fs = fs_with(&[
            r"C:\tools\remove.cmd",
            r"C:\tools\winget.exe",
            r"C:\tools\remove.bat",
        ]);
        for name in [
            "remove.cmd",
            "remove.BAT",
            "a.ps1",
            "a.vbs",
            "a.msi",
            "a.com",
            "a.xyz",
            r"C:\tools\remove",
        ] {
            assert!(validate_uninstall_command(name, &fs).is_err(), "{name}");
            assert!(
                crate::hooks::validate_hook(Some(name), &fs).is_err(),
                "{name}"
            );
        }
        let approved = validate_uninstall_command(r"C:\tools\winget uninstall Demo", &fs).unwrap();
        assert_eq!(approved.program, Path::new(r"C:\tools\winget.exe"));
        assert!(crate::hooks::validate_hook(Some("powershell.exe -File cleanup.ps1"), &fs).is_ok());
    }

    #[test]
    fn generated_windows_arguments_round_trip() {
        for mut n in 0..6_usize.pow(5) {
            let mut value = String::new();
            for _ in 0..5 {
                value.push(['x', ' ', '\\', '"', '\t', '\u{754c}'][n % 6]);
                n /= 6;
            }
            let line = format!("{} {}", quote_argument(&value), quote_argument(""));
            assert_eq!(tokenize_windows(&line), [value, String::new()]);
        }
    }
}
