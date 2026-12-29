//! Kleine Helfer rund um Win32- und WebView2-Strings.
use base64::Engine;
use webview2_com::take_pwstr;
pub use webview2_com::take_pwstr as take;
use windows::Win32::System::Com::IStream;
use windows::core::{BOOL, HSTRING, PWSTR, Result};

pub fn w(s: &str) -> HSTRING {
    HSTRING::from(s)
}

pub fn get_str(f: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut p = PWSTR::null();
    match f(&mut p) {
        Ok(()) => take_pwstr(p),
        Err(_) => String::new(),
    }
}

pub fn get_bool(f: impl FnOnce(*mut BOOL) -> Result<()>) -> bool {
    let mut b = BOOL(0);
    f(&mut b).is_ok() && b.as_bool()
}

pub fn get_val<T: Default>(f: impl FnOnce(*mut T) -> Result<()>) -> T {
    let mut v = T::default();
    match f(&mut v) {
        Ok(()) => v,
        Err(_) => T::default(),
    }
}

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

/// Liest einen COM-Stream vollständig, höchstens aber `max` Bytes.
pub fn read_stream(s: &IStream, max: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    while out.len() < max {
        let mut n = 0u32;
        let hr = unsafe { s.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n)) };
        if hr.is_err() || n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
    }
    out
}

/// Millisekunden seit 1970 (UTC).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Schema und Host einer Adresse, z. B. `https://example.org`.
pub fn origin(url: &str) -> String {
    let Some(i) = url.find("://") else {
        return String::new();
    };
    let rest = &url[i + 3..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..end];
    let host = host.rsplit('@').next().unwrap_or(host);
    format!("{}://{}", &url[..i], host).to_lowercase()
}

pub fn is_web(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.starts_with("http://") || u.starts_with("https://")
}

pub fn encode_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Macht aus der Eingabe in der Adressleiste eine Adresse oder eine Suche.
pub fn resolve_input(input: &str, search: &str) -> String {
    let s = input.trim();
    let low = s.to_ascii_lowercase();
    const SCHEMES: [&str; 6] =
        ["http://", "https://", "file://", "kryvox://", "chrome-extension://", "about:blank"];
    if SCHEMES.iter().any(|p| low.starts_with(p)) && !s.contains(' ') {
        return s.to_string();
    }
    let host_part = s.split(['/', '?', '#']).next().unwrap_or("");
    let (host, port) = match host_part.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) => (h, true),
        _ => (host_part, false),
    };
    let local = host.eq_ignore_ascii_case("localhost");
    let ip = host.parse::<std::net::Ipv4Addr>().is_ok();
    let tld_ok = host.rsplit_once('.').is_some_and(|(a, t)| {
        !a.is_empty()
            && !a.starts_with('.')
            && t.len() >= 2
            && t.chars().all(|c| c.is_alphabetic() || c == '-')
    });
    let looks = !host.is_empty()
        && !s.contains(char::is_whitespace)
        && !host.contains(':')
        && !host.contains('@')
        && (local || ip || tld_ok || (port && host.chars().all(|c| c.is_alphanumeric() || c == '-')));
    if looks {
        let scheme = if local || ip { "http" } else { "https" };
        return format!("{scheme}://{s}");
    }
    search.replace("%s", &encode_query(s))
}

/// Entfernt Zeichen, die in Windows-Dateinamen nicht erlaubt sind.
pub fn safe_name(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .take(80)
        .collect();
    let t = t.trim_matches([' ', '.']).to_string();
    if t.is_empty() { "datei".into() } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: &str = "https://s.test/?q=%s";
    #[test]
    fn input() {
        assert_eq!(resolve_input("example.org", S), "https://example.org");
        assert_eq!(resolve_input("localhost:3000/a", S), "http://localhost:3000/a");
        assert_eq!(resolve_input("wie geht das?", S), "https://s.test/?q=wie+geht+das%3F");
        assert_eq!(resolve_input("rust", S), "https://s.test/?q=rust");
        assert_eq!(resolve_input("javascript:alert(1)", S), "https://s.test/?q=javascript%3Aalert%281%29");
        assert_eq!(resolve_input("3.14", S), "https://s.test/?q=3.14");
        assert_eq!(resolve_input("192.168.0.1", S), "http://192.168.0.1");
    }
    #[test]
    fn origins() {
        assert_eq!(origin("https://A.de/x?y"), "https://a.de");
        assert_eq!(origin("https://kryvox.internal@evil.test/"), "https://evil.test");
        assert_eq!(origin("about:blank"), "");
    }
}
