use std::fmt;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use serde::Deserialize;

const API_URL: &str =
    "https://api.github.com/repos/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest";
const RELEASES_URL: &str = "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/";
const MAX_BODY_BYTES: u64 = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw
            .strip_prefix('v')
            .or_else(|| raw.strip_prefix('V'))
            .unwrap_or(raw);
        let mut parts = raw.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub latest: Version,
    pub html_url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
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

fn valid_release_url(url: &str) -> bool {
    url.starts_with(RELEASES_URL)
        && !url
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

fn parse_latest(json: &str, current: Version) -> Option<UpdateInfo> {
    let release: Release = serde_json::from_str(json).ok()?;
    if release.draft || release.prerelease || !valid_release_url(&release.html_url) {
        return None;
    }
    let latest = Version::parse(&release.tag_name)?;
    (latest > current).then_some(UpdateInfo {
        latest,
        html_url: release.html_url,
    })
}

fn check(current: Version) -> Option<UpdateInfo> {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(true)
        .user_agent(format!("RBU/{current}"))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let mut response = match agent.get(API_URL).call() {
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
    parse_latest(&body, current)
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

    fn version(raw: &str) -> Version {
        Version::parse(raw).expect("valid version")
    }

    fn release_json(tag: &str, url: &str, draft: bool, prerelease: bool) -> String {
        serde_json::json!({
            "tag_name": tag,
            "html_url": url,
            "draft": draft,
            "prerelease": prerelease,
        })
        .to_string()
    }

    const RELEASE_URL: &str =
        "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/tag/v0.3.0";

    #[test]
    fn parses_versions_with_and_without_prefix() {
        assert_eq!(version("0.2.1"), version("v0.2.1"));
        assert_eq!(version("v0.2.1"), version("V0.2.1"));
    }

    #[test]
    fn compares_numeric_components() {
        assert!(version("0.2.0") < version("0.2.1"));
        assert!(version("0.2.9") < version("0.2.10"));
        assert!(version("0.10.0") > version("0.2.0"));
        assert_eq!(version("0.2.1"), version("0.2.1"));
    }

    #[test]
    fn rejects_malformed_versions() {
        for raw in [
            "",
            "v",
            "0.2",
            "0.2.0.1",
            "0.2.0-beta",
            "0.2.x",
            "abc",
            " 0.2.0",
            "0.2.0 ",
            "0.2.99999999999999999999",
        ] {
            assert!(Version::parse(raw).is_none(), "accepted {raw:?}");
        }
    }

    #[test]
    fn accepts_newer_release() {
        let json = release_json("v0.3.0", RELEASE_URL, false, false);
        let info = parse_latest(&json, version("0.2.1")).expect("newer release");
        assert_eq!(info.latest, version("0.3.0"));
        assert_eq!(info.html_url, RELEASE_URL);
    }

    #[test]
    fn ignores_draft_and_prerelease() {
        let current = version("0.2.1");
        for json in [
            release_json("v0.3.0", RELEASE_URL, true, false),
            release_json("v0.3.0", RELEASE_URL, false, true),
        ] {
            assert!(parse_latest(&json, current).is_none());
        }
    }

    #[test]
    fn ignores_equal_or_older_release() {
        let current = version("0.2.1");
        for tag in ["v0.2.1", "v0.2.0", "v0.1.9"] {
            let json = release_json(tag, RELEASE_URL, false, false);
            assert!(parse_latest(&json, current).is_none(), "accepted {tag}");
        }
    }

    #[test]
    fn rejects_foreign_or_unsafe_urls() {
        let current = version("0.2.1");
        for url in [
            "https://example.com/releases/tag/v0.3.0",
            "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases-evil/tag/v0.3.0",
            "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/tag/v0.3.0\n",
            "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/tag/v0.3.0 extra",
        ] {
            let json = release_json("v0.3.0", url, false, false);
            assert!(parse_latest(&json, current).is_none(), "accepted {url:?}");
        }
    }

    #[test]
    fn rejects_malformed_payload_or_tag() {
        let current = version("0.2.1");
        assert!(parse_latest("not json", current).is_none());
        assert!(parse_latest("{}", current).is_none());
        let json = release_json("0.3", RELEASE_URL, false, false);
        assert!(parse_latest(&json, current).is_none());
    }
}
