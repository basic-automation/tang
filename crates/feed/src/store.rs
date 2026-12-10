use crate::fetch::FetchState;
use crate::model::Item;
use rusqlite::{params, Connection, OptionalExtension, Row};

pub struct Store { db: Connection }

pub const DEFAULT_MAX_PER_FEED: usize = 500;
pub const DEFAULT_MAX_AGE_SECS: i64 = 30 * 86_400;

/// An item with its local state and reading signals.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub item: Item,
    pub fetched: i64,
    pub read: bool,
    pub opened: bool,
    /// Unix seconds of the latest open in the reader (0: never, or opened
    /// before this was recorded). History orders by it.
    pub opened_at: i64,
    /// Visible reader seconds accumulated.
    pub read_secs: f64,
    /// 0..=1 scroll depth in the reader.
    pub depth: f64,
    pub scrolled_past: bool,
    pub shared: bool,
    pub less_like: bool,
    pub user_tags: Vec<String>,
    pub rejected_tags: Vec<String>,
}

impl Entry {
    /// Effective age anchor.
    pub fn when(&self) -> i64 { self.item.published.unwrap_or(self.fetched) }
}

const COLS: &str = "feed_url,key,title,link,published,summary,thumbnail,categories,content,words,
  fetched,read,opened,read_secs,depth,scrolled_past,shared,less_like,user_tags,rejected_tags,author,opened_at";

/// Columns added after the first schema; ALTER them onto older databases.
fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let have: Vec<String> = db.prepare("PRAGMA table_info(items)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<Result<_, _>>()?;
    for (col, ty) in [("author", "TEXT"), ("opened_at", "INTEGER NOT NULL DEFAULT 0")] {
        if !have.iter().any(|c| c == col) { db.execute_batch(&format!("ALTER TABLE items ADD COLUMN {col} {ty}"))? }
    }
    Ok(())
}

fn split(s: String) -> Vec<String> { s.split('\u{1f}').filter(|x| !x.is_empty()).map(str::to_string).collect() }
fn join(v: &[String]) -> String { v.join("\u{1f}") }

fn entry(r: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        item: Item { feed_url: r.get(0)?, key: r.get(1)?, title: r.get(2)?, link: r.get(3)?, published: r.get(4)?,
                     summary: r.get(5)?, thumbnail: r.get(6)?, categories: split(r.get(7)?), content: r.get(8)?, words: r.get(9)?, author: r.get(20)? },
        fetched: r.get(10)?, read: r.get(11)?, opened: r.get(12)?, opened_at: r.get(21)?, read_secs: r.get(13)?, depth: r.get(14)?,
        scrolled_past: r.get(15)?, shared: r.get(16)?, less_like: r.get(17)?, user_tags: split(r.get(18)?), rejected_tags: split(r.get(19)?),
    })
}

