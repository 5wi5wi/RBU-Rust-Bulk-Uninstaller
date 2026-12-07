//! Installer identification and silent-uninstall argument synthesis.

use std::sync::Arc;

use crate::command::{parse_command, CommandArgument, CommandSpec, ParsedCommand};
use crate::model::{AppEntry, AppSource, InstallerType, QuietSupport};
use crate::ports::FileSystem;

/// Only the beginning of an executable is scanned for installer markers.
const PE_SCAN_LIMIT: usize = 1024 * 1024;

const PE_MARKERS: &[&str] = &[
    "Inno Setup",
    "NullsoftInst",
    "WixBundle",
    "InstallShield",
    "ISSetup",
    "Squirrel",
    "Velopack",
];

/// Adds installer classification and quiet uninstall commands to discovered apps.
pub struct InstallerHeuristics {
    fs: Arc<dyn FileSystem>,
}

impl InstallerHeuristics {
    pub fn new(fs: Arc<dyn FileSystem>) -> Self {
        Self { fs }
    }

    pub fn apply(&self, app: &mut AppEntry) {
        if app.installer_type == InstallerType::Unknown {
            app.installer_type = self.detect(app);
        }
        self.update_quiet(app);
    }

    pub fn apply_all(&self, apps: &mut [AppEntry]) {
        for app in apps {
            self.apply(app);
        }
    }

    fn detect(&self, app: &AppEntry) -> InstallerType {
        match app.source {
            AppSource::AppX => return InstallerType::AppX,
            AppSource::Steam => return InstallerType::Steam,
            AppSource::Scoop => return InstallerType::Scoop,
            AppSource::Chocolatey => return InstallerType::Chocolatey,
            AppSource::Winget => return InstallerType::Winget,
            AppSource::Msi => return InstallerType::Msi,
            AppSource::Registry | AppSource::Orphaned => {}
        }
        if app.installer_type != InstallerType::Unknown {
            return app.installer_type;
        }

        let commands = self.commands(app);
        let text = app
            .uninstall_string
            .iter()
            .chain(app.quiet_uninstall_string.iter())
            .map(|value| value.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        let program_text = commands
            .iter()
            .map(|command| command.program.to_string_lossy().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        let registry_text = app
            .registry_key
            .as_ref()
            .map(|key| key.path.to_ascii_lowercase())
            .unwrap_or_default();
        let publisher_text = app.publisher.as_deref().unwrap_or("").to_ascii_lowercase();
        let file_name = commands
            .iter()
            .filter_map(|command| command.program.file_name())
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        let markers = self.pe_markers(&commands);

        if text.contains("msiexec") || text.contains("windowsinstaller") || contains_msi_guid(&text)
        {
            return InstallerType::Msi;
        }
        if registry_text.ends_with("_is1")
            || is_inno_uninstaller(&file_name)
            || markers.contains(&"Inno Setup")
        {
            return InstallerType::InnoSetup;
        }
        if file_name == "uninstall.exe"
            || file_name == "uninst.exe"
            || markers.contains(&"NullsoftInst")
        {
            return InstallerType::Nsis;
        }
        if (file_name == "update.exe" && text.contains("--uninstall"))
            || program_text.contains("squirrel")
            || markers.contains(&"Squirrel")
            || markers.contains(&"Velopack")
        {
            return InstallerType::Squirrel;
        }
        if publisher_text.contains("installshield")
            || program_text.contains("installshield")
            || markers.contains(&"InstallShield")
            || markers.contains(&"ISSetup")
        {
            return InstallerType::InstallShield;
        }
        if markers.contains(&"WixBundle") || markers.contains(&"Burn") {
            return InstallerType::Burn;
        }
        InstallerType::Unknown
    }

    fn update_quiet(&self, app: &mut AppEntry) {
        if app.installer_type == InstallerType::AppX {
            app.quiet_support = QuietSupport::Supported;
            return;
        }
        if app.installer_type == InstallerType::Steam {
            app.quiet_support = QuietSupport::Unsupported;
            return;
        }
        if app
            .quiet_uninstall_string
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            app.quiet_support = QuietSupport::Supported;
            return;
        }

        let Some(raw) = app.uninstall_string.clone() else {
            return;
        };
        let parsed = parse_command(&raw, self.fs.as_ref());
        let quiet = match app.installer_type {
            InstallerType::Msi => synthesize_msi(&parsed),
            InstallerType::InnoSetup => append_arguments(
                &parsed,
                &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"],
            ),
            InstallerType::Nsis => append_nsis_switch(&parsed),
            InstallerType::InstallShield => {
                app.quiet_support = QuietSupport::Uncertain;
                append_raw_arguments(&parsed, &["/s", "/v\"/qn /norestart\""])
            }
            InstallerType::Squirrel => {
                let mut spec = CommandSpec::from_parsed(&parsed);
                if !spec
                    .arguments
                    .iter()
                    .any(|argument| argument.as_str() == "--uninstall")
                {
                    spec.arguments
                        .push(CommandArgument::Quoted("--uninstall".to_string()));
                }
                if !spec
                    .arguments
                    .iter()
                    .any(|argument| argument.as_str() == "-s")
                {
                    spec.arguments
                        .push(CommandArgument::Quoted("-s".to_string()));
                }
                Some(spec.command_line())
            }
            InstallerType::Burn => {
                append_arguments(&parsed, &["/uninstall", "/quiet", "/norestart"])
            }
            InstallerType::Winget => app.id.strip_prefix("winget:").map(|id| {
                format!("winget uninstall --id {id} --silent --accept-source-agreements")
            }),
            InstallerType::Scoop => app
                .id
                .strip_prefix("scoop:")
                .map(|name| format!("scoop uninstall {name}")),
            InstallerType::Chocolatey => app
                .id
                .strip_prefix("choco:")
                .map(|id| format!("choco uninstall {id} -y --no-progress")),
            InstallerType::AppX
            | InstallerType::Steam
            | InstallerType::Portable
            | InstallerType::Unknown => None,
        };

        if let Some(quiet) = quiet {
            app.quiet_uninstall_string = Some(quiet);
            if app.quiet_support != QuietSupport::Uncertain {
                app.quiet_support = QuietSupport::Supported;
            }
        }
    }

    fn commands(&self, app: &AppEntry) -> Vec<ParsedCommand> {
        app.uninstall_string
            .iter()
            .chain(app.quiet_uninstall_string.iter())
            .map(|raw| parse_command(raw, self.fs.as_ref()))
            .filter(|command| command.program_exists)
            .collect()
    }

    fn pe_markers(&self, commands: &[ParsedCommand]) -> Vec<&'static str> {
        let mut seen = Vec::new();
        for command in commands {
            if let Ok(bytes) = self.fs.read_prefix(&command.program, PE_SCAN_LIMIT) {
                for marker in PE_MARKERS {
                    if !seen.contains(marker)
                        && (contains_ascii(&bytes, marker) || contains_utf16le(&bytes, marker))
                    {
                        seen.push(*marker);
                    }
                }
            }
        }
        seen
    }
}

