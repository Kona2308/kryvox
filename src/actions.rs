//! Setzt geprüfte Befehle der Oberfläche und Tastenkürzel um.
use crate::app::{App, Win, app, with_win};
use crate::cmd::Cmd;
use crate::dialogs::{self, Pick};
use crate::io::post_ui;
use crate::on;
use crate::util::{get_str, get_val, is_web, now_ms, resolve_input, unb64, w as wstr};
use crate::web::{self, permission_name};
use crate::{downloads, extensions, themes, window};
use serde_json::{Value, json};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::core::Interface;

pub fn shortcut(win: u64, popup: Option<u64>, name: &str) {
    if let Some(p) = popup {
        // In Pop-ups gelten nur Aktionen, die sich auf das Pop-up selbst beziehen.
        let v = app().and_then(|a| a.popups.borrow().iter().find(|x| x.id == p).and_then(|x| x.view.clone()));
        match (name, v) {
            ("closeTab", _) => window::close_popup(p),
            ("reload" | "hardReload", Some(v)) => {
                let _ = unsafe { v.wv.Reload() };
            }
            ("devtools", Some(v)) => {
                let _ = unsafe { v.wv.OpenDevToolsWindow() };
            }
            _ => {}
        }
        return;
    }
    if app().is_some_and(|a| a.win(win).is_none()) {
        return crate::apps::shortcut(win, name);
    }
    with_win(win, |a, w| action(a, w, name));
}

fn action(a: &Rc<App>, w: &Rc<Win>, name: &str) {
    let id = w.active.get();
    let nth = |n: usize| w.tabs.borrow().get(n).map(|t| t.id);
    let step = |d: isize| {
        let t = w.tabs.borrow();
        let n = t.len() as isize;
        let i = t.iter().position(|t| t.id == id).unwrap_or(0) as isize;
        (n > 0).then(|| t[((i + d + n) % n) as usize].id)
    };
    match name {
        "newTab" => {
            a.open_tab(w, "kryvox://start", false, None);
            to_ui(w, "focusAddress");
        }
        "closeTab" => a.close_tab(w, id),
        "reopenTab" => a.reopen(w),
        "duplicateTab" => duplicate(a, w, id),
        "muteTab" => {
            let on = w.tab(id, |t| !t.muted).unwrap_or(false);
            mute(a, w, id, on);
        }
        "nextTab" => step(1).into_iter().for_each(|i| a.activate(w, i)),
        "prevTab" => step(-1).into_iter().for_each(|i| a.activate(w, i)),
        "lastTab" => {
            let last = w.tabs.borrow().last().map(|t| t.id);
            last.into_iter().for_each(|i| a.activate(w, i));
        }
        "back" => a.back(w),
        "forward" => a.forward(w),
        "reload" => a.reload(w, id, false),
        "hardReload" => a.reload(w, id, true),
        "home" => a.show_internal(w, id, "kryvox://start"),
        "zoomIn" | "zoomOut" | "zoomReset" => zoom(w, name),
        "fullscreen" => {
            w.fs_by_page.set(false);
            window::set_fullscreen(w, !w.fullscreen.get());
        }
        "print" => {
            if let Some(v) = w.active_view().and_then(|v| v.wv.cast::<ICoreWebView2_16>().ok()) {
                let _ = unsafe { v.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER) };
            }
        }
        "devtools" => {
            if let Some(v) = w.active_view() {
                let _ = unsafe { v.wv.OpenDevToolsWindow() };
            }
        }
        "bookmarks" | "history" | "downloads" | "extensions" | "settings" | "design" | "apps" | "about" => page(a, w, name),
        "privateWindow" => window::open_private(a, None),
        "focusAddress" | "find" | "bookmarkPage" | "controlPanel" | "toggleSidebar" | "clearData" => to_ui(w, name),
        n if n.starts_with("tab") => {
            if let Some(i) = n[3..].parse::<usize>().ok().and_then(|n| nth(n.wrapping_sub(1))) {
                a.activate(w, i);
            }
        }
        _ => {}
    }
}

fn to_ui(w: &Rc<Win>, name: &str) {
    if w.fullscreen.get() && !w.fs_by_page.get() {
        window::set_fullscreen(w, false);
    }
    w.focus_ui();
    w.emit(&json!({"ev":"action","name":name}));
}

