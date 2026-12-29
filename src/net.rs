//! Einfache HTTPS-Abfragen über WinHTTP (Erweiterungspakete und Suchvorschläge).
//! Nur außerhalb des UI-Threads aufrufen.
use crate::util::w;
use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w as wide};

struct H(*mut c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

pub fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("Nur HTTPS ist erlaubt.")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let fail = |what: &str| format!("{what}: {}", windows::core::Error::from_thread().message());
    unsafe {
        let s = H(WinHttpOpen(
            wide!("Mozilla/5.0 (Windows NT 10.0; Win64; x64)"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if s.0.is_null() {
            return Err(fail("Netzwerk nicht verfügbar"));
        }
        let _ = WinHttpSetTimeouts(s.0, 10_000, 10_000, 15_000, 30_000);
        let c = H(WinHttpConnect(s.0, &w(host), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if c.0.is_null() {
            return Err(fail("Verbindung fehlgeschlagen"));
        }
        let r = H(WinHttpOpenRequest(
            c.0,
            wide!("GET"),
            &w(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if r.0.is_null() {
            return Err(fail("Anfrage fehlgeschlagen"));
        }
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).map_err(|e| format!("Keine Verbindung: {}", e.message()))?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(|e| format!("Keine Antwort: {}", e.message()))?;
        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(|e| e.message())?;
        if status != 200 {
            return Err(format!("Der Server antwortet mit Status {status}."));
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            WinHttpReadData(r.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)
                .map_err(|e| format!("Übertragung abgebrochen: {}", e.message()))?;
            if n == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > max {
                return Err("Die Antwort ist zu groß.".into());
            }
        }
    }
}
