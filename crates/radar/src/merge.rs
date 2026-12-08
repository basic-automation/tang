//! Many sources → one loop. The timeline is a fixed grid (observed every 10 min, then
//! forecast every 10 min to +2 h and every 30 min after). For each slot every source
//! offers its nearest frame of the right kind; a slot's tile is painted best source
//! first and each later source only fills pixels still without coverage. A source that
//! fails (network, quota, bad key) is skipped and retried with backoff, so the others
//! carry the map until it recovers.

use crate::http::Fetch;
use crate::sources::{Frame, Kind, Source};
use crate::{blend, motion, Tile};
use crate::motion::Flow;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Debug, Default)]
pub struct Health { pub failures: u32, pub not_before: i64, pub last_error: Option<String>, pub frames: usize }

#[derive(Clone, Debug, PartialEq)]
pub struct Slot { pub time: i64, pub kind: Kind, /// (source index, frame), best first
    pub picks: Vec<(usize, Frame)> }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline { pub slots: Vec<Slot>, /// first forecast slot (= slots.len() when none)
    pub now_index: usize }

pub struct Opts { pub past_min: i64, pub horizon_min: i64 }
impl Default for Opts { fn default() -> Self { Self { past_min: 120, horizon_min: 360 } } }

/// Source tiles (decoded, pre-merge, ≈64–128 KB each). A whole loop of every source
/// at the shown zoom and its neighbours must fit, or playback refetches each pass
/// (and paid sources spend their budget again). Oldest out first.
const CACHE_CAP: usize = 2000;
/// Paid-source tiles on disk outlive this long (past window + forecast horizon).
const DISK_TTL_S: u64 = 8 * 3600;
/// Merged slot tiles: a whole loop of the page's canvas (33 slots × 12 tiles) must fit,
/// or every loop refetches and the playback stalls (≈128 KB each).
const SLOT_CAP: usize = 900;
/// How long a model forecast takes to fully replace the extrapolated radar.
const HANDOFF_SECS: f32 = 3600.0;

pub struct Radar {
    sources: Vec<Box<dyn Source>>,
    fetch: Box<dyn Fetch>,
    frames: Mutex<Vec<Vec<Frame>>>,
    health: Mutex<Vec<Health>>,
    cache: Mutex<HashMap<(u64, u8, u32, u32), Option<Tile>>>,
    /// Insertion order of `cache`, for oldest-first eviction.
    order: Mutex<std::collections::VecDeque<(u64, u8, u32, u32)>>,
    /// Where metered sources' tiles are kept across restarts (None = memory only).
    disk: Mutex<Option<std::path::PathBuf>>,
    flows: Mutex<HashMap<(u64, u8, u32, u32), motion::Flow>>,
    slots: Mutex<HashMap<(u64, u8, u32, u32), Tile>>,
    pub opts: Opts,
    /// Tile requests sent per source this session (logged on refresh).
    gets: Vec<std::sync::atomic::AtomicU64>,
    /// Request budgets of metered sources (by index), set by the app.
    budgets: Mutex<HashMap<usize, std::sync::Arc<crate::budget::Budget>>>,
}

fn epoch_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

fn backoff(failures: u32) -> i64 { (60i64 << failures.saturating_sub(1).min(5)).min(30 * 60) }

impl Radar {
    pub fn new(sources: Vec<Box<dyn Source>>, fetch: Box<dyn Fetch>) -> Self {
        let n = sources.len();
        Self { sources, fetch, frames: Mutex::new(vec![vec![]; n]), health: Mutex::new(vec![Health::default(); n]), cache: Mutex::new(HashMap::new()), order: Mutex::default(), disk: Mutex::new(None), flows: Mutex::new(HashMap::new()), slots: Mutex::new(HashMap::new()), opts: Opts::default(), gets: (0..n).map(|_| Default::default()).collect(), budgets: Mutex::new(HashMap::new()) }
    }

    pub fn sources(&self) -> &[Box<dyn Source>] { &self.sources }

