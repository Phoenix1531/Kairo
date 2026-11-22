//! Clipboard history (docs/PLAN.md §3).
//!
//! kairod decides what to keep from each copy ([`choose`], [`Item::from_mime`])
//! and writes it to the [`Store`]; the UI lists, pins and deletes. Both open
//! the same SQLite database (WAL mode), so each sees the other's writes.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use rusqlite::{Connection, OptionalExtension, params};

/// Password managers (KeePassXC, KDE Wallet, …) offer this type on secrets
/// so clipboard managers can skip them.
pub const SECRET_HINT: &str = "x-kde-passwordManagerHint";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const URI_LIST: &str = "text/uri-list";
/// Most specific first.
const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];
const IMAGES: [(&str, &str); 2] = [("image/png", "png"), ("image/jpeg", "jpg")];
/// Only the start of very long texts is searchable; it keeps the index small.
const MAX_SEARCH_BYTES: usize = 64 * 1024;
/// Entry previews carry at most this much text; [`Store::content`] has it all.
const MAX_PREVIEW_CHARS: i64 = 2000;

/// Which of the offered MIME types to keep, or `None` to skip the copy.
///
/// Text wins over images, because apps like spreadsheets offer a picture of
/// what was copied alongside the text. Copied files win over both.
pub fn choose(mimes: &[impl AsRef<str>]) -> Option<&'static str> {
    let has = |m: &str| mimes.iter().any(|offered| offered.as_ref() == m);
    if has(SECRET_HINT) {
        return None;
    }
    if has(GNOME_FILES) {
        return Some(GNOME_FILES);
    }
    if let Some(text) = TEXT.into_iter().find(|m| has(m)) {
        return Some(text);
    }
    if has(URI_LIST) {
        return Some(URI_LIST);
    }
    IMAGES.into_iter().map(|(m, _)| m).find(|m| has(m))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Files,
}

impl Kind {
    fn to_sql(self) -> i64 {
        match self {
            Kind::Text => 0,
            Kind::Image => 1,
            Kind::Files => 2,
        }
    }

    fn from_sql(value: i64) -> Self {
        match value {
            1 => Kind::Image,
            2 => Kind::Files,
            _ => Kind::Text,
        }
    }
}

/// Something worth keeping from a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Text(String),
    Image {
        data: Vec<u8>,
        ext: &'static str,
    },
    /// `file://` URIs.
    Files(Vec<String>),
}

