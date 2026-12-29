//! WebView2-Ansichten erzeugen und deren Ereignisse verarbeiten.
//! Webseiten haben keinerlei Kanal zu Rust: Web-Messages und Host-Objekte sind abgeschaltet.
use crate::app::{App, PendingPermission, app, with_win};
use crate::io::{log, post_ui};
use crate::util::{b64, get_bool, get_str, get_val, is_web, origin, read_stream, w};
use crate::{actions, downloads, window};
use serde_json::json;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MBUTTON, VK_MENU, VK_SHIFT};
use windows::core::{Interface, PCWSTR, Result};

/// Aktion eines eigenen Kontextmenü-Eintrags.
type MenuAction = Box<dyn Fn(&Rc<App>, &Rc<crate::app::Win>)>;

pub const UI_PROFILE: &str = "KryvoxOberflaeche";

/// Registriert einen Ereignis-Handler; Fehler landen nur im Rückgabewert.
#[macro_export]
macro_rules! on {
    ($obj:expr, $add:ident, $h:ident, move |$s:tt, $a:tt| $body:expr) => {{
        let mut token = 0i64;
        let h = webview2_com::$h::create(Box::new(move |$s, $a| {
            $body;
            Ok(())
        }));
        let source = &$obj;
        #[allow(unused_unsafe)]
        let _ = unsafe { source.$add(&h, &mut token) };
    }};
}

#[derive(Clone)]
pub struct View {
    pub ctl: ICoreWebView2Controller,
    pub wv: ICoreWebView2,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Profile {
    Normal,
    Private,
    Ui,
}

#[derive(Clone)]
pub enum Target {
    Tab { win: u64, tab: u64 },
    Panel { win: u64, id: String },
    Popup { win: u64, id: u64 },
    App { id: u64 },
}

impl Target {
    pub fn win(&self) -> u64 {
        match self {
            Target::Tab { win, .. } | Target::Panel { win, .. } | Target::Popup { win, .. } => *win,
            Target::App { id } => *id,
        }
    }
}

/// Ein von einer Seite angefordertes Fenster, das auf seine Ansicht wartet.
pub struct Adopt {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Adopt {
    pub fn accept(self, v: &View) {
        unsafe {
            let _ = self.args.SetNewWindow(&v.wv);
            let _ = self.args.SetHandled(true);
            let _ = self.deferral.Complete();
        }
    }
    pub fn reject(self) {
        unsafe {
            let _ = self.args.SetHandled(true);
            let _ = self.deferral.Complete();
        }
    }
}

impl View {
    pub fn close(&self) {
        let _ = unsafe { self.ctl.Close() };
    }
    /// Unsichtbare Ansichten geben ihren Zwischenspeicher frei und behalten nur, was sie brauchen.
    pub fn show(&self, on: bool) {
        let _ = unsafe { self.ctl.SetIsVisible(on) };
        if let Ok(v) = self.wv.cast::<ICoreWebView2_19>() {
            let l = if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
            let _ = unsafe { v.SetMemoryUsageTargetLevel(l) };
        }
    }
    pub fn navigate(&self, url: &str) {
        if unsafe { self.wv.Navigate(&w(url)) }.is_err() {
            // Ungültige Adresse: Chromium-Fehlerseite statt stiller Fehlfunktion.
            let _ = unsafe { self.wv.Navigate(windows::core::w!("https://ungueltige-adresse.invalid/")) };
        }
    }
    pub fn mute(&self, on: bool) {
        if let Ok(v) = self.wv.cast::<ICoreWebView2_8>() {
            let _ = unsafe { v.SetIsMuted(on) };
        }
    }
    pub fn resume(&self) {
        if let Ok(v) = self.wv.cast::<ICoreWebView2_3>()
            && get_bool(|p| unsafe { v.IsSuspended(p) })
        {
            let _ = unsafe { v.Resume() };
        }
    }
    pub fn script(&self, js: &str, done: impl FnOnce(String) + 'static) {
        let h = ExecuteScriptCompletedHandler::create(Box::new(move |_, r| {
            done(r);
            Ok(())
        }));
        let _ = unsafe { self.wv.ExecuteScript(&w(js), &h) };
    }
    /// Hinterlegt ein Skript, das vor jeder Seite dieser Ansicht läuft, und macht danach weiter.
    pub fn on_start(&self, js: &str, then: impl FnOnce(&View) + 'static) {
        let v = self.clone();
        let cell = Rc::new(std::cell::RefCell::new(Some(then)));
        let c = cell.clone();
        let h = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, _| {
            if let Some(f) = c.take() {
                f(&v);
            }
            Ok(())
        }));
        if unsafe { self.wv.AddScriptToExecuteOnDocumentCreated(&w(js), &h) }.is_err()
            && let Some(f) = cell.take()
        {
            f(self);
        }
    }
    pub fn cdp(&self, method: &str, params: &str) {
        let h = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { self.wv.CallDevToolsProtocolMethod(&w(method), &w(params), &h) };
    }
    pub fn profile<T: Interface>(&self) -> Option<T> {
        let v = self.wv.cast::<ICoreWebView2_13>().ok()?;
        unsafe { v.Profile() }.ok()?.cast().ok()
    }
}

