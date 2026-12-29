//! Einstellungen mit sicheren Standardwerten. Unbekannte Felder werden verworfen.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SideItem {
    pub id: String,
    /// `panel` für Webseiten, `action` für eingebaute Funktionen.
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// `session` = letzte Sitzung fortsetzen, `start` = Startseite öffnen.
    pub startup: String,
    pub search_engine: String,
    pub custom_search: String,
    pub online_suggest: bool,
    pub save_passwords: bool,
    pub autofill: bool,
    pub suspend: bool,
    pub suspend_minutes: u32,
    pub ram_target_on: bool,
    pub ram_target_mb: u32,
    pub ram_unload: bool,
    pub download_dir: String,
    pub ask_download: bool,
    pub bookmark_bar: bool,
    pub shortcuts: BTreeMap<String, String>,
    pub tiles: Vec<Tile>,
    pub sidebar: Vec<SideItem>,
    pub panel_width: u32,
    /// Farbe des Fensters, bevor die Oberfläche geladen ist (`#rrggbb`).
    pub boot_color: String,
    /// Gestaltung; Aufbau und Prüfung liegen in `ui/src/design.ts`.
    pub design: Value,
}

pub const DEFAULT_SHORTCUTS: &[(&str, &str)] = &[
    ("newTab", "Ctrl+T"),
    ("closeTab", "Ctrl+W"),
    ("reopenTab", "Ctrl+Shift+T"),
    ("duplicateTab", "Ctrl+Shift+K"),
    ("muteTab", "Ctrl+M"),
    ("nextTab", "Ctrl+Tab"),
    ("prevTab", "Ctrl+Shift+Tab"),
    ("tab1", "Ctrl+1"),
    ("tab2", "Ctrl+2"),
    ("tab3", "Ctrl+3"),
    ("tab4", "Ctrl+4"),
    ("tab5", "Ctrl+5"),
    ("tab6", "Ctrl+6"),
    ("tab7", "Ctrl+7"),
    ("tab8", "Ctrl+8"),
    ("lastTab", "Ctrl+9"),
    ("focusAddress", "Ctrl+L"),
    ("back", "Alt+Left"),
    ("forward", "Alt+Right"),
    ("reload", "F5"),
    ("hardReload", "Ctrl+F5"),
    ("home", "Alt+Home"),
    ("find", "Ctrl+F"),
    ("zoomIn", "Ctrl+Plus"),
    ("zoomOut", "Ctrl+Minus"),
    ("zoomReset", "Ctrl+0"),
    ("fullscreen", "F11"),
    ("print", "Ctrl+P"),
    ("bookmarkPage", "Ctrl+D"),
    ("bookmarks", "Ctrl+Shift+O"),
    ("history", "Ctrl+H"),
    ("downloads", "Ctrl+J"),
    ("extensions", "Ctrl+Shift+E"),
    ("settings", "Ctrl+Comma"),
    ("design", "Ctrl+Shift+D"),
    ("controlPanel", "Ctrl+Shift+G"),
    ("toggleSidebar", "Ctrl+B"),
    ("clearData", "Ctrl+Shift+Delete"),
    ("privateWindow", "Ctrl+Shift+N"),
    ("devtools", "F12"),
];

fn side(id: &str, kind: &str, name: &str, url: &str) -> SideItem {
    SideItem { id: id.into(), kind: kind.into(), name: name.into(), url: url.into(), icon: None, hidden: false }
}

