//! Die einzelnen Schritte von Installation und Deinstallation.
use crate::util::w;
use std::ffi::c_void;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, Interface, PCWSTR};

static PACKAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kryvox.gz"));
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Kryvox";
const CLIENT: &str = r"Software\Clients\StartMenuInternet\Kryvox";
const CLASS: &str = r"Software\Classes\KryvoxHTML";
const RUNTIME: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
const LOADER: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

pub struct Options {
    pub dir: PathBuf,
    pub desktop: bool,
}

fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}
pub fn default_dir() -> PathBuf {
    local().join("Programs").join("Kryvox")
}

// ---- Registrierung ----

fn read(root: HKEY, path: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(root, &w(path), &w(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
    r.ok().ok()?;
    Some(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
}
fn write(path: &str, name: &str, value: &str) -> Result<(), String> {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &w(path), &w(name), REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2) };
    r.ok().map_err(|e| format!("Registrierung: {}", e.message()))
}
fn number(path: &str, name: &str, value: u32) -> Result<(), String> {
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &w(path), &w(name), REG_DWORD.0, Some((&value as *const u32).cast()), 4) };
    r.ok().map_err(|e| format!("Registrierung: {}", e.message()))
}

/// Version der installierten WebView2-Laufzeit, so wie Microsoft die Prüfung beschreibt.
pub fn webview2() -> Option<String> {
    [
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{RUNTIME}")),
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{RUNTIME}")),
        (HKEY_CURRENT_USER, format!(r"Software\Microsoft\EdgeUpdate\Clients\{RUNTIME}")),
    ]
    .iter()
    .find_map(|(r, p)| read(*r, p, "pv"))
    .filter(|v| !v.is_empty() && v != "0.0.0.0")
}

/// Prüft Signatur und Herausgeber, bevor eine geladene Datei startet.
fn from_microsoft(path: &Path) -> bool {
    let name = w(&path.to_string_lossy());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    let mut d = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    d.Anonymous.pFile = &mut file;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let none = HWND(std::ptr::without_provenance_mut(usize::MAX));
    unsafe {
        let ok = WinVerifyTrust(none, &mut action, (&mut d as *mut WINTRUST_DATA).cast::<c_void>()) == 0;
        let mut signer = String::new();
        let p = WTHelperProvDataFromStateData(d.hWVTStateData);
        if ok && !p.is_null() {
            let s = WTHelperGetProvSignerFromChain(p, 0, false, 0);
            let c = if s.is_null() { std::ptr::null_mut() } else { WTHelperGetProvCertFromChain(s, 0) };
            if !c.is_null() {
                let mut buf = [0u16; 200];
                let n = CertGetNameStringW((*c).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut buf)) as usize;
                signer = String::from_utf16_lossy(&buf[..n.saturating_sub(1).min(200)]);
            }
        }
        d.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(none, &mut action, (&mut d as *mut WINTRUST_DATA).cast::<c_void>());
        signer == "Microsoft Corporation"
    }
}

fn runtime(say: &dyn Fn(&str)) -> Result<(), String> {
    if webview2().is_some() {
        return Ok(());
    }
    say("Die WebView2-Laufzeit wird von Microsoft geladen und installiert. Das kann einige Minuten dauern.");
    let data = crate::net::get(LOADER, 20_000_000).map_err(|e| format!("Die WebView2-Laufzeit konnte nicht geladen werden. {e}\n\nPrüfe die Internetverbindung und starte das Setup erneut."))?;
    let tmp = std::env::temp_dir().join(format!("KryvoxLaufzeit-{}.exe", std::process::id()));
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    let r = if from_microsoft(&tmp) {
        std::process::Command::new(&tmp).args(["/silent", "/install"]).status().map_err(|e| e.to_string()).map(|s| s.code().unwrap_or(-1))
    } else {
        Err("Die geladene Datei trägt keine gültige Signatur von Microsoft und wurde nicht ausgeführt.".into())
    };
    let _ = std::fs::remove_file(&tmp);
    let code = r?;
    if webview2().is_some() { Ok(()) } else { Err(format!("Die WebView2-Laufzeit konnte nicht installiert werden (Code {code}).")) }
}

// ---- Verknüpfungen ----

