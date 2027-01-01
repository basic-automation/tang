//! Closed-form keyed list / grid motion for `&self` views (motion-entrances
//! P4): insert (grow + rise + fade, staggered), remove (content out, then the
//! slot closes; neighbours FLIP), and reorder (FLIP) — with no Animator, so
//! render functions that only borrow the view can use it.
//!
//! FLIP without a one-frame pop: bounds are recorded in **prepaint** of the
//! previous frame ([`Flip::record`]); on the render that changes the order,
//! the new position of every row is *predicted* from those bounds (grids:
//! the slot the row now occupies; stacks: the cumulative height of the rows
//! above, new rows counting 0 because they grow from 0), and the row is drawn
//! offset by old − predicted, springing to 0 on SETTLE.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

use tang_motion::{sampled, tokens, SpringCfg, Stagger};

/// How new positions are predicted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    /// Uniform slots (grids, fixed-height rows): a row lands where last
    /// frame's row at the same drawn index was.
    Slots,
    /// Variable-height vertical stack: y = first row's y + heights above.
    Stack,
}

/// What a row looks like this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowFx {
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
    /// Leaf scale (grid cells: 0.6 → 1 in, → 0.6 out).
    pub scale: f32,
    /// Slot size factor for `max_h` growth (1 at rest).
    pub grow: f32,
    pub leaving: bool,
}

impl RowFx {
    pub const REST: RowFx = RowFx { dx: 0.0, dy: 0.0, alpha: 1.0, scale: 1.0, grow: 1.0, leaving: false };
    pub fn is_rest(&self) -> bool {
        *self == Self::REST
    }
}

#[derive(Clone, Copy, Debug)]
struct Row {
    /// Last recorded bounds [x, y, w, h] (prepaint).
    b: Option<[f32; 4]>,
    /// FLIP offset at `off_at`, springing to 0.
    off: [f32; 2],
    off_at: Option<Instant>,
    enter_at: Option<Instant>,
    leave_at: Option<Instant>,
    /// Drawn index when it started leaving (it keeps its slot while leaving).
    leave_idx: usize,
}

const ENTER_RISE: f32 = 8.0;
const LEAVE_SHIFT: f32 = 16.0;

fn faster(c: SpringCfg, s: f32) -> SpringCfg {
    c.faster(s)
}

/// Keyed list motion; keep one per list in the view.
pub struct Flip<K: Hash + Eq + Clone> {
    layout: Layout,
    grid: bool,
    stagger: Stagger,
    rows: RefCell<HashMap<K, Row>>,
    order: RefCell<Vec<K>>,
    /// Slot positions of last frame's drawn order (Slots layout).
    slots: RefCell<Vec<[f32; 4]>>,
    started: RefCell<bool>,
    /// Known uniform grid geometry (cols, cell w, cell h): positions come from
    /// the index, so nothing needs recording (no per-frame probes).
    geom: std::cell::Cell<Option<(usize, f32, f32)>>,
    /// Signature of the last keys seen by [`quiet`](Self::quiet).
    sig: std::cell::Cell<Option<u64>>,
}

impl<K: Hash + Eq + Clone> Default for Flip<K> {
    /// A variable-height vertical list.
    fn default() -> Self {
        Self::new(Layout::Stack, false)
    }
}

impl<K: Hash + Eq + Clone> Flip<K> {
    /// `grid`: cells scale (P4 grid) instead of rising / shifting.
    pub fn new(layout: Layout, grid: bool) -> Self {
        Flip { layout, grid, stagger: Stagger::ENTER, rows: RefCell::default(), order: RefCell::default(), slots: RefCell::default(), started: RefCell::new(false), geom: Default::default(), sig: Default::default() }
    }
    /// Batch inserts stagger this way (C8: at most 2 deep while typing).
    pub fn with_stagger(mut self, s: Stagger) -> Self {
        self.stagger = s;
        self
    }

    /// Uniform grid geometry: slot `i` sits at (i % cols · w, i / cols · h).
    /// With it set, [`frame`](Self::frame) needs no recorded bounds.
    pub fn set_grid(&self, cols: usize, w: f32, h: f32) {
        self.geom.set(Some((cols.max(1), w, h)));
    }

    /// Any row still entering, leaving or moving.
    pub fn busy(&self) -> bool {
        self.rows.borrow().values().any(|r| r.off_at.is_some() || r.enter_at.is_some() || r.leave_at.is_some())
    }

    /// Fast path for callers: true when `sig` (a hash of the keys, computed
    /// without allocating) is unchanged and nothing moves, so every row is at
    /// rest and [`frame`](Self::frame) can be skipped this render.
    pub fn quiet(&self, sig: u64) -> bool {
        let same = self.sig.get() == Some(sig);
        self.sig.set(Some(sig));
        same && *self.started.borrow() && !self.busy()
    }

    /// Forget everything: the next frame is a first sight (at rest).
    pub fn reset(&self) {
        self.rows.borrow_mut().clear();
        self.order.borrow_mut().clear();
        self.slots.borrow_mut().clear();
        *self.started.borrow_mut() = false;
    }

