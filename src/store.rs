//! Eigene Daten: SQLite für Lesezeichen, Verlauf und Downloads, JSON für Einstellungen
//! und Sitzung. Läuft ausschließlich im IO-Thread. Passwörter kommen hier nie vor.
use crate::util::{now_ms, origin};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

pub struct Store {
    pub dir: PathBuf,
    db: Option<Connection>,
    last_session: String,
}

const SCHEMA: &str = "
PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY, url TEXT UNIQUE NOT NULL, title TEXT NOT NULL, visits INTEGER NOT NULL DEFAULT 1, ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS history_ts ON history(ts DESC);
CREATE TABLE IF NOT EXISTS bookmarks(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, folder TEXT NOT NULL DEFAULT '', pos INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS downloads(id INTEGER PRIMARY KEY, url TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL, state TEXT NOT NULL, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS favicons(origin TEXT PRIMARY KEY, data TEXT NOT NULL);
";

/// Schreibt erst in eine temporäre Datei und ersetzt dann das Original in einem Schritt.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    let from = crate::util::w(&tmp.to_string_lossy());
    let to = crate::util::w(&path.to_string_lossy());
    unsafe { MoveFileExW(&from, &to, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }
        .map_err(|e| std::io::Error::other(e.to_string()))
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        let _ = fs::create_dir_all(dir.join("Medien"));
        Store { dir, db: None, last_session: String::new() }
    }

    /// Die Datenbank wird erst beim ersten Zugriff geöffnet, damit der Start schnell bleibt.
    fn db(&mut self) -> Option<&Connection> {
        if self.db.is_none() {
            let p = self.dir.join("kryvox.db");
            let open = |p: &Path| -> rusqlite::Result<Connection> {
                let c = Connection::open(p)?;
                c.execute_batch(SCHEMA)?;
                Ok(c)
            };
            self.db = match open(&p) {
                Ok(c) => Some(c),
                Err(e) => {
                    self.log(&format!("Datenbank defekt, lege neu an: {e}"));
                    let _ = fs::rename(&p, self.dir.join(format!("kryvox-defekt-{}.db", now_ms())));
                    open(&p).or_else(|_| open(Path::new(":memory:"))).ok()
                }
            };
        }
        self.db.as_ref()
    }

    fn exec(&mut self, sql: &str, p: impl rusqlite::Params) {
        let err = self.db().and_then(|c| c.execute(sql, p).err());
        if let Some(e) = err {
            self.log(&format!("Datenbankfehler: {e}"));
        }
    }

    pub fn log(&self, msg: &str) {
        let p = self.dir.join("kryvox.log");
        if fs::metadata(&p).is_ok_and(|m| m.len() > 512 * 1024) {
            let _ = fs::rename(&p, self.dir.join("kryvox-alt.log"));
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{} {}", now_ms(), msg.replace(['\r', '\n'], " "));
        }
    }

    pub fn read_json(&self, name: &str) -> Option<Value> {
        for n in [name.to_string(), format!("{name}.bak")] {
            if let Ok(t) = fs::read_to_string(self.dir.join(&n))
                && let Ok(v) = serde_json::from_str(&t)
            {
                return Some(v);
            }
        }
        None
    }

    pub fn write_json(&self, name: &str, text: &str) {
        if let Err(e) = write_atomic(&self.dir.join(name), text.as_bytes()) {
            self.log(&format!("{name} konnte nicht gespeichert werden: {e}"));
        }
    }

    pub fn save_session(&mut self, text: String) {
        if text != self.last_session {
            self.write_json("sitzung.json", &text);
            self.last_session = text;
        }
    }

    // ---- Verlauf ----
    pub fn add_history(&mut self, url: &str, title: &str) {
        self.exec(
            "INSERT INTO history(url,title,ts) VALUES(?1,?2,?3) ON CONFLICT(url) DO UPDATE SET visits=visits+1, ts=?3, title=CASE WHEN ?2='' THEN title ELSE ?2 END",
            params![url, title, now_ms()],
        );
    }
    pub fn title_history(&mut self, url: &str, title: &str) {
        self.exec("UPDATE history SET title=?2 WHERE url=?1", params![url, title]);
    }
    pub fn history(&mut self, q: &str, offset: i64) -> Value {
        let like = like(q);
        self.rows(
            "SELECT h.id,h.url,h.title,h.ts,h.visits,(SELECT data FROM favicons f WHERE h.url LIKE f.origin||'/%' LIMIT 1) FROM history h WHERE h.url LIKE ?1 ESCAPE '\\' OR h.title LIKE ?1 ESCAPE '\\' ORDER BY h.ts DESC LIMIT 100 OFFSET ?2",
            params![like, offset],
            |r| {
                Ok(json!({"id":r.get::<_,i64>(0)?,"url":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"ts":r.get::<_,i64>(3)?,"visits":r.get::<_,i64>(4)?,"icon":r.get::<_,Option<String>>(5)?}))
            },
        )
    }
    pub fn delete_history(&mut self, id: i64) {
        self.exec("DELETE FROM history WHERE id=?1", params![id]);
    }
    pub fn clear_history(&mut self, since: i64) {
        self.exec("DELETE FROM history WHERE ts>=?1", params![since]);
        if since == 0 {
            self.exec("DELETE FROM favicons WHERE NOT EXISTS(SELECT 1 FROM bookmarks b WHERE b.url LIKE origin||'%')", []);
        }
    }

    pub fn suggest(&mut self, q: &str) -> Value {
        let like = like(q);
        self.rows(
            "SELECT url,title,kind FROM (
               SELECT url,title,'bookmark' kind,1000000 s FROM bookmarks WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\'
               UNION ALL
               SELECT url,title,'history' kind,visits*10+(ts/86400000-?2) s FROM history WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\')
             GROUP BY url ORDER BY MAX(s) DESC LIMIT 7",
            params![like, now_ms() / 86_400_000],
            |r| {
                Ok(json!({"url":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?}))
            },
        )
    }

    fn rows(
        &mut self,
        sql: &str,
        p: impl rusqlite::Params,
        f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<Value>,
    ) -> Value {
        let res = match self.db() {
            Some(c) => c
                .prepare(sql)
                .and_then(|mut s| s.query_map(p, f)?.collect::<rusqlite::Result<Vec<_>>>()),
            None => return json!([]),
        };
        match res {
            Ok(v) => Value::Array(v),
            Err(e) => {
                self.log(&format!("Datenbankfehler: {e}"));
                json!([])
            }
        }
    }

    // ---- Symbole ----
    pub fn save_favicon(&mut self, url: &str, data: &str) {
        self.exec("INSERT OR REPLACE INTO favicons(origin,data) VALUES(?1,?2)", params![origin(url), data]);
    }
    pub fn favicon(&mut self, url: &str) -> Option<String> {
        let o = origin(url);
        self.db()?
            .query_row("SELECT data FROM favicons WHERE origin=?1", params![o], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    // ---- Lesezeichen ----
    pub fn bookmarks(&mut self) -> Value {
        self.rows(
            "SELECT b.id,b.url,b.title,b.folder,(SELECT data FROM favicons f WHERE b.url=f.origin OR b.url LIKE f.origin||'/%' LIMIT 1) FROM bookmarks b ORDER BY b.pos,b.id",
            [],
            |r| {
                Ok(json!({"id":r.get::<_,i64>(0)?,"url":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"folder":r.get::<_,String>(3)?,"icon":r.get::<_,Option<String>>(4)?}))
            },
        )
    }
    pub fn add_bookmark(&mut self, url: &str, title: &str, folder: &str) {
        self.exec(
            "INSERT INTO bookmarks(url,title,folder,pos,ts) SELECT ?1,?2,?3,COALESCE(MAX(pos),0)+1,?4 FROM bookmarks WHERE NOT EXISTS(SELECT 1 FROM bookmarks WHERE url=?1 AND folder=?3) HAVING NOT EXISTS(SELECT 1 FROM bookmarks WHERE url=?1 AND folder=?3)",
            params![url, title, folder, now_ms()],
        );
    }
    pub fn edit_bookmark(&mut self, id: i64, url: &str, title: &str, folder: &str) {
        self.exec("UPDATE bookmarks SET url=?2,title=?3,folder=?4 WHERE id=?1", params![id, url, title, folder]);
    }
    pub fn delete_bookmark(&mut self, id: i64) {
        self.exec("DELETE FROM bookmarks WHERE id=?1", params![id]);
    }
    pub fn order_bookmarks(&mut self, ids: &[i64]) {
        self.batch(|s| {
            for (i, id) in ids.iter().enumerate() {
                s.exec("UPDATE bookmarks SET pos=?2 WHERE id=?1", params![id, i as i64]);
            }
        });
    }
    pub fn batch(&mut self, f: impl FnOnce(&mut Store)) {
        self.exec("BEGIN", []);
        f(self);
        self.exec("COMMIT", []);
    }

    // ---- Downloads ----
    pub fn add_download(&mut self, url: &str, path: &str, size: i64, state: &str) {
        self.exec(
            "INSERT INTO downloads(url,path,size,state,ts) VALUES(?1,?2,?3,?4,?5)",
            params![url, path, size, state, now_ms()],
        );
    }
    pub fn downloads(&mut self) -> Value {
        self.rows(
            "SELECT id,url,path,size,state,ts FROM downloads ORDER BY ts DESC LIMIT 200",
            [],
            |r| {
                let path: String = r.get(2)?;
                let exists = Path::new(&path).exists();
                Ok(json!({"id":r.get::<_,i64>(0)?,"url":r.get::<_,String>(1)?,"path":path,"size":r.get::<_,i64>(3)?,"state":r.get::<_,String>(4)?,"ts":r.get::<_,i64>(5)?,"exists":exists}))
            },
        )
    }
    pub fn download_path(&mut self, id: i64) -> Option<String> {
        self.db()?
            .query_row("SELECT path FROM downloads WHERE id=?1", params![id], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }
    pub fn delete_download(&mut self, id: i64) {
        self.exec("DELETE FROM downloads WHERE id=?1", params![id]);
    }
    pub fn clear_downloads(&mut self, since: i64) {
        self.exec("DELETE FROM downloads WHERE ts>=?1", params![since]);
    }
}

fn like(q: &str) -> String {
    let e = q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{e}%")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let d = std::env::temp_dir().join(format!("kryvox-test-{}", now_ms()));
        let mut s = Store::new(d.clone());
        s.add_bookmark("https://a.de/", "A", "");
        s.add_bookmark("https://a.de/", "A", "");
        s.add_bookmark("https://b.de/", "B", "Ordner");
        assert_eq!(s.bookmarks().as_array().unwrap().len(), 2);
        s.add_history("https://a.de/100%_x", "Hundert");
        s.add_history("https://a.de/100%_x", "Hundert");
        assert_eq!(s.history("100%_", 0)[0]["visits"], 2);
        assert_eq!(s.history("100_%", 0).as_array().unwrap().len(), 0);
        assert_eq!(s.suggest("a.de").as_array().unwrap().len(), 2);
        s.save_session("{\"a\":1}".into());
        s.save_session("{\"a\":2}".into());
        assert_eq!(s.read_json("sitzung.json").unwrap()["a"], 2);
        drop(s);
        let _ = fs::remove_dir_all(d);
    }
}