/// Öffnet eine interne Seite oder springt zu ihr, wenn sie schon offen ist.
fn page(a: &Rc<App>, w: &Rc<Win>, name: &str) {
    let url = format!("kryvox://{name}");
    let open = w.tabs.borrow().iter().find(|t| t.url == url).map(|t| t.id);
    match open {
        Some(i) => a.activate(w, i),
        None => {
            let id = w.active.get();
            if w.tab(id, |t| t.url == "kryvox://start") == Some(true) {
                a.navigate(w, id, &url);
            } else {
                a.open_tab(w, &url, false, None);
            }
        }
    }
}

fn duplicate(a: &Rc<App>, w: &Rc<Win>, id: u64) {
    let Some(url) = w.tab(id, |t| t.url.clone()) else { return };
    let at = w.tabs.borrow().iter().position(|t| t.id == id).unwrap_or(0);
    let n = a.open_tab(w, &url, false, None);
    a.move_tab(w, n, at + 1);
}

fn mute(a: &Rc<App>, w: &Rc<Win>, id: u64, on: bool) {
    let v = w.tab(id, |t| {
        t.muted = on;
        t.view.clone()
    });
    if let Some(Some(v)) = v {
        v.mute(on);
    }
    a.changed(w);
}

fn zoom(w: &Rc<Win>, name: &str) {
    const STEPS: [f64; 16] =
        [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 5.0];
    let Some(v) = w.active_view() else { return };
    let z = get_val::<f64>(|p| unsafe { v.ctl.ZoomFactor(p) });
    let n = match name {
        "zoomIn" => STEPS.iter().copied().find(|s| *s > z + 0.01).unwrap_or(5.0),
        "zoomOut" => STEPS.iter().rev().copied().find(|s| *s < z - 0.01).unwrap_or(0.25),
        _ => 1.0,
    };
    let _ = unsafe { v.ctl.SetZoomFactor(n) };
    // Setzen über die API löst kein Ereignis aus.
    w.tab(w.active.get(), |t| t.zoom = n);
    if let Some(a) = app() {
        a.changed(w);
    }
}

fn find(w: &Rc<Win>, term: String, case: bool) {
    let old = w.find.borrow_mut().take();
    if let Some(f) = old {
        let _ = unsafe { f.Stop() };
    }
    let Some(v) = w.active_view().filter(|_| !term.is_empty()) else {
        w.emit(&json!({"ev":"find","index":0,"count":0}));
        return;
    };
    let run = || -> windows::core::Result<()> {
        let a = app().ok_or_else(windows::core::Error::empty)?;
        let env = a.env.borrow().clone().ok_or_else(windows::core::Error::empty)?;
        let win = w.id;
        unsafe {
            let o = env.cast::<ICoreWebView2Environment15>()?.CreateFindOptions()?;
            o.SetFindTerm(&wstr(&term))?;
            o.SetIsCaseSensitive(case)?;
            o.SetShouldHighlightAllMatches(true)?;
            o.SetSuppressDefaultFindDialog(true)?;
            let f = v.wv.cast::<ICoreWebView2_28>()?.Find()?;
            let report = move |f: Option<ICoreWebView2Find>| {
                if let Some(f) = f {
                    let i = get_val::<i32>(|p| f.ActiveMatchIndex(p));
                    let n = get_val::<i32>(|p| f.MatchCount(p));
                    with_win(win, |_, w| w.emit(&json!({"ev":"find","index":i,"count":n})));
                }
            };
            on!(f, add_MatchCountChanged, FindMatchCountChangedEventHandler, move |f, _| report(f));
            on!(f, add_ActiveMatchIndexChanged, FindActiveMatchIndexChangedEventHandler, move |f, _| report(f));
            let h = FindStartCompletedHandler::create(Box::new(|_| Ok(())));
            f.Start(&o, &h)?;
            *w.find.borrow_mut() = Some(f);
        }
        Ok(())
    };
    if let Err(e) = run() {
        w.toast(&format!("Suche nicht möglich: {}", e.message()));
    }
}