    /// Where row `key` was last recorded: [x, y, w, h].
    pub fn last(&self, key: &K) -> Option<[f32; 4]> {
        self.rows.borrow().get(key).and_then(|r| r.b)
    }

    /// Last recorded height of `key` (a leaving row's closing slot).
    pub fn height(&self, key: &K) -> f32 {
        self.rows.borrow().get(key).and_then(|r| r.b).map_or(0.0, |b| b[3])
    }

    /// Prepaint: where row `key` was laid out (window px / dp, any one unit).
    pub fn record(&self, key: &K, b: [f32; 4]) {
        if let Some(r) = self.rows.borrow_mut().get_mut(key) {
            r.b = Some(b);
        }
    }

    /// Diff against `keys` (current order) and return the drawn order —
    /// leaving rows keep their slot until gone — with each row's look, and
    /// whether anything still moves. `k` = motion time scale, `rm` = reduce.
    pub fn frame(&self, keys: &[K], now: Instant, k: f32, rm: bool) -> (Vec<(K, RowFx)>, bool) {
        let mut rows = self.rows.borrow_mut();
        let mut order = self.order.borrow_mut();
        let first = !*self.started.borrow();
        *self.started.borrow_mut() = true;
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        // Known grid: last frame's bounds and slots come from the index.
        if let Some((cols, w, h)) = self.geom.get() {
            let pos = |i: usize| [(i % cols) as f32 * w, (i / cols) as f32 * h, w, h];
            for (i, key) in order.iter().enumerate() {
                if let Some(r) = rows.get_mut(key) {
                    r.b = Some(pos(i));
                }
            }
            let mut slots = self.slots.borrow_mut();
            slots.clear();
            slots.extend((0..keys.len() + order.len()).map(pos));
        }
        // Leaving: in the old order, not in the new.
        let live: std::collections::HashSet<&K> = keys.iter().collect();
        let mut gone_n = 0usize;
        for (i, key) in order.iter().enumerate() {
            if live.contains(key) {
                continue;
            }
            if let Some(r) = rows.get_mut(key) {
                if r.leave_at.is_none() {
                    let d = Stagger::EXIT.delay(gone_n);
                    gone_n += 1;
                    r.leave_at = Some(now + std::time::Duration::from_secs_f32(d * k));
                    r.leave_idx = i;
                }
            }
        }
        // Drawn order: new order with leaving rows reinserted at their old index.
        let mut drawn: Vec<K> = keys.to_vec();
        let mut leaving: Vec<(usize, K)> = rows.iter().filter(|(key, r)| r.leave_at.is_some() && !live.contains(key)).map(|(key, r)| (r.leave_idx, key.clone())).collect();
        leaving.sort_by_key(|(i, _)| *i);
        for (i, key) in leaving {
            drawn.insert(i.min(drawn.len()), key);
        }
        // Inserts and returns.
        let mut fresh = 0usize;
        for key in keys {
            match rows.get_mut(key) {
                Some(r) if r.leave_at.is_some() => {
                    // Came back mid-exit: reverse at once (no delay).
                    r.leave_at = None;
                    r.enter_at = Some(now);
                }
                Some(_) => {}
                None => {
                    let enter_at = if first { None } else {
                        let d = self.stagger.delay(fresh);
                        fresh += 1;
                        Some(now + std::time::Duration::from_secs_f32(d * k))
                    };
                    rows.insert(key.clone(), Row { b: None, off: [0.0; 2], off_at: None, enter_at, leave_at: None, leave_idx: 0 });
                }
            }
        }
        // FLIP: predicted position per drawn index from last frame's bounds.
        let changed = *order != drawn;
        if changed && !first && !rm {
            let slots = self.slots.borrow();
            let mut y = drawn.iter().filter_map(|key| rows.get(key).and_then(|r| r.b)).map(|b| b[1]).fold(f32::INFINITY, f32::min);
            for (i, key) in drawn.iter().enumerate() {
                let Some(r) = rows.get(key).copied() else { continue };
                let Some(b) = r.b else { continue };
                let pred = match self.layout {
                    Layout::Slots => slots.get(i).map(|s| [s[0], s[1]]),
                    Layout::Stack => Some([b[0], y]),
                };
                if self.layout == Layout::Stack {
                    let grow = if r.enter_at.is_some() { 0.0 } else { 1.0 };
                    y += b[3] * grow;
                }
                let Some(p) = pred else { continue };
                let (dx, dy) = (b[0] - p[0], b[1] - p[1]);
                if dx.abs() > 0.5 || dy.abs() > 0.5 {
                    let cur = Self::offset(&r, now, k);
                    let row = rows.get_mut(key).unwrap();
                    row.off = [cur[0] + dx, cur[1] + dy];
                    row.off_at = Some(now);
                    // The recorded bounds now describe the predicted slot.
                    row.b = Some([p[0], p[1], b[2], b[3]]);
                }
            }
        }
        // Slots for the next frame's prediction: this frame's bounds in drawn order.
        if self.geom.get().is_none() {
            let mut slots = self.slots.borrow_mut();
            slots.clear();
            for key in &drawn {
                if let Some(b) = rows.get(key).and_then(|r| r.b) {
                    slots.push(b);
                } else if let Some(last) = slots.last().copied() {
                    slots.push(last);
                }
            }
        }
        // Settled enter / offset markers clear so rest rows cost nothing.
        for r in rows.values_mut() {
            if r.enter_at.is_some_and(|t| now > t && Self::elapsed(t, now) / k > 1.0) {
                r.enter_at = None;
            }
            if r.off_at.is_some_and(|t| Self::elapsed(t, now) / k > 1.2) {
                r.off_at = None;
                r.off = [0.0; 2];
            }
        }
        // Looks; drop rows whose exit has finished.
        let mut moving = false;
        let mut out = Vec::with_capacity(drawn.len());
        let mut done: Vec<K> = Vec::new();
        for key in &drawn {
            let Some(r) = rows.get(key).copied() else { continue };
            let (fx, mv, finished) = self.look(&r, now, k, rm);
            moving |= mv;
            if finished {
                done.push(key.clone());
                continue;
            }
            out.push((key.clone(), fx));
        }
        for key in done {
            rows.remove(&key);
        }
        *order = drawn.iter().filter(|key| rows.contains_key(*key)).cloned().collect();
        (out, moving)
    }

