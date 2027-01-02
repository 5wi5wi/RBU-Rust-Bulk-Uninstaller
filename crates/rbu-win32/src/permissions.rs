//! Conservative policy for user restores and SYSTEM boot-time operations.
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Security::{
    GetFileSecurityW, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
};

fn descriptor(path: &Path, acl: bool) -> Option<Vec<u8>> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let info = OWNER_SECURITY_INFORMATION.0 | if acl { DACL_SECURITY_INFORMATION.0 } else { 0 };
    let mut needed = 0;
    let mut buf = vec![0u32; 128];
    loop {
        let size = (buf.len() * 4) as u32;
        // SAFETY: NUL terminated path and DWORD-aligned writable buffer of size bytes.
        let ok = unsafe {
            GetFileSecurityW(
                PCWSTR(wide.as_ptr()),
                info,
                Some(PSECURITY_DESCRIPTOR(buf.as_mut_ptr().cast())),
                size,
                &mut needed,
            )
        };
        if ok.as_bool() {
            return Some(
                buf.into_iter()
                    .flat_map(u32::to_le_bytes)
                    .take(needed as usize)
                    .collect(),
            );
        }
        if needed <= size || needed > 128 * 1024 {
            return None;
        }
        buf.resize((needed as usize).div_ceil(4), 0);
    }
}

fn word(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?) as usize)
}
fn dword(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

// GetFileSecurity returns SECURITY_DESCRIPTOR_RELATIVE with offsets from byte zero.
fn owner(data: &[u8]) -> Option<String> {
    let offset = dword(data, 4)? as usize;
    if word(data, 2)? & 0x8000 == 0 || offset < 20 {
        return None;
    }
    crate::startup::format_sid(data.get(offset..)?)
}

pub(crate) fn owner_sid(path: &Path) -> Option<String> {
    owner(&descriptor(path, false)?)
}

fn trusted(sid: &str) -> bool {
    matches!(
        sid,
        "S-1-5-18"
            | "S-1-5-32-544"
            | "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"
    )
}

fn safe_grant(sid: &str, mask: u32, volume_root: bool) -> bool {
    // Generic write/all, WRITE_OWNER, WRITE_DAC, DELETE, FILE_DELETE_CHILD.
    // Creating siblings at the drive root doesn't allow replacing Program Files.
    let unsafe_mask = 0x500d_0040 | if volume_root { 0 } else { 0x116 };
    trusted(sid) || mask & unsafe_mask == 0
}

fn protected(data: &[u8], volume_root: bool) -> Option<bool> {
    let offset = dword(data, 16)? as usize;
    if !trusted(&owner(data)?) || word(data, 2)? & 4 == 0 || offset < 20 {
        return Some(false);
    }
    let acl = data.get(offset..)?;
    let mut entries = acl.get(8..word(acl, 2)?)?;
    for _ in 0..word(acl, 4)? {
        let size = word(entries, 2)?;
        let ace = entries.get(..size)?;
        entries = entries.get(size..)?;
        // Ignore inherit-only and deny ACEs. Reject unfamiliar grants.
        if ace.get(1)? & 8 != 0 || ace[0] == 1 {
            continue;
        }
        if ace[0] != 0
            || !safe_grant(
                &crate::startup::format_sid(ace.get(8..)?)?,
                dword(ace, 4)?,
                volume_root,
            )
        {
            return Some(false);
        }
    }
    Some(true)
}

pub(crate) fn protected_chain(path: &Path) -> bool {
    path.ancestors().all(|p| {
        descriptor(p, true).and_then(|d| protected(&d, p.parent().is_none())) == Some(true)
    })
}

#[test]
fn r08_read_only_grants_and_inherited_write() {
    assert!(safe_grant("S-1-5-32-545", 0x1200a9, false));
    for mask in [
        2, 4, 0x40, 0x10000, 0x40000, 0x80000, 0x10000000, 0x40000000,
    ] {
        assert!(!safe_grant("S-1-5-32-545", mask, false));
        assert!(safe_grant("S-1-5-18", mask, false));
    }
    assert!(!safe_grant("S-1-1-0", 0x40, true));
    assert!(protected(&[0; 16], false).is_none());
    let temp = std::env::temp_dir();
    assert!(owner_sid(&temp).is_some());
    assert!(!protected_chain(&temp));
}

// ProgramData allows creation of siblings, but untrusted principals must
// never have permission to delete or take over an existing child.
pub(crate) fn safe_parent(path: &Path) -> bool {
    path.ancestors()
        .all(|p| descriptor(p, true).and_then(|d| protected(&d, true)) == Some(true))
}

/// Human-readable reason an entry is not protected. `None` means the
/// descriptor is protected with a trusted owner and DACL.
pub(crate) fn entry_problem(path: &Path) -> Option<String> {
    let Some(data) = descriptor(path, true) else {
        return Some("security descriptor could not be read".into());
    };
    if !owner(&data).as_deref().is_some_and(trusted) {
        return Some("owner is not SYSTEM, Administrators, or TrustedInstaller".into());
    }
    // Use the same fail-closed ACL parser as protected_chain. In particular,
    // a truncated ACL must never be treated as a shorter valid ACL.
    match protected(&data, false) {
        Some(true) => None,
        Some(false) => Some("missing DACL or unsafe access grant".into()),
        None => Some("malformed security descriptor".into()),
    }
}
