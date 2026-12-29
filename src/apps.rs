//! Webseiten als Desktop-Apps: eigenes Fenster ohne Browserrahmen, eigenes Symbol, eigene Verknüpfungen.
//! Alle Fenster laufen im selben Programm und Profil. Anmeldungen gelten daher auch hier.
use crate::app::{App, Place, app, with_win};
use crate::io::{log, post_ui};
use crate::on;
use crate::util::{b64, get_bool, get_str, is_web, origin, read_stream, safe_name, take, unb64, w};
use crate::web::{self, Profile, Target, View};
use crate::window;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, UpdateWindow};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
    STREAM_SEEK_SET,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCreateMemStream, SHGetKnownFolderPath, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, Interface, PCWSTR, Result, w as wide};

const CLASS: PCWSTR = wide!("KryvoxApp");
const fn key(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid }
}
const RELAUNCH_COMMAND: PROPERTYKEY = key(2);
const RELAUNCH_ICON: PROPERTYKEY = key(3);
const RELAUNCH_NAME: PROPERTYKEY = key(4);
const APP_ID: PROPERTYKEY = key(5);

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AppDef {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Farbe der Titelleiste aus dem Manifest der Seite (`#rrggbb`).
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub place: Option<Place>,
    /// Angelegte Verknüpfungen; nur diese werden beim Entfernen gelöscht.
    #[serde(default)]
    pub links: Vec<String>,
}

pub struct AppWin {
    pub id: u64,
    pub def: String,
    pub hwnd: HWND,
    pub view: RefCell<Option<View>>,
    full: Cell<bool>,
    restore: Cell<Option<WINDOWPLACEMENT>>,
}

/// Ausgelesene Angaben einer Seite, bis der Dialog bestätigt ist.
pub struct Pending {
    win: u64,
    png: Vec<u8>,
    color: Option<String>,
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
/// Liest gespeicherte Apps; Einträge mit unerwarteten Werten fallen weg.
pub fn parse(v: Option<Value>) -> Vec<AppDef> {
    let list: Vec<Value> = v.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    list.into_iter()
        .filter_map(|v| serde_json::from_value::<AppDef>(v).ok())
        .filter(|d| valid_id(&d.id) && is_web(&d.url) && !d.name.is_empty())
        .collect()
}
fn dir(a: &App) -> PathBuf {
    a.dir.join("Daten").join("Apps")
}

pub fn register() {
    window::register_class(CLASS, proc);
}

fn save(a: &App) {
    let t = json!(*a.apps.borrow()).to_string();
    a.io.run(move |s| s.write_json("apps.json", &t));
}

/// Schickt die Liste mit Symbolen an die Oberfläche.
pub fn send(a: &Rc<App>) {
    let (list, d) = (a.apps.borrow().clone(), dir(a));
    a.io.query(
        move |_| {
            let l: Vec<Value> = list
                .iter()
                .map(|x| {
                    let png = std::fs::read(d.join(format!("{}.png", x.id))).ok().filter(|b| b.len() < 400_000);
                    json!({"id":x.id,"name":x.name,"url":x.url,"icon":png.map(|b| format!("data:image/png;base64,{}", b64(&b)))})
                })
                .collect();
            json!({"ev":"apps","apps":l})
        },
        |v| {
            if let Some(a) = app() {
                a.emit_all(&v);
            }
        },
    );
}

// ---- Angaben der Seite sammeln ----

/// Löst eine Adresse aus dem Manifest gegen dessen eigene Adresse auf.
fn join(base: &str, rel: &str) -> String {
    let o = origin(base);
    if rel.contains("://") {
        return rel.into();
    }
    if let Some(r) = rel.strip_prefix("//") {
        return format!("https://{r}");
    }
    if rel.starts_with('/') {
        return format!("{o}{rel}");
    }
    let path = base[o.len().min(base.len())..].split(['?', '#']).next().unwrap_or("");
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    for p in rel.split('/') {
        match p {
            "." => {}
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            p => parts.push(p),
        }
    }
    format!("{o}/{}", parts.join("/").trim_start_matches('/'))
}

fn hex(v: Option<&str>) -> Option<String> {
    v.filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())).map(String::from)
}

