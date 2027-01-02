//! User-configured pre/post uninstall hooks.
//!
//! Commands are tokenized directly into argv; no shell is ever invoked.
//! Hook definitions are local settings, never part of `.rbul` presets.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::command::{parse_command, CommandArgument, CommandSpec};
use crate::model::AppEntry;
use crate::ports::FileSystem;
use crate::{CancelSignal, CancellationToken, ProcessLauncher, ProcessOutcome};

/// Local settings for the two optional hook phases.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookConfig {
    #[serde(default)]
    pub pre_uninstall: Option<String>,
    #[serde(default)]
    pub post_uninstall: Option<String>,
}

impl HookConfig {
    pub fn command_for(&self, phase: HookPhase) -> Option<&str> {
        match phase {
            HookPhase::Pre => self.pre_uninstall.as_deref(),
            HookPhase::Post => self.post_uninstall.as_deref(),
        }
        .map(str::trim)
        .filter(|command| !command.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.pre_uninstall
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
            && self
                .post_uninstall
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookPhase {
    Pre,
    Post,
}

impl HookPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pre => "pre",
            Self::Post => "post",
        }
    }
}

impl std::fmt::Display for HookPhase {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookOutcome {
    pub phase: HookPhase,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub message: Option<String>,
}

impl HookOutcome {
    pub fn succeeded(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }

    pub fn failed(&self) -> bool {
        !self.succeeded()
    }
}

/// Validate and tokenize one hook command. Blank/absent input is allowed.
///
/// `parse_command` performs the same argv parsing the uninstaller runner uses;
/// no shell or interpolation is involved. Bare program names are allowed so
/// Windows can resolve them from PATH/System32 (for example `powershell.exe`).
pub fn validate_hook(
    raw: Option<&str>,
    fs: &dyn FileSystem,
) -> Result<Option<CommandSpec>, String> {
    let Some(command) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if command.contains('\0') || command.contains('\r') || command.contains('\n') {
        return Err("hook command must be a single line without control characters".into());
    }
    if crate::command::has_unclosed_quote(command) {
        return Err("unclosed quote in hook command".into());
    }
    let mut parsed = parse_command(command, fs);
    if parsed.program.as_os_str().is_empty() {
        return Err("hook command has no executable program".into());
    }
    let native = crate::command::resolve_native_program(&parsed.program, fs)?;
    if native != parsed.program {
        parsed.program_exists = fs.exists(&native) && !fs.is_dir(&native);
        parsed.program = native;
    }
    if !parsed.program_exists
        && parsed.program.components().count() > 1
        && !parsed.program.is_relative()
    {
        return Err(format!(
            "hook program was not found: {}",
            parsed.program.display()
        ));
    }
    let spec = CommandSpec::from_parsed(&parsed);
    if has_untrusted_placeholder(&spec) && evaluates_shell_code(&spec) {
        return Err(
            "hook shell/command evaluation cannot interpolate {app_id} or {app_name}; use RBU_APP_ID / RBU_APP_NAME environment variables instead"
                .into(),
        );
    }
    Ok(Some(spec))
}

fn has_untrusted_placeholder(spec: &CommandSpec) -> bool {
    spec.arguments.iter().any(|argument| {
        let text = argument.as_str();
        text.contains("{app_id}") || text.contains("{app_name}")
    })
}

fn evaluates_shell_code(spec: &CommandSpec) -> bool {
    let stem = spec
        .program
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(stem.as_str(), "cmd" | "mshta" | "wscript" | "cscript") {
        return true;
    }
    if matches!(stem.as_str(), "powershell" | "pwsh") {
        // `-File script.ps1 {app_id}` passes arguments literally to the script,
        // whereas `-Command` / `-c` (or default positional script text without
        // `-File`) evaluates arguments as PowerShell source code.
        let mut uses_file = false;
        for arg in &spec.arguments {
            let lower = arg.as_str().trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "-c" | "/c" | "-command" | "/command" | "-encodedcommand" | "-enc"
            ) {
                return true;
            }
            if matches!(lower.as_str(), "-file" | "/file" | "-f") {
                uses_file = true;
            }
        }
        return !uses_file;
    }
    false
}

fn sanitize_placeholder_value(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '\0' | '\r' | '\n'))
        .collect()
}