    fn elapsed(t: Instant, now: Instant) -> f32 {
        now.saturating_duration_since(t).as_secs_f32()
    }

    fn offset(r: &Row, now: Instant, k: f32) -> [f32; 2] {
        let Some(at) = r.off_at else { return [0.0; 2] };
        let (e, _) = sampled::since(tokens::SETTLE, Self::elapsed(at, now), k);
        [r.off[0] * (1.0 - e), r.off[1] * (1.0 - e)]
    }

    /// (look, moving, finished).
    fn look(&self, r: &Row, now: Instant, k: f32, rm: bool) -> (RowFx, bool, bool) {
        let mut fx = RowFx::REST;
        let mut moving = false;
        let off = Self::offset(r, now, k);
        if r.off_at.is_some() {
            fx.dx = off[0];
            fx.dy = off[1];
            moving = true;
        }
        if let Some(at) = r.leave_at {
            fx.leaving = true;
            let t = if now < at { 0.0 } else { Self::elapsed(at, now) };
            if rm {
                let x = t / k / (tokens::RM_OUT_MS as f32 / 1000.0);
                fx.alpha = (1.0 - x).clamp(0.0, 1.0);
                fx.grow = fx.alpha;
                return (fx, true, x >= 1.0);
            }
            // Content out (CLOSE x0.5), then the slot closes (GROW).
            let (c, c_mv) = sampled::since(faster(tokens::CLOSE, 0.5), t, k);
            fx.alpha = 1.0 - c.clamp(0.0, 1.0);
            if self.grid {
                fx.scale = 1.0 - 0.4 * c.clamp(0.0, 1.0);
                return (fx, true, !c_mv);
            }
            fx.dx += -LEAVE_SHIFT * c;
            let content = sampled::cached(faster(tokens::CLOSE, 0.5)).settle * k;
            let (g, g_mv) = sampled::since(tokens::GROW, (t - content).max(0.0), k);
            fx.grow = if t < content { 1.0 } else { 1.0 - g };
            return (fx, true, t >= content && !g_mv);
        }
        if let Some(at) = r.enter_at {
            if now < at {
                fx.alpha = 0.0;
                fx.grow = if self.grid { 1.0 } else { 0.0 };
                fx.scale = if self.grid { 0.6 } else { 1.0 };
                return (fx, true, false);
            }
            let t = Self::elapsed(at, now);
            if rm {
                let x = t / k / (tokens::RM_IN_MS as f32 / 1000.0);
                fx.alpha = x.clamp(0.0, 1.0);
                fx.grow = fx.alpha;
                return (fx, x < 1.0 || moving, false);
            }
            if self.grid {
                let (s, s_mv) = sampled::since(tokens::LAUNCH, t, k);
                let (a, a_mv) = sampled::since(tokens::FADE, t, k);
                fx.scale = 0.6 + 0.4 * s;
                fx.alpha = a.clamp(0.0, 1.0);
                return (fx, s_mv || a_mv || moving, false);
            }
            // Slot grows (GROW); content fades and rises in its second half.
            let (g, g_mv) = sampled::since(tokens::GROW, t, k);
            fx.grow = g.clamp(0.0, 1.0);
            let half = sampled::cached(tokens::GROW).settle * k * 0.5;
            let (a, a_mv) = sampled::since(tokens::FADE, (t - half).max(0.0), k);
            fx.alpha = if t < half { 0.0 } else { a.clamp(0.0, 1.0) };
            fx.dy += ENTER_RISE * (1.0 - a);
            return (fx, g_mv || a_mv || t < half || moving, false);
        }
        (fx, moving, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn first_frame_at_rest_then_insert_enters() {
        let f: Flip<u32> = Flip::new(Layout::Stack, false);
        let t0 = Instant::now();
        let (rows, moving) = f.frame(&[1, 2], t0, 1.0, false);
        assert!(!moving && rows.iter().all(|(_, fx)| fx.is_rest()));
        let (rows, moving) = f.frame(&[1, 3, 2], t0 + ms(16), 1.0, false);
        assert!(moving);
        let fx = rows.iter().find(|(k, _)| *k == 3).unwrap().1;
        assert!(fx.alpha < 0.05 && fx.grow < 0.2, "{fx:?}");
        let (rows, _) = f.frame(&[1, 3, 2], t0 + ms(2000), 1.0, false);
        assert!(rows.iter().all(|(_, fx)| fx.is_rest()));
    }

    #[test]
    fn remove_keeps_row_until_gone_and_closes_slot() {
        let f: Flip<u32> = Flip::new(Layout::Stack, false);
        let t0 = Instant::now();
        f.frame(&[1, 2, 3], t0, 1.0, false);
        let (rows, _) = f.frame(&[1, 3], t0 + ms(16), 1.0, false);
        assert_eq!(rows.iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(rows[1].1.leaving && rows[1].1.alpha > 0.5);
        let (rows, _) = f.frame(&[1, 3], t0 + ms(2000), 1.0, false);
        assert_eq!(rows.iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![1, 3]);
    }

    #[test]
    fn reorder_flips_from_recorded_bounds() {
        let f: Flip<u32> = Flip::new(Layout::Slots, false);
        let t0 = Instant::now();
        f.frame(&[1, 2, 3], t0, 1.0, false);
        for (i, k) in [1u32, 2, 3].iter().enumerate() {
            f.record(k, [0.0, i as f32 * 50.0, 100.0, 50.0]);
        }
        f.frame(&[1, 2, 3], t0 + ms(16), 1.0, false);
        // 3 jumps to the top: drawn at its old y (100) relative to slot 0.
        let (rows, moving) = f.frame(&[3, 1, 2], t0 + ms(32), 1.0, false);
        assert!(moving);
        let three = rows.iter().find(|(k, _)| *k == 3).unwrap().1;
        assert!((three.dy - 100.0).abs() < 1.0, "{three:?}");
        let one = rows.iter().find(|(k, _)| *k == 1).unwrap().1;
        assert!((one.dy + 50.0).abs() < 1.0, "{one:?}");
        let (rows, moving) = f.frame(&[3, 1, 2], t0 + ms(3000), 1.0, false);
        assert!(!moving && rows.iter().all(|(_, fx)| fx.is_rest()));
    }

    #[test]
    fn known_grid_flips_without_records_and_goes_quiet() {
        let f: Flip<u32> = Flip::new(Layout::Slots, true);
        f.set_grid(2, 50.0, 60.0);
        let t0 = Instant::now();
        assert!(!f.quiet(1));
        f.frame(&[1, 2, 3], t0, 1.0, false);
        assert!(f.quiet(1), "same keys, nothing moving: skip");
        // 3 moves from slot 2 (0, 60) to slot 0 (0, 0): drawn 60 below, springing up.
        assert!(!f.quiet(2));
        let (rows, moving) = f.frame(&[3, 1, 2], t0 + Duration::from_millis(16), 1.0, false);
        assert!(moving);
        let three = rows.iter().find(|(k, _)| *k == 3).unwrap().1;
        assert!((three.dy - 60.0).abs() < 1.0 && three.dx.abs() < 1.0, "{three:?}");
        let one = rows.iter().find(|(k, _)| *k == 1).unwrap().1;
        assert!((one.dx + 50.0).abs() < 1.0, "{one:?}");
        assert!(!f.quiet(2), "still moving");
        f.frame(&[3, 1, 2], t0 + Duration::from_millis(3000), 1.0, false);
        assert!(f.quiet(2));
    }

    #[test]
    fn reduce_motion_fades_without_travel() {
        let f: Flip<u32> = Flip::new(Layout::Stack, true);
        let t0 = Instant::now();
        f.frame(&[1], t0, 1.0, true);
        let (rows, moving) = f.frame(&[1, 2], t0 + ms(60), 1.0, true);
        let fx = rows[1].1;
        assert!(moving && fx.alpha < 0.05 && fx.scale == 1.0 && fx.dy == 0.0);
        let (rows, _) = f.frame(&[1, 2], t0 + ms(130), 1.0, true);
        assert!(rows[1].1.alpha > 0.5);
    }
}

/// Fixed-cell grids (home pages, the dock, Tang widget slots): items sit at
/// explicit (row, col) cells, so a move is FLIPped in closed form from the
/// cell delta (no measuring), a new item pops in (LAUNCH scale + FADE) and a
/// removed one is drawn in its old cell while it scales out. `scope` resets
/// everything without motion (another page, workspace or column count).
pub struct Cells<K: Hash + Eq + Clone> {
    inner: RefCell<CellsInner<K>>,
}

struct CellsInner<K> {
    scope: Option<u64>,
    at: HashMap<K, CellRow>,
    /// Next move of these keys is silent (a drag drop lands where the finger was).
    mute: Vec<K>,
}

#[derive(Clone, Copy, Debug)]
struct CellRow {
    cell: (u32, u32),
    off: [f32; 2],
    off_at: Option<Instant>,
    enter_at: Option<Instant>,
    leave_at: Option<Instant>,
}

impl<K: Hash + Eq + Clone> Default for Cells<K> {
    fn default() -> Self {
        Cells { inner: RefCell::new(CellsInner { scope: None, at: HashMap::new(), mute: Vec::new() }) }
    }
}

impl<K: Hash + Eq + Clone> Cells<K> {
    /// The next placement of `key` takes no FLIP and no entrance (drag drops).
    pub fn mute(&self, key: K) {
        self.inner.borrow_mut().mute.push(key);
    }
}

impl<K: Hash + Eq + Clone> Cells<K> {
    /// Sync with this frame's placed items. `cell` = (w, h) of one cell.
    /// Returns whether anything moves.
    pub fn frame(&self, scope: u64, items: &[(K, (u32, u32))], cell: (f32, f32), now: Instant, k: f32, rm: bool) -> bool {
        let mut s = self.inner.borrow_mut();
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        if s.scope != Some(scope) {
            s.scope = Some(scope);
            s.at = items.iter().map(|(key, c)| (key.clone(), CellRow { cell: *c, off: [0.0; 2], off_at: None, enter_at: None, leave_at: None })).collect();
            return false;
        }
        let live: std::collections::HashSet<&K> = items.iter().map(|(k, _)| k).collect();
        for (key, r) in s.at.iter_mut() {
            if !live.contains(key) && r.leave_at.is_none() {
                r.leave_at = Some(now);
            }
        }
        let mute = std::mem::take(&mut s.mute);
        for (key, c) in items {
            if mute.contains(key) {
                s.at.insert(key.clone(), CellRow { cell: *c, off: [0.0; 2], off_at: None, enter_at: None, leave_at: None });
                continue;
            }
            match s.at.get_mut(key) {
                Some(r) => {
                    if r.leave_at.take().is_some() {
                        r.enter_at = Some(now);
                    }
                    if r.cell != *c {
                        let cur = Self::offset(r, now, k);
                        let dx = (r.cell.1 as f32 - c.1 as f32) * cell.0;
                        let dy = (r.cell.0 as f32 - c.0 as f32) * cell.1;
                        r.cell = *c;
                        if !rm {
                            r.off = [cur[0] + dx, cur[1] + dy];
                            r.off_at = Some(now);
                        }
                    }
                }
                None => {
                    s.at.insert(key.clone(), CellRow { cell: *c, off: [0.0; 2], off_at: None, enter_at: Some(now), leave_at: None });
                }
            }
        }
        let mut moving = false;
        s.at.retain(|_, r| {
            if r.off_at.is_some_and(|t| Flip::<u8>::elapsed(t, now) / k > 1.2) {
                r.off_at = None;
                r.off = [0.0; 2];
            }
            if r.enter_at.is_some_and(|t| Flip::<u8>::elapsed(t, now) / k > 1.0) {
                r.enter_at = None;
            }
            let gone = r.leave_at.is_some_and(|t| Flip::<u8>::elapsed(t, now) / k > if rm { 0.08 } else { 0.25 });
            moving |= !gone && (r.off_at.is_some() || r.enter_at.is_some() || r.leave_at.is_some());
            !gone
        });
        moving
    }

    fn offset(r: &CellRow, now: Instant, k: f32) -> [f32; 2] {
        let Some(at) = r.off_at else { return [0.0; 2] };
        let (e, _) = sampled::since(tokens::SETTLE, Flip::<u8>::elapsed(at, now), k);
        [r.off[0] * (1.0 - e), r.off[1] * (1.0 - e)]
    }

    /// Look of a placed item (rest when unknown).
    pub fn look(&self, key: &K, now: Instant, k: f32, rm: bool) -> RowFx {
        let s = self.inner.borrow();
        let Some(r) = s.at.get(key) else { return RowFx::REST };
        Self::row_look(r, now, k.max(tang_motion::env::MIN_TIME_SCALE), rm)
    }

    fn row_look(r: &CellRow, now: Instant, k: f32, rm: bool) -> RowFx {
        let mut fx = RowFx::REST;
        let o = Self::offset(r, now, k);
        fx.dx = o[0];
        fx.dy = o[1];
        if let Some(at) = r.leave_at {
            fx.leaving = true;
            let t = Flip::<u8>::elapsed(at, now);
            if rm {
                fx.alpha = (1.0 - t / k / 0.08).clamp(0.0, 1.0);
            } else {
                let (c, _) = sampled::since(faster(tokens::CLOSE, 0.5), t, k);
                fx.alpha = (1.0 - c).clamp(0.0, 1.0);
                fx.scale = 1.0 - 0.4 * c.clamp(0.0, 1.0);
            }
        } else if let Some(at) = r.enter_at {
            let t = Flip::<u8>::elapsed(at, now);
            if rm {
                fx.alpha = (t / k / 0.12).clamp(0.0, 1.0);
            } else {
                let (s, _) = sampled::since(tokens::LAUNCH, t, k);
                let (a, _) = sampled::since(tokens::FADE, t, k);
                fx.scale = 0.6 + 0.4 * s;
                fx.alpha = a.clamp(0.0, 1.0);
            }
        }
        fx
    }

    /// Removed items still fading out of `cell`: (key, look).
    pub fn leaving_at(&self, cell: (u32, u32), now: Instant, k: f32, rm: bool) -> Option<(K, RowFx)> {
        let s = self.inner.borrow();
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        s.at.iter().find(|(_, r)| r.leave_at.is_some() && r.cell == cell).map(|(key, r)| (key.clone(), Self::row_look(r, now, k, rm)))
    }
}

#[cfg(test)]
mod cell_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cells_move_enter_leave() {
        let c: Cells<&str> = Cells::default();
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        assert!(!c.frame(1, &[("a", (0, 0)), ("b", (0, 1))], (80.0, 100.0), t0, 1.0, false));
        // a moves one cell right, c installs, b is removed.
        assert!(c.frame(1, &[("a", (0, 1)), ("c", (1, 0))], (80.0, 100.0), ms(16), 1.0, false));
        assert_eq!(c.look(&"a", ms(16), 1.0, false).dx, -80.0);
        let cin = c.look(&"c", ms(16), 1.0, false);
        assert!(cin.scale < 0.7 && cin.alpha < 0.1);
        let (key, out) = c.leaving_at((0, 1), ms(40), 1.0, false).unwrap();
        assert_eq!(key, "b");
        assert!(out.leaving && out.alpha < 1.0);
        assert!(!c.frame(1, &[("a", (0, 1)), ("c", (1, 0))], (80.0, 100.0), ms(3000), 1.0, false));
        assert!(c.leaving_at((0, 1), ms(3000), 1.0, false).is_none());
        // A new scope (another page) resets without motion.
        assert!(!c.frame(2, &[("z", (0, 0))], (80.0, 100.0), ms(3016), 1.0, false));
    }
}

/// Per-key on/off level for small things that appear, disappear or change
/// state in place (P8 dots, tags, badges, rings; P10 dims; P4 inline fields):
/// 0 = off, 1 = on, on LAUNCH (a little overshoot) going on and CLOSE x0.5
/// going off, reversing from where it is. First sight is at rest (no motion
/// on the first render). Draw while `level > 0`; scale with it, fade with
/// `level.clamp(0, 1)`. Closed form, `&self`.
pub struct Toggles<K: Hash + Eq + Clone> {
    m: RefCell<HashMap<K, Tog>>,
    calls: std::cell::Cell<u32>,
}

#[derive(Clone, Copy)]
struct Tog {
    used: Instant,
    on: bool,
    from: f32,
    at: Instant,
}

impl<K: Hash + Eq + Clone> Default for Toggles<K> {
    fn default() -> Self {
        Toggles { m: RefCell::default(), calls: std::cell::Cell::new(0) }
    }
}

impl<K: Hash + Eq + Clone> Toggles<K> {
    fn value(t: &Tog, now: Instant, k: f32, rm: bool) -> (f32, bool) {
        let el = Flip::<u8>::elapsed(t.at, now);
        let target = if t.on { 1.0 } else { 0.0 };
        let (e, moving) = if rm {
            let d = if t.on { tokens::RM_IN_MS } else { tokens::RM_OUT_MS } as f32 / 1000.0;
            let x = el / k / d;
            (x.min(1.0), x < 1.0)
        } else if t.on {
            sampled::since(tokens::LAUNCH, el, k)
        } else {
            sampled::since(faster(tokens::CLOSE, 0.5), el, k)
        };
        (t.from + (target - t.from) * e, moving)
    }

    /// Like [`level`](Self::level) with `on = true`, but a key seen for the
    /// first time enters from 0 (inserted dots, badges).
    pub fn appear(&self, key: &K, now: Instant, k: f32, rm: bool) -> (f32, bool) {
        self.appear_from(key, now, now, k, rm)
    }

    /// [`appear`](Self::appear) starting at `start` (a stagger slot; may be later than `now`).
    pub fn appear_from(&self, key: &K, start: Instant, now: Instant, k: f32, rm: bool) -> (f32, bool) {
        self.m.borrow_mut().entry(key.clone()).or_insert(Tog { used: now, on: true, from: 0.0, at: start });
        let (v, moving) = self.level(key, true, now, k, rm);
        (v, moving || now < start)
    }

    /// Drop `key`'s history: the next [`level`](Self::level) starts at its
    /// end state with no motion (a deep link that should open in place).
    pub fn forget(&self, key: &K) {
        self.m.borrow_mut().remove(key);
    }

    /// Level of `key` with its state `on` this frame, and whether it moves.
    pub fn level(&self, key: &K, on: bool, now: Instant, k: f32, rm: bool) -> (f32, bool) {
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        let mut m = self.m.borrow_mut();
        sweep(&mut m, &self.calls, now, |t: &Tog| t.used);
        match m.get_mut(key) {
            None => {
                let v = if on { 1.0 } else { 0.0 };
                m.insert(key.clone(), Tog { used: now, on, from: v, at: now - std::time::Duration::from_secs(5) });
                (v, false)
            }
            Some(t) => {
                t.used = now;
                if t.on != on {
                    let (cur, _) = Self::value(t, now, k, rm);
                    *t = Tog { used: now, on, from: cur, at: now };
                }
                Self::value(t, now, k, rm)
            }
        }
    }
}

impl<K: Hash + Eq + Clone> Toggles<K> {
    /// Like [`level`](Self::level) but a plain `ms` crossfade (ease-out,
    /// no overshoot), time-scaled by `k`; reduce motion uses the same
    /// duration (a fade is not motion). Reverses from where it is. Keys
    /// must not be shared with [`level`](Self::level).
    pub fn fade(&self, key: &K, on: bool, now: Instant, k: f32, ms: u64) -> (f32, bool) {
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        let d = ms as f32 / 1000.0 * k;
        let val = |t: &Tog| {
            let x = (Flip::<u8>::elapsed(t.at, now) / d).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - x) * (1.0 - x);
            let target = if t.on { 1.0 } else { 0.0 };
            (t.from + (target - t.from) * e, x < 1.0)
        };
        let mut m = self.m.borrow_mut();
        sweep(&mut m, &self.calls, now, |t: &Tog| t.used);
        match m.get_mut(key) {
            None => {
                let v = if on { 1.0 } else { 0.0 };
                m.insert(key.clone(), Tog { used: now, on, from: v, at: now - std::time::Duration::from_secs(5) });
                (v, false)
            }
            Some(t) => {
                t.used = now;
                if t.on != on {
                    let (cur, _) = val(t);
                    *t = Tog { used: now, on, from: cur, at: now };
                }
                val(t)
            }
        }
    }
}

#[cfg(test)]
mod toggle_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn first_sight_rests_then_animates_both_ways() {
        let t: Toggles<u8> = Toggles::default();
        let t0 = Instant::now();
        assert_eq!(t.level(&1, true, t0, 1.0, false), (1.0, false));
        assert_eq!(t.level(&2, false, t0, 1.0, false), (0.0, false));
        let (v, mv) = t.level(&2, true, t0 + Duration::from_millis(16), 1.0, false);
        assert!(mv && v < 0.01);
        let (v, mv) = t.level(&2, true, t0 + Duration::from_millis(80), 1.0, false);
        assert!(mv && v > 0.1 && v < 1.0);
        // Off mid-way reverses from where it is.
        let (w, _) = t.level(&2, false, t0 + Duration::from_millis(80), 1.0, false);
        assert!((w - v).abs() < 1e-4);
        let (w, mv) = t.level(&2, false, t0 + Duration::from_millis(2000), 1.0, false);
        assert!(!mv && w == 0.0);
        // Reduce motion: 120 ms in, linear, no overshoot.
        let (_, _) = t.level(&3, false, t0, 1.0, true);
        let (v, _) = t.level(&3, true, t0 + Duration::from_millis(10), 1.0, true);
        let (v2, mv) = t.level(&3, true, t0 + Duration::from_millis(70), 1.0, true);
        assert!(v < 0.01 && v2 > 0.4 && v2 < 0.6 && mv);
    }

