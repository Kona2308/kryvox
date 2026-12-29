//! Zustand der Anwendung: Fenster, Tabs, Panels, Sitzung.
use crate::cmd::Layout;
use crate::ext::ExtInfo;
use crate::io::{Io, log};
use crate::settings::Settings;
use crate::util::{get_bool, get_str, is_web, now_ms};
use crate::web::{self, Adopt, Profile, Target, View};
use crate::window;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::TrySuspendCompletedHandler;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
use windows::core::Interface;

pub const T_SESSION: usize = 1;
pub const T_SETTINGS: usize = 2;
pub const T_METRICS: usize = 3;
pub const T_SLEEP: usize = 4;
pub const T_DOWNLOADS: usize = 5;
pub const T_POPUP: usize = 6;

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

pub fn app() -> Option<Rc<App>> {
    APP.with(|a| a.borrow().clone())
}
pub fn set_app(a: Rc<App>) {
    APP.with(|x| *x.borrow_mut() = Some(a));
}
/// Führt `f` mit App und Fenster aus, sofern beide noch existieren.
pub fn with_win(id: u64, f: impl FnOnce(&Rc<App>, &Rc<Win>)) {
    if let Some(a) = app()
        && let Some(w) = a.win(id)
    {
        f(&a, &w);
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct TabSnap {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub muted: bool,
    pub icon: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub max: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabSnap>,
    pub active: usize,
    pub place: Option<Place>,
    pub closed: Vec<TabSnap>,
}

#[derive(Default)]
pub struct Tab {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub icon: Option<String>,
    pub pinned: bool,
    pub muted: bool,
    pub audio: bool,
    pub loading: bool,
    pub can_back: bool,
    pub can_fwd: bool,
    pub zoom: f64,
    pub sleeping: bool,
    pub shown: bool,
    pub creating: bool,
    /// Beendet oder abgestürzt; wird erst auf Wunsch neu geladen.
    pub dead: Option<String>,
    /// Interne Seite, von der aus der Tab ins Web gegangen ist.
    pub back_internal: Option<String>,
    pub view: Option<View>,
    pub last: Option<Instant>,
}

impl Tab {
    pub fn web(&self) -> bool {
        !self.url.starts_with("kryvox://")
    }
    fn snap(&self) -> TabSnap {
        TabSnap {
            url: self.url.clone(),
            title: self.title.clone(),
            pinned: self.pinned,
            muted: self.muted,
            icon: self.icon.clone().filter(|i| i.len() < 16_000),
        }
    }
}

pub struct Panel {
    pub id: String,
    pub view: Option<View>,
    pub audio: bool,
}

pub struct Win {
    pub id: u64,
    pub hwnd: HWND,
    pub content_host: HWND,
    pub ui_host: HWND,
    pub private: bool,
    pub ui: RefCell<Option<View>>,
    pub ui_ready: Cell<bool>,
    pub tabs: RefCell<Vec<Tab>>,
    pub active: Cell<u64>,
    pub closed: RefCell<Vec<TabSnap>>,
    pub layout: RefCell<Layout>,
    pub region_key: RefCell<String>,
    pub panels: RefCell<Vec<Panel>>,
    pub panel: RefCell<Option<String>>,
    pub fullscreen: Cell<bool>,
    pub fs_by_page: Cell<bool>,
    pub restore: Cell<Option<Place>>,
    pub minimized: Cell<bool>,
    pub dirty: Cell<bool>,
    pub capture: Cell<bool>,
    pub find: RefCell<Option<ICoreWebView2Find>>,
    /// Letzter Schnappschuss, bis die Oberfläche ihn abholt.
    pub shot: RefCell<Vec<u8>>,
}

pub struct Popup {
    pub id: u64,
    pub hwnd: HWND,
    pub win: u64,
    pub ext: Option<String>,
    pub view: Option<View>,
    pub size: (i32, i32),
}

pub struct PendingPermission {
    pub args: ICoreWebView2PermissionRequestedEventArgs,
    pub deferral: ICoreWebView2Deferral,
}

pub struct App {
    pub dir: PathBuf,
    pub io: Io,
    pub dispatch: HWND,
    pub start: Instant,
    /// Zeit zwischen Prozessstart und `start` in Millisekunden.
    pub pre_ms: f64,
    pub marks: RefCell<Vec<(String, f64)>>,
    pub measure: Option<PathBuf>,
    pub env: RefCell<Option<ICoreWebView2Environment>>,
    pub loaded: Cell<bool>,
    pub settings: RefCell<Settings>,
    pub themes: RefCell<Value>,
    pub session: RefCell<Session>,
    pub wins: RefCell<Vec<Rc<Win>>>,
    pub popups: RefCell<Vec<Popup>>,
    /// Unsichtbare Ansicht für Profilaufgaben, wenn gerade keine Webseite offen ist.
    pub util: RefCell<Option<(View, Instant)>>,
    pub exts: RefCell<Vec<ExtInfo>>,
    pub exts_synced: Cell<bool>,
    pub staged: RefCell<HashMap<u64, (PathBuf, ExtInfo)>>,
    pub perms: RefCell<HashMap<u64, PendingPermission>>,
    pub downloads: RefCell<Vec<crate::downloads::Download>>,
    pub metrics: Cell<bool>,
    pub mon: std::sync::mpsc::Sender<crate::metrics::Job>,
    pub next: Cell<u64>,
    pub open_later: RefCell<Vec<String>>,
    pub apps: RefCell<Vec<crate::apps::AppDef>>,
    pub app_wins: RefCell<Vec<Rc<crate::apps::AppWin>>>,
    pub app_pending: RefCell<Option<crate::apps::Pending>>,
    pub pw_pending: RefCell<Option<crate::passwords::Pending>>,
    /// Meldung, die das erste Fenster nach dem Start zeigt.
    pub notice: RefCell<Option<Value>>,
    /// Ansichten werden gerade absichtlich geschlossen, ein Neustart folgt.
    pub leaving: Cell<bool>,
    /// Apps, die starten, sobald die Laufzeit bereit ist.
    pub app_later: RefCell<Vec<String>>,
}

impl App {
    pub fn id(&self) -> u64 {
        let n = self.next.get() + 1;
        self.next.set(n);
        n
    }

    pub fn win(&self, id: u64) -> Option<Rc<Win>> {
        self.wins.borrow().iter().find(|w| w.id == id).cloned()
    }
    pub fn win_by_hwnd(&self, h: HWND) -> Option<Rc<Win>> {
        self.wins.borrow().iter().find(|w| w.hwnd == h).cloned()
    }
    pub fn main_win(&self) -> Option<Rc<Win>> {
        self.wins.borrow().iter().find(|w| !w.private).cloned()
    }

    /// Beendet das Programm mit dem letzten Browser- oder App-Fenster.
    pub fn quit_if_empty(&self) {
        if self.wins.borrow().is_empty() && self.app_wins.borrow().is_empty() {
            unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
        }
    }

    pub fn mark(&self, name: &str) {
        let ms = self.pre_ms + self.start.elapsed().as_secs_f64() * 1000.0;
        let mut m = self.marks.borrow_mut();
        if !m.iter().any(|(n, _)| n == name) {
            m.push((name.into(), (ms * 10.0).round() / 10.0));
            if let Some(p) = self.measure.clone() {
                let t = json!(m.iter().cloned().collect::<HashMap<_, _>>()).to_string();
                self.io.run(move |_| {
                    let _ = std::fs::write(p, t);
                });
            }
        }
    }

    pub fn timer(&self, id: usize, ms: u32) {
        unsafe { SetTimer(Some(self.dispatch), id, ms, None) };
    }
    pub fn stop_timer(&self, id: usize) {
        let _ = unsafe { KillTimer(Some(self.dispatch), id) };
    }

    pub fn emit_all(&self, v: &Value) {
        let wins = self.wins.borrow().clone();
        for w in wins {
            w.emit(v);
        }
    }

    // ---- Einstellungen ----
    pub fn update_settings(self: &Rc<Self>, patch: Value) {
        let old = self.settings.borrow().clone();
        let new = old.patched(patch);
        let auth = old.save_passwords != new.save_passwords || old.autofill != new.autofill;
        let mode = old.design["mode"] != new.design["mode"];
        *self.settings.borrow_mut() = new;
        self.emit_all(&json!({"ev":"settings","settings":*self.settings.borrow()}));
        self.timer(T_SETTINGS, 300);
        if auth || mode {
            for v in self.content_views() {
                web::apply_profile(self, &v);
            }
        }
        self.schedule_metrics();
        let wins = self.wins.borrow().clone();
        for w in wins {
            window::repaint(&w);
        }
    }

    pub fn save_settings(&self) {
        self.stop_timer(T_SETTINGS);
        let t = serde_json::to_string_pretty(&*self.settings.borrow()).unwrap_or_default();
        if !t.is_empty() {
            self.io.run(move |s| s.write_json("einstellungen.json", &t));
        }
    }

    pub fn save_themes(&self) {
        let t = self.themes.borrow().to_string();
        self.io.run(move |s| s.write_json("themes.json", &t));
        self.emit_all(&json!({"ev":"themes","themes":*self.themes.borrow()}));
    }

    pub fn save_exts(&self) {
        let list = self.exts.borrow().clone();
        let t = json!(list).to_string();
        self.io.run(move |s| s.write_json("erweiterungen.json", &t));
        self.emit_all(&json!({"ev":"exts","exts":list}));
    }

    /// Alle Ansichten mit normalem oder privatem Profil, also ohne die Oberfläche.
    pub fn content_views(&self) -> Vec<View> {
        let mut out = Vec::new();
        for w in self.wins.borrow().iter() {
            out.extend(w.tabs.borrow().iter().filter_map(|t| t.view.clone()));
            out.extend(w.panels.borrow().iter().filter_map(|p| p.view.clone()));
        }
        out.extend(self.app_wins.borrow().iter().filter_map(|x| x.view.borrow().clone()));
        out.extend(self.popups.borrow().iter().filter_map(|p| p.view.clone()));
        out.extend(self.util.borrow().iter().map(|(v, _)| v.clone()));
        out
    }

    // ---- Sitzung ----
    pub fn session_changed(&self, w: &Win) {
        if !w.private {
            self.timer(T_SESSION, 400);
        }
    }

    pub fn save_session(&self) {
        self.stop_timer(T_SESSION);
        let Some(w) = self.main_win() else { return };
        // Vor dem Wiederherstellen nie überschreiben.
        if !self.loaded.get() || w.tabs.borrow().is_empty() {
            return;
        }
        let tabs = w.tabs.borrow();
        let s = Session {
            active: tabs.iter().position(|t| t.id == w.active.get()).unwrap_or(0),
            tabs: tabs.iter().map(Tab::snap).collect(),
            place: window::placement(&w),
            closed: w.closed.borrow().clone(),
        };
        drop(tabs);
        *self.session.borrow_mut() = s.clone();
        if let Ok(t) = serde_json::to_string(&s) {
            self.io.run(move |st| st.save_session(t));
        }
    }

    /// Legt die Tabs eines neuen Hauptfensters an. Geladen wird nur der aktive.
    pub fn restore(self: &Rc<Self>, w: &Rc<Win>) {
        let s = self.session.borrow().clone();
        let mut tabs = s.tabs.clone();
        let mut closed = s.closed.clone();
        let mut active = s.active;
        if self.settings.borrow().startup == "start" {
            let (pinned, rest): (Vec<_>, Vec<_>) = tabs.into_iter().partition(|t| t.pinned);
            closed.extend(rest.into_iter().filter(|t| is_web(&t.url)));
            tabs = pinned;
            active = tabs.len();
            tabs.push(TabSnap { url: "kryvox://start".into(), ..Default::default() });
        }
        if closed.len() > 30 {
            closed.drain(..closed.len() - 30);
        }
        *w.closed.borrow_mut() = closed;
        let later: Vec<String> = self.open_later.borrow_mut().drain(..).collect();
        for u in later {
            active = tabs.len();
            tabs.push(TabSnap { url: u, ..Default::default() });
        }
        if tabs.is_empty() {
            tabs.push(TabSnap { url: "kryvox://start".into(), ..Default::default() });
        }
        let mut ids = Vec::new();
        for t in tabs {
            let id = self.id();
            ids.push(id);
            let url = if t.url.is_empty() { "kryvox://start".into() } else { t.url };
            w.tabs.borrow_mut().push(Tab {
                id,
                title: t.title,
                url,
                icon: t.icon,
                pinned: t.pinned,
                muted: t.muted,
                zoom: 1.0,
                last: Some(Instant::now()),
                ..Default::default()
            });
        }
        let id = ids.get(active).or(ids.last()).copied().unwrap_or(0);
        self.activate(w, id);
    }

    // ---- Tabs ----
    pub fn open_tab(self: &Rc<Self>, w: &Rc<Win>, url: &str, background: bool, adopt: Option<Adopt>) -> u64 {
        let id = self.id();
        let url = if url.is_empty() && adopt.is_none() { "kryvox://start" } else { url };
        {
            let mut tabs = w.tabs.borrow_mut();
            let pos = tabs.iter().position(|t| t.id == w.active.get());
            let pins = tabs.iter().filter(|t| t.pinned).count();
            // Von einer Seite geöffnete Tabs landen daneben, neue leere Tabs am Ende.
            let at = match pos {
                Some(p) if adopt.is_some() || background => (p + 1).max(pins),
                _ => tabs.len(),
            };
            let internal = url.starts_with("kryvox://");
            tabs.insert(
                at,
                Tab {
                    id,
                    url: if internal { internal_url(url) } else { url.to_string() },
                    zoom: 1.0,
                    last: Some(Instant::now()),
                    loading: !internal,
                    ..Default::default()
                },
            );
        }
        if let Some(a) = adopt {
            self.create_tab_view(w, id, Some(a));
        }
        if background {
            // Ein im Hintergrund geöffneter Link soll fertig sein, wenn man ihn anklickt.
            self.ensure_view(w, id);
            self.changed(w);
        } else {
            self.activate(w, id);
        }
        id
    }

    pub fn activate(self: &Rc<Self>, w: &Rc<Win>, id: u64) {
        if w.tab(id, |_| ()).is_none() {
            return;
        }
        let old = w.active.replace(id);
        if old != id {
            w.stop_find();
            w.tab(old, |t| t.last = Some(Instant::now()));
        }
        self.ensure_view(w, id);
        w.sync_views();
        window::layout(w);
        w.focus_page();
        self.changed(w);
    }

    pub fn ensure_view(self: &Rc<Self>, w: &Rc<Win>, id: u64) {
        let need = w.tab(id, |t| t.web() && t.view.is_none() && !t.creating && t.dead.is_none());
        if need == Some(true) {
            self.create_tab_view(w, id, None);
        }
    }

    fn create_tab_view(self: &Rc<Self>, w: &Rc<Win>, id: u64, adopt: Option<Adopt>) {
        w.tab(id, |t| {
            t.creating = true;
            t.loading = true;
        });
        let win = w.id;
        let profile = if w.private { Profile::Private } else { Profile::Normal };
        web::create(self, w.content_host, profile, move |res| {
            with_win(win, |a, w| {
                let view = match res {
                    Ok(v) => v,
                    Err(e) => {
                        log(&a.io, format!("Tab konnte nicht erstellt werden: {e}"));
                        w.tab(id, |t| {
                            t.creating = false;
                            t.loading = false;
                            t.dead = Some("Der Tab konnte nicht gestartet werden.".into());
                        });
                        if let Some(ad) = adopt {
                            ad.reject();
                        }
                        a.changed(w);
                        return;
                    }
                };
                web::setup(a, &view, Target::Tab { win, tab: id }, w.private);
                let v2 = view.clone();
                let info = w.tab(id, |t| {
                    t.creating = false;
                    t.view = Some(view);
                    (t.url.clone(), t.muted)
                });
                let Some((url, muted)) = info else {
                    // Tab wurde inzwischen geschlossen.
                    if let Some(ad) = adopt {
                        ad.reject();
                    }
                    v2.close();
                    return;
                };
                if muted {
                    v2.mute(true);
                }
                w.sync_views();
                window::layout(w);
                match adopt {
                    Some(ad) => ad.accept(&v2),
                    None => v2.navigate(&url),
                }
                if w.active.get() == id {
                    w.focus_page();
                }
                a.changed(w);
            });
        });
    }

    pub fn close_tab(self: &Rc<Self>, w: &Rc<Win>, id: u64) {
        let (tab, next) = {
            let mut tabs = w.tabs.borrow_mut();
            let Some(i) = tabs.iter().position(|t| t.id == id) else { return };
            let tab = tabs.remove(i);
            let next = tabs.get(i).or_else(|| tabs.last()).map(|t| t.id);
            (tab, next)
        };
        if tab.web() {
            let mut c = w.closed.borrow_mut();
            c.push(tab.snap());
            if c.len() > 30 {
                c.remove(0);
            }
        }
        if w.active.get() == id {
            w.stop_find();
            match next {
                Some(n) => self.activate(w, n),
                None => {
                    self.open_tab(w, "kryvox://start", false, None);
                }
            }
        }
        if let Some(v) = tab.view {
            v.close();
        }
        self.changed(w);
    }

    pub fn reopen(self: &Rc<Self>, w: &Rc<Win>) {
        let Some(s) = w.closed.borrow_mut().pop() else {
            w.toast("Kein geschlossener Tab vorhanden.");
            return;
        };
        let id = self.open_tab(w, &s.url, false, None);
        w.tab(id, |t| {
            t.title = s.title;
            t.icon = s.icon.clone();
            t.muted = s.muted;
        });
        if let Some(i) = s.icon {
            w.emit(&json!({"ev":"icon","id":id,"data":i}));
        }
        if s.pinned {
            self.pin(w, id, true);
        }
        self.changed(w);
    }

    pub fn move_tab(self: &Rc<Self>, w: &Rc<Win>, id: u64, index: usize) {
        {
            let mut tabs = w.tabs.borrow_mut();
            let Some(i) = tabs.iter().position(|t| t.id == id) else { return };
            let t = tabs.remove(i);
            // Angeheftete Tabs bleiben immer vor den übrigen.
            let pins = tabs.iter().filter(|t| t.pinned).count();
            let to = if t.pinned { index.min(pins) } else { index.clamp(pins, tabs.len()) };
            tabs.insert(to, t);
        }
        self.changed(w);
    }

    pub fn pin(self: &Rc<Self>, w: &Rc<Win>, id: u64, on: bool) {
        {
            let mut tabs = w.tabs.borrow_mut();
            let Some(i) = tabs.iter().position(|t| t.id == id) else { return };
            let mut t = tabs.remove(i);
            t.pinned = on;
            let pins = tabs.iter().filter(|t| t.pinned).count();
            tabs.insert(pins, t);
        }
        self.changed(w);
    }

    pub fn navigate(self: &Rc<Self>, w: &Rc<Win>, id: u64, url: &str) {
        if url.starts_with("kryvox://") {
            let url = internal_url(url);
            let same = w.tab(id, |t| !t.web()).unwrap_or(false);
            if same {
                w.tab(id, |t| {
                    t.url = url;
                    t.title.clear();
                });
                self.changed(w);
            } else {
                self.open_tab(w, &url, false, None);
            }
            return;
        }
        let view = w.tab(id, |t| {
            if !t.web() {
                t.back_internal = Some(t.url.clone());
                t.icon = None;
                t.title.clear();
            }
            t.url = url.to_string();
            t.dead = None;
            t.loading = true;
            t.view.clone()
        });
        match view {
            Some(Some(v)) => {
                v.resume();
                v.navigate(url);
                w.sync_views();
                window::layout(w);
                w.focus_page();
            }
            Some(None) => {
                self.ensure_view(w, id);
                window::layout(w);
            }
            None => {}
        }
        w.emit(&json!({"ev":"icon","id":id,"data":null}));
        self.changed(w);
    }

    /// Öffnet eine interne Seite im selben Tab; die Webseite bleibt über „Vor“ erreichbar.
    pub fn show_internal(self: &Rc<Self>, w: &Rc<Win>, id: u64, url: &str) {
        let v = w.tab(id, |t| {
            t.url = internal_url(url);
            t.title.clear();
            t.icon = None;
            t.loading = false;
            t.dead = None;
            t.view.clone()
        });
        if let Some(Some(v)) = v {
            let _ = unsafe { v.wv.Stop() };
        }
        w.sync_views();
        self.sleep_tab(w, id);
        window::layout(w);
        w.emit(&json!({"ev":"icon","id":id,"data":null}));
        w.refresh_nav(id);
        self.changed(w);
    }

    pub fn back(self: &Rc<Self>, w: &Rc<Win>) {
        let id = w.active.get();
        let Some((web, view, internal)) = w.tab(id, |t| (t.web(), t.view.clone(), t.back_internal.clone())) else {
            return;
        };
        if !web {
            return;
        }
        if let Some(v) = &view
            && get_bool(|b| unsafe { v.wv.CanGoBack(b) })
        {
            let _ = unsafe { v.wv.GoBack() };
        } else if let Some(i) = internal {
            self.show_internal(w, id, &i);
        }
    }

    pub fn forward(self: &Rc<Self>, w: &Rc<Win>) {
        let id = w.active.get();
        let Some((web, view)) = w.tab(id, |t| (t.web(), t.view.clone())) else { return };
        let Some(v) = view else { return };
        if web {
            let _ = unsafe { v.wv.GoForward() };
        } else {
            let url = get_str(|p| unsafe { v.wv.Source(p) });
            let title = get_str(|p| unsafe { v.wv.DocumentTitle(p) });
            w.tab(id, |t| {
                t.back_internal = Some(std::mem::replace(&mut t.url, url));
                t.title = title;
            });
            v.resume();
            w.sync_views();
            window::layout(w);
            w.refresh_nav(id);
            web::load_favicon(&v, w.id, id);
            w.focus_page();
            self.changed(w);
        }
    }

    pub fn reload(self: &Rc<Self>, w: &Rc<Win>, id: u64, hard: bool) {
        let Some((view, dead)) = w.tab(id, |t| (t.view.clone(), t.dead.take())) else { return };
        match view {
            Some(v) if dead.is_none() => {
                if hard {
                    v.cdp("Page.reload", r#"{"ignoreCache":true}"#);
                } else {
                    let _ = unsafe { v.wv.Reload() };
                }
            }
            v => {
                w.tab(id, |t| t.view = None);
                if let Some(v) = v {
                    v.close();
                }
                self.ensure_view(w, id);
                window::layout(w);
                self.changed(w);
            }
        }
    }

    // ---- Schlafen und Beenden ----
    pub fn sleep_tab(self: &Rc<Self>, w: &Rc<Win>, id: u64) {
        let v = w.tab(id, |t| (!t.shown && !t.audio && !t.sleeping).then(|| t.view.clone()).flatten());
        let Some(Some(v)) = v else { return };
        let Ok(wv3) = v.wv.cast::<ICoreWebView2_3>() else { return };
        let win = w.id;
        let cb = TrySuspendCompletedHandler::create(Box::new(move |_, ok| {
            with_win(win, |a, w| {
                w.tab(id, |t| t.sleeping = ok && !t.shown);
                a.changed(w);
            });
            Ok(())
        }));
        if let Err(e) = unsafe { wv3.TrySuspend(&cb) } {
            log(&self.io, format!("TrySuspend: {e}"));
        }
    }

    pub fn unload_tab(self: &Rc<Self>, w: &Rc<Win>, id: u64, reason: Option<&str>) {
        let v = w.tab(id, |t| {
            t.loading = false;
            t.audio = false;
            t.sleeping = false;
            t.shown = false;
            t.can_back = false;
            t.can_fwd = false;
            t.dead = reason.map(String::from);
            t.view.take()
        });
        if let Some(Some(v)) = v {
            v.close();
        }
        window::layout(w);
        self.changed(w);
    }

    pub fn sleep_check(self: &Rc<Self>) {
        let old = self.util.borrow().as_ref().is_some_and(|(_, t)| t.elapsed().as_secs() > 60);
        let gone = if old { self.util.borrow_mut().take() } else { None };
        if let Some((v, _)) = gone {
            v.close();
        }
        let (on, min) = {
            let s = self.settings.borrow();
            (s.suspend, s.suspend_minutes)
        };
        if !on {
            return;
        }
        let limit = Duration::from_secs(u64::from(min) * 60);
        let wins = self.wins.borrow().clone();
        for w in wins {
            let ids: Vec<u64> = w
                .tabs
                .borrow()
                .iter()
                .filter(|t| t.view.is_some() && !t.sleeping && !t.shown && !t.audio && !t.loading)
                .filter(|t| t.last.is_none_or(|l| l.elapsed() > limit))
                .map(|t| t.id)
                .collect();
            for id in ids {
                self.sleep_tab(&w, id);
            }
        }
    }

    /// Hält das RAM-Ziel ein: pro Durchlauf wird der am längsten unbenutzte Tab schlafen
    /// gelegt oder, wenn erlaubt, ganz entladen.
    pub fn enforce_ram(self: &Rc<Self>, used: u64) {
        let (on, target, unload) = {
            let s = self.settings.borrow();
            (s.ram_target_on, u64::from(s.ram_target_mb) * 1024 * 1024, s.ram_unload)
        };
        if !on || used <= target {
            return;
        }
        let mut best: Option<(Instant, Rc<Win>, u64, bool)> = None;
        for w in self.wins.borrow().iter() {
            for t in w.tabs.borrow().iter() {
                if t.view.is_none() || t.shown || t.audio || t.loading || (t.sleeping && !unload) {
                    continue;
                }
                let l = t.last.unwrap_or(self.start);
                // Erst alle schlafen legen, dann entladen.
                if best.as_ref().is_none_or(|(bl, _, _, bs)| (t.sleeping, l) < (*bs, *bl)) {
                    best = Some((l, w.clone(), t.id, t.sleeping));
                }
            }
        }
        if let Some((_, w, id, sleeping)) = best {
            if sleeping {
                self.unload_tab(&w, id, None);
            } else {
                self.sleep_tab(&w, id);
            }
        }
    }

    pub fn schedule_metrics(&self) {
        if self.metrics.get() {
            self.timer(T_METRICS, 1000);
        } else if self.settings.borrow().ram_target_on {
            self.timer(T_METRICS, 5000);
        } else {
            self.stop_timer(T_METRICS);
        }
    }

    /// Tabs haben sich geändert: Oberfläche gebündelt informieren, Sitzung verzögert sichern.
    pub fn changed(&self, w: &Rc<Win>) {
        self.session_changed(w);
        if !w.dirty.replace(true) {
            let id = w.id;
            crate::io::post_ui(move || {
                with_win(id, |a, w| {
                    w.dirty.set(false);
                    w.emit(&w.state());
                    let title = w.tab(w.active.get(), |t| t.title.clone()).unwrap_or_default();
                    window::set_title(w, &title);
                    if a.metrics.get() {
                        a.schedule_metrics();
                    }
                })
            });
        }
    }

    // ---- Web-Panels ----
    pub fn show_panel(self: &Rc<Self>, w: &Rc<Win>, id: Option<String>) {
        let item = id.as_ref().and_then(|i| {
            self.settings.borrow().sidebar.iter().find(|s| &s.id == i && s.kind == "panel").cloned()
        });
        *w.panel.borrow_mut() = item.as_ref().map(|s| s.id.clone());
        if let Some(it) = item
            && !w.panels.borrow().iter().any(|p| p.id == it.id)
        {
            w.panels.borrow_mut().push(Panel { id: it.id.clone(), view: None, audio: false });
            let win = w.id;
            let profile = if w.private { Profile::Private } else { Profile::Normal };
            web::create(self, w.content_host, profile, move |res| {
                with_win(win, |a, w| {
                    let v = match res {
                        Ok(v) => v,
                        Err(e) => {
                            w.panels.borrow_mut().retain(|p| p.id != it.id);
                            w.toast(&format!("Panel konnte nicht geöffnet werden: {e}"));
                            return;
                        }
                    };
                    web::setup(a, &v, Target::Panel { win, id: it.id.clone() }, w.private);
                    v.navigate(&it.url);
                    let mut gone = Some(v.clone());
                    if let Some(p) = w.panels.borrow_mut().iter_mut().find(|p| p.id == it.id) {
                        p.view = Some(v);
                        gone = None;
                    }
                    if let Some(v) = gone {
                        v.close();
                    }
                    w.sync_views();
                    window::layout(w);
                });
            });
        }
        w.sync_views();
        window::layout(w);
        w.emit(&json!({"ev":"panel","id":*w.panel.borrow()}));
    }

    /// Schließt Panels, deren Eintrag aus der Seitenleiste entfernt wurde.
    pub fn prune_panels(self: &Rc<Self>) {
        let keep: Vec<String> = self.settings.borrow().sidebar.iter().map(|s| s.id.clone()).collect();
        let wins = self.wins.borrow().clone();
        for w in wins {
            let mut gone = Vec::new();
            w.panels.borrow_mut().retain_mut(|p| {
                let k = keep.contains(&p.id);
                if !k {
                    gone.extend(p.view.take());
                }
                k
            });
            let cur = w.panel.borrow().clone();
            if cur.is_some_and(|c| !keep.contains(&c)) {
                self.show_panel(&w, None);
            }
            for v in gone {
                v.close();
            }
        }
    }
}

/// Lässt nur bekannte interne Seiten zu.
pub fn internal_url(url: &str) -> String {
    const PAGES: [&str; 9] =
        ["start", "settings", "design", "bookmarks", "history", "downloads", "extensions", "apps", "about"];
    let page = url.trim_start_matches("kryvox://").trim_end_matches('/');
    let page = if PAGES.contains(&page) { page } else { "start" };
    format!("kryvox://{page}")
}

impl Win {
    /// Greift kurz auf einen Tab zu. In `f` keine WebView2-Aufrufe machen, sie könnten
    /// Ereignisse auslösen, die ihrerseits auf die Tabs zugreifen.
    pub fn tab<R>(&self, id: u64, f: impl FnOnce(&mut Tab) -> R) -> Option<R> {
        self.tabs.borrow_mut().iter_mut().find(|t| t.id == id).map(f)
    }

    pub fn emit(&self, v: &Value) {
        if self.ui_ready.get()
            && let Some(ui) = self.ui.borrow().clone()
        {
            let _ = unsafe { ui.wv.PostWebMessageAsJson(&crate::util::w(&v.to_string())) };
        }
    }

    pub fn toast(&self, text: &str) {
        self.emit(&json!({"ev":"toast","text":text}));
    }

    pub fn state(&self) -> Value {
        let tabs: Vec<Value> = self
            .tabs
            .borrow()
            .iter()
            .map(|t| {
                json!({"id":t.id,"url":t.url,"title":t.title,"pinned":t.pinned,"muted":t.muted,"audio":t.audio,
                "loading":t.loading,"back":t.can_back,"fwd":t.can_fwd,"zoom":t.zoom,"sleeping":t.sleeping,
                "loaded":t.view.is_some()||!t.web(),"dead":t.dead})
            })
            .collect();
        json!({"ev":"state","tabs":tabs,"active":self.active.get(),"closed":self.closed.borrow().len(),
            "maximized":window::is_max(self),"fullscreen":self.fullscreen.get(),"panel":*self.panel.borrow()})
    }

    pub fn icons(&self) -> Value {
        let m: HashMap<String, String> =
            self.tabs.borrow().iter().filter_map(|t| Some((t.id.to_string(), t.icon.clone()?))).collect();
        json!(m)
    }

    pub fn active_view(&self) -> Option<View> {
        self.tab(self.active.get(), |t| if t.web() { t.view.clone() } else { None }).flatten()
    }

    /// Nur der aktive Tab und das offene Panel sind sichtbar, bei minimiertem Fenster nichts.
    pub fn sync_views(&self) {
        let min = self.minimized.get();
        let mut todo: Vec<(View, bool)> = Vec::new();
        for t in self.tabs.borrow_mut().iter_mut() {
            let want = !min && t.id == self.active.get() && t.web();
            if t.shown != want {
                t.last = Some(Instant::now());
            }
            if let Some(v) = &t.view {
                if want {
                    t.sleeping = false;
                }
                t.shown = want;
                todo.push((v.clone(), want));
            }
        }
        let open = self.panel.borrow().clone();
        for p in self.panels.borrow().iter() {
            if let Some(v) = &p.view {
                todo.push((v.clone(), !min && open.as_ref() == Some(&p.id)));
            }
        }
        // Erst zeigen, dann verstecken: vermeidet ein Aufblitzen beim Tabwechsel.
        todo.sort_by_key(|(_, s)| !*s);
        for (v, s) in todo {
            v.show(s);
        }
    }

    pub fn focus_page(&self) {
        if let Some(v) = self.active_view() {
            let _ = unsafe { v.ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        } else {
            // Interne Seiten zeichnet die Oberfläche; sonst bliebe der Fokus in einer versteckten Seite.
            self.focus_ui();
        }
    }

    pub fn focus_ui(&self) {
        if let Some(v) = self.ui.borrow().clone() {
            let _ = unsafe { v.ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    pub fn refresh_nav(&self, id: u64) {
        let Some(v) = self.tab(id, |t| t.view.clone()) else { return };
        let (b, f) = match &v {
            Some(v) => (
                get_bool(|p| unsafe { v.wv.CanGoBack(p) }),
                get_bool(|p| unsafe { v.wv.CanGoForward(p) }),
            ),
            None => (false, false),
        };
        self.tab(id, |t| {
            t.can_back = t.web() && (b || t.back_internal.is_some());
            t.can_fwd = if t.web() { f } else { v.is_some() };
        });
    }

    pub fn stop_find(&self) {
        let find = self.find.borrow_mut().take();
        if let Some(f) = find {
            let _ = unsafe { f.Stop() };
        }
        self.emit(&json!({"ev":"findClosed"}));
    }
}

/// Startet das Programm neu, wenn der gemeinsame Browserprozess ausgefallen ist.
/// Nach einem Ausfall des Browserprozesses. Beendet ihn Kryvox gerade selbst, passiert hier nichts.
pub fn recover(a: &Rc<App>) {
    if !a.leaving.get() {
        relaunch(a, "Neustart nach Ausfall des Browserprozesses", None);
    }
}

pub fn relaunch(a: &Rc<App>, why: &str, extra: Option<String>) {
    a.save_session();
    a.save_settings();
    a.io.flush(Duration::from_secs(3));
    if let Ok(exe) = std::env::current_exe() {
        let mut c = std::process::Command::new(exe);
        c.args(std::env::args().skip(1).filter(|x| x != "--reset-theme" && !x.starts_with("--nach=") && !x.starts_with("--import=") && !x.contains("://")));
        c.arg(format!("--nach={}", std::process::id()));
        c.args(extra);
        let _ = c.spawn();
    }
    log(&a.io, format!("{why} ({})", now_ms()));
    a.io.flush(Duration::from_secs(1));
    std::process::exit(0);
}
