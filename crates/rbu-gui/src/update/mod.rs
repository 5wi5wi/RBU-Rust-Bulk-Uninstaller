//! Update checking and the verified in-app update flow.

mod apply;
mod download;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use rbu_core::update::{
    detect_install_mode, detect_scope, parse_latest_release, valid_release_url, Arch, InstallMode,
    InstallScope, RELEASE_API_URL,
};
pub use rbu_core::update::{UpdateInfo, Version};

pub use apply::apply_update;
pub use download::{prepare, PrepareError, PreparedUpdate};

const MAX_BODY_BYTES: u64 = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Where this copy lives, which decides what an update replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateTarget {
    pub arch: Arch,
    pub mode: InstallMode,
    pub scope: InstallScope,
    pub dir: PathBuf,
}

impl UpdateTarget {
    /// Short label for the modal, e.g. `Installer (x64)`.
    pub fn label(&self) -> String {
        format!(
            "{} ({})",
            match self.mode {
                InstallMode::Installed => "Installer",
                InstallMode::Portable => "Portable",
            },
            match self.arch {
                Arch::X86_64 => "x64",
                Arch::Aarch64 => "ARM64",
            }
        )
    }
}

/// Detect architecture, install mode and install scope of this copy.
pub fn detect_target() -> Result<UpdateTarget, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("could not locate rbu-gui.exe: {error}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "rbu-gui.exe has no parent folder".to_owned())?
        .to_path_buf();
    let arch = Arch::detect().map_err(|error| error.to_string())?;
    let mode = detect_install_mode(&dir);
    let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    let root_refs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    let scope = detect_scope(&dir, &root_refs);
    Ok(UpdateTarget {
        arch,
        mode,
        scope,
        dir,
    })
}

pub fn current_version() -> Version {
    #[cfg(debug_assertions)]
    if let Some(overridden) = std::env::var("RBU_TEST_CURRENT_VERSION")
        .ok()
        .and_then(|raw| Version::parse(&raw))
    {
        return overridden;
    }
    Version::parse(env!("CARGO_PKG_VERSION")).expect("rbu-gui version is valid SemVer")
}

pub type CheckResult = Result<Option<UpdateInfo>, String>;
fn check(current: Version) -> CheckResult {
    let body = rbu_win32::http::http_get(
        RELEASE_API_URL,
        &format!("RBU/{current}"),
        TIMEOUT,
        MAX_BODY_BYTES,
    )
    .map_err(|error| format!("Update transport error: {error}"))?;
    let text =
        std::str::from_utf8(&body).map_err(|_| "Invalid UTF-8 release response".to_string())?;
    parse_latest_release(text, current).map_err(|e| format!("Update check failed: {e}"))
}

pub fn spawn_check(ctx: egui::Context) -> Receiver<CheckResult> {
    let (tx, rx) = channel();
    let errors = tx.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("rbu-update".into())
        .spawn(move || {
            if tx.send(check(current_version())).is_ok() {
                ctx.request_repaint();
            }
        })
    {
        let _ = errors.send(Err(format!("Update check unavailable: {error}")));
    }
    rx
}

/// Return true when the UI should show clipboard confirmation.
pub fn open_release(ctx: &egui::Context, url: &str) -> bool {
    use rbu_core::ports::ElevationService;
    dispatch_release(ctx, url, rbu_win32::Win32Elevation::new().is_elevated())
}

fn dispatch_release(ctx: &egui::Context, url: &str, elevated: bool) -> bool {
    if !valid_release_url(url) {
        tracing::debug!("refusing to open invalid release URL");
        return false;
    }
    if elevated {
        ctx.copy_text(url.to_owned());
    } else {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    elevated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_link_copies_only_valid_urls_when_elevated() {
        let url = "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/tag/v0.9.1";
        for elevated in [true, false] {
            let ctx = egui::Context::default();
            let output = ctx.run_ui(Default::default(), |ui| {
                let ctx = ui.ctx();
                assert!(!dispatch_release(ctx, "https://invalid.example", elevated));
                assert_eq!(dispatch_release(ctx, url, elevated), elevated);
            });
            let commands = output.platform_output.commands;
            assert_eq!(commands.len(), 1);
            if elevated {
                assert!(matches!(&commands[0],egui::OutputCommand::CopyText(text) if text==url));
            } else {
                assert!(
                    matches!(&commands[0],egui::OutputCommand::OpenUrl(target) if target.url==url)
                );
            }
        }
    }

    #[test]
    fn target_labels_name_the_install_mode_and_architecture() {
        let target = |mode, arch| UpdateTarget {
            arch,
            mode,
            scope: InstallScope::PerUser,
            dir: PathBuf::from(r"C:\RBU"),
        };
        assert_eq!(
            target(InstallMode::Installed, Arch::X86_64).label(),
            "Installer (x64)"
        );
        assert_eq!(
            target(InstallMode::Portable, Arch::Aarch64).label(),
            "Portable (ARM64)"
        );
    }
}