/// Erzeugt eine Ansicht im gewünschten Profil. `done` läuft genau einmal im UI-Thread.
pub fn create(a: &Rc<App>, parent: HWND, profile: Profile, done: impl FnOnce(std::result::Result<View, String>) + 'static) {
    let env = a.env.borrow().clone();
    let Some(env) = env else {
        done(Err("Die WebView2-Laufzeit ist nicht bereit.".into()));
        return;
    };
    let (r, g, b) = a.settings.borrow().boot_rgb();
    let opts = || -> Result<(ICoreWebView2Environment10, ICoreWebView2ControllerOptions)> {
        let e10: ICoreWebView2Environment10 = env.cast()?;
        unsafe {
            let o = e10.CreateCoreWebView2ControllerOptions()?;
            match profile {
                Profile::Normal => {}
                Profile::Private => {
                    o.SetProfileName(windows::core::w!("Privat"))?;
                    o.SetIsInPrivateModeEnabled(true)?;
                }
                Profile::Ui => o.SetProfileName(&w(UI_PROFILE))?,
            }
            if let Ok(o3) = o.cast::<ICoreWebView2ControllerOptions3>() {
                let _ = o3.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: r, G: g, B: b });
            }
            Ok((e10, o))
        }
    };
    let (e10, o) = match opts() {
        Ok(x) => x,
        Err(e) => {
            done(Err(e.message()));
            return;
        }
    };
    let cell = Rc::new(std::cell::Cell::new(Some(done)));
    let c2 = cell.clone();
    let h = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, ctl| {
        let res = hr
            .and_then(|_| ctl.ok_or_else(windows::core::Error::empty))
            .and_then(|ctl| Ok(View { wv: unsafe { ctl.CoreWebView2()? }, ctl }))
            .map_err(|e| e.message());
        if let Some(d) = c2.take() {
            d(res);
        }
        Ok(())
    }));
    if let Err(e) = unsafe { e10.CreateCoreWebView2ControllerWithOptions(parent, &o, &h) }
        && let Some(d) = cell.take()
    {
        d(Err(e.message()));
    }
}

/// Passwort- und Autofill-Speicher von WebView2 sowie Hell/Dunkel für ein Profil setzen.
pub fn apply_profile(a: &Rc<App>, v: &View) {
    let (pw, fill, mode) = {
        let s = a.settings.borrow();
        (s.save_passwords, s.autofill, s.design["mode"].as_str().unwrap_or("dark").to_string())
    };
    if let Some(p) = v.profile::<ICoreWebView2Profile6>() {
        unsafe {
            let _ = p.SetIsPasswordAutosaveEnabled(pw);
            let _ = p.SetIsGeneralAutofillEnabled(fill);
        }
    }
    if let Ok(s) = unsafe { v.wv.Settings() }.and_then(|s| s.cast::<ICoreWebView2Settings4>()) {
        unsafe {
            let _ = s.SetIsPasswordAutosaveEnabled(pw);
            let _ = s.SetIsGeneralAutofillEnabled(fill);
        }
    }
    if let Some(p) = v.profile::<ICoreWebView2Profile>() {
        let c = match mode.as_str() {
            "light" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
            "auto" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
            _ => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        };
        let _ = unsafe { p.SetPreferredColorScheme(c) };
    }
}

