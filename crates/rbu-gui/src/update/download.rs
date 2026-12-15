//! Streaming download with the mandatory SHA-256 gate.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rbu_core::update::{
    expected_digest, parse_checksums, select_assets, InstallScope, Sha256Digest, UpdatePlan,
};

use super::{current_version, get_following_validated_redirects, UpdateInfo, UpdateTarget};

/// A release check caps the manifest; a checksum file is never large.
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const CHUNK: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);
/// An installer or portable archive is capped so a broken server cannot fill the disk.
const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;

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

/// Removes the staging directory on drop unless [`keep`](Self::keep) was
/// called, so every early return in `prepare` cleans up while a verified
/// payload survives.
struct StagingGuard {
    dir: PathBuf,
    armed: bool,
}

impl StagingGuard {
    fn new(dir: PathBuf) -> Self {
        Self { dir, armed: true }
    }

    /// Disarm the guard: the caller owns the directory now.
    fn keep(mut self) {
        self.armed = false;
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_dir_all(&self.dir);
        }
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
    // From here every `?`/early return drops the guard and removes the
    // staging directory; only the verified success path below disarms it.
    let staging_guard = StagingGuard::new(temp_dir.clone());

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

    // Any unverified byte is deleted, including the manifest being unusable:
    // returning the error drops `staging_guard`, which removes `temp_dir`.
    verify_download(&agent, &plan, &payload, &file_name, &actual)?;
    ensure_not_cancelled(cancel, &payload)?;

    staging_guard.keep();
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
    let mut response =
        get_following_validated_redirects(agent, &plan.checksums.browser_download_url)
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
        // Redirects are followed by `get_following_validated_redirects`, which
        // vets every hop against the shared core policy. With automatic
        // following on, ureq would chase a hostile `Location` first.
        .max_redirects(0)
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
) -> Result<String, PrepareError> {
    let mut response = get_following_validated_redirects(agent, url)
        .map_err(|error| failed(format!("download failed: {error}")))?;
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
    copy_and_hash_with_limit(reader, path, cancel, progress, total, MAX_ASSET_BYTES)
}