fn folder(id: &GUID) -> Result<PathBuf, String> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| e.message())?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(s).join("Kryvox.lnk"))
    }
}
fn link(id: &GUID, exe: &Path) -> Result<(), String> {
    let run = |to: &Path| -> windows::core::Result<()> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&w(&exe.to_string_lossy()))?;
            l.SetDescription(&w("Im Web surfen"))?;
            let s: IPropertyStore = l.cast()?;
            let key = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
            s.SetValue(&key, &PROPVARIANT::from("Kryvox.Browser"))?;
            s.Commit()?;
            l.cast::<IPersistFile>()?.Save(&w(&to.to_string_lossy()), true)
        }
    };
    run(&folder(id)?).map_err(|e| format!("Verknüpfung: {}", e.message()))
}
fn refresh_shell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

// ---- Installation ----

pub fn install(o: &Options, say: &dyn Fn(&str)) -> Result<(), String> {
    let mut exe_data = Vec::new();
    flate2::read::GzDecoder::new(PACKAGE).read_to_end(&mut exe_data).map_err(|e| format!("Das Setup ist beschädigt: {e}"))?;
    if !exe_data.starts_with(b"MZ") {
        return Err("Dieses Setup enthält kein Programm. Lade es bitte neu herunter.".into());
    }
    runtime(say)?;
    say("Kryvox wird kopiert …");
    let fail = |e: std::io::Error| format!("Dateien konnten nicht geschrieben werden: {e}");
    std::fs::create_dir_all(&o.dir).map_err(fail)?;
    let (exe, new, old, un) = (o.dir.join("kryvox.exe"), o.dir.join("kryvox.neu"), o.dir.join("kryvox.alt"), o.dir.join("Deinstallieren.exe"));
    std::fs::write(&new, &exe_data).map_err(fail)?;
    // Ein laufendes Programm lässt sich umbenennen, aber nicht überschreiben.
    let _ = std::fs::remove_file(&old);
    if exe.exists() {
        std::fs::rename(&exe, &old).map_err(|_| "Kryvox läuft noch in der vorigen Version. Schließe es und starte das Setup erneut.".to_string())?;
    }
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(fail(e));
    }
    let _ = std::fs::remove_file(&old);
    let me = std::env::current_exe().map_err(fail)?;
    if me != un {
        std::fs::copy(&me, &un).map_err(fail)?;
    }
    say("Kryvox wird eingerichtet …");
    link(&FOLDERID_Programs, &exe)?;
    if o.desktop {
        link(&FOLDERID_Desktop, &exe)?;
    }
    register(o, &exe, &un, exe_data.len())?;
    refresh_shell();
    Ok(())
}

/// Trägt Kryvox in „Installierte Apps“ und in die Auswahl der Standardbrowser ein.
fn register(o: &Options, exe: &Path, un: &Path, size: usize) -> Result<(), String> {
    let (exe, un) = (exe.display().to_string(), un.display().to_string());
    let setup = std::fs::metadata(&un).map(|m| m.len()).unwrap_or(0) as usize;
    for (k, v) in [
        ("DisplayName", "Kryvox"),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", "Kryvox"),
        ("DisplayIcon", &format!("{exe},0")),
        ("InstallLocation", &o.dir.display().to_string()),
        ("UninstallString", &format!("\"{un}\" /uninstall")),
        ("QuietUninstallString", &format!("\"{un}\" /uninstall /silent")),
    ] {
        write(UNINSTALL, k, v)?;
    }
    number(UNINSTALL, "EstimatedSize", ((size + setup) / 1024) as u32)?;
    number(UNINSTALL, "NoModify", 1)?;
    number(UNINSTALL, "NoRepair", 1)?;

    let open = format!("\"{exe}\" \"%1\"");
    let caps = format!(r"{CLIENT}\Capabilities");
    for (p, k, v) in [
        (CLASS.to_string(), "", "Kryvox-Dokument"),
        (format!(r"{CLASS}\DefaultIcon"), "", &*format!("{exe},0")),
        (format!(r"{CLASS}\shell\open\command"), "", &*open),
        (CLIENT.to_string(), "", "Kryvox"),
        (format!(r"{CLIENT}\DefaultIcon"), "", &*format!("{exe},0")),
        (format!(r"{CLIENT}\shell\open\command"), "", &*format!("\"{exe}\"")),
        (caps.clone(), "ApplicationName", "Kryvox"),
        (caps.clone(), "ApplicationDescription", "Leichter Browser mit Glasoptik"),
        (caps.clone(), "ApplicationIcon", &*format!("{exe},0")),
        (format!(r"{caps}\URLAssociations"), "http", "KryvoxHTML"),
        (format!(r"{caps}\URLAssociations"), "https", "KryvoxHTML"),
        (format!(r"{caps}\FileAssociations"), ".html", "KryvoxHTML"),
        (format!(r"{caps}\FileAssociations"), ".htm", "KryvoxHTML"),
        (r"Software\RegisteredApplications".to_string(), "Kryvox", &*caps),
    ] {
        write(&p, k, v)?;
    }
    Ok(())
}