impl Default for Settings {
    fn default() -> Self {
        let tile = |t: &str, u: &str| Tile { title: t.into(), url: u.into(), icon: None };
        Settings {
            startup: "session".into(),
            search_engine: "google".into(),
            custom_search: String::new(),
            online_suggest: false,
            save_passwords: true,
            autofill: true,
            suspend: true,
            suspend_minutes: 5,
            ram_target_on: false,
            ram_target_mb: 4096,
            ram_unload: false,
            download_dir: String::new(),
            ask_download: false,
            bookmark_bar: false,
            shortcuts: DEFAULT_SHORTCUTS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            tiles: vec![
                tile("YouTube", "https://www.youtube.com/"),
                tile("Twitch", "https://www.twitch.tv/"),
                tile("Steam", "https://store.steampowered.com/"),
                tile("Reddit", "https://www.reddit.com/"),
                tile("GitHub", "https://github.com/"),
                tile("Wikipedia", "https://de.wikipedia.org/"),
            ],
            sidebar: vec![
                side("control", "action", "Control-Panel", ""),
                side("discord", "panel", "Discord", "https://discord.com/app"),
                side("whatsapp", "panel", "WhatsApp", "https://web.whatsapp.com/"),
                side("twitch", "panel", "Twitch", "https://www.twitch.tv/"),
                side("spotify", "panel", "Spotify", "https://open.spotify.com/"),
                side("bookmarks", "action", "Lesezeichen", ""),
                side("history", "action", "Verlauf", ""),
                side("downloads", "action", "Downloads", ""),
                side("extensions", "action", "Erweiterungen", ""),
                side("design", "action", "Design", ""),
                side("settings", "action", "Einstellungen", ""),
            ],
            panel_width: 400,
            boot_color: "#0d1016".into(),
            design: Value::Null,
        }
    }
}

impl Settings {
    pub fn from_value(v: Value) -> Settings {
        // Jedes Feld einzeln übernehmen: Ein kaputter Wert darf nicht alles zurücksetzen.
        let mut base = json!(Settings::default());
        if let (Some(b), Value::Object(o)) = (base.as_object_mut(), v) {
            for (k, val) in o {
                let Some(old) = b.get(&k).cloned() else { continue };
                b.insert(k.clone(), val);
                if serde_json::from_value::<Settings>(Value::Object(b.clone())).is_err() {
                    b.insert(k, old);
                }
            }
        }
        let mut s: Settings = serde_json::from_value(base).unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn patched(&self, patch: Value) -> Settings {
        let mut v = json!(self);
        if let (Some(a), Value::Object(p)) = (v.as_object_mut(), patch) {
            for (k, val) in p {
                a.insert(k, val);
            }
        }
        Settings::from_value(v)
    }

    fn sanitize(&mut self) {
        if self.startup != "start" {
            self.startup = "session".into();
        }
        self.suspend_minutes = self.suspend_minutes.clamp(1, 240);
        self.ram_target_mb = self.ram_target_mb.clamp(512, 262_144);
        self.panel_width = self.panel_width.clamp(280, 900);
        self.tiles.truncate(60);
        self.tiles.retain(|t| crate::util::is_web(&t.url));
        self.sidebar.truncate(40);
        self.sidebar.retain(|s| s.kind == "action" || crate::util::is_web(&s.url));
        for (a, _) in DEFAULT_SHORTCUTS {
            self.shortcuts.entry(a.to_string()).or_default();
        }
        self.shortcuts.retain(|k, _| DEFAULT_SHORTCUTS.iter().any(|(a, _)| a == k));
        if !(self.design.is_object() || self.design.is_null()) {
            self.design = Value::Null;
        }
        if !self.custom_search.is_empty()
            && !(crate::util::is_web(&self.custom_search) && self.custom_search.contains("%s"))
        {
            self.custom_search.clear();
        }
    }

    pub fn search_url(&self) -> &str {
        match self.search_engine.as_str() {
            "bing" => "https://www.bing.com/search?q=%s",
            "duckduckgo" => "https://duckduckgo.com/?q=%s",
            "ecosia" => "https://www.ecosia.org/search?q=%s",
            "startpage" => "https://www.startpage.com/sp/search?query=%s",
            "brave" => "https://search.brave.com/search?q=%s",
            "custom" if !self.custom_search.is_empty() => &self.custom_search,
            _ => "https://www.google.com/search?q=%s",
        }
    }

    pub fn boot_rgb(&self) -> (u8, u8, u8) {
        parse_rgb(&self.boot_color).unwrap_or((13, 16, 22))
    }
}

pub fn parse_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((p(0)?, p(2)?, p(4)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broken_values_fall_back() {
        let s = Settings::from_value(json!({"startup":"start","suspendMinutes":"x","ramTargetMb":1,"tiles":[{"title":"b","url":"javascript:1"}],"fremd":1}));
        assert_eq!(s.startup, "start");
        assert_eq!(s.suspend_minutes, 5);
        assert_eq!(s.ram_target_mb, 512);
        assert!(s.tiles.is_empty());
    }
}
