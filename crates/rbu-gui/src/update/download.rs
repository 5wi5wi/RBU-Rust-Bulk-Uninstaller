//! Streaming download with the mandatory SHA-256 gate.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rbu_core::update::{
    expected_digest, is_trusted_download_url, parse_checksums, select_assets, InstallScope,
    Sha256Digest, UpdatePlan,
};

use super::{current_version, UpdateInfo, UpdateTarget};

/// A release check caps the manifest; a checksum file is never large.
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const CHUNK: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);
/// Redirect hops a download may take before it is refused.
const MAX_REDIRECTS: usize = 5;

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

    // Staging lives under %LOCALAPPDATA%\rbu, not the machine-shared %TEMP%,
    // and the folder name carries a per-call token so a squatter cannot
    // pre-create it (or a junction) ahead of the download.
    let staging_root = rbu_core::staging::staging_root()
        .ok_or_else(|| failed("could not resolve %LOCALAPPDATA% for update staging"))?;
    let temp_dir =
        rbu_core::staging::create_staged_dir(&staging_root, &format!("rbu-update-{version}"))
            .map_err(|error| {
                failed(format!(
                    "could not create the update staging folder: {error}"
                ))
            })?;

    let payload = temp_dir.join(&file_name);
    let agent = download_agent();
    let actual = download_file(
        &agent,
        &plan.download.browser_download_url,
        &payload,
        cancel,
        &mut progress,
    )?;
    ensure_not_cancelled(cancel, &payload)?;

    // Any unverified byte is deleted, including the manifest being unusable.
    if let Err(error) = verify_download(&agent, &plan, &payload, &file_name, &actual) {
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
    actual: &str,
) -> Result<(), PrepareError> {
    let expected = expected_digest_from(agent, plan, file_name)?;
    verify_hashed(payload, file_name, &expected, actual)
}

fn expected_digest_from(
    agent: &ureq::Agent,
    plan: &UpdatePlan,
    file_name: &str,
) -> Result<String, PrepareError> {
    let mut response = get_trusted(agent, &plan.checksums.browser_download_url)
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
        // Redirects are followed by `get_trusted`, which vets every hop. With
        // automatic following on, ureq would chase a hostile `Location` first.
        .max_redirects(0)
        .user_agent(format!("RBU/{}", current_version()))
        .build();
    ureq::Agent::new_with_config(config)
}

/// Fetch `url`, vetting every redirect hop before it is followed.
fn get_trusted(
    agent: &ureq::Agent,
    url: &str,
) -> Result<ureq::http::Response<ureq::Body>, PrepareError> {
    let mut url = url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        let response = agent
            .get(&url)
            .call()
            .map_err(|error| failed(format!("download failed: {error}")))?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| failed("redirect without a Location header"))?;
        url = redirect_target(&url, location)?;
    }
    Err(failed("too many redirects"))
}

/// Resolve one redirect hop, refusing anything that is not an HTTPS URL on a
/// release host.
///
/// An absolute-path location keeps the current origin. Relative, plaintext,
/// protocol-relative and userinfo-carrying locations are refused before any
/// request is made for them.
fn redirect_target(current: &str, location: &str) -> Result<String, PrepareError> {
    let candidate = if location.starts_with("https://") {
        location.to_owned()
    } else if location.starts_with('/') && !location.starts_with("//") {
        let origin: Vec<&str> = current.split('/').take(3).collect();
        format!("{}{location}", origin.join("/"))
    } else {
        return Err(failed(format!(
            "refusing a redirect to the non-absolute location {location:?}"
        )));
    };
    if !is_trusted_download_url(&candidate) {
        return Err(failed(format!(
            "refusing a redirect to an untrusted host: {candidate}"
        )));
    }
    Ok(candidate)
}

fn download_file(
    agent: &ureq::Agent,
    url: &str,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64, u64),
) -> Result<String, PrepareError> {
    let mut response = get_trusted(agent, url)?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let mut reader = response.body_mut().as_reader();
    copy_and_hash(&mut reader, path, cancel, progress, total)
}

/// Copy `reader` into `path`, hashing each chunk as it is written so the
/// archive never has to be read back from disk to verify it.
fn copy_and_hash(
    reader: &mut impl Read,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64, u64),
    total: u64,
) -> Result<String, PrepareError> {
    let mut file = File::create(path)
        .map_err(|error| failed(format!("could not write {}: {error}", path.display())))?;
    let mut digest = Sha256Digest::new();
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
        digest.update(&buffer[..read]);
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
    Ok(digest.finish_hex())
}

