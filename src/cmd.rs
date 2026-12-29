//! Befehle der Oberfläche. Alles, was hier nicht exakt passt, wird abgewiesen.
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PanelBox {
    pub right: bool,
    pub off: i32,
    pub width: i32,
    pub top: i32,
    pub bottom: i32,
}

#[derive(Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Layout {
    /// Abstände des Seitenbereichs zum Fensterrand: links, oben, rechts, unten.
    pub content: [i32; 4],
    #[serde(default)]
    pub panel: Option<PanelBox>,
    /// Flächen der Oberfläche, die über der Seite liegen: x, y, Breite, Höhe, Eckenradius.
    #[serde(default)]
    pub overlays: Vec<[i32; 5]>,
    /// Eckenradius von Seite und Panel bei schwebenden Stilen.
    #[serde(default)]
    pub radius: i32,
    #[serde(default)]
    pub modal: bool,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub url: String,
    pub title: String,
    pub folder: String,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Cmd {
    Ready,
    Painted,
    Layout { layout: Layout },
    Action { name: String },
    NewTab { url: Option<String>, #[serde(default)] background: bool },
    Activate { id: u64 },
    CloseTab { id: u64 },
    CloseOthers { id: u64 },
    CloseRight { id: u64 },
    MoveTab { id: u64, index: usize },
    PinTab { id: u64, on: bool },
    MuteTab { id: u64, on: bool },
    DuplicateTab { id: u64 },
    SleepTab { id: u64 },
    KillTab { id: u64 },
    ReloadTab { id: u64 },
    Navigate { input: String, #[serde(default)] new_tab: bool },
    Stop,
    Find { term: String, #[serde(default)] case: bool },
    FindStep { back: bool },
    FindStop,
    Window { op: String },
    FocusPage,
    /// Schnappschuss der sichtbaren Seite für Dialoge und Glasflächen.
    Backdrop,
    CaptureKeys { on: bool },
    Suggest { q: String, seq: u32 },
    Bookmarks,
    AddBookmark { url: String, title: String, folder: String },
    EditBookmark { id: i64, url: String, title: String, folder: String },
    DeleteBookmark { id: i64 },
    OrderBookmarks { ids: Vec<i64> },
    PickBookmarks,
    PickPasswords,
    ImportPasswords { delete: bool },
    DropPasswords,
    ImportBookmarks { items: Vec<Import> },
    History { q: String, offset: i64 },
    DeleteHistory { id: i64 },
    Downloads,
    DownloadOp { id: u64, op: String },
    StoredDownloadOp { id: i64, op: String },
    PickDownloadDir,
    Permission { id: u64, allow: bool },
    SitePermissions,
    ResetPermission { kind: i32, origin: String },
    ClearData { kinds: Vec<String>, hours: u32 },
    Settings { patch: Value },
    SaveTheme { name: String, design: Value },
    DeleteTheme { id: String },
    ExportTheme { name: String, design: Value },
    ImportTheme,
    PickMedia { slot: String },
    SetIcon { png: Option<String> },
    ExtPickFolder,
    ExtPickFile,
    ExtStore { id: String },
    ExtConfirm { token: u64, ok: bool },
    ExtEnable { id: String, on: bool },
    ExtRemove { id: String },
    ExtPopup { id: String, x: i32, y: i32 },
    ExtOptions { id: String },
    Panel { id: Option<String> },
    PanelReload,
    Metrics { on: bool },
    TileIcon { url: String },
    Share,
    AppInfo,
    AppSave { name: String, url: String, desktop: bool, start: bool },
    Apps,
    AppOpen { id: String },
    AppRemove { id: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict() {
        let p = |s: &str| serde_json::from_str::<Cmd>(s).is_ok();
        assert!(p(r#"{"cmd":"newTab","url":null}"#));
        assert!(p(r#"{"cmd":"layout","layout":{"content":[1,2,3,4]}}"#));
        assert!(!p(r#"{"cmd":"newTab","url":null,"x":1}"#));
        assert!(!p(r#"{"cmd":"shell","run":"calc"}"#));
        assert!(!p(r#""newTab""#));
    }
}
