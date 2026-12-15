//! Update checking and the verified in-app update flow.

mod apply;
mod download;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use rbu_core::update::{
    detect_install_mode, detect_scope, is_redirect_status, parse_latest_release, resolve_redirect,
    valid_release_url, Arch, InstallMode, InstallScope, MAX_REDIRECT_HOPS, RELEASE_API_URL,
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

/// HTTP client shared by the release check and the download.
pub(crate) fn agent(current: Version) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(true)
        // Redirects are off here: ureq must not chase a hostile `Location`
        // blindly. `get_following_validated_redirects` follows each hop only
        // after the shared core policy vets it against the initial origin.
        .max_redirects(0)
        .user_agent(format!("RBU/{current}"))
        .build();
    ureq::Agent::new_with_config(config)
}

/// Fetch `url`, following redirects only after each hop passes the shared
/// core policy ([`resolve_redirect`]) against the fixed initial origin.
///
/// This is the one redirect policy shared by the release check and the
/// downloads in `download.rs`; non-redirect 3xx statuses (e.g. 304) are
/// returned to the caller rather than followed.
pub(crate) fn get_following_validated_redirects(
    agent: &ureq::Agent,
    url: &str,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut current = url.to_owned();
    let mut followed = 0_usize;
    loop {
        let response = agent
            .get(&current)
            .call()
            .map_err(|error| error.to_string())?;
        if !is_redirect_status(response.status().as_u16()) {
            return Ok(response);
        }
        if followed >= MAX_REDIRECT_HOPS {
            return Err("too many redirects".to_owned());
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| "redirect without a Location header".to_owned())?;
        // The origin stays the initial URL for every hop, matching
        // rbu-win32's `fetch`; `resolve_redirect` also enforces the cap.
        current = resolve_redirect(url, location, followed).map_err(|error| error.to_string())?;
        followed += 1;
    }
}

fn check(current: Version) -> Option<UpdateInfo> {
    let agent = agent(current);
    let mut response = match get_following_validated_redirects(&agent, RELEASE_API_URL) {
        Ok(response) => response,
        Err(error) => {
            tracing::debug!(%error, "update check failed");
            return None;
        }
    };
    let body = match response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
    {
        Ok(body) => body,
        Err(error) => {
            tracing::debug!(%error, "update check body read failed");
            return None;
        }
    };
    parse_latest_release(&body, current)
}

pub fn spawn_check(ctx: egui::Context) -> Receiver<UpdateInfo> {
    let (tx, rx) = channel();
    let current = current_version();
    std::thread::spawn(move || {
        if let Some(info) = check(current) {
            if tx.send(info).is_ok() {
                ctx.request_repaint();
            }
        }
    });
    rx
}

pub fn open_release(ctx: &egui::Context, url: &str) {
    if !valid_release_url(url) {
        tracing::debug!("refusing to open invalid release URL");
        return;
    }
    ctx.open_url(egui::OpenUrl::new_tab(url));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_agent_never_follows_redirects_on_its_own() {
        assert_eq!(
            agent(current_version()).config().max_redirects(),
            0,
            "blind redirect following must stay off"
        );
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