fn key_down(vk: u16) -> bool {
    (unsafe { GetKeyState(i32::from(vk)) }) < 0
}

/// Übersetzt einen Tastendruck in die Schreibweise der Einstellungen, z. B. `Ctrl+Shift+T`.
pub fn combo(vk: u32) -> Option<String> {
    let key = match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk)?.to_string(),
        0x60..=0x69 => char::from_u32(vk - 0x30)?.to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x6B | 0xBB => "Plus".into(),
        0x6D | 0xBD => "Minus".into(),
        0xBC => "Comma".into(),
        0xBE => "Period".into(),
        0xBF => "Hash".into(),
        _ => return None,
    };
    let mut s = String::new();
    if key_down(VK_CONTROL.0) {
        s.push_str("Ctrl+");
    }
    if key_down(VK_MENU.0) {
        s.push_str("Alt+");
    }
    if key_down(VK_SHIFT.0) {
        s.push_str("Shift+");
    }
    Some(s + &key)
}

/// Tastenkürzel gelten in Seiten, Panels und Oberfläche gleichermaßen.
pub fn setup_keys(v: &View, win: u64, popup: Option<u64>) {
    on!(v.ctl, add_AcceleratorKeyPressed, AcceleratorKeyPressedEventHandler, move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let kind = get_val::<COREWEBVIEW2_KEY_EVENT_KIND>(|p| unsafe { args.KeyEventKind(p) });
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
            return Ok(());
        }
        let Some(c) = combo(get_val(|p| unsafe { args.VirtualKey(p) })) else { return Ok(()) };
        if let Some(a) = app().filter(|a| a.win(win).is_none()) {
            // App-Fenster: Nur Schließen und Vollbild gehören Kryvox, der Rest der Seite.
            let hit = a.settings.borrow().shortcuts.iter().find(|(_, v)| **v == c).map(|(k, _)| k.clone());
            if let Some(name) = hit.filter(|n| n == "closeTab" || n == "fullscreen") {
                let _ = unsafe { args.SetHandled(true) };
                post_ui(move || actions::shortcut(win, popup, &name));
            }
            return Ok(());
        }
        with_win(win, |a, w| {
            if w.capture.get() {
                let _ = unsafe { args.SetHandled(true) };
                w.emit(&json!({"ev":"key","combo":c}));
                return;
            }
            let hit = a.settings.borrow().shortcuts.iter().find(|(_, v)| **v == c).map(|(k, _)| k.clone());
            if let Some(name) = hit {
                let _ = unsafe { args.SetHandled(true) };
                post_ui(move || actions::shortcut(win, popup, &name));
            } else if c == "Esc" && popup.is_some() {
                post_ui(move || actions::shortcut(win, popup, "closeTab"));
            } else if c == "Alt+F4" {
                let _ = unsafe { args.SetHandled(true) };
                post_ui(move || with_win(win, |_, w| window::close(w)));
            }
        });
    });
}

pub fn load_favicon(v: &View, win: u64, tab: u64) {
    let Ok(wv) = v.wv.cast::<ICoreWebView2_15>() else { return };
    let uri = get_str(|p| unsafe { wv.FaviconUri(p) });
    if uri.is_empty() {
        with_win(win, |_, w| {
            w.tab(tab, |t| t.icon = None);
            w.emit(&json!({"ev":"icon","id":tab,"data":null}));
        });
        return;
    }
    let h = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
        let Some(s) = stream.filter(|_| hr.is_ok()) else { return Ok(()) };
        let bytes = read_stream(&s, 200_000);
        if bytes.is_empty() {
            return Ok(());
        }
        let data = format!("data:image/png;base64,{}", b64(&bytes));
        with_win(win, |a, w| {
            let url = w.tab(tab, |t| {
                t.icon = Some(data.clone());
                t.url.clone()
            });
            w.emit(&json!({"ev":"icon","id":tab,"data":data}));
            if let Some(u) = url.filter(|u| is_web(u) && !w.private) {
                a.io.run(move |s| s.save_favicon(&u, &data));
                a.session_changed(w);
            }
        });
        Ok(())
    }));
    let _ = unsafe { wv.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &h) };
}