impl Store {
    pub fn open(path: &std::path::Path) -> rusqlite::Result<Self> { Self::init(Connection::open(path)?) }
    pub fn in_memory() -> rusqlite::Result<Self> { Self::init(Connection::open_in_memory()?) }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        // FeedJob / SmartJob / the UI each hold their own connection: wait out a writer
        // instead of failing with SQLITE_BUSY (e.g. a reset during a smart pass).
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS items(
               feed_url TEXT NOT NULL, key TEXT NOT NULL, title TEXT NOT NULL,
               link TEXT, published INTEGER, summary TEXT, thumbnail TEXT,
               categories TEXT NOT NULL DEFAULT '', content TEXT, words INTEGER NOT NULL DEFAULT 0,
               fetched INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0, opened INTEGER NOT NULL DEFAULT 0,
               read_secs REAL NOT NULL DEFAULT 0, depth REAL NOT NULL DEFAULT 0,
               scrolled_past INTEGER NOT NULL DEFAULT 0, shared INTEGER NOT NULL DEFAULT 0,
               less_like INTEGER NOT NULL DEFAULT 0,
               user_tags TEXT NOT NULL DEFAULT '', rejected_tags TEXT NOT NULL DEFAULT '',
               author TEXT,
               PRIMARY KEY(feed_url, key));
             CREATE INDEX IF NOT EXISTS items_pub ON items(published DESC);
             CREATE TABLE IF NOT EXISTS fetch_state(feed_url TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS vectors(feed_url TEXT NOT NULL, key TEXT NOT NULL, v BLOB NOT NULL, PRIMARY KEY(feed_url, key));
             CREATE TABLE IF NOT EXISTS previews(feed_url TEXT NOT NULL, key TEXT NOT NULL, url TEXT, checked INTEGER NOT NULL,
               PRIMARY KEY(feed_url, key));",
        )?;
        migrate(&db)?;
        Ok(Self { db })
    }

    /// Insert new items; existing keys keep their read state and signals. Returns new-item count.
    pub fn upsert(&mut self, items: &[Item], now: i64) -> rusqlite::Result<usize> {
        let tx = self.db.transaction()?;
        let mut n = 0;
        {
            let mut exists = tx.prepare("SELECT 1 FROM items WHERE feed_url=? AND key=?")?;
            let mut st = tx.prepare(
                "INSERT INTO items(feed_url,key,title,link,published,summary,thumbnail,categories,content,words,fetched,author)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT(feed_url,key) DO UPDATE SET title=excluded.title, link=excluded.link,
                   summary=excluded.summary, thumbnail=excluded.thumbnail, categories=excluded.categories,
                   content=excluded.content, words=excluded.words, author=excluded.author",
            )?;
            let cutoff = now - DEFAULT_MAX_AGE_SECS;
            for i in items {
                // Items past retention would be pruned and come back as "new" on every fetch.
                if i.published.is_some_and(|p| p < cutoff) { continue }
                if !exists.exists(params![i.feed_url, i.key])? { n += 1 }
                st.execute(params![i.feed_url, i.key, i.title, i.link, i.published, i.summary, i.thumbnail,
                                   join(&i.categories), i.content, i.words, now, i.author])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn get(&self, feed_url: &str, key: &str) -> rusqlite::Result<Option<Entry>> {
        self.db.query_row(&format!("SELECT {COLS} FROM items WHERE feed_url=? AND key=?"), [feed_url, key], entry).optional()
    }

    pub fn set_read(&self, feed_url: &str, key: &str, read: bool) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET read=? WHERE feed_url=? AND key=?", params![read, feed_url, key])?;
        Ok(())
    }

    /// Scrolled past in the list (marks read when `mark_read`).
    pub fn scrolled_past(&self, feed_url: &str, key: &str, mark_read: bool) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET scrolled_past=1, read=MAX(read, ?) WHERE feed_url=? AND key=?", params![mark_read, feed_url, key])?;
        Ok(())
    }

    /// Take an article out of History and put it back in the feed as unread.
    pub fn unopened(&self, feed_url: &str, key: &str) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET opened=0, read=0, opened_at=0 WHERE feed_url=? AND key=?", [feed_url, key])?;
        Ok(())
    }

    pub fn opened(&self, feed_url: &str, key: &str) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET opened=1, read=1, opened_at=CAST(strftime('%s','now') AS INTEGER) WHERE feed_url=? AND key=?", [feed_url, key])?;
        Ok(())
    }

    /// Add visible reader time and the deepest scroll position reached.
    pub fn reading(&self, feed_url: &str, key: &str, secs: f64, depth: f64) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET read_secs=read_secs+?, depth=MAX(depth, ?) WHERE feed_url=? AND key=?",
                        params![secs.max(0.0), depth.clamp(0.0, 1.0), feed_url, key])?;
        Ok(())
    }

    pub fn flag(&self, feed_url: &str, key: &str, col: Flag) -> rusqlite::Result<()> {
        let c = match col { Flag::Shared => "shared", Flag::LessLike => "less_like" };
        self.db.execute(&format!("UPDATE items SET {c}=1 WHERE feed_url=? AND key=?"), [feed_url, key])?;
        Ok(())
    }

    pub fn set_tags(&self, feed_url: &str, key: &str, user: &[String], rejected: &[String]) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET user_tags=?, rejected_tags=? WHERE feed_url=? AND key=?", params![join(user), join(rejected), feed_url, key])?;
        Ok(())
    }

    /// Newest first (undated items sort by fetch time). An item with no thumbnail of its
    /// own carries its resolved page preview (see `set_preview`) as its thumbnail.
    pub fn all(&self, limit: usize) -> rusqlite::Result<Vec<Entry>> {
        let cols = COLS.split(',').map(|c| match c.trim() { "thumbnail" => "COALESCE(i.thumbnail, p.url)".to_string(), c => format!("i.{c}") }).collect::<Vec<_>>().join(",");
        let mut st = self.db.prepare(&format!("SELECT {cols} FROM items i LEFT JOIN previews p ON p.feed_url=i.feed_url AND p.key=i.key
            ORDER BY COALESCE(i.published, i.fetched) DESC LIMIT ?"))?;
        let rows = st.query_map([limit as i64], entry)?;
        rows.collect()
    }

    /// Articles opened in the reader, latest open first (History).
    pub fn history(&self, limit: usize) -> rusqlite::Result<Vec<Entry>> {
        let cols = COLS.split(',').map(|c| match c.trim() { "thumbnail" => "COALESCE(i.thumbnail, p.url)".to_string(), c => format!("i.{c}") }).collect::<Vec<_>>().join(",");
        let mut st = self.db.prepare(&format!("SELECT {cols} FROM items i LEFT JOIN previews p ON p.feed_url=i.feed_url AND p.key=i.key
            WHERE i.opened=1 ORDER BY i.opened_at DESC, COALESCE(i.published, i.fetched) DESC LIMIT ?"))?;
        let rows = st.query_map([limit as i64], entry)?;
        rows.collect()
    }

    pub fn count(&self, feed_url: &str) -> rusqlite::Result<usize> {
        self.db.query_row("SELECT COUNT(*) FROM items WHERE feed_url=?", [feed_url], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    pub fn remove_feed(&self, feed_url: &str) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM items WHERE feed_url=?", [feed_url])?;
        self.db.execute("DELETE FROM fetch_state WHERE feed_url=?", [feed_url])?;
        self.db.execute("DELETE FROM vectors WHERE feed_url=?", [feed_url])?;
        self.db.execute("DELETE FROM previews WHERE feed_url=?", [feed_url])?;
        Ok(())
    }

    /// Retention: drop items older than `max_age`, then trim each feed to `max_per_feed`,
    /// pruning read items before unread, oldest first.
    pub fn prune(&self, now: i64, max_per_feed: usize, max_age: i64) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM items WHERE COALESCE(published, fetched) < ?", [now - max_age])?;
        self.db.execute(
            "DELETE FROM items WHERE rowid IN (
               SELECT rowid FROM (SELECT rowid, ROW_NUMBER() OVER (PARTITION BY feed_url
                 ORDER BY read ASC, COALESCE(published, fetched) DESC) AS rn FROM items)
               WHERE rn > ?)",
            [max_per_feed as i64],
        )?;
        self.db.execute("DELETE FROM vectors WHERE NOT EXISTS (SELECT 1 FROM items i WHERE i.feed_url=vectors.feed_url AND i.key=vectors.key)", [])?;
        self.db.execute("DELETE FROM previews WHERE NOT EXISTS (SELECT 1 FROM items i WHERE i.feed_url=previews.feed_url AND i.key=previews.key)", [])?;
        Ok(())
    }

    pub fn fetch_state(&self, feed_url: &str) -> rusqlite::Result<FetchState> {
        let j: Option<String> = self.db.query_row("SELECT json FROM fetch_state WHERE feed_url=?", [feed_url], |r| r.get(0)).optional()?;
        Ok(j.and_then(|j| toml::from_str(&j).ok()).unwrap_or_default())
    }

    pub fn put_fetch_state(&self, feed_url: &str, s: &FetchState) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO fetch_state VALUES(?,?)", [feed_url, &toml::to_string(s).unwrap()])?;
        Ok(())
    }

    /// Feed reset "Clear articles": drop every item, every fetch state (next fetch is
    /// unconditional) and every vector, in one transaction. Keeps `kv` (prefs) except the
    /// read-aloud places (`speak_resume`), which belong to the articles.
    pub fn clear_articles(&mut self) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        tx.execute_batch("DELETE FROM items; DELETE FROM fetch_state; DELETE FROM vectors; DELETE FROM previews; DELETE FROM kv WHERE k='speak_resume';")?;
        tx.commit()
    }

    /// Feed reset "Reset learning": every per-item signal back to its default.
    /// Keeps the articles and their vectors (content, not learning).
    pub fn reset_signals(&mut self) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("UPDATE items SET read=0, opened=0, opened_at=0, read_secs=0, depth=0, scrolled_past=0, shared=0,
                    less_like=0, user_tags='', rejected_tags=''", [])?;
        tx.commit()
    }

    /// Feed reset "Start over": every table emptied, `kv` (prefs) included, in one transaction.
    pub fn start_over(&mut self) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        tx.execute_batch("DELETE FROM items; DELETE FROM fetch_state; DELETE FROM vectors; DELETE FROM previews; DELETE FROM kv;")?;
        tx.commit()
    }

    pub fn kv(&self, k: &str) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT v FROM kv WHERE k=?", [k], |r| r.get(0)).optional()
    }
    pub fn set_kv(&self, k: &str, v: &str) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO kv VALUES(?,?)", [k, v])?;
        Ok(())
    }
}

