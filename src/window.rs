//! Win32-Fenster: rahmenloses Hauptfenster, Pop-up-Fenster, Layout und Vollbild.
use crate::app::{App, Place, Popup, Win, app};
use crate::cmd::Layout;
use crate::io::{log, post_ui};
use crate::util::w;
use crate::web::{self, Adopt, Profile, Target};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::rc::Rc;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w as wide};

const CLASS: PCWSTR = wide!("KryvoxFenster");
const HOST: PCWSTR = wide!("KryvoxBereich");
const POPUP: PCWSTR = wide!("KryvoxPopup");

pub type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

pub fn register() {
    register_class(CLASS, main_proc);
    register_class(HOST, host_proc);
    register_class(POPUP, popup_proc);
}

pub fn register_class(name: PCWSTR, proc: Proc) {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default().into();
        let icon = LoadIconW(Some(inst), PCWSTR(std::ptr::without_provenance::<u16>(1))).unwrap_or_default();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: inst,
            hIcon: icon,
            hCursor: cursor,
            lpszClassName: name,
            ..Default::default()
        });
    }
}

fn child(parent: HWND) -> HWND {
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            HOST,
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            None,
            None,
        )
        .unwrap_or_default()
    }
}

pub fn create(a: &Rc<App>, private: bool, place: Option<Place>) -> Option<Rc<Win>> {
    let place = place.filter(on_screen);
    let (x, y, cx, cy) = match place {
        Some(p) => (p.x, p.y, p.w, p.h),
        None => {
            let mut r = RECT::default();
            let mut s = 1.0f64;
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some((&mut r as *mut RECT).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                );
                let dc = GetDC(None);
                s = s.max(f64::from(GetDeviceCaps(Some(dc), LOGPIXELSX)) / 96.0);
                ReleaseDC(None, dc);
            }
            let (rw, rh) = (r.right - r.left, r.bottom - r.top);
            let cx = ((1360.0 * s) as i32).min(rw * 92 / 100);
            let cy = ((860.0 * s) as i32).min(rh * 92 / 100);
            let off = if private { 36 } else { 0 };
            (r.left + (rw - cx) / 2 + off, r.top + (rh - cy) / 2 + off, cx, cy)
        }
    };
    let title = if private { wide!("Privat – Kryvox") } else { wide!("Kryvox") };
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            title,
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            cx,
            cy,
            None,
            None,
            None,
            None,
        )
    };
    let hwnd = match hwnd {
        Ok(h) => h,
        Err(e) => {
            log(&a.io, format!("Fenster konnte nicht erstellt werden: {e}"));
            return None;
        }
    };
    let content_host = child(hwnd);
    let ui_host = child(hwnd);
    let win = Rc::new(Win {
        id: a.id(),
        hwnd,
        content_host,
        ui_host,
        private,
        ui: RefCell::default(),
        ui_ready: Cell::new(false),
        tabs: RefCell::default(),
        active: Cell::new(0),
        closed: RefCell::default(),
        layout: RefCell::new(Layout::default()),
        region_key: RefCell::default(),
        panels: RefCell::default(),
        panel: RefCell::default(),
        fullscreen: Cell::new(false),
        fs_by_page: Cell::new(false),
        restore: Cell::new(None),
        minimized: Cell::new(false),
        dirty: Cell::new(false),
        capture: Cell::new(false),
        find: RefCell::default(),
        shot: RefCell::default(),
    });
    a.wins.borrow_mut().push(win.clone());
    unsafe {
        let _ = SetWindowPos(ui_host, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
        );
        repaint(&win);
        let max = place.is_some_and(|p| p.max);
        let _ = ShowWindow(hwnd, if max { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        let _ = UpdateWindow(hwnd);
    }
    layout(&win);
    a.mark("fenster_sichtbar");
    Some(win)
}

pub fn on_screen(p: &Place) -> bool {
    if p.w < 300 || p.h < 200 {
        return false;
    }
    let r = RECT { left: p.x + 40, top: p.y, right: p.x + p.w - 40, bottom: p.y + 40 };
    !unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_invalid()
}

pub fn is_max(w: &Win) -> bool {
    unsafe { IsZoomed(w.hwnd) }.as_bool()
}

pub fn placement(w: &Win) -> Option<Place> {
    if let Some(p) = w.restore.get() {
        return Some(p);
    }
    normal_place(w.hwnd)
}

pub fn monitor_rect(h: HWND) -> RECT {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) };
    mi.rcMonitor
}

