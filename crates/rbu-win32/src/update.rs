//! Handing a verified update to Inno Setup, or swapping a portable copy.

use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rbu_core::ports::{ElevationError, ElevationService};
use rbu_core::update::InstallScope;

use crate::elevation::Win32Elevation;
use crate::error::Win32Error;
use crate::job::Win32Job;
use crate::process::spawn_detached;

pub use rbu_core::footprint::{
    is_update_temp_entry, UPDATE_APPLY_PREFIX as APPLY_PREFIX, UPDATE_TEMP_PREFIX as TEMP_PREFIX,
};

/// Prevent replacement while an installer or archive reader reopens the verified path.
#[derive(Debug)]
pub struct LockedPayload(Vec<std::fs::File>);

pub fn lock_payload(path: &Path, expected: &str) -> Result<LockedPayload, String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    if !path.is_absolute()
        || !crate::storage::is_local_disk_path(path)
        || !rbu_core::junk::is_lowercase_sha256_hex(expected)
    {
        return Err("Invalid update path or digest".into());
    }
    let mut handles = LockedPayload(Vec::new());
    for dir in path
        .ancestors()
        .skip(1)
        .filter(|dir| dir.parent().is_some())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let file = std::fs::OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(dir)
            .map_err(|e| format!("Cannot pin update directory {}: {e}", dir.display()))?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return Err("Unsafe update directory".into());
        }
        handles.0.push(file);
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .map_err(|e| format!("Cannot pin update file: {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err("Unsafe update file".into());
    }
    handles.0.push(file);
    if rbu_core::update::sha256_file(path).map_err(|e| e.to_string())? != expected {
        return Err("Update content changed. Download again.".into());
    }
    Ok(handles)
}

fn attestation_arguments(version: &str) -> Result<Vec<String>, String> {
    let repo = env!("CARGO_PKG_REPOSITORY")
        .strip_prefix("https://github.com/")
        .ok_or("Unknown release repository")?;
    if rbu_core::update::Version::parse(version).is_none_or(|v| v.to_string() != version) {
        return Err("Invalid release version".into());
    }
    Ok(vec![
        "--repo".into(),
        repo.into(),
        "--signer-workflow".into(),
        format!("{repo}/.github/workflows/release.yml"),
        "--source-ref".into(),
        format!("refs/tags/v{version}"),
        "--deny-self-hosted-runners".into(),
    ])
}

/// `RBU_REQUIRE_ATTESTATION=1` turns the opportunistic GitHub CLI check into a
/// hard requirement. Without it, a missing or unauthenticated CLI is skipped.
fn strict_attestation(value: Option<&str>) -> bool {
    value.is_some_and(|raw| {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn attestation_required() -> bool {
    strict_attestation(std::env::var("RBU_REQUIRE_ATTESTATION").ok().as_deref())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttestationOutcome {
    Verified,
    MissingCli,
    Unauthenticated,
    AuthCheckFailed,
}
impl AttestationOutcome {
    pub fn code(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::MissingCli => "skipped_missing_gh",
            Self::Unauthenticated => "skipped_unauthenticated",
            Self::AuthCheckFailed => "skipped_auth_check_failed",
        }
    }
}

fn attestation_unavailable(
    outcome: AttestationOutcome,
    reason: &str,
    strict: bool,
) -> Result<AttestationOutcome, String> {
    if strict {
        return Err(format!(
            "GitHub build attestation could not be verified ({reason}) and RBU_REQUIRE_ATTESTATION is enabled. Update refused."
        ));
    }
    let message = format!(
        "GitHub build attestation check skipped (not verified): {reason}. \
         The update still passed the pinned HTTPS release and SHA256SUMS.txt checks."
    );
    eprintln!("warning: {message}");
    tracing::warn!("{message}");
    Ok(outcome)
}

fn verify_attestation_with(
    verifier: &Path,
    payload: &Path,
    version: &str,
    strict: bool,
    mut run: impl FnMut(&Path, &[OsString]) -> std::io::Result<std::process::Output>,
) -> Result<AttestationOutcome, String> {
    if !verifier.is_file() {
        return attestation_unavailable(
            AttestationOutcome::MissingCli,
            &format!("GitHub CLI not found at {}", verifier.display()),
            strict,
        );
    }
    let auth_args = [
        OsString::from("auth"),
        OsString::from("status"),
        OsString::from("--hostname"),
        OsString::from("github.com"),
    ];
    match run(verifier, &auth_args) {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            let detail = String::from_utf8_lossy(&output.stderr);
            let detail = detail.trim();
            let reason = if detail.is_empty() {
                "GitHub CLI is not authenticated".to_owned()
            } else {
                format!("GitHub CLI is not authenticated: {detail}")
            };
            return attestation_unavailable(AttestationOutcome::Unauthenticated, &reason, strict);
        }
        Err(error) => {
            return attestation_unavailable(
                AttestationOutcome::AuthCheckFailed,
                &format!("could not check GitHub CLI authentication: {error}"),
                strict,
            );
        }
    }
    let mut args = vec![
        OsString::from("attestation"),
        OsString::from("verify"),
        payload.as_os_str().to_os_string(),
    ];
    args.extend(
        attestation_arguments(version)?
            .into_iter()
            .map(OsString::from),
    );
    match run(verifier, &args) {
        Ok(output) if output.status.success() => Ok(AttestationOutcome::Verified),
        Ok(output) => {
            let detail = String::from_utf8_lossy(&output.stderr);
            Err(format!(
                "GitHub build attestation verification failed: {}. Update refused.",
                detail.trim()
            ))
        }
        Err(error) => Err(format!(
            "GitHub CLI attestation verification could not run: {error}. Update refused."
        )),
    }
}

/// Maximum time one GitHub CLI provenance step may run before RBU kills it.
pub const ATTESTATION_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_VERIFIER_OUTPUT_BYTES: u64 = 64 * 1024;

#[derive(Debug)]
pub enum VerifyOriginError {
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for VerifyOriginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "Update verification was cancelled."),
            Self::Failed(message) => write!(f, "{message}"),
        }
    }
}

#[derive(Debug)]
enum BoundedCommandError {
    Cancelled,
    TimedOut,
    Io(std::io::Error),
}

fn read_bounded_pipe(
    reader: Option<impl std::io::Read + Send + 'static>,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(reader) = reader {
            let _ = reader.take(MAX_VERIFIER_OUTPUT_BYTES).read_to_end(&mut buf);
        }
        buf
    })
}

fn run_command_bounded(
    program: &Path,
    args: &[OsString],
    current_dir: Option<&Path>,
    envs: &[(&str, &str)],
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<std::process::Output, BoundedCommandError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(BoundedCommandError::Cancelled);
    }
    let job = Win32Job::create()
        .map_err(|error| BoundedCommandError::Io(std::io::Error::other(error.to_string())))?;
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if let Some(dir) = current_dir {
        command.current_dir(dir);
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    let mut child = command.spawn().map_err(BoundedCommandError::Io)?;
    let raw_handle = windows::Win32::Foundation::HANDLE(child.as_raw_handle());
    if let Err(error) = job.assign(raw_handle) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(BoundedCommandError::Io(std::io::Error::other(
            error.to_string(),
        )));
    }
    let stdout_thread = read_bounded_pipe(child.stdout.take());
    let stderr_thread = read_bounded_pipe(child.stderr.take());
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = job.terminate(1);
            let _ = child.kill();
            let _ = child.wait();
            drop(job);
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            return Err(BoundedCommandError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = stdout_thread.join().unwrap_or_default();
                let stderr = stderr_thread.join().unwrap_or_default();
                return Ok(std::process::Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = job.terminate(1);
                    let _ = child.kill();
                    let _ = child.wait();
                    drop(job);
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(BoundedCommandError::TimedOut);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = job.terminate(1);
                let _ = child.kill();
                let _ = child.wait();
                drop(job);
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(BoundedCommandError::Io(error));
            }
        }
    }
}

