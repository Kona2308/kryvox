//! Native Datei-Dialoge.
use crate::util::{take, w};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
    IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Interface, PCWSTR, Result};

pub enum Pick<'a> {
    Folder,
    Open(&'a [(&'a str, &'a str)]),
    Save(&'a [(&'a str, &'a str)], &'a str),
}

/// Zeigt den Dialog und liefert den Pfad, oder `None` beim Abbrechen.
pub fn pick(owner: HWND, title: &str, what: Pick) -> Option<String> {
    run(owner, title, what).ok()
}

fn run(owner: HWND, title: &str, what: Pick) -> Result<String> {
    unsafe {
        let d: IFileDialog = match what {
            Pick::Save(..) => CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?.cast()?,
            _ => CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?.cast()?,
        };
        d.SetTitle(&w(title))?;
        let mut opts = d.GetOptions()? | FOS_FORCEFILESYSTEM;
        let filters = match what {
            Pick::Folder => {
                opts |= FOS_PICKFOLDERS;
                &[][..]
            }
            Pick::Open(f) => f,
            Pick::Save(f, name) => {
                opts |= FOS_OVERWRITEPROMPT;
                d.SetFileName(&w(name))?;
                if let Some((_, ext)) = f.first() {
                    d.SetDefaultExtension(&w(ext.trim_start_matches("*.")))?;
                }
                f
            }
        };
        let texts: Vec<(HSTRING, HSTRING)> = filters.iter().map(|(a, b)| (w(a), w(b))).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = texts
            .iter()
            .map(|(a, b)| COMDLG_FILTERSPEC { pszName: PCWSTR(a.as_ptr()), pszSpec: PCWSTR(b.as_ptr()) })
            .collect();
        if !specs.is_empty() {
            d.SetFileTypes(&specs)?;
        }
        d.SetOptions(opts)?;
        d.Show(Some(owner))?;
        Ok(take(d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?))
    }
}