impl Item {
    /// Parses clipboard data of a type [`choose`] picked. Empty or
    /// whitespace-only copies give `None`.
    pub fn from_mime(mime: &str, data: &[u8]) -> Option<Self> {
        if TEXT.contains(&mime) {
            let text = String::from_utf8_lossy(data);
            let text = text.trim_end_matches('\0');
            return (!text.trim().is_empty()).then(|| Item::Text(text.to_owned()));
        }
        if mime == GNOME_FILES || mime == URI_LIST {
            let text = String::from_utf8_lossy(data);
            let mut lines = text.lines().map(str::trim);
            if mime == GNOME_FILES {
                // First line is the operation: "copy" or "cut".
                lines.next();
            }
            let uris: Vec<String> = lines
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_owned)
                .collect();
            return (!uris.is_empty()).then_some(Item::Files(uris));
        }
        let (_, ext) = IMAGES.into_iter().find(|(m, _)| *m == mime)?;
        (!data.is_empty()).then(|| Item::Image {
            data: data.to_vec(),
            ext,
        })
    }

    pub fn kind(&self) -> Kind {
        match self {
            Item::Text(_) => Kind::Text,
            Item::Image { .. } => Kind::Image,
            Item::Files(_) => Kind::Files,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Item::Text(text) => text.len(),
            Item::Image { data, .. } => data.len(),
            Item::Files(uris) => uris.iter().map(String::len).sum(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A history entry as the UI lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub kind: Kind,
    /// The start of the text, or the URI list; empty for images.
    pub preview: String,
    /// The stored picture, for images.
    pub image: Option<PathBuf>,
    pub pinned: bool,
    /// Last copied, in Unix milliseconds.
    pub used: i64,
    /// App id of the window that had focus when it was copied, if known.
    pub source: String,
    pub bytes: i64,
}

impl Entry {
    /// For [`Kind::Files`]: local paths, decoded from the URIs.
    pub fn paths(&self) -> Vec<String> {
        self.preview.lines().map(uri_to_path).collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not determine the user's data directory")]
    NoDataDir,
    #[error("clipboard history database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("clipboard history files: {0}")]
    Io(#[from] io::Error),
}

pub struct Store {
    conn: Connection,
    images: PathBuf,
}

impl Store {
    /// `$XDG_DATA_HOME/kairo`.
    pub fn default_dir() -> Result<PathBuf, Error> {
        directories::ProjectDirs::from("dev", "kairo", "kairo")
            .map(|dirs| dirs.data_dir().to_owned())
            .ok_or(Error::NoDataDir)
    }

    pub fn open_default() -> Result<Self, Error> {
        Self::open(&Self::default_dir()?)
    }

    /// Opens `dir/clipboard.db`, keeping pictures in `dir/clipboard/`.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        let images = dir.join("clipboard");
        fs::create_dir_all(&images)?;
        let conn = Connection::open(dir.join("clipboard.db"))?;
        // The daemon and the UI write from separate processes.
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // With WAL this can't corrupt the database; a power cut may lose the
        // last copy. FULL would fsync on every copy.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS entries (
                 id      INTEGER PRIMARY KEY,
                 kind    INTEGER NOT NULL,
                 -- Text, URI list, or the picture's file name.
                 content TEXT NOT NULL,
                 hash    TEXT NOT NULL UNIQUE,
                 bytes   INTEGER NOT NULL,
                 source  TEXT NOT NULL DEFAULT '',
                 pinned  INTEGER NOT NULL DEFAULT 0,
                 created INTEGER NOT NULL,
                 used    INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS entries_order ON entries (pinned DESC, used DESC, id DESC);
             -- Trigram tokens let LIKE '%…%' substring search use the index.
             CREATE VIRTUAL TABLE IF NOT EXISTS entries_fts
                 USING fts5(search, tokenize = 'trigram');",
        )?;
        Ok(Self { conn, images })
    }

    /// Records a copy, or moves an identical earlier one to the top.
    /// Returns the entry's id.
    pub fn add(&self, item: &Item, source: &str) -> Result<i64, Error> {
        let kind = item.kind();
        let mut hasher = blake3::Hasher::new();
        hasher.update(&[kind.to_sql() as u8]);
        let (content, search) = match item {
            Item::Text(text) => {
                hasher.update(text.as_bytes());
                (text.clone(), truncate(text, MAX_SEARCH_BYTES).to_owned())
            }
            Item::Files(uris) => {
                let list = uris.join("\n");
                hasher.update(list.as_bytes());
                let paths: Vec<String> = uris.iter().map(|u| uri_to_path(u)).collect();
                (list, paths.join("\n"))
            }
            Item::Image { data, .. } => {
                hasher.update(data);
                (String::new(), String::new())
            }
        };
        let hash = hasher.finalize().to_hex()[..32].to_owned();
        let content = match item {
            Item::Image { data, ext } => {
                let name = format!("{hash}.{ext}");
                let path = self.images.join(&name);
                if !path.exists() {
                    let tmp = path.with_extension("tmp");
                    fs::write(&tmp, data)?;
                    fs::rename(&tmp, &path)?;
                }
                name
            }
            _ => content,
        };

        let now = now_ms();
        let tx = self.conn.unchecked_transaction()?;
        let existing: Option<i64> = tx
            .query_row("SELECT id FROM entries WHERE hash = ?1", [&hash], |r| {
                r.get(0)
            })
            .optional()?;
        let id = match existing {
            Some(id) => {
                tx.execute(
                    "UPDATE entries SET used = ?2, source = ?3 WHERE id = ?1",
                    params![id, now, source],
                )?;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO entries (kind, content, hash, bytes, source, created, used)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![kind.to_sql(), content, hash, item.len() as i64, source, now],
                )?;
                let id = tx.last_insert_rowid();
                if !search.is_empty() {
                    tx.execute(
                        "INSERT INTO entries_fts (rowid, search) VALUES (?1, ?2)",
                        params![id, search],
                    )?;
                }
                id
            }
        };
        tx.commit()?;
        Ok(id)
    }

    /// Pinned entries first, then most recently copied. A non-empty `query`
    /// keeps entries whose text or file paths contain it (ignoring ASCII case).
    pub fn list(&self, query: &str, limit: usize) -> Result<Vec<Entry>, Error> {
        let query = query.trim();
        let select = format!(
            "SELECT id, kind, substr(content, 1, {MAX_PREVIEW_CHARS}), pinned, used, source, bytes
             FROM entries {} ORDER BY pinned DESC, used DESC, id DESC LIMIT ?1",
            if query.is_empty() {
                ""
            } else {
                "WHERE id IN (SELECT rowid FROM entries_fts WHERE search LIKE ?2 ESCAPE '\\')"
            }
        );
        let mut stmt = self.conn.prepare(&select)?;
        let row = |r: &rusqlite::Row| -> rusqlite::Result<Entry> {
            let kind = Kind::from_sql(r.get(1)?);
            let content: String = r.get(2)?;
            let (preview, image) = match kind {
                Kind::Image => (String::new(), Some(self.images.join(&content))),
                _ => (content, None),
            };
            Ok(Entry {
                id: r.get(0)?,
                kind,
                preview,
                image,
                pinned: r.get(3)?,
                used: r.get(4)?,
                source: r.get(5)?,
                bytes: r.get(6)?,
            })
        };
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = if query.is_empty() {
            stmt.query_map(params![limit], row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            let pattern = format!("%{}%", escape_like(query));
            stmt.query_map(params![limit, pattern], row)?
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(rows)
    }

    /// The full text or URI list of an entry (previews are cut short).
    pub fn content(&self, id: i64) -> Result<Option<String>, Error> {
        Ok(self
            .conn
            .query_row("SELECT content FROM entries WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Pinned entries are never pruned or cleared.
    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<(), Error> {
        self.conn.execute(
            "UPDATE entries SET pinned = ?2 WHERE id = ?1",
            params![id, pinned],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<(), Error> {
        self.remove("WHERE id = ?1", params![id])
    }

    /// Deletes every entry that is not pinned.
    pub fn clear(&self) -> Result<(), Error> {
        self.remove("WHERE pinned = 0", params![])
    }

    /// Keeps the `max` most recent unpinned entries, deleting the rest.
    pub fn prune(&self, max: usize) -> Result<(), Error> {
        let max = i64::try_from(max).unwrap_or(i64::MAX);
        self.remove(
            "WHERE id IN (SELECT id FROM entries WHERE pinned = 0
                          ORDER BY used DESC, id DESC LIMIT -1 OFFSET ?1)",
            params![max],
        )
    }

    pub fn count(&self) -> Result<usize, Error> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    /// Deletes the entries `filter` selects, with their index rows and pictures.
    fn remove(&self, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<(), Error> {
        let tx = self.conn.unchecked_transaction()?;
        let doomed: Vec<(i64, i64, String)> = tx
            .prepare(&format!("SELECT id, kind, content FROM entries {filter}"))?
            .query_map(args, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (id, _, _) in &doomed {
            tx.execute("DELETE FROM entries WHERE id = ?1", [id])?;
            tx.execute("DELETE FROM entries_fts WHERE rowid = ?1", [id])?;
        }
        tx.commit()?;
        for (_, kind, name) in doomed {
            if Kind::from_sql(kind) == Kind::Image {
                // Best effort: an orphaned picture only costs disk space.
                let _ = fs::remove_file(self.images.join(name));
            }
        }
        Ok(())
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `file:///home/a/My%20File` → `/home/a/My File`; other URIs unchanged.
pub fn uri_to_path(uri: &str) -> String {
    let Some(path) = uri.strip_prefix("file://") else {
        return uri.to_owned();
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'%', Some(&h), Some(&l)) if hex(h).is_some() && hex(l).is_some() => {
                out.push((hex(h).unwrap() * 16 + hex(l).unwrap()) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, store)
    }

    fn text(s: &str) -> Item {
        Item::Text(s.to_owned())
    }

    #[test]
    fn chooses_what_to_keep() {
        assert_eq!(choose(&["text/plain", "image/png"]), Some("text/plain"));
        assert_eq!(
            choose(&["UTF8_STRING", "text/plain;charset=utf-8"]),
            Some("text/plain;charset=utf-8")
        );
        assert_eq!(choose(&["image/png", "text/html"]), Some("image/png"));
        assert_eq!(
            choose(&["text/plain", "text/uri-list", GNOME_FILES]),
            Some(GNOME_FILES)
        );
        assert_eq!(choose(&["text/uri-list"]), Some("text/uri-list"));
        assert_eq!(choose(&["text/plain", SECRET_HINT]), None);
        assert_eq!(choose(&["application/x-thing"]), None);
    }

    #[test]
    fn parses_items() {
        assert_eq!(Item::from_mime("text/plain", b"hi\0"), Some(text("hi")));
        assert_eq!(Item::from_mime("text/plain", b"  \n"), None);
        assert_eq!(
            Item::from_mime(GNOME_FILES, b"copy\nfile:///a\nfile:///b%20c"),
            Some(Item::Files(vec![
                "file:///a".into(),
                "file:///b%20c".into()
            ]))
        );
        assert_eq!(
            Item::from_mime(URI_LIST, b"# comment\r\nfile:///a\r\n"),
            Some(Item::Files(vec!["file:///a".into()]))
        );
        assert_eq!(Item::from_mime("image/png", b""), None);
        assert_eq!(uri_to_path("file:///home/a/My%20File"), "/home/a/My File");
    }

    #[test]
    fn dedupes_and_orders_by_recency_with_pins_first() {
        let (_dir, store) = store();
        let a = store.add(&text("alpha"), "").unwrap();
        let b = store.add(&text("beta"), "").unwrap();
        let ids = |s: &Store| {
            s.list("", 10)
                .unwrap()
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&store), [b, a]);

        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_eq!(
            store.add(&text("alpha"), "org.gnome.TextEditor").unwrap(),
            a
        );
        assert_eq!(ids(&store), [a, b]);
        assert_eq!(
            store.list("", 10).unwrap()[0].source,
            "org.gnome.TextEditor"
        );

        store.set_pinned(b, true).unwrap();
        assert_eq!(ids(&store), [b, a]);
    }

    #[test]
    fn searches_substrings_ignoring_case() {
        let (_dir, store) = store();
        store.add(&text("The Quick brown fox"), "").unwrap();
        store.add(&text("lazy dog"), "").unwrap();
        store.add(&text("100% sure"), "").unwrap();
        store
            .add(
                &Item::Files(vec!["file:///home/a/My%20Notes.txt".into()]),
                "",
            )
            .unwrap();
        let find = |q: &str| {
            store
                .list(q, 10)
                .unwrap()
                .into_iter()
                .map(|e| e.preview)
                .collect::<Vec<_>>()
        };
        assert_eq!(find("quick"), ["The Quick brown fox"]);
        // Below the trigram length the index can't help, but LIKE still works.
        assert_eq!(find("o").len(), 3);
        assert_eq!(find("og").len(), 1);
        assert_eq!(find("0%"), ["100% sure"]);
        assert_eq!(find("%"), ["100% sure"]);
        assert_eq!(find("my notes"), ["file:///home/a/My%20Notes.txt"]);
        assert!(find("zebra").is_empty());
    }

    #[test]
    fn images_are_stored_once_and_removed_with_their_entry() {
        let (_dir, store) = store();
        let png = Item::Image {
            data: vec![1, 2, 3],
            ext: "png",
        };
        let id = store.add(&png, "").unwrap();
        assert_eq!(store.add(&png, "").unwrap(), id);
        let entry = &store.list("", 10).unwrap()[0];
        let path = entry.image.clone().unwrap();
        assert_eq!(fs::read(&path).unwrap(), [1, 2, 3]);
        assert!(store.list("png", 10).unwrap().is_empty());
        store.delete(id).unwrap();
        assert!(!path.exists());
        assert_eq!(store.count().unwrap(), 0);
    }

    #[test]
    fn prune_and_clear_keep_pins() {
        let (_dir, store) = store();
        let pinned = store.add(&text("keep me"), "").unwrap();
        store.set_pinned(pinned, true).unwrap();
        for i in 0..10 {
            store.add(&text(&format!("item {i}")), "").unwrap();
        }
        store.prune(3).unwrap();
        assert_eq!(store.count().unwrap(), 4);
        assert!(store.list("item 9", 10).unwrap().len() == 1);
        assert!(store.list("item 0", 10).unwrap().is_empty());
        store.clear().unwrap();
        let left = store.list("", 10).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, pinned);
        // The index follows deletes: cleared text is no longer found.
        assert!(store.list("item", 10).unwrap().is_empty());
    }

    #[test]
    fn previews_are_short_but_content_is_whole() {
        let (_dir, store) = store();
        let long = "x".repeat(10_000);
        let id = store.add(&text(&long), "").unwrap();
        assert_eq!(store.list("", 1).unwrap()[0].preview.len(), 2000);
        assert_eq!(store.content(id).unwrap().unwrap(), long);
    }

    #[test]
    fn second_connection_sees_writes() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = Store::open(dir.path()).unwrap();
        let ui = Store::open(dir.path()).unwrap();
        let id = daemon.add(&text("shared"), "").unwrap();
        assert_eq!(ui.list("", 10).unwrap()[0].id, id);
        ui.set_pinned(id, true).unwrap();
        assert!(daemon.list("", 10).unwrap()[0].pinned);
    }
}
