//! Die eigene Oberfläche: eingebettete Dateien ausliefern und Nachrichten prüfen.
use crate::app::{App, Win, app, with_win};
use crate::cmd::Cmd;
use crate::io::log;
use crate::on;
use crate::util::{get_str, w};
use crate::web::{self, Profile};
use crate::{actions, window};
use serde_json::json;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Interface, w as wide};

const ORIGIN: &str = "https://kryvox.internal/";
const MAX_MSG: usize = 16 * 1024 * 1024;

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data: blob: https://kryvox-media.internal; media-src https://kryvox-media.internal; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub fn start(a: &Rc<App>, win: &Rc<Win>) {
    let id = win.id;
    web::create(a, win.ui_host, Profile::Ui, move |res| {
        with_win(id, |a, win| match res {
            Ok(v) => {
                if let Err(e) = setup(a, win, &v) {
                    log(&a.io, format!("Oberfläche: {e}"));
                }
            }
            Err(e) => fatal(Some(win.hwnd), &format!("Die Oberfläche konnte nicht gestartet werden.\n\n{e}")),
        });
    });
}

pub fn fatal(win: Option<windows::Win32::Foundation::HWND>, text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    unsafe { MessageBoxW(win, &w(text), wide!("Kryvox"), MB_ICONERROR) };
}

fn setup(a: &Rc<App>, win: &Rc<Win>, v: &web::View) -> windows::core::Result<()> {
    let id = win.id;
    let wv = &v.wv;
    unsafe {
        let s = wv.Settings()?;
        s.SetAreDefaultContextMenusEnabled(false)?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetIsZoomControlEnabled(false)?;
        s.SetAreHostObjectsAllowed(false)?;
        s.SetAreDevToolsEnabled(false)?;
        if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
            s3.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        if let Ok(s4) = s.cast::<ICoreWebView2Settings4>() {
            s4.SetIsPasswordAutosaveEnabled(false)?;
            s4.SetIsGeneralAutofillEnabled(false)?;
        }
        if let Ok(s9) = s.cast::<ICoreWebView2Settings9>() {
            s9.SetIsNonClientRegionSupportEnabled(true)?;
        }
        wv.AddWebResourceRequestedFilter(wide!("https://kryvox.internal/*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        if let Ok(v3) = wv.cast::<ICoreWebView2_3>() {
            let dir = a.dir.join("Daten").join("Medien");
            v3.SetVirtualHostNameToFolderMapping(
                wide!("kryvox-media.internal"),
                &w(&dir.to_string_lossy()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            )?;
        }
    }
    on!(wv, add_WebResourceRequested, WebResourceRequestedEventHandler, move |_, args| {
        if let (Some(args), Some(a)) = (args, app()) {
            let _ = serve(&a, id, &args);
        }
    });
    // Die Oberfläche verlässt ihre eigene Adresse niemals.
    on!(wv, add_NavigationStarting, NavigationStartingEventHandler, move |_, args| {
        if let Some(args) = args
            && !get_str(|p| unsafe { args.Uri(p) }).starts_with(ORIGIN)
        {
            let _ = unsafe { args.SetCancel(true) };
        }
    });
    on!(wv, add_NewWindowRequested, NewWindowRequestedEventHandler, move |_, args| {
        if let Some(args) = args {
            let _ = unsafe { args.SetHandled(true) };
        }
    });
    on!(wv, add_PermissionRequested, PermissionRequestedEventHandler, move |_, args| {
        if let Some(args) = args {
            let _ = unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY) };
        }
    });
    on!(wv, add_WebMessageReceived, WebMessageReceivedEventHandler, move |_, args| {
        let (Some(args), Some(a)) = (args, app()) else { return Ok(()) };
        let src = get_str(|p| unsafe { args.Source(p) });
        if !src.starts_with(ORIGIN) {
            log(&a.io, "Nachricht von fremder Quelle verworfen.");
            return Ok(());
        }
        let text = get_str(|p| unsafe { args.WebMessageAsJson(p) });
        if text.len() > MAX_MSG {
            return Ok(());
        }
        match serde_json::from_str::<Cmd>(&text) {
            Ok(c) => {
                // Entkoppelt, damit Dialoge und neue Ansichten nicht im Ereignis laufen.
                crate::io::post_ui(move || with_win(id, |a, w| actions::handle(a, w, c)));
            }
            Err(e) => log(&a.io, format!("Ungültiger Befehl der Oberfläche verworfen: {e}")),
        }
    });
    on!(wv, add_ProcessFailed, ProcessFailedEventHandler, move |_, args| {
        if let Some(args) = args {
            let kind = crate::util::get_val::<COREWEBVIEW2_PROCESS_FAILED_KIND>(|p| unsafe { args.ProcessFailedKind(p) });
            crate::io::post_ui(move || {
                let Some(a) = app() else { return };
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    crate::app::relaunch(&a);
                } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    && let Some(w) = a.win(id)
                {
                    w.ui_ready.set(false);
                    let ui = w.ui.borrow().clone();
                    if let Some(v) = ui {
                        let _ = unsafe { v.wv.Reload() };
                    }
                }
            });
        }
    });
    web::setup_keys(v, id, None);
    *win.ui.borrow_mut() = Some(v.clone());
    window::layout(win);
    unsafe {
        v.ctl.SetIsVisible(true)?;
        wv.Navigate(wide!("https://kryvox.internal/index.html"))?;
    }
    a.mark("oberflaeche_gestartet");
    Ok(())
}

