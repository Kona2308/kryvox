//! Erweiterungen: Pakete prüfen, sicher entpacken und Manifeste auswerten.
use crate::util::{b64, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 600 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ExtInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub path: String,
    pub enabled: bool,
    pub icon: Option<String>,
    pub popup: Option<String>,
    pub options: Option<String>,
    pub permissions: Vec<String>,
    pub warnings: Vec<String>,
    /// Gesetzt, wenn die Erweiterung gar nicht laufen kann.
    pub unsupported: Option<String>,
    pub from_store: bool,
}

pub enum Source {
    Folder(PathBuf),
    /// `.zip` oder `.crx`; erkannt wird am Inhalt, nicht an der Endung.
    File(PathBuf),
    Store { id: String, data: Vec<u8> },
}

/// Bereitet eine Erweiterung in einem Zwischenordner vor. Installiert wird erst nach Bestätigung.
pub fn stage(root: &Path, src: Source) -> Result<(PathBuf, ExtInfo), String> {
    let dir = root.join("Erweiterungen").join(format!("neu-{}", now_ms()));
    fs::create_dir_all(&dir).map_err(|e| format!("Ordner konnte nicht angelegt werden: {e}"))?;
    let r = stage_into(&dir, src);
    if r.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    r.map(|i| (dir, i))
}

fn stage_into(dir: &Path, src: Source) -> Result<ExtInfo, String> {
    let mut from_store = false;
    match src {
        Source::Folder(p) => {
            if !p.join("manifest.json").is_file() {
                return Err("In diesem Ordner liegt keine manifest.json. Wähle den entpackten Ordner der Erweiterung.".into());
            }
            let mut count = 0;
            let mut bytes = 0;
            copy_dir(&p, dir, &mut count, &mut bytes)?;
        }
        Source::File(p) => {
            let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if size > MAX_BYTES {
                return Err("Die Datei ist zu groß.".into());
            }
            let data = fs::read(&p).map_err(|e| format!("Datei konnte nicht gelesen werden: {e}"))?;
            unpack(&data, dir, None)?;
        }
        Source::Store { id, data } => {
            unpack(&data, dir, Some(&id))?;
            from_store = true;
        }
    }
    let mut info = read_info(dir)?;
    info.from_store = from_store;
    Ok(info)
}

fn copy_dir(from: &Path, to: &Path, count: &mut usize, bytes: &mut u64) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Ordner konnte nicht kopiert werden: {e}");
    fs::create_dir_all(to).map_err(err)?;
    for e in fs::read_dir(from).map_err(err)? {
        let e = e.map_err(err)?;
        let t = e.file_type().map_err(err)?;
        // Verknüpfungen nie folgen und Chromiums Prüfdaten nicht übernehmen.
        if t.is_symlink() || e.file_name() == "_metadata" {
            continue;
        }
        let dst = to.join(e.file_name());
        if t.is_dir() {
            copy_dir(&e.path(), &dst, count, bytes)?;
        } else {
            *count += 1;
            *bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
            if *count > MAX_FILES || *bytes > MAX_BYTES {
                return Err("Der Ordner ist zu groß für eine Erweiterung.".into());
            }
            fs::copy(e.path(), dst).map_err(err)?;
        }
    }
    Ok(())
}

/// Erweiterungs-ID und zugehöriger öffentlicher Schlüssel.
type CrxKey = (String, Vec<u8>);