/// Fotografiert die sichtbare Seite nur im Speicher; die Oberfläche holt das Bild einmal ab.
pub fn snapshot(v: &View, win: u64) {
    let Some(s) = (unsafe { windows::Win32::UI::Shell::SHCreateMemStream(None) }) else { return };
    let out = s.clone();
    let h = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        if hr.is_ok() && unsafe { out.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None) }.is_ok() {
            let bytes = read_stream(&out, 24_000_000);
            with_win(win, |a, w| {
                *w.shot.borrow_mut() = bytes;
                w.emit(&json!({"ev":"backdrop","n":a.id()}));
            });
        }
        Ok(())
    }));
    let _ = unsafe { v.wv.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &s, &h) };
}

/// Gemeinsame Einrichtung aller Ansichten, die fremde Inhalte zeigen.
pub fn setup(a: &Rc<App>, v: &View, target: Target, private: bool) {
    if let Ok(s) = unsafe { v.wv.Settings() } {
        unsafe {
            let _ = s.SetIsWebMessageEnabled(false);
            let _ = s.SetAreHostObjectsAllowed(false);
            let _ = s.SetIsStatusBarEnabled(true);
            let _ = s.SetAreDevToolsEnabled(true);
            if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
                let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
            }
        }
    }
    apply_profile(a, v);
    if !private {
        crate::extensions::sync(a, v);
    }
    let win = target.win();
    let popup = if let Target::Popup { id, .. } = &target { Some(*id) } else { None };
    setup_keys(v, win, popup);

    // Dunkler Grund nur bis zum ersten Inhalt: Seiten ohne eigenen Hintergrund erwarten Weiß.
    let ctl = v.ctl.clone();
    on!(v.wv, add_ContentLoading, ContentLoadingEventHandler, move |_, _| {
        if let Ok(c) = ctl.cast::<ICoreWebView2Controller2>() {
            let _ = unsafe { c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 255, G: 255, B: 255 }) };
        }
    });

    let t = target.clone();
    on!(v.wv, add_NewWindowRequested, NewWindowRequestedEventHandler, move |_, args| {
        if let (Some(args), Some(a)) = (args, app()) {
            new_window(&a, &t, args);
        }
    });

    on!(v.wv, add_PermissionRequested, PermissionRequestedEventHandler, move |_, args| {
        if let Some(args) = args {
            permission(win, private, args);
        }
    });

    if let Ok(v4) = v.wv.cast::<ICoreWebView2_4>() {
        on!(v4, add_DownloadStarting, DownloadStartingEventHandler, move |_, args| {
            if let (Some(args), Some(a)) = (args, app()) {
                downloads::starting(&a, win, private, args);
            }
        });
    }

    let t = target.clone();
    on!(v.wv, add_ProcessFailed, ProcessFailedEventHandler, move |_, args| {
        if let Some(args) = args {
            let kind = get_val::<COREWEBVIEW2_PROCESS_FAILED_KIND>(|p| unsafe { args.ProcessFailedKind(p) });
            let t = t.clone();
            post_ui_local(move || failed(kind, &t));
        }
    });

    context_menu(v, win);

    match target {
        Target::Tab { win, tab } => setup_tab(v, win, tab, private),
        Target::Panel { win, id } => {
            if let Ok(v8) = v.wv.cast::<ICoreWebView2_8>() {
                let v8c = v8.clone();
                on!(v8, add_IsDocumentPlayingAudioChanged, IsDocumentPlayingAudioChangedEventHandler, move |_, _| {
                    let on = get_bool(|p| unsafe { v8c.IsDocumentPlayingAudio(p) });
                    with_win(win, |_, w| {
                        if let Some(p) = w.panels.borrow_mut().iter_mut().find(|p| p.id == id) {
                            p.audio = on;
                        }
                    });
                });
            }
        }
        Target::App { id } => crate::apps::setup(v, id),
        Target::Popup { id, .. } => {
            on!(v.wv, add_WindowCloseRequested, WindowCloseRequestedEventHandler, move |_, _| {
                post_ui(move || window::close_popup(id));
            });
            on!(v.wv, add_DocumentTitleChanged, DocumentTitleChangedEventHandler, move |wv, _| {
                if let Some(wv) = wv {
                    let title = get_str(|p| unsafe { wv.DocumentTitle(p) });
                    let src = get_str(|p| unsafe { wv.Source(p) });
                    // Die echte Adresse steht immer vorn, damit niemand eine Anmeldung vortäuschen kann.
                    window::popup_title(id, &format!("{} – {title}", origin(&src)));
                }
            });
        }
    }
}

