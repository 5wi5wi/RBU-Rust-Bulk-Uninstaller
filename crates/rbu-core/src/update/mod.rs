//! Update planning that does not touch the network.
//!
//! Everything here is pure or plain filesystem work, so the asset rules, the
//! `SHA256SUMS.txt` grammar and the archive path checks can be tested without a
//! release being published.

mod archive;
mod assets;
mod checksums;
mod digest;

pub use archive::{extract_zip, is_safe_entry_path, staging_target, ExtractError, ExtractSummary};
pub use assets::{
    asset_name, detect_install_mode, detect_scope, is_trusted_download_url, select_assets, Arch,
    AssetKind, InstallMode, InstallScope, PlanError, ReleaseAsset, UpdatePlan, CHECKSUMS_ASSET,
};
pub use checksums::{expected_digest, parse_checksums};
pub use digest::{sha256_file, Sha256Digest};
