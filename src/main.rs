#![windows_subsystem = "windows"]
//! Kryvox – Gaming-Browser auf Basis von Microsoft WebView2.
mod actions;
mod app;
mod apps;
mod cmd;
mod dialogs;
mod downloads;
mod ext;
mod extensions;
mod io;
mod metrics;
mod monitor;
mod net;
mod passwords;
mod settings;
mod store;
mod themes;
mod ui;
mod util;
mod web;
mod window;

use app::*;
use serde_json::{Value, json};
use settings::Settings;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use util::w;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, FILETIME, GetLastError, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w as wide};

const DISPATCH: PCWSTR = wide!("KryvoxZentrale");

#[derive(Default)]
struct Args {
    urls: Vec<String>,
    apps: Vec<String>,
    reset_theme: bool,
    private: bool,
    dir: Option<PathBuf>,
    measure: Option<PathBuf>,
    after: Option<u32>,
    notice: Option<Value>,
}

fn parse(it: impl Iterator<Item = String>) -> Args {
    let mut a = Args::default();
    for s in it {
        if s == "--reset-theme" {
            a.reset_theme = true;
        } else if s == "--privat" {
            a.private = true;
        } else if let Some(p) = s.strip_prefix("--datenordner=") {
            a.dir = Some(p.into());
        } else if let Some(p) = s.strip_prefix("--app=") {
            if apps::valid_id(p) {
                a.apps.push(p.into());
            }
        } else if let Some(p) = s.strip_prefix("--messen=") {
            a.measure = Some(p.into());
        } else if let Some(p) = s.strip_prefix("--nach=") {
            a.after = p.parse().ok();
        } else if let Some(p) = s.strip_prefix("--import=") {
            a.notice = passwords::result(p);
        } else if !s.starts_with("--") {
            let path = PathBuf::from(&s);
            if path.is_absolute() && path.is_file() {
                a.urls.push(format!("file:///{}", s.replace('\\', "/").replace(' ', "%20").replace('#', "%23")));
            } else if util::is_web(&s) {
                a.urls.push(s);
            }
        }
    }
    a
}

/// Zeit seit dem Start des Prozesses, damit die Messung auch das Laden der .exe enthält.
fn since_process_start() -> f64 {
    let (mut c, mut e, mut k, mut u) = Default::default();
    let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    unsafe {
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).is_err() {
            return 0.0;
        }
        (ft(GetSystemTimeAsFileTime()).saturating_sub(ft(c))) as f64 / 10_000.0
    }
}

