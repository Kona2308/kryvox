//! Downloads mit Fortschritt, Pause und Verlauf.
use crate::app::{App, T_DOWNLOADS, app, with_win};
use crate::dialogs::{self, Pick};
use crate::on;
use crate::util::{get_bool, get_str, get_val, w as wstr};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w as wide};

pub struct Download {
    pub id: u64,
    pub op: ICoreWebView2DownloadOperation,
    pub url: String,
    pub path: String,
    pub private: bool,
    pub state: &'static str,
    pub total: i64,
    pub got: i64,
    pub speed: f64,
    pub last: (Instant, i64),
}

pub fn starting(a: &Rc<App>, win: u64, private: bool, args: ICoreWebView2DownloadStartingEventArgs) {
    let (Ok(op), Ok(deferral)) = (unsafe { args.DownloadOperation() }, unsafe { args.GetDeferral() }) else {
        return;
    };
    // Keine Browser-Blase von WebView2, die eigene Liste zeigt den Fortschritt.
    let _ = unsafe { args.SetHandled(true) };
    let default = PathBuf::from(get_str(|p| unsafe { args.ResultFilePath(p) }));
    let (dir, ask) = {
        let s = a.settings.borrow();
        (s.download_dir.clone(), s.ask_download)
    };
    crate::web::post_ui_local(move || {
        let Some(a) = app() else { return };
        let name = default.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "download".into());
        let begin = move |path: Option<String>| {
            let Some(a) = app() else { return };
            match path {
                Some(p) => {
                    let _ = unsafe { args.SetResultFilePath(&wstr(&p)) };
                    track(&a, op, p, private);
                }
                None => {
                    let _ = unsafe { args.SetCancel(true) };
                }
            }
            let _ = unsafe { deferral.Complete() };
            send(&a);
            with_win(win, |_, w| w.emit(&json!({"ev":"downloadStarted"})));
        };
        if ask {
            let owner = a.win(win).map(|w| w.hwnd).unwrap_or_default();
            begin(dialogs::pick(owner, "Speichern unter", Pick::Save(&[("Alle Dateien", "*.*")], &name)));
        } else if dir.is_empty() {
            begin(Some(default.to_string_lossy().into_owned()));
        } else {
            // Freien Dateinamen im IO-Thread suchen, dann im UI-Thread weitermachen.
            let slot = hold(begin);
            a.io.query(move |_| free_name(Path::new(&dir), &name), move |p| release(slot, p));
        }
    });
}

type Begin = Box<dyn FnOnce(Option<String>)>;
thread_local! {
    static WAITING: std::cell::RefCell<std::collections::HashMap<u64, Begin>> = std::cell::RefCell::default();
}
fn hold(f: impl FnOnce(Option<String>) + 'static) -> u64 {
    let id = app().map(|a| a.id()).unwrap_or(0);
    WAITING.with(|w| w.borrow_mut().insert(id, Box::new(f)));
    id
}
fn release(id: u64, p: String) {
    let f = WAITING.with(|w| w.borrow_mut().remove(&id));
    if let Some(f) = f {
        f(Some(p));
    }
}