/// Verify provenance independently of the checksum file. Never resolve a
/// verifier via PATH or the download folder.
pub fn verify_origin(
    path: &Path,
    plan: &rbu_core::update::UpdatePlan,
    expected: &str,
) -> Result<(LockedPayload, AttestationOutcome), String> {
    let never = AtomicBool::new(false);
    verify_origin_cancellable(path, plan, expected, &never).map_err(|error| error.to_string())
}

/// Same as [`verify_origin`], while polling `cancel` and enforcing a bounded
/// per-step deadline with Job Object termination for `gh.exe`.
pub fn verify_origin_cancellable(
    path: &Path,
    plan: &rbu_core::update::UpdatePlan,
    expected: &str,
    cancel: &AtomicBool,
) -> Result<(LockedPayload, AttestationOutcome), VerifyOriginError> {
    use rbu_core::update::{select_assets, Arch};
    if cancel.load(Ordering::Relaxed) {
        return Err(VerifyOriginError::Cancelled);
    }
    if plan.arch != Arch::detect().map_err(|e| VerifyOriginError::Failed(e.to_string()))?
        || path.file_name() != Some(std::ffi::OsStr::new(&plan.download.name))
        || select_assets(
            &[plan.download.clone(), plan.checksums.clone()],
            &plan.version,
            plan.arch,
            plan.kind,
        )
        .as_ref()
        .ok()
            != Some(plan)
    {
        return Err(VerifyOriginError::Failed(
            "Update does not match this repository, version, architecture or asset".into(),
        ));
    }
    let locked = lock_payload(path, expected).map_err(VerifyOriginError::Failed)?;
    let folder =
        crate::known_folders::known_folder_path(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles)
            .map_err(|e| VerifyOriginError::Failed(e.to_string()))?;
    let verifier_dir = folder.join("GitHub CLI");
    let verifier = verifier_dir.join("gh.exe");
    let cancelled = AtomicBool::new(false);
    let envs = [
        ("GH_HOST", "github.com"),
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
    ];
    let result = verify_attestation_with(
        &verifier,
        path,
        &plan.version,
        attestation_required(),
        |verifier, args| match run_command_bounded(
            verifier,
            args,
            Some(&verifier_dir),
            &envs,
            ATTESTATION_TIMEOUT,
            cancel,
        ) {
            Ok(output) => Ok(output),
            Err(BoundedCommandError::Cancelled) => {
                cancelled.store(true, Ordering::Relaxed);
                Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "cancelled",
                ))
            }
            Err(BoundedCommandError::TimedOut) => Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!(
                    "GitHub CLI attestation check timed out after {} seconds",
                    ATTESTATION_TIMEOUT.as_secs()
                ),
            )),
            Err(BoundedCommandError::Io(error)) => Err(error),
        },
    );
    if cancelled.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
        return Err(VerifyOriginError::Cancelled);
    }
    let outcome = result.map_err(VerifyOriginError::Failed)?;
    Ok((locked, outcome))
}

/// How long the file swap waits for the old GUI to exit.
pub const PORTABLE_WAIT_SECONDS: u32 = 60;

/// How an installer must be started for the detected install scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallerLaunch {
    RequiresUnelevated,
    /// Launch directly: RBU already has the rights it needs.
    Direct,
    /// All-users install from an unelevated process: `ShellExecuteExW` with the
    /// `runas` verb so Windows raises a normal UAC prompt.
    Elevated,
}

/// Decide the launch path for an installer update.
///
/// Per-user installs require the original, unelevated token.
pub fn installer_launch(scope: InstallScope, elevated: bool) -> InstallerLaunch {
    match scope {
        InstallScope::PerUser if elevated => InstallerLaunch::RequiresUnelevated,
        InstallScope::PerUser => InstallerLaunch::Direct,
        InstallScope::Machine if elevated => InstallerLaunch::Direct,
        InstallScope::Machine => InstallerLaunch::Elevated,
    }
}

/// Why an installer update could not be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateLaunchError {
    /// The user dismissed the UAC prompt; the update is retryable as-is.
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for UpdateLaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Administrator approval was cancelled"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<Win32Error> for UpdateLaunchError {
    fn from(error: Win32Error) -> Self {
        Self::Failed(format!("could not start the installer: {error}"))
    }
}

impl From<ElevationError> for UpdateLaunchError {
    fn from(error: ElevationError) -> Self {
        match error {
            ElevationError::Cancelled => Self::Cancelled,
            other => Self::Failed(format!("could not start the installer: {other}")),
        }
    }
}

/// Inno Setup switches for an in-place update: silent, close RBU, never reboot,
/// and the same install scope so the update does not duplicate the installation
/// next to the existing one. Only a GUI-initiated update opts into relaunching
/// the new GUI; CLI, WinGet and Scoop silent updates stay headless.
pub fn installer_arguments(scope: InstallScope, relaunch: bool) -> Vec<&'static str> {
    let mut arguments = vec![
        "/SILENT",
        "/CLOSEAPPLICATIONS",
        "/NORESTART",
        match scope {
            InstallScope::Machine => "/ALLUSERS",
            InstallScope::PerUser => "/CURRENTUSER",
        },
    ];
    if relaunch {
        arguments.push("/RELAUNCHGUI=1");
    }
    arguments
}

const USER_TOKEN_REQUIRED: &str =
    "Restart RBU without administrator privileges to update a per-user installation.";

/// Start the verified installer and return its process id.
///
/// The caller exits afterwards so Inno Setup can replace the binaries it owns.
pub fn launch_installer(
    setup: &Path,
    scope: InstallScope,
    relaunch: bool,
) -> Result<u32, Win32Error> {
    if scope == InstallScope::PerUser && Win32Elevation::new().is_elevated() {
        return Err(Win32Error::Message(USER_TOKEN_REQUIRED.into()));
    }
    let arguments = installer_arguments(scope, relaunch);
    let arguments: Vec<&OsStr> = arguments.iter().map(OsStr::new).collect();
    spawn_detached(setup, &arguments)
}

/// Launch a verified installer, raising UAC for an all-users update when RBU is
/// unelevated.
///
/// The elevated path goes through `ShellExecuteExW` + `runas` rather than
/// `CreateProcess`, because only the shell verb raises the consent prompt. A
/// dismissed prompt returns [`UpdateLaunchError::Cancelled`] so the update modal
/// can stay open and offer a retry instead of exiting.
pub fn launch_installer_checked(
    setup: &Path,
    scope: InstallScope,
    elevated: bool,
    relaunch: bool,
) -> Result<Option<u32>, UpdateLaunchError> {
    match installer_launch(scope, elevated) {
        InstallerLaunch::RequiresUnelevated => {
            Err(UpdateLaunchError::Failed(USER_TOKEN_REQUIRED.into()))
        }
        InstallerLaunch::Direct => Ok(Some(launch_installer(setup, scope, relaunch)?)),
        InstallerLaunch::Elevated => {
            let arguments: Vec<String> = installer_arguments(scope, relaunch)
                .into_iter()
                .map(str::to_owned)
                .collect();
            Win32Elevation::new()
                .spawn_elevated(setup, &arguments)
                .map_err(UpdateLaunchError::from)?;
            // The elevated process handle is owned by the shell handoff, not RBU.
            Ok(None)
        }
    }
}

const SESSION_MARKER: &str = ".rbu-session";
const LEASE_BYTES: &[u8] = b"RBU update v1\n";

/// Open with no read sharing until the last owner releases the verified download.
#[derive(Clone, Debug)]
pub struct UpdateSession(std::sync::Arc<std::fs::File>);

impl UpdateSession {
    pub fn begin(dir: &Path) -> Result<Self, String> {
        use std::{io::Write, os::windows::fs::OpenOptionsExt};
        let mut lease = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(4)
            .open(dir.join(SESSION_MARKER))
            .map_err(|e| e.to_string())?;
        lease
            .write_all(LEASE_BYTES)
            .and_then(|()| lease.sync_all())
            .map_err(|e| e.to_string())?;
        Ok(Self(std::sync::Arc::new(lease)))
    }