/// [`copy_and_hash`] with an explicit byte cap, enforced against the bytes
/// actually read (never `content-length`) before the offending chunk is
/// written. Every error/cancel path closes the file and deletes it.
fn copy_and_hash_with_limit(
    reader: &mut impl Read,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64, u64),
    total: u64,
    max_bytes: u64,
) -> Result<String, PrepareError> {
    let mut file = File::create(path)
        .map_err(|error| failed(format!("could not write {}: {error}", path.display())))?;
    let mut digest = Sha256Digest::new();
    let mut buffer = vec![0_u8; CHUNK];
    let mut downloaded = 0_u64;
    let mut last_emit = Instant::now();

    // Run to completion first so the cleanup below drops `file` before
    // removing the partial payload on every error path (read, write, flush,
    // over-limit and cancel alike).
    let result = (|| -> Result<(), PrepareError> {
        progress(0, total);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(PrepareError::Cancelled);
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|error| failed(format!("download interrupted: {error}")))?;
            if read == 0 {
                break;
            }
            if read as u64 > max_bytes.saturating_sub(downloaded) {
                return Err(failed(format!(
                    "download exceeds the {max_bytes} byte limit; \
                     refusing to keep a partial file"
                )));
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
        Ok(())
    })();
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(error);
    }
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
    use rbu_core::update::resolve_redirect;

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

    #[test]
    fn payload_over_the_byte_limit_is_rejected_and_deleted() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        let mut reader = std::io::Cursor::new(vec![7u8; 16]);
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};

        let error = copy_and_hash_with_limit(&mut reader, &path, &cancel, &mut progress, 16, 8)
            .expect_err("over-limit payload must be rejected");

        assert!(
            matches!(&error, PrepareError::Failed(message) if message.contains("8 byte limit")),
            "{error}"
        );
        assert!(!path.exists(), "an over-limit payload must be deleted");
    }

    #[test]
    fn payload_exactly_at_the_byte_limit_is_accepted_and_hashed() {
        use rbu_core::update::sha256_file;

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        let bytes = vec![7u8; 16];
        let total = bytes.len() as u64;
        let mut reader = std::io::Cursor::new(bytes);
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};

        let actual =
            copy_and_hash_with_limit(&mut reader, &path, &cancel, &mut progress, total, total)
                .expect("exactly-at-limit payload");

        assert_eq!(actual, sha256_file(&path).expect("read-back digest"));
        assert!(path.exists(), "an at-limit payload stays until verified");
    }

    #[test]
    fn read_error_deletes_the_partial_payload() {
        struct PartialThenFail {
            sent: bool,
        }
        impl Read for PartialThenFail {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if self.sent {
                    return Err(std::io::Error::other("read blew up"));
                }
                self.sent = true;
                buffer[..3].copy_from_slice(b"abc");
                Ok(3)
            }
        }

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rbu.zip");
        let mut reader = PartialThenFail { sent: false };
        let cancel = AtomicBool::new(false);
        let mut progress = |_, _| {};

        let error =
            copy_and_hash(&mut reader, &path, &cancel, &mut progress, 16).expect_err("read error");

        assert!(
            matches!(&error, PrepareError::Failed(message) if message.contains("download interrupted")),
            "{error}"
        );
        assert!(!path.exists(), "a partial payload must be deleted");
    }

    #[test]
    fn staging_guard_removes_its_directory_on_drop() {
        let dir = tempfile::tempdir().expect("temp dir");
        let staging = dir.path().join("staging");
        std::fs::create_dir_all(&staging).expect("staging dir");

        {
            let _guard = StagingGuard::new(staging.clone());
            assert!(staging.exists());
        }

        assert!(
            !staging.exists(),
            "an armed guard must remove its directory"
        );
    }

    #[test]
    fn kept_staging_guard_leaves_its_directory() {
        let dir = tempfile::tempdir().expect("temp dir");
        let staging = dir.path().join("staging");
        std::fs::create_dir_all(&staging).expect("staging dir");

        StagingGuard::new(staging.clone()).keep();

        assert!(staging.exists(), "a kept guard must leave its directory");
    }

    #[test]
    fn cancellation_flow_removes_the_staging_directory() {
        let dir = tempfile::tempdir().expect("temp dir");
        let staging = dir.path().join("staging");
        std::fs::create_dir_all(&staging).expect("staging dir");

        let result = (|| -> Result<(), PrepareError> {
            let _guard = StagingGuard::new(staging.clone());
            let cancel = AtomicBool::new(true);
            ensure_not_cancelled(&cancel, &staging.join("payload.bin"))?;
            Ok(())
        })();

        assert!(matches!(result, Err(PrepareError::Cancelled)));
        assert!(!staging.exists(), "a cancelled flow must remove staging");
    }

    const RELEASE_URL: &str =
        "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip";

    // The GUI deliberately follows the shared core policy: only absolute
    // HTTPS locations on trusted or same-origin hosts are accepted, so
    // relative same-origin paths (accepted by the old GUI resolver) are now
    // refused before any request is made for them.
    #[test]
    fn refuses_redirects_to_untrusted_targets() {
        for location in [
            "http://github.com/5wi5wi/rbu/releases/download/rbu.zip",
            "https://evil.example/rbu.zip",
            "https://github.com.evil.example/rbu.zip",
            "https://user@github.com/rbu.zip",
            "https://github.com:8443/rbu.zip",
            "//evil.example/rbu.zip",
            "//objects.githubusercontent.com/asset/1",
            "/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip",
            "../../etc/passwd",
            "rbu.zip",
            "",
        ] {
            resolve_redirect(RELEASE_URL, location, 0)
                .expect_err(&format!("accepted {location:?}"));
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
    fn accepts_absolute_same_origin_and_trusted_redirect_targets() {
        assert_eq!(
            resolve_redirect(
                RELEASE_URL,
                "https://objects.githubusercontent.com/asset/1",
                0
            )
            .expect("trusted hop"),
            "https://objects.githubusercontent.com/asset/1"
        );
        assert_eq!(
            resolve_redirect(
                RELEASE_URL,
                "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip",
                0,
            )
            .expect("absolute same-origin hop"),
            "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/download/v0.4.0/rbu.zip"
        );
    }
}
