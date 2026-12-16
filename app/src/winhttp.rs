//! GET requests through WinHTTP, Windows' own HTTP client: Windows checks certificates and applies the system proxy.
//! Used instead of starting PowerShell for web requests, which antivirus software treats as a sign of malware.
//! Pure logic tests run on any OS: rustc --edition 2021 --test app/src/winhttp.rs -o /tmp/winhttp && /tmp/winhttp
#![allow(dead_code)]
use std::time::Duration;

/// How to ask.
pub struct Get<'a> {
    pub user_agent: &'a str,
    pub accept: &'a str,
    pub timeout: Duration,
    /// The body is cut here.
    pub max: usize,
    /// Follow redirects (never from https to http).
    pub redirects: bool,
}

pub struct Response { pub status: u16, pub body: Vec<u8> }

/// The parts of an http:// or https:// address: secure, host, port, and the path with its query.
pub fn split(url: &str) -> Option<(bool, &str, u16, &str)> {
    if url.chars().any(|c| c.is_control() || c == ' ') { return None }
    let (secure, rest) = match url.split_once("://")? { ("https", r) => (true, r), ("http", r) => (false, r), _ => return None };
    let (authority, path) = rest.find(['/', '?']).map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok().filter(|p| *p > 0)?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    let ok = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
    ok.then_some((secure, host, port, path))
}

#[cfg(windows)]
mod ffi {
    use std::ffi::c_void;
    pub type H = *mut c_void;
    #[link(name = "winhttp")]
    extern "system" {
        pub fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> H;
        pub fn WinHttpSetTimeouts(h: H, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        pub fn WinHttpConnect(session: H, server: *const u16, port: u16, reserved: u32) -> H;
        pub fn WinHttpOpenRequest(connect: H, verb: *const u16, object: *const u16, version: *const u16, referrer: *const u16,
            accept: *const *const u16, flags: u32) -> H;
        pub fn WinHttpSetOption(h: H, option: u32, buffer: *const c_void, len: u32) -> i32;
        pub fn WinHttpSendRequest(request: H, headers: *const u16, headers_len: u32, optional: *const c_void, optional_len: u32,
            total: u32, context: usize) -> i32;
        pub fn WinHttpReceiveResponse(request: H, reserved: *mut c_void) -> i32;
        pub fn WinHttpQueryHeaders(request: H, level: u32, name: *const u16, buffer: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
        pub fn WinHttpReadData(request: H, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
        pub fn WinHttpCloseHandle(h: H) -> i32;
    }
    pub const ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    pub const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    pub const FLAG_SECURE: u32 = 0x0080_0000;
    pub const QUERY_STATUS_CODE: u32 = 19;
    pub const QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    pub const OPTION_REDIRECT_POLICY: u32 = 88;
    pub const REDIRECT_POLICY_NEVER: u32 = 0;

    /// Closed when dropped.
    pub struct Handle(pub H);
    impl Drop for Handle { fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0); } } }
    impl Handle { pub fn new(h: H) -> Option<Handle> { (!h.is_null()).then_some(Handle(h)) } }
}

/// One GET. None if there was no answer at all; any status code is an answer.
#[cfg(windows)]
pub fn get(url: &str, how: &Get) -> Option<Response> {
    get_with_headers(url, how, "")
}