/// Wie `post_ui`, aber für Abschlüsse, die nicht `Send` sind. Läuft im selben Thread.
pub fn post_ui_local(f: impl FnOnce() + 'static) {
    struct Local<F>(F);
    // SAFETY: Aufgerufen und ausgeführt wird ausschließlich im UI-Thread.
    unsafe impl<F> Send for Local<F> {}
    let l = Local(f);
    post_ui(move || {
        let l = l;
        (l.0)()
    });
}

fn setup_tab(v: &View, win: u64, tab: u64, private: bool) {
    let update = move |f: &mut dyn FnMut(&mut crate::app::Tab)| {
        with_win(win, |a, w| {
            w.tab(tab, |t| f(t));
            a.changed(w);
        });
    };
    on!(v.wv, add_NavigationStarting, NavigationStartingEventHandler, move |_, _| {
        update(&mut |t| if t.web() { t.loading = true });
    });
    on!(v.wv, add_SourceChanged, SourceChangedEventHandler, move |wv, args| {
        if let Some(wv) = wv {
            let src = get_str(|p| unsafe { wv.Source(p) });
            let new_doc = args.is_some_and(|x| get_bool(|p| unsafe { x.IsNewDocument(p) }));
            let title = get_str(|p| unsafe { wv.DocumentTitle(p) });
            let mut web = false;
            update(&mut |t| {
                if t.web() {
                    t.url = src.clone();
                    web = true;
                }
            });
            if web && !new_doc && !private && is_web(&src) {
                with_win(win, |a, _| a.io.run(move |s| s.add_history(&src, &title)));
            }
        }
    });
    on!(v.wv, add_HistoryChanged, HistoryChangedEventHandler, move |_, _| {
        with_win(win, |a, w| {
            w.refresh_nav(tab);
            a.changed(w);
        });
    });
    on!(v.wv, add_DocumentTitleChanged, DocumentTitleChangedEventHandler, move |wv, _| {
        if let Some(wv) = wv {
            let title = get_str(|p| unsafe { wv.DocumentTitle(p) });
            let src = get_str(|p| unsafe { wv.Source(p) });
            update(&mut |t| if t.web() { t.title = title.clone() });
            if !private && is_web(&src) {
                with_win(win, |a, _| a.io.run(move |s| s.title_history(&src, &title)));
            }
        }
    });
    on!(v.wv, add_NavigationCompleted, NavigationCompletedEventHandler, move |wv, args| {
        if let (Some(wv), Some(args)) = (wv, args) {
            let ok = get_bool(|p| unsafe { args.IsSuccess(p) });
            let src = get_str(|p| unsafe { wv.Source(p) });
            let title = get_str(|p| unsafe { wv.DocumentTitle(p) });
            update(&mut |t| t.loading = false);
            with_win(win, |a, w| {
                w.refresh_nav(tab);
                if w.active.get() == tab {
                    a.mark("erster_tab_geladen");
                }
                if ok && !private && is_web(&src) {
                    a.io.run(move |s| s.add_history(&src, &title));
                }
            });
        }
    });
    let ctl = v.ctl.clone();
    on!(v.ctl, add_ZoomFactorChanged, ZoomFactorChangedEventHandler, move |_, _| {
        let z = get_val(|p| unsafe { ctl.ZoomFactor(p) });
        update(&mut |t| t.zoom = z);
    });
    if let Ok(v15) = v.wv.cast::<ICoreWebView2_15>() {
        let view = v.clone();
        on!(v15, add_FaviconChanged, FaviconChangedEventHandler, move |_, _| load_favicon(&view, win, tab));
    }
    if let Ok(v8) = v.wv.cast::<ICoreWebView2_8>() {
        let c = v8.clone();
        on!(v8, add_IsDocumentPlayingAudioChanged, IsDocumentPlayingAudioChangedEventHandler, move |_, _| {
            let on = get_bool(|p| unsafe { c.IsDocumentPlayingAudio(p) });
            update(&mut |t| t.audio = on);
        });
        let c = v8.clone();
        on!(v8, add_IsMutedChanged, IsMutedChangedEventHandler, move |_, _| {
            let on = get_bool(|p| unsafe { c.IsMuted(p) });
            update(&mut |t| t.muted = on);
        });
    }
    on!(v.wv, add_ContainsFullScreenElementChanged, ContainsFullScreenElementChangedEventHandler, move |wv, _| {
        if let Some(wv) = wv {
            let on = get_bool(|p| unsafe { wv.ContainsFullScreenElement(p) });
            post_ui(move || {
                with_win(win, |_, w| {
                    if on && w.active.get() == tab && !w.fullscreen.get() {
                        w.fs_by_page.set(true);
                        window::set_fullscreen(w, true);
                    } else if !on && w.fs_by_page.replace(false) {
                        window::set_fullscreen(w, false);
                    }
                })
            });
        }
    });
    on!(v.wv, add_WindowCloseRequested, WindowCloseRequestedEventHandler, move |_, _| {
        post_ui(move || with_win(win, |a, w| a.close_tab(w, tab)));
    });
}

