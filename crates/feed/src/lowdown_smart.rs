//! The Lowdown's smart step (ROADMAP Phase 9, "Reuse the Phase 7.5 smart stack").
//!
//! Runs only inside an existing `smart_run` pass, before the feed step: embeds a small snapshot of
//! today's events (written on resume, so background passes make no calendar query), keeps their
//! vectors in `files/lowdown.db`, and writes `files/lowdown-smart.json`, which home resume only
//! reads. Ranking/matching only: nothing here writes text anyone sees.
//!
//! Features: related reads (feed items near an event in the next 4 h), the Between pick (a Digest
//! item near today's events), dedupe (one event across two calendars) and topic weighting
//! (`sim_bonus` for events near a library topic). With smart off, feed off or the model missing
//! there is no cache, and the Lowdown is exactly the template output.
use crate::smart::{dot, Embedder, Key, Topic};
use crate::store::LowdownStore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Most events one pass embeds.
pub const MAX_EVENTS: usize = 50;
/// Related reads: up to this many, at least this similar [proposed].
pub const RELATED_N: usize = 2;
pub const RELATED_MIN: f32 = 0.5;
/// Related reads only for events starting within this many minutes.
pub const RELATED_WINDOW_MIN: i64 = 4 * 60;
/// Dedupe: this similar and starting within ±5 min → one event.
pub const DEDUPE_MIN: f32 = 0.92;
pub const DEDUPE_START_SECS: i64 = 5 * 60;
/// Topic weighting: bonus (≤ 0.2, the core cap) for events this close to a topic centroid.
pub const TOPIC_MIN: f32 = 0.5;
pub const TOPIC_MAX_BONUS: f64 = 0.2;
/// Vectors are pruned this long after their event ends.
pub const PRUNE_AFTER_SECS: i64 = 24 * 3600;

pub const SNAPSHOT_FILE: &str = "lowdown-snapshot.json";
pub const CACHE_FILE: &str = "lowdown-smart.json";
pub const DB_FILE: &str = "lowdown.db";

/// One event in the resume snapshot: just enough to embed and key it. No description, ever.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapEvent {
    pub calendar_id: String,
    pub event_id: i64,
    pub begin: i64,
    pub end: i64,
    pub title: String,
    #[serde(default)]
    pub location: Option<String>,
}

impl SnapEvent {
    pub fn key(&self) -> String { crate::smart::DocKey::Event(self.calendar_id.clone(), self.event_id, self.begin).as_str() }
    pub fn text(&self) -> String {
        match &self.location { Some(l) if !l.is_empty() => format!("{} · {}", self.title, l), _ => self.title.clone() }
    }
}

/// What home resume reads. Keys are [`SnapEvent::key`]s; feed items are `(feed_url, item key)`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    /// Event id → sim bonus (0…0.2) from topic weighting.
    pub sim: Vec<(i64, f64)>,
    /// Event id → up to two related feed items.
    pub related: Vec<(i64, Vec<Key>)>,
    /// Groups of event ids that are the same event on two calendars (first one kept).
    pub dupes: Vec<Vec<i64>>,
    /// The Digest item for a Between gap.
    pub between: Option<Key>,
}

pub fn snapshot_path(files: &Path) -> PathBuf { files.join(SNAPSHOT_FILE) }
pub fn cache_path(files: &Path) -> PathBuf { files.join(CACHE_FILE) }
pub fn db_path(files: &Path) -> PathBuf { files.join(DB_FILE) }

/// Write the resume snapshot (today's events, capped). Called on home resume.
pub fn write_snapshot(files: &Path, events: &[SnapEvent]) -> std::io::Result<()> {
    let n = events.len().min(MAX_EVENTS);
    let tmp = snapshot_path(files).with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&events[..n]).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, snapshot_path(files))
}