/// Card preview images resolved from an item's linked page (aggregator items).
impl Store {
    /// `None`: never looked. `Some(None)`: looked, nothing usable (don't refetch).
    /// `Some(Some(url))`: the preview image.
    pub fn preview(&self, feed_url: &str, key: &str) -> rusqlite::Result<Option<Option<String>>> {
        self.db.query_row("SELECT url FROM previews WHERE feed_url=? AND key=?", [feed_url, key], |r| r.get::<_, Option<String>>(0)).optional()
    }
    /// Record what a page lookup found (`None` = the "none found" marker).
    pub fn set_preview(&self, feed_url: &str, key: &str, url: Option<&str>, now: i64) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO previews VALUES(?,?,?,?)", params![feed_url, key, url, now])?;
        Ok(())
    }
}

/// Smart-topics vectors (f32 little-endian), one per item.
impl Store {
    /// Items without a vector, newest first.
    pub fn missing_vectors(&self, limit: usize) -> rusqlite::Result<Vec<Entry>> {
        let cols = COLS.split(',').map(|c| format!("i.{}", c.trim())).collect::<Vec<_>>().join(",");
        let mut st = self.db.prepare(&format!("SELECT {cols} FROM items i LEFT JOIN vectors v ON v.feed_url=i.feed_url AND v.key=i.key
            WHERE v.v IS NULL ORDER BY COALESCE(i.published, i.fetched) DESC LIMIT ?"))?;
        let rows = st.query_map([limit as i64], entry)?;
        rows.collect()
    }
    pub fn put_vectors(&mut self, v: &[(String, String, Vec<f32>)]) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO vectors VALUES(?,?,?)")?;
            for (f, k, x) in v {
                let b: Vec<u8> = x.iter().flat_map(|f| f.to_le_bytes()).collect();
                st.execute(params![f, k, b])?;
            }
        }
        tx.commit()
    }
    /// (feed_url, key) → vector.
    pub fn vectors(&self) -> rusqlite::Result<std::collections::HashMap<(String, String), Vec<f32>>> {
        let mut st = self.db.prepare("SELECT feed_url, key, v FROM vectors")?;
        let rows = st.query_map([], |r| {
            let b: Vec<u8> = r.get(2)?;
            Ok(((r.get(0)?, r.get(1)?), b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()))
        })?;
        rows.collect()
    }
    pub fn vector_count(&self) -> rusqlite::Result<usize> {
        self.db.query_row("SELECT COUNT(*) FROM vectors", [], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }
    pub fn clear_vectors(&self) -> rusqlite::Result<()> { self.db.execute("DELETE FROM vectors", []).map(|_| ()) }
}

// ===== LowdownStore (event vectors in files/lowdown.db) =====

/// Separate SQLite store for event vectors, living in `files/lowdown.db`.
/// The caller is responsible for the path; typical usage opens
/// `<feed_dir>/../lowdown.db` (same parent as `files/feed`).
pub struct LowdownStore { db: Connection }

impl LowdownStore {
    /// Open or create the store at `path`. Creates the schema if missing.
    pub fn open(path: &std::path::Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS event_vectors(
               key TEXT PRIMARY KEY,
               text_hash TEXT NOT NULL,
               v BLOB NOT NULL,
               end_secs INTEGER NOT NULL DEFAULT 0
             );"
        )?;
        Ok(Self { db })
    }

