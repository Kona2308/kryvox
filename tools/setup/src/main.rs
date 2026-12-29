#![windows_subsystem = "windows"]
//! Installiert Kryvox für den angemeldeten Benutzer, ohne Administratorrechte.
//! Fehlt die WebView2-Laufzeit, lädt es sie direkt von Microsoft nach.
#[path = "../../../src/net.rs"]
mod net;
mod steps;
mod util {
    pub fn w(s: &str) -> windows::core::HSTRING {
        windows::core::HSTRING::from(s)
    }
}

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use steps::Options;
use util::w;
use windows::Win32::Foundation::{HWND, LPARAM, S_FALSE, S_OK, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, w as wide};

const GO: i32 = 100;

fn main() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |k: &str| args.iter().any(|a| a.eq_ignore_ascii_case(k));
    let val = |k: &str| args.iter().find_map(|a| a.strip_prefix(k)).map(PathBuf::from);
    let silent = has("/silent");
    let ok = if has("/uninstall") {
        uninstall(silent, has("/daten"), val("/von="))
    } else {
        install(silent, Options { dir: val("/dir=").unwrap_or_else(steps::default_dir), desktop: !has("/nodesktop") })
    };
    std::process::exit(if ok { 0 } else { 1 });
}

fn install(silent: bool, mut o: Options) -> bool {
    if silent {
        return steps::install(&o, &|_| ()).map_err(|e| eprintln!("{e}")).is_ok();
    }
    let update = o.dir.join("kryvox.exe").exists();
    let runtime = steps::webview2().is_some();
    let text = format!(
        "Kryvox {} wird nur für dich installiert, Administratorrechte sind nicht nötig.\n\n{}\n\nZielordner: {}",
        env!("CARGO_PKG_VERSION"),
        if runtime {
            "Die benötigte WebView2-Laufzeit ist schon vorhanden."
        } else {
            "Die benötigte WebView2-Laufzeit fehlt noch und wird von Microsoft geladen (etwa 150 MB)."
        },
        o.dir.display()
    );
    let title = if update { "Kryvox aktualisieren" } else { "Kryvox installieren" };
    let (go, check) = dialog(title, &text, title.split(' ').next_back().unwrap_or(title), Some("Verknüpfung auf dem Desktop anlegen"), true);
    if !go {
        return false;
    }
    o.desktop = check;
    let exe = o.dir.join("kryvox.exe");
    match progress(title, move |say| steps::install(&o, say)) {
        Ok(()) => {
            let note = if update { "Falls Kryvox gerade läuft, gilt die neue Version nach dem nächsten Start." } else { "Du findest Kryvox im Startmenü." };
            if dialog("Kryvox ist bereit", note, "Kryvox starten", None, false).0 {
                let _ = std::process::Command::new(exe).spawn();
            }
            true
        }
        Err(e) => failed("Die Installation ist nicht abgeschlossen", &e),
    }
}

fn uninstall(silent: bool, data: bool, from: Option<PathBuf>) -> bool {
    let here = std::env::current_exe().ok();
    let Some(dir) = from.clone().or_else(|| here.as_ref().and_then(|p| p.parent()).map(PathBuf::from)) else { return false };
    // Eine laufende Datei kann sich nicht selbst löschen: aus dem Temp-Ordner weiterarbeiten.
    if from.is_none() {
        let tmp = std::env::temp_dir().join("KryvoxDeinstallation.exe");
        let run = || -> std::io::Result<()> {
            std::fs::copy(here.unwrap_or_default(), &tmp)?;
            let mut c = std::process::Command::new(&tmp);
            c.arg("/uninstall").arg(format!("/von={}", dir.display()));
            if silent {
                c.arg("/silent");
            }
            if data {
                c.arg("/daten");
            }
            c.spawn().map(|_| ())
        };
        return run().is_ok();
    }
    if silent {
        return steps::uninstall(&dir, data, &|_| ()).map_err(|e| eprintln!("{e}")).is_ok();
    }
    let (go, wipe) = dialog(
        "Kryvox entfernen",
        "Programm, Verknüpfungen und deine Desktop-Apps werden entfernt.",
        "entfernen",
        Some("Auch Lesezeichen, Verlauf, Passwörter und Einstellungen löschen"),
        false,
    );
    if !go {
        return false;
    }
    match progress("Kryvox entfernen", move |say| steps::uninstall(&dir, wipe, say)) {
        Ok(()) => {
            dialog("Kryvox wurde entfernt", if wipe { "Auch deine Browserdaten sind gelöscht." } else { "Deine Browserdaten sind noch da, falls du Kryvox wieder installierst." }, "", None, false);
            true
        }
        Err(e) => failed("Kryvox konnte nicht ganz entfernt werden", &e),
    }
}

fn failed(title: &str, text: &str) -> bool {
    dialog(title, text, "", None, false);
    false
}