pub fn read_snapshot(files: &Path) -> Vec<SnapEvent> {
    std::fs::read(snapshot_path(files)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn read_cache(files: &Path) -> Option<Cache> {
    std::fs::read(cache_path(files)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// Smart off / model removed / READ_CALENDAR revoked: drop every Lowdown vector and cache.
pub fn forget(files: &Path) {
    let _ = LowdownStore::remove_db(&db_path(files));
    let _ = std::fs::remove_file(cache_path(files));
    let _ = std::fs::remove_file(snapshot_path(files));
}

/// FNV-1a over the embedded text: re-embed only when it changes.
pub fn text_hash(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() { h ^= b as u64; h = h.wrapping_mul(0x100000001b3) }
    format!("{h:016x}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventPass { pub embedded: usize, pub time: Duration }

/// Embed snapshot events whose text changed (≤ [`MAX_EVENTS`]), prune old vectors, and return
/// each event's vector. Stops embedding after `budget`; events left over keep their old vector.
pub fn embed_events(
    store: &LowdownStore,
    emb: &mut dyn Embedder,
    events: &[SnapEvent],
    now: i64,
    budget: Duration,
) -> Result<(EventPass, HashMap<i64, Vec<f32>>), String> {
    let t0 = Instant::now();
    let events = &events[..events.len().min(MAX_EVENTS)];
    let mut todo = vec![];
    let mut vecs = HashMap::new();
    for e in events {
        let h = text_hash(&e.text());
        match store.get_event_vec(&e.key()).map_err(|e| e.to_string())? {
            Some((old, v)) if old == h => { vecs.insert(e.event_id, v); }
            _ => todo.push((e, h)),
        }
    }
    let mut embedded = 0;
    for chunk in todo.chunks(crate::smart::BATCH) {
        if t0.elapsed() > budget { break }
        let texts: Vec<String> = chunk.iter().map(|(e, _)| e.text()).collect();
        let v = emb.embed(&texts)?;
        for ((e, h), v) in chunk.iter().zip(v) {
            store.put_event_vec(&e.key(), h, &v, e.end).map_err(|e| e.to_string())?;
            vecs.insert(e.event_id, v);
            embedded += 1;
        }
    }
    store.prune_ended_before(now - PRUNE_AFTER_SECS).map_err(|e| e.to_string())?;
    Ok((EventPass { embedded, time: t0.elapsed() }, vecs))
}

/// Up to `n` feed items with cosine ≥ `min` to `v`, best first (ties by key, so stable).
pub fn related(v: &[f32], feed: &HashMap<Key, Vec<f32>>, n: usize, min: f32) -> Vec<(Key, f32)> {
    let mut out: Vec<(Key, f32)> = feed.iter().map(|(k, x)| (k.clone(), dot(v, x))).filter(|(_, s)| *s >= min).collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
    out.truncate(n);
    out
}

/// Between pick: the Digest item closest to today's events, plus its For you score (0…1).
pub fn between_pick(digest: &[(Key, f64)], feed: &HashMap<Key, Vec<f32>>, day: &[&Vec<f32>]) -> Option<Key> {
    digest.iter()
        .map(|(k, fy)| {
            let sim = feed.get(k).map_or(0.0, |x| day.iter().map(|d| dot(d, x)).fold(0.0f32, f32::max));
            (k, sim as f64 + fy)
        })
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(b.0.cmp(a.0)))
        .map(|(k, _)| k.clone())
}

/// Dedupe: events on different calendars, starting within ±5 min, with cosine ≥ 0.92 → one group.
pub fn dupes(events: &[SnapEvent], vecs: &HashMap<i64, Vec<f32>>) -> Vec<Vec<i64>> {
    let mut groups: Vec<Vec<i64>> = vec![];
    let mut taken = std::collections::HashSet::new();
    for (i, a) in events.iter().enumerate() {
        if taken.contains(&a.event_id) { continue }
        let Some(va) = vecs.get(&a.event_id) else { continue };
        let mut g = vec![a.event_id];
        for b in &events[i + 1..] {
            if b.calendar_id == a.calendar_id || taken.contains(&b.event_id) { continue }
            if (b.begin - a.begin).abs() > DEDUPE_START_SECS { continue }
            if vecs.get(&b.event_id).is_some_and(|vb| dot(va, vb) >= DEDUPE_MIN) { g.push(b.event_id) }
        }
        if g.len() > 1 { taken.extend(g.iter().copied()); groups.push(g) }
    }
    groups
}

/// Unit centroid of each topic's vectors.
pub fn centroids(topics: &[Topic], feed: &HashMap<Key, Vec<f32>>) -> Vec<Vec<f32>> {
    topics.iter().filter_map(|t| {
        let vs: Vec<&Vec<f32>> = t.keys.iter().filter_map(|k| feed.get(k)).collect();
        let d = vs.first()?.len();
        let mut c = vec![0f32; d];
        for v in &vs { for (a, b) in c.iter_mut().zip(v.iter()) { *a += b } }
        let n = c.iter().map(|x| x * x).sum::<f32>().sqrt();
        (n > 0.0).then(|| c.iter().map(|x| x / n).collect())
    }).collect()
}

/// Topic weighting: 0 below [`TOPIC_MIN`], rising linearly to [`TOPIC_MAX_BONUS`] at cosine 1.
pub fn topic_bonus(v: &[f32], cents: &[Vec<f32>]) -> f64 {
    let best = cents.iter().map(|c| dot(v, c)).fold(f32::MIN, f32::max);
    if best < TOPIC_MIN { return 0.0 }
    (((best - TOPIC_MIN) / (1.0 - TOPIC_MIN)) as f64 * TOPIC_MAX_BONUS).clamp(0.0, TOPIC_MAX_BONUS)
}

/// Everything the feed side gives the step.
pub struct FeedSide<'a> {
    pub vecs: &'a HashMap<Key, Vec<f32>>,
    pub topics: &'a [Topic],
    /// Digest items with their For you score (0…1).
    pub digest: &'a [(Key, f64)],
}

/// Build the cache from event vectors and the feed side. Pure.
pub fn build_cache(events: &[SnapEvent], vecs: &HashMap<i64, Vec<f32>>, feed: &FeedSide, now: i64) -> Cache {
    let cents = centroids(feed.topics, feed.vecs);
    let mut c = Cache::default();
    for e in events {
        let Some(v) = vecs.get(&e.event_id) else { continue };
        let b = topic_bonus(v, &cents);
        if b > 0.0 { c.sim.push((e.event_id, b)) }
        let until = (e.begin - now) / 60;
        if (0..=RELATED_WINDOW_MIN).contains(&until) {
            let r: Vec<Key> = related(v, feed.vecs, RELATED_N, RELATED_MIN).into_iter().map(|(k, _)| k).collect();
            if !r.is_empty() { c.related.push((e.event_id, r)) }
        }
    }
    c.dupes = dupes(events, vecs);
    let today: Vec<&Vec<f32>> = events.iter().filter_map(|e| vecs.get(&e.event_id)).collect();
    if !today.is_empty() { c.between = between_pick(feed.digest, feed.vecs, &today) }
    c
}

/// The whole step: snapshot → vectors → cache file. Returns the pass for `feed-log.csv`
/// (`cal_embedded`, `cal_ms`). No snapshot → nothing to do and any old cache is removed.
pub fn run(files: &Path, emb: &mut dyn Embedder, feed: &FeedSide, now: i64, budget: Duration) -> Result<EventPass, String> {
    let events = read_snapshot(files);
    if events.is_empty() {
        let _ = std::fs::remove_file(cache_path(files));
        return Ok(EventPass { embedded: 0, time: Duration::ZERO });
    }
    let store = LowdownStore::open(&db_path(files)).map_err(|e| e.to_string())?;
    let (pass, vecs) = embed_events(&store, emb, &events, now, budget)?;
    let cache = build_cache(&events, &vecs, feed, now);
    let tmp = cache_path(files).with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&cache).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, cache_path(files)).map_err(|e| e.to_string())?;
    Ok(pass)
}

/// Resume side: turn the cache into ranking signals. `None` (smart off, feed off, model missing,
/// no pass yet) → default signals, i.e. exactly the template-only Lowdown.
pub fn signals(cache: Option<&Cache>, leave_buffer_min: i64) -> tang_core::lowdown::Signals {
    let mut s = tang_core::lowdown::Signals { leave_buffer_min, ..Default::default() };
    if let Some(c) = cache {
        s.related = c.related.iter().map(|(id, keys)| (*id, keys.len())).collect();
        s.between_pick = c.between.is_some();
        if !c.sim.is_empty() {
            s.sim_bonus_pct = TOPIC_MAX_BONUS;
            s.similarity = c.sim.clone();
        }
    }
    s
}

/// Drop the later copies of deduped events (keeps the first of each group).
pub fn drop_dupes(day: &mut Vec<tang_core::lowdown::Event>, cache: Option<&Cache>) {
    let Some(c) = cache else { return };
    let gone: std::collections::HashSet<i64> = c.dupes.iter().flat_map(|g| g[1..].iter().copied()).collect();
    day.retain(|e| !gone.contains(&e.id));
}

/// Owned feed-side inputs, read from the feed store inside a smart pass.
pub struct FeedInputs { pub vecs: HashMap<Key, Vec<f32>>, pub topics: Vec<Topic>, pub digest: Vec<(Key, f64)> }

impl FeedInputs {
    pub fn side(&self) -> FeedSide<'_> { FeedSide { vecs: &self.vecs, topics: &self.topics, digest: &self.digest } }

    /// Vectors, library topics, and a Digest stand-in: the top 20 unread For you items with a
    /// rank-based score (1 → 0). Subscriptions aren't in the store, so feed tags/titles are not
    /// used here (DECISIONS.md 2026-12-09).
    pub fn load(store: &crate::store::Store, now: i64) -> Self {
        let vecs = store.vectors().unwrap_or_default();
        let entries = store.all(500).unwrap_or_default();
        let topics = crate::smart::topics(&entries, &vecs);
        let p = crate::prefs::Prefs::load(store);
        let ctx = crate::rank::Ctx { now, subs: &[], tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: (now / 3600) as u64, tag_filter: None };
        let unread: Vec<_> = entries.into_iter().filter(|e| !e.read).collect();
        let list = match crate::rank::rank(&unread, &crate::rank::Algorithm::ForYou, &ctx, None) {
            crate::rank::Output::List(v) => v, _ => vec![],
        };
        let n = list.len().min(20);
        let digest = list.iter().take(n).enumerate()
            .map(|(i, r)| ((r.entry.item.feed_url.clone(), r.entry.item.key.clone()), 1.0 - i as f64 / n.max(1) as f64))
            .collect();
        Self { vecs, topics, digest }
    }
}