fn send_bookmarks(a: &App) {
    a.io.query(|s| s.bookmarks(), |b| {
        if let Some(a) = app() {
            a.emit_all(&json!({"ev":"bookmarks","items":b}));
        }
    });
}

fn suggest(a: &Rc<App>, win: u64, q: String, seq: u32) {
    let online = a.settings.borrow().online_suggest && a.win(win).is_some_and(|w| !w.private);
    let q2 = q.clone();
    let send = move |items: Value, web: Value| {
        with_win(win, |_, w| w.emit(&json!({"ev":"suggest","seq":seq,"items":items,"web":web})));
    };
    a.io.query(move |s| s.suggest(&q), move |v| send(v, Value::Null));
    if online && !q2.contains("://") {
        std::thread::spawn(move || {
            let url = format!("https://duckduckgo.com/ac/?type=list&q={}", crate::util::encode_query(&q2));
            let v = crate::net::get(&url, 100_000).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
            if let Some(list) = v.and_then(|v| v.get(1).cloned()) {
                post_ui(move || with_win(win, |_, w| w.emit(&json!({"ev":"suggest","seq":seq,"items":null,"web":list}))));
            }
        });
    }
}

fn clear_data(a: &Rc<App>, w: &Rc<Win>, kinds: Vec<String>, hours: u32) {
    let since = if hours == 0 { 0 } else { now_ms() - i64::from(hours) * 3_600_000 };
    let has = |k: &str| kinds.iter().any(|x| x == k);
    let mut mask = 0i32;
    for (k, m) in [
        ("history", COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY),
        ("cookies", COREWEBVIEW2_BROWSING_DATA_KINDS_COOKIES),
        ("cache", COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE),
        ("cache", COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE),
        ("site", COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_DOM_STORAGE),
        ("downloads", COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY),
        ("autofill", COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL),
        ("passwords", COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE),
    ] {
        if has(k) {
            mask |= m.0;
        }
    }
    if has("history") {
        a.io.run(move |s| s.clear_history(since));
        w.closed.borrow_mut().clear();
        a.changed(w);
    }
    if has("downloads") {
        a.io.run(move |s| s.clear_downloads(since));
        downloads::send(a);
    }
    if mask == 0 {
        w.toast("Nichts ausgewählt.");
        return;
    }
    let win = w.id;
    web::with_normal(a, move |_, v| {
        let done = move |ok: bool, e: String| {
            with_win(win, |_, w| {
                w.toast(&if ok { "Daten gelöscht.".into() } else { format!("Löschen fehlgeschlagen: {e}") });
                w.emit(&json!({"ev":"cleared"}));
            });
        };
        let p = match v {
            Ok(v) => v.profile::<ICoreWebView2Profile2>(),
            Err(e) => return done(false, e),
        };
        let Some(p) = p else { return done(false, "Profil nicht verfügbar".into()) };
        let h = ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
            done(r.is_ok(), r.err().map(|e| e.message()).unwrap_or_default());
            Ok(())
        }));
        let k = COREWEBVIEW2_BROWSING_DATA_KINDS(mask);
        let r = unsafe {
            if since == 0 {
                p.ClearBrowsingData(k, &h)
            } else {
                p.ClearBrowsingDataInTimeRange(k, since as f64 / 1000.0, now_ms() as f64 / 1000.0, &h)
            }
        };
        if let Err(e) = r {
            done(false, e.message());
        }
    });
}

fn site_permissions(a: &Rc<App>, win: u64) {
    web::with_normal(a, move |_, v| {
        let Some(p) = v.ok().and_then(|v| v.profile::<ICoreWebView2Profile4>()) else { return };
        let h = GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
            let mut out = Vec::new();
            if let Some(l) = list {
                for i in 0..get_val::<u32>(|p| unsafe { l.Count(p) }) {
                    let Ok(s) = (unsafe { l.GetValueAtIndex(i) }) else { continue };
                    let kind = get_val::<COREWEBVIEW2_PERMISSION_KIND>(|p| unsafe { s.PermissionKind(p) });
                    let st = get_val::<COREWEBVIEW2_PERMISSION_STATE>(|p| unsafe { s.PermissionState(p) });
                    out.push(json!({"kind":kind.0,"name":permission_name(kind).unwrap_or("Sonstiges"),
                        "origin":get_str(|p| unsafe { s.PermissionOrigin(p) }),"allow":st==COREWEBVIEW2_PERMISSION_STATE_ALLOW}));
                }
            }
            with_win(win, |_, w| w.emit(&json!({"ev":"sitePermissions","items":out})));
            Ok(())
        }));
        let _ = unsafe { p.GetNonDefaultPermissionSettings(&h) };
    });
}