fn new_window(a: &Rc<App>, from: &Target, args: ICoreWebView2NewWindowRequestedEventArgs) {
    let win = a.win(from.win());
    let parent = crate::apps::owner(a, from.win());
    let Ok(deferral) = (unsafe { args.GetDeferral() }) else { return };
    let user = get_bool(|p| unsafe { args.IsUserInitiated(p) });
    let uri = get_str(|p| unsafe { args.Uri(p) });
    let mut size = None;
    if let Ok(f) = unsafe { args.WindowFeatures() }
        && get_bool(|p| unsafe { f.HasSize(p) })
    {
        size = Some((
            get_val::<u32>(|p| unsafe { f.Width(p) }) as i32,
            get_val::<u32>(|p| unsafe { f.Height(p) }) as i32,
        ));
    }
    let ad = Adopt { args, deferral };
    if !user {
        ad.reject();
        let o = origin(&uri);
        if let Some(win) = win {
            win.toast(&format!("Pop-up blockiert{}", if o.is_empty() { String::new() } else { format!(": {o}") }));
        }
        return;
    }
    let background = key_down(VK_CONTROL.0) || key_down(VK_MBUTTON.0);
    match size {
        // Fenster mit fester Größe sind typisch für Anmeldungen und brauchen ihren Öffner.
        Some(size) => {
            let own = match (&win, parent) {
                (Some(w), _) => window::Owner { win: w.id, hwnd: w.hwnd, private: w.private },
                (None, Some(hwnd)) => window::Owner { win: from.win(), hwnd, private: false },
                _ => return ad.reject(),
            };
            window::open_popup(a, own, size, Some(ad), None);
        }
        // Links aus einer App öffnen sich im Browserfenster; fehlt es, entsteht es dafür neu.
        None => match win.or_else(|| a.main_win()) {
            Some(w) => {
                a.open_tab(&w, &uri, background && parent.is_none(), Some(ad));
                if parent.is_some() {
                    window::to_front(&w);
                }
            }
            None => {
                ad.reject();
                if is_web(&uri) {
                    crate::open_main(a, vec![uri]);
                }
            }
        },
    }
}

