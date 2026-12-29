//! Hintergrund-Thread für alle Datei- und Datenbankzugriffe und die Rückgabe von
//! Ergebnissen an den UI-Thread.
use crate::store::Store;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_UI_TASK: u32 = WM_APP + 1;

type UiTask = Box<dyn FnOnce() + Send>;
type Job = Box<dyn FnOnce(&mut Store) + Send>;

static UI_QUEUE: Mutex<VecDeque<UiTask>> = Mutex::new(VecDeque::new());
static UI_HWND: AtomicIsize = AtomicIsize::new(0);

/// Legt fest, welches Fenster die Aufgaben entgegennimmt, und stößt Wartendes an.
pub fn set_dispatch(hwnd: HWND) {
    UI_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    wake();
}

fn wake() {
    let h = UI_HWND.load(Ordering::SeqCst);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_UI_TASK, WPARAM(0), LPARAM(0)) };
    }
}

/// Führt `f` später im UI-Thread aus. Von jedem Thread aus aufrufbar.
pub fn post_ui(f: impl FnOnce() + Send + 'static) {
    if let Ok(mut q) = UI_QUEUE.lock() {
        q.push_back(Box::new(f));
    }
    wake();
}

pub fn run_ui_tasks() {
    loop {
        let task = UI_QUEUE.lock().ok().and_then(|mut q| q.pop_front());
        match task {
            Some(t) => t(),
            None => break,
        }
    }
}

#[derive(Clone)]
pub struct Io {
    tx: Sender<Job>,
}

impl Io {
    pub fn start(dir: PathBuf) -> Io {
        let (tx, rx): (Sender<Job>, Receiver<Job>) = channel();
        let spawned = std::thread::Builder::new().name("kryvox-io".into()).spawn(move || {
            let mut store = Store::new(dir);
            while let Ok(job) = rx.recv() {
                job(&mut store);
            }
        });
        if let Err(e) = spawned {
            eprintln!("IO-Thread konnte nicht starten: {e}");
        }
        Io { tx }
    }

    pub fn run(&self, f: impl FnOnce(&mut Store) + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
    }

    /// Arbeitet im IO-Thread und liefert das Ergebnis im UI-Thread ab.
    pub fn query<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Store) -> T + Send + 'static,
        done: impl FnOnce(T) + Send + 'static,
    ) {
        self.run(move |s| {
            let r = f(s);
            post_ui(move || done(r));
        });
    }

    /// Wartet beim Beenden, bis alle Aufträge geschrieben sind.
    pub fn flush(&self, max: Duration) -> bool {
        let (tx, rx) = channel();
        self.run(move |_| {
            let _ = tx.send(());
        });
        rx.recv_timeout(max).is_ok()
    }
}

pub fn log(io: &Io, msg: impl Into<String>) {
    let m = msg.into();
    io.run(move |s| s.log(&m));
}
