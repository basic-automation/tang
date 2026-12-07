//! Ties subscriptions (TOML), the item store (SQLite) and the fetch policy together.
use crate::fetch::{FetchState, Outcome, Transport};
use crate::model::{Subscription, Subscriptions};
use crate::parse;
use crate::store::{Store, DEFAULT_MAX_AGE_SECS, DEFAULT_MAX_PER_FEED};
use std::path::{Path, PathBuf};

pub const SUBS_FILE: &str = "feeds.toml";
pub const DB_FILE: &str = "feed.db";
/// The periodic job's default interval (charging + unmetered only).
pub const JOB_INTERVAL_SECS: i64 = 2 * 3600;

pub struct Engine {
    dir: Option<PathBuf>,
    pub subs: Subscriptions,
    pub store: Store,
    /// Background job: never write feeds.toml (the UI may have changed it meanwhile).
    pub read_only_subs: bool,
    /// Bumped on every subscription change (lets the UI cache its copy).
    pub gen: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub fetched: usize,
    pub new_items: usize,
    /// (feed url, error)
    pub errors: Vec<(String, String)>,
    /// Every attempted fetch failed at the transport level → show "Offline · showing cached".
    pub offline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedStatus {
    pub url: String,
    pub title: String,
    pub muted: bool,
    pub last_success: Option<i64>,
    pub error: Option<String>,
    pub items: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)] Db(#[from] rusqlite::Error),
    #[error(transparent)] Io(#[from] std::io::Error),
    #[error(transparent)] Toml(#[from] toml::de::Error),
    #[error(transparent)] Refused(#[from] crate::fetch::Refused),
    #[error("already subscribed")] Duplicate,
}

impl Engine {
    pub fn open(dir: &Path) -> Result<Self, Error> {
        std::fs::create_dir_all(dir)?;
        let subs = match std::fs::read_to_string(dir.join(SUBS_FILE)) {
            // Older builds stored "a, b" as one tag: split on load.
            Ok(s) => Subscriptions::from_toml(&s)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Subscriptions::default(),
            Err(e) => return Err(e.into()),
        };
        let mut e = Self { dir: Some(dir.into()), subs, store: Store::open(&dir.join(DB_FILE))?, read_only_subs: false, gen: 0 };
        // Duplicate URLs merge their tags and are removed; "a, b" tags split.
        // Saved at once so feeds.toml holds one entry per feed.
        let before = e.subs.feeds.clone();
        e.subs.feeds = merge_dupes(std::mem::take(&mut e.subs.feeds));
        if e.subs.feeds != before { e.save()?; e.gen = 0; }
        Ok(e)
    }

    pub fn in_memory() -> Self { Self { dir: None, subs: Subscriptions::default(), store: Store::in_memory().unwrap(), read_only_subs: false, gen: 0 } }

    pub fn save(&mut self) -> Result<(), Error> {
        self.gen += 1;
        if self.read_only_subs { return Ok(()) }
        if let Some(d) = &self.dir {
            let tmp = d.join(format!("{SUBS_FILE}.tmp"));
            std::fs::write(&tmp, self.subs.to_toml())?;
            std::fs::rename(tmp, d.join(SUBS_FILE))?;
        }
        Ok(())
    }

    pub fn find(&self, url: &str) -> Option<&Subscription> { self.subs.feeds.iter().find(|f| f.url == url) }
    pub fn find_mut(&mut self, url: &str) -> Option<&mut Subscription> { self.subs.feeds.iter_mut().find(|f| f.url == url) }

    pub fn subscribe(&mut self, mut sub: Subscription) -> Result<(), Error> {
        sub.normalize_tags();
        crate::fetch::check_url(&sub.url)?;
        // Same URL again: its tags join the existing feed's.
        if let Some(have) = self.find_mut(&sub.url) {
            merge_into(have, sub);
            self.save()?;
            return Err(Error::Duplicate);
        }
        self.subs.feeds.push(sub);
        self.save()
    }