fn ensure_not_cancelled(cancel: &AtomicBool, path: &Path) -> Result<(), PrepareError> {
    if !cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    Err(PrepareError::Cancelled)
}

/// Compare a digest already computed while streaming the file to disk.
fn verify_hashed(
    path: &Path,
    file_name: &str,
    expected: &str,
    actual: &str,
) -> Result<(), PrepareError> {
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
        use rbu_core::update::sha256_file;

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        std::fs::write(&path, b"release bytes").expect("write payload");
        let expected = sha256_file(&path).expect("digest");

        verify_hashed(&path, "rbu.zip", &expected, &expected).expect("matching digest");
        assert!(path.exists(), "a verified file must stay");

        let error =
            verify_hashed(&path, "rbu.zip", &"0".repeat(64), &expected).expect_err("mismatch");
        assert!(
            matches!(&error, PrepareError::Failed(message) if message.contains("SHA-256 mismatch"))
        );
        assert!(!path.exists(), "an unverified file must be deleted");
    }

    #[test]
    fn streaming_hash_matches_the_file_digest() {
        use rbu_core::update::sha256_file;

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        let bytes = b"streamed release bytes".repeat(1024);
        let total = bytes.len() as u64;
        let mut reader = std::io::Cursor::new(bytes);
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};

        let actual = copy_and_hash(&mut reader, &path, &cancel, &mut progress, total)
            .expect("streaming hash");

        assert_eq!(actual, sha256_file(&path).expect("read-back digest"));
        assert!(path.exists(), "a hashed payload stays until verified");
    }

    #[test]
    fn streaming_digest_mismatch_deletes_the_payload() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        let mut reader = std::io::Cursor::new(b"release bytes".to_vec());
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};
        let actual =
            copy_and_hash(&mut reader, &path, &cancel, &mut progress, 13).expect("streaming hash");

        let error =
            verify_hashed(&path, "rbu.zip", &"0".repeat(64), &actual).expect_err("mismatch");
        assert!(
            matches!(&error, PrepareError::Failed(message) if message.contains("SHA-256 mismatch"))
        );
        assert!(!path.exists(), "an unverified payload must be deleted");
    }

    #[test]
    fn streaming_cancel_deletes_the_partial_payload() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        let mut reader = std::io::Cursor::new(vec![7u8; 4096]);
        let cancel = AtomicBool::new(true);
        let mut progress = |_, _| {};

        let error =
            copy_and_hash(&mut reader, &path, &cancel, &mut progress, 4096).expect_err("cancelled");

        assert!(matches!(error, PrepareError::Cancelled));
        assert!(!path.exists(), "a cancelled payload must be deleted");
    }

    const RELEASE_URL: &str =
        "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip";

    #[test]
    fn refuses_redirects_to_untrusted_targets() {
        for location in [
            "http://github.com/5wi5wi/rbu/releases/download/rbu.zip",
            "https://evil.example/rbu.zip",
            "https://github.com.evil.example/rbu.zip",
            "https://user@github.com/rbu.zip",
            "https://github.com:8443/rbu.zip",
            "//evil.example/rbu.zip",
            "../../etc/passwd",
            "rbu.zip",
            "",
        ] {
            let error = redirect_target(RELEASE_URL, location)
                .expect_err(&format!("accepted {location:?}"));
            assert!(matches!(error, PrepareError::Failed(_)), "{error}");
        }
    }

    #[test]
    fn the_download_agent_never_follows_redirects_on_its_own() {
        assert_eq!(
            download_agent().config().max_redirects(),
            0,
            "blind redirect following must stay off"
        );
    }

    #[test]
    fn follows_redirects_to_trusted_release_hosts() {
        assert_eq!(
            redirect_target(RELEASE_URL, "https://objects.githubusercontent.com/asset/1")
                .expect("trusted hop"),
            "https://objects.githubusercontent.com/asset/1"
        );
        assert_eq!(
            redirect_target(
                RELEASE_URL,
                "/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip"
            )
            .expect("same-origin hop"),
            "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip"
        );
    }
}