/// One GET with optional CRLF-separated request headers.
#[cfg(windows)]
pub fn get_with_headers(url: &str, how: &Get, headers: &str) -> Option<Response> {
    use ffi::*;
    use std::ptr::null;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (secure, host, port, path) = split(url)?;
    let path = if path.starts_with('?') { format!("/{path}") } else { path.to_string() };
    let ms = how.timeout.as_millis().min(i32::MAX as u128) as i32;
    unsafe {
        // Windows' automatic proxy setting needs Windows 8.1; before that, the proxy set with netsh.
        let session = Handle::new(WinHttpOpen(wide(how.user_agent).as_ptr(), ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))
            .or_else(|| Handle::new(WinHttpOpen(wide(how.user_agent).as_ptr(), ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0)))?;
        WinHttpSetTimeouts(session.0, ms, ms, ms, ms);
        let connect = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let accept = wide(how.accept);
        let types = [accept.as_ptr(), null()];
        let request = Handle::new(WinHttpOpenRequest(connect.0, wide("GET").as_ptr(), wide(&path).as_ptr(), null(), null(),
            types.as_ptr(), if secure { FLAG_SECURE } else { 0 }))?;
        if !how.redirects {
            let never = REDIRECT_POLICY_NEVER;
            if WinHttpSetOption(request.0, OPTION_REDIRECT_POLICY, &never as *const u32 as *const _, 4) == 0 { return None }
        }
        let headers = wide(headers);
        let headers_len = headers.len().saturating_sub(1) as u32;
        if WinHttpSendRequest(request.0, if headers_len > 0 { headers.as_ptr() } else { null() }, headers_len, null(), 0, 0, 0) == 0 { return None }
        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 { return None }
        let (mut status, mut len) = (0u32, 4u32);
        if WinHttpQueryHeaders(request.0, QUERY_STATUS_CODE | QUERY_FLAG_NUMBER, null(), &mut status as *mut u32 as *mut _, &mut len,
            std::ptr::null_mut()) == 0 { return None }
        let mut body = Vec::new();
        let mut buffer = [0u8; 16 << 10];
        while body.len() < how.max {
            let mut read = 0u32;
            if WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut read) == 0 { return None }
            if read == 0 { break }
            body.extend_from_slice(&buffer[..read as usize]);
        }
        body.truncate(how.max);
        Some(Response { status: status as u16, body })
    }
}

/// One POST with custom headers (CRLF-separated) and a raw body. Used for HTTPS proxied ingest.
#[cfg(windows)]
pub fn post(url: &str, headers: &str, body: &[u8], timeout: Duration) -> Option<Response> {
    use ffi::*;
    use std::ptr::null;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (secure, host, port, path) = split(url)?;
    let path = if path.starts_with('?') { format!("/{path}") } else { path.to_string() };
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    unsafe {
        let session = Handle::new(WinHttpOpen(wide("PlayScope").as_ptr(), ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))
            .or_else(|| Handle::new(WinHttpOpen(wide("PlayScope").as_ptr(), ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0)))?;
        WinHttpSetTimeouts(session.0, ms, ms, ms, ms);
        let connect = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(connect.0, wide("POST").as_ptr(), wide(&path).as_ptr(), null(), null(),
            null(), if secure { FLAG_SECURE } else { 0 }))?;
        let never = REDIRECT_POLICY_NEVER;
        if WinHttpSetOption(request.0, OPTION_REDIRECT_POLICY, &never as *const u32 as *const _, 4) == 0 { return None }
        let hdrs = wide(headers);
        let hdrs_len = (hdrs.len().saturating_sub(1)) as u32;
        let body_len = body.len() as u32;
        if WinHttpSendRequest(request.0, if hdrs_len > 0 { hdrs.as_ptr() } else { null() }, hdrs_len,
            if body_len > 0 { body.as_ptr() as *const _ } else { null() }, body_len, body_len, 0) == 0 { return None }
        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 { return None }
        let (mut status, mut len) = (0u32, 4u32);
        if WinHttpQueryHeaders(request.0, QUERY_STATUS_CODE | QUERY_FLAG_NUMBER, null(), &mut status as *mut u32 as *mut _, &mut len,
            std::ptr::null_mut()) == 0 { return None }
        let mut resp = Vec::new();
        let mut buffer = [0u8; 4096];
        while resp.len() < 4096 {
            let mut read = 0u32;
            if WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut read) == 0 { return None }
            if read == 0 { break }
            resp.extend_from_slice(&buffer[..read as usize]);
        }
        resp.truncate(4096);
        Some(Response { status: status as u16, body: resp })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_addresses() {
        assert_eq!(split("https://github.com/a/b?x=1"), Some((true, "github.com", 443, "/a/b?x=1")));
        assert_eq!(split("http://127.0.0.1:8080/api/agent?pc=PC"), Some((false, "127.0.0.1", 8080, "/api/agent?pc=PC")));
        assert_eq!(split("https://geofeed.constant.com/"), Some((true, "geofeed.constant.com", 443, "/")));
        assert_eq!(split("https://example.com"), Some((true, "example.com", 443, "/")));
        assert_eq!(split("https://example.com?q"), Some((true, "example.com", 443, "?q")));
        for bad in ["ftp://x/", "https://", "https://user@host/", "https://host:0/", "https://host:x/", "https://host/a b", "https://host/\r\nX: y", "host/path"] {
            assert_eq!(split(bad), None, "{bad}");
        }
    }
}