fn main() {
    let start = Instant::now();
    let pre_ms = since_process_start();
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = parse(raw.iter().cloned());
    let dir = args.dir.clone().unwrap_or_else(|| {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Kryvox")
    });
    if let Some(pid) = args.after {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(h, 10_000);
            }
        }
    }
    let key: String =
        Sha256::digest(dir.to_string_lossy().to_lowercase().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
    let mutex = unsafe { CreateMutexW(None, true, &w(&format!("Local\\Kryvox-{key}"))) };
    let running = mutex.is_err() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if running && forward(&key, &raw) {
        return;
    }
    if let Err(e) = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok() {
        eprintln!("COM: {e}");
        return;
    }
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(wide!("Kryvox.Browser")) };

    let io = io::Io::start(dir.join("Daten"));
    let hook = io.clone();
    std::panic::set_hook(Box::new(move |i| {
        io::log(&hook, format!("Interner Fehler: {i}"));
        hook.flush(Duration::from_millis(500));
    }));
    // Einstellungen lesen, während das Fenster entsteht.
    let (tx, rx) = std::sync::mpsc::channel();
    let reset = args.reset_theme;
    io.run(move |s| {
        let mut set = Settings::from_value(s.read_json("einstellungen.json").unwrap_or(Value::Null));
        if reset {
            reset_theme(&mut set);
            if let Ok(t) = serde_json::to_string_pretty(&set) {
                s.write_json("einstellungen.json", &t);
            }
        }
        let ses: Session =
            s.read_json("sitzung.json").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let themes = s.read_json("themes.json").filter(Value::is_array).unwrap_or_else(|| json!([]));
        let exts: Vec<ext::ExtInfo> =
            s.read_json("erweiterungen.json").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let apps = apps::parse(s.read_json("apps.json"));
        let _ = tx.send((set, ses, themes, exts, apps));
    });

    window::register();
    apps::register();
    let Some(dispatch) = create_dispatch(&key) else { return };
    let app = Rc::new(App {
        dir,
        io: io.clone(),
        dispatch,
        start,
        pre_ms,
        marks: RefCell::default(),
        measure: args.measure,
        env: RefCell::default(),
        loaded: Cell::new(false),
        settings: RefCell::default(),
        themes: RefCell::new(json!([])),
        session: RefCell::default(),
        wins: RefCell::default(),
        popups: RefCell::default(),
        util: RefCell::default(),
        exts: RefCell::default(),
        exts_synced: Cell::new(false),
        staged: RefCell::default(),
        perms: RefCell::default(),
        downloads: RefCell::default(),
        metrics: Cell::new(false),
        mon: metrics::start(),
        next: Cell::new(0),
        open_later: RefCell::new(args.urls),
        apps: RefCell::default(),
        app_wins: RefCell::default(),
        app_pending: RefCell::default(),
        pw_pending: RefCell::default(),
        notice: RefCell::new(args.notice),
        leaving: Cell::new(false),
        app_later: RefCell::new(args.apps),
    });
    set_app(app.clone());

    // Die Laufzeit startet in eigenen Prozessen; das darf parallel zum Lesen passieren.
    web::start_env(&app, move |r| {
        let Some(a) = crate::app::app() else { return };
        match r {
            Ok(e) => {
                *a.env.borrow_mut() = Some(e);
                a.mark("laufzeit_bereit");
                start_content(&a);
            }
            Err(e) => {
                let h = a.wins.borrow().first().map(|w| w.hwnd);
                ui::fatal(h, &format!("Microsoft WebView2 konnte nicht gestartet werden. Installiere die „WebView2 Runtime“ von Microsoft und starte Kryvox neu.\n\n{e}"));
                unsafe { PostQuitMessage(1) };
            }
        }
    });

    let private = args.private;
    match rx.recv_timeout(Duration::from_millis(400)) {
        Ok(d) => loaded(&app, d, private),
        Err(_) => {
            // Datenträger ist träge: Fenster trotzdem sofort zeigen, Daten nachreichen.
            if app.app_later.borrow().is_empty() {
                window::create(&app, private, None);
            }
            std::thread::spawn(move || {
                if let Ok(d) = rx.recv() {
                    io::post_ui(move || {
                        if let Some(a) = crate::app::app() {
                            loaded(&a, d, private);
                        }
                    });
                }
            });
        }
    }
    io::set_dispatch(dispatch);
    app.timer(T_SLEEP, 30_000);

    let mut m = MSG::default();
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    app.io.flush(Duration::from_secs(5));
    // Alle Ansichten sind geschlossen; der Browserprozess schreibt seine Daten selbst zu Ende.
    std::process::exit(0);
}

type Loaded = (Settings, Session, Value, Vec<ext::ExtInfo>, Vec<apps::AppDef>);

fn loaded(a: &Rc<App>, d: Loaded, private: bool) {
    let place = d.1.place;
    *a.settings.borrow_mut() = d.0;
    *a.session.borrow_mut() = d.1;
    *a.themes.borrow_mut() = d.2;
    *a.exts.borrow_mut() = d.3;
    *a.apps.borrow_mut() = d.4;
    a.loaded.set(true);
    // Gelöschte Apps öffnen stattdessen den Browser, sonst bliebe der Klick ohne Wirkung.
    a.app_later.borrow_mut().retain(|i| a.apps.borrow().iter().any(|x| &x.id == i));
    let only_apps = !a.app_later.borrow().is_empty() && a.open_later.borrow().is_empty() && !private;
    if a.wins.borrow().is_empty() && !only_apps {
        window::create(a, private, place);
    }
    a.schedule_metrics();
    start_content(a);
}