fn free_name(dir: &Path, name: &str) -> String {
    let _ = std::fs::create_dir_all(dir);
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut out = dir.join(name);
    let mut n = 1;
    while out.exists() {
        out = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    out.to_string_lossy().into_owned()
}

fn track(a: &Rc<App>, op: ICoreWebView2DownloadOperation, path: String, private: bool) {
    let id = a.id();
    let total = get_val::<i64>(|p| unsafe { op.TotalBytesToReceive(p) });
    let url = get_str(|p| unsafe { op.Uri(p) });
    on!(op, add_BytesReceivedChanged, BytesReceivedChangedEventHandler, move |op, _| {
        if let (Some(op), Some(a)) = (op, app()) {
            let got = get_val::<i64>(|p| unsafe { op.BytesReceived(p) });
            if let Some(d) = a.downloads.borrow_mut().iter_mut().find(|d| d.id == id) {
                d.got = got;
                let dt = d.last.0.elapsed().as_secs_f64();
                if dt > 0.7 {
                    d.speed = (got - d.last.1) as f64 / dt;
                    d.last = (Instant::now(), got);
                }
            }
            a.timer(T_DOWNLOADS, 200);
        }
    });
    on!(op, add_StateChanged, StateChangedEventHandler, move |_, _| {
        crate::io::post_ui(move || {
            if let Some(a) = app() {
                refresh(&a, id);
            }
        });
    });
    a.downloads.borrow_mut().push(Download {
        id,
        op,
        url,
        path,
        private,
        state: "läuft",
        total,
        got: 0,
        speed: 0.0,
        last: (Instant::now(), 0),
    });
    refresh(a, id);
}

fn refresh(a: &Rc<App>, id: u64) {
    let op = a.downloads.borrow().iter().find(|d| d.id == id).map(|d| d.op.clone());
    let Some(op) = op else { return };
    let st = get_val::<COREWEBVIEW2_DOWNLOAD_STATE>(|p| unsafe { op.State(p) });
    let resume = get_bool(|p| unsafe { op.CanResume(p) });
    let why = get_val::<COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON>(|p| unsafe { op.InterruptReason(p) });
    let state = match st {
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => "fertig",
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED if why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED => "pausiert",
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED if why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => "abgebrochen",
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED if resume => "unterbrochen",
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => "fehlgeschlagen",
        _ => "läuft",
    };
    let done = matches!(state, "fertig" | "abgebrochen" | "fehlgeschlagen");
    let finished = {
        let mut l = a.downloads.borrow_mut();
        let Some(i) = l.iter().position(|d| d.id == id) else { return };
        l[i].state = state;
        // Private Downloads bleiben nur bis zum Programmende in der Liste.
        (done && !l[i].private).then(|| l.remove(i))
    };
    if let Some(d) = finished {
        let size = if state == "fertig" { d.got.max(d.total) } else { d.got };
        a.io.run(move |s| s.add_download(&d.url, &d.path, size, state));
    }
    if state == "fertig" {
        a.emit_all(&json!({"ev":"sound","name":"download"}));
    }
    send(a);
}

pub fn send(a: &Rc<App>) {
    a.stop_timer(T_DOWNLOADS);
    a.io.query(|s| s.downloads(), |stored| {
        let Some(a) = app() else { return };
        let row = |d: &Download| json!({"id":d.id,"url":d.url,"path":d.path,"state":d.state,"total":d.total,"got":d.got,"speed":d.speed});
        let wins = a.wins.borrow().clone();
        for w in wins {
            let live: Vec<_> =
                a.downloads.borrow().iter().filter(|d| !d.private || w.private).map(row).collect();
            w.emit(&json!({"ev":"downloads","live":live,"stored":stored}));
        }
    });
}

pub fn op(a: &Rc<App>, id: u64, op: &str) {
    let d = a.downloads.borrow().iter().find(|d| d.id == id).map(|d| (d.op.clone(), d.path.clone()));
    let Some((o, path)) = d else { return };
    unsafe {
        let _ = match op {
            "pause" => o.Pause(),
            "resume" => o.Resume(),
            "cancel" => o.Cancel(),
            "show" => {
                show(path);
                Ok(())
            }
            _ => Ok(()),
        };
    }
    refresh(a, id);
}

pub fn stored_op(a: &Rc<App>, win: u64, id: i64, op: String) {
    if op == "forget" {
        a.io.run(move |s| s.delete_download(id));
        return send(a);
    }
    a.io.query(
        move |s| s.download_path(id).filter(|p| Path::new(p).exists()),
        move |p| match p {
            Some(p) if op == "open" => {
                let _ = unsafe { ShellExecuteW(None, wide!("open"), &wstr(&p), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
            }
            Some(p) => show(p),
            None => with_win(win, |_, w| w.toast("Die Datei wurde verschoben oder gelöscht.")),
        },
    );
}

fn show(path: String) {
    // Anführungszeichen sind in Windows-Pfaden nicht erlaubt, der Parameter ist damit eindeutig.
    let arg = wstr(&format!("/select,\"{path}\""));
    let _ = unsafe { ShellExecuteW(None, PCWSTR::null(), wide!("explorer.exe"), &arg, PCWSTR::null(), SW_SHOWNORMAL) };
}