/// Liefert den ZIP-Teil und bei CRX den passenden öffentlichen Schlüssel samt ID.
fn split_crx(data: &[u8]) -> Result<(&[u8], Option<CrxKey>), String> {
    let bad = || "Die CRX-Datei ist beschädigt.".to_string();
    if !data.starts_with(b"Cr24") {
        return Ok((data, None));
    }
    let u32at = |i: usize| -> Option<usize> {
        let b: [u8; 4] = data.get(i..i + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b) as usize)
    };
    match u32at(4).ok_or_else(bad)? {
        2 => {
            let k = u32at(8).ok_or_else(bad)?;
            let s = u32at(12).ok_or_else(bad)?;
            let key = data.get(16..16usize.saturating_add(k)).ok_or_else(bad)?;
            let body = data.get(16usize.saturating_add(k).saturating_add(s)..).ok_or_else(bad)?;
            Ok((body, Some((key_id(key), key.to_vec()))))
        }
        3 => {
            let n = u32at(8).ok_or_else(bad)?;
            let end = 12usize.saturating_add(n);
            let head = data.get(12..end).ok_or_else(bad)?;
            let body = data.get(end..).ok_or_else(bad)?;
            let mut crx_id = String::new();
            let mut keys = Vec::new();
            for (field, val) in proto_fields(head) {
                if field == 10000 {
                    for (f, v) in proto_fields(val) {
                        if f == 1 {
                            crx_id = hex_id(v);
                        }
                    }
                } else if field == 2 || field == 3 {
                    keys.extend(proto_fields(val).into_iter().filter(|(f, _)| *f == 1).map(|(_, v)| v));
                }
            }
            let key = keys.into_iter().find(|k| key_id(k) == crx_id);
            Ok((body, key.map(|k| (crx_id, k.to_vec()))))
        }
        v => Err(format!("CRX-Version {v} wird nicht unterstützt.")),
    }
}

