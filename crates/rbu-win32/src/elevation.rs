//! UAC elevation checks and relaunch through the `runas` shell verb.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use rbu_core::ports::{ElevationError, ElevationService};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_CANCELLED, HANDLE, HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Security::{
    Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
    GetTokenInformation, TokenElevation, TokenSessionId, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, INFINITE,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Bind the handoff to this user (DPAPI default scope) and terminal session.
pub fn restart_envelope(input: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    let mut raw = HANDLE::default();
    let mut session = 0u32;
    let mut returned = 0;
    // SAFETY: valid current process pseudo-handle and writable token slot.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) }
        .map_err(|e| e.to_string())?;
    let token = OwnedHandle(raw);
    // SAFETY: TokenSessionId writes a DWORD into the sized session buffer.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenSessionId,
            Some((&mut session as *mut u32).cast()),
            4,
            &mut returned,
        )
    }
    .map_err(|e| e.to_string())?;
    let context = format!("RBU restart v1 / {session}");
    let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let data = blob(input);
    let extra = blob(context.as_bytes());
    let mut result = OwnedDpapiBlob(CRYPT_INTEGER_BLOB::default());
    // SAFETY: both immutable input buffers live through the synchronous call.
    // On success DPAPI transfers a LocalAlloc buffer, released exactly once.
    unsafe {
        if protect {
            CryptProtectData(
                &data,
                PCWSTR::null(),
                Some(&extra),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result.0,
            )
        } else {
            CryptUnprotectData(
                &data,
                None,
                Some(&extra),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result.0,
            )
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(result.bytes()?.to_vec())
}

/// DPAPI output allocated with `LocalAlloc`; cleared and freed on every path.
struct OwnedDpapiBlob(CRYPT_INTEGER_BLOB);

impl OwnedDpapiBlob {
    fn bytes(&self) -> Result<&[u8], String> {
        if self.0.pbData.is_null() {
            return Err("Empty restart envelope".into());
        }
        // SAFETY: DPAPI returned a valid buffer of `cbData` bytes owned by this
        // guard, which keeps it alive for the returned borrow.
        Ok(unsafe { std::slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) })
    }
}

impl Drop for OwnedDpapiBlob {
    fn drop(&mut self) {
        if self.0.pbData.is_null() {
            return;
        }
        // SAFETY: `pbData` is the LocalAlloc buffer returned by DPAPI for this
        // guard; volatile writes stop the compiler discarding the clear before
        // it is freed exactly once with LocalFree.
        unsafe {
            for byte in std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize) {
                std::ptr::write_volatile(byte, 0);
            }
            let _ = LocalFree(Some(HLOCAL(self.0.pbData.cast())));
        }
    }
}

/// UAC adapter backed by the process token and ShellExecuteExW.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32Elevation;

impl Win32Elevation {
    pub fn new() -> Self {
        Self
    }
}

impl ElevationService for Win32Elevation {
    fn is_elevated(&self) -> bool {
        let mut token = HANDLE(std::ptr::null_mut());
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle that needs no
        // closing, and `token` is a valid out pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
            // Unknown elevation must fail closed for cache/persistence I/O.
            return true;
        }
        let token = OwnedHandle(token);

        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0u32;
        // SAFETY: `elevation` is correctly sized for TOKEN_ELEVATION and the
        // token handle stays alive through the call.
        let result = unsafe {
            GetTokenInformation(
                token.0,
                TokenElevation,
                Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            )
        };

        elevation_result(result, elevation.TokenIsElevated)
    }

    fn relaunch_elevated(&self, program: &Path, args: &[String]) -> Result<(), ElevationError> {
        let process = run_as(program, args)?;

        // SAFETY: `process` is an owned handle from ShellExecuteExW and remains
        // valid until this guard drops.
        let wait = unsafe { WaitForSingleObject(process.0, INFINITE) };
        if wait != WAIT_OBJECT_0 {
            return Err(ElevationError::Failed(format!(
                "waiting for elevated process failed: {wait:?}"
            )));
        }

        let mut exit_code = 0u32;
        // SAFETY: `process` is a valid process handle and `exit_code` is a valid
        // out pointer.
        unsafe { GetExitCodeProcess(process.0, &mut exit_code) }
            .map_err(|error| ElevationError::Failed(error.message()))?;

        if exit_code == 0 {
            Ok(())
        } else {
            Err(ElevationError::ExitCode(exit_code))
        }
    }

    fn spawn_elevated(&self, program: &Path, args: &[String]) -> Result<(), ElevationError> {
        run_as(program, args).map(drop)
    }
}

fn elevation_result(result: windows::core::Result<()>, token_is_elevated: u32) -> bool {
    match result {
        Ok(()) => token_is_elevated != 0,
        // Unknown elevation must fail closed for cache/persistence I/O.
        Err(_) => true,
    }
}

fn run_as(program: &Path, args: &[String]) -> Result<OwnedHandle, ElevationError> {
    let program = HSTRING::from(program.as_os_str().to_string_lossy().as_ref());
    let parameters = HSTRING::from(
        args.iter()
            .map(|argument| quote_argument(argument))
            .collect::<Vec<_>>()
            .join(" "),
    );

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // SAFETY: both HSTRINGs stay alive for the call and `info` is a fully
    // initialized SHELLEXECUTEINFOW with the right cbSize.
    if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
        // SAFETY: `GetLastError` reads the calling thread's last-error code and
        // touches no memory.
        let last = unsafe { GetLastError() };
        let code = error.code().0 as u32;
        // A cancelled UAC prompt surfaces either as HRESULT_FROM_WIN32(1223) or
        // as a bare `ERROR_CANCELLED` last-error, depending on the shell version.
        if last == ERROR_CANCELLED || code == 0x8007_04C7 || code == ERROR_CANCELLED.0 {
            return Err(ElevationError::Cancelled);
        }
        return Err(ElevationError::Failed(error.message()));
    }

    if info.hProcess.is_invalid() {
        return Err(ElevationError::Failed(
            "ShellExecuteExW returned no process handle".to_string(),
        ));
    }
    Ok(OwnedHandle(info.hProcess))
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this guard and is closed exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn quote_argument(argument: &str) -> String {
    if !argument.is_empty() && !argument.chars().any(|ch| ch.is_whitespace() || ch == '"') {
        return argument.to_string();
    }

    let mut quoted = String::from("\"");
    let mut backslashes = 0usize;
    for ch in argument.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                quoted.push(ch);
            }
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(quote_argument("--flag"), "--flag");
        assert_eq!(quote_argument("two words"), "\"two words\"");
        assert_eq!(quote_argument("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(
            quote_argument(r"C:\path with space\"),
            r#""C:\path with space\\""#
        );
    }

    #[test]
    fn elevation_check_does_not_panic() {
        let _ = Win32Elevation::new().is_elevated();
    }

    #[test]
    fn failed_elevation_query_fails_closed() {
        let failed = Err(windows::core::Error::from(
            windows::Win32::Foundation::E_FAIL,
        ));
        assert!(elevation_result(failed, 0));
        assert!(!elevation_result(Ok(()), 0));
        assert!(elevation_result(Ok(()), 1));
    }

    #[test]
    fn restart_envelope_roundtrips_and_rejects_tampering() {
        let input = b"restart state payload";
        let protected = restart_envelope(input, true).unwrap();
        assert_ne!(protected.as_slice(), input);
        assert_eq!(restart_envelope(&protected, false).unwrap(), input);
        assert!(restart_envelope(b"not a DPAPI blob", false).is_err());
    }
}
