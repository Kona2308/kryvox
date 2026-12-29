//! Erweiterungen installieren, abgleichen und verwalten (über das WebView2-Profil).
use crate::app::{App, app, with_win};
use crate::ext::{self, ExtInfo, Source};
use crate::io::{log, post_ui};
use crate::util::{get_bool, get_str, get_val, w as wstr};
use crate::web::{self, View};
use serde_json::json;
use std::path::PathBuf;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
};

type ExtList = Vec<ICoreWebView2BrowserExtension>;

fn list(p: &ICoreWebView2Profile7, done: impl FnOnce(ExtList) + 'static) {
    let h = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, l| {
        let mut out = Vec::new();
        if let Some(l) = l {
            for i in 0..get_val::<u32>(|p| unsafe { l.Count(p) }) {
                out.extend(unsafe { l.GetValueAtIndex(i) }.ok());
            }
        }
        done(out);
        Ok(())
    }));
    let _ = unsafe { p.GetBrowserExtensions(&h) };
}

fn ext_id(e: &ICoreWebView2BrowserExtension) -> String {
    get_str(|p| unsafe { e.Id(p) })
}

fn error_text(e: &windows::core::Error) -> String {
    match e.code().0 as u32 {
        0x8007_0002 => "Das Manifest ist ungültig oder eine darin genannte Datei fehlt.".into(),
        0x8007_0032 => "Die Laufzeit unterstützt diese Erweiterung nicht.".into(),
        _ => format!("Die WebView2-Laufzeit lehnt die Erweiterung ab ({}).", e.message()),
    }
}

/// Einmal pro Programmstart: fehlende Erweiterungen erneut laden, verwaiste Ordner löschen.
pub fn sync(a: &Rc<App>, v: &View) {
    if a.exts_synced.replace(true) {
        return;
    }
    let mut keep: Vec<String> = a.exts.borrow().iter().map(|e| e.path.clone()).collect();
    keep.extend(a.staged.borrow().values().map(|s| s.0.to_string_lossy().into_owned()));
    let root = a.dir.join("Erweiterungen");
    a.io.run(move |_| {
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            if !keep.iter().any(|k| std::path::Path::new(k) == e.path()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    });
    if a.exts.borrow().is_empty() {
        return;
    }
    let Some(p) = v.profile::<ICoreWebView2Profile7>() else { return };
    let p2 = p.clone();
    list(&p, move |found| {
        let Some(a) = app() else { return };
        for e in a.exts.borrow().clone() {
            match found.iter().find(|f| ext_id(f) == e.id) {
                Some(f) => {
                    if get_bool(|p| unsafe { f.IsEnabled(p) }) != e.enabled {
                        set_enabled(f, e.enabled);
                    }
                }
                None => {
                    let h = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |r, x| {
                        if let Some(a) = app() {
                            log(&a.io, format!("Erweiterung neu geladen: {}", r.is_ok()));
                        }
                        if let Some(x) = x.filter(|_| !e.enabled) {
                            set_enabled(&x, false);
                        }
                        Ok(())
                    }));
                    let _ = unsafe { p2.AddBrowserExtension(&wstr(&e.path), &h) };
                }
            }
        }
    });
}

fn set_enabled(e: &ICoreWebView2BrowserExtension, on: bool) {
    let h = BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(())));
    let _ = unsafe { e.Enable(on, &h) };
}

/// Prüft und entpackt im Hintergrund, danach fragt die Oberfläche nach.
pub fn stage(a: &Rc<App>, win: u64, src: Source) {
    let root = a.dir.clone();
    a.io.query(move |_| ext::stage(&root, src), move |r| staged(win, r));
}

fn staged(win: u64, r: Result<(PathBuf, ExtInfo), String>) {
    let Some(a) = app() else { return };
    let Some(w) = a.win(win) else { return };
    match r {
        Ok((dir, info)) => {
            let token = a.id();
            w.emit(&json!({"ev":"extConfirm","token":token,"info":info}));
            a.staged.borrow_mut().insert(token, (dir, info));
        }
        Err(e) => w.emit(&json!({"ev":"extError","text":e})),
    }
}

pub fn from_store(a: &Rc<App>, win: u64, id: String) {
    if !ext::valid_id(&id) {
        return;
    }
    let ver: String = crate::ui::runtime(a).split(' ').next().unwrap_or("120.0.0.0").to_string();
    let root = a.dir.clone();
    with_win(win, |_, w| w.emit(&json!({"ev":"extBusy","id":id})));
    let started = std::thread::Builder::new().name("kryvox-store".into()).spawn(move || {
        let url = format!(
            "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={ver}&acceptformat=crx2,crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
        );
        let r = crate::net::get(&url, 300 * 1024 * 1024)
            .and_then(|d| {
                if d.is_empty() {
                    Err("Der Store liefert für diese Erweiterung kein Paket.".into())
                } else {
                    Ok(d)
                }
            })
            .and_then(|data| ext::stage(&root, Source::Store { id, data }));
        post_ui(move || staged(win, r));
    });
    if started.is_err() {
        with_win(win, |_, w| w.emit(&json!({"ev":"extError","text":"Der Download konnte nicht gestartet werden."})));
    }
}