    #[test]
    fn fade_is_exactly_ms_long() {
        let t: Toggles<u8> = Toggles::default();
        let t0 = Instant::now();
        assert_eq!(t.fade(&1, false, t0, 1.0, 120), (0.0, false));
        let (v, mv) = t.fade(&1, true, t0 + Duration::from_millis(10), 1.0, 120);
        assert!(mv && v < 0.01);
        let (v, mv) = t.fade(&1, true, t0 + Duration::from_millis(70), 1.0, 120);
        assert!(mv && v > 0.5 && v < 1.0);
        let (v, mv) = t.fade(&1, true, t0 + Duration::from_millis(131), 1.0, 120);
        assert!(!mv && v == 1.0);
    }
}

/// P5 value change for text, keyed, closed form (`&self`): the old text
/// leaves (α → 0, ty −8, CLOSE x0.5) and only then the new one enters
/// (α 0 → 1, ty +8 → 0, FADE) — never two texts drawn at once (corollary 7).
/// Numbers going down roll the other way. First sight is at rest.
pub struct Texts<K: Hash + Eq + Clone> {
    m: RefCell<HashMap<K, Roll>>,
    calls: std::cell::Cell<u32>,
}

struct Roll {
    /// Last call (entries unused for [`IDLE_EVICT`] are dropped).
    used: Instant,
    cur: String,
    old: Option<String>,
    at: Instant,
    down: bool,
}

