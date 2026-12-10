//! Streaming download with the mandatory SHA-256 gate.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rbu_core::update::{
    expected_digest, parse_checksums, select_assets, sha256_file, InstallScope, UpdatePlan,
};

use super::{current_version, UpdateInfo, UpdateTarget};

/// A release check caps the manifest; a checksum file is never large.
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const CHUNK: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

#[derive(Debug)]
pub enum PrepareError {
    /// The user asked to stop; nothing was verified or kept.
    Cancelled,
    Failed(String),
}

impl fmt::Display for PrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "Update cancelled"),
            Self::Failed(message) => write!(f, "{message}"),
        }
    }
}

/// A verified download that is ready to be applied.
#[derive(Clone, Debug)]
pub struct PreparedUpdate {
    pub plan: UpdatePlan,
    pub scope: InstallScope,
    pub target_dir: PathBuf,
    pub temp_dir: PathBuf,
    /// Verified installer or portable archive.
    pub payload: PathBuf,
}

impl PreparedUpdate {
    pub fn staged_dir(&self) -> PathBuf {
        self.temp_dir.join("staged")
    }
}

/// Download, checksum and stage the release asset for this copy.
///
/// Runs off the UI thread. Emits throttled byte progress through `progress`,
/// honours `cancel` between chunks, and leaves no unverified file behind.
pub fn prepare(
    info: &UpdateInfo,
    target: &UpdateTarget,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<PreparedUpdate, PrepareError> {
    let version = info.latest.to_string();
    let plan = plan_for(info, target, &version)?;
    let file_name = asset_file_name(&plan)?;

    let temp_dir = std::env::temp_dir().join(format!("rbu-update-{version}"));
    // A previous run may have left a partial archive behind.
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir)
        .map_err(|error| failed(format!("could not create {}: {error}", temp_dir.display())))?;

    let payload = temp_dir.join(&file_name);
    let agent = download_agent();
    download_file(
        &agent,
        &plan.download.browser_download_url,
        &payload,
        cancel,
        &mut progress,
    )?;
    ensure_not_cancelled(cancel, &payload)?;

    // Any unverified byte is deleted, including the manifest being unusable.
    if let Err(error) = verify_download(&agent, &plan, &payload, &file_name) {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(error);
    }
    ensure_not_cancelled(cancel, &payload)?;

    Ok(PreparedUpdate {
        plan,
        scope: target.scope,
        target_dir: target.dir.clone(),
        temp_dir,
        payload,
    })
}

fn plan_for(
    info: &UpdateInfo,
    target: &UpdateTarget,
    version: &str,
) -> Result<UpdatePlan, PrepareError> {
    select_assets(&info.assets, version, target.arch, target.mode.asset_kind())
        .map_err(|error| failed(error.to_string()))
}

/// The asset name is used as a file name, so it must not carry a path.
fn asset_file_name(plan: &UpdatePlan) -> Result<String, PrepareError> {
    let name = plan.download.name.as_str();
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.chars().any(char::is_control)
    {
        return Err(failed(format!("unexpected asset name {name:?}")));
    }
    Ok(name.to_owned())
}

fn verify_download(
    agent: &ureq::Agent,
    plan: &UpdatePlan,
    payload: &Path,
    file_name: &str,
) -> Result<(), PrepareError> {
    let expected = expected_digest_from(agent, plan, file_name)?;
    verify_digest(payload, file_name, &expected)
}

fn expected_digest_from(
    agent: &ureq::Agent,
    plan: &UpdatePlan,
    file_name: &str,
) -> Result<String, PrepareError> {
    let mut response = agent
        .get(&plan.checksums.browser_download_url)
        .call()
        .map_err(|error| failed(format!("could not download SHA256SUMS.txt: {error}")))?;
    let manifest = response
        .body_mut()
        .with_config()
        .limit(MAX_MANIFEST_BYTES)
        .read_to_string()
        .map_err(|error| failed(format!("could not read SHA256SUMS.txt: {error}")))?;
    let entries = parse_checksums(&manifest);
    expected_digest(&entries, file_name)
        .map(str::to_owned)
        .ok_or_else(|| {
            failed(format!(
                "SHA256SUMS.txt does not list {file_name}; refusing to install an unverified download"
            ))
        })
}