    /// Add many (OPML / lists); skips duplicates and HTTP. Returns (added, refused-as-http).
    pub fn subscribe_all(&mut self, subs: Vec<Subscription>) -> Result<(usize, usize), Error> {
        let (mut added, mut http) = (0, 0);
        for mut s in subs {
            s.normalize_tags();
            if crate::fetch::check_url(&s.url).is_err() { http += 1; continue }
            match self.find_mut(&s.url) {
                Some(have) => merge_into(have, s),
                None => { self.subs.feeds.push(s); added += 1 }
            }
        }
        self.save()?;
        Ok((added, http))
    }

    /// Feed reset "Start over": as if the feed had never been used. No subscriptions
    /// (feeds.toml deleted, like a fresh dir), every table emptied (`kv`/prefs included)
    /// and the smart-topics model deleted. Caller holds the engine lock.
    pub fn start_over(&mut self) -> Result<(), Error> {
        self.subs = Subscriptions::default();
        self.gen += 1;
        self.store.start_over()?;
        if let Some(d) = &self.dir {
            match std::fs::remove_file(d.join(SUBS_FILE)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            let m = crate::smart::dir(d);
            if m.exists() { std::fs::remove_dir_all(m)? }
        }
        Ok(())
    }

    pub fn remove(&mut self, url: &str) -> Result<(), Error> {
        self.subs.feeds.retain(|f| f.url != url);
        self.store.remove_feed(url)?;
        self.save()
    }

    pub fn edit(&mut self, url: &str, f: impl FnOnce(&mut Subscription)) -> Result<(), Error> {
        if let Some(s) = self.find_mut(url) { f(s); s.normalize_tags() }
        self.save()
    }

    pub fn tags(&self) -> Vec<String> {
        let mut t: Vec<String> = Vec::new();
        for f in &self.subs.feeds { for x in &f.tags { if !t.contains(x) { t.push(x.clone()) } } }
        t
    }

    /// Feeds due at `now`. `open_page` = the −1 page was just opened (15-min freshness rule);
    /// otherwise the periodic job (per-feed floor, default job interval). Muted feeds are skipped.
    pub fn due(&self, now: i64, open_page: bool) -> Result<Vec<String>, Error> {
        let mut out = vec![];
        for f in self.subs.feeds.iter().filter(|f| !f.muted) {
            let min_age = if open_page { crate::fetch::OPEN_REFRESH_AGE_SECS } else { f.refresh_floor_secs.max(JOB_INTERVAL_SECS - 300) };
            if self.store.fetch_state(&f.url)?.due(now, min_age) { out.push(f.url.clone()) }
        }
        Ok(out)
    }

    /// Fetch the given feeds (sequentially; feeds are small and this runs off the UI thread).
    pub fn refresh(&mut self, t: &dyn Transport, urls: &[String], now: i64) -> Result<Report, Error> {
        let mut rep = Report::default();
        let mut transport_failures = 0;
        for url in urls {
            let mut st: FetchState = self.store.fetch_state(url)?;
            let req = match st.request(url) {
                Ok(r) => r,
                Err(e) => { rep.errors.push((url.clone(), e.to_string())); continue }
            };
            let out = t.get(&req);
            rep.fetched += 1;
            if matches!(out, Outcome::Failed(_)) { transport_failures += 1 }
            // ttl only known after parsing; fold first with none, then re-apply the hint.
            if let Some(body) = st.apply(now, out, None) {
                match parse::parse(url, &body) {
                    Ok(p) => {
                        rep.new_items += self.store.upsert(&p.items, now)?;
                        if let Some(ttl) = p.ttl_secs { st.not_before = st.not_before.max(now + ttl.min(crate::fetch::MAX_BACKOFF_SECS)) }
                        if let Some(f) = self.find_mut(url) { if f.title.is_empty() || f.title == f.url { f.title = p.title } }
                    }
                    Err(e) => { st.apply(now, Outcome::Failed(e.to_string()), None); }
                }
            }
            if let Some(e) = &st.last_error { rep.errors.push((url.clone(), e.clone())) }
            self.store.put_fetch_state(url, &st)?;
        }
        rep.offline = rep.fetched > 0 && transport_failures == rep.fetched;
        self.store.prune(now, DEFAULT_MAX_PER_FEED, DEFAULT_MAX_AGE_SECS)?;
        self.save()?;
        Ok(rep)
    }

    pub fn status(&self) -> Result<Vec<FeedStatus>, Error> {
        self.subs.feeds.iter().map(|f| {
            let st = self.store.fetch_state(&f.url)?;
            Ok(FeedStatus { url: f.url.clone(), title: f.title.clone(), muted: f.muted, last_success: st.last_success,
                            error: st.last_error, items: self.store.count(&f.url)? })
        }).collect()
    }

    /// Oldest successful refresh across unmuted feeds — the header's "updated N ago".
    pub fn last_refreshed(&self) -> Result<Option<i64>, Error> {
        let mut best: Option<i64> = None;
        for f in self.subs.feeds.iter().filter(|f| !f.muted) {
            if let Some(t) = self.store.fetch_state(&f.url)?.last_success { best = Some(best.map_or(t, |b: i64| b.max(t))) }
        }
        Ok(best)
    }
}

/// "now", "4 min", "3 h", "2 d" — DM Mono age labels.
pub fn age_label(now: i64, t: i64) -> String {
    let s = (now - t).max(0);
    match s { 0..=59 => "now".into(), 60..=3599 => format!("{} min", s / 60), 3600..=86_399 => format!("{} h", s / 3600), _ => format!("{} d", s / 86_400) }
}

/// Read through `m` from a UI frame without stalling it: fresh when the lock
/// is free, else the last cached value (a background reload / refresh can hold
/// the engine lock for hundreds of ms). Blocks only while nothing is cached.
pub fn read_or_cached<T, R: Clone>(m: &std::sync::Mutex<T>, cache: &mut Option<R>, f: impl FnOnce(&T) -> R) -> R {
    match m.try_lock() {
        Ok(g) => { let r = f(&g); *cache = Some(r.clone()); r }
        Err(std::sync::TryLockError::WouldBlock) if cache.is_some() => cache.clone().unwrap(),
        Err(_) => { let r = f(&m.lock().unwrap_or_else(|p| p.into_inner())); *cache = Some(r.clone()); r }
    }
}

/// Feed header status line, in the -ang voice.
pub fn status_line(now: i64, refreshing: bool, last: Option<i64>) -> String {
    match (refreshing, last) {
        (true, _) => "fetchin' the gang…".into(),
        (_, Some(t)) if now - t < 60 => "rang in just now".into(),
        (_, Some(t)) => format!("rang in {} ago", age_label(now, t)),
        (_, None) => "ain't rang yet".into(),
    }
}

/// "last worked …" clause on a failing feed's card. `None` means no success on
/// record (never fetched, or fetch state wiped by Clear the gang).
pub fn last_worked(now: i64, last: Option<i64>) -> String {
    match last { Some(t) => format!("last rang in {} ago", age_label(now, t)), None => "no clean bang on record".into() }
}

/// Fetch many requests on `workers` threads (feeds are small and mostly waiting on the network).
/// Results come back in request order.
pub fn fetch_parallel(t: &(dyn Transport + Sync), reqs: Vec<crate::fetch::Request>, workers: usize) -> Vec<(String, Outcome)> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<Outcome>>> = reqs.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let src = crate::flog::src();
    std::thread::scope(|s| {
        for _ in 0..workers.clamp(1, 16) {
            s.spawn(|| loop {
                crate::flog::set_src(src);
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(r) = reqs.get(i) else { break };
                *out[i].lock().unwrap() = Some(t.get(r));
            });
        }
    });
    reqs.into_iter().zip(out).map(|(r, o)| (r.url, o.into_inner().unwrap().unwrap_or(Outcome::Failed("not fetched".into())))).collect()
}