/// Lage im nicht maximierten Zustand, in Bildschirmkoordinaten.
pub fn normal_place(h: HWND) -> Option<Place> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
    let r = p.rcNormalPosition;
    // rcNormalPosition zählt ab dem Arbeitsbereich; bei oben oder links liegender Taskleiste verschoben.
    let (mut dx, mut dy) = (0, 0);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            dx = mi.rcWork.left - mi.rcMonitor.left;
            dy = mi.rcWork.top - mi.rcMonitor.top;
        }
    }
    let max = unsafe { IsZoomed(h) }.as_bool() || p.flags.contains(WPF_RESTORETOMAXIMIZED);
    Some(Place { x: r.left + dx, y: r.top + dy, w: r.right - r.left, h: r.bottom - r.top, max })
}

fn boot_color() -> COLORREF {
    let (r, g, b) = app().map(|a| a.settings.borrow().boot_rgb()).unwrap_or((13, 16, 22));
    COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16)
}

/// Passt Rahmenfarbe und Hintergrund an die Gestaltung an.
pub fn repaint(w: &Win) {
    style_frame(w.hwnd, None);
    let _ = unsafe { InvalidateRect(Some(w.hwnd), None, true) };
}

pub fn style_frame(h: HWND, own: Option<(u8, u8, u8)>) {
    let c = own.map_or_else(boot_color, |(r, g, b)| COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16));
    let lum = (c.0 & 255) * 3 + (c.0 >> 8 & 255) * 6 + (c.0 >> 16 & 255);
    let dark: i32 = (lum < 1280).into();
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&dark as *const i32).cast(), 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, (&c as *const COLORREF).cast(), 4);
    }
}

pub fn set_title(w: &Win, page: &str) {
    let mut t = String::from(if w.private { "Privat – Kryvox" } else { "Kryvox" });
    if !page.is_empty() {
        t = format!("{page} – {t}");
    }
    let _ = unsafe { SetWindowTextW(w.hwnd, &crate::util::w(&t)) };
}

