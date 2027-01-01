//! Separate machine recovery from user-writable data, including History paths.
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rbu_core::ports::{ElevationService, FileWriter, RealFileWriter};
use rbu_core::quarantine::QuarantineStore;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramData};

use crate::{known_folders::known_folder_path, permissions, Win32Elevation};

const STORE: &str = "RBU-Recovery-v1";

pub fn elevated() -> bool {
    Win32Elevation::new().is_elevated()
}

fn private_directory(path: &Path) -> Result<(), String> {
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the converter allocates a self-relative descriptor. The descriptor
    // remains alive until CreateDirectoryW returns and is freed exactly once.
    let result = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)"),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| e.to_string())?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            ..Default::default()
        };
        let result = CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&sa));
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        result
    };
    if let Err(e) = result {
        if e.code() != windows::Win32::Foundation::ERROR_ALREADY_EXISTS.to_hresult() {
            return Err(e.to_string());
        }
    }
    check_entry(path, true)
}

fn check_entry(path: &Path, directory: bool) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir() != directory
        || meta.file_attributes() & 0x400 != 0
        || !permissions::protected_entry(path)
    {
        return Err(format!(
            "Untrusted machine recovery path: {}",
            path.display()
        ));
    }
    Ok(())
}

fn machine_base(create: bool) -> Result<PathBuf, String> {
    if !elevated() {
        return Err("Administrator privileges required for machine recovery.".into());
    }
    let program_data = known_folder_path(&FOLDERID_ProgramData).map_err(|e| e.to_string())?;
    if !permissions::safe_parent(&program_data)
        || program_data.ancestors().any(|p| {
            std::fs::symlink_metadata(p).map_or(true, |m| m.file_attributes() & 0x400 != 0)
        })
    {
        return Err("Cannot verify the ProgramData directory.".into());
    }
    let sid = crate::startup::current_user_sid().ok_or("Cannot identify the recovery owner")?;
    let mut path = program_data;
    for part in [STORE, &sid] {
        path.push(part);
        if create {
            private_directory(&path)?;
        } else if path.try_exists().map_err(|e| e.to_string())? {
            check_entry(&path, true)?;
        }
    }
    Ok(path)
}

fn prepare(root: &Path) -> Result<(), String> {
    if elevated() {
        let base = machine_base(true)?;
        if root != base.join("quarantine") {
            return Err("Recovery scope changed".into());
        }
        private_directory(root)
    } else {
        let expected = session_store()?;
        if expected.root() != root {
            return Err("Recovery owner changed".into());
        }
        Ok(())
    }
}

pub fn session_store() -> Result<QuarantineStore, String> {
    let store = if elevated() {
        let root = machine_base(false)?.join("quarantine");
        if root.try_exists().map_err(|e| e.to_string())? {
            check_entry(&root, true)?;
        }
        QuarantineStore::new(root)
    } else {
        let local = known_folder_path(&FOLDERID_LocalAppData).map_err(|e| e.to_string())?;
        QuarantineStore::from_local_appdata(&local)
    };
    Ok(store.with_preparation(prepare, authorize_restore))
}

pub fn authorize_restore(batch: &Path) -> Result<(), String> {
    if !elevated() {
        return crate::quarantine::authorize_user_restore(batch);
    }
    if batch.parent() != Some(session_store()?.root()) {
        return Err("Machine restore requires a protected batch belonging to this account.".into());
    }
    let id = batch
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("Invalid batch ID")?;
    rbu_core::quarantine::validate_batch_id(id).map_err(|e| e.to_string())?;
    check_entry(batch, true)?;
    check_entry(
        &batch.join(rbu_core::quarantine::QUARANTINE_MANIFEST_FILE),
        false,
    )
}

// Only metadata under known backup subtrees can authorize machine writes.
// In particular, never accept a .reg found inside a moved payload.
pub(crate) fn machine_artifact(file: &Path, startup: bool) -> Result<(), String> {
    let base = machine_base(false)?;
    let relative = file
        .strip_prefix(&base)
        .map_err(|_| "Not a machine backup for this account")?;
    let parts: Vec<_> = relative
        .components()
        .map(|c| match c {
            std::path::Component::Normal(s) => s.to_str().ok_or("Invalid recovery path"),
            _ => Err("Invalid recovery path"),
        })
        .collect::<Result<_, _>>()?;
    match parts.as_slice() {
        ["backups", _, _] if !startup => {}
        ["quarantine", id, kind, _, _] if *kind == if startup { "startup" } else { "registry" } => {
            authorize_restore(&base.join("quarantine").join(id))?;
        }
        _ => return Err("Unexpected machine backup location".into()),
    }
    if !startup {
        check_entry(
            &file.with_file_name(rbu_core::junk::BACKUP_MANIFEST_FILE),
            false,
        )?;
    }
    for p in file.ancestors().take_while(|p| *p != base) {
        check_entry(p, p != file)?;
    }
    Ok(())
}

