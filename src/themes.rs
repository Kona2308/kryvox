//! Eigene Themes speichern, als Datei weitergeben und Mediendateien übernehmen.
use crate::app::{App, Win, app, with_win};
use crate::dialogs::{self, Pick};
use crate::util::{b64, now_ms, safe_name, unb64};
use serde_json::{Value, json};
use std::path::Path;
use std::rc::Rc;

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "avif", "bmp"];
const VIDEOS: &[&str] = &["mp4", "webm"];
const SOUNDS: &[&str] = &["mp3", "wav", "ogg", "m4a"];
const FILTER: [(&str, &str); 1] = [("Kryvox-Theme", "*.kryvoxtheme")];

fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Nur reine Dateinamen mit erlaubter Endung, wie sie `pick_media` vergibt.
fn media_ok(name: &str) -> bool {
    let e = ext_of(name);
    let e = e.as_str();
    name.len() < 80
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && !name.starts_with('.')
        && (IMAGES.contains(&e) || VIDEOS.contains(&e) || SOUNDS.contains(&e))
}

/// Alle Mediennamen, auf die eine Gestaltung verweist.
fn media_refs(d: &Value) -> Vec<String> {
    let mut out: Vec<String> = [&d["bg"]["file"], &d["logoFile"]].iter().filter_map(|v| v.as_str()).map(String::from).collect();
    out.extend(d["sounds"]["files"].as_object().into_iter().flat_map(|o| o.values()).filter_map(|v| v.as_str()).map(String::from));
    out.retain(|n| media_ok(n));
    out
}

pub fn save(a: &Rc<App>, w: &Rc<Win>, name: String, design: Value) {
    let name: String = name.trim().chars().take(60).collect();
    if name.is_empty() || !design.is_object() {
        return;
    }
    {
        let mut t = a.themes.borrow_mut();
        if !t.is_array() {
            *t = json!([]);
        }
        if let Some(l) = t.as_array_mut() {
            l.retain(|x| x["name"] != name.as_str());
            l.push(json!({"id":format!("eigen-{}", now_ms()),"name":name,"design":design}));
        }
    }
    a.save_themes();
    w.toast(&format!("Theme „{name}“ gespeichert."));
}

pub fn export(a: &Rc<App>, w: &Rc<Win>, name: String, design: Value) {
    let file = format!("{}.kryvoxtheme", safe_name(&name));
    let Some(path) = dialogs::pick(w.hwnd, "Theme exportieren", Pick::Save(&FILTER, &file)) else { return };
    let win = w.id;
    a.io.query(
        move |s| {
            let mut media = serde_json::Map::new();
            let mut skipped = false;
            for n in media_refs(&design) {
                match std::fs::read(s.dir.join("Medien").join(&n)) {
                    Ok(d) if d.len() < 40_000_000 => {
                        media.insert(n, json!(b64(&d)));
                    }
                    _ => skipped = true,
                }
            }
            let v = json!({"format":"kryvox-theme","version":1,"name":name,"design":design,"media":media});
            crate::store::write_atomic(Path::new(&path), v.to_string().as_bytes()).map(|_| skipped).map_err(|e| e.to_string())
        },
        move |r| {
            with_win(win, |_, w| match r {
                Ok(false) => w.toast("Theme exportiert."),
                Ok(true) => w.toast("Theme exportiert, aber eine Mediendatei war zu groß oder fehlte."),
                Err(e) => w.toast(&format!("Export fehlgeschlagen: {e}")),
            })
        },
    );
}