/// Fragt Manifest und Symbole der aktiven Seite ab und meldet sie der Oberfläche.
pub fn info(a: &Rc<App>, win: u64) {
    let Some(w0) = a.win(win) else { return };
    let Some(v) = w0.active_view() else { return };
    let url = get_str(|p| unsafe { v.wv.Source(p) });
    if !is_web(&url) || w0.private {
        return;
    }
    let title = get_str(|p| unsafe { v.wv.DocumentTitle(p) });
    let fav = w0.tab(w0.active.get(), |t| t.icon.clone()).flatten();
    let v2 = v.clone();
    let h = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, text| {
        let r: Value = serde_json::from_str(&text).unwrap_or_default();
        const JS: &str = "[...document.querySelectorAll('link[rel~=\"apple-touch-icon\"],link[rel~=\"icon\"]')].slice(0,20)\
            .map(l=>[l.href,parseInt(l.sizes[0]||(l.rel.includes('apple')?'180':'16'))||16])";
        v2.script(JS, move |l| {
            let links: Vec<(String, u32)> = serde_json::from_str(&l).unwrap_or_default();
            std::thread::spawn(move || collect(win, url, title, fav, r, links));
        });
        Ok(())
    }));
    let _ = unsafe { v.wv.CallDevToolsProtocolMethod(wide!("Page.getAppManifest"), wide!("{}"), &h) };
}