    /// Open an in-memory store (for testing).
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::open(std::path::Path::new(":memory:"))
    }

    /// Upsert a vector for `key`. If a row already exists with the same `text_hash`,
    /// the write is skipped and `false` is returned. Returns `true` if a write occurred.
    pub fn put_event_vec(&self, key: &str, text_hash: &str, v: &[f32], end_secs: i64) -> rusqlite::Result<bool> {
        // Check if we already have this key with the same text_hash
        let same: bool = self.db.query_row(
            "SELECT 1 FROM event_vectors WHERE key=? AND text_hash=?",
            [key, text_hash],
            |_| Ok(()),
        ).optional()?.is_some();

        if same {
            return Ok(false);
        }

        let blob: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
        self.db.execute(
            "INSERT OR REPLACE INTO event_vectors(key, text_hash, v, end_secs) VALUES(?,?,?,?)",
            rusqlite::params![key, text_hash, blob, end_secs],
        )?;
        Ok(true)
    }

    /// Get a stored vector by key. Returns `(text_hash, vector)` or `None`.
    pub fn get_event_vec(&self, key: &str) -> rusqlite::Result<Option<(String, Vec<f32>)>> {
        let row = self.db.query_row(
            "SELECT text_hash, v FROM event_vectors WHERE key=?",
            [key],
            |r| {
                let hash: String = r.get(0)?;
                let blob: Vec<u8> = r.get(1)?;
                let v: Vec<f32> = blob.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                Ok((hash, v))
            },
        ).optional()?;
        Ok(row)
    }

    /// Delete rows whose `end_secs` is earlier than `cutoff_secs`.
    /// Caller computes `cutoff_secs = now - 86400` (24 hours ago) from snapshot data.
    pub fn prune_ended_before(&self, cutoff_secs: i64) -> rusqlite::Result<usize> {
        let n = self.db.execute("DELETE FROM event_vectors WHERE end_secs > 0 AND end_secs < ?", [cutoff_secs])?;
        Ok(n)
    }

    /// Delete the entire lowdown.db file. Call this when smart topics are removed
    /// or READ_CALENDAR is revoked (checked on resume).
    pub fn remove_db(path: &std::path::Path) -> std::io::Result<()> {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        // Remove WAL and SHM files too
        let wal = path.with_extension("db-wal");
        let shm = path.with_extension("db-shm");
        if wal.exists() { let _ = std::fs::remove_file(&wal); }
        if shm.exists() { let _ = std::fs::remove_file(&shm); }
        Ok(())
    }

    /// Number of stored event vectors.
    pub fn count(&self) -> rusqlite::Result<usize> {
        self.db.query_row("SELECT COUNT(*) FROM event_vectors", [], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    /// Remove a single event vector by key.
    pub fn remove(&self, key: &str) -> rusqlite::Result<bool> {
        let n = self.db.execute("DELETE FROM event_vectors WHERE key=?", [key])?;
        Ok(n > 0)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Flag { Shared, LessLike }

#[cfg(test)]
mod reset_tests {
    use super::*;

    fn item(k: &str) -> Item {
        Item { feed_url: "f".into(), key: k.into(), title: k.into(), link: None, published: None, summary: None,
               thumbnail: None, categories: vec![], content: None, words: 0, author: None }
    }

    #[test]
    fn history_lists_opened_articles_latest_first() {
        let mut s = Store::in_memory().unwrap();
        s.upsert(&[item("a"), item("b"), item("c")], 100).unwrap();
        s.opened("f", "a").unwrap();
        // Force distinct open times (strftime has 1 s resolution).
        s.db.execute("UPDATE items SET opened_at=10 WHERE key='a'", []).unwrap();
        s.opened("f", "c").unwrap();
        let h = s.history(10).unwrap();
        assert_eq!(h.iter().map(|e| e.item.key.as_str()).collect::<Vec<_>>(), vec!["c", "a"]);
        assert!(h[0].opened_at > 10, "opened_at set on open");
        assert!(h.iter().all(|e| e.opened && e.read));
    }

    #[test]
    fn old_schema_gains_author_column_and_keeps_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("feed.db");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch("CREATE TABLE items(
               feed_url TEXT NOT NULL, key TEXT NOT NULL, title TEXT NOT NULL,
               link TEXT, published INTEGER, summary TEXT, thumbnail TEXT,
               categories TEXT NOT NULL DEFAULT '', content TEXT, words INTEGER NOT NULL DEFAULT 0,
               fetched INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0, opened INTEGER NOT NULL DEFAULT 0,
               read_secs REAL NOT NULL DEFAULT 0, depth REAL NOT NULL DEFAULT 0,
               scrolled_past INTEGER NOT NULL DEFAULT 0, shared INTEGER NOT NULL DEFAULT 0,
               less_like INTEGER NOT NULL DEFAULT 0,
               user_tags TEXT NOT NULL DEFAULT '', rejected_tags TEXT NOT NULL DEFAULT '',
               PRIMARY KEY(feed_url, key));
             INSERT INTO items(feed_url,key,title,fetched,read) VALUES('f','old','Old',5,1);").unwrap();
        }
        let mut s = Store::open(&path).unwrap();
        let old = s.get("f", "old").unwrap().unwrap();
        assert_eq!((old.item.author, old.read), (None, true));
        s.upsert(&[Item { author: Some("Jane Doe".into()), ..item("new") }], 10).unwrap();
        assert_eq!(s.get("f", "new").unwrap().unwrap().item.author.as_deref(), Some("Jane Doe"));
        drop(s);
        // Reopening an already-migrated DB is a no-op.
        let s = Store::open(&path).unwrap();
        assert_eq!(s.get("f", "new").unwrap().unwrap().item.author.as_deref(), Some("Jane Doe"));
    }
    fn n(s: &Store, t: &str) -> i64 { s.db.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap() }

    fn seeded() -> Store {
        let mut s = Store::in_memory().unwrap();
        s.upsert(&[item("a"), item("b")], 100).unwrap();
        s.put_fetch_state("f", &FetchState::default()).unwrap();
        s.put_vectors(&[("f".into(), "a".into(), vec![1.0, 2.0])]).unwrap();
        s.set_kv("prefs", "{}").unwrap();
        s.opened("f", "a").unwrap();
        s.reading("f", "a", 12.0, 0.7).unwrap();
        s.scrolled_past("f", "b", true).unwrap();
        s.flag("f", "a", Flag::Shared).unwrap();
        s.flag("f", "b", Flag::LessLike).unwrap();
        s.set_tags("f", "a", &["x".into()], &["y".into()]).unwrap();
        s
    }

    #[test]
    fn clear_articles_empties_items_fetch_state_vectors_keeps_kv() {
        let mut s = seeded();
        s.clear_articles().unwrap();
        assert_eq!((n(&s, "items"), n(&s, "fetch_state"), n(&s, "vectors")), (0, 0, 0));
        assert_eq!(s.kv("prefs").unwrap().as_deref(), Some("{}"));
    }

    #[test]
    fn reset_signals_zeroes_signals_keeps_articles_and_vectors() {
        let mut s = seeded();
        s.reset_signals().unwrap();
        assert_eq!(n(&s, "items"), 2);
        assert_eq!(s.vector_count().unwrap(), 1);
        for k in ["a", "b"] {
            let e = s.get("f", k).unwrap().unwrap();
            assert!(!e.read && !e.opened && !e.scrolled_past && !e.shared && !e.less_like, "{k}: {e:?}");
            assert_eq!((e.read_secs, e.depth), (0.0, 0.0));
            assert!(e.user_tags.is_empty() && e.rejected_tags.is_empty());
        }
        assert_eq!(s.kv("prefs").unwrap().as_deref(), Some("{}"));
    }

    #[test]
    fn start_over_matches_a_fresh_store() {
        let mut s = seeded();
        let mut p = crate::prefs::Prefs { smart_topics: true, mark_read_on_scroll: false, density: crate::prefs::Density::Compact, ..Default::default() };
        p.scripts.insert("s".into(), "1".into());
        p.reading.font = crate::prefs::ReadFont::Serif;
        p.reading.theme = crate::prefs::ReadTheme::Night;
        p.save(&s).unwrap();
        s.start_over().unwrap();
        let fresh = Store::in_memory().unwrap();
        for t in ["items", "fetch_state", "vectors", "kv"] { assert_eq!(n(&s, t), n(&fresh, t), "{t}") }
        assert_eq!(n(&s, "kv"), 0);
        assert_eq!(crate::prefs::Prefs::load(&s), crate::prefs::Prefs::default());
        assert!(!crate::prefs::Prefs::load(&s).smart_topics);
        assert_eq!(crate::prefs::Prefs::load(&s).reading, crate::prefs::Reading::default());
    }

    #[test]
    fn preview_cache_and_none_marker() {
        let mut s = Store::in_memory().unwrap();
        s.upsert(&[item("a"), item("b")], 1_000).unwrap();
        assert_eq!(s.preview("f", "a").unwrap(), None, "never looked");
        s.set_preview("f", "a", Some("https://e.com/a.jpg"), 1).unwrap();
        s.set_preview("f", "b", None, 1).unwrap();
        assert_eq!(s.preview("f", "a").unwrap(), Some(Some("https://e.com/a.jpg".into())));
        assert_eq!(s.preview("f", "b").unwrap(), Some(None), "none marker sticks");
        let all = s.all(10).unwrap();
        let th = |k: &str| all.iter().find(|e| e.item.key == k).unwrap().item.thumbnail.clone();
        assert_eq!(th("a").as_deref(), Some("https://e.com/a.jpg"));
        assert_eq!(th("b"), None);
        // The feed's own thumbnail beats a resolved preview.
        let mut own = item("a");
        own.thumbnail = Some("https://f/own.jpg".into());
        s.upsert(&[own], 1_001).unwrap();
        assert_eq!(s.all(10).unwrap().iter().find(|e| e.item.key == "a").unwrap().item.thumbnail.as_deref(), Some("https://f/own.jpg"));
        s.clear_articles().unwrap();
        assert_eq!(n(&s, "previews"), 0);
    }

    #[test]
    fn previews_table_migrates_an_old_db() {
        let dir = std::env::temp_dir().join(format!("tang-prev-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("old.db");
        let _ = std::fs::remove_file(&path);
        {
            // A store from before previews existed: no `previews` table.
            let s = Store::open(&path).unwrap();
            s.db.execute_batch("DROP TABLE previews;").unwrap();
            let mut s = s;
            s.upsert(&[item("a")], 1_000).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.all(10).unwrap().len(), 1, "items kept");
        assert_eq!(s.preview("f", "a").unwrap(), None);
        s.set_preview("f", "a", None, 1).unwrap();
        assert_eq!(n(&s, "previews"), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