// Standalone Force and dead-registration backups do not use a quarantine batch.
pub struct RecoveryWriter;
impl FileWriter for RecoveryWriter {
    fn supports_backup_hive(&self, hive: rbu_core::RegistryHive) -> bool {
        (hive == rbu_core::RegistryHive::Hklm) == elevated()
    }

    fn reserve_backup(&self, root: &Path) -> io::Result<PathBuf> {
        if !elevated() {
            return RealFileWriter.reserve_backup(root);
        }
        let parent = machine_base(true)
            .map_err(io::Error::other)?
            .join("backups");
        private_directory(&parent).map_err(io::Error::other)?;
        RealFileWriter.reserve_backup(&parent.join("registry"))
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        RealFileWriter.create_dir_all(p)
    }
    fn write(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        RealFileWriter.write(p, b)
    }
    fn verify_backup(&self, p: &Path, b: &[u8]) -> io::Result<()> {
        RealFileWriter.verify_backup(p, b)?;
        let machine = elevated();
        let checked = rbu_core::junk::verify_backup_directory(p).map_err(io::Error::other)?;
        for entry in &checked.entries {
            if entry.bytes > crate::regedit::MAX_REG_BACKUP_BYTES {
                return Err(io::Error::other(
                    "Registry export exceeds the restore size limit",
                ));
            }
            if (entry.hive == rbu_core::RegistryHive::Hklm) != machine {
                return Err(io::Error::other("Separate HKLM and HKCU cleanup. Run HKLM as administrator and HKCU without elevation."));
            }
            if machine {
                machine_artifact(&p.join(&entry.file), false).map_err(io::Error::other)?;
            } else {
                crate::quarantine::require_user_owner(&p.join(&entry.file))
                    .map_err(io::Error::other)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        registry::{read_raw_value, write_raw_value},
        Win32QuarantineMover, Win32Registry, Win32RegistryWriter,
    };
    use rbu_core::{
        ports::{RegistryReader, RegistryWriter},
        quarantine::sha256_file,
        RegistryHive, RegistryKey, RegistryView,
    };
    use std::{fs, process::Command};
    use windows::Win32::System::Registry::{REG_BINARY, REG_DWORD};

    fn cli_restore(batch: &Path, machine: bool) -> std::process::Output {
        let mut cmd = Command::new(
            std::env::var_os("RBU_TEST_CLI").expect("set RBU_TEST_CLI to the matching rbu.exe"),
        );
        cmd.args(["quarantine", "restore"])
            .arg(batch.file_name().unwrap())
            .arg("--yes");
        if machine {
            cmd.arg("--machine");
        }
        cmd.output().unwrap()
    }

    #[test]
    #[ignore = "requires RBU_TEST_CLI; run once per elevation level on a test host"]
    fn f02_session_roundtrip() {
        let parent = if elevated() {
            known_folder_path(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles).unwrap()
        } else {
            std::env::temp_dir()
        };
        let temp = tempfile::Builder::new()
            .prefix("RBU-Test-")
            .tempdir_in(parent)
            .unwrap();
        let demo = temp.path().join("Demo");
        fs::create_dir(&demo).unwrap();
        let sentinel = demo.join("test.bin");
        fs::write(&sentinel, b"original").unwrap();
        let hash = sha256_file(&sentinel).unwrap();
        let mut batch = session_store()
            .unwrap()
            .create_active_batch(vec![])
            .unwrap();
        let dir = batch.dir().to_owned();
        let entry = batch
            .quarantine_file(&Win32QuarantineMover::new(), &demo)
            .unwrap();
        drop(batch);
        authorize_restore(&dir).unwrap();
        let owner = permissions::owner_sid(&dir).unwrap();
        let sid = crate::startup::current_user_sid().unwrap();
        if elevated() {
            assert_eq!(owner, "S-1-5-32-544");
            assert!(dir.starts_with(machine_base(false).unwrap().join("quarantine")));
        } else {
            assert_eq!(owner, sid);
        }
        let other = temp.path().join(dir.file_name().unwrap());
        fs::create_dir(&other).unwrap();
        fs::copy(dir.join("manifest.json"), other.join("manifest.json")).unwrap();
        assert!(authorize_restore(&other).is_err());
        assert!(!cli_restore(&dir, !elevated()).status.success());
        let payload = dir.join(entry.quarantine_rel_path).join("test.bin");
        fs::write(&payload, b"modified").unwrap();
        assert!(!cli_restore(&dir, elevated()).status.success());
        assert!(!demo.exists() && payload.exists());
        fs::write(&payload, b"original").unwrap();
        let out = cli_restore(&dir, elevated());
        assert!(out.status.success(), "{out:?}");
        assert_eq!(sha256_file(&sentinel).unwrap(), hash);
        fs::remove_dir_all(dir).unwrap();
    }

    struct Fixture(RegistryKey);
    impl Fixture {
        fn new(hive: RegistryHive, view: RegistryView, token: &Path) -> Self {
            let path = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RBU-Test-{}",
                token.file_name().unwrap().to_string_lossy()
            );
            let k = RegistryKey::new(hive, view, path);
            assert!(!Win32Registry::new().key_exists(&k).unwrap());
            Self(k)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = Win32RegistryWriter::new().delete_tree(&self.0);
        }
    }

    #[test]
    #[ignore = "requires elevated isolated Windows and RBU_TEST_CLI"]
    fn f01_machine_views_and_untrusted_copy() {
        assert!(elevated());
        let tmp = tempfile::tempdir().unwrap();
        let fixtures = [RegistryView::Native32, RegistryView::Native64]
            .map(|v| Fixture::new(RegistryHive::Hklm, v, tmp.path()));
        let keys = fixtures.each_ref().map(|f| f.0.clone());
        for (i, k) in keys.iter().enumerate() {
            write_raw_value(
                k.hive,
                k.view,
                &k.path,
                "Number",
                REG_DWORD,
                &[i as u8, 1, 2, 3],
            )
            .unwrap();
            write_raw_value(k.hive, k.view, &k.path, "", REG_BINARY, &[i as u8; 100]).unwrap();
        }
        let mut batch = session_store()
            .unwrap()
            .create_active_batch(vec![])
            .unwrap();
        let dir = batch.dir().to_owned();
        let reference = batch
            .build_registry_backup(&Win32Registry::new(), &RecoveryWriter, &keys)
            .unwrap();
        drop(batch);
        let backup = dir.join(reference.rel_path);
        for f in fs::read_dir(&backup).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), tmp.path().join(f.file_name())).unwrap();
        }
        let copy = rbu_core::junk::verify_backup_directory(tmp.path()).unwrap();
        for k in &keys {
            Win32RegistryWriter::new().delete_tree(k).unwrap();
        }
        assert_eq!(crate::import_verified_backup(&copy).imported, 0);
        for k in &keys {
            assert!(!Win32Registry::new().key_exists(k).unwrap());
        }
        // Simulate a reinstall in just the redirected view. The other file
        // may commit independently, and retrying it must be idempotent.
        let k = &keys[0];
        write_raw_value(k.hive, k.view, &k.path, "Number", REG_DWORD, &[9; 4]).unwrap();
        let conflict = cli_restore(&dir, true);
        assert!(!conflict.status.success(), "{conflict:?}");
        assert!(
            String::from_utf8_lossy(&conflict.stdout).contains("Registry conflict"),
            "{conflict:?}"
        );
        assert_eq!(
            read_raw_value(k.hive, k.view, &k.path, "Number")
                .unwrap()
                .unwrap()
                .bytes,
            [9; 4]
        );
        Win32RegistryWriter::new().delete_tree(k).unwrap();
        let out = cli_restore(&dir, true);
        assert!(out.status.success(), "{out:?}");
        let verified = rbu_core::junk::verify_backup_directory(&backup).unwrap();
        assert_eq!(crate::import_verified_backup(&verified).imported, 2);
        for (i, k) in keys.iter().enumerate() {
            let read = |name| {
                read_raw_value(k.hive, k.view, &k.path, name)
                    .unwrap()
                    .unwrap()
            };
            let d = read("Number");
            assert_eq!(d.kind, REG_DWORD);
            assert_eq!(d.bytes, [i as u8, 1, 2, 3]);
            let bin = read("");
            assert_eq!(bin.kind, REG_BINARY);
            assert_eq!(bin.bytes, [i as u8; 100]);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn f09_rollback_preserves_reinstalled_value() {
        use crate::registry::RestoreTransaction;
        let tmp = tempfile::tempdir().unwrap();
        let fixture = Fixture::new(RegistryHive::Hkcu, RegistryView::Native64, tmp.path());
        let k = &fixture.0;
        let restore = |kind, data: &[u8]| -> Result<(), String> {
            let mut tx = RestoreTransaction::new()?;
            tx.open(k)?;
            tx.insert_missing("First", REG_BINARY.0, &[0])?;
            tx.insert_missing("Second", kind, data)?;
            tx.commit()
        };
        write_raw_value(k.hive, k.view, &k.path, "Second", REG_BINARY, &[1, 2, 3, 4]).unwrap();
        for (kind, data) in [(REG_BINARY, [5, 6, 7, 8]), (REG_DWORD, [1, 2, 3, 4])] {
            assert!(restore(kind.0, &data).unwrap_err().contains("conflict"));
            assert!(read_raw_value(k.hive, k.view, &k.path, "First")
                .unwrap()
                .is_none());
        }
        for _ in 0..2 {
            restore(REG_BINARY.0, &[1, 2, 3, 4]).unwrap();
        }
        assert_eq!(
            read_raw_value(k.hive, k.view, &k.path, "First")
                .unwrap()
                .unwrap()
                .bytes,
            [0]
        );
    }
}