    /// The detached helper owns cleanup from now on. A sweep must never race it.
    pub fn handoff(&self) -> Result<(), String> {
        use std::io::Write;
        (&*self.0)
            .write_all(b"handed off\n")
            .and_then(|()| self.0.sync_all())
            .map_err(|e| e.to_string())
    }
}

fn open_untransferred_session_marker(dir: &Path) -> Option<std::fs::File> {
    use std::{io::Read, os::windows::fs::OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(dir.join(SESSION_MARKER))
        .ok()?;
    let mut bytes = Vec::new();
    if (&file)
        .take(LEASE_BYTES.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes != LEASE_BYTES
    {
        return None;
    }
    Some(file)
}

fn remove_discard_child(path: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
            std::fs::remove_dir(path)
        } else {
            std::fs::remove_dir_all(path)
        }
    } else {
        std::fs::remove_file(path)
    }
}

/// A name or PID alone cannot prove abandonment. Require an unlocked,
/// untransferred session marker and claim its directory by renaming it.
/// Keep the session marker until every other child is removed so a partial
/// cleanup (for example, due to a temporary file lock) can safely retry later.
pub fn cleanup_stale_update_temp_in(root: &Path, _current_pid: u32) -> usize {
    if !crate::storage::safe_local_dir(root) {
        return 0;
    }
    let Ok(items) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut count = 0;
    for item in items.flatten() {
        let path = item.path();
        let file_name = item.file_name();
        let name = file_name.to_string_lossy();
        if !name.starts_with(TEMP_PREFIX) || !crate::storage::safe_local_dir(&path) {
            continue;
        }
        let Some(marker) = open_untransferred_session_marker(&path) else {
            continue;
        };
        let (target, marker) = if name.ends_with(".discard") {
            (path, marker)
        } else {
            // Release the exclusive marker handle before renaming the directory.
            drop(marker);
            let mut claimed = file_name;
            claimed.push(".discard");
            let claimed = root.join(claimed);
            if std::fs::rename(&path, &claimed).is_err()
                || !crate::storage::safe_local_dir(&claimed)
            {
                continue;
            }
            let Some(marker) = open_untransferred_session_marker(&claimed) else {
                continue;
            };
            (claimed, marker)
        };
        let Ok(children) = std::fs::read_dir(&target) else {
            continue;
        };
        let mut all_removed = true;
        for child in children {
            let Ok(child) = child else {
                all_removed = false;
                continue;
            };
            if child.file_name() == SESSION_MARKER {
                continue;
            }
            if remove_discard_child(&child.path()).is_err() {
                all_removed = false;
            }
        }
        if all_removed {
            drop(marker);
            if std::fs::remove_file(target.join(SESSION_MARKER)).is_ok()
                && std::fs::remove_dir(&target).is_ok()
            {
                count += 1;
            }
        }
    }
    count
}

/// Remove leftover updater staging from the private `%LOCALAPPDATA%` root.
pub fn cleanup_stale_update_temp() -> usize {
    let Some(root) = rbu_core::staging::staging_root() else {
        return 0;
    };
    cleanup_stale_update_temp_in(&root, std::process::id())
}

/// Removes its directory on drop unless [`keep`](Self::keep) was called, so
/// every early return in an update flow cleans up its staging directory while
/// a successful handoff (installer or portable helper) keeps it.
pub struct StagingGuard {
    dir: PathBuf,
    armed: bool,
}