/// Ordnet alle Ansichten an. Die Oberfläche liegt immer oben und bekommt per Region ein
/// Loch, durch das die Webseite sichtbar und bedienbar ist.
pub fn layout(w: &Rc<Win>) {
    let mut r = RECT::default();
    if unsafe { GetClientRect(w.hwnd, &mut r) }.is_err() || r.right <= 0 || r.bottom <= 0 {
        return;
    }
    let (cw, ch) = (r.right, r.bottom);
    let l = w.layout.borrow().clone();
    let full = w.fullscreen.get();
    let c = if full { [0; 4] } else { l.content };
    let page = RECT {
        left: c[0].clamp(0, cw),
        top: c[1].clamp(0, ch),
        right: (cw - c[2]).clamp(0, cw),
        bottom: (ch - c[3]).clamp(0, ch),
    };
    let panel = l.panel.as_ref().filter(|_| !full).map(|p| {
        let left = if p.right { cw - p.off - p.width } else { p.off };
        RECT { left, top: p.top, right: left + p.width, bottom: ch - p.bottom }
    });
    unsafe {
        for h in [w.content_host, w.ui_host] {
            let _ = SetWindowPos(h, None, 0, 0, cw, ch, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    for t in views(w) {
        let _ = unsafe { t.ctl.SetBounds(page) };
    }
    let open = w.panel.borrow().clone();
    let pv = w.panels.borrow().iter().find(|p| Some(&p.id) == open.as_ref()).and_then(|p| p.view.clone());
    if let (Some(v), Some(p)) = (&pv, panel) {
        let _ = unsafe { v.ctl.SetBounds(p) };
    }
    let ui = w.ui.borrow().clone();
    if let Some(u) = &ui {
        let _ = unsafe { u.ctl.SetBounds(r) };
    }

    let web = w.active_view().is_some();
    let ready = w.ui_ready.get();
    let grip = if full || is_max(w) { 0 } else { grip(w.hwnd) };
    let key = format!("{cw},{ch},{page:?},{panel:?},{:?},{},{},{web},{full},{ready},{grip},{}", l.overlays, l.radius, l.modal, pv.is_some());
    if *w.region_key.borrow() == key {
        return;
    }
    *w.region_key.borrow_mut() = key;
    unsafe {
        let rgn = CreateRectRgn(0, grip, cw, ch);
        let cut = |q: &RECT, r: i32, mode: RGN_COMBINE_MODE| {
            let r = r.clamp(0, 200) * 2;
            let x = if r > 0 {
                CreateRoundRectRgn(q.left, q.top, q.right + 1, q.bottom + 1, r, r)
            } else {
                CreateRectRgn(q.left, q.top, q.right, q.bottom)
            };
            CombineRgn(Some(rgn), Some(rgn), Some(x), mode);
            let _ = DeleteObject(x.into());
        };
        if !l.modal {
            if web {
                cut(&page, if full { 0 } else { l.radius }, RGN_DIFF);
            }
            if let (Some(p), true) = (panel, pv.is_some()) {
                cut(&p, l.radius, RGN_DIFF);
            }
            for o in l.overlays.iter().take(24) {
                cut(&RECT { left: o[0], top: o[1], right: o[0] + o[2], bottom: o[1] + o[3] }, o[4], RGN_OR);
            }
        }
        // Windows übernimmt die Region; bei Erfolg nicht selbst löschen.
        if SetWindowRgn(w.ui_host, Some(rgn), true) == 0 {
            let _ = DeleteObject(rgn.into());
        }
    }
}

fn views(w: &Win) -> Vec<web::View> {
    w.tabs.borrow().iter().filter_map(|t| t.view.clone()).collect()
}

fn grip(h: HWND) -> i32 {
    (unsafe { GetDpiForWindow(h) }.max(96) as i32) * 5 / 96
}

pub fn set_fullscreen(w: &Rc<Win>, on: bool) {
    if w.fullscreen.get() == on {
        return;
    }
    if on {
        w.restore.set(placement(w));
    }
    w.fullscreen.set(on);
    unsafe {
        let style = GetWindowLongPtrW(w.hwnd, GWL_STYLE);
        let bits = WS_OVERLAPPEDWINDOW.0 as isize;
        if on {
            let m = monitor_rect(w.hwnd);
            SetWindowLongPtrW(w.hwnd, GWL_STYLE, style & !bits);
            let _ = SetWindowPos(
                w.hwnd,
                Some(HWND_TOP),
                m.left,
                m.top,
                m.right - m.left,
                m.bottom - m.top,
                SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            );
        } else {
            SetWindowLongPtrW(w.hwnd, GWL_STYLE, style | bits);
            if let Some(p) = w.restore.take() {
                let _ = ShowWindow(w.hwnd, SW_SHOWNORMAL);
                let _ = SetWindowPos(w.hwnd, None, p.x, p.y, p.w, p.h, SWP_NOZORDER | SWP_FRAMECHANGED);
                if p.max {
                    let _ = ShowWindow(w.hwnd, SW_SHOWMAXIMIZED);
                }
            }
        }
    }
    layout(w);
    if let Some(a) = app() {
        a.changed(w);
    }
    if on && !w.fs_by_page.get() {
        w.emit(&json!({"ev":"toast","text":"Vollbild – F11 beendet den Modus."}));
    }
}

pub fn op(w: &Rc<Win>, op: &str) {
    unsafe {
        match op {
            "min" => {
                let _ = ShowWindow(w.hwnd, SW_MINIMIZE);
            }
            "max" => {
                let _ = ShowWindow(w.hwnd, if is_max(w) { SW_RESTORE } else { SW_MAXIMIZE });
            }
            "close" => close(w),
            _ => {}
        }
    }
}

pub fn close(w: &Rc<Win>) {
    let _ = unsafe { PostMessageW(Some(w.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn to_front(w: &Win) {
    raise(w.hwnd);
}

pub fn raise(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// Setzt das Symbol in Taskleiste und Fenster auf ein PNG der Oberfläche oder zurück.
pub fn set_icon(png: Option<&[u8]>) {
    let Some(a) = app() else { return };
    let icon = unsafe {
        match png {
            Some(p) => match CreateIconFromResourceEx(p, true, 0x0003_0000, 0, 0, LR_DEFAULTCOLOR) {
                Ok(i) => i,
                Err(e) => {
                    log(&a.io, format!("Symbol ungültig: {e}"));
                    return;
                }
            },
            None => {
                let inst = GetModuleHandleW(None).unwrap_or_default();
                LoadIconW(Some(inst.into()), PCWSTR(std::ptr::without_provenance::<u16>(1))).unwrap_or_default()
            }
        }
    };
    for w in a.wins.borrow().iter() {
        for kind in [ICON_BIG, ICON_SMALL] {
            unsafe {
                SendMessageW(w.hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
    }
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            // Freie Flächen gehören dem Hauptfenster, etwa die Kante zum Vergrößern.
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_ERASEBKGND => erase(h, wp),
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

pub unsafe fn erase(h: HWND, wp: WPARAM) -> LRESULT {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let b = CreateSolidBrush(boot_color());
        FillRect(HDC(wp.0 as *mut _), &r, b);
        let _ = DeleteObject(b.into());
    }
    LRESULT(1)
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let win = app().and_then(|a| a.win_by_hwnd(h));
    unsafe {
        match m {
            WM_NCCALCSIZE if wp.0 != 0 => {
                if win.as_ref().is_some_and(|w| w.fullscreen.get()) {
                    return LRESULT(0);
                }
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let top = p.rgrc[0].top;
                let r = DefWindowProcW(h, m, wp, lp);
                p.rgrc[0].top = top;
                if IsZoomed(h).as_bool() {
                    let dpi = GetDpiForWindow(h);
                    p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                }
                return r;
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(h, m, wp, lp);
                if r.0 == HTCLIENT as isize && !IsZoomed(h).as_bool() {
                    let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: (lp.0 >> 16 & 0xffff) as i16 as i32 };
                    let _ = ScreenToClient(h, &mut p);
                    let mut c = RECT::default();
                    let _ = GetClientRect(h, &mut c);
                    let g = grip(h);
                    if p.y < g {
                        let hit = if p.x < g * 3 {
                            HTTOPLEFT
                        } else if p.x > c.right - g * 3 {
                            HTTOPRIGHT
                        } else {
                            HTTOP
                        };
                        return LRESULT(hit as isize);
                    }
                }
                return r;
            }
            WM_ERASEBKGND => return erase(h, wp),
            WM_GETMINMAXINFO => {
                let i = &mut *(lp.0 as *mut MINMAXINFO);
                let d = GetDpiForWindow(h).max(96) as i32;
                i.ptMinTrackSize = POINT { x: 560 * d / 96, y: 380 * d / 96 };
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            _ => {}
        }
        let (Some(w), Some(a)) = (win, app()) else {
            return DefWindowProcW(h, m, wp, lp);
        };
        match m {
            WM_SIZE => {
                let min = wp.0 == SIZE_MINIMIZED as usize;
                if w.minimized.replace(min) != min {
                    w.sync_views();
                    let ui = w.ui.borrow().clone();
                    if let Some(u) = ui {
                        let _ = u.ctl.SetIsVisible(!min);
                    }
                }
                if !min {
                    layout(&w);
                }
                a.changed(&w);
                LRESULT(0)
            }
            WM_MOVE => {
                let ui = w.ui.borrow().clone();
                for v in w.active_view().into_iter().chain(ui) {
                    let _ = v.ctl.NotifyParentWindowPositionChanged();
                }
                a.session_changed(&w);
                LRESULT(0)
            }
            WM_SETFOCUS => {
                w.focus_page();
                LRESULT(0)
            }
            WM_CLOSE => {
                if !w.private {
                    a.save_session();
                    a.save_settings();
                }
                let _ = ShowWindow(h, SW_HIDE);
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_ENDSESSION if wp.0 != 0 => {
                a.save_session();
                a.save_settings();
                a.io.flush(std::time::Duration::from_secs(3));
                LRESULT(0)
            }
            WM_DESTROY => {
                a.wins.borrow_mut().retain(|x| x.id != w.id);
                close_popups_of(&a, w.id);
                let panels: Vec<_> = w.panels.borrow_mut().drain(..).filter_map(|p| p.view).collect();
                let ui = w.ui.borrow_mut().take();
                for v in views(&w).into_iter().chain(panels).chain(ui) {
                    v.close();
                }
                a.quit_if_empty();
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

// ---- Pop-ups: Anmeldefenster und Erweiterungen ----

/// WebView2 führt jede Ansicht als eigenes Fenster, ein Pop-up hielte sich sonst selbst für den
/// aktiven Tab. Nur in Erweiterungs-Pop-ups wird die Abfrage deshalb auf den sichtbaren Tab gelenkt.
const ACTIVE_TAB_JS: &str = r#"(()=>{
if(location.protocol!=='chrome-extension:'||!globalThis.chrome?.tabs?.query)return;
const page=__SEITE__,tabs=chrome.tabs,query=tabs.query.bind(tabs);
const find=async q=>{
  if(!q||!q.active||!(q.currentWindow||q.lastFocusedWindow))return query(q||{});
  const rest={...q};delete rest.currentWindow;delete rest.lastFocusedWindow;delete rest.windowId;
  const self=await tabs.getCurrent().catch(()=>null);
  const all=(await query(rest)).filter(t=>t.id!==self?.id);
  const hit=all.filter(t=>t.url===page);
  return hit.length?[hit[0]]:all.length===1?all:[];
};
const wrapped=(q,cb)=>{const r=find(q);if(typeof cb==='function'){r.then(cb,()=>cb([]));return;}return r;};
try{Object.defineProperty(tabs,'query',{value:wrapped,configurable:true,writable:true});}catch{}
if(globalThis.browser?.tabs&&globalThis.browser.tabs!==tabs)try{Object.defineProperty(browser.tabs,'query',{value:wrapped,configurable:true,writable:true});}catch{}
})()"#;

pub fn close_popups_of(a: &App, win: u64) {
    let ids: Vec<u64> = a.popups.borrow().iter().filter(|p| p.win == win).map(|p| p.id).collect();
    for id in ids {
        close_popup(id);
    }
}

/// Browser- oder App-Fenster, zu dem ein Pop-up gehört.
#[derive(Clone, Copy)]
pub struct Owner {
    pub win: u64,
    pub hwnd: HWND,
    pub private: bool,
}

pub fn open_popup(a: &Rc<App>, w: Owner, size: (i32, i32), adopt: Option<Adopt>, ext: Option<(String, String, POINT)>) {
    let dpi = unsafe { GetDpiForWindow(w.hwnd) }.max(96) as i32;
    let is_ext = ext.is_some();
    let style = if is_ext { WS_POPUP | WS_BORDER } else { WS_OVERLAPPEDWINDOW } | WS_CLIPCHILDREN;
    let ex = if is_ext { WS_EX_TOOLWINDOW } else { WINDOW_EX_STYLE(0) };
    let mut r = RECT {
        left: 0,
        top: 0,
        right: size.0.clamp(80, 1600) * dpi / 96,
        bottom: size.1.clamp(80, 1200) * dpi / 96,
    };
    let _ = unsafe { AdjustWindowRectEx(&mut r, style, false, ex) };
    let (cx, cy) = (r.right - r.left, r.bottom - r.top);
    let (x, y) = match &ext {
        Some((_, _, p)) => (p.x - cx, p.y),
        None => {
            let mut o = RECT::default();
            let _ = unsafe { GetWindowRect(w.hwnd, &mut o) };
            ((o.left + o.right - cx) / 2, (o.top + (o.bottom - o.top - cy) / 3).max(o.top))
        }
    };
    let hwnd = unsafe {
        CreateWindowExW(ex, POPUP, wide!("Kryvox"), style, x, y, cx, cy, Some(w.hwnd), None, None, None)
    };
    let hwnd = match hwnd {
        Ok(h) => h,
        Err(e) => {
            log(&a.io, format!("Pop-up konnte nicht geöffnet werden: {e}"));
            if let Some(ad) = adopt {
                ad.reject();
            }
            return;
        }
    };
    style_frame(hwnd, None);
    let id = a.id();
    a.popups.borrow_mut().push(Popup {
        id,
        hwnd,
        win: w.win,
        ext: ext.as_ref().map(|e| e.0.clone()),
        view: None,
        size: (0, 0),
    });
    if !is_ext {
        let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    }
    let (win, private) = (w.win, w.private);
    let profile = if private { Profile::Private } else { Profile::Normal };
    web::create(a, hwnd, profile, move |res| {
        if let Some(a) = &app() {
            let v = match res {
                Ok(v) => v,
                Err(e) => {
                    if let Some(ad) = adopt {
                        ad.reject();
                    }
                    log(&a.io, format!("Fenster konnte nicht geöffnet werden: {e}"));
                    close_popup(id);
                    return;
                }
            };
            web::setup(a, &v, Target::Popup { win, id }, private);
            let alive = a.popups.borrow_mut().iter_mut().find(|p| p.id == id).map(|p| p.view = Some(v.clone()));
            if alive.is_none() {
                if let Some(ad) = adopt {
                    ad.reject();
                }
                v.close();
                return;
            }
            size_popup(hwnd, &v);
            match (adopt, ext) {
                (Some(ad), _) => ad.accept(&v),
                (None, Some((_, url, _))) => {
                    let page = a.win(win).and_then(|w| w.active_view()).map(|v| crate::util::get_str(|p| unsafe { v.wv.Source(p) })).unwrap_or_default();
                    v.on_start(&ACTIVE_TAB_JS.replace("__SEITE__", &serde_json::json!(page).to_string()), move |v| v.navigate(&url));
                    a.timer(crate::app::T_POPUP, 120);
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        // Im versteckten Fenster erstellt gilt die Ansicht als unsichtbar und zeichnet nicht.
                        let _ = v.ctl.SetIsVisible(false);
                        let _ = v.ctl.SetIsVisible(true);
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
                _ => {}
            }
            let _ = unsafe {
                v.ctl.MoveFocus(webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
            };
        }
    });
}

fn size_popup(h: HWND, v: &web::View) {
    let mut r = RECT::default();
    unsafe {
        if GetClientRect(h, &mut r).is_ok() {
            let _ = v.ctl.SetBounds(r);
        }
    }
}

pub fn popup_title(id: u64, t: &str) {
    if let Some(a) = app() {
        let h = a.popups.borrow().iter().find(|p| p.id == id && p.ext.is_none()).map(|p| p.hwnd);
        if let Some(h) = h {
            let _ = unsafe { SetWindowTextW(h, &w(t)) };
        }
    }
}

pub fn close_popup(id: u64) {
    let Some(a) = app() else { return };
    let p = {
        let mut l = a.popups.borrow_mut();
        l.iter().position(|p| p.id == id).map(|i| l.remove(i))
    };
    if let Some(p) = p {
        if let Some(v) = &p.view {
            v.close();
        }
        let _ = unsafe { DestroyWindow(p.hwnd) };
    }
}

/// Passt Erweiterungs-Pop-ups laufend an ihren Inhalt an, wie Chrome bis 800 × 600.
pub fn fit_popups(a: &Rc<App>) {
    let list: Vec<(u64, web::View)> = a
        .popups
        .borrow()
        .iter()
        .filter(|p| p.ext.is_some())
        .filter_map(|p| Some((p.id, p.view.clone()?)))
        .collect();
    if list.is_empty() {
        a.stop_timer(crate::app::T_POPUP);
        return;
    }
    const JS: &str = "(()=>{const d=document.documentElement,b=document.body;if(!b||document.readyState==='loading')return null;\
        const w=d.style.width,h=d.style.height;d.style.width='max-content';d.style.height='max-content';\
        const r=b.getBoundingClientRect(),c=getComputedStyle(b),q=d.getBoundingClientRect();\
        const x=Math.max(q.width,r.width+parseFloat(c.marginLeft)+parseFloat(c.marginRight)),y=Math.max(q.height,r.height+parseFloat(c.marginTop)+parseFloat(c.marginBottom));\
        d.style.width=w;d.style.height=h;return [Math.ceil(x),Math.ceil(y)]})()";
    for (id, v) in list {
        v.script(JS, move |r| {
            let Ok(Some((x, y))) = serde_json::from_str::<Option<(i32, i32)>>(&r) else { return };
            let Some(a) = app() else { return };
            let size = (x.clamp(160, 800), y.clamp(60, 600));
            let hit = a.popups.borrow_mut().iter_mut().find(|p| p.id == id).and_then(|p| {
                (p.size != size).then(|| {
                    p.size = size;
                    p.hwnd
                })
            });
            if let Some(h) = hit {
                unsafe {
                    let d = GetDpiForWindow(h).max(96) as i32;
                    let mut o = RECT::default();
                    let _ = GetWindowRect(h, &mut o);
                    let (cx, cy) = (size.0 * d / 96 + 2, size.1 * d / 96 + 2);
                    // Rechte Kante bleibt unter dem Symbol stehen.
                    let _ = SetWindowPos(h, None, o.right - cx, o.top, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        });
    }
}

unsafe extern "system" fn popup_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let info = app().and_then(|a| {
        a.popups.borrow().iter().find(|p| p.hwnd == h).map(|p| (p.id, p.ext.is_some(), p.view.clone()))
    });
    unsafe {
        let Some((id, ext, view)) = info else {
            return if m == WM_ERASEBKGND { erase(h, wp) } else { DefWindowProcW(h, m, wp, lp) };
        };
        match m {
            WM_ERASEBKGND => erase(h, wp),
            WM_SIZE => {
                if let Some(v) = view {
                    size_popup(h, &v);
                }
                LRESULT(0)
            }
            WM_ACTIVATE if ext && view.is_some() && (wp.0 & 0xffff) as u32 == WA_INACTIVE => {
                post_ui(move || close_popup(id));
                LRESULT(0)
            }
            WM_SETFOCUS => {
                if let Some(v) = view {
                    let _ = v.ctl.MoveFocus(
                        webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
                    );
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                close_popup(id);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

pub fn open_private(a: &Rc<App>, url: Option<String>) {
    if let Some(w) = create(a, true, None) {
        crate::ui::start(a, &w);
        a.open_tab(&w, url.as_deref().unwrap_or("kryvox://start"), false, None);
    }
}
