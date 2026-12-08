use std::time::Duration;

#[cfg(not(windows))]
pub struct Client(reqwest::blocking::Client);

#[cfg(not(windows))]
impl Client {
    pub fn new() -> Result<Self, String> {
        reqwest::blocking::Client::builder()
            .user_agent("PSX-Updater/0.2.0")
            .connect_timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build().map(Self).map_err(|e| e.to_string())
    }
    pub fn get(&self, url: &str, remaining: Duration) -> Result<Vec<u8>, String> {
        let response = self.0.get(url).timeout(remaining).send()
            .and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
        if !response.status().is_success() { return Err("Unexpected HTTP status".into()); }
        use std::io::Read;
        let mut bytes = Vec::new();
        response.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() > 8 * 1024 * 1024 { return Err("Release response too large".into()); }
        Ok(bytes)
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{ffi::c_void, ptr::{null, null_mut}, time::Instant};
    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
    fn error() -> String { std::io::Error::last_os_error().to_string() }
    struct Handle(*mut c_void);
    impl Handle {
        fn new(h: *mut c_void) -> Result<Self, String> {
            if h.is_null() { Err(error()) } else { Ok(Self(h)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) { unsafe { WinHttpCloseHandle(self.0); } }
    }
    fn budget(deadline: Instant) -> Result<i32, String> {
        let left = deadline.checked_duration_since(Instant::now()).ok_or("Update check timed out")?;
        Ok(left.as_millis().clamp(1, 5000) as i32)
    }
    fn timeouts(h: &Handle, deadline: Instant) -> Result<(), String> {
        let ms = budget(deadline)?;
        let connect = ms.min(3000);
        if unsafe { WinHttpSetTimeouts(h.0, connect, connect, ms, ms) } == 0 { Err(error()) } else { Ok(()) }
    }
    pub struct Client;
    impl Client {
        pub fn new() -> Result<Self, String> { Ok(Self) }
        pub fn get(&self, url: &str, remaining: Duration) -> Result<Vec<u8>, String> {
            let path = url.strip_prefix("https://api.github.com/").ok_or("Unexpected API host")?;
            let deadline = Instant::now() + remaining;
            unsafe {
                let session = Handle::new(WinHttpOpen(wide("PSX-Updater/0.2.0").as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
                timeouts(&session, deadline)?;
                let connection = Handle::new(WinHttpConnect(session.0, wide("api.github.com").as_ptr(), 443, 0))?;
                let request = Handle::new(WinHttpOpenRequest(connection.0, wide("GET").as_ptr(),
                    wide(&format!("/{path}")).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE))?;
                // Never follow redirects to a different host. Keep Windows certificate validation enabled.
                let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
                if WinHttpSetOption(request.0, WINHTTP_OPTION_REDIRECT_POLICY,
                    (&policy as *const u32).cast(), 4) == 0 { return Err(error()); }
                timeouts(&request, deadline)?;
                let headers = wide("Accept: application/vnd.github+json\r\n");
                if WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, null(), 0, 0, 0) == 0 { return Err(error()); }
                timeouts(&request, deadline)?;
                if WinHttpReceiveResponse(request.0, null_mut()) == 0 { return Err(error()); }
                let mut status: u32 = 0;
                let mut size = 4;
                if WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    null(), (&mut status as *mut u32).cast(), &mut size, null_mut()) == 0 { return Err(error()); }
                if status != 200 { return Err(format!("GitHub HTTP {status}")); }
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    timeouts(&request, deadline)?;
                    let mut read = 0;
                    if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read) == 0 { return Err(error()); }
                    if read == 0 { break; }
                    if bytes.len() + read as usize > 8 * 1024 * 1024 { return Err("Release response too large".into()); }
                    bytes.extend_from_slice(&chunk[..read as usize]);
                }
                budget(deadline)?;
                Ok(bytes)
            }
        }
    }
}
#[cfg(windows)]
pub use native::Client;