    /// Meter source `id`'s requests against `limit` per month (0 = count only).
    pub fn set_budget(&self, id: &str, limit: u32, reset_day: u8, usage: crate::budget::Usage) {
        if let Some(i) = self.sources.iter().position(|s| s.id() == id) {
            self.budgets.lock().unwrap().insert(i, std::sync::Arc::new(crate::budget::Budget::with_reset(limit, reset_day, usage)));
        }
    }

    /// Each metered source's usage now (id, limit, usage), for saving and the sources sheet.
    pub fn budgets(&self, now: i64) -> Vec<(&'static str, u32, crate::budget::Usage)> {
        let b = self.budgets.lock().unwrap();
        let mut v: Vec<_> = b.iter().map(|(i, b)| (self.sources[*i].id(), b.limit, b.usage(now))).collect();
        v.sort_by_key(|x| x.0);
        v
    }

    /// Keep metered sources' tiles in `dir` across restarts; prunes stale files.
    pub fn set_disk_cache(&self, dir: std::path::PathBuf) {
        let _ = std::fs::create_dir_all(&dir);
        prune_disk(&dir);
        *self.disk.lock().unwrap() = Some(dir);
    }

    /// Named by source, frame time and tile, not the URL: signed URLs (WeatherAPI)
    /// change with every frame list, the tile behind them doesn't.
    fn disk_path(&self, si: usize, time: i64, z: u8, x: u32, y: u32) -> Option<std::path::PathBuf> {
        self.disk.lock().unwrap().as_ref().map(|d| d.join(format!("{}-{time}-{z}-{x}-{y}.t", self.sources[si].id())))
    }

    fn cache_put(&self, key: (u64, u8, u32, u32), t: Option<Tile>) {
        let mut c = self.cache.lock().unwrap();
        let mut o = self.order.lock().unwrap();
        if c.insert(key, t).is_none() { o.push_back(key) }
        while c.len() > CACHE_CAP { match o.pop_front() { Some(k) => { c.remove(&k); } None => break } }
    }

    /// Forget tiles of frames no longer on the timeline (after a refresh).
    fn drop_stale(&self) {
        let live: std::collections::HashSet<u64> = self.frames.lock().unwrap().iter().enumerate()
            .flat_map(|(si, fs)| fs.iter().map(move |fr| hash(&(si, &fr.url, fr.time)))).collect();
        let mut c = self.cache.lock().unwrap();
        c.retain(|k, _| live.contains(&k.0));
        self.order.lock().unwrap().retain(|k| c.contains_key(k));
    }

    fn budget(&self, i: usize) -> Option<std::sync::Arc<crate::budget::Budget>> { self.budgets.lock().unwrap().get(&i).cloned() }
    pub fn health(&self) -> Vec<Health> { self.health.lock().unwrap().clone() }