/// Minimaler Protobuf-Leser: nur Felder mit Längenangabe.
fn proto_fields(mut d: &[u8]) -> Vec<(u64, &[u8])> {
    fn varint(d: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let (b, rest) = d.split_first()?;
            *d = rest;
            v |= u64::from(b & 0x7f) << (7 * i).min(63);
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = Vec::new();
    while !d.is_empty() {
        let Some(tag) = varint(&mut d) else { break };
        match tag & 7 {
            0 => {
                if varint(&mut d).is_none() {
                    break;
                }
            }
            2 => {
                let Some(n) = varint(&mut d) else { break };
                let Some(v) = usize::try_from(n).ok().and_then(|n| d.get(..n)) else { break };
                out.push((tag >> 3, v));
                d = &d[v.len()..];
            }
            _ => break,
        }
    }
    out
}

fn hex_id(b: &[u8]) -> String {
    b.iter().take(16).flat_map(|b| [(b'a' + (b >> 4)) as char, (b'a' + (b & 15)) as char]).collect()
}

fn key_id(key: &[u8]) -> String {
    hex_id(&Sha256::digest(key))
}

/// Prüft einen Pfad aus einem Archiv. Alles, was aus dem Zielordner herausführen könnte, wird abgelehnt.
fn safe_path(name: &str) -> Option<PathBuf> {
    let norm = name.replace('\\', "/");
    if norm.starts_with('/') || norm.contains(':') || norm.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for c in Path::new(&norm).components() {
        match c {
            Component::Normal(p) => {
                let s = p.to_str()?;
                let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
                let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                    || (stem.len() == 4
                        && (stem.starts_with("COM") || stem.starts_with("LPT"))
                        && stem.ends_with(|c: char| c.is_ascii_digit()));
                if device || s.ends_with(['.', ' ']) {
                    return None;
                }
                out.push(p);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn unpack(data: &[u8], dir: &Path, want_id: Option<&str>) -> Result<(), String> {
    let (body, key) = split_crx(data)?;
    if let Some(want) = want_id {
        match &key {
            Some((id, _)) if id == want => {}
            _ => return Err("Das heruntergeladene Paket gehört nicht zur gewünschten Erweiterung.".into()),
        }
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(body))
        .map_err(|_| "Die Datei ist kein gültiges ZIP- oder CRX-Paket.".to_string())?;
    if zip.len() > MAX_FILES {
        return Err("Das Paket enthält zu viele Dateien.".into());
    }
    // Manche ZIPs enthalten einen einzelnen Oberordner; der wird entfernt.
    let mut prefix = PathBuf::new();
    let names: Vec<String> = zip
        .file_names()
        .map(|s| s.map(|s| s.replace('\\', "/")))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("Paket beschädigt: {e}"))?;
    if !names.iter().any(|n| n == "manifest.json") {
        let mut m: Vec<&String> = names.iter().filter(|n| n.ends_with("/manifest.json")).collect();
        m.sort_by_key(|n| n.matches('/').count());
        let first = m.first().ok_or("Im Paket fehlt die manifest.json.")?;
        let p = first.trim_end_matches("manifest.json").trim_end_matches('/');
        prefix = safe_path(p).ok_or("Das Paket enthält unsichere Pfade.")?;
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| format!("Paket beschädigt: {e}"))?;
        let name = f.name().map_err(|e| format!("Paket beschädigt: {e}"))?.to_string();
        let rel = safe_path(&name)
            .ok_or_else(|| format!("Installation abgebrochen: unsicherer Pfad im Paket ({name})."))?;
        if f.is_symlink() {
            return Err("Installation abgebrochen: Das Paket enthält Verknüpfungen.".into());
        }
        let Ok(rel) = rel.strip_prefix(&prefix) else { continue };
        if rel.as_os_str().is_empty() || rel.starts_with("_metadata") {
            continue;
        }
        let dst = dir.join(rel);
        if !dst.starts_with(dir) {
            return Err("Installation abgebrochen: unsicherer Pfad im Paket.".into());
        }
        let io = |e: std::io::Error| format!("Entpacken fehlgeschlagen: {e}");
        if f.is_dir() {
            fs::create_dir_all(&dst).map_err(io)?;
            continue;
        }
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(io)?;
        }
        let mut out = fs::File::create(&dst).map_err(io)?;
        total += std::io::copy(&mut f.by_ref().take(MAX_BYTES - total + 1), &mut out).map_err(io)?;
        if total > MAX_BYTES {
            return Err("Das Paket ist entpackt zu groß.".into());
        }
    }
    // Der Schlüssel im Manifest sorgt dafür, dass die Erweiterung ihre ID aus dem Store behält.
    if let Some((_, k)) = key {
        let p = dir.join("manifest.json");
        let mut m = read_manifest(dir)?;
        if m.get("key").is_none()
            && let Some(o) = m.as_object_mut()
        {
            o.insert("key".into(), json!(b64(&k)));
            let t = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
            fs::write(p, t).map_err(|e| format!("Manifest konnte nicht geschrieben werden: {e}"))?;
        }
    }
    Ok(())
}

fn read_manifest(dir: &Path) -> Result<Value, String> {
    let t = fs::read_to_string(dir.join("manifest.json"))
        .map_err(|_| "Die manifest.json fehlt oder ist nicht lesbar.".to_string())?;
    let t = t.trim_start_matches('\u{feff}');
    serde_json::from_str(t)
        .or_else(|_| serde_json::from_str(&strip_comments(t)))
        .map_err(|e| format!("Die manifest.json ist ungültig: {e}"))
}

/// Chrome erlaubt `//`- und `/* */`-Kommentare im Manifest.
fn strip_comments(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut it = t.chars().peekable();
    let mut in_str = false;
    while let Some(c) = it.next() {
        if in_str {
            out.push(c);
            if c == '\\' {
                out.extend(it.next());
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '/' && it.peek() == Some(&'/') {
            for d in it.by_ref() {
                if d == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else if c == '/' && it.peek() == Some(&'*') {
            it.next();
            let mut last = ' ';
            for d in it.by_ref() {
                if last == '*' && d == '/' {
                    break;
                }
                last = d;
            }
        } else {
            in_str = c == '"';
            out.push(c);
        }
    }
    out
}

fn localize(dir: &Path, m: &Value, s: &str) -> String {
    let Some(key) = s.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")) else {
        return s.to_string();
    };
    let def = m["default_locale"].as_str().unwrap_or("en");
    for loc in ["de", def, "en"] {
        if loc.contains(['/', '\\', '.']) {
            continue;
        }
        let p = dir.join("_locales").join(loc).join("messages.json");
        let Ok(t) = fs::read_to_string(p) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')) else { continue };
        let hit = v.as_object().and_then(|o| o.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)));
        if let Some(msg) = hit.and_then(|(_, v)| v["message"].as_str()) {
            return msg.to_string();
        }
    }
    s.to_string()
}

fn icon(dir: &Path, m: &Value) -> Option<String> {
    let pick = |v: &Value| -> Option<String> {
        if let Some(s) = v.as_str() {
            return Some(s.to_string());
        }
        let mut l: Vec<(u32, String)> = v
            .as_object()?
            .iter()
            .filter_map(|(k, v)| Some((k.parse().ok()?, v.as_str()?.to_string())))
            .collect();
        l.sort();
        l.iter().find(|(s, _)| *s >= 32).or(l.last()).map(|(_, p)| p.clone())
    };
    let rel = pick(&m["icons"])
        .or_else(|| pick(&m["action"]["default_icon"]))
        .or_else(|| pick(&m["browser_action"]["default_icon"]))?;
    let rel = safe_path(rel.trim_start_matches('/'))?;
    let mime = match rel.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        _ => return None,
    };
    let p = dir.join(rel);
    if fs::metadata(&p).ok()?.len() > 300 * 1024 {
        return None;
    }
    Some(format!("data:{mime};base64,{}", b64(&fs::read(p).ok()?)))
}

fn page(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim_start_matches('/');
    let path = s.split(['?', '#']).next()?;
    safe_path(path)?;
    Some(s.to_string())
}

pub fn read_info(dir: &Path) -> Result<ExtInfo, String> {
    let m = read_manifest(dir)?;
    if !m.is_object() {
        return Err("Die manifest.json ist ungültig.".into());
    }
    let mv = m["manifest_version"].as_i64().unwrap_or(0);
    let name = localize(dir, &m, m["name"].as_str().unwrap_or(""));
    let version = m["version"].as_str().unwrap_or("").to_string();
    if name.is_empty() || version.is_empty() {
        return Err("Im Manifest fehlen Name oder Version.".into());
    }
    let unsupported = if m.get("theme").is_some() {
        Some("Das ist ein Chrome-Design. Kryvox hat eigene Themes unter „Design“.")
    } else if m.get("app").is_some() {
        Some("Das ist eine alte Chrome-App. Chrome-Apps werden nicht mehr unterstützt.")
    } else if mv < 3 {
        Some("Die Erweiterung nutzt Manifest V2. Aktuelle Chromium-Versionen, und damit auch WebView2, führen das nicht mehr aus. Frag nach einer Version mit Manifest V3.")
    } else {
        None
    }
    .map(String::from);

    let mut raw: Vec<String> = Vec::new();
    for k in ["permissions", "host_permissions"] {
        raw.extend(m[k].as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(String::from));
    }
    for cs in m["content_scripts"].as_array().into_iter().flatten() {
        raw.extend(cs["matches"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(String::from));
    }
    let mut permissions: Vec<String> = Vec::new();
    for p in &raw {
        let d = describe(p);
        if !permissions.contains(&d) {
            permissions.push(d);
        }
    }
    let mut warnings = Vec::new();
    for (key, text) in [
        ("sidePanel", "nutzt die Chrome-Seitenleiste, die es in WebView2 nicht gibt"),
        ("nativeMessaging", "braucht eventuell ein zusätzliches Programm auf dem PC"),
        ("identity", "meldet sich über das Chrome-Konto an, das hier fehlt"),
        ("tabGroups", "steuert Tab-Gruppen, die WebView2 nicht kennt"),
        ("tabCapture", "nimmt Tabs auf, was WebView2 eventuell nicht erlaubt"),
        ("debugger", "nutzt die Debugger-Schnittstelle"),
    ] {
        if raw.iter().any(|p| p == key) {
            warnings.push(text.to_string());
        }
    }
    if m.get("chrome_url_overrides").is_some() {
        warnings.push("möchte die Startseite ersetzen, was hier keine Wirkung hat".into());
    }
    if m.get("commands").is_some() {
        warnings.push("bringt eigene Tastenkürzel mit, die eventuell nicht reagieren".into());
    }
    Ok(ExtInfo {
        name,
        version,
        description: localize(dir, &m, m["description"].as_str().unwrap_or("")),
        icon: icon(dir, &m),
        popup: page(&m["action"]["default_popup"]).or_else(|| page(&m["browser_action"]["default_popup"])),
        options: page(&m["options_ui"]["page"]).or_else(|| page(&m["options_page"])),
        permissions,
        warnings,
        unsupported,
        enabled: true,
        path: dir.to_string_lossy().into_owned(),
        ..Default::default()
    })
}

fn describe(p: &str) -> String {
    match p {
        "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*" => "Alle Daten auf allen Websites lesen und ändern",
        "tabs" => "Geöffnete Tabs und ihre Adressen sehen",
        "activeTab" => "Auf den aktiven Tab zugreifen, wenn du die Erweiterung anklickst",
        "storage" | "unlimitedStorage" => "Eigene Daten auf diesem PC speichern",
        "history" => "Browserverlauf lesen und ändern",
        "bookmarks" => "Lesezeichen lesen und ändern",
        "cookies" => "Cookies lesen und ändern",
        "downloads" => "Downloads verwalten",
        "webRequest" | "webRequestBlocking" | "webNavigation" => "Netzwerkverkehr und Seitenaufrufe beobachten",
        "declarativeNetRequest" | "declarativeNetRequestWithHostAccess" | "declarativeNetRequestFeedback" => "Inhalte auf Seiten blockieren",
        "scripting" => "Skripte in Seiten ausführen",
        "notifications" => "Benachrichtigungen anzeigen",
        "contextMenus" => "Einträge im Kontextmenü hinzufügen",
        "clipboardRead" => "Zwischenablage lesen",
        "clipboardWrite" => "In die Zwischenablage schreiben",
        "geolocation" => "Deinen Standort abfragen",
        "management" => "Andere Erweiterungen verwalten",
        "nativeMessaging" => "Mit Programmen auf dem PC sprechen",
        "proxy" => "Proxy-Einstellungen ändern",
        "debugger" => "Seiten vollständig fernsteuern",
        "alarms" => "Aufgaben zeitgesteuert ausführen",
        "privacy" => "Datenschutz-Einstellungen ändern",
        "fontSettings" => "Schrifteinstellungen ändern",
        "offscreen" => "Unsichtbare Seiten im Hintergrund nutzen",
        _ if p.contains("://") => return format!("Daten auf {p} lesen und ändern"),
        _ => return format!("Schnittstelle „{p}“ verwenden"),
    }
    .into()
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;
    fn zip_with(names: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (n, c) in names {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    fn tmp(n: &str) -> PathBuf {
        std::env::temp_dir().join(format!("kryvox-ext-{n}-{}", now_ms()))
    }
    const M: &str = "{\"manifest_version\":3,\"name\":\"T\",\"version\":\"1.0\", // hi\n\"permissions\":[\"tabs\"]}";
    #[test]
    fn slip_is_rejected() {
        for bad in ["../x.txt", "a/../../x", "C:/x", "/x", "..\\x", "a/nul.txt", "x:y"] {
            let d = tmp("slip");
            fs::create_dir_all(&d).unwrap();
            assert!(unpack(&zip_with(&[("manifest.json", M), (bad, "x")]), &d, None).is_err(), "{bad}");
            let _ = fs::remove_dir_all(d);
        }
    }
    #[test]
    fn nested_folder_and_comments() {
        let d = tmp("ok");
        fs::create_dir_all(&d).unwrap();
        unpack(&zip_with(&[("ext/manifest.json", M), ("ext/a/b.js", "1")]), &d, None).unwrap();
        assert!(d.join("a/b.js").is_file());
        assert_eq!(read_info(&d).unwrap().permissions, ["Geöffnete Tabs und ihre Adressen sehen"]);
        let _ = fs::remove_dir_all(d);
    }
    #[test]
    fn crx3_key_and_id() {
        let key = b"schluessel".to_vec();
        let id = Sha256::digest(&key)[..16].to_vec();
        let ld = |f: u64, v: &[u8]| {
            let mut o = Vec::new();
            let mut t = f << 3 | 2;
            while t > 127 {
                o.push(t as u8 & 127 | 128);
                t >>= 7;
            }
            o.push(t as u8);
            o.push(v.len() as u8);
            o.extend(v);
            o
        };
        let mut head = ld(2, &ld(1, &key));
        head.extend(ld(10000, &ld(1, &id)));
        let mut crx = b"Cr24".to_vec();
        crx.extend(3u32.to_le_bytes());
        crx.extend((head.len() as u32).to_le_bytes());
        crx.extend(head);
        crx.extend(zip_with(&[("manifest.json", M)]));
        let d = tmp("crx");
        fs::create_dir_all(&d).unwrap();
        unpack(&crx, &d, Some(&hex_id(&id))).unwrap();
        assert_eq!(read_manifest(&d).unwrap()["key"], b64(&key));
        assert!(unpack(&crx, &d, Some(&"a".repeat(32))).is_err());
        let _ = fs::remove_dir_all(d);
    }
}
