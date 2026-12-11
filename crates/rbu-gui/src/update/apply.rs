//! Applying a verified update to the running copy.

use std::fs;

use rbu_core::update::{extract_zip, AssetKind};
use rbu_win32::UpdateLaunchError;

use super::PreparedUpdate;

/// Start the update that replaces this copy.
///
/// The caller must flush state and exit afterwards: the installer replaces the
/// binaries it owns, and the portable helper waits for this process to end
/// before it copies over locked executables.
pub fn apply_update(prepared: &PreparedUpdate, elevated: bool) -> Result<(), String> {
    match prepared.plan.kind {
        AssetKind::Installer => launch_installer(prepared, elevated),
        AssetKind::Portable => launch_portable(prepared, elevated),
    }
}

/// Wording for a failed handoff. A dismissed UAC prompt is a retryable state, not
/// a dead end, so it says so explicitly.
pub(crate) fn launch_error_message(error: UpdateLaunchError) -> String {
    match error {
        UpdateLaunchError::Cancelled => {
            "Administrator approval was cancelled. Choose Retry to install the update.".to_owned()
        }
        UpdateLaunchError::Failed(message) => message,
    }
}

fn launch_installer(prepared: &PreparedUpdate, elevated: bool) -> Result<(), String> {
    // rbu-win32 owns the decision: an all-users update from an unelevated process
    // goes through ShellExecuteExW + `runas` so Windows raises the UAC prompt
    // instead of CreateProcess failing with ERROR_ELEVATION_REQUIRED.
    rbu_win32::launch_installer_checked(&prepared.payload, prepared.scope, elevated)
        .map(drop)
        .map_err(launch_error_message)
}

fn launch_portable(prepared: &PreparedUpdate, elevated: bool) -> Result<(), String> {
    if prepared.scope == rbu_core::update::InstallScope::Machine && !elevated {
        return Err(
            "This copy lives under Program Files. Restart RBU as administrator to update it."
                .to_owned(),
        );
    }
    let staged = prepared.staged_dir();
    let _ = fs::remove_dir_all(&staged);
    fs::create_dir_all(&staged)
        .map_err(|error| format!("could not create {}: {error}", staged.display()))?;
    extract_zip(&prepared.payload, &staged)
        .map_err(|error| format!("could not unpack the update archive: {error}"))?;
    let gui = prepared.target_dir.join("rbu-gui.exe");
    rbu_win32::spawn_portable_update(&staged, &prepared.target_dir, &gui, std::process::id())
        .map(drop)
        .map_err(|error| format!("could not start the file update: {error}"))
}

#[cfg(test)]
mod tests {
    use super::launch_error_message;
    use rbu_win32::UpdateLaunchError;

    #[test]
    fn a_cancelled_prompt_is_retryable_not_fatal() {
        let message = launch_error_message(UpdateLaunchError::Cancelled);
        assert!(message.contains("cancelled"));
        assert!(
            message.contains("Retry"),
            "the update modal must offer a retry: {message}"
        );
    }

    #[test]
    fn other_failures_keep_their_detail() {
        assert_eq!(
            launch_error_message(UpdateLaunchError::Failed("could not start".into())),
            "could not start"
        );
    }
}