    /// Credits for every source with frames (the page shows these under the map).
    pub fn attribution(&self) -> Vec<&'static str> {
        let f = self.frames.lock().unwrap();
        self.sources.iter().zip(f.iter()).filter(|(_, fr)| !fr.is_empty()).map(|(s, _)| s.attribution()).collect()
    }

    /// Re-list every source's frames; failures back off and keep the last good list.
    /// Returns how many sources answered. Blocking: call off the UI thread.
    pub fn refresh(&self, now: i64) -> usize {
        let mut ok = 0;
        for (i, s) in self.sources.iter().enumerate() {
            let keep = |ok: &mut usize| *ok += usize::from(!self.frames.lock().unwrap()[i].is_empty());
            if self.health.lock().unwrap()[i].not_before > now { keep(&mut ok); continue }
            let b = self.budget(i);
            if b.as_ref().is_some_and(|b| !b.allow(now)) { keep(&mut ok); continue }
            let r = s.frames(&*self.fetch, now);
            if let Some(b) = &b { b.spend(now); if let Err(e) = &r { b.refused(now, e) } }
            let mut h = self.health.lock().unwrap();
            match r {
                Ok(fr) => { h[i] = Health { frames: fr.len(), not_before: now + s.min_refresh_s(), ..Default::default() }; self.frames.lock().unwrap()[i] = fr; ok += 1 }
                Err(e) => { let f = h[i].failures + 1; h[i] = Health { failures: f, not_before: now + backoff(f), last_error: Some(e), frames: h[i].frames } }
            }
        }
        self.drop_stale();
        if let Some(d) = self.disk.lock().unwrap().clone() { prune_disk(&d) }
        ok
    }

    /// "iem-nexrad 120, rainbow 48, …": tile requests sent per source this session.
    pub fn requests(&self) -> String {
        let g: Vec<String> = self.sources.iter().zip(&self.gets).map(|(s, n)| format!("{} {}", s.id(), n.load(std::sync::atomic::Ordering::Relaxed))).collect();
        g.join(", ")
    }

    /// Drop cached tiles (after a refresh brought new frames).
    pub fn clear_cache(&self) { self.cache.lock().unwrap().clear(); self.order.lock().unwrap().clear(); self.flows.lock().unwrap().clear(); self.slots.lock().unwrap().clear() }

    pub fn fetcher(&self) -> &dyn Fetch { &*self.fetch }

    pub fn timeline(&self, now: i64) -> Timeline {
        build_timeline(&self.frames.lock().unwrap(), now, &self.opts)
    }

    /// The merged tile for a slot. Blocking (fetches missing source tiles); call off
    /// the UI thread. Never fails: with every source down it is all NO_DATA.
    pub fn tile(&self, slot: &Slot, z: u8, x: u32, y: u32) -> Tile {
        // Best source first; stop once a source covers the whole tile at full weight.
        let mut layers: Vec<(Tile, Vec<f32>)> = vec![];
        for (si, fr) in &slot.picks {
            let s = &self.sources[*si];
            if s.coverage().is_some_and(|b| !b.touches(z, x, y)) { continue }
            let Some(t) = self.source_tile(*si, fr, z, x, y) else { continue };
            let w = blend::weights(&t, s.coverage().as_ref(), blend::FEATHER_PX);
            let full = w.iter().all(|v| *v >= 1.0);
            layers.push((t, w));
            if full { break }
        }
        // Composite from the lowest priority up: each layer fades in over its edges.
        let mut out = Tile::empty(z, x, y);
        for (t, w) in layers.iter().rev() { blend::over(&mut out, t, w) }
        out
    }

    /// The map at a fractional timeline position (0 = first slot). Between two slots it
    /// morphs along the echoes' motion instead of cross-fading, and the first forecast
    /// hour eases from the extrapolated last radar frame into a model forecast (HRRR),
    /// so the loop never jumps at "now".
    /// Like [`motion::flow`] but builds a [`motion::Neighbourhood`] for `b` from
    /// cached adjacent tiles in the same slot, so edge-block matching sees past
    /// the tile border.  Falls back to [`motion::flow`] when no neighbours are cached.
    fn flow_with_neighbours(&self, a: &Tile, b: &Tile, tl: &Timeline, b_slot: usize, z: u8, x: u32, y: u32) -> Flow {
        let bk = slot_key(tl, b_slot);
        let slots = self.slots.lock().unwrap();
        let left = if x > 0 { slots.get(&(bk, z, x - 1, y)) } else { None };
        let right = slots.get(&(bk, z, x + 1, y));
        let up = if y > 0 { slots.get(&(bk, z, x, y - 1)) } else { None };
        let down = slots.get(&(bk, z, x, y + 1));
        if left.is_none() && right.is_none() && up.is_none() && down.is_none() {
            drop(slots);
            return motion::flow(a, b);
        }
        let mut hood = motion::Neighbourhood::new(b);
        if let Some(t) = left { hood = hood.with_left(t); }
        if let Some(t) = right { hood = hood.with_right(t); }
        if let Some(t) = up { hood = hood.with_up(t); }
        if let Some(t) = down { hood = hood.with_down(t); }
        let f = motion::flow_stitched(a, &hood);
        drop(slots);
        f
    }

    pub fn frame(&self, tl: &Timeline, pos: f32, z: u8, x: u32, y: u32) -> Tile {
        let n = tl.slots.len();
        if n == 0 { return Tile::empty(z, x, y) }
        let pos = pos.clamp(0.0, (n - 1) as f32);
        let i = pos.floor() as usize;
        let f = pos - i as f32;
        let a = self.slot_tile(tl, i, z, x, y);
        if f < 1e-3 || i + 1 >= n { return a }
        let b = self.slot_tile(tl, i + 1, z, x, y);
        let key = (slot_key(tl, i) ^ slot_key(tl, i + 1).rotate_left(1), z, x, y);
        let cached = self.flows.lock().unwrap().get(&key).cloned();
        let flow = cached.unwrap_or_else(|| {
            let f = self.flow_with_neighbours(&a, &b, tl, i + 1, z, x, y);
            let mut c = self.flows.lock().unwrap();
            if c.len() >= SLOT_CAP { c.clear() }
            c.insert(key, f.clone());
            f
        });
        motion::interpolate(&a, &b, &flow, f)
    }

    /// A slot's merged tile, with the model hand-off applied to forecast slots.
    pub fn slot_tile(&self, tl: &Timeline, i: usize, z: u8, x: u32, y: u32) -> Tile {
        let key = (slot_key(tl, i), z, x, y);
        if let Some(t) = self.slots.lock().unwrap().get(&key) { return t.clone() }
        let slot = &tl.slots[i];
        let mut t = self.tile(slot, z, x, y);
        let model_led = slot.picks.first().is_some_and(|(si, _)| self.sources[*si].is_model());
        if slot.kind == Kind::Forecast && model_led && tl.now_index >= 2 {
            let last = &tl.slots[tl.now_index - 1];
            let lead = (slot.time - last.time) as f32;
            if lead < HANDOFF_SECS {
                let prev = self.slot_tile(tl, tl.now_index - 2, z, x, y);
                let obs = self.slot_tile(tl, tl.now_index - 1, z, x, y);
                let step = (last.time - tl.slots[tl.now_index - 2].time).max(1) as f32;
                let flow = self.flow_with_neighbours(&prev, &obs, tl, tl.now_index - 1, z, x, y);
                let ext = motion::advect(&obs, &flow, lead / step);
                t = blend::mix(&ext, &t, blend::smooth(lead / HANDOFF_SECS));
            }
        }
        let mut c = self.slots.lock().unwrap();
        if c.len() >= SLOT_CAP { c.retain(|k, _| k.1 == z) } // other zooms go first
        if c.len() >= SLOT_CAP { c.clear() }
        c.insert(key, t.clone());
        t
    }

    /// Is slot `i`'s tile merged and cached (so painting it costs no fetch)?
    pub fn has_slot(&self, tl: &Timeline, i: usize, z: u8, x: u32, y: u32) -> bool {
        i < tl.slots.len() && self.slots.lock().unwrap().contains_key(&(slot_key(tl, i), z, x, y))
    }

    fn source_tile(&self, si: usize, fr: &Frame, z: u8, x: u32, y: u32) -> Option<Tile> {
        let s = &self.sources[si];
        let mz = z.min(s.max_zoom());
        let d = z - mz;
        let (px, py) = (x >> d, y >> d);
        let key = (hash(&(si, &fr.url, fr.time)), mz, px, py);
        let cached = self.cache.lock().unwrap().get(&key).cloned();
        let parent = match cached {
            Some(t) => t,
            None if let Some(t) = self.budget(si).and(self.disk_path(si, fr.time, mz, px, py)).and_then(|p| std::fs::read(p).ok()).and_then(|b| tile_from_bytes(&b)) => {
                self.cache_put(key, Some(t.clone()));
                Some(t)
            }
            None => {
                // Over budget: no request, nothing cached (asked again later); the
                // free sources carry the map meanwhile.
                let b = self.budget(si);
                let now = epoch_now();
                if b.as_ref().is_some_and(|b| !b.allow(now)) { return None }
                self.gets[si].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let t = s.tile(&*self.fetch, fr, mz, px, py);
                if let Some(b) = &b { b.spend(now); if let Err(e) = &t { b.refused(now, e) } }
                if let Err(e) = &t { self.health.lock().unwrap()[si].last_error = Some(e.clone()) }
                let t = t.ok();
                if let (Some(_), Some(tile), Some(p)) = (&b, &t, self.disk_path(si, fr.time, mz, px, py)) { let _ = std::fs::write(p, tile_bytes(tile)); }
                self.cache_put(key, t.clone());
                t
            }
        }?;
        Some(if d == 0 { parent } else { parent.zoom_into(z, x, y) })
    }
}