fn contains_ascii(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn contains_utf16le(haystack: &[u8], needle: &str) -> bool {
    let encoded = needle
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    haystack
        .windows(encoded.len())
        .any(|window| window == encoded)
}

fn contains_msi_guid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    while let Some(offset) = text[index..].find('{') {
        let start = index + offset;
        if let Some(end) = text[start..].find('}') {
            let candidate = &text[start + 1..start + end];
            if candidate.len() == 36
                && candidate
                    .chars()
                    .all(|character| character.is_ascii_hexdigit() || character == '-')
            {
                return true;
            }
            index = start + end + 1;
        } else {
            break;
        }
    }
    let _ = bytes;
    false
}

fn is_inno_uninstaller(file_name: &str) -> bool {
    let Some(rest) = file_name.strip_prefix("unins") else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".exe") else {
        return false;
    };
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

fn append_arguments(parsed: &ParsedCommand, arguments: &[&str]) -> Option<String> {
    let mut spec = CommandSpec::from_parsed(parsed);
    for argument in arguments {
        spec.arguments
            .push(CommandArgument::Quoted((*argument).to_string()));
    }
    Some(spec.command_line())
}

fn append_raw_arguments(parsed: &ParsedCommand, arguments: &[&str]) -> Option<String> {
    let mut spec = CommandSpec::from_parsed(parsed);
    for argument in arguments {
        spec.arguments
            .push(CommandArgument::Raw((*argument).to_string()));
    }
    Some(spec.command_line())
}

fn append_nsis_switch(parsed: &ParsedCommand) -> Option<String> {
    let mut spec = CommandSpec::from_parsed(parsed);
    if spec
        .arguments
        .iter()
        .any(|argument| argument.as_str().eq_ignore_ascii_case("/S"))
    {
        return Some(spec.command_line());
    }
    let switch = CommandArgument::Quoted("/S".to_string());
    if matches!(spec.arguments.last(), Some(CommandArgument::Raw(value)) if value.starts_with("_?="))
    {
        let last = spec.arguments.len() - 1;
        spec.arguments.insert(last, switch);
    } else {
        spec.arguments.push(switch);
    }
    Some(spec.command_line())
}

fn synthesize_msi(parsed: &ParsedCommand) -> Option<String> {
    if let Some(code) = extract_guid(&parsed.arguments.join(" ")) {
        return Some(format!("msiexec.exe /x {code} /qn /norestart"));
    }
    append_arguments(parsed, &["/qn", "/norestart"])
}

