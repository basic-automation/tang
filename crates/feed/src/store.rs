use crate::model::Item;
use rusqlite::{params, Connection};

pub struct Store { db: Connection }

pub const DEFAULT_MAX_PER_FEED: usize = 500;
pub const DEFAULT_MAX_AGE_SECS: i64 = 30 * 86_400;

impl Store {
    pub fn open(path: &std::path::Path) -> rusqlite::Result<Self> { Self::init(Connection::open(path)?) }
    pub fn in_memory() -> rusqlite::Result<Self> { Self::init(Connection::open_in_memory()?) }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS items(
               feed_url TEXT NOT NULL, key TEXT NOT NULL, title TEXT NOT NULL,
               link TEXT, published INTEGER, summary TEXT, thumbnail TEXT,
               fetched INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0,
               PRIMARY KEY(feed_url, key));
             CREATE INDEX IF NOT EXISTS items_pub ON items(published DESC);",
        )?;
        Ok(Self { db })
    }

    /// Insert new items; existing keys keep their read state. Returns count inserted.
    pub fn upsert(&mut self, items: &[Item], now: i64) -> rusqlite::Result<usize> {
        let tx = self.db.transaction()?;
        let mut n = 0;
        {
            let mut st = tx.prepare(
                "INSERT INTO items(feed_url,key,title,link,published,summary,thumbnail,fetched)
                 VALUES(?,?,?,?,?,?,?,?)
                 ON CONFLICT(feed_url,key) DO UPDATE SET title=excluded.title,
                   link=excluded.link, summary=excluded.summary, thumbnail=excluded.thumbnail",
            )?;
            for i in items {
                st.execute(params![i.feed_url, i.key, i.title, i.link, i.published, i.summary, i.thumbnail, now])?;
                n += 1;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn set_read(&self, feed_url: &str, key: &str, read: bool) -> rusqlite::Result<()> {
        self.db.execute("UPDATE items SET read=? WHERE feed_url=? AND key=?", params![read, feed_url, key])?;
        Ok(())
    }

    /// Newest first (undated items sort by fetch time). (item, read)
    pub fn latest(&self, limit: usize) -> rusqlite::Result<Vec<(Item, bool)>> {
        let mut st = self.db.prepare(
            "SELECT feed_url,key,title,link,published,summary,thumbnail,read FROM items
             ORDER BY COALESCE(published, fetched) DESC LIMIT ?",
        )?;
        let rows = st.query_map([limit as i64], |r| {
            Ok((Item { feed_url: r.get(0)?, key: r.get(1)?, title: r.get(2)?, link: r.get(3)?,
                       published: r.get(4)?, summary: r.get(5)?, thumbnail: r.get(6)? }, r.get(7)?))
        })?;
        rows.collect()
    }

    pub fn count(&self, feed_url: &str) -> rusqlite::Result<usize> {
        self.db.query_row("SELECT COUNT(*) FROM items WHERE feed_url=?", [feed_url], |r| r.get::<_, i64>(0)).map(|n| n as usize)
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
        Ok(())
    }
}