/// Single-pass placeholder substitution so untrusted values in `{app_id}`
/// cannot trigger secondary expansion of `{app_name}` or `{phase}`.
fn substitute_placeholders(value: &str, app: &AppEntry, phase: HookPhase) -> String {
    let app_id = sanitize_placeholder_value(&app.id);
    let app_name = sanitize_placeholder_value(&app.display_name);
    let phase_str = phase.as_str();
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(pos) = rest.find('{') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if let Some(tail) = after.strip_prefix("{app_id}") {
            out.push_str(&app_id);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{app_name}") {
            out.push_str(&app_name);
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{phase}") {
            out.push_str(phase_str);
            rest = tail;
        } else {
            out.push('{');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

pub fn resolve_placeholders(spec: &CommandSpec, app: &AppEntry, phase: HookPhase) -> CommandSpec {
    let mut resolved = spec.clone();
    resolved.arguments = resolved
        .arguments
        .into_iter()
        .map(|argument| match argument {
            CommandArgument::Quoted(value) => {
                CommandArgument::Quoted(substitute_placeholders(&value, app, phase))
            }
            CommandArgument::Raw(value) => {
                let substituted = substitute_placeholders(&value, app, phase);
                if substituted != value {
                    CommandArgument::Quoted(substituted)
                } else {
                    CommandArgument::Raw(value)
                }
            }
        })
        .collect();
    resolved
}

/// Run one validated hook with RBU environment variables and literal
/// placeholder substitution. The process is waited on only up to `timeout`.
pub fn run_hook(
    launcher: &dyn ProcessLauncher,
    spec: &CommandSpec,
    app: &AppEntry,
    phase: HookPhase,
    timeout: Duration,
) -> Result<HookOutcome, String> {
    let cancel = CancellationToken::new();
    run_hook_cancellable(launcher, spec, app, phase, timeout, &cancel, &|| {})
}

fn sanitize_hook_env(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if matches!(ch, '\r' | '\n' | '\0') {
                ' '
            } else {
                ch
            }
        })
        .collect()
}

#[cfg(test)]
#[test]
fn r27_sanitize_hook_env_strips_newlines_and_nuls() {
    assert_eq!(sanitize_hook_env("App\r\nLine2\0End"), "App  Line2 End");
}

