//! Validation and command synthesis for package-manager identifiers.
//!
//! Winget, Scoop and Chocolatey package IDs are derived from folder names and
//! package manifests, which a local attacker can shape. Because an ID is
//! interpolated into a command line, it is restricted to a conservative
//! character set here and quoted at every use.

/// Longest identifier we accept; real IDs are far shorter.
const MAX_PACKAGE_ID_LEN: usize = 128;

/// Whether `id` is safe to interpolate into a package-manager command.
///
/// Accepts exactly the characters real IDs use: ASCII alphanumerics plus `.`,
/// `-`, `_` and `+`, with at least one alphanumeric so that `""`, `".."` and
/// `"---"` are rejected. Quotes, whitespace, control characters and shell
/// metacharacters never pass.
pub fn is_safe_package_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_PACKAGE_ID_LEN
        && id
            .chars()
            .any(|character| character.is_ascii_alphanumeric())
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | '+')
        })
}

/// A quoted `winget uninstall` command, or `None` for an unsafe ID.
pub fn winget_uninstall_command(id: &str) -> Option<String> {
    is_safe_package_id(id)
        .then(|| format!("winget uninstall --id \"{id}\" --silent --accept-source-agreements"))
}

/// A quoted `scoop uninstall` command, or `None` for an unsafe name.
pub fn scoop_uninstall_command(name: &str) -> Option<String> {
    is_safe_package_id(name).then(|| format!("scoop uninstall \"{name}\""))
}

/// A quoted `choco uninstall` command, or `None` for an unsafe ID.
pub fn choco_uninstall_command(id: &str) -> Option<String> {
    is_safe_package_id(id).then(|| format!("choco uninstall \"{id}\" -y --no-progress"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::tokenize_windows;

    #[test]
    fn accepts_real_package_ids() {
        for id in [
            "Microsoft.VisualStudioCode",
            "7zip.7zip",
            "google.chrome",
            "vscode",
            "nodejs-lts",
            "python3",
            "foo_bar",
            "Notepad++.Notepad++",
        ] {
            assert!(is_safe_package_id(id), "rejected {id:?}");
        }
    }

    #[test]
    fn rejects_ids_that_carry_command_metacharacters() {
        for id in [
            "demo\" & calc & \"",
            "demo' & calc",
            "demo; calc",
            "demo | calc",
            "demo & calc",
            "demo$(calc)",
            "demo`calc`",
            "demo%PATH%",
            "demo^&calc",
            "demo<calc>",
            "demo(calc)",
            "demo\nNUL",
            "demo id",
            "demo/id",
            "demo\\id",
            "",
            "..",
            "---",
        ] {
            assert!(!is_safe_package_id(id), "accepted {id:?}");
        }
    }

    #[test]
    fn rejects_overlong_ids() {
        assert!(!is_safe_package_id(&"a".repeat(MAX_PACKAGE_ID_LEN + 1)));
        assert!(is_safe_package_id(&"a".repeat(MAX_PACKAGE_ID_LEN)));
    }

    #[test]
    fn uninstall_commands_quote_the_id() {
        assert_eq!(
            winget_uninstall_command("Demo.App").as_deref(),
            Some("winget uninstall --id \"Demo.App\" --silent --accept-source-agreements")
        );
        assert_eq!(
            scoop_uninstall_command("demo").as_deref(),
            Some("scoop uninstall \"demo\"")
        );
        assert_eq!(
            choco_uninstall_command("demo.app").as_deref(),
            Some("choco uninstall \"demo.app\" -y --no-progress")
        );
    }

    #[test]
    fn hostile_ids_never_become_commands() {
        let hostile = "demo\" & calc & \"";
        assert!(winget_uninstall_command(hostile).is_none());
        assert!(scoop_uninstall_command(hostile).is_none());
        assert!(choco_uninstall_command(hostile).is_none());
    }

    #[test]
    fn quoted_commands_round_trip_through_the_tokenizer() {
        let command = winget_uninstall_command("Demo.App").expect("command");
        assert_eq!(
            tokenize_windows(&command),
            [
                "winget",
                "uninstall",
                "--id",
                "Demo.App",
                "--silent",
                "--accept-source-agreements",
            ]
        );
    }
}
