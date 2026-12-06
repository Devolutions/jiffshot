//! HTTPS GET through WinHTTP: the system's TLS stack, certificate store and
//! proxy settings, with no extra dependency. Redirects are followed (GitHub
//! sends release downloads to its download host); WinHTTP's default policy
//! never follows one from HTTPS to HTTP.

use std::ffi::c_void;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

/// Connect, send and receive timeouts.
const TIMEOUT_MS: i32 = 30_000;

/// Splits an `https://host[:port]/path` URL.
pub(crate) fn split_url(url: &str) -> Result<(&str, u16, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("only HTTPS addresses are allowed: {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(index) => rest.split_at(index),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().map_err(|_| format!("invalid port in {url}"))?),
        None => (authority, 443),
    };
    if host.is_empty() || host.contains('@') || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) {
        return Err(format!("invalid host in {url}"));
    }
    Ok((host, port, path))
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, what: &str) -> Result<Handle, String> {
        if raw.is_null() {
            Err(last_error(what))
        } else {
            Ok(Handle(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn last_error(what: &str) -> String {
    // SAFETY: reads this thread's last error code.
    let code = unsafe { GetLastError() };
    let hint = match code {
        12002 => " (the connection timed out)",
        12007 => " (the server name could not be resolved; check the network connection)",
        12029 | 12030 => " (could not connect to the server; check the network connection or proxy)",
        12175 | 12045 | 12038 | 12037 | 12044 => " (the server's certificate could not be validated)",
        _ => "",
    };
    format!("{what} failed with WinHTTP error {code}{hint}")
}

/// GETs `url` and hands the body to `sink` in chunks. Fails on any status
/// but 200, or when the body exceeds `max` bytes. Returns the body's size.
pub(crate) fn get(url: &str, accept: &str, max: u64, mut sink: impl FnMut(&[u8]) -> Result<(), String>) -> Result<u64, String> {
    let (host, port, path) = split_url(url)?;
    let agent = wide(&format!("Jiffshot/{} (portable updater)", env!("CARGO_PKG_VERSION")));
    // SAFETY: every pointer is a NUL-terminated UTF-16 string or null, valid
    // for the call; the returned handles are closed by `Handle`.
    unsafe {
        let session = Handle::new(
            WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0),
            "WinHttpOpen",
        )?;
        if WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) == 0 {
            return Err(last_error("WinHttpSetTimeouts"));
        }
        let host_w = wide(host);
        let connection = Handle::new(WinHttpConnect(session.0, host_w.as_ptr(), port, 0), "Connecting")?;
        let verb = wide("GET");
        let path_w = wide(path);
        let request = Handle::new(
            WinHttpOpenRequest(
                connection.0,
                verb.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ),
            "Opening the request",
        )?;
        let headers = wide(&format!("Accept: {accept}\r\nX-GitHub-Api-Version: 2022-11-28\r\n"));
        if WinHttpAddRequestHeaders(request.0, headers.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD) == 0 {
            return Err(last_error("Adding request headers"));
        }
        if WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 {
            return Err(last_error("Sending the request"));
        }
        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 {
            return Err(last_error("Receiving the response"));
        }
        let mut status: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(last_error("Reading the response status"));
        }
        if status != 200 {
            let hint = match status {
                403 | 429 => " (GitHub's rate limit; try again later)",
                407 => " (the proxy asks for a sign-in, which the updater does not support)",
                _ => "",
            };
            return Err(format!("{host} answered HTTP {status}{hint}"));
        }
        let mut buffer = vec![0u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let mut read: u32 = 0;
            if WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read) == 0 {
                return Err(last_error("Downloading"));
            }
            if read == 0 {
                return Ok(total);
            }
            total += u64::from(read);
            if total > max {
                return Err(format!("{host} sent more data than expected"));
            }
            sink(&buffer[..read as usize])?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::split_url;

    #[test]
    fn urls_must_be_https_with_a_plain_host() {
        assert_eq!(
            split_url("https://api.github.com/repos/Devolutions/jiffshot/releases/latest"),
            Ok(("api.github.com", 443, "/repos/Devolutions/jiffshot/releases/latest"))
        );
        assert_eq!(split_url("https://localhost:8443"), Ok(("localhost", 8443, "/")));
        assert!(split_url("http://github.com/").is_err());
        assert!(split_url("https://user@github.com/").is_err());
        assert!(split_url("https:///path").is_err());
        assert!(split_url("https://github.com:99999/").is_err());
    }
}