pub fn handle(a: &Rc<App>, w: &Rc<Win>, c: Cmd) {
    let win = w.id;
    match c {
        Cmd::Ready => {
            w.ui_ready.set(true);
            w.emit(&w.state());
            w.emit(&json!({"ev":"icons","icons":w.icons()}));
            send_bookmarks(a);
            downloads::send(a);
            window::layout(w);
            if let Some(n) = a.notice.borrow_mut().take() {
                w.emit(&n);
            }
        }
        Cmd::Painted => a.mark("oberflaeche_sichtbar"),
        Cmd::Layout { layout } => {
            if *w.layout.borrow() != layout {
                *w.layout.borrow_mut() = layout;
                window::layout(w);
            }
        }
        Cmd::Action { name } => action(a, w, &name),
        Cmd::NewTab { url, background } => {
            let url = url.unwrap_or_else(|| "kryvox://start".into());
            a.open_tab(w, &resolve_input(&url, a.settings.borrow().clone().search_url()), background, None);
        }
        Cmd::Activate { id } => a.activate(w, id),
        Cmd::CloseTab { id } => a.close_tab(w, id),
        Cmd::CloseOthers { id } | Cmd::CloseRight { id } => {
            let right = matches!(c, Cmd::CloseRight { .. });
            let ids: Vec<u64> = {
                let t = w.tabs.borrow();
                let at = t.iter().position(|t| t.id == id).unwrap_or(0);
                t.iter()
                    .enumerate()
                    .filter(|(i, t)| t.id != id && !t.pinned && (!right || *i > at))
                    .map(|(_, t)| t.id)
                    .collect()
            };
            a.activate(w, id);
            for i in ids {
                a.close_tab(w, i);
            }
        }
        Cmd::MoveTab { id, index } => a.move_tab(w, id, index),
        Cmd::PinTab { id, on } => a.pin(w, id, on),
        Cmd::MuteTab { id, on } => mute(a, w, id, on),
        Cmd::DuplicateTab { id } => duplicate(a, w, id),
        Cmd::SleepTab { id } => a.sleep_tab(w, id),
        Cmd::KillTab { id } => {
            let active = w.active.get() == id;
            a.unload_tab(w, id, active.then_some("Du hast diesen Tab beendet."));
        }
        Cmd::ReloadTab { id } => a.reload(w, id, false),
        Cmd::Navigate { input, new_tab } => {
            if input.trim().is_empty() {
                return;
            }
            let url = resolve_input(&input, a.settings.borrow().clone().search_url());
            if new_tab {
                a.open_tab(w, &url, false, None);
            } else {
                a.navigate(w, w.active.get(), &url);
            }
        }
        Cmd::Stop => {
            if let Some(v) = w.active_view() {
                let _ = unsafe { v.wv.Stop() };
            }
        }
        Cmd::Find { term, case } => find(w, term, case),
        Cmd::FindStep { back } => {
            let f = w.find.borrow().clone();
            if let Some(f) = f {
                let _ = unsafe { if back { f.FindPrevious() } else { f.FindNext() } };
            }
        }
        Cmd::FindStop => {
            w.stop_find();
            w.focus_page();
        }
        Cmd::Window { op } => window::op(w, &op),
        Cmd::FocusPage => w.focus_page(),
        Cmd::Backdrop => {
            if let Some(v) = w.active_view() {
                web::snapshot(&v, win);
            }
        }
        Cmd::CaptureKeys { on } => w.capture.set(on),
        Cmd::Suggest { q, seq } => suggest(a, win, q, seq),
        Cmd::Bookmarks => send_bookmarks(a),
        Cmd::AddBookmark { url, title, folder } => {
            a.io.run(move |s| s.add_bookmark(&url, &title, &folder));
            send_bookmarks(a);
        }
        Cmd::EditBookmark { id, url, title, folder } => {
            a.io.run(move |s| s.edit_bookmark(id, &url, &title, &folder));
            send_bookmarks(a);
        }
        Cmd::DeleteBookmark { id } => {
            a.io.run(move |s| s.delete_bookmark(id));
            send_bookmarks(a);
        }
        Cmd::OrderBookmarks { ids } => {
            a.io.run(move |s| s.order_bookmarks(&ids));
            send_bookmarks(a);
        }
        Cmd::PickPasswords => crate::passwords::pick(a, win),
        Cmd::ImportPasswords { delete } => crate::passwords::import(a, win, delete),
        Cmd::DropPasswords => *a.pw_pending.borrow_mut() = None,
        Cmd::PickBookmarks => {
            let Some(p) = dialogs::pick(w.hwnd, "Lesezeichen importieren", Pick::Open(&[("HTML-Lesezeichen", "*.html;*.htm")])) else {
                return;
            };
            a.io.query(
                move |_| match std::fs::metadata(&p) {
                    Ok(m) if m.len() < 30_000_000 => std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).ok(),
                    _ => None,
                },
                move |t| {
                    with_win(win, |_, w| match t {
                        Some(t) => w.emit(&json!({"ev":"bookmarkFile","html":t})),
                        None => w.toast("Die Datei konnte nicht gelesen werden."),
                    })
                },
            );
        }
        Cmd::ImportBookmarks { items } => {
            let n = items.iter().filter(|i| is_web(&i.url)).count();
            a.io.run(move |s| {
                s.batch(|s| {
                    for i in items.iter().filter(|i| is_web(&i.url)) {
                        s.add_bookmark(&i.url, &i.title, &i.folder);
                    }
                });
            });
            send_bookmarks(a);
            w.toast(&format!("{n} Lesezeichen importiert."));
        }
        Cmd::History { q, offset } => a.io.query(
            move |s| s.history(&q, offset),
            move |v| with_win(win, |_, w| w.emit(&json!({"ev":"history","offset":offset,"items":v}))),
        ),
        Cmd::DeleteHistory { id } => a.io.run(move |s| s.delete_history(id)),
        Cmd::Downloads => downloads::send(a),
        Cmd::DownloadOp { id, op } => downloads::op(a, id, &op),
        Cmd::StoredDownloadOp { id, op } => downloads::stored_op(a, win, id, op),
        Cmd::PickDownloadDir => {
            if let Some(p) = dialogs::pick(w.hwnd, "Download-Ordner wählen", Pick::Folder) {
                a.update_settings(json!({"downloadDir":p}));
            }
        }
        Cmd::Permission { id, allow } => {
            let p = a.perms.borrow_mut().remove(&id);
            if let Some(p) = p {
                let st = if allow { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY };
                unsafe {
                    let _ = p.args.SetState(st);
                    let _ = p.deferral.Complete();
                }
            }
        }
        Cmd::SitePermissions => site_permissions(a, win),
        Cmd::ResetPermission { kind, origin } => web::with_normal(a, move |a, v| {
            let Some(p) = v.ok().and_then(|v| v.profile::<ICoreWebView2Profile4>()) else { return };
            let a2 = a.clone();
            let h = SetPermissionStateCompletedHandler::create(Box::new(move |_| {
                site_permissions(&a2, win);
                Ok(())
            }));
            let _ = unsafe {
                p.SetPermissionState(
                    COREWEBVIEW2_PERMISSION_KIND(kind),
                    &wstr(&origin),
                    COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                    &h,
                )
            };
        }),
        Cmd::ClearData { kinds, hours } => clear_data(a, w, kinds, hours),
        Cmd::Settings { patch } => {
            let side = patch.get("sidebar").is_some();
            a.update_settings(patch);
            if side {
                a.prune_panels();
            }
        }
        Cmd::SaveTheme { name, design } => themes::save(a, w, name, design),
        Cmd::DeleteTheme { id } => {
            if let Some(l) = a.themes.borrow_mut().as_array_mut() {
                l.retain(|t| t["id"] != id.as_str());
            }
            a.save_themes();
        }
        Cmd::ExportTheme { name, design } => themes::export(a, w, name, design),
        Cmd::ImportTheme => themes::import(a, w),
        Cmd::PickMedia { slot } => themes::pick_media(a, w, slot),
        Cmd::SetIcon { png } => {
            let data = png.as_deref().and_then(unb64).filter(|d| d.starts_with(b"\x89PNG\r\n\x1a\n") && d.len() < 500_000);
            if png.is_none() || data.is_some() {
                window::set_icon(data.as_deref());
            }
        }
        Cmd::ExtPickFolder => {
            if let Some(p) = dialogs::pick(w.hwnd, "Ordner der entpackten Erweiterung wählen", Pick::Folder) {
                extensions::stage(a, win, crate::ext::Source::Folder(p.into()));
            }
        }
        Cmd::ExtPickFile => {
            let f = [("Erweiterungen (*.crx, *.zip)", "*.crx;*.zip")];
            if let Some(p) = dialogs::pick(w.hwnd, "Erweiterung installieren", Pick::Open(&f)) {
                extensions::stage(a, win, crate::ext::Source::File(p.into()));
            }
        }
        Cmd::ExtStore { id } => extensions::from_store(a, win, id),
        Cmd::ExtConfirm { token, ok } => extensions::confirm(a, win, token, ok),
        Cmd::ExtEnable { id, on } => extensions::enable(a, win, id, on),
        Cmd::ExtRemove { id } => extensions::remove(a, win, id),
        Cmd::ExtPopup { id, x, y } => {
            let info = a.exts.borrow().iter().find(|e| e.id == id).cloned();
            let Some(e) = info else { return };
            let Some(p) = e.popup else {
                w.toast(&format!("„{}“ hat kein Pop-up. Rechtsklick zeigt weitere Funktionen.", e.name));
                return;
            };
            let mut pt = POINT { x, y };
            let _ = unsafe { ClientToScreen(w.hwnd, &mut pt) };
            let own = window::Owner { win, hwnd: w.hwnd, private: w.private };
            window::open_popup(a, own, (380, 480), None, Some((id.clone(), format!("chrome-extension://{id}/{p}"), pt)));
        }
        Cmd::ExtOptions { id } => {
            let info = a.exts.borrow().iter().find(|e| e.id == id).cloned();
            match info.and_then(|e| e.options) {
                Some(o) => {
                    a.open_tab(w, &format!("chrome-extension://{id}/{o}"), false, None);
                }
                None => w.toast("Diese Erweiterung hat keine Optionsseite."),
            }
        }
        Cmd::Panel { id } => {
            let cur = w.panel.borrow().clone();
            a.show_panel(w, if cur == id { None } else { id });
        }
        Cmd::PanelReload => {
            let cur = w.panel.borrow().clone();
            let v = w.panels.borrow().iter().find(|p| Some(&p.id) == cur.as_ref()).and_then(|p| p.view.clone());
            if let Some(v) = v {
                let _ = unsafe { v.wv.Reload() };
            }
        }
        Cmd::Metrics { on } => {
            a.metrics.set(on);
            a.schedule_metrics();
            if on {
                crate::metrics::tick(a);
            }
        }
        Cmd::Share => {
            let page = w.tab(w.active.get(), |t| (t.title.clone(), t.url.clone())).filter(|(_, u)| is_web(u));
            if let Some((t, u)) = page
                && let Err(e) = crate::apps::share(w.hwnd, &t, &u)
            {
                w.toast(&format!("Teilen ist nicht verfügbar: {}", e.message()));
            }
        }
        Cmd::AppInfo => crate::apps::info(a, win),
        Cmd::AppSave { name, url, desktop, start } => crate::apps::install(a, win, name, url, desktop, start),
        Cmd::Apps => crate::apps::send(a),
        Cmd::AppOpen { id } => {
            crate::apps::open(a, &id);
        }
        Cmd::AppRemove { id } => crate::apps::remove(a, &id),
        Cmd::TileIcon { url } => {
            let u = url.clone();
            a.io.query(
                move |s| s.favicon(&u),
                move |d| {
                    if let Some(d) = d {
                        with_win(win, |_, w| w.emit(&json!({"ev":"tileIcon","url":url,"data":d})));
                    }
                },
            );
        }
    }
}