fn extract_guid(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let end = text[start..].find('}')? + start;
    let candidate = &text[start..=end];
    let inner = &candidate[1..candidate.len() - 1];
    (inner.len() == 36
        && inner
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-'))
    .then(|| candidate.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::InMemoryFileSystem;

    fn app(id: &str, source: AppSource, uninstall: &str) -> AppEntry {
        let mut app = AppEntry::new(id, "Demo", source);
        app.uninstall_string = Some(uninstall.to_string());
        app
    }

    fn heuristics() -> InstallerHeuristics {
        InstallerHeuristics::new(Arc::new(
            InMemoryFileSystem::new()
                .with_file(
                    r"C:\Program Files\Demo\unins000.exe",
                    b"MZ....Inno Setup".to_vec(),
                )
                .with_file(
                    r"C:\Program Files\Demo\uninstall.exe",
                    b"MZ....NullsoftInst".to_vec(),
                ),
        ))
    }

    #[test]
    fn classifies_msi_and_builds_canonical_quiet_command() {
        let mut entry = app(
            "reg:1",
            AppSource::Registry,
            r"msiexec.exe /I{11111111-2222-3333-4444-555555555555}",
        );
        heuristics().apply(&mut entry);
        assert_eq!(entry.installer_type, InstallerType::Msi);
        assert_eq!(
            entry.quiet_uninstall_string.as_deref(),
            Some("msiexec.exe /x {11111111-2222-3333-4444-555555555555} /qn /norestart")
        );
        assert_eq!(entry.quiet_support, QuietSupport::Supported);
    }

    #[test]
    fn classifies_inno_from_filename_and_pe_marker() {
        let mut entry = app(
            "reg:2",
            AppSource::Registry,
            r#""C:\Program Files\Demo\unins000.exe" /SILENT"#,
        );
        heuristics().apply(&mut entry);
        assert_eq!(entry.installer_type, InstallerType::InnoSetup);
        assert!(entry
            .quiet_uninstall_string
            .as_deref()
            .unwrap()
            .contains("/VERYSILENT"));
    }

    #[test]
    fn classifies_nsis_and_keeps_raw_suffix_last() {
        let mut entry = app(
            "reg:3",
            AppSource::Registry,
            r#""C:\Program Files\Demo\uninstall.exe" _?=C:\Program Files\Demo"#,
        );
        heuristics().apply(&mut entry);
        assert_eq!(entry.installer_type, InstallerType::Nsis);
        let quiet = entry.quiet_uninstall_string.unwrap();
        assert!(quiet.ends_with("_?=C:\\Program Files\\Demo"));
        assert!(quiet.contains("/S "));
    }

    #[test]
    fn classifies_installshield_as_uncertain() {
        let mut entry = app(
            "reg:4",
            AppSource::Registry,
            r"C:\Program Files\Demo\setup.exe",
        );
        entry.publisher = Some("InstallShield Software".to_string());
        heuristics().apply(&mut entry);
        assert_eq!(entry.installer_type, InstallerType::InstallShield);
        assert_eq!(entry.quiet_support, QuietSupport::Uncertain);
        assert!(entry
            .quiet_uninstall_string
            .as_deref()
            .unwrap()
            .contains("/v\"/qn /norestart\""));
    }

    #[test]
    fn appx_and_steam_quiet_support() {
        let mut appx = AppEntry::new("appx:x", "App", AppSource::AppX);
        heuristics().apply(&mut appx);
        assert_eq!(appx.installer_type, InstallerType::AppX);
        assert_eq!(appx.quiet_support, QuietSupport::Supported);
        assert!(appx.quiet_uninstall_string.is_none());

        let mut steam = AppEntry::new("steam:1", "Game", AppSource::Steam);
        heuristics().apply(&mut steam);
        assert_eq!(steam.installer_type, InstallerType::Steam);
        assert_eq!(steam.quiet_support, QuietSupport::Unsupported);
    }

    #[test]
    fn preserves_existing_quiet_command() {
        let mut entry = app(
            "reg:5",
            AppSource::Registry,
            r"C:\Program Files\Demo\unins000.exe",
        );
        entry.quiet_uninstall_string = Some(r#""C:\Program Files\Demo\unins000.exe" /S"#.into());
        entry.quiet_support = QuietSupport::Unknown;
        heuristics().apply(&mut entry);
        assert_eq!(entry.installer_type, InstallerType::InnoSetup);
        assert_eq!(
            entry.quiet_uninstall_string.as_deref(),
            Some(r#""C:\Program Files\Demo\unins000.exe" /S"#)
        );
        assert_eq!(entry.quiet_support, QuietSupport::Supported);
    }

    #[test]
    fn winget_and_chocolatey_synthesize_commands() {
        let h = InstallerHeuristics::new(Arc::new(InMemoryFileSystem::new()));
        let mut winget = AppEntry::new("winget:Git.Git", "Git", AppSource::Winget);
        winget.uninstall_string = Some("winget uninstall Git.Git".into());
        h.apply(&mut winget);
        assert_eq!(
            winget.quiet_uninstall_string.as_deref(),
            Some("winget uninstall --id Git.Git --silent --accept-source-agreements")
        );

        let mut choco = AppEntry::new("choco:git", "Git", AppSource::Chocolatey);
        choco.uninstall_string = Some("choco uninstall git".into());
        h.apply(&mut choco);
        assert_eq!(
            choco.quiet_uninstall_string.as_deref(),
            Some("choco uninstall git -y --no-progress")
        );
    }
}