pub fn confirm(a: &Rc<App>, win: u64, token: u64, ok: bool) {
    let st = a.staged.borrow_mut().remove(&token);
    let Some((dir, mut info)) = st else { return };
    if !ok || info.unsupported.is_some() {
        a.io.run(move |_| {
            let _ = std::fs::remove_dir_all(dir);
        });
        return;
    }
    web::with_normal(a, move |a, v| {
        let fail = {
            let dir = dir.clone();
            move |t: String| {
                if let Some(a) = app() {
                    log(&a.io, format!("Erweiterung nicht installiert: {t}"));
                    let dir = dir.clone();
                    a.io.run(move |_| {
                        let _ = std::fs::remove_dir_all(dir);
                    });
                }
                with_win(win, |_, w| w.emit(&json!({"ev":"extError","text":t})));
            }
        };
        let p = match v {
            Ok(v) => v.profile::<ICoreWebView2Profile7>(),
            Err(e) => return fail(e),
        };
        let Some(p) = p else { return fail("Diese WebView2-Version unterstützt keine Erweiterungen.".into()) };
        let f2 = fail.clone();
        let h = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |r, x| {
            let x = match (r, x) {
                (Ok(()), Some(x)) => x,
                (Err(e), _) => {
                    f2(error_text(&e));
                    return Ok(());
                }
                _ => {
                    f2("Die Installation lieferte kein Ergebnis.".into());
                    return Ok(());
                }
            };
            let Some(a) = app() else { return Ok(()) };
            info.id = ext_id(&x);
            info.enabled = true;
            let old = {
                let mut l = a.exts.borrow_mut();
                let old = l.iter().position(|e| e.id == info.id).map(|i| l.remove(i));
                l.push(info.clone());
                old
            };
            if let Some(o) = old {
                a.io.run(move |_| {
                    let _ = std::fs::remove_dir_all(o.path);
                });
            }
            a.save_exts();
            with_win(win, |_, w| w.toast(&format!("„{}“ ist installiert.", info.name)));
            Ok(())
        }));
        if let Err(e) = unsafe { p.AddBrowserExtension(&wstr(&dir.to_string_lossy()), &h) } {
            fail(error_text(&e));
        }
        let _ = a;
    });
}

fn with_ext(a: &Rc<App>, id: String, f: impl FnOnce(Option<ICoreWebView2BrowserExtension>) + 'static) {
    web::with_normal(a, move |_, v| {
        match v.ok().and_then(|v| v.profile::<ICoreWebView2Profile7>()) {
            Some(p) => list(&p, move |l| f(l.into_iter().find(|e| ext_id(e) == id))),
            None => f(None),
        }
    });
}

pub fn enable(a: &Rc<App>, win: u64, id: String, on: bool) {
    let i2 = id.clone();
    with_ext(a, id, move |e| {
        let Some(e) = e else {
            with_win(win, |_, w| w.toast("Die Erweiterung ist nicht geladen."));
            return;
        };
        let h = BrowserExtensionEnableCompletedHandler::create(Box::new(move |r| {
            let Some(a) = app() else { return Ok(()) };
            if r.is_ok()
                && let Some(x) = a.exts.borrow_mut().iter_mut().find(|x| x.id == i2)
            {
                x.enabled = on;
            }
            a.save_exts();
            Ok(())
        }));
        let _ = unsafe { e.Enable(on, &h) };
    });
}

pub fn remove(a: &Rc<App>, win: u64, id: String) {
    let i2 = id.clone();
    let finish = move || {
        let Some(a) = app() else { return };
        let gone = {
            let mut l = a.exts.borrow_mut();
            l.iter().position(|e| e.id == i2).map(|i| l.remove(i))
        };
        if let Some(g) = gone {
            with_win(win, |_, w| w.toast(&format!("„{}“ wurde entfernt.", g.name)));
            a.io.run(move |_| {
                let _ = std::fs::remove_dir_all(g.path);
            });
        }
        a.save_exts();
    };
    with_ext(a, id, move |e| match e {
        Some(e) => {
            let h = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |r| {
                match r {
                    Ok(()) => finish(),
                    Err(e) => with_win(win, |_, w| w.toast(&format!("Entfernen fehlgeschlagen: {}", e.message()))),
                }
                Ok(())
            }));
            let _ = unsafe { e.Remove(&h) };
        }
        None => finish(),
    });
}