/// Disk form of a tile: z, x, y, then the codes and snow masks.
fn tile_bytes(t: &Tile) -> Vec<u8> {
    let mut b = Vec::with_capacity(13 + t.px.len() + t.snow.len());
    b.push(t.z); b.extend(t.x.to_le_bytes()); b.extend(t.y.to_le_bytes());
    b.extend((t.px.len() as u32).to_le_bytes()); b.extend(&t.px); b.extend(&t.snow);
    b
}

fn tile_from_bytes(b: &[u8]) -> Option<Tile> {
    let n = u32::from_le_bytes(b.get(9..13)?.try_into().ok()?) as usize;
    let px = b.get(13..13 + n)?.to_vec();
    if px.len() != crate::TILE * crate::TILE { return None }
    Some(Tile { z: b[0], x: u32::from_le_bytes(b[1..5].try_into().ok()?), y: u32::from_le_bytes(b[5..9].try_into().ok()?), px, snow: b[13 + n..].to_vec() })
}

fn prune_disk(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_none_or(|a| a.as_secs() > DISK_TTL_S);
        if old { let _ = std::fs::remove_file(e.path()); }
    }
}

fn hash<T: std::hash::Hash>(v: &T) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(v)
}

/// What a slot's merged tile depends on: its picks, and for forecast slots inside the
/// hand-off hour the two radar frames it extrapolates. Keyed this way the caches survive
/// a refresh: only slots whose inputs changed are rebuilt.
fn slot_key(tl: &Timeline, i: usize) -> u64 {
    let Some(s) = tl.slots.get(i) else { return 0 };
    let urls = |s: &Slot| s.picks.iter().map(|(si, f)| (*si, f.url.clone(), f.time)).collect::<Vec<_>>();
    let mut k = vec![(s.time, urls(s))];
    if s.kind == Kind::Forecast && tl.now_index >= 2 && ((s.time - tl.slots[tl.now_index - 1].time) as f32) < HANDOFF_SECS {
        for j in [tl.now_index - 2, tl.now_index - 1] { k.push((tl.slots[j].time, urls(&tl.slots[j]))) }
    }
    hash(&k)
}

