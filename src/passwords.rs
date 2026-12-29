//! Übernimmt Passwörter aus der CSV-Datei eines anderen Browsers in den Speicher von WebView2.
//!
//! WebView2 hat dafür keine Schnittstelle. Deshalb entstehen die Einträge direkt im eigenen Profil von
//! Kryvox, während die Laufzeit beendet ist. Verschlüsselt wird nur mit Windows (DPAPI und CNG) und dem
//! Schlüssel dieses Profils. Passwörter bleiben bis dahin im Arbeitsspeicher von Rust: Sie erreichen weder
//! Oberfläche noch Protokoll noch eine eigene Datei.
use crate::app::{App, app, relaunch, with_win};
use crate::dialogs::{self, Pick};
use crate::io::{log, post_ui};
use crate::util::{get_val, is_web, now_ms, origin, unb64};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

const MAX_FILE: u64 = 20_000_000;
const MAX_ROWS: usize = 20_000;

/// Ein Login. Absichtlich ohne `Debug`, damit nichts davon versehentlich in einem Protokoll landet.
#[derive(Clone)]
struct Login {
    url: String,
    realm: String,
    user: String,
    pass: String,
}
pub struct Pending {
    win: u64,
    path: PathBuf,
    rows: Vec<Login>,
}

// ---- Datei lesen ----

fn records(text: &str, sep: char) -> Vec<Vec<String>> {
    let (mut out, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if quoted => cell.push(c),
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut cell));
                out.push(std::mem::take(&mut row));
            }
            c if c == sep => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push(row);
    }
    out.retain(|r| r.iter().any(|c| !c.is_empty()));
    out
}

/// Zerlegt eine Adresse in Seite und Bereich, so wie WebView2 beides ablegt.
fn place(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    let full = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    if !is_web(&full) || full.len() > 2000 {
        return None;
    }
    let mut o = origin(&full);
    for (scheme, port) in [("https://", ":443"), ("http://", ":80")] {
        if o.starts_with(scheme) {
            o = o.strip_suffix(port).unwrap_or(&o).to_string();
        }
    }
    let host = o.split_once("://")?.1;
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]_".contains(&b)) {
        return None;
    }
    let rest = full.split_once("://")?.1;
    let path = rest.find('/').map_or("/", |i| &rest[i..]);
    let path = path.split(['?', '#']).next().unwrap_or("/");
    // Ein „/“ hinter Fragezeichen oder Raute gehört nicht zum Pfad.
    let path = if rest.find(['?', '#']).is_some_and(|q| rest.find('/').is_none_or(|s| q < s)) { "/" } else { path };
    Some((format!("{o}{path}"), format!("{o}/")))
}

/// Liest Exporte von Chrome, Edge, Opera, Brave, Firefox, Safari und gängigen Passwortmanagern.
/// Liefert die Logins und die Zahl der Zeilen, die nicht passen.
fn read(text: &str) -> Option<(Vec<Login>, usize)> {
    let text = text.trim_start_matches('\u{feff}');
    let head = text.lines().next()?;
    let sep = [',', ';', '\t'].into_iter().max_by_key(|c| head.matches(*c).count())?;
    let mut rows = records(text, sep).into_iter();
    let head: Vec<String> = rows.next()?.iter().map(|c| c.trim().to_lowercase()).collect();
    let col = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
    let url = col(&["url", "login_uri", "website", "web site", "website url", "login_url"])?;
    let user = col(&["username", "login_username", "user name", "login", "benutzername", "email"])?;
    let pass = col(&["password", "login_password", "passwort", "kennwort"])?;
    let http = col(&["httprealm"]);
    let (mut out, mut bad, mut seen) = (Vec::new(), 0, HashSet::new());
    for r in rows {
        let get = |i: usize| r.get(i).map(String::as_str).unwrap_or("");
        // Anmeldungen per HTTP-Dialog haben in Firefox einen eigenen Bereich und kein Formular.
        let dialog = http.is_some_and(|i| !get(i).is_empty());
        let at = place(get(url)).filter(|_| !dialog && !get(pass).is_empty() && out.len() < MAX_ROWS);
        let Some((url, realm)) = at else {
            bad += 1;
            continue;
        };
        if seen.insert((realm.clone(), get(user).to_string())) {
            out.push(Login { url, realm, user: get(user).into(), pass: get(pass).into() });
        } else {
            bad += 1;
        }
    }
    Some((out, bad))
}