/// Outcomes fetched earlier (outside the engine lock), replayed through [`Engine::refresh`].
pub struct Replay(pub std::sync::Mutex<std::collections::HashMap<String, Outcome>>);
impl Replay {
    pub fn new(v: Vec<(String, Outcome)>) -> Self { Self(std::sync::Mutex::new(v.into_iter().collect())) }
}
impl Transport for Replay {
    fn get(&self, r: &crate::fetch::Request) -> Outcome { self.0.lock().unwrap().remove(&r.url).unwrap_or(Outcome::Failed("not fetched".into())) }
}

impl Engine {
    /// Conditional-GET requests for `urls` (HTTP-only feeds are skipped; refresh reports them).
    pub fn requests(&self, urls: &[String]) -> Vec<crate::fetch::Request> {
        urls.iter().filter_map(|u| self.store.fetch_state(u).ok().and_then(|s| s.request(u).ok())).collect()
    }
}

pub const FETCH_WORKERS: usize = 6;

#[cfg(test)]
mod read_or_cached_tests {
    use super::read_or_cached;
    use std::sync::Mutex;
    #[test]
    fn busy_lock_serves_cache_free_lock_refreshes() {
        let m = Mutex::new(1);
        let mut c = None;
        assert_eq!(read_or_cached(&m, &mut c, |v| *v), 1);
        *m.lock().unwrap() = 2;
        {
            let _held = m.lock().unwrap();
            // Held elsewhere (a background reload): the frame gets the cache, no wait.
            assert_eq!(read_or_cached(&m, &mut c, |v| *v), 1);
        }
        assert_eq!(read_or_cached(&m, &mut c, |v| *v), 2);
    }
}

