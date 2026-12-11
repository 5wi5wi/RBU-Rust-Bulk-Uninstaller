//! Process-level checks for the documented command-line contract.
//!
//! These tests only exercise paths that fail before touching the host: usage
//! errors, argument validation, and help/version output. Nothing here scans,
//! uninstalls, or writes to the live OS.

use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rbu"))
        .args(args)
        .output()
        .expect("rbu binary should start")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

#[test]
fn version_and_help_succeed() {
    let version = run(&["--version"]);
    assert_eq!(code(&version), 0);
    let stdout = String::from_utf8_lossy(&version.stdout);
    assert!(
        stdout.contains("rbu"),
        "unexpected version output: {stdout}"
    );

    let help = run(&["--help"]);
    assert_eq!(code(&help), 0);
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage"));
}

#[test]
fn missing_subcommand_is_a_usage_error() {
    let output = run(&[]);
    assert_eq!(code(&output), 2);
    assert!(output.stdout.is_empty(), "--help text belongs on stderr");
    assert!(!output.stderr.is_empty());
}

#[test]
fn unknown_subcommand_is_a_usage_error() {
    let output = run(&["definitely-not-a-command"]);
    assert_eq!(code(&output), 2);
    assert!(output.stdout.is_empty());
}

#[test]
fn invalid_export_extension_exits_with_usage_status() {
    // Validation happens before discovery, so this never writes a file.
    let output = run(&["export", "inventory.txt"]);
    assert_eq!(code(&output), 2);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("must end in .json or .csv"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
}

#[test]
fn required_positional_arguments_are_enforced() {
    for args in [
        vec!["uninstall"],
        vec!["uninstall", "--json"],
        vec!["startup", "disable"],
        vec!["scan-junk"],
    ] {
        let output = run(&args);
        assert_eq!(code(&output), 2, "{args:?} should be a usage error");
        assert!(output.stdout.is_empty(), "{args:?} polluted stdout");
    }
}