/// Lässt die Datei wählen und meldet der Oberfläche nur Anzahl und Namen, nie Zugangsdaten.
pub fn pick(a: &Rc<App>, win: u64) {
    let Some(w) = a.win(win) else { return };
    let Some(p) = dialogs::pick(w.hwnd, "Passwörter importieren", Pick::Open(&[("CSV-Datei", "*.csv")])) else { return };
    let path = PathBuf::from(p);
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let p2 = path.clone();
    a.io.query(
        move |_| {
            let ok = std::fs::metadata(&p2).is_ok_and(|m| m.len() < MAX_FILE);
            let text = String::from_utf8(ok.then(|| std::fs::read(&p2).ok()).flatten()?).ok()?;
            read(&text)
        },
        move |r| {
            with_win(win, |a, w| match r {
                Some((rows, bad)) if !rows.is_empty() => {
                    w.emit(&json!({"ev":"passwordFile","file":file,"count":rows.len(),"skipped":bad}));
                    *a.pw_pending.borrow_mut() = Some(Pending { win, path, rows });
                }
                Some(_) => w.toast("In der Datei stehen keine Passwörter für Websites."),
                None => w.toast("Die Datei ist kein lesbarer Passwort-Export. Exportiere sie im anderen Browser als CSV."),
            });
        },
    );
}

// ---- Übernehmen ----

/// Beendet die Laufzeit, schreibt die Einträge und startet Kryvox mit derselben Sitzung neu.
pub fn import(a: &Rc<App>, win: u64, delete: bool) {
    let Some(p) = a.pw_pending.borrow_mut().take().filter(|p| p.win == win) else { return };
    if !a.settings.borrow().save_passwords {
        a.update_settings(json!({"savePasswords":true}));
    }
    a.save_session();
    a.save_settings();
    let mut views = a.content_views();
    views.extend(a.wins.borrow().iter().filter_map(|w| w.ui.borrow().clone()));
    let Some(pid) = views.first().map(|v| get_val(|p| unsafe { v.wv.BrowserProcessId(p) })) else { return };
    // Den Prozess vor dem Schließen festhalten, sonst könnte die Nummer schon neu vergeben sein.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
        return with_win(win, |_, w| w.toast("Der Import konnte nicht starten. Starte Kryvox neu und versuche es noch einmal."));
    };
    a.leaving.set(true);
    for v in views {
        v.close();
    }
    let (raw, dir) = (h.0 as usize, a.dir.join("EBWebView"));
    std::thread::spawn(move || {
        let h = windows::Win32::Foundation::HANDLE(std::ptr::with_exposed_provenance_mut(raw));
        let ended = unsafe { WaitForSingleObject(h, 20_000) } == WAIT_OBJECT_0;
        let _ = unsafe { CloseHandle(h) };
        let r = if ended { store(&dir, &p.rows) } else { Err("WebView2 ließ sich nicht beenden.".into()) };
        let arg = match &r {
            Ok((new, had)) => {
                let kept = u8::from(delete && std::fs::remove_file(&p.path).is_err());
                format!("--import={new},{had},{}", if delete { 1 + kept } else { 0 })
            }
            Err(_) => "--import=fehler".into(),
        };
        post_ui(move || {
            let Some(a) = app() else { return };
            if let Err(e) = r {
                log(&a.io, format!("Passwort-Import: {e}"));
            }
            relaunch(&a, "Neustart nach Passwort-Import", Some(arg));
        });
    });
}

/// Ergebnis des Imports aus dem Startparameter für die Oberfläche.
pub fn result(arg: &str) -> Option<Value> {
    if arg == "fehler" {
        return Some(json!({"ev":"passwordsImported","ok":false}));
    }
    let n: Vec<u32> = arg.split(',').map_while(|x| x.parse().ok()).collect();
    let [new, had, file] = n[..] else { return None };
    Some(json!({"ev":"passwordsImported","ok":true,"added":new,"existing":had,"file":file}))
}

/// Schreibt alle Einträge in einem Zug. Bei einem Fehler bleibt der Speicher unverändert.
fn store(dir: &Path, rows: &[Login]) -> Result<(usize, usize), String> {
    let state = std::fs::read(dir.join("Local State")).map_err(|e| format!("Profil nicht lesbar: {e}"))?;
    let state: Value = serde_json::from_slice(&state).map_err(|_| "Profil nicht lesbar.")?;
    let wrapped = state["os_crypt"]["encrypted_key"].as_str().and_then(unb64).ok_or("Der Schlüssel des Profils fehlt.")?;
    let key = unprotect(wrapped.strip_prefix(b"DPAPI").ok_or("Der Schlüssel des Profils hat ein unbekanntes Format.")?)?;
    let sql = |e: rusqlite::Error| format!("Passwortspeicher: {e}");
    let file = dir.join("Default").join("Login Data");
    let mut c = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(sql)?;
    c.busy_timeout(Duration::from_secs(5)).map_err(sql)?;
    // Neuere Einträge mit anderem Verschlüsselungsformat hieße: Dieses Verfahren gilt nicht mehr.
    let other: i64 = c
        .query_row("SELECT count(*) FROM logins WHERE length(password_value)>3 AND substr(password_value,1,3)<>x'763130'", [], |r| r.get(0))
        .map_err(sql)?;
    if other > 0 {
        return Err("Diese WebView2-Version speichert Passwörter in einem unbekannten Format.".into());
    }
    let tx = c.transaction().map_err(sql)?;
    let (mut new, mut had) = (0, 0);
    // Chromium zählt Mikrosekunden seit 1601.
    let now = (now_ms() + 11_644_473_600_000) * 1000;
    {
        let mut find = tx
            .prepare("SELECT 1 FROM logins WHERE signon_realm=?1 AND username_value=?2 AND blacklisted_by_user=0")
            .map_err(sql)?;
        let mut add = tx
            .prepare(
                "INSERT INTO logins(origin_url,action_url,username_element,username_value,password_element,password_value,submit_element,\
                 signon_realm,date_created,blacklisted_by_user,scheme,password_type,times_used,form_data,display_name,icon_url,\
                 federation_url,skip_zero_click,generation_upload_status,possible_username_pairs,date_password_modified,\
                 moving_blocked_for,sender_email,sender_name,date_received,keychain_identifier,sender_profile_image_url) \
                 VALUES(?1,'','',?2,'',?3,'',?4,?5,0,0,0,0,x'','','','',0,0,x'00000000',?5,x'00000000','','',0,x'','')",
            )
            .map_err(sql)?;
        for r in rows {
            if find.exists(params![r.realm, r.user]).map_err(sql)? {
                had += 1;
                continue;
            }
            add.execute(params![r.url, r.user, seal(&key, r.pass.as_bytes())?, r.realm, now]).map_err(sql)?;
            new += 1;
        }
    }
    tx.commit().map_err(sql)?;
    Ok((new, had))
}

fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            .map_err(|e| format!("Windows gibt den Schlüssel nicht frei: {}", e.message()))?;
        let key = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(key)
    }
}

/// AES-256-GCM von Windows im Format des Profils: Kennung, Zufallswert, Daten, Prüfwert.
fn seal(key: &[u8], text: &[u8]) -> Result<Vec<u8>, String> {
    let err = |e: windows::core::Error| format!("Windows-Verschlüsselung: {}", e.message());
    let (mut nonce, mut tag, mut out) = ([0u8; 12], [0u8; 16], vec![0u8; text.len()]);
    unsafe {
        BCryptGenRandom(None, &mut nonce, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok().map_err(err)?;
        let mut k = BCRYPT_KEY_HANDLE::default();
        BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut k, None, key, 0).ok().map_err(err)?;
        let info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
            pbNonce: nonce.as_mut_ptr(),
            cbNonce: nonce.len() as u32,
            pbTag: tag.as_mut_ptr(),
            cbTag: tag.len() as u32,
            ..Default::default()
        };
        let mut n = 0;
        let r = BCryptEncrypt(k, Some(text), Some((&raw const info).cast()), None, Some(&mut out), &mut n, BCRYPT_FLAGS(0));
        let _ = BCryptDestroyKey(k);
        r.ok().map_err(err)?;
    }
    Ok([b"v10", &nonce[..], &out, &tag].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(t: &str) -> (Vec<(String, String, String)>, usize) {
        let (l, bad) = read(t).unwrap_or_default();
        (l.into_iter().map(|x| (x.url, x.user, x.pass)).collect(), bad)
    }
    #[test]
    fn chrome_export() {
        let (l, bad) = all("\u{feff}name,url,username,password,note\r\na,https://A.de/login?x=1,ich,\"a,\"\"b\nc\",\r\nb,android://k@com.x/,u,p,\r\nc,https://a.de/x,ich,zwei,\r\nd,https://b.de,,p,\r\n");
        assert_eq!(l[0], ("https://a.de/login".into(), "ich".into(), "a,\"b\nc".into()));
        assert_eq!(l[1], ("https://b.de/".into(), String::new(), "p".into()));
        assert_eq!((l.len(), bad), (2, 2));
    }
    #[test]
    fn firefox_and_others() {
        let (l, bad) = all("\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\"\n\"https://a.de\",\"u\",\"p\",,\"https://a.de\"\n\"https://c.de\",\"u\",\"p\",\"Router\",\n");
        assert_eq!((l.len(), bad), (1, 1));
        assert_eq!(all("Title;URL;Username;Password\nx;d.de/a#b;u;p").0[0].0, "https://d.de/a");
        assert!(read("eins,zwei\n1,2").is_none());
    }
    #[test]
    fn addresses() {
        assert_eq!(place("https://u:p@a.de:443/x"), Some(("https://a.de/x".into(), "https://a.de/".into())));
        assert_eq!(place("http://a.de:8080?r=/x"), Some(("http://a.de:8080/".into(), "http://a.de:8080/".into())));
        assert_eq!(place("ftp://a.de"), None);
        assert_eq!(place("https://"), None);
    }
    #[test]
    fn sealed_format() {
        let s = seal(&[7; 32], b"geheim").unwrap_or_default();
        assert_eq!((s.len(), s.starts_with(b"v10")), (3 + 12 + 6 + 16, true));
        assert_ne!(seal(&[7; 32], b"geheim").unwrap_or_default(), s);
    }
}
