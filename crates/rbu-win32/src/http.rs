//! Minimal WinHTTP client used by `rbu update`.
//!
//! The updater must reach the GitHub release feed and download the verified
//! asset without pulling a TLS stack into the workspace, so the platform client
//! is used directly.
//!
//! Redirects are never followed by WinHTTP itself: `WINHTTP_OPTION_REDIRECT_POLICY_NEVER`
//! is set on every request, each `Location` is validated by
//! [`rbu_core::update::resolve_redirect`], and at most
//! [`rbu_core::update::MAX_REDIRECT_HOPS`] hops are followed. Every response is
//! capped while it streams, and a failed download leaves no partial file.

use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use rbu_core::update::{is_redirect_status, resolve_redirect};
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};

use crate::error::Win32Error;

/// Bytes requested from the socket per read.
const READ_CHUNK: usize = 64 * 1024;
/// HTTPS port; WinHTTP's default for secure requests.
const HTTPS_PORT: u16 = 443;

/// Owns one WinHTTP handle and closes it on drop.
///
/// Handles are closed in whatever order the locals drop, which WinHTTP allows:
/// each handle is independent and closing a parent does not invalidate a child
/// that is still in use during the call's own scope.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from WinHTTP, is owned by this guard, and
            // is closed exactly once because `Drop` runs once per value.
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Split an `https://host/path` URL into the host and the request target.
///
/// Only the shapes RBU itself requests are accepted: no userinfo, no port, no
/// whitespace, and no non-host characters in the authority.
fn split_https(url: &str) -> Result<(&str, &str), Win32Error> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| Win32Error::Message(format!("only https URLs are supported: {url}")))?;
    let slash = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(slash);
    if authority.is_empty()
        || authority.contains(['@', ':'])
        || !authority
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
    {
        return Err(Win32Error::Message(format!(
            "refusing an unsafe host in {url}"
        )));
    }
    let path = if path.is_empty() { "/" } else { path };
    Ok((authority, path))
}

fn session(user_agent: &str, timeout: Duration) -> Result<Handle, Win32Error> {
    let agent = wide(user_agent);
    // SAFETY: the agent string outlives the call; the remaining arguments are
    // the documented "use the platform defaults" values, and the returned
    // handle is null-checked before it is wrapped in a guard.
    let raw = unsafe {
        WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if raw.is_null() {
        return Err(Win32Error::last());
    }
    let handle = Handle(raw);
    let millis = timeout.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY: `handle` owns a live session and the timeout values are bounded
    // to `i32::MAX` above, which is what the API expects.
    unsafe {
        WinHttpSetTimeouts(handle.0, millis, millis, millis, millis)?;
    }
    Ok(handle)
}

/// One received response: the request plus the connection it was derived from.
///
/// WinHTTP requires the parent handle to stay open while the request is read, so
/// they travel together instead of dropping when `open_request` returns.
struct Exchange {
    request: Handle,
    _connect: Handle,
}

/// Send one GET request and return its status without following a redirect.
fn open_request(session: &Handle, url: &str) -> Result<(Exchange, u16), Win32Error> {
    let (host, path) = split_https(url)?;
    let host = wide(host);
    let path = wide(path);
    // SAFETY: `session` is a live handle, both strings outlive the call, and the
    // returned connection handle is null-checked before use.
    let connect = unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), HTTPS_PORT, 0) };
    if connect.is_null() {
        return Err(Win32Error::last());
    }
    let connect = Handle(connect);
    // SAFETY: the connection handle is live and the verb/path strings outlive
    // the call. `WINHTTP_FLAG_SECURE` forces TLS, so an http URL can never be
    // silently upgraded or downgraded by this helper.
    let request = unsafe {
        WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if request.is_null() {
        return Err(Win32Error::last());
    }
    let request = Handle(request);

    // RBU follows redirects one hop at a time so every `Location` can be vetted
    // against the trusted-host rules before the next request is issued. The
    // policy value is a DWORD, which is what WinHttpSetOption expects.
    let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
    // SAFETY: `request` is a live handle and the four-byte policy buffer
    // outlives the call, matching the documented WINHTTP_OPTION_REDIRECT_POLICY
    // contract (a DWORD value).
    unsafe {
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy),
        )?;
    }

    // SAFETY: no body and no extra headers are sent, which is the documented
    // contract for a bodyless GET. The request handle is live.
    unsafe {
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
    }

    let status = status_code(&request)?;
    Ok((
        Exchange {
            request,
            _connect: connect,
        },
        status,
    ))
}

/// Read the numeric HTTP status of a received response.
fn status_code(request: &Handle) -> Result<u16, Win32Error> {
    let mut status = 0u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    // SAFETY: `status` is a `u32` and `length` describes its size, which is what
    // a numeric query header expects. `lpdwindex` is allowed to be null for a
    // single-valued header.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut length,
            std::ptr::null_mut(),
        )?;
    }
    u16::try_from(status)
        .map_err(|_| Win32Error::Message(format!("unexpected HTTP status value {status}")))
}

