//! Verbindet Messwerte mit Tabs: Die Laufzeit sagt, welcher Prozess welche Seite rendert.
use crate::app::{App, app};
use crate::io::post_ui;
use crate::monitor::Monitor;
use crate::util::{get_bool, get_val};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use webview2_com::GetProcessExtendedInfosCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Interface;

pub struct Job {
    pids: Vec<(u32, &'static str)>,
    /// Prozess → Einträge (`tab:1:7` usw.), deren Seiten er rendert.
    owners: HashMap<u32, Vec<String>>,
}

pub fn start() -> Sender<Job> {
    let (tx, rx) = channel::<Job>();
    let _ = std::thread::Builder::new().name("kryvox-messen".into()).spawn(move || {
        let mut mon = Monitor::default();
        while let Ok(j) = rx.recv() {
            let pids: Vec<u32> = j.pids.iter().map(|p| p.0).collect();
            let s = mon.sample(&pids);
            let (mut cpu, mut mem) = (0.0, 0u64);
            let mut kinds: HashMap<&str, (f64, u64)> = HashMap::new();
            for (pid, kind) in &j.pids {
                if let Some(p) = s.procs.get(pid) {
                    cpu += p.cpu;
                    mem += p.mem;
                    let k = kinds.entry(kind).or_default();
                    k.0 += p.cpu;
                    k.1 += p.mem;
                }
            }
            // Mehrere Prozesse pro Tab werden addiert, geteilte Prozesse gekennzeichnet.
            let mut rows: HashMap<&String, (f64, u64, bool)> = HashMap::new();
            for (pid, keys) in &j.owners {
                let Some(p) = s.procs.get(pid) else { continue };
                for k in keys {
                    let r = rows.entry(k).or_default();
                    r.0 += p.cpu;
                    r.1 += p.mem;
                    r.2 |= keys.len() > 1;
                }
            }
            let rows: Vec<Value> =
                rows.iter().map(|(k, r)| json!({"key":k,"cpu":r.0,"mem":r.1,"shared":r.2})).collect();
            let parts: Vec<Value> =
                kinds.iter().map(|(k, v)| json!({"kind":k,"cpu":v.0,"mem":v.1})).collect();
            let ev = json!({"ev":"metrics","sysCpu":s.sys_cpu,"ramTotal":s.ram_total,"ramUsed":s.ram_used,
                "cpu":cpu,"mem":mem,"rows":rows,"parts":parts,"procs":j.pids.len()});
            post_ui(move || {
                if let Some(a) = app() {
                    a.mark("messung");
                    if a.metrics.get() {
                        a.emit_all(&ev);
                    }
                    a.enforce_ram(mem);
                }
            });
        }
    });
    tx
}

pub fn tick(a: &Rc<App>) {
    let env = a.env.borrow().clone();
    let Some(env) = env.and_then(|e| e.cast::<ICoreWebView2Environment13>().ok()) else { return };
    // Kennung des Haupt-Frames jeder Ansicht → Eintrag in der Liste.
    let mut views: Vec<(String, crate::web::View)> = Vec::new();
    for w in a.wins.borrow().iter() {
        for t in w.tabs.borrow().iter() {
            views.extend(t.view.clone().map(|v| (format!("tab:{}:{}", w.id, t.id), v)));
        }
        for p in w.panels.borrow().iter() {
            views.extend(p.view.clone().map(|v| (format!("panel:{}:{}", w.id, p.id), v)));
        }
    }
    for x in a.app_wins.borrow().iter() {
        views.extend(x.view.borrow().clone().map(|v| (format!("app:0:{}", x.def), v)));
    }
    let mut frames: HashMap<u32, String> = HashMap::new();
    for (k, v) in views {
        if let Ok(v) = v.wv.cast::<ICoreWebView2_20>() {
            frames.insert(get_val(|p| unsafe { v.FrameId(p) }), k);
        }
    }
    let tx = a.mon.clone();
    let h = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |hr, list| {
        let Some(list) = list.filter(|_| hr.is_ok()) else { return Ok(()) };
        let mut pids = vec![(std::process::id(), "app")];
        let mut owners: HashMap<u32, Vec<String>> = HashMap::new();
        for i in 0..get_val::<u32>(|p| unsafe { list.Count(p) }) {
            let Ok(x) = (unsafe { list.GetValueAtIndex(i) }) else { continue };
            let Ok(info) = (unsafe { x.ProcessInfo() }) else { continue };
            let pid = get_val::<i32>(|p| unsafe { info.ProcessId(p) }) as u32;
            let kind = match get_val::<COREWEBVIEW2_PROCESS_KIND>(|p| unsafe { info.Kind(p) }) {
                COREWEBVIEW2_PROCESS_KIND_BROWSER => "browser",
                COREWEBVIEW2_PROCESS_KIND_GPU => "gpu",
                COREWEBVIEW2_PROCESS_KIND_RENDERER => "renderer",
                _ => "utility",
            };
            pids.push((pid, kind));
            if let Ok(f) = unsafe { x.AssociatedFrameInfos() } {
                let keys: HashSet<String> = roots(&f).iter().filter_map(|r| frames.get(r).cloned()).collect();
                if !keys.is_empty() {
                    owners.insert(pid, keys.into_iter().collect());
                }
            }
        }
        let _ = tx.send(Job { pids, owners });
        Ok(())
    }));
    let _ = unsafe { env.GetProcessExtendedInfos(&h) };
}

/// Kennungen der Haupt-Frames, zu denen die Frames eines Prozesses gehören.
fn roots(list: &ICoreWebView2FrameInfoCollection) -> HashSet<u32> {
    let mut out = HashSet::new();
    let Ok(it) = (unsafe { list.GetIterator() }) else { return out };
    while get_bool(|p| unsafe { it.HasCurrent(p) }) {
        if let Ok(f) = unsafe { it.GetCurrent() } {
            let mut cur = f.cast::<ICoreWebView2FrameInfo2>().ok();
            for _ in 0..32 {
                let Some(c) = cur else { break };
                match unsafe { c.ParentFrameInfo() } {
                    Ok(p) => cur = p.cast().ok(),
                    Err(_) => {
                        out.insert(get_val(|p| unsafe { c.FrameId(p) }));
                        break;
                    }
                }
            }
        }
        if !get_bool(|p| unsafe { it.MoveNext(p) }) {
            break;
        }
    }
    out
}