// ---- Deinstallation ----

pub fn uninstall(dir: &Path, data: bool, say: &dyn Fn(&str)) -> Result<(), String> {
    // Nur einen Ordner anfassen, in dem wirklich Kryvox liegt.
    let exe = dir.join("kryvox.exe");
    if !exe.exists() && !dir.join("Deinstallieren.exe").exists() {
        return Err(format!("In {} ist Kryvox nicht installiert.", dir.display()));
    }
    say("Kryvox wird entfernt …");
    let gone = |p: &Path| {
        for _ in 0..40 {
            match std::fs::remove_file(p) {
                Ok(()) => return true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(250)),
            }
        }
        false
    };
    if !gone(&exe) {
        return Err("Kryvox läuft noch. Schließe alle Fenster und versuche es erneut.".into());
    }
    for f in ["kryvox.alt", "kryvox.neu", "Deinstallieren.exe"] {
        gone(&dir.join(f));
    }
    let _ = std::fs::remove_dir(dir);
    for id in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        // Verknüpfungen anderer Installationen bleiben unberührt.
        if let Ok(p) = folder(id)
            && target(&p).is_some_and(|t| t.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy()))
        {
            let _ = std::fs::remove_file(p);
        }
    }
    let user = local().join("Kryvox");
    // Desktop-Apps starten nur mit Kryvox, ihre Verknüpfungen wären ohne Funktion.
    let apps: serde_json::Value =
        std::fs::read(user.join("Daten").join("apps.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for l in apps.as_array().into_iter().flatten().filter_map(|a| a["links"].as_array()).flatten().filter_map(|l| l.as_str()) {
        let p = Path::new(l);
        if target(p).is_some_and(|t| t.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy())) {
            let _ = std::fs::remove_file(p);
        }
    }
    let ours = read(HKEY_CURRENT_USER, UNINSTALL, "InstallLocation").is_none_or(|l| Path::new(&l) == dir);
    if ours {
        unsafe {
            for k in [UNINSTALL, CLIENT, CLASS] {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &w(k));
            }
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &w(r"Software\RegisteredApplications"), &w("Kryvox"));
        }
    }
    if data && user.join("Daten").is_dir() {
        say("Browserdaten werden gelöscht …");
        std::fs::remove_dir_all(&user).map_err(|e| format!("Das Programm ist entfernt, die Browserdaten in {} aber nicht vollständig: {e}", user.display()))?;
    }
    refresh_shell();
    // Diese Kopie im Temp-Ordner löscht sich, sobald sie beendet ist.
    if let Ok(me) = std::env::current_exe()
        && me.starts_with(std::env::temp_dir())
    {
        const HIDDEN: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd")
            .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del \"{}\"", me.display()))
            .creation_flags(HIDDEN)
            .spawn();
    }
    Ok(())
}

/// Ziel einer Verknüpfung.
fn target(p: &Path) -> Option<PathBuf> {
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) || !p.exists() {
        return None;
    }
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&w(&p.to_string_lossy()), windows::Win32::System::Com::STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        l.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|c| *c == 0)?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_file_is_not_microsoft() {
        assert!(std::env::current_exe().is_ok_and(|p| !from_microsoft(&p)));
    }
    /// Braucht Internet: `cargo test -p setup -- --ignored`
    #[test]
    #[ignore]
    fn loader_is_signed_by_microsoft() -> Result<(), String> {
        let data = crate::net::get(LOADER, 20_000_000)?;
        let mut p = std::env::temp_dir().join(format!("kryvox-test-{}.exe", std::process::id()));
        std::fs::write(&p, &data).map_err(|e| e.to_string())?;
        let good = from_microsoft(&p);
        let _ = std::fs::remove_file(&p);
        // Ein verändertes Byte muss auffallen.
        let mut bad = data;
        let mid = bad.len() / 2;
        bad[mid] ^= 1;
        p.set_extension("neu.exe");
        std::fs::write(&p, &bad).map_err(|e| e.to_string())?;
        let changed = from_microsoft(&p);
        let _ = std::fs::remove_file(&p);
        assert!(good && !changed, "echt: {good}, verändert: {changed}");
        Ok(())
    }
}