impl StagingGuard {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, armed: true }
    }

    /// Disarm the guard: the caller (or the detached helper) owns the directory now.
    pub fn keep(mut self) {
        self.armed = false;
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// A PowerShell 5.1-safe string literal.
///
/// Windows PowerShell 5.1 treats Unicode single quotes (U+2018..=U+201B) as
/// equivalent single-quoted string delimiters, so any occurrence is emitted as
/// concatenated `[char]0xNNNN` expressions rather than embedded raw inside `'...'`.
fn ps_literal(path: &Path) -> String {
    let text = path.to_string_lossy();
    let has_special = text.chars().any(|ch| {
        matches!(ch, '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') || ch.is_control()
    });
    if !has_special {
        return format!("'{}'", text.replace('\'', "''"));
    }
    let mut parts: Vec<String> = Vec::new();
    let mut chunk = String::new();
    let flush = |chunk: &mut String, parts: &mut Vec<String>| {
        if !chunk.is_empty() {
            parts.push(format!("'{}'", chunk.replace('\'', "''")));
            chunk.clear();
        }
    };
    for ch in text.chars() {
        if matches!(ch, '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') || ch.is_control() {
            flush(&mut chunk, &mut parts);
            parts.push(format!("[char]0x{:04X}", ch as u32));
        } else {
            chunk.push(ch);
        }
    }
    flush(&mut chunk, &mut parts);
    if parts.is_empty() {
        "''".to_owned()
    } else {
        format!("({})", parts.join(" + "))
    }
}

/// Only names from the release packaging script are accepted.
fn portable_update_script(
    archive: &str,
    staged: &Path,
    target: &Path,
    relaunch: bool,
    pid: u32,
    files: &std::collections::BTreeMap<String, String>,
) -> String {
    let manifest = files
        .iter()
        .map(|(name, digest)| format!("'{}'='{digest}'", name.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(";");
    let gui_line = if relaunch {
        format!("$gui = {}\n", ps_literal(&target.join("rbu-gui.exe")))
    } else {
        String::new()
    };
    let relaunch_block = if relaunch {
        "\nif ($swapped) {\n    Start-Process -FilePath $gui -WorkingDirectory $target -WindowStyle Normal\n}\n"
    } else {
        ""
    };
    let shell_notify_block = "\n# Best-effort: refresh cached Explorer shortcut icons after portable binaries change.\nif ($swapped) {\n    try {\n        Add-Type -Namespace RbuShellNotify -Name Native -MemberDefinition '[DllImport(\"shell32.dll\")] public static extern void SHChangeNotify(uint eventId, uint flags, IntPtr item1, IntPtr item2);'\n        [RbuShellNotify.Native]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)\n    } catch { Write-Warning 'Shell icon refresh failed' }\n}\n";
    format!(
        r#"# RBU portable update helper.
$ErrorActionPreference = 'Stop'
function Get-Sha256Hex($stream) {{
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {{
        $stream.Position = 0
        $hash = $sha.ComputeHash($stream)
    }} finally {{ $sha.Dispose() }}
    [BitConverter]::ToString($hash).Replace('-', '')
}}
$targetPid = {pid}
$staged = {staged}
$target = {target}
{gui_line}$swapped = $false
$expected = @{{{manifest}}}
$streams = @{{}}
$token = [Guid]::NewGuid().ToString('N')
$work = Join-Path $target ('.rbu-swap-' + $token)
$committed = New-Object System.Collections.Stack
$owned = $false
$stagingSafe = $false
$preserve = $false
$mutex = New-Object System.Threading.Mutex($false,'Local\RBU-Portable-{target_key}')
try {{
    try {{ $owned = $mutex.WaitOne(0) }} catch [Threading.AbandonedMutexException] {{ $owned = $true }}
    if (-not $owned) {{ throw 'Another update is applying' }}
    $deadline = [DateTime]::UtcNow.AddSeconds({wait})
    while ([DateTime]::UtcNow -lt $deadline) {{
        if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) {{ break }}
        Start-Sleep -Milliseconds 200
    }}

    if (Get-Process -Id $targetPid -ErrorAction SilentlyContinue) {{ throw 'Application still running' }}
    if (@(Get-ChildItem -LiteralPath $staged -Force).Count -ne $expected.Count) {{ throw 'Unexpected files' }}
    foreach ($dir in @($staged,$target)) {{
        if ((Get-Item -LiteralPath $dir -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {{ throw 'Unsafe directory' }}
    }}
    $stagingSafe = $true
    foreach ($name in $expected.Keys) {{
        $file = Join-Path $staged $name
        $dest = Join-Path $target $name
        foreach ($candidate in @($file,$dest)) {{
            if ((Test-Path -LiteralPath $candidate) -and ((Get-Item -LiteralPath $candidate -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {{ throw 'Unsafe file' }}
        }}
        $stream = [IO.File]::Open($file,'Open','Read','Read')
        $streams[$name] = $stream
        if ((Get-Sha256Hex $stream) -ne $expected[$name]) {{ throw 'Staged update changed' }}
        $stream.Position = 0
    }}
    [void][IO.Directory]::CreateDirectory($work)
    $names = @($expected.Keys | Sort-Object)
    foreach ($name in $names) {{
        $destination = [IO.File]::Open((Join-Path $work $name),'CreateNew','Write','None')
        try {{ $streams[$name].CopyTo($destination); $destination.Flush($true) }} finally {{ $destination.Dispose() }}
    }}
    foreach ($name in $names) {{
        $dest = Join-Path $target $name
        $ready = Join-Path $work $name
        $old = $ready + '.old'
        $readyStream = [IO.File]::OpenRead($ready)
        try {{ $readyHash = Get-Sha256Hex $readyStream }} finally {{ $readyStream.Dispose() }}
        if ($readyHash -ne $expected[$name]) {{ throw 'Copy verification failed' }}
        if ([IO.File]::Exists($dest)) {{
            [IO.File]::Replace($ready,$dest,$old)
        }} else {{
            [IO.File]::Move($ready,$dest)
        }}
        $committed.Push($name)
    }}
    $swapped = $true
}} catch {{
    $failure = $_
    while ($committed.Count -gt 0) {{
        $name = $committed.Pop()
        $dest = Join-Path $target $name
        $old = (Join-Path $work $name) + '.old'
        try {{
            if ([IO.File]::Exists($old)) {{ [IO.File]::Replace($old,$dest,($old+'.failed')) }}
            else {{ [IO.File]::Delete($dest) }}
        }} catch {{ $preserve = $true }}
    }}
    throw $failure
}} finally {{
    foreach ($stream in $streams.Values) {{ $stream.Dispose() }}
    if ($owned) {{
        $outcome = if ($swapped) {{'applied'}} elseif ($preserve) {{'rollback_failed'}} else {{'not_applied'}}
        try {{
            if (-not $preserve -and [IO.Directory]::Exists($work)) {{
                if ([IO.File]::GetAttributes($work) -band [IO.FileAttributes]::ReparsePoint) {{ throw 'Unsafe work directory' }}
                foreach ($name in $expected.Keys) {{
                    foreach ($suffix in @('','.old','.old.failed')) {{ [IO.File]::Delete((Join-Path $work ($name+$suffix))) }}
                }}
                [IO.Directory]::Delete($work)
            }}
            if ($stagingSafe) {{
                $root = Split-Path -Parent $staged
                foreach ($dir in @($root,$staged)) {{
                    if ([IO.File]::GetAttributes($dir) -band [IO.FileAttributes]::ReparsePoint) {{ throw 'Unsafe staging directory' }}
                }}
                foreach ($name in $expected.Keys) {{ [IO.File]::Delete((Join-Path $staged $name)) }}
                [IO.Directory]::Delete($staged)
                [IO.File]::Delete((Join-Path $root {archive}))
                [IO.File]::Delete((Join-Path $root '.rbu-session'))
                [IO.Directory]::Delete($root)
            }}
        }} catch {{
            if (-not $preserve) {{ $outcome += '_cleanup_incomplete' }}
            Write-Warning 'Incomplete portable update cleanup'
        }}
        try {{
            $status = Join-Path $target '.rbu-portable.status'
            $pending = $status + '.' + $token
            $output = [IO.File]::Open($pending,'CreateNew','Write','None')
            try {{ $bytes = [Text.Encoding]::ASCII.GetBytes($outcome); $output.Write($bytes,0,$bytes.Length); $output.Flush($true) }} finally {{ $output.Dispose() }}
            if ([IO.File]::Exists($status)) {{ [IO.File]::Replace($pending,$status,($pending+'.previous')); [IO.File]::Delete($pending+'.previous') }}
            else {{ [IO.File]::Move($pending,$status) }}
        }} catch {{ Write-Warning 'Cannot save portable update result' }}
        $mutex.ReleaseMutex()
    }}
    $mutex.Dispose()
}}
{shell_notify_block}{relaunch_block}"#,
        target_key =
            rbu_core::util::stable_path_id("swap", &[&rbu_core::util::normalize_path_key(target)]),
        archive = ps_literal(Path::new(archive)),
        staged = ps_literal(staged),
        target = ps_literal(target),
        gui_line = gui_line,
        shell_notify_block = shell_notify_block,
        relaunch_block = relaunch_block,
        wait = PORTABLE_WAIT_SECONDS,
    )
}

fn powershell() -> PathBuf {
    crate::process::system32_dir()
        .unwrap_or_else(|_| PathBuf::from(r"C:\Windows\System32"))
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// Only expose the fixed result vocabulary, never arbitrary file contents.
pub fn last_portable_result() -> Option<String> {
    let file = std::env::current_exe()
        .ok()?
        .parent()?
        .join(".rbu-portable.status");
    let status = crate::plain_file::read_state(&file).ok()?;
    matches!(
        status.as_str(),
        "applied"
            | "not_applied"
            | "rollback_failed"
            | "applied_cleanup_incomplete"
            | "not_applied_cleanup_incomplete"
    )
    .then_some(status)
}

/// Check the PE machine and the Windows file version without running the binary.
pub fn portable_identity(
    path: &Path,
    arch: rbu_core::update::Arch,
    version: &str,
) -> Result<(), String> {
    use std::io::{Read, Seek, SeekFrom};
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header).map_err(|e| e.to_string())?;
    let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(u64::from(offset)))
        .map_err(|e| e.to_string())?;
    let mut pe = [0u8; 6];
    file.read_exact(&mut pe).map_err(|e| e.to_string())?;
    let machine = match arch {
        rbu_core::update::Arch::X86_64 => 0x8664,
        rbu_core::update::Arch::Aarch64 => 0xaa64,
    };
    if &header[..2] != b"MZ"
        || &pe[..4] != b"PE\0\0"
        || u16::from_le_bytes([pe[4], pe[5]]) != machine
    {
        return Err("Wrong portable executable architecture".into());
    }
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let name = PCWSTR(wide.as_ptr());
    // SAFETY: name points into the live NUL-terminated path.
    let len = unsafe { GetFileVersionInfoSizeW(name, None) };
    if len == 0 || len > 4 * 1024 * 1024 {
        return Err("Missing executable version".into());
    }
    let mut buffer = vec![0u32; (len as usize).div_ceil(4)];
    let mut ptr = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: aligned storage covers len bytes. The queried root remains live
    // in the buffer until the fixed header has been copied.
    let fixed = unsafe {
        GetFileVersionInfoW(name, None, len, buffer.as_mut_ptr().cast())
            .map_err(|e| e.to_string())?;
        if !VerQueryValueW(buffer.as_ptr().cast(), w!("\\"), &mut ptr, &mut size).as_bool()
            || ptr.is_null()
            || (size as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return Err("Invalid executable version".into());
        }
        ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned()
    };
    let got = format!(
        "{}.{}.{}",
        fixed.dwFileVersionMS >> 16,
        fixed.dwFileVersionMS & 65535,
        fixed.dwFileVersionLS >> 16
    );
    if fixed.dwSignature != 0xfeef04bd
        || fixed.dwFileVersionLS & 65535 != 0
        || Some(got) != rbu_core::update::Version::parse(version).map(|v| v.to_string())
    {
        return Err("Wrong portable executable version".into());
    }
    Ok(())
}

/// Send the manifest in the process arguments, never in a mutable helper file.
pub fn spawn_portable_update(
    plan: &rbu_core::update::UpdatePlan,
    staged: &Path,
    target: &Path,
    relaunch: bool,
    pid: u32,
    summary: &rbu_core::update::ExtractSummary,
) -> Result<(), Win32Error> {
    if Path::new(&plan.download.name).file_name() != Some(OsStr::new(&plan.download.name))
        || !plan.download.name.ends_with(".zip")
    {
        return Err(Win32Error::Message("Unsafe portable archive name".into()));
    }
    if Win32Elevation::new().is_elevated() && !crate::permissions::protected_chain(target) {
        return Err(Win32Error::Message(USER_TOKEN_REQUIRED.into()));
    }
    let files = &summary.digests;
    if !files.contains_key("rbu.exe")
        || !files.contains_key("rbu-gui.exe")
        || files.len() != summary.files
        || files.iter().any(|(name, digest)| {
            !matches!(
                name.as_str(),
                "rbu.exe"
                    | "rbu-gui.exe"
                    | "README.md"
                    | "LICENSE-MIT"
                    | "LICENSE-APACHE"
                    | "SHA256SUMS.txt"
            ) || !rbu_core::junk::is_lowercase_sha256_hex(digest)
        })
    {
        return Err(Win32Error::Message(
            "Incomplete or unexpected portable package".into(),
        ));
    }
    if !crate::storage::safe_local_dir(target) || !crate::storage::safe_local_dir(staged) {
        return Err(Win32Error::Message(
            "Unsafe portable update location".into(),
        ));
    }
    for name in ["rbu.exe", "rbu-gui.exe"] {
        let path = staged.join(name);
        let _locked = lock_payload(&path, &files[name]).map_err(Win32Error::Message)?;
        portable_identity(&path, plan.arch, &plan.version).map_err(Win32Error::Message)?;
    }
    let script = portable_update_script(&plan.download.name, staged, target, relaunch, pid, files);
    spawn_powershell_helper(&script)
}

pub fn installer_update_cleanup_script(staging: &Path, payload: &Path) -> String {
    format!(
        r#"# RBU installer update cleanup helper.
$ErrorActionPreference = 'SilentlyContinue'
$staging = {staging}
$deadline = [DateTime]::UtcNow.AddMinutes(30)
Start-Sleep -Milliseconds 750
while ([DateTime]::UtcNow -lt $deadline) {{
    if (-not (Test-Path -LiteralPath $staging)) {{ break }}
    try {{
        if ([IO.File]::GetAttributes($staging) -band [IO.FileAttributes]::ReparsePoint) {{ break }}
        [IO.File]::Delete({payload})
        [IO.File]::Delete((Join-Path $staging '.rbu-session'))
        [IO.Directory]::Delete($staging)
    }} catch {{ if (-not [IO.File]::Exists({payload})) {{ Write-Warning 'Incomplete installer cleanup'; break }} }}
    if (-not (Test-Path -LiteralPath $staging)) {{ break }}
    Start-Sleep -Milliseconds 500
}}
"#,
        staging = ps_literal(staging),
        payload = ps_literal(payload),
    )
}

pub fn spawn_installer_update_cleanup(staging: &Path, payload: &Path) -> Result<(), Win32Error> {
    if payload.parent() != Some(staging) || !crate::storage::safe_local_dir(staging) {
        return Err(Win32Error::Message(
            "Unsafe installer cleanup location".into(),
        ));
    }
    spawn_powershell_helper(&installer_update_cleanup_script(staging, payload))
}

fn spawn_powershell_helper(script: &str) -> Result<(), Win32Error> {
    let args = [
        OsStr::new("-NoProfile"),
        OsStr::new("-NonInteractive"),
        OsStr::new("-Command"),
        OsStr::new(script),
    ];
    spawn_detached(&powershell(), &args)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(code: u32, stderr: &str) -> std::process::Output {
        use std::os::windows::process::ExitStatusExt;
        std::process::Output {
            status: std::process::ExitStatus::from_raw(code),
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[test]
    fn installer_switch_set_matches_the_scope() {
        let per_user = installer_arguments(InstallScope::PerUser, false);
        assert_eq!(
            per_user,
            vec![
                "/SILENT",
                "/CLOSEAPPLICATIONS",
                "/NORESTART",
                "/CURRENTUSER"
            ]
        );
        assert_eq!(
            installer_arguments(InstallScope::Machine, false),
            vec!["/SILENT", "/CLOSEAPPLICATIONS", "/NORESTART", "/ALLUSERS"]
        );
    }

    #[test]
    fn only_gui_updates_request_the_relaunch_switch() {
        for scope in [InstallScope::PerUser, InstallScope::Machine] {
            let gui = installer_arguments(scope, true);
            assert!(gui.contains(&"/RELAUNCHGUI=1"), "{gui:?}");
            let cli = installer_arguments(scope, false);
            assert!(!cli.contains(&"/RELAUNCHGUI=1"), "{cli:?}");
            assert!(!cli.contains(&"/RESTARTAPPLICATIONS"), "{cli:?}");
        }
    }

    #[test]
    fn script_uses_quoted_literals_and_the_running_pid() {
        let script = portable_update_script(
            "rbu.zip",
            Path::new(r"C:\Temp\rbu-update-0.4.0\staged"),
            Path::new(r"C:\Users\ana\AppData\Local\Programs\RBU"),
            true,
            4242,
            &Default::default(),
        );
        assert!(script.contains("$targetPid = 4242"));
        assert!(script.contains(r"$staged = 'C:\Temp\rbu-update-0.4.0\staged'"));
        assert!(script.contains(r"$gui = 'C:\Users\ana\AppData\Local\Programs\RBU\rbu-gui.exe'"));
        assert!(script.contains("AddSeconds(60)"));
        assert!(script.contains("Start-Process -FilePath $gui"));
        assert!(script.contains("-WindowStyle Normal"));
    }

    #[test]
    fn script_without_relaunch_skips_gui_and_start_process() {
        let script = portable_update_script(
            "rbu.zip",
            Path::new(r"C:\Temp\rbu-update-0.4.0\staged"),
            Path::new(r"C:\Users\ana\AppData\Local\Programs\RBU"),
            false,
            4242,
            &Default::default(),
        );
        assert!(!script.contains("Start-Process"), "{script}");
        assert!(!script.contains("$gui"), "{script}");
        // The swap itself is unchanged: wait for the old pid, copy, clean up.
        assert!(script.contains("$targetPid = 4242"));
        assert!(script.contains("AddSeconds(60)"));
        assert!(script.contains(".CopyTo("));
        assert!(!script.contains("-Recurse"));
        assert!(script.contains("[IO.Directory]::Delete($work)"));
    }

    #[test]
    fn script_escapes_quotes_in_paths() {
        let script = portable_update_script(
            "rbu.zip",
            Path::new(r"C:\Temp\o'brien\staged"),
            Path::new(r"C:\Temp\o'brien\rbu"),
            true,
            7,
            &Default::default(),
        );
        assert!(script.contains(r"$target = 'C:\Temp\o''brien\rbu'"));
        assert!(script.contains(r"$gui = 'C:\Temp\o''brien\rbu\rbu-gui.exe'"));
        assert!(!script.contains(r"'C:\Temp\o'brien\rbu'"));
    }

    #[test]
    fn script_relaunches_only_after_a_successful_copy() {
        let script = portable_update_script(
            "rbu.zip",
            Path::new(r"C:\Temp\rbu-update-0.4.0\staged"),
            Path::new(r"C:\Users\ana\AppData\Local\Programs\RBU"),
            true,
            4242,
            &Default::default(),
        );
        let failed = script.find("$swapped = $false").expect("swap flag");
        let copy = script.find(".CopyTo(").expect("copy step");
        let copied = script.find("$swapped = $true").expect("swap success");
        let cleanup = script.rfind("finally").expect("cleanup");
        let relaunch = script.find("Start-Process").expect("relaunch step");
        assert!(failed < copy && copy < copied, "{script}");
        assert!(copied < cleanup && cleanup < relaunch, "{script}");
        assert!(
            script.contains("if ($swapped) {\n    Start-Process"),
            "{script}"
        );
    }

    #[test]
    fn portable_script_refreshes_shell_icon_cache_with_valid_ps51_syntax() {
        for relaunch in [false, true] {
            let script = portable_update_script(
                "rbu.zip",
                Path::new(r"C:\Temp\rbu-update-0.9.2\staged"),
                Path::new(r"C:\Users\ana\AppData\Local\Programs\RBU"),
                relaunch,
                4242,
                &Default::default(),
            );
            assert!(script.contains(
                "public static extern void SHChangeNotify(uint eventId, uint flags, IntPtr item1, IntPtr item2);"
            ));
            assert!(script.contains(
                "[RbuShellNotify.Native]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)"
            ));
            let swapped = script.find("$swapped = $true").expect("swap success");
            let notify = script
                .find("if ($swapped) {\n    try {\n        Add-Type")
                .expect("shell notify step");
            assert!(swapped < notify, "{script}");
            let catch = script[notify..]
                .find("catch { Write-Warning 'Shell icon refresh failed' }")
                .expect("best-effort shell notify");
            if relaunch {
                let relaunch_at = script.find("Start-Process").expect("relaunch step");
                assert!(notify + catch < relaunch_at, "{script}");
            }

            // Parse with the same Windows PowerShell 5.1 the helper ships on.
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("portable-update.ps1");
            std::fs::write(&path, &script).unwrap();
            let parse = format!(
                "$tokens = $null; $errors = $null; [void][System.Management.Automation.Language.Parser]::ParseFile({path}, [ref]$tokens, [ref]$errors); if ($errors -and $errors.Count -gt 0) {{ $errors | ForEach-Object {{ Write-Output $_.Message }}; exit 1 }}",
                path = ps_literal(&path)
            );
            let output = std::process::Command::new(powershell())
                .args(["-NoProfile", "-NonInteractive", "-Command", &parse])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                output.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn installer_cleanup_script_removes_only_the_staging_literal() {
        let script = installer_update_cleanup_script(
            Path::new(r"C:\Users\o'brien\AppData\Local\rbu\staging\rbu-update-0.7.2-deadbeef"),
            Path::new("setup.exe"),
        );
        assert!(script.contains(
            r"$staging = 'C:\Users\o''brien\AppData\Local\rbu\staging\rbu-update-0.7.2-deadbeef'"
        ));
        assert!(!script.contains("-Recurse"));
        assert!(script.contains("[IO.File]::Delete(\'setup.exe\')"));
        assert!(!script.contains("$MyInvocation.MyCommand.Path"));
        assert!(!script.contains("rbu\\staging'"));
    }

    #[test]
    fn r08_installer_cleanup_preserves_foreign_files() {
        let sandbox = tempfile::tempdir().unwrap();
        let staging = sandbox.path().join("stage");
        std::fs::create_dir(&staging).unwrap();
        let setup = staging.join("setup.exe");
        let other = staging.join("unrelated.txt");
        std::fs::write(&setup, b"fixture").unwrap();
        std::fs::write(&other, b"keep").unwrap();
        std::fs::write(staging.join(SESSION_MARKER), LEASE_BYTES).unwrap();
        let script = installer_update_cleanup_script(&staging, &setup);
        let output = std::process::Command::new(powershell())
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        assert!(!setup.exists());
        assert_eq!(std::fs::read(other).unwrap(), b"keep");
        assert!(String::from_utf8_lossy(&output.stdout).contains("Incomplete installer cleanup"));
    }

    #[test]
    fn elevation_decision_matrix_covers_scope_and_token() {
        assert_eq!(
            installer_launch(InstallScope::PerUser, false),
            InstallerLaunch::Direct
        );
        assert_eq!(
            installer_launch(InstallScope::PerUser, true),
            InstallerLaunch::RequiresUnelevated
        );
        // All-users uses the direct path only when RBU already holds the rights.
        assert_eq!(
            installer_launch(InstallScope::Machine, true),
            InstallerLaunch::Direct
        );
        assert_eq!(
            installer_launch(InstallScope::Machine, false),
            InstallerLaunch::Elevated
        );
    }

    #[test]
    fn elevated_all_users_install_passes_the_expected_switch_set() {
        let arguments = installer_arguments(InstallScope::Machine, false);
        assert_eq!(
            arguments,
            vec!["/SILENT", "/CLOSEAPPLICATIONS", "/NORESTART", "/ALLUSERS",]
        );
        // The elevated path forwards exactly these switches to ShellExecuteExW.
        assert!(arguments.contains(&"/ALLUSERS"));
        assert!(!installer_arguments(InstallScope::PerUser, false).contains(&"/ALLUSERS"));
    }

    #[test]
    fn cancellation_display_is_retryable_wording() {
        let cancelled = UpdateLaunchError::from(ElevationError::Cancelled);
        assert_eq!(cancelled, UpdateLaunchError::Cancelled);
        assert_eq!(
            cancelled.to_string(),
            "Administrator approval was cancelled"
        );
        let failed = UpdateLaunchError::from(ElevationError::Failed("boom".into()));
        assert!(matches!(failed, UpdateLaunchError::Failed(_)));
    }

    #[test]
    fn temp_prefix_is_strict() {
        for name in [
            "rbu-update-0.4.0",
            "rbu-update-apply-1234.ps1",
            "rbu-update-x",
            "apply-1234-abcd.ps1",
        ] {
            assert!(is_update_temp_entry(name), "rejected {name:?}");
        }
        for name in [
            "rbu-update-",
            "rbu-update",
            "xrbu-update-1",
            "apply-",
            "rbu-restart-1.json",
            "rbu-signature-cache",
            "unrelated.tmp",
            "",
        ] {
            assert!(!is_update_temp_entry(name), "accepted {name:?}");
        }
    }

    #[test]
    fn stale_temp_cleanup_only_touches_updater_staging() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        std::fs::create_dir(root.join("rbu-update-0.3.1-abc")).expect("old staging dir");
        std::fs::write(root.join("rbu-update-0.3.1-abc").join("staged.zip"), b"x")
            .expect("staged payload");
        std::fs::create_dir(root.join("rbu-update-0.3.2-def")).expect("newer staging dir");
        std::fs::write(root.join("apply-999-dead.ps1"), b"# helper").expect("old helper");
        // Kept: the current process helper, another RBU family, and a stranger.
        std::fs::write(root.join("apply-4242-beef.ps1"), b"# ours").expect("own helper");
        std::fs::write(root.join("rbu-restart-1.json"), b"{}").expect("restart handoff");
        std::fs::create_dir(root.join("not-rbu")).expect("foreign dir");
        std::fs::write(root.join("rbu-update"), b"no dash").expect("near miss file");

        let active = root.join("rbu-update-0.3.2-def");
        let lease = UpdateSession::begin(&active).unwrap();
        let old = root.join("rbu-update-0.3.1-abc");
        drop(UpdateSession::begin(&old).unwrap());
        assert_eq!(cleanup_stale_update_temp_in(root, 4242), 1);
        assert!(active.exists() && !old.exists());
        lease.handoff().unwrap();
        drop(lease);
        assert_eq!(cleanup_stale_update_temp_in(root, 4242), 0);
        assert!(active.exists() && root.join("apply-999-dead.ps1").exists());
        assert!(
            root.join("apply-4242-beef.ps1").exists(),
            "the running helper must survive"
        );
        assert!(root.join("rbu-restart-1.json").exists());
        assert!(root.join("not-rbu").exists());
        assert!(root.join("rbu-update").exists());
    }

    #[test]
    fn stale_temp_cleanup_is_harmless_without_a_temp_dir() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("no-such-directory");
        assert_eq!(cleanup_stale_update_temp_in(&missing, 1), 0);
    }

    #[test]
    fn v25_discard_retry_succeeds_after_lock_release_and_preserves_foreign_dirs() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();

        let abandoned = root.join("rbu-update-0.9.2-retry");
        std::fs::create_dir_all(abandoned.join("nested")).unwrap();
        let locked_file = abandoned.join("nested").join("payload.bin");
        std::fs::write(&locked_file, b"locked").unwrap();
        std::fs::write(abandoned.join("removable.txt"), b"ok").unwrap();
        drop(UpdateSession::begin(&abandoned).unwrap());

        // Foreign directories, including ones ending in `.discard`, must stay untouched.
        let foreign_plain = root.join("not-rbu.discard");
        std::fs::create_dir(&foreign_plain).unwrap();
        std::fs::write(foreign_plain.join("keep.txt"), b"keep").unwrap();

        let foreign_prefixed = root.join("rbu-update-stranger.discard");
        std::fs::create_dir(&foreign_prefixed).unwrap();
        std::fs::write(foreign_prefixed.join("keep.txt"), b"keep").unwrap();

        let handed_off = root.join("rbu-update-0.9.2-handedoff.discard");
        std::fs::create_dir(&handed_off).unwrap();
        let handed_lease = UpdateSession::begin(&handed_off).unwrap();
        handed_lease.handoff().unwrap();
        drop(handed_lease);

        // Hold an exclusive lock on the nested payload file (without DELETE sharing).
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&locked_file)
            .unwrap();
        // On Windows, renaming a directory fails while a file inside it is open,
        // so simulate the post-rename partial-removal state by renaming before
        // taking a lock or locking inside an already-claimed `.discard` dir.
        drop(lock);

        let discard = root.join("rbu-update-0.9.2-retry.discard");
        std::fs::rename(&abandoned, &discard).unwrap();
        let locked_in_discard = discard.join("nested").join("payload.bin");
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&locked_in_discard)
            .unwrap();

        // First sweep removes unlocked siblings but keeps the marker so a retry works.
        assert_eq!(cleanup_stale_update_temp_in(root, 4242), 0);
        assert!(discard.exists());
        assert!(discard.join(SESSION_MARKER).exists());
        assert!(!discard.join("removable.txt").exists());
        assert!(locked_in_discard.exists());

        // Release the lock and retry: the leftover `.discard` directory is now cleaned up.
        drop(lock);
        assert_eq!(cleanup_stale_update_temp_in(root, 4242), 1);
        assert!(!discard.exists());

        // All foreign or handed-off directories remain completely intact.
        assert_eq!(
            std::fs::read(foreign_plain.join("keep.txt")).unwrap(),
            b"keep"
        );
        assert_eq!(
            std::fs::read(foreign_prefixed.join("keep.txt")).unwrap(),
            b"keep"
        );
        assert!(handed_off.join(SESSION_MARKER).exists());
    }

    #[test]
    fn staging_guard_removes_its_directory_on_drop() {
        let temp = tempfile::tempdir().expect("temp dir");
        let staging = temp.path().join("staging");
        std::fs::create_dir_all(staging.join("nested")).expect("staging dir");
        std::fs::write(staging.join("nested").join("payload"), b"x").expect("payload");

        drop(StagingGuard::new(staging.clone()));

        assert!(
            !staging.exists(),
            "an armed guard must remove its directory"
        );
    }

    #[test]
    fn kept_staging_guard_leaves_its_directory() {
        let temp = tempfile::tempdir().expect("temp dir");
        let staging = temp.path().join("staging");
        std::fs::create_dir_all(&staging).expect("staging dir");

        StagingGuard::new(staging.clone()).keep();

        assert!(staging.exists(), "a kept guard must leave its directory");
    }

    #[test]
    fn verifier_is_bound_to_release_workflow_and_tag() {
        let flags = attestation_arguments("0.8.1").unwrap();
        assert!(flags[3].ends_with("/.github/workflows/release.yml"));
        assert_eq!(flags[5], "refs/tags/v0.8.1");
        assert!(attestation_arguments("0.8.1/other").is_err());
    }

    #[test]
    fn strict_attestation_accepts_only_explicit_truthy_values() {
        for value in ["1", "true", "TRUE", "yes", "on", " 1 "] {
            assert!(strict_attestation(Some(value)), "rejected {value:?}");
        }
        for value in [None, Some(""), Some("0"), Some("false"), Some("no")] {
            assert!(!strict_attestation(value), "accepted {value:?}");
        }
    }

    #[test]
    fn missing_gh_skips_unless_attestation_is_required() {
        let dir = tempfile::tempdir().unwrap();
        let verifier = dir.path().join("gh.exe");
        let payload = dir.path().join("payload.zip");
        std::fs::write(&payload, b"x").unwrap();
        let mut calls = 0;
        let outcome = verify_attestation_with(&verifier, &payload, "0.8.1", false, |_, _| {
            calls += 1;
            Ok(output(0, ""))
        })
        .unwrap();
        assert_eq!(outcome, AttestationOutcome::MissingCli);
        assert_eq!(calls, 0);

        let error = verify_attestation_with(&verifier, &payload, "0.8.1", true, |_, _| {
            calls += 1;
            Ok(output(0, ""))
        })
        .unwrap_err();
        assert!(error.contains("RBU_REQUIRE_ATTESTATION"), "{error}");
        assert_eq!(calls, 0);
    }

    #[test]
    fn unauthenticated_gh_skips_unless_attestation_is_required() {
        let dir = tempfile::tempdir().unwrap();
        let verifier = dir.path().join("gh.exe");
        let payload = dir.path().join("payload.zip");
        std::fs::write(&verifier, b"placeholder").unwrap();
        std::fs::write(&payload, b"x").unwrap();
        for strict in [false, true] {
            let mut auth_checks = 0;
            let mut attestation_checks = 0;
            let outcome =
                verify_attestation_with(&verifier, &payload, "0.8.1", strict, |_, args| {
                    if args[0].to_string_lossy() == "auth" {
                        auth_checks += 1;
                        Ok(output(1, "You are not logged into any GitHub hosts."))
                    } else {
                        attestation_checks += 1;
                        Ok(output(0, ""))
                    }
                });
            assert_eq!(auth_checks, 1);
            assert_eq!(attestation_checks, 0);
            if strict {
                let error = outcome.unwrap_err();
                assert!(error.contains("RBU_REQUIRE_ATTESTATION"), "{error}");
            } else {
                assert_eq!(outcome.unwrap(), AttestationOutcome::Unauthenticated);
            }
        }
    }

    #[test]
    fn r07_auth_probe_failure_is_distinct() {
        let exe = std::env::current_exe().unwrap();
        for strict in [false, true] {
            let result = verify_attestation_with(&exe, &exe, "0.9.0", strict, |_, _| {
                Err(std::io::Error::other("auth unavailable"))
            });
            if strict {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap(), AttestationOutcome::AuthCheckFailed);
            }
        }
    }

    #[test]
    fn invalid_attestation_always_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let verifier = dir.path().join("gh.exe");
        let payload = dir.path().join("payload.zip");
        std::fs::write(&verifier, b"placeholder").unwrap();
        std::fs::write(&payload, b"x").unwrap();
        for strict in [false, true] {
            let error = verify_attestation_with(&verifier, &payload, "0.8.1", strict, |_, args| {
                if args[0].to_string_lossy() == "auth" {
                    Ok(output(0, ""))
                } else {
                    Ok(output(1, "no matching attestations found"))
                }
            })
            .unwrap_err();
            assert!(error.contains("attestation verification failed"), "{error}");
            assert!(error.contains("Update refused"), "{error}");
        }
    }

    #[test]
    fn valid_attestation_passes_in_both_modes() {
        let dir = tempfile::tempdir().unwrap();
        let verifier = dir.path().join("gh.exe");
        let payload = dir.path().join("payload.zip");
        std::fs::write(&verifier, b"placeholder").unwrap();
        std::fs::write(&payload, b"x").unwrap();
        for strict in [false, true] {
            let mut auth_checks = 0;
            let mut attestation_checks = 0;
            let outcome =
                verify_attestation_with(&verifier, &payload, "0.8.1", strict, |_, args| match args
                    [0]
                .to_string_lossy()
                .as_ref()
                {
                    "auth" => {
                        auth_checks += 1;
                        assert!(args.iter().any(|arg| arg.to_string_lossy() == "status"));
                        Ok(output(0, ""))
                    }
                    "attestation" => {
                        attestation_checks += 1;
                        assert!(args
                            .iter()
                            .any(|arg| arg.as_os_str() == payload.as_os_str()));
                        assert!(args
                            .iter()
                            .any(|arg| arg.to_string_lossy() == "--deny-self-hosted-runners"));
                        Ok(output(0, ""))
                    }
                    other => panic!("unexpected GitHub CLI command: {other}"),
                })
                .unwrap();
            assert_eq!(outcome, AttestationOutcome::Verified);
            assert_eq!(auth_checks, 1);
            assert_eq!(attestation_checks, 1);
        }
    }

    #[test]
    fn prepared_update_rejects_replaced_or_missing_payload() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["setup.exe", "portable.zip"] {
            let path = dir.path().join(name);
            let digest = rbu_core::update::sha256_bytes(b"approved");
            std::fs::write(&path, b"approved").unwrap();
            let guard = lock_payload(&path, &digest).unwrap();
            assert!(std::fs::write(&path, b"changed").is_err());
            drop(guard);
            std::fs::write(&path, b"changed").unwrap();
            assert!(lock_payload(&path, &digest).is_err());
            std::fs::remove_file(&path).unwrap();
            assert!(lock_payload(&path, &digest).is_err());
        }
    }

    #[test]
    fn portable_handoff_checks_all_bytes_before_writing_either_binary() {
        use std::fs;
        for changed in [true, false] {
            let sandbox = tempfile::tempdir().unwrap();
            let target = sandbox.path().join("old");
            let staged = sandbox.path().join("operation").join("staged");
            fs::create_dir(&target).unwrap();
            fs::create_dir_all(&staged).unwrap();
            let mut hashes = std::collections::BTreeMap::new();
            for name in ["rbu.exe", "rbu-gui.exe"] {
                fs::write(target.join(name), b"old").unwrap();
                fs::write(staged.join(name), b"new").unwrap();
                hashes.insert(name.to_string(), rbu_core::update::sha256_bytes(b"new"));
            }
            let foreign = staged.parent().unwrap().join("foreign.txt");
            fs::write(&foreign, b"leave alone").unwrap();
            if changed {
                fs::write(staged.join("rbu.exe"), b"bad").unwrap();
            }
            let script =
                portable_update_script("rbu.zip", &staged, &target, false, 2_000_000_000, &hashes);
            let output = std::process::Command::new(powershell())
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .env("PSModulePath", "")
                .output()
                .unwrap();
            assert_eq!(
                output.status.success(),
                !changed,
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(fs::read(foreign).unwrap(), b"leave alone");
            let status = fs::read_to_string(target.join(".rbu-portable.status")).unwrap();
            assert!(status.ends_with("_cleanup_incomplete"), "{status}");
            for name in ["rbu.exe", "rbu-gui.exe"] {
                assert_eq!(
                    fs::read(target.join(name)).unwrap(),
                    if changed { b"old" } else { b"new" }
                );
            }
        }
    }

    #[test]
    fn portable_handoff_script_uses_dotnet_sha256_without_modules() {
        let mut hashes = std::collections::BTreeMap::new();
        hashes.insert(
            "rbu.exe".to_string(),
            rbu_core::update::sha256_bytes(b"new"),
        );
        let script = portable_update_script(
            "rbu.zip",
            Path::new(r"C:\operation\staged"),
            Path::new(r"C:\Program Files\rbu"),
            false,
            10,
            &hashes,
        );
        assert!(!script.contains("Get-FileHash"));
        assert!(script.contains("[System.Security.Cryptography.SHA256]::Create()"));
        assert!(script.contains("[BitConverter]::ToString($hash).Replace('-', '')"));
    }

    #[test]
    fn locked_second_file_rolls_back_first_then_retry_succeeds() {
        use std::{fs, os::windows::fs::OpenOptionsExt};
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("live");
        fs::create_dir(&target).unwrap();
        let names = ["rbu-gui.exe", "rbu.exe"];
        let mut hashes = std::collections::BTreeMap::new();
        for name in names {
            fs::write(target.join(name), b"before").unwrap();
            hashes.insert(name.to_owned(), rbu_core::update::sha256_bytes(b"after"));
        }
        for scenario in ["locked", "timeout", "success"] {
            let staged = temp.path().join(scenario).join("staged");
            fs::create_dir_all(&staged).unwrap();
            for name in names {
                fs::write(staged.join(name), b"after").unwrap();
            }
            let held = (scenario == "locked").then(|| {
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(target.join("rbu.exe"))
                    .unwrap()
            });
            let mut script =
                portable_update_script("rbu.zip", &staged, &target, false, 2_000_000_000, &hashes);
            if scenario == "timeout" {
                script = script
                    .replace("AddSeconds(60)", "AddSeconds(0)")
                    .replace("2000000000", &std::process::id().to_string());
            }
            let output = std::process::Command::new(powershell())
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output()
                .unwrap();
            drop(held);
            assert_eq!(
                output.status.success(),
                scenario == "success",
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let expected = if scenario == "success" {
                "after"
            } else {
                "before"
            };
            for name in names {
                assert_eq!(fs::read_to_string(target.join(name)).unwrap(), expected);
            }
            assert_eq!(
                fs::read_to_string(target.join(".rbu-portable.status")).unwrap(),
                if scenario == "success" {
                    "applied"
                } else {
                    "not_applied"
                }
            );
        }
    }

    #[test]
    fn portable_identity_rejects_mismatched_metadata() {
        let path = std::env::current_exe().unwrap();
        let arch = rbu_core::update::Arch::detect().unwrap();
        let other = if arch == rbu_core::update::Arch::X86_64 {
            rbu_core::update::Arch::Aarch64
        } else {
            rbu_core::update::Arch::X86_64
        };
        assert!(portable_identity(&path, other, "0.8.0")
            .unwrap_err()
            .contains("architecture"));
        assert!(portable_identity(&path, arch, "999.99.99").is_err());
    }

    #[test]
    fn ps_literal_neutralizes_unicode_single_quotes() {
        let path = Path::new("C:\\Users\\Alice\u{2019}s PC\\rbu");
        let literal = ps_literal(path);
        assert!(!literal.contains('\u{2019}'), "{literal}");
        assert!(literal.contains("[char]0x2019"), "{literal}");
    }

    #[test]
    fn bounded_verifier_kills_hung_process_on_timeout_and_cancel() {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let cmd = PathBuf::from(windows).join("System32").join("cmd.exe");
        let args = [
            OsString::from("/C"),
            OsString::from("ping -n 10 127.0.0.1 >nul"),
        ];

        let never = AtomicBool::new(false);
        let started = Instant::now();
        let timed_out =
            run_command_bounded(&cmd, &args, None, &[], Duration::from_millis(120), &never);
        assert!(
            matches!(timed_out, Err(BoundedCommandError::TimedOut)),
            "{timed_out:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(4));

        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let trigger = std::sync::Arc::clone(&cancel);
        let flipper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            trigger.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let cancelled =
            run_command_bounded(&cmd, &args, None, &[], Duration::from_secs(10), &cancel);
        flipper.join().unwrap();
        assert!(
            matches!(cancelled, Err(BoundedCommandError::Cancelled)),
            "{cancelled:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(4));
    }
}