fn serve(a: &Rc<App>, win: u64, args: &ICoreWebView2WebResourceRequestedEventArgs) -> windows::core::Result<()> {
    let uri = unsafe { args.Request() }.map(|r| get_str(|p| unsafe { r.Uri(p) }))?;
    let path = uri.strip_prefix(ORIGIN).unwrap_or("").split(['?', '#']).next().unwrap_or("");
    let boot;
    let shot;
    let (body, mime): (&[u8], &str) = match path {
        "index.html" => (include_bytes!("../ui/index.html"), "text/html"),
        "app.css" => (include_bytes!("../ui/app.css"), "text/css"),
        "app.js" => (include_bytes!("../ui/dist/app.js"), "text/javascript"),
        "boot.js" => {
            // Startdaten ohne zusätzliche Runde, damit Farben ab dem ersten Bild stimmen.
            let private = a.win(win).is_some_and(|w| w.private);
            let data = json!({"settings":*a.settings.borrow(),"themes":*a.themes.borrow(),"exts":*a.exts.borrow(),
                "private":private,"version":env!("CARGO_PKG_VERSION"),"runtime":runtime(a),
                "dataDir":a.dir.to_string_lossy(),
                "defaults":crate::settings::DEFAULT_SHORTCUTS.iter().cloned().collect::<std::collections::BTreeMap<_,_>>()});
            boot = format!("window.__BOOT__={};", data.to_string().replace("</", "<\\/"));
            (boot.as_bytes(), "text/javascript")
        }
        "shot.jpg" => {
            shot = a.win(win).map(|w| w.shot.take()).unwrap_or_default();
            (&shot, "image/jpeg")
        }
        _ => (b"", ""),
    };
    let env = a.env.borrow().clone();
    let Some(env) = env else { return Ok(()) };
    let head = format!(
        "Content-Type: {mime}; charset=utf-8\r\nContent-Security-Policy: {CSP}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store"
    );
    let (code, text) = if mime.is_empty() { (404, "Not Found") } else { (200, "OK") };
    unsafe {
        let stream = SHCreateMemStream(Some(body));
        let r = env.CreateWebResourceResponse(stream.as_ref(), code, &w(text), &w(&head))?;
        args.SetResponse(&r)
    }
}

pub fn runtime(a: &App) -> String {
    a.env.borrow().as_ref().map(|e| get_str(|p| unsafe { e.BrowserVersionString(p) })).unwrap_or_default()
}