/// What to draw for one rolling text.
#[derive(Clone, Debug, PartialEq)]
pub struct Rolled {
    pub text: String,
    pub alpha: f32,
    pub dy: f32,
    pub moving: bool,
}

impl<K: Hash + Eq + Clone> Default for Texts<K> {
    fn default() -> Self {
        Texts { m: RefCell::default(), calls: std::cell::Cell::new(0) }
    }
}

/// Entries unused this long are forgotten (their next use is a first sight).
pub const IDLE_EVICT: std::time::Duration = std::time::Duration::from_secs(30);

/// Every 256 calls, drop entries not used for [`IDLE_EVICT`] (keyed maps of
/// per-item state otherwise grow for as long as items churn).
fn sweep<K: Hash + Eq, V>(m: &mut HashMap<K, V>, calls: &std::cell::Cell<u32>, now: Instant, used: impl Fn(&V) -> Instant) {
    let n = calls.get().wrapping_add(1);
    calls.set(n);
    if n % 256 == 0 {
        m.retain(|_, v| now.saturating_duration_since(used(v)) < IDLE_EVICT);
    }
}

fn number_of(s: &str) -> Option<f64> {
    let d: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    d.parse().ok()
}

impl<K: Hash + Eq + Clone> Texts<K> {
    /// `text` is taken by value: at rest it is handed straight back (no clone
    /// per frame); the map keeps one copy, made only when the value changes.
    pub fn roll(&self, key: &K, text: String, now: Instant, k: f32, rm: bool) -> Rolled {
        let k = k.max(tang_motion::env::MIN_TIME_SCALE);
        let mut m = self.m.borrow_mut();
        sweep(&mut m, &self.calls, now, |r: &Roll| r.used);
        let r = m.entry(key.clone()).or_insert_with(|| Roll { used: now, cur: text.clone(), old: None, at: now - std::time::Duration::from_secs(5), down: false });
        r.used = now;
        if r.old.is_none() && r.cur == text {
            return Rolled { text, alpha: 1.0, dy: 0.0, moving: false };
        }
        let text = text.as_str();
        if r.cur != text {
            // A third value retargets the newest; the oldest is dropped.
            let shown_old = r.old.is_some() && Flip::<u8>::elapsed(r.at, now) / k < Self::out_secs(rm);
            if !shown_old {
                r.old = Some(std::mem::replace(&mut r.cur, text.to_string()));
                r.at = now;
            } else {
                r.cur = text.to_string();
            }
            r.down = matches!((r.old.as_deref().and_then(number_of), number_of(text)), (Some(a), Some(b)) if b < a);
        }
        let el = Flip::<u8>::elapsed(r.at, now) / k;
        let out = Self::out_secs(rm);
        let dir = if r.down { -1.0 } else { 1.0 };
        if let Some(old) = r.old.as_ref().filter(|_| el < out) {
            let e = if rm { (el / out).clamp(0.0, 1.0) } else { let c = sampled::cached(faster(tokens::CLOSE, 0.5)); c.ease((el / c.settle).clamp(0.0, 1.0)) };
            return Rolled { text: old.clone(), alpha: 1.0 - e, dy: if rm { 0.0 } else { -8.0 * dir * e }, moving: true };
        }
        let t = el - out;
        let (e, moving) = if rm { let x = t / (tokens::RM_IN_MS as f32 / 1000.0); (x.clamp(0.0, 1.0), x < 1.0) } else { sampled::since(tokens::FADE, t, 1.0) };
        if !moving {
            r.old = None;
        }
        Rolled { text: r.cur.clone(), alpha: e.clamp(0.0, 1.0), dy: if rm { 0.0 } else { 8.0 * dir * (1.0 - e) }, moving: moving && r.old.is_some() }
    }