#[cfg(test)]
mod copy_tests {
    use super::{last_worked, status_line};
    #[test]
    fn status_and_last_worked_rhyme_ang() {
        for l in [status_line(100, true, None), status_line(100, false, None), status_line(100, false, Some(90)), status_line(10_000, false, Some(100)),
                  last_worked(100, None), last_worked(10_000, Some(100))] {
            assert!(l.contains("ang"), "{l}");
        }
        assert_eq!(status_line(100, false, Some(90)), "rang in just now");
        assert_eq!(last_worked(1000, Some(400)), "last rang in 10 min ago");
    }
}

#[cfg(test)]
mod start_over_tests {
    use super::*;

    #[test]
    fn start_over_leaves_a_fresh_dir() {
        let d = std::env::temp_dir().join(format!("tang-start-over-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        {
            let mut e = Engine::open(&d).unwrap();
            e.subs.feeds.push(Subscription::new("https://x/f", "x"));
            e.save().unwrap();
            crate::prefs::Prefs { smart_topics: true, ..Default::default() }.save(&e.store).unwrap();
            std::fs::create_dir_all(crate::smart::dir(&d)).unwrap();
            std::fs::write(crate::smart::dir(&d).join("tokenizer.json"), "{}").unwrap();
            e.start_over().unwrap();
            assert!(e.subs.feeds.is_empty());
        }
        assert!(!d.join(SUBS_FILE).exists() && !crate::smart::dir(&d).exists());
        let e = Engine::open(&d).unwrap();
        assert!(e.subs.feeds.is_empty() && e.subs.lists.is_empty());
        assert_eq!(crate::prefs::Prefs::load(&e.store), crate::prefs::Prefs::default());
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// A duplicate URL's tags join the kept feed's (title kept, or taken if empty).
fn merge_into(have: &mut Subscription, dup: Subscription) {
    have.tags.extend(dup.tags);
    have.normalize_tags();
    if have.title.trim().is_empty() { have.title = dup.title }
}

/// One feed per URL: later duplicates merge their tags into the first.
fn merge_dupes(feeds: Vec<Subscription>) -> Vec<Subscription> {
    let mut out: Vec<Subscription> = Vec::with_capacity(feeds.len());
    for mut f in feeds {
        f.normalize_tags();
        match out.iter_mut().find(|o| o.url == f.url) {
            Some(have) => merge_into(have, f),
            None => out.push(f),
        }
    }
    out
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    #[test]
    fn duplicate_urls_merge_tags() {
        let mut e = Engine::in_memory();
        let mut a = Subscription::new("https://a.example/feed", "A"); a.tags = vec!["Crypto".into()];
        let mut b = Subscription::new("https://a.example/feed", ""); b.tags = vec!["Monero, crypto".into()];
        assert_eq!(e.subscribe_all(vec![a, b]).unwrap().0, 1);
        let mut c = Subscription::new("https://a.example/feed", "A"); c.tags = vec!["News".into()];
        assert!(e.subscribe(c).is_err());
        assert_eq!(e.subs.feeds.len(), 1);
        assert_eq!(e.subs.feeds[0].tags, vec!["Crypto", "Monero", "News"]);
        let mut d = Subscription::new("https://a.example/feed", "A"); d.tags = vec!["X".into()];
        let merged = merge_dupes(vec![e.subs.feeds[0].clone(), d]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].tags, vec!["Crypto", "Monero", "News", "X"]);
    }
}