fn permission(win: u64, private: bool, args: ICoreWebView2PermissionRequestedEventArgs) {
    let kind = get_val::<COREWEBVIEW2_PERMISSION_KIND>(|p| unsafe { args.PermissionKind(p) });
    let Some(name) = permission_name(kind) else { return };
    let uri = get_str(|p| unsafe { args.Uri(p) });
    if private && let Ok(a3) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
        let _ = unsafe { a3.SetSavesInProfile(false) };
    }
    let Ok(deferral) = (unsafe { args.GetDeferral() }) else { return };
    let Some(a) = app() else { return };
    if a.win(win).is_none() {
        let Some(h) = crate::apps::owner(&a, win) else {
            let _ = unsafe { deferral.Complete() };
            return;
        };
        post_ui_local(move || {
            let ok = crate::apps::ask(h, &format!("{} möchte Zugriff auf: {name}.\n\nErlauben?", origin(&uri)));
            unsafe {
                let _ = args.SetState(if ok { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY });
                let _ = deferral.Complete();
            }
        });
        return;
    }
    with_win(win, |a, w| {
        let id = a.id();
        a.perms.borrow_mut().insert(id, PendingPermission { args, deferral });
        w.emit(&json!({"ev":"permission","id":id,"origin":origin(&uri),"name":name}));
    });
}

pub fn permission_name(k: COREWEBVIEW2_PERMISSION_KIND) -> Option<&'static str> {
    Some(match k {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => "Kamera",
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "Mikrofon",
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "Standort",
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "Benachrichtigungen",
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "Zwischenablage lesen",
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => "Bewegungssensoren",
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => "MIDI-Geräte",
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => "Mehrere automatische Downloads",
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => "Dateien lesen und schreiben",
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => "Installierte Schriftarten",
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => "Fensterverwaltung",
        _ => return None,
    })
}

fn failed(kind: COREWEBVIEW2_PROCESS_FAILED_KIND, t: &Target) {
    let Some(a) = app() else { return };
    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
        crate::app::relaunch(&a);
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
        log(&a.io, "Ein Seitenprozess ist abgestürzt.");
        match t {
            Target::Tab { win, tab } => {
                if let Some(w) = a.win(*win) {
                    a.unload_tab(&w, *tab, Some("Die Seite ist abgestürzt."));
                }
            }
            Target::Panel { win, id } => {
                if let Some(w) = a.win(*win) {
                    let old = {
                        let mut p = w.panels.borrow_mut();
                        p.iter().position(|p| &p.id == id).map(|i| p.remove(i))
                    };
                    if let Some(v) = old.and_then(|p| p.view) {
                        v.close();
                    }
                    a.show_panel(&w, None);
                    w.toast("Das Panel ist abgestürzt und wurde geschlossen.");
                }
            }
            Target::Popup { id, .. } => window::close_popup(*id),
            Target::App { id } => crate::apps::reload(*id),
        }
    }
}

/// Ergänzt das Kontextmenü um „In neuem Tab öffnen“, „In privatem Fenster öffnen“ und die Suche.
fn context_menu(v: &View, win: u64) {
    let Ok(v11) = v.wv.cast::<ICoreWebView2_11>() else { return };
    on!(v11, add_ContextMenuRequested, ContextMenuRequestedEventHandler, move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let _ = build_menu(win, &args);
    });
}