/// Like [`run_hook`], while polling `cancel` and `poll` between short waits.
/// Abort and Terminate Hung both terminate the hook's job object immediately,
/// so the queue never waits for the hook timeout.
pub fn run_hook_cancellable(
    launcher: &dyn ProcessLauncher,
    spec: &CommandSpec,
    app: &AppEntry,
    phase: HookPhase,
    timeout: Duration,
    cancel: &CancellationToken,
    poll: &dyn Fn(),
) -> Result<HookOutcome, String> {
    let mut command = resolve_placeholders(spec, app, phase);
    let mut env: BTreeMap<String, String> = command.env.clone();
    env.insert("RBU_APP_ID".into(), sanitize_hook_env(&app.id));
    env.insert("RBU_APP_NAME".into(), sanitize_hook_env(&app.display_name));
    env.insert("RBU_PHASE".into(), phase.as_str().into());
    command.env = env;

    poll();
    match cancel.signal() {
        CancelSignal::Aborted => return Err("hook aborted by user".into()),
        CancelSignal::Terminated => return Err("hook terminated by user".into()),
        CancelSignal::None => {}
    }
    let mut process = launcher
        .launch(&command)
        .map_err(|error| format!("hook launch failed: {error}"))?;
    let started = Instant::now();
    loop {
        poll();
        match cancel.signal() {
            CancelSignal::Aborted => {
                let _ = process.terminate();
                return Err("hook aborted by user".into());
            }
            CancelSignal::Terminated => {
                let _ = process.terminate();
                return Err("hook terminated by user".into());
            }
            CancelSignal::None => {}
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        let slice = remaining.min(Duration::from_millis(50));
        match process
            .wait(slice)
            .map_err(|error| format!("hook wait failed: {error}"))?
        {
            ProcessOutcome::Exited(0) => {
                poll();
                if cancel.is_aborted() {
                    return Err("hook aborted by user".into());
                }
                return Ok(HookOutcome {
                    phase,
                    exit_code: Some(0),
                    timed_out: false,
                    message: None,
                });
            }
            ProcessOutcome::Exited(code) => {
                poll();
                if cancel.is_aborted() {
                    return Err("hook aborted by user".into());
                }
                return Ok(HookOutcome {
                    phase,
                    exit_code: Some(code),
                    timed_out: false,
                    message: Some(format!("hook exited with code {code}")),
                });
            }
            ProcessOutcome::TimedOut if started.elapsed() >= timeout || remaining.is_zero() => {
                let terminate_error = process.terminate().err();
                let message = match terminate_error {
                    Some(error) => format!("hook timed out; termination failed: {error}"),
                    None => "hook timed out".into(),
                };
                return Ok(HookOutcome {
                    phase,
                    exit_code: None,
                    timed_out: true,
                    message: Some(message),
                });
            }
            ProcessOutcome::TimedOut => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use crate::ports::RealFileSystem;
    use crate::test_support::InMemoryFileSystem;
    use crate::{ProcessOutcome, RunnerError, RunningProcess};
    use std::sync::{Arc, Mutex};

    struct MockProcess {
        outcome: ProcessOutcome,
        terminated: Arc<Mutex<bool>>,
    }

    impl RunningProcess for MockProcess {
        fn id(&self) -> u32 {
            42
        }

        fn wait(&mut self, _timeout: Duration) -> Result<ProcessOutcome, RunnerError> {
            Ok(self.outcome)
        }

        fn terminate(&mut self) -> Result<(), RunnerError> {
            *self.terminated.lock().unwrap() = true;
            Ok(())
        }
    }

    struct MockLauncher {
        outcome: ProcessOutcome,
        captured: Arc<Mutex<Vec<CommandSpec>>>,
        terminated: Arc<Mutex<bool>>,
    }

    impl ProcessLauncher for MockLauncher {
        fn launch(&self, command: &CommandSpec) -> Result<Box<dyn RunningProcess>, RunnerError> {
            self.captured.lock().unwrap().push(command.clone());
            Ok(Box::new(MockProcess {
                outcome: self.outcome,
                terminated: self.terminated.clone(),
            }))
        }
    }

    fn app() -> AppEntry {
        let mut app = AppEntry::new("app-1", "Example App", AppSource::Registry);
        app.publisher = Some("Example Corp".into());
        app
    }

    #[test]
    fn validate_hook_accepts_blank_and_rejects_multiline() {
        let fs = RealFileSystem;
        assert_eq!(validate_hook(None, &fs), Ok(None));
        assert_eq!(validate_hook(Some("   "), &fs), Ok(None));
        assert!(validate_hook(Some("powershell.exe -File a.ps1\ncalc.exe"), &fs).is_err());
        let spec = validate_hook(Some(r#""C:\Windows\System32\cmd.exe" /C exit 0"#), &fs)
            .unwrap()
            .unwrap();
        assert!(spec.program.ends_with("cmd.exe"));
        assert!(!spec.arguments.is_empty());
    }

    #[test]
    fn validate_hook_rejects_unclosed_quotes_and_accepts_quoted_paths() {
        let fs = InMemoryFileSystem::new().with_file(r"C:\Program Files\tool.exe", b"MZ");
        for invalid in [r#""foo"#, r#"'foo"#, r#"""#, r#"C:\tools\hook.exe "arg"#] {
            assert_eq!(
                validate_hook(Some(invalid), &fs),
                Err("unclosed quote in hook command".into()),
                "{invalid:?} must be rejected"
            );
        }

        let spec = validate_hook(Some(r#""C:\Program Files\tool.exe" --flag"#), &fs)
            .unwrap()
            .unwrap();
        assert_eq!(
            spec.program,
            std::path::PathBuf::from(r"C:\Program Files\tool.exe")
        );
        assert_eq!(
            spec.arguments,
            vec![CommandArgument::Quoted("--flag".into())]
        );
    }

    #[test]
    fn run_hook_injects_env_and_substitutes_placeholders_literally() {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let launcher = MockLauncher {
            outcome: ProcessOutcome::Exited(0),
            captured: captured.clone(),
            terminated: Arc::new(Mutex::new(false)),
        };
        let mut spec = validate_hook(
            Some(r#""powershell.exe" -File C:\hooks\run.ps1 {app_id}"#),
            &RealFileSystem,
        )
        .unwrap()
        .unwrap();
        spec.arguments
            .push(CommandArgument::Quoted("{phase}".into()));
        let outcome = run_hook(
            &launcher,
            &spec,
            &app(),
            HookPhase::Pre,
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(outcome.succeeded());
        let captured = captured.lock().unwrap();
        assert_eq!(captured.len(), 1);
        let command = &captured[0];
        assert_eq!(
            command.env.get("RBU_APP_ID").map(String::as_str),
            Some("app-1")
        );
        assert_eq!(
            command.env.get("RBU_APP_NAME").map(String::as_str),
            Some("Example App")
        );
        assert_eq!(
            command.env.get("RBU_PHASE").map(String::as_str),
            Some("pre")
        );
        let args: Vec<&str> = command
            .arguments
            .iter()
            .map(CommandArgument::as_str)
            .collect();
        assert!(args.contains(&"app-1"));
        assert!(args.contains(&"pre"));
    }

    #[test]
    fn nonzero_and_timeout_outcomes_report_failure_and_timeout_terminates() {
        let launcher = MockLauncher {
            outcome: ProcessOutcome::Exited(3),
            captured: Arc::new(Mutex::new(Vec::new())),
            terminated: Arc::new(Mutex::new(false)),
        };
        let spec = validate_hook(Some("powershell.exe -File a.ps1"), &RealFileSystem)
            .unwrap()
            .unwrap();
        let outcome = run_hook(
            &launcher,
            &spec,
            &app(),
            HookPhase::Post,
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(outcome.failed());
        assert_eq!(outcome.exit_code, Some(3));

        let terminated = Arc::new(Mutex::new(false));
        let launcher = MockLauncher {
            outcome: ProcessOutcome::TimedOut,
            captured: Arc::new(Mutex::new(Vec::new())),
            terminated: terminated.clone(),
        };
        let outcome = run_hook(
            &launcher,
            &spec,
            &app(),
            HookPhase::Post,
            Duration::from_millis(5),
        )
        .unwrap();
        assert!(outcome.timed_out);
        assert!(outcome.failed());
        assert!(*terminated.lock().unwrap());
    }

    #[test]
    fn cancelled_hook_terminates_process_without_waiting_for_timeout() {
        let terminated = Arc::new(Mutex::new(false));
        let captured = Arc::new(Mutex::new(Vec::new()));
        let launcher = MockLauncher {
            outcome: ProcessOutcome::TimedOut,
            captured: captured.clone(),
            terminated: terminated.clone(),
        };
        let spec = validate_hook(Some("powershell.exe -File a.ps1"), &RealFileSystem)
            .unwrap()
            .unwrap();
        let abort = CancellationToken::new();
        abort.abort();
        let error = run_hook_cancellable(
            &launcher,
            &spec,
            &app(),
            HookPhase::Pre,
            Duration::from_secs(60),
            &abort,
            &|| {},
        )
        .unwrap_err();
        assert_eq!(error, "hook aborted by user");
        assert!(captured.lock().unwrap().is_empty());
        assert!(!*terminated.lock().unwrap());

        let abort = CancellationToken::new();
        let polls = std::sync::atomic::AtomicUsize::new(0);
        let error = run_hook_cancellable(
            &launcher,
            &spec,
            &app(),
            HookPhase::Pre,
            Duration::from_secs(60),
            &abort,
            &|| {
                if polls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    abort.abort();
                }
            },
        )
        .unwrap_err();
        assert_eq!(error, "hook aborted by user");
        assert_eq!(captured.lock().unwrap().len(), 1);
        assert!(*terminated.lock().unwrap());

        *terminated.lock().unwrap() = false;
        captured.lock().unwrap().clear();
        let terminate = CancellationToken::new();
        let polls = std::sync::atomic::AtomicUsize::new(0);
        let error = run_hook_cancellable(
            &launcher,
            &spec,
            &app(),
            HookPhase::Pre,
            Duration::from_secs(60),
            &terminate,
            &|| {
                if polls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    terminate.request_terminate();
                }
            },
        )
        .unwrap_err();
        assert_eq!(error, "hook terminated by user");
        assert_eq!(captured.lock().unwrap().len(), 1);
        assert!(*terminated.lock().unwrap());
    }

    #[test]
    fn shell_eval_hooks_reject_untrusted_placeholders_and_substitution_is_single_pass() {
        let fs = RealFileSystem;
        assert!(validate_hook(
            Some(r#""C:\Windows\System32\cmd.exe" /C echo {app_name}"#),
            &fs,
        )
        .is_err());
        assert!(validate_hook(
            Some(r#"powershell.exe -Command "Write-Host {app_name}""#),
            &fs,
        )
        .is_err());

        let mut tricky = app();
        tricky.id = "{app_name}".into();
        tricky.display_name = "Bad\r\nName".into();
        let spec = validate_hook(
            Some(r#"powershell.exe -File C:\hooks\run.ps1 {app_id} {app_name}"#),
            &fs,
        )
        .unwrap()
        .unwrap();
        let resolved = resolve_placeholders(&spec, &tricky, HookPhase::Pre);
        let args: Vec<&str> = resolved
            .arguments
            .iter()
            .map(CommandArgument::as_str)
            .collect();
        assert!(
            args.contains(&"{app_name}"),
            "must not double-substitute: {args:?}"
        );
        assert!(
            args.contains(&"BadName"),
            "must strip control chars: {args:?}"
        );
    }
}