/// Read the `Location` header of a redirect response.
fn location_header(request: &Handle) -> Result<String, Win32Error> {
    let mut length = 0u32;
    let mut index = 0u32;
    // SAFETY: this is the documented size probe: a null buffer makes WinHTTP
    // report the required byte count in `length` (while returning
    // ERROR_INSUFFICIENT_BUFFER, which is expected here).
    let _ = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            None,
            &mut length,
            &mut index,
        )
    };
    if length == 0 {
        return Err(Win32Error::Message(
            "the redirect response has no Location header".into(),
        ));
    }
    let mut buffer = vec![0u16; (length as usize).div_ceil(2)];
    // SAFETY: the buffer was sized from the byte count WinHTTP reported, the
    // request handle is live, and `length` describes the buffer's byte size.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buffer.as_mut_ptr().cast()),
            &mut length,
            &mut index,
        )?;
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    let location = String::from_utf16(&buffer[..end]).map_err(|error| {
        Win32Error::Message(format!("the Location header was not valid UTF-16: {error}"))
    })?;
    if location.is_empty() {
        return Err(Win32Error::Message(
            "the redirect response has an empty Location header".into(),
        ));
    }
    Ok(location)
}

/// Follow redirects manually, validating every hop against the origin.
fn fetch(session: &Handle, url: &str) -> Result<Exchange, Win32Error> {
    let mut current = url.to_owned();
    let mut followed = 0usize;
    loop {
        let (exchange, status) = open_request(session, &current)?;
        if (200..300).contains(&status) {
            return Ok(exchange);
        }
        if !is_redirect_status(status) {
            return Err(Win32Error::Message(format!(
                "the release server answered with HTTP {status}"
            )));
        }
        let location = location_header(&exchange.request)?;
        // `resolve_redirect` also enforces the hop cap, so a redirect chain that
        // never ends still terminates with a clear error.
        current = resolve_redirect(url, &location, followed)
            .map_err(|error| Win32Error::Message(error.to_string()))?;
        followed += 1;
    }
}

/// Read the response body in chunks, enforcing `max_bytes` before each sink call.
fn read_body(
    request: &Handle,
    max_bytes: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), Win32Error>,
) -> Result<u64, Win32Error> {
    let mut buffer = vec![0u8; READ_CHUNK];
    let mut total = 0u64;
    loop {
        let mut read = 0u32;
        // SAFETY: the buffer is valid for `READ_CHUNK` bytes and `read` is a
        // live out-parameter owned by this stack frame.
        unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                READ_CHUNK as u32,
                &mut read,
            )?;
        }
        if read == 0 {
            return Ok(total);
        }
        total = total.saturating_add(u64::from(read));
        if total > max_bytes {
            return Err(Win32Error::Message(format!(
                "the response is larger than the {max_bytes} byte limit"
            )));
        }
        sink(&buffer[..read as usize])?;
    }
}

/// Fetch a small HTTPS resource into memory.
///
/// `max_bytes` is refused before the body is copied, so a hostile or broken
/// server cannot make the caller allocate without bound.
pub fn http_get(
    url: &str,
    user_agent: &str,
    timeout: Duration,
    max_bytes: u64,
) -> Result<Vec<u8>, Win32Error> {
    let session = session(user_agent, timeout)?;
    let exchange = fetch(&session, url)?;
    let mut body = Vec::new();
    read_body(&exchange.request, max_bytes, &mut |chunk| {
        body.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(body)
}

/// Stream an HTTPS resource to `destination`, returning the bytes written.
///
/// A partial file is removed when the transfer fails, so the caller never sees
/// a truncated asset that could be mistaken for a complete download. The digest
/// gate lives in the caller; a mismatch there deletes the staging directory.
pub fn http_download(
    url: &str,
    destination: &Path,
    user_agent: &str,
    timeout: Duration,
    max_bytes: u64,
) -> Result<u64, Win32Error> {
    let session = session(user_agent, timeout)?;
    let exchange = fetch(&session, url)?;
    let mut file = File::create(destination)?;
    let result = read_body(&exchange.request, max_bytes, &mut |chunk| {
        file.write_all(chunk).map_err(Win32Error::from)
    });
    match result {
        Ok(total) => {
            file.flush()?;
            Ok(total)
        }
        Err(error) => {
            drop(file);
            let _ = std::fs::remove_file(destination);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_secure_url_into_host_and_target() {
        assert_eq!(
            split_https("https://api.github.com/repos/a/b/releases/latest").unwrap(),
            ("api.github.com", "/repos/a/b/releases/latest")
        );
        assert_eq!(
            split_https("https://github.com").unwrap(),
            ("github.com", "/")
        );
    }

    #[test]
    fn refuses_plain_http_and_unsafe_authorities() {
        for url in [
            "http://api.github.com/repos",
            "https://",
            "https://user@github.com/x",
            "https://github.com:443/x",
            "https://git hub.com/x",
        ] {
            assert!(split_https(url).is_err(), "accepted {url:?}");
        }
    }

    #[test]
    fn a_non_secure_url_fails_before_opening_a_connection() {
        let error = http_get(
            "http://github.com/",
            "RBU/test",
            Duration::from_secs(1),
            1024,
        )
        .expect_err("plain http must not be requested");
        assert!(error.to_string().contains("https"));
    }

    /// Network smoke test: GitHub answers `/releases/latest` with a redirect to
    /// the concrete tag page, which exercises the manual hop path and
    /// same-host validation. Ignored by default because the workspace suite
    /// must not depend on the network.
    #[test]
    #[ignore = "network access; run with --ignored"]
    fn follows_a_github_redirect_manually() {
        let body = http_get(
            "https://github.com/5wi5wi/RBU-Rust-Bulk-Uninstaller/releases/latest",
            "RBU/test",
            Duration::from_secs(30),
            8 * 1024 * 1024,
        )
        .expect("GitHub's latest-release redirect must be followed");
        assert!(!body.is_empty(), "the redirect target returned no body");
    }
}