fn collect(win: u64, url: String, title: String, fav: Option<String>, r: Value, links: Vec<(String, u32)>) {
    let base = r["url"].as_str().unwrap_or("").to_string();
    let m: Value = r["data"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let mut icons: Vec<(String, u32)> = links;
    for i in m["icons"].as_array().into_iter().flatten().take(30) {
        let Some(src) = i["src"].as_str() else { continue };
        if i["purpose"].as_str().is_some_and(|p| !p.contains("any")) {
            continue;
        }
        let n = i["sizes"].as_str().and_then(|s| s.split(['x', ' ']).next()?.parse().ok()).unwrap_or(16);
        icons.push((join(&base, src), n));
    }
    // Am liebsten 256 Pixel, sonst das größte Bild.
    icons.retain(|(u, _)| u.starts_with("https://") && !u.split('?').next().unwrap_or("").ends_with(".svg"));
    icons.sort_by_key(|(_, n)| if *n >= 256 { n - 256 } else { 10_000 - n });
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let png = icons
        .iter()
        .take(5)
        .find_map(|(u, _)| scale(&crate::net::get(u, 4_000_000).ok()?, 256))
        .or_else(|| scale(&unb64(fav.as_deref()?.strip_prefix("data:image/png;base64,")?)?, 256))
        .unwrap_or_else(|| include_bytes!("../assets/png/klinge-256.png").to_vec());
    if com {
        unsafe { CoUninitialize() };
    }
    let start = m["start_url"].as_str().map(|s| join(&base, s)).filter(|s| is_web(s) && origin(s) == origin(&url));
    let name = m["name"].as_str().or(m["short_name"].as_str()).unwrap_or(&title).trim();
    let name: String = if name.is_empty() { origin(&url).replace("https://", "") } else { name.chars().take(60).collect() };
    let color = hex(m["theme_color"].as_str());
    post_ui(move || {
        with_win(win, |a, w| {
            let icon = format!("data:image/png;base64,{}", b64(&png));
            *a.app_pending.borrow_mut() = Some(Pending { win, png, color });
            w.emit(&json!({"ev":"appInfo","name":name,"url":start.unwrap_or(url),"icon":icon}));
        });
    });
}

/// Skaliert ein beliebiges Bild mit den Bordmitteln von Windows auf höchstens `n` Pixel und liefert PNG.
fn scale(data: &[u8], n: u32) -> Option<Vec<u8>> {
    let run = || -> Result<Vec<u8>> {
        unsafe {
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let s = f.CreateStream()?;
            s.InitializeFromMemory(data)?;
            let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let (mut best, mut size) = (None, 0);
            for i in 0..d.GetFrameCount()?.min(16) {
                let fr = d.GetFrame(i)?;
                let (mut x, mut y) = (0, 0);
                fr.GetSize(&mut x, &mut y)?;
                if x == y && x <= 4096 && x > size {
                    (best, size) = (Some(fr), x);
                }
            }
            let fr = best.ok_or_else(windows::core::Error::empty)?;
            let conv = f.CreateFormatConverter()?;
            conv.Initialize(&fr, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let n = n.min(size);
            let sc = f.CreateBitmapScaler()?;
            sc.Initialize(&conv, n, n, WICBitmapInterpolationModeFant)?;
            let out = SHCreateMemStream(None).ok_or_else(windows::core::Error::empty)?;
            let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            e.Initialize(&out, WICBitmapEncoderNoCache)?;
            let mut fe = None;
            e.CreateNewFrame(&mut fe, std::ptr::null_mut())?;
            let fe = fe.ok_or_else(windows::core::Error::empty)?;
            fe.Initialize(None)?;
            fe.SetSize(n, n)?;
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            fe.SetPixelFormat(&mut fmt)?;
            fe.WriteSource(&sc, std::ptr::null())?;
            fe.Commit()?;
            e.Commit()?;
            out.Seek(0, STREAM_SEEK_SET, None)?;
            Ok(read_stream(&out, 4_000_000))
        }
    };
    run().ok().filter(|b| !b.is_empty())
}

/// Baut eine .ico-Datei mit PNG-Einträgen in den üblichen Größen.
fn ico(png: &[u8]) -> Vec<u8> {
    let mut imgs: Vec<(u32, Vec<u8>)> = Vec::new();
    for n in [16, 24, 32, 48, 64, 128, 256] {
        if let Some(p) = scale(png, n) {
            // Breite steht im PNG-Kopf; kleine Vorlagen liefern nur ihre eigene Größe.
            let real = p.get(16..20).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes).unwrap_or(n);
            if !imgs.iter().any(|(m, _)| *m == real) {
                imgs.push((real, p));
            }
        }
    }
    let mut out = vec![0, 0, 1, 0, imgs.len() as u8, 0];
    let mut at = 6 + 16 * imgs.len() as u32;
    for (n, p) in &imgs {
        let side = if *n >= 256 { 0 } else { *n as u8 };
        out.extend([side, side, 0, 0, 1, 0, 32, 0]);
        out.extend((p.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += p.len() as u32;
    }
    for (_, p) in imgs {
        out.extend(p);
    }
    out
}

// ---- Anlegen und Entfernen ----

/// Startbefehl einer App ohne Programmpfad.
fn params(a: &App, id: &str) -> String {
    let std = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Kryvox"));
    if std.as_ref() == Some(&a.dir) { format!("--app={id}") } else { format!("--app={id} \"--datenordner={}\"", a.dir.display()) }
}

pub fn install(a: &Rc<App>, win: u64, name: String, url: String, desktop: bool, start: bool) {
    let name: String = name.trim().chars().take(60).collect();
    let Some(p) = a.app_pending.borrow_mut().take().filter(|p| p.win == win) else { return };
    if name.is_empty() || !is_web(&url) || url.len() > 2000 {
        return;
    }
    let id: String = Sha256::digest(url.as_bytes()).iter().take(6).map(|b| format!("{b:02x}")).collect();
    let d = dir(a);
    let args = params(a, &id);
    let old = a.apps.borrow().iter().find(|x| x.id == id).cloned();
    let (i2, n2) = (id.clone(), name.clone());
    std::thread::spawn(move || {
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let run = || -> std::result::Result<Vec<String>, String> {
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            let file = d.join(format!("{i2}.ico"));
            std::fs::write(&file, ico(&p.png)).map_err(|e| e.to_string())?;
            std::fs::write(d.join(format!("{i2}.png")), scale(&p.png, 64).unwrap_or(p.png)).map_err(|e| e.to_string())?;
            let mut links: Vec<String> = old.map(|o| o.links).unwrap_or_default();
            for (on, folder) in [(desktop, &FOLDERID_Desktop), (start, &FOLDERID_Programs)] {
                if on {
                    let l = link(folder, &n2, &i2, &args, &file).map_err(|e| e.message())?;
                    if !links.contains(&l) {
                        links.push(l);
                    }
                }
            }
            Ok(links)
        };
        let r = run();
        if com {
            unsafe { CoUninitialize() };
        }
        post_ui(move || {
            let Some(a) = app() else { return };
            match r {
                Ok(links) => {
                    {
                        let mut l = a.apps.borrow_mut();
                        let place = l.iter().find(|x| x.id == id).and_then(|x| x.place);
                        l.retain(|x| x.id != id);
                        l.push(AppDef { id: id.clone(), name, url, color: p.color, place, links });
                    }
                    save(&a);
                    send(&a);
                    open(&a, &id);
                }
                Err(e) => with_win(win, |_, w| w.toast(&format!("App konnte nicht gespeichert werden: {e}"))),
            }
        });
    });
}

fn link(folder: &GUID, name: &str, id: &str, args: &str, icon: &Path) -> Result<String> {
    let exe = std::env::current_exe().map_err(|_| windows::core::Error::from_thread())?;
    unsafe {
        let base = take(SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None)?);
        let path = PathBuf::from(base).join(format!("{}.lnk", safe_name(name)));
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&w(&exe.to_string_lossy()))?;
        l.SetArguments(&w(args))?;
        l.SetDescription(&w(&format!("{name} mit Kryvox öffnen")))?;
        l.SetIconLocation(&w(&icon.to_string_lossy()), 0)?;
        let s: IPropertyStore = l.cast()?;
        s.SetValue(&APP_ID, &PROPVARIANT::from(format!("Kryvox.App.{id}").as_str()))?;
        s.Commit()?;
        l.cast::<IPersistFile>()?.Save(&w(&path.to_string_lossy()), true)?;
        Ok(path.to_string_lossy().into_owned())
    }
}

/// Entfernt App, Symbol und die von Kryvox angelegten Verknüpfungen. Websitedaten bleiben.
pub fn remove(a: &Rc<App>, id: &str) {
    let def = {
        let mut l = a.apps.borrow_mut();
        l.iter().position(|x| x.id == id).map(|i| l.remove(i))
    };
    let Some(def) = def else { return };
    let open = a.app_wins.borrow().iter().find(|x| x.def == id).map(|x| x.hwnd);
    if let Some(h) = open {
        let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    let d = dir(a);
    a.io.run(move |_| {
        for l in def.links.iter().filter(|l| l.to_lowercase().ends_with(".lnk")) {
            let _ = std::fs::remove_file(l);
        }
        for e in ["ico", "png"] {
            let _ = std::fs::remove_file(d.join(format!("{}.{e}", def.id)));
        }
    });
    save(a);
    send(a);
}

// ---- Fenster ----

fn rgb(c: Option<&str>) -> Option<(u8, u8, u8)> {
    let c = c?;
    let n = |i: usize| u8::from_str_radix(c.get(i..i + 2)?, 16).ok();
    Some((n(1)?, n(3)?, n(5)?))
}

/// Öffnet eine App oder holt ihr Fenster nach vorn. `false`, wenn es sie nicht mehr gibt.
pub fn open(a: &Rc<App>, id: &str) -> bool {
    let Some(def) = a.apps.borrow().iter().find(|x| x.id == id).cloned() else { return false };
    let have = a.app_wins.borrow().iter().find(|x| x.def == id).map(|x| x.hwnd);
    if let Some(h) = have {
        window::raise(h);
        return true;
    }
    let p = def.place.filter(window::on_screen);
    let k = (unsafe { GetDpiForSystem() }.max(96)) as i32;
    let (x, y, cx, cy) = p.map_or((CW_USEDEFAULT, CW_USEDEFAULT, 1180 * k / 96, 780 * k / 96), |p| (p.x, p.y, p.w, p.h));
    let hwnd = unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, &w(&def.name), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, cx, cy, None, None, None, None)
    };
    let Ok(hwnd) = hwnd else {
        log(&a.io, "App-Fenster konnte nicht erstellt werden.");
        return true;
    };
    let color = rgb(def.color.as_deref());
    window::style_frame(hwnd, color);
    let file = dir(a).join(format!("{id}.ico"));
    dress(a, hwnd, &def, &file);
    let win = Rc::new(AppWin {
        id: a.id(),
        def: id.into(),
        hwnd,
        view: RefCell::default(),
        full: Cell::new(false),
        restore: Cell::new(None),
    });
    a.app_wins.borrow_mut().push(win.clone());
    unsafe {
        let _ = ShowWindow(hwnd, if p.is_some_and(|p| p.max) { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
    web::create(a, hwnd, Profile::Normal, move |r| {
        let Some(a) = app() else { return };
        let alive = a.app_wins.borrow().iter().any(|x| x.id == win.id);
        match r {
            Ok(v) if alive => {
                web::setup(&a, &v, Target::App { id: win.id }, false);
                *win.view.borrow_mut() = Some(v.clone());
                fit(&win);
                v.navigate(&def.url);
                let _ = unsafe { v.ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
            }
            Ok(v) => v.close(),
            Err(e) => {
                notice(win.hwnd, &format!("Die App konnte nicht gestartet werden: {e}"));
                let _ = unsafe { DestroyWindow(win.hwnd) };
            }
        }
    });
    true
}

/// Eigene Taskleistengruppe, eigenes Symbol und der passende Befehl fürs Anheften.
fn dress(a: &App, h: HWND, def: &AppDef, icon: &Path) {
    let run = || -> Result<()> {
        unsafe {
            let s: IPropertyStore = SHGetPropertyStoreForWindow(h)?;
            let exe = std::env::current_exe().unwrap_or_default();
            s.SetValue(&APP_ID, &PROPVARIANT::from(format!("Kryvox.App.{}", def.id).as_str()))?;
            s.SetValue(&RELAUNCH_COMMAND, &PROPVARIANT::from(format!("\"{}\" {}", exe.display(), params(a, &def.id)).as_str()))?;
            s.SetValue(&RELAUNCH_NAME, &PROPVARIANT::from(def.name.as_str()))?;
            s.SetValue(&RELAUNCH_ICON, &PROPVARIANT::from(format!("{},0", icon.display()).as_str()))?;
            for (kind, m) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
                let n = GetSystemMetrics(m);
                let i = LoadImageW(None, &w(&icon.to_string_lossy()), IMAGE_ICON, n, n, LR_LOADFROMFILE)?;
                SendMessageW(h, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(i.0 as isize)));
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        log(&a.io, format!("Symbol der App: {e}"));
    }
}

fn fit(x: &AppWin) {
    let mut r = RECT::default();
    let v = x.view.borrow().clone();
    if let Some(v) = v
        && unsafe { GetClientRect(x.hwnd, &mut r) }.is_ok()
        && r.right > 0
    {
        let _ = unsafe { v.ctl.SetBounds(r) };
    }
}

fn find(a: &App, id: u64) -> Option<Rc<AppWin>> {
    a.app_wins.borrow().iter().find(|x| x.id == id).cloned()
}

fn set_full(x: &Rc<AppWin>, on: bool) {
    if x.full.replace(on) == on {
        return;
    }
    let bits = WS_OVERLAPPEDWINDOW.0 as isize;
    unsafe {
        let style = GetWindowLongPtrW(x.hwnd, GWL_STYLE);
        if on {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(x.hwnd, &mut p).is_ok() {
                x.restore.set(Some(p));
            }
            let m = window::monitor_rect(x.hwnd);
            SetWindowLongPtrW(x.hwnd, GWL_STYLE, style & !bits);
            let _ = SetWindowPos(x.hwnd, Some(HWND_TOP), m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_FRAMECHANGED);
        } else {
            SetWindowLongPtrW(x.hwnd, GWL_STYLE, style | bits);
            if let Some(p) = x.restore.take() {
                let _ = SetWindowPlacement(x.hwnd, &p);
            }
            let _ = SetWindowPos(x.hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        }
    }
    fit(x);
}

/// Ereignisse, die nur App-Fenster brauchen.
pub fn setup(v: &View, id: u64) {
    // Ohne eigene Leiste übernehmen hier die eingebauten Kürzel für Suche, Zoom und Neuladen.
    if let Ok(s) = unsafe { v.wv.Settings() }.and_then(|s| s.cast::<ICoreWebView2Settings3>()) {
        let _ = unsafe { s.SetAreBrowserAcceleratorKeysEnabled(true) };
    }
    on!(v.wv, add_DocumentTitleChanged, DocumentTitleChangedEventHandler, move |wv, _| {
        if let (Some(wv), Some(a)) = (wv, app())
            && let Some(x) = find(&a, id)
        {
            let t = get_str(|p| unsafe { wv.DocumentTitle(p) });
            let src = get_str(|p| unsafe { wv.Source(p) });
            let def = a.apps.borrow().iter().find(|d| d.id == x.def).cloned();
            // Außerhalb der App steht die echte Adresse vorn, etwa bei Anmeldungen.
            let home = def.is_some_and(|d| origin(&d.url) == origin(&src));
            let _ = unsafe { SetWindowTextW(x.hwnd, &w(&if home { t } else { format!("{} – {t}", origin(&src)) })) };
        }
    });
    on!(v.wv, add_ContainsFullScreenElementChanged, ContainsFullScreenElementChangedEventHandler, move |wv, _| {
        if let Some(wv) = wv {
            let on = get_bool(|p| unsafe { wv.ContainsFullScreenElement(p) });
            post_ui(move || {
                if let Some(x) = app().and_then(|a| find(&a, id)) {
                    set_full(&x, on);
                }
            });
        }
    });
    on!(v.wv, add_WindowCloseRequested, WindowCloseRequestedEventHandler, move |_, _| {
        post_ui(move || close(id));
    });
}

pub fn close(id: u64) {
    if let Some(x) = app().and_then(|a| find(&a, id)) {
        let _ = unsafe { PostMessageW(Some(x.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

pub fn reload(id: u64) {
    if let Some(v) = app().and_then(|a| find(&a, id)).and_then(|x| x.view.borrow().clone()) {
        let _ = unsafe { v.wv.Reload() };
    }
}

pub fn shortcut(id: u64, name: &str) {
    let Some(x) = app().and_then(|a| find(&a, id)) else { return };
    match name {
        "closeTab" => close(id),
        "fullscreen" => set_full(&x, !x.full.get()),
        _ => {}
    }
}

/// Fenster, zu dem Rückfragen einer App oder eines Pop-ups gehören.
pub fn owner(a: &App, id: u64) -> Option<HWND> {
    find(a, id).map(|x| x.hwnd)
}

pub fn notice(h: HWND, text: &str) {
    unsafe { MessageBoxW(Some(h), &w(text), wide!("Kryvox"), MB_ICONINFORMATION) };
}
pub fn ask(h: HWND, text: &str) -> bool {
    unsafe { MessageBoxW(Some(h), &w(text), wide!("Kryvox"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = app().and_then(|a| a.app_wins.borrow().iter().find(|x| x.hwnd == h).cloned());
    unsafe {
        if m == WM_ERASEBKGND {
            return window::erase(h, wp);
        }
        let (Some(x), Some(a)) = (x, app()) else { return DefWindowProcW(h, m, wp, lp) };
        match m {
            WM_SIZE => {
                let v = x.view.borrow().clone();
                if let Some(v) = v {
                    v.show(wp.0 != SIZE_MINIMIZED as usize);
                }
                fit(&x);
                LRESULT(0)
            }
            WM_MOVE => {
                if let Some(v) = x.view.borrow().clone() {
                    let _ = v.ctl.NotifyParentWindowPositionChanged();
                }
                LRESULT(0)
            }
            WM_SETFOCUS => {
                if let Some(v) = x.view.borrow().clone() {
                    let _ = v.ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = windows::Win32::Foundation::POINT { x: 320, y: 240 };
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                LRESULT(0)
            }
            WM_CLOSE => {
                set_full(&x, false);
                if let Some(d) = a.apps.borrow_mut().iter_mut().find(|d| d.id == x.def) {
                    d.place = window::normal_place(h);
                }
                save(&a);
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                a.app_wins.borrow_mut().retain(|y| y.id != x.id);
                window::close_popups_of(&a, x.id);
                let v = x.view.borrow_mut().take();
                if let Some(v) = v {
                    v.close();
                }
                a.quit_if_empty();
                LRESULT(0)
            }
            WM_SYSCOLORCHANGE => {
                let _ = InvalidateRect(Some(h), None, true);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

// ---- Teilen über Windows ----

/// Öffnet das Teilen-Fenster von Windows mit Titel und Adresse.
pub fn share(h: HWND, title: &str, url: &str) -> Result<()> {
    use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
    use windows::Foundation::{TypedEventHandler, Uri};
    use windows::Win32::UI::Shell::IDataTransferManagerInterop;
    use windows::core::HSTRING;
    let (t, u) = (HSTRING::from(if title.is_empty() { url } else { title }), Uri::CreateUri(&HSTRING::from(url))?);
    let i: IDataTransferManagerInterop = windows::core::factory::<DataTransferManager, _>()?;
    let m: DataTransferManager = unsafe { i.GetForWindow(h)? };
    let slot = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    let s2 = slot.clone();
    let f = TypedEventHandler::new(move |m: windows::core::Ref<DataTransferManager>, e: windows::core::Ref<DataRequestedEventArgs>| {
        if let Some(e) = e.as_ref() {
            let d = e.Request()?.Data()?;
            d.Properties()?.SetTitle(&t)?;
            d.SetWebLink(&u)?;
        }
        // Nur einmal antworten, sonst sammeln sich Handler mit alten Adressen.
        if let Some(m) = m.as_ref() {
            let _ = m.RemoveDataRequested(s2.load(std::sync::atomic::Ordering::SeqCst));
        }
        Ok(())
    });
    slot.store(m.DataRequested(&f)?, std::sync::atomic::Ordering::SeqCst);
    unsafe { i.ShowShareUIForWindow(h) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        let b = "https://a.de/x/y/manifest.json?v=1";
        assert_eq!(join(b, "icon.png"), "https://a.de/x/y/icon.png");
        assert_eq!(join(b, "./../i.png"), "https://a.de/x/i.png");
        assert_eq!(join(b, "../../../i.png"), "https://a.de/i.png");
        assert_eq!(join(b, "/i.png"), "https://a.de/i.png");
        assert_eq!(join(b, "//b.de/i.png"), "https://b.de/i.png");
        assert_eq!(join(b, "https://c.de/i"), "https://c.de/i");
    }
    #[test]
    fn foreign_entries() {
        let l = parse(Some(json!([{"id":"../../x","name":"a","url":"https://a.de/"},{"id":"0123456789ab","name":"b","url":"file:///c"},
            {"id":"0123456789ab","name":"c","url":"https://a.de/"},7])));
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].name, "c");
    }
}