    /// How long the outgoing text is drawn: until its α < 0.05 (corollary 7).
    fn out_secs(rm: bool) -> f32 {
        if rm {
            return tokens::RM_OUT_MS as f32 / 1000.0;
        }
        static T95: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
        *T95.get_or_init(|| {
            let s = sampled::cached(faster(tokens::CLOSE, 0.5));
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..30 {
                let mid = (lo + hi) / 2.0;
                if s.ease(mid) < 0.95 { lo = mid } else { hi = mid }
            }
            hi * s.settle
        })
    }
}

#[cfg(test)]
mod text_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sequenced_roll() {
        let t: Texts<u8> = Texts::default();
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let r = t.roll(&1, "5".into(), t0, 1.0, false);
        assert_eq!((r.text.as_str(), r.alpha, r.moving), ("5", 1.0, false));
        let r = t.roll(&1, "6".into(), ms(10), 1.0, false);
        assert!(r.text == "5" && r.alpha > 0.9 && r.moving);
        let r = t.roll(&1, "6".into(), ms(150), 1.0, false);
        assert!(r.text == "6" && r.alpha < 0.6 && r.dy > 0.0, "{r:?}");
        let r = t.roll(&1, "6".into(), ms(2000), 1.0, false);
        assert_eq!((r.text.as_str(), r.alpha, r.dy, r.moving), ("6", 1.0, 0.0, false));
        // Down rolls the other way.
        t.roll(&1, "3".into(), ms(2010), 1.0, false);
        let r = t.roll(&1, "3".into(), ms(2200), 1.0, false);
        assert!(r.text == "3" && r.dy < 0.0, "{r:?}");
        // Unused entries are evicted after IDLE_EVICT (checked every 256 calls).
        let later = ms(2200) + IDLE_EVICT + Duration::from_secs(1);
        for i in 0..300u32 {
            t.roll(&((i % 2) as u8 + 10), "x".into(), later, 1.0, false);
        }
        assert!(!t.m.borrow().contains_key(&1));
        assert!(t.m.borrow().len() <= 2);
    }
}