fn nearest(fr: &[Frame], kind: Kind, t: i64, tol: i64) -> Option<&Frame> {
    fr.iter().filter(|f| f.kind == kind && (f.time - t).abs() <= tol).min_by_key(|f| (f.time - t).abs())
}

pub fn build_timeline(frames: &[Vec<Frame>], now: i64, o: &Opts) -> Timeline {
    const STEP: i64 = 600;
    let latest_obs = frames.iter().flatten().filter(|f| f.kind == Kind::Observed && f.time <= now + 300).map(|f| f.time).max();
    let anchor = latest_obs.unwrap_or(now) / STEP * STEP;
    let mut times: Vec<(i64, Kind, i64)> = vec![];
    let mut t = anchor - o.past_min * 60;
    while t <= anchor { times.push((t, Kind::Observed, 300)); t += STEP }
    let end = anchor + o.horizon_min * 60;
    let mut t = anchor + STEP;
    while t <= end.min(anchor + 7200) { times.push((t, Kind::Forecast, 300)); t += STEP }
    let mut t = anchor + 7200 + 1800;
    while t <= end { times.push((t, Kind::Forecast, 900)); t += 1800 }
    let mut slots = vec![];
    for (t, kind, tol) in times {
        let picks: Vec<(usize, Frame)> = frames.iter().enumerate().filter_map(|(i, fr)| nearest(fr, kind, t, tol).map(|f| (i, f.clone()))).collect();
        if !picks.is_empty() { slots.push(Slot { time: t, kind, picks }) }
    }
    let now_index = slots.iter().position(|s| s.kind == Kind::Forecast).unwrap_or(slots.len());
    Timeline { slots, now_index }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode, BBox, NO_DATA, TILE};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct NoNet;
    impl Fetch for NoNet { fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<Vec<u8>, String> { Err("offline".into()) } }

    /// A fake source: fixed frames; its tiles fill the left `cover` columns with `dbz`.
    struct Fake { id: &'static str, frames: Vec<Frame>, cover: usize, dbz: f32, fail: bool, calls: Arc<AtomicUsize>, mz: u8, bbox: Option<BBox>, model: bool }
    impl Fake {
        fn new(id: &'static str, times: &[(i64, Kind)], cover: usize, dbz: f32) -> Self {
            Self { id, frames: times.iter().map(|(t, k)| Frame { time: *t, kind: *k, url: String::new() }).collect(), cover, dbz, fail: false, calls: Arc::default(), mz: 12, bbox: None, model: false }
        }
    }
    impl Source for Fake {
        fn id(&self) -> &'static str { self.id }
        fn attribution(&self) -> &'static str { self.id }
        fn max_zoom(&self) -> u8 { self.mz }
        fn coverage(&self) -> Option<BBox> { self.bbox }
        fn is_model(&self) -> bool { self.model }
        fn frames(&self, _: &dyn Fetch, _: i64) -> Result<Vec<Frame>, String> { if self.fail { Err("down".into()) } else { Ok(self.frames.clone()) } }
        fn tile(&self, _: &dyn Fetch, _: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail { return Err("down".into()) }
            let mut t = Tile::empty(z, x, y);
            for j in 0..TILE { for i in 0..self.cover { t.px[j * TILE + i] = encode(self.dbz) } }
            Ok(t)
        }
    }

    const NOW: i64 = 1_796_524_500 / 600 * 600;
    fn obs(n: i64) -> Vec<(i64, Kind)> { (0..n).map(|k| (NOW - k * 600, Kind::Observed)).collect() }

    #[test]
    fn best_source_wins_others_fill_gaps() {
        let a = Fake::new("a", &obs(1), 100, 40.0); // left 100 columns
        let b = Fake::new("b", &obs(1), 256, 20.0); // everything
        let r = Radar::new(vec![Box::new(a), Box::new(b)], Box::new(NoNet));
        r.refresh(NOW);
        let tl = r.timeline(NOW);
        let t = r.tile(&tl.slots[tl.now_index - 1], 5, 1, 1);
        assert_eq!(crate::dbz(t.px[0]), Some(40.0), "a has priority where it covers");
        assert_eq!(crate::dbz(t.px[200]), Some(20.0), "b fills the rest");
    }

    #[test]
    fn failing_source_falls_back_and_backs_off() {
        let mut a = Fake::new("a", &obs(3), 256, 40.0);
        a.fail = true;
        let b = Fake::new("b", &obs(3), 256, 20.0);
        let r = Radar::new(vec![Box::new(a), Box::new(b)], Box::new(NoNet));
        assert_eq!(r.refresh(NOW), 1);
        let h = r.health();
        assert_eq!(h[0].failures, 1);
        assert!(h[0].not_before > NOW, "retry waits");
        assert_eq!(r.refresh(NOW + 10), 1, "a skipped while backing off");
        assert_eq!(r.health()[0].failures, 1);
        let tl = r.timeline(NOW);
        assert_eq!(tl.slots.len(), 3);
        assert_eq!(crate::dbz(r.tile(&tl.slots[0], 3, 0, 0).px[5]), Some(20.0));
    }

    #[test]
    fn model_forecast_eases_in_from_radar() {
        let iem = Fake::new("iem", &obs(13), 256, 40.0);
        let mut hrrr = Fake::new("hrrr", &(1..=24).map(|k| (NOW + k * 900, Kind::Forecast)).collect::<Vec<_>>(), 256, 20.0);
        hrrr.model = true;
        let r = Radar::new(vec![Box::new(iem), Box::new(hrrr)], Box::new(NoNet));
        r.refresh(NOW);
        let tl = r.timeline(NOW);
        let d = |i: usize| crate::dbz(r.slot_tile(&tl, i, 4, 3, 3).px[1000]).unwrap();
        let first = d(tl.now_index);
        assert!(first > 37.0, "10 min out still looks like the radar: {first}");
        let later = tl.slots.iter().position(|s| s.time >= NOW + 3600).unwrap();
        assert_eq!(d(later), 20.0, "after an hour it is the model");
        let mid = r.frame(&tl, tl.now_index as f32 - 0.5, 4, 3, 3);
        assert!(crate::dbz(mid.px[1000]).unwrap() >= 37.0, "the step into 'now' has no jump");
    }

    #[test]
    fn timeline_observed_then_forecast_with_priority() {
        let iem = Fake::new("iem", &obs(13), 256, 30.0);
        let nowcast = Fake::new("nc", &(1..=24).map(|k| (NOW + k * 600, Kind::Forecast)).collect::<Vec<_>>(), 256, 30.0);
        let hrrr = Fake::new("hrrr", &(1..=24).map(|k| (NOW + k * 900, Kind::Forecast)).collect::<Vec<_>>(), 256, 30.0);
        let r = Radar::new(vec![Box::new(iem), Box::new(nowcast), Box::new(hrrr)], Box::new(NoNet));
        r.refresh(NOW);
        let tl = r.timeline(NOW);
        assert_eq!(tl.now_index, 13, "2 h of observed at 10 min");
        let first_fc = &tl.slots[tl.now_index];
        assert_eq!(first_fc.picks[0].0, 1, "nowcast before HRRR");
        let last = tl.slots.last().unwrap();
        assert_eq!(last.time, NOW + 6 * 3600, "HRRR carries to the 6 h horizon");
        assert_eq!(last.picks.len(), 1);
        assert_eq!(last.picks[0].0, 2);
        assert!(tl.slots.windows(2).all(|w| w[0].time < w[1].time));
    }

    #[test]
    fn tile_disk_roundtrip() {
        let mut t = Tile::empty(7, 30, 52);
        t.px[5] = 9; t.snow[6] = 1;
        let u = tile_from_bytes(&tile_bytes(&t)).unwrap();
        assert_eq!((u.z, u.x, u.y, u.px[5], u.snow[6]), (7, 30, 52, 9, 1));
        assert!(tile_from_bytes(&[1, 2, 3]).is_none());
    }

    #[test]
    fn low_zoom_source_is_upsampled_and_cached() {
        let mut a = Fake::new("rv", &obs(1), 128, 35.0);
        a.mz = 7;
        let calls = a.calls.clone();
        let r = Radar::new(vec![Box::new(a)], Box::new(NoNet));
        r.refresh(NOW);
        let tl = r.timeline(NOW);
        let s = &tl.slots[0];
        // z9 tiles 0..3 in x all come from z7 tile 0: the left one is half covered → fully covered at z9.
        let left = r.tile(s, 9, 0, 0);
        let right = r.tile(s, 9, 3, 0);
        assert!(left.px.iter().all(|p| *p != NO_DATA));
        assert!(right.px.iter().all(|p| *p == NO_DATA));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "one z7 fetch served both");
    }

    #[test]
    fn coverage_box_skips_fetch() {
        let mut a = Fake::new("us", &obs(1), 256, 35.0);
        a.bbox = Some(crate::CONUS);
        let calls = a.calls.clone();
        let r = Radar::new(vec![Box::new(a)], Box::new(NoNet));
        r.refresh(NOW);
        let tl = r.timeline(NOW);
        let (x, y) = crate::tile_of(6, 10.0, 50.0); // Germany
        r.tile(&tl.slots[0], 6, x, y);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