fn base(title: &HSTRING, text: &HSTRING) -> TASKDIALOGCONFIG {
    let mut c = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        pszWindowTitle: wide!("Kryvox Setup"),
        pszMainInstruction: PCWSTR(title.as_ptr()),
        pszContent: PCWSTR(text.as_ptr()),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
        ..Default::default()
    };
    unsafe {
        c.hInstance = GetModuleHandleW(None).unwrap_or_default().into();
    }
    c.Anonymous1.pszMainIcon = PCWSTR(std::ptr::without_provenance::<u16>(1));
    c
}

/// Fragt nach. Liefert Zustimmung und den Zustand des Häkchens. Ohne `yes` gibt es nur „Schließen“.
#[allow(clippy::assign_op_pattern)] // Verweis auf ein Feld einer gepackten Struktur ist nicht erlaubt.
fn dialog(title: &str, text: &str, yes: &str, check: Option<&str>, on: bool) -> (bool, bool) {
    let mut label = yes.to_string();
    if let Some(f) = label.get(..1) {
        let f = f.to_uppercase();
        label.replace_range(..1, &f);
    }
    let (t, x, b, c) = (w(title), w(text), w(&label), w(check.unwrap_or("")));
    let buttons = [TASKDIALOG_BUTTON { nButtonID: GO, pszButtonText: PCWSTR(b.as_ptr()) }];
    let mut cfg = base(&t, &x);
    if yes.is_empty() {
        cfg.dwCommonButtons = TDCBF_CLOSE_BUTTON;
    } else {
        cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
        cfg.cButtons = 1;
        cfg.pButtons = buttons.as_ptr();
        cfg.nDefaultButton = GO;
    }
    if check.is_some() {
        cfg.pszVerificationText = PCWSTR(c.as_ptr());
        if on {
            cfg.dwFlags = cfg.dwFlags | TDF_VERIFICATION_FLAG_CHECKED;
        }
    }
    let (mut hit, mut flag) = (0, BOOL(0));
    let r = unsafe { TaskDialogIndirect(&cfg, Some(&mut hit), None, Some(&mut flag)) };
    (r.is_ok() && hit == GO, flag.as_bool())
}

type Work = Box<dyn FnOnce(&dyn Fn(&str)) -> Result<(), String> + Send>;
static WORK: Mutex<Option<Work>> = Mutex::new(None);
static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);
static DONE: AtomicBool = AtomicBool::new(false);

#[allow(clippy::assign_op_pattern)]
/// Zeigt laufenden Fortschritt, während die Arbeit in einem eigenen Thread läuft.
fn progress(title: &str, f: impl FnOnce(&dyn Fn(&str)) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    if let Ok(mut g) = WORK.lock() {
        *g = Some(Box::new(f));
    }
    DONE.store(false, Ordering::SeqCst);
    let (t, x) = (w(title), w("Einen Moment …"));
    let mut cfg = base(&t, &x);
    cfg.dwFlags = cfg.dwFlags | TDF_SHOW_MARQUEE_PROGRESS_BAR;
    cfg.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    cfg.pfCallback = Some(callback);
    let shown = unsafe { TaskDialogIndirect(&cfg, None, None, None) };
    shown.map_err(|e| e.message())?;
    RESULT.lock().ok().and_then(|mut r| r.take()).unwrap_or_else(|| Err("Unbekannter Fehler.".into()))
}

unsafe extern "system" fn callback(h: HWND, n: TASKDIALOG_NOTIFICATIONS, _: WPARAM, _: LPARAM, _: isize) -> HRESULT {
    if n == TDN_CREATED {
        unsafe {
            SendMessageW(h, TDM_SET_PROGRESS_BAR_MARQUEE.0 as u32, Some(WPARAM(1)), Some(LPARAM(0)));
            SendMessageW(h, TDM_ENABLE_BUTTON.0 as u32, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
        }
        let work = WORK.lock().ok().and_then(|mut g| g.take());
        let raw = h.0 as isize;
        std::thread::spawn(move || {
            let h = HWND(raw as *mut _);
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let say = |t: &str| {
                let t = w(t);
                unsafe { SendMessageW(h, TDM_SET_ELEMENT_TEXT.0 as u32, Some(WPARAM(TDE_CONTENT.0 as usize)), Some(LPARAM(t.as_ptr() as isize))) };
            };
            let r = work.map_or_else(|| Err("Unbekannter Fehler.".into()), |f| f(&say));
            if let Ok(mut g) = RESULT.lock() {
                *g = Some(r);
            }
            DONE.store(true, Ordering::SeqCst);
            unsafe {
                SendMessageW(h, TDM_ENABLE_BUTTON.0 as u32, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(1)));
                SendMessageW(h, TDM_CLICK_BUTTON.0 as u32, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
            }
        });
    }
    // Schließen erst, wenn die Arbeit wirklich fertig ist.
    if n == TDN_BUTTON_CLICKED && !DONE.load(Ordering::SeqCst) { S_FALSE } else { S_OK }
}