fn build_menu(win: u64, args: &ICoreWebView2ContextMenuRequestedEventArgs) -> Result<()> {
    let Some(a) = app() else { return Ok(()) };
    let env = a.env.borrow().clone();
    let Some(env) = env else { return Ok(()) };
    let env: ICoreWebView2Environment9 = env.cast()?;
    let items = unsafe { args.MenuItems()? };
    let target = unsafe { args.ContextMenuTarget()? };
    let mut at = 0;
    let mut add = |label: String, f: MenuAction| -> Result<()> {
        unsafe {
            let it = env.CreateContextMenuItem(
                &w(&label),
                None::<&windows::Win32::System::Com::IStream>,
                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
            )?;
            let f = Rc::new(f);
            on!(it, add_CustomItemSelected, CustomItemSelectedEventHandler, move |_, _| {
                let f = f.clone();
                post_ui_local(move || with_win(win, |a, w| f(a, w)));
            });
            items.InsertValueAtIndex(at, &it)?;
        }
        at += 1;
        Ok(())
    };
    if get_bool(|p| unsafe { target.HasLinkUri(p) }) {
        let link = get_str(|p| unsafe { target.LinkUri(p) });
        if is_web(&link) {
            let l = link.clone();
            add("Link in neuem Tab öffnen".into(), Box::new(move |a, w| { a.open_tab(w, &l, true, None); }))?;
            add("Link in privatem Fenster öffnen".into(), Box::new(move |a, _| window::open_private(a, Some(link.clone()))))?;
        }
    }
    if get_bool(|p| unsafe { target.HasSelection(p) }) {
        let text = get_str(|p| unsafe { target.SelectionText(p) });
        let text = text.trim().chars().take(300).collect::<String>();
        if !text.is_empty() {
            let short: String = text.chars().take(28).collect();
            let dots = if short.len() < text.len() { "…" } else { "" };
            // Einzelnes & würde im Menü als Zugriffstaste verschwinden.
            let label = format!("Im Web nach „{}{dots}“ suchen", short.replace('&', "&&"));
            add(label, Box::new(move |a, w| {
                let url = a.settings.borrow().search_url().replace("%s", &crate::util::encode_query(&text));
                a.open_tab(w, &url, false, None);
            }))?;
        }
    }
    Ok(())
}

/// Startet die WebView2-Laufzeit im festen Datenordner mit eingeschalteten Erweiterungen.
pub fn start_env(a: &Rc<App>, done: impl FnOnce(std::result::Result<ICoreWebView2Environment, String>) + 'static) {
    let o = CoreWebView2EnvironmentOptions::default();
    unsafe {
        o.set_are_browser_extensions_enabled(true);
        o.set_language("de".into());
        // Ohne Grenze wächst der Zwischenspeicher mit der freien Plattengröße.
        o.set_additional_browser_arguments("--disk-cache-size=157286400".into());
    }
    let o: ICoreWebView2EnvironmentOptions = o.into();
    let cell = Rc::new(std::cell::Cell::new(Some(done)));
    let c2 = cell.clone();
    let h = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
        let r = hr.and_then(|_| env.ok_or_else(windows::core::Error::empty)).map_err(|e| e.message());
        if let Some(d) = c2.take() {
            d(r);
        }
        Ok(())
    }));
    let r = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &w(&a.dir.to_string_lossy()), &o, &h)
    };
    if let Err(e) = r
        && let Some(d) = cell.take()
    {
        d(Err(e.message()));
    }
}

/// Liefert eine Ansicht im normalen Profil; notfalls eine unsichtbare, die danach schließt.
pub fn with_normal(a: &Rc<App>, f: impl FnOnce(&Rc<App>, std::result::Result<View, String>) + 'static) {
    let found = a.wins.borrow().iter().filter(|w| !w.private).find_map(|w| {
        let t = w.tabs.borrow().iter().find_map(|t| t.view.clone());
        t.or_else(|| w.panels.borrow().iter().find_map(|p| p.view.clone()))
    });
    let found = found.or_else(|| a.app_wins.borrow().iter().find_map(|x| x.view.borrow().clone()));
    let found = found.or_else(|| a.util.borrow().as_ref().map(|(v, _)| v.clone()));
    if let Some(v) = found {
        f(a, Ok(v));
        return;
    }
    let host = a.main_win().or_else(|| a.wins.borrow().first().cloned()).map(|w| w.content_host);
    let Some(host) = host else { return };
    let mk = a.clone();
    create(a, host, Profile::Normal, move |r| {
        if let Ok(v) = &r {
            let _ = unsafe { v.ctl.SetIsVisible(false) };
            apply_profile(&mk, v);
            // `sleep_check` schließt sie nach einer Minute wieder.
            *mk.util.borrow_mut() = Some((v.clone(), std::time::Instant::now()));
        }
        f(&mk, r);
    });
}