fn download_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .http_status_as_error(true)
        .user_agent(format!("RBU/{}", current_version()))
        .build();
    ureq::Agent::new_with_config(config)
}

fn download_file(
    agent: &ureq::Agent,
    url: &str,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64, u64),
) -> Result<(), PrepareError> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| failed(format!("download failed: {error}")))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let mut reader = response.body_mut().as_reader();
    let mut file = File::create(path)
        .map_err(|error| failed(format!("could not write {}: {error}", path.display())))?;
    let mut buffer = vec![0_u8; CHUNK];
    let mut downloaded = 0_u64;
    let mut last_emit = Instant::now();
    progress(0, total);

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(PrepareError::Cancelled);
        }
        let read = match reader.read(&mut buffer) {
            Ok(read) => read,
            Err(error) => {
                drop(file);
                let _ = fs::remove_file(path);
                return Err(failed(format!("download interrupted: {error}")));
            }
        };
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| failed(format!("could not write {}: {error}", path.display())))?;
        downloaded += read as u64;
        if last_emit.elapsed() >= PROGRESS_INTERVAL {
            last_emit = Instant::now();
            progress(downloaded, total);
        }
    }
    file.flush()
        .map_err(|error| failed(format!("could not write {}: {error}", path.display())))?;
    // Final tick also tells the UI the download stage is over.
    progress(downloaded, total);
    Ok(())
}

fn ensure_not_cancelled(cancel: &AtomicBool, path: &Path) -> Result<(), PrepareError> {
    if !cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    Err(PrepareError::Cancelled)
}

/// Mandatory integrity gate: the downloaded bytes must hash to the manifest entry.
fn verify_digest(path: &Path, file_name: &str, expected: &str) -> Result<(), PrepareError> {
    let actual = sha256_file(path)
        .map_err(|error| failed(format!("could not hash {file_name}: {error}")))?;
    if actual == expected {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    Err(failed(format!(
        "SHA-256 mismatch for {file_name}: expected {expected}, got {actual}. \
         The download was deleted and nothing was installed."
    )))
}

fn failed(message: impl Into<String>) -> PrepareError {
    PrepareError::Failed(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_asset_names_that_carry_a_path() {
        let plan = |name: &str| UpdatePlan {
            version: "0.4.0".to_owned(),
            arch: rbu_core::update::Arch::X86_64,
            kind: rbu_core::update::AssetKind::Installer,
            download: rbu_core::update::ReleaseAsset {
                name: name.to_owned(),
                browser_download_url: "https://github.com/5wi5wi/rbu/releases/download/v0.4.0/x"
                    .to_owned(),
            },
            checksums: rbu_core::update::ReleaseAsset {
                name: "SHA256SUMS.txt".to_owned(),
                browser_download_url:
                    "https://github.com/5wi5wi/rbu/releases/download/v0.4.0/SHA256SUMS.txt"
                        .to_owned(),
            },
        };
        assert!(asset_file_name(&plan("rbu-0.4.0-x86_64-setup.exe")).is_ok());
        for name in [
            "../../evil.exe",
            "sub/evil.exe",
            "sub\\evil.exe",
            "",
            "evil\0.exe",
        ] {
            assert!(asset_file_name(&plan(name)).is_err(), "accepted {name:?}");
        }
    }

    #[test]
    fn cancelled_downloads_report_as_cancelled() {
        let cancel = AtomicBool::new(true);
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("partial.bin");
        std::fs::write(&path, b"partial").expect("write partial");
        assert!(matches!(
            ensure_not_cancelled(&cancel, &path),
            Err(PrepareError::Cancelled)
        ));
        assert!(!path.exists(), "cancelled download must be deleted");
    }

    #[test]
    fn matching_digest_passes_and_a_mismatch_deletes_the_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        std::fs::write(&path, b"release bytes").expect("write payload");
        let expected = sha256_file(&path).expect("digest");

        verify_digest(&path, "rbu.zip", &expected).expect("matching digest");
        assert!(path.exists(), "a verified file must stay");

        let error = verify_digest(&path, "rbu.zip", &"0".repeat(64)).expect_err("mismatch");
        assert!(
            matches!(&error, PrepareError::Failed(message) if message.contains("SHA-256 mismatch"))
        );
        assert!(!path.exists(), "an unverified file must be deleted");
    }
}