pub fn import(a: &Rc<App>, w: &Rc<Win>) {
    let Some(path) = dialogs::pick(w.hwnd, "Theme importieren", Pick::Open(&FILTER)) else { return };
    let win = w.id;
    a.io.query(
        move |s| -> Result<(String, Value), String> {
            let bad = "Das ist keine gültige Kryvox-Theme-Datei.";
            let len = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
            if len > 250_000_000 {
                return Err("Die Theme-Datei ist zu groß.".into());
            }
            let t = std::fs::read_to_string(&path).map_err(|_| bad)?;
            let mut v: Value = serde_json::from_str(&t).map_err(|_| bad)?;
            if v["format"] != "kryvox-theme" || !v["design"].is_object() {
                return Err(bad.into());
            }
            // Medien bekommen neue Namen, damit nichts Vorhandenes überschrieben wird.
            let mut d = v["design"].take();
            for (i, n) in media_refs(&d).into_iter().enumerate() {
                let new = v["media"][&n].as_str().and_then(unb64).and_then(|bytes| {
                    let f = format!("import-{}-{i}.{}", now_ms(), ext_of(&n));
                    std::fs::write(s.dir.join("Medien").join(&f), bytes).ok().map(|_| f)
                });
                replace(&mut d, &n, new.as_deref());
            }
            let name = v["name"].as_str().unwrap_or("Importiert").to_string();
            Ok((name, d))
        },
        move |r| {
            with_win(win, |_, w| match r {
                Ok((name, d)) => {
                    // Die Oberfläche prüft jeden Wert, fragt bei eigenem CSS nach und speichert dann.
                    w.emit(&json!({"ev":"themeImported","name":name,"design":d}));
                }
                Err(e) => w.toast(&format!("Import fehlgeschlagen: {e}")),
            })
        },
    );
}

fn replace(d: &mut Value, old: &str, new: Option<&str>) {
    let v = new.map(Value::from).unwrap_or(Value::Null);
    if d["bg"]["file"] == old {
        d["bg"]["file"] = v.clone();
    }
    if d["logoFile"] == old {
        d["logoFile"] = v.clone();
    }
    if let Some(o) = d["sounds"]["files"].as_object_mut() {
        for x in o.values_mut().filter(|x| **x == old) {
            *x = v.clone();
        }
    }
}

/// Kopiert eine Datei in den Medienordner und meldet den neuen Namen.
/// Nicht mehr benutzte Dateien räumt der nächste Programmstart weg.
pub fn pick_media(a: &Rc<App>, w: &Rc<Win>, slot: String) {
    let (title, list): (&str, Vec<&str>) = match slot.as_str() {
        "bg" => ("Hintergrundbild oder Video wählen", [IMAGES, VIDEOS].concat()),
        "logo" => ("Eigenes Logo wählen", IMAGES.to_vec()),
        s if s.starts_with("sound:") => ("Sounddatei wählen", SOUNDS.to_vec()),
        _ => return,
    };
    let spec = list.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
    let Some(p) = dialogs::pick(w.hwnd, title, Pick::Open(&[("Medien", &spec)])) else { return };
    let win = w.id;
    let list: Vec<String> = list.into_iter().map(String::from).collect();
    a.io.query(
        move |s| -> Result<String, String> {
            let e = ext_of(&p);
            if !list.contains(&e) {
                return Err("Dieses Dateiformat wird nicht unterstützt.".into());
            }
            let f = format!("medium-{}.{e}", now_ms());
            std::fs::copy(&p, s.dir.join("Medien").join(&f)).map_err(|e| e.to_string())?;
            Ok(f)
        },
        move |r| {
            with_win(win, |_, w| match r {
                Ok(f) => w.emit(&json!({"ev":"media","slot":slot,"file":f})),
                Err(e) => w.toast(&format!("Datei konnte nicht übernommen werden: {e}")),
            })
        },
    );
}

/// Löscht Mediendateien, auf die weder Gestaltung noch gespeicherte Themes verweisen.
pub fn clean_media() {
    let Some(a) = app() else { return };
    let mut keep = media_refs(&a.settings.borrow().design);
    for t in a.themes.borrow().as_array().into_iter().flatten() {
        keep.extend(media_refs(&t["design"]));
    }
    a.io.run(move |s| {
        for e in std::fs::read_dir(s.dir.join("Medien")).into_iter().flatten().flatten() {
            if !keep.iter().any(|k| e.file_name().to_string_lossy() == k.as_str()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_names() {
        assert!(media_ok("medium-1.png"));
        for n in ["../x.png", "a/b.png", "x.exe", ".png", "a b.png", "C:x.png"] {
            assert!(!media_ok(n), "{n}");
        }
    }
}