/// Läuft, sobald sowohl die Laufzeit als auch die Einstellungen bereit sind.
fn start_content(a: &Rc<App>) {
    if !a.loaded.get() || a.env.borrow().is_none() {
        return;
    }
    let apps: Vec<String> = a.app_later.borrow_mut().drain(..).collect();
    for i in apps {
        apps::open(a, &i);
    }
    let wins = a.wins.borrow().clone();
    for win in wins {
        if win.tabs.borrow().is_empty() {
            ui::start(a, &win);
            if win.private {
                a.open_tab(&win, "kryvox://start", false, None);
            } else {
                a.restore(&win);
            }
        }
    }
    a.io.run(|_| io::post_ui(themes::clean_media));
}

fn reset_theme(s: &mut Settings) {
    s.design = Value::Null;
    s.boot_color = Settings::default().boot_color;
}

fn create_dispatch(key: &str) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(dispatch_proc),
            hInstance: inst.into(),
            lpszClassName: DISPATCH,
            ..Default::default()
        });
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            DISPATCH,
            &w(key),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(inst.into()),
            None,
        )
        .ok()
    }
}

/// Gibt die Startparameter an das laufende Programm weiter.
fn forward(key: &str, args: &[String]) -> bool {
    let text = json!(args).to_string();
    for _ in 0..30 {
        unsafe {
            if let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, DISPATCH, &w(key)) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let d = COPYDATASTRUCT { dwData: 1, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
                let mut res = 0usize;
                let r = SendMessageTimeoutW(
                    h,
                    WM_COPYDATA,
                    WPARAM(0),
                    LPARAM(&d as *const _ as isize),
                    SMTO_ABORTIFHUNG,
                    5000,
                    Some(&mut res),
                );
                return r.0 != 0;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn second_start(args: Vec<String>) {
    let Some(a) = app::app() else { return };
    let x = parse(args.into_iter());
    if x.reset_theme {
        a.update_settings(json!({"design":null,"bootColor":Settings::default().boot_color}));
    }
    if x.private {
        window::open_private(&a, x.urls.first().cloned());
        return;
    }
    if !x.apps.is_empty() && x.apps.iter().filter(|i| apps::open(&a, i)).count() > 0 && x.urls.is_empty() {
        return;
    }
    match a.main_win() {
        Some(win) => {
            for u in x.urls {
                a.open_tab(&win, &u, false, None);
            }
            window::to_front(&win);
        }
        None => open_main(&a, x.urls),
    }
}

/// Öffnet das Browserfenster samt letzter Sitzung und lädt dazu die Adressen.
pub fn open_main(a: &Rc<App>, urls: Vec<String>) {
    a.open_later.borrow_mut().extend(urls);
    if a.main_win().is_none() {
        let place = a.session.borrow().place;
        window::create(a, false, place);
    }
    start_content(a);
}

unsafe extern "system" fn dispatch_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        io::WM_UI_TASK => {
            io::run_ui_tasks();
            LRESULT(0)
        }
        WM_TIMER => {
            if let Some(a) = app::app() {
                match wp.0 {
                    T_SESSION => a.save_session(),
                    T_SETTINGS => a.save_settings(),
                    T_METRICS => metrics::tick(&a),
                    T_SLEEP => a.sleep_check(),
                    T_DOWNLOADS => downloads::send(&a),
                    T_POPUP => window::fit_popups(&a),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let list = unsafe {
                let d = &*(lp.0 as *const COPYDATASTRUCT);
                if d.dwData != 1 || d.lpData.is_null() || d.cbData > 100_000 {
                    return LRESULT(0);
                }
                let b = std::slice::from_raw_parts(d.lpData.cast::<u8>(), d.cbData as usize);
                serde_json::from_slice::<Vec<String>>(b)
            };
            if let Ok(l) = list {
                io::post_ui(move || second_start(l));
            }
            LRESULT(1)
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}
