//! Home-grid reorder solver: a port of AOSP Launcher3's
//! `celllayout/ReorderAlgorithm` (and the `CellLayout` helpers it leans
//! on), so dropping / resizing a widget behaves like the Pixel launcher.
//!
//! Pure and allocation-light: a solve copies the item rects once and works
//! on a fixed bit grid (no per-cell `Vec`s). Coordinates are grid cells;
//! the dragged item's *visual centre* is in cell units (cell (0,0) has its
//! centre at (0.5, 0.5); Tang has no gap between cells).
//!
//! `calculate_reorder` mirrors `ReorderAlgorithm#calculateReorder`:
//! 1. a push solution (`findReorderSolution`, shrinking one cell at a time
//!    down to the minimum, width first, alternating) — each attempt tries
//!    `rearrangementExists`: push the overlapped cluster in the drag
//!    direction (cardinal order as AOSP), else move the overlapped items as
//!    one block to the nearest free area, else move each to its own nearest
//!    free cell (ties broken toward the push direction);
//! 2. the nearest empty area (grown from the minimum up to the full span);
//! 3. drop in place.
//! The push solution wins when its area is at least the empty one's.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Span {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Span { x, y, w, h }
    }
    fn right(&self) -> i32 {
        self.x + self.w
    }
    fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn intersects(&self, o: &Span) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn contains(&self, o: &Span) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    pub fn area(&self) -> i32 {
        self.w * self.h
    }
    fn union(&self, o: &Span) -> Span {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Span { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
}

/// An item on the page (icon 1×1, widget w×h). `movable` = AOSP `canReorder`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub at: Span,
    pub movable: bool,
}

/// What is being dropped / where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Req {
    pub cols: i32,
    pub rows: i32,
    /// Dragged item's visual centre, in cells.
    pub cx: f32,
    pub cy: f32,
    pub w: i32,
    pub h: i32,
    pub min_w: i32,
    pub min_h: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    /// Where (and how big) the dropped item lands.
    pub at: Span,
    /// Every piece's position in this solution (same order as the input).
    pub items: Vec<Span>,
    /// Push direction used (for the hint / wiggle).
    pub dir: (i32, i32),
}

impl Solution {
    /// Indices of pieces this solution moves.
    pub fn moved<'a>(&'a self, before: &'a [Piece]) -> impl Iterator<Item = usize> + 'a {
        self.items.iter().zip(before).enumerate().filter(|(_, (a, b))| **a != b.at).map(|(i, _)| i)
    }
}

/// Fixed occupancy grid (≤ 32×32 cells, no allocation).
#[derive(Clone, Copy)]
struct Occ {
    cols: i32,
    rows: i32,
    bits: [u32; 32],
}

impl Occ {
    fn new(cols: i32, rows: i32) -> Self {
        Occ { cols: cols.clamp(0, 32), rows: rows.clamp(0, 32), bits: [0; 32] }
    }
    fn mark(&mut self, s: &Span, on: bool) {
        for y in s.y.max(0)..s.bottom().min(self.rows) {
            for x in s.x.max(0)..s.right().min(self.cols) {
                if on {
                    self.bits[y as usize] |= 1 << x;
                } else {
                    self.bits[y as usize] &= !(1 << x);
                }
            }
        }
    }
    fn get(&self, x: i32, y: i32) -> bool {
        x < 0 || y < 0 || x >= self.cols || y >= self.rows || self.bits[y as usize] & (1 << x) != 0
    }
}

fn sign(v: f64) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// `computeDirectionVector`: each axis kept when |cos| / |sin| > 0.5.
pub fn direction(dx: f64, dy: f64) -> (i32, i32) {
    let a = (dy / dx).atan();
    let mut r = (0, 0);
    if a.cos().abs() > 0.5 {
        r.0 = sign(dx);
    }
    if a.sin().abs() > 0.5 {
        r.1 = sign(dy);
    }
    r
}

/// `findNearestAreaIgnoreOccupied`: top-left of a `w`×`h` area whose
/// centre is nearest the visual centre (ties go to the later cell, as AOSP).
pub fn nearest_cell(cols: i32, rows: i32, cx: f32, cy: f32, w: i32, h: i32) -> (i32, i32) {
    let px = cx - (w - 1) as f32 / 2.0;
    let py = cy - (h - 1) as f32 / 2.0;
    ((px.floor() as i32).clamp(0, (cols - w).max(0)), (py.floor() as i32).clamp(0, (rows - h).max(0)))
}

/// Does any piece (other than those skipped) overlap `r`?
pub fn region_occupied(items: &[Piece], r: &Span) -> bool {
    items.iter().any(|p| p.at.intersects(r))
}

/// Finger offsets under this share of a cell count as "on the centre".
pub const DROP_DEAD_ZONE: f32 = 0.05;

/// `getDirectionVectorForDrop`.
pub fn drop_direction(items: &[Piece], req: &Req) -> (i32, i32) {
    let (tx, ty) = nearest_cell(req.cols, req.rows, req.cx, req.cy, req.w, req.h);
    let region = Span::new(tx, ty, req.w, req.h);
    // AOSP getIntersectingRectanglesInRegion: boundingRect starts as the region.
    let drop = items.iter().filter(|p| p.at.intersects(&region)).fold(region, |a, p| a.union(&p.at));
    // AOSP getDirectionVectorForDrop: the finger's offset from the drop
    // region's centre picks the direction; a full-width / full-height span
    // zeroes that axis. A small dead-zone (DROP_DEAD_ZONE of a cell) stands
    // in for AOSP's whole-pixel rounding so finger jitter over the centre
    // falls back to the default (sideways).
    let mut dx = ((drop.x as f32 + drop.w as f32 / 2.0) - req.cx) / req.w.max(1) as f32;
    let mut dy = ((drop.y as f32 + drop.h as f32 / 2.0) - req.cy) / req.h.max(1) as f32;
    if dx.abs() < DROP_DEAD_ZONE || drop.w == req.cols || req.w == req.cols {
        dx = 0.0;
    }
    if dy.abs() < DROP_DEAD_ZONE || drop.h == req.rows || req.h == req.rows {
        dy = 0.0;
    }
    if dx == 0.0 && dy == 0.0 {
        (1, 0)
    } else {
        direction(dx as f64, dy as f64)
    }
}

/// `ReorderAlgorithm#findNearestArea`: nearest top-left (grid distance) for
/// a `w`×`h` area, ties to the larger dot product with `dir`. With `block`
/// (bits relative to the area), only those cells must be free (interlock).
fn nearest_area(cell: (i32, i32), w: i32, h: i32, dir: (i32, i32), occ: &Occ, block: Option<&Occ>) -> Option<(i32, i32)> {
    let mut best: Option<(f64, i32, (i32, i32))> = None;
    for y in 0..occ.rows - (h - 1) {
        'inner: for x in 0..occ.cols - (w - 1) {
            for i in 0..w {
                for j in 0..h {
                    if occ.get(x + i, y + j) && block.map_or(true, |b| b.get(i, j)) {
                        continue 'inner;
                    }
                }
            }
            let d = (((x - cell.0) as f64).powi(2) + ((y - cell.1) as f64).powi(2)).sqrt();
            let cd = direction((x - cell.0) as f64, (y - cell.1) as f64);
            let score = dir.0 * cd.0 + dir.1 * cd.1;
            if best.map_or(true, |(bd, bs, _)| d < bd || (d == bd && score > bs)) {
                best = Some((d, score, (x, y)));
            }
        }
    }
    best.map(|b| b.2)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

struct Solver<'a> {
    cols: i32,
    rows: i32,
    pieces: &'a [Piece],
    pos: Vec<Span>,
}

impl Solver<'_> {
    fn occ_except(&self, skip: impl Fn(usize) -> bool, drop: &Span) -> Occ {
        let mut o = Occ::new(self.cols, self.rows);
        for (i, s) in self.pos.iter().enumerate() {
            if !skip(i) {
                o.mark(s, true);
            }
        }
        o.mark(drop, true);
        o
    }

    fn bounds(&self, views: &[usize]) -> Span {
        views.iter().map(|&i| self.pos[i]).reduce(|a, b| a.union(&b)).unwrap_or(Span::new(0, 0, 0, 0))
    }

    /// `ViewCluster#isViewTouchingEdge`.
    fn touching(&self, cluster: &[usize], v: &Span, e: Edge) -> bool {
        match e {
            Edge::Left | Edge::Right => (v.y..v.bottom()).any(|r| {
                let rows = cluster.iter().map(|&i| self.pos[i]).filter(|s| r >= s.y && r < s.bottom());
                match e {
                    Edge::Left => rows.map(|s| s.x).min() == Some(v.right()),
                    _ => rows.map(|s| s.right()).max() == Some(v.x),
                }
            }),
            Edge::Top | Edge::Bottom => (v.x..v.right()).any(|c| {
                let cols = cluster.iter().map(|&i| self.pos[i]).filter(|s| c >= s.x && c < s.right());
                match e {
                    Edge::Top => cols.map(|s| s.y).min() == Some(v.bottom()),
                    _ => cols.map(|s| s.bottom()).max() == Some(v.y),
                }
            }),
        }
    }

    /// `pushViewsToTempLocation`: shove the cluster one cell at a time,
    /// collecting whatever its leading edge touches.
    fn push(&mut self, views: &[usize], drop: &Span, dir: (i32, i32)) -> bool {
        let r = self.bounds(views);
        let (edge, mut dist) = if dir.0 < 0 {
            (Edge::Left, r.right() - drop.x)
        } else if dir.0 > 0 {
            (Edge::Right, drop.right() - r.x)
        } else if dir.1 < 0 {
            (Edge::Top, r.bottom() - drop.y)
        } else {
            (Edge::Bottom, drop.bottom() - r.y)
        };
        if dist <= 0 {
            return false;
        }
        let saved = self.pos.clone();
        let mut cluster: Vec<usize> = views.to_vec();
        let mut fail = false;
        while dist > 0 && !fail {
            loop {
                let mut added = false;
                for i in 0..self.pos.len() {
                    if cluster.contains(&i) || !self.touching(&cluster, &self.pos[i], edge) {
                        continue;
                    }
                    if !self.pieces[i].movable {
                        fail = true;
                        break;
                    }
                    cluster.push(i);
                    added = true;
                }
                if !added || fail {
                    break;
                }
            }
            dist -= 1;
            let (sx, sy) = match edge {
                Edge::Left => (-1, 0),
                Edge::Right => (1, 0),
                Edge::Top => (0, -1),
                Edge::Bottom => (0, 1),
            };
            for &i in &cluster {
                self.pos[i].x += sx;
                self.pos[i].y += sy;
            }
        }
        let b = self.bounds(&cluster);
        if !fail && b.x >= 0 && b.right() <= self.cols && b.y >= 0 && b.bottom() <= self.rows {
            true
        } else {
            self.pos = saved;
            false
        }
    }

    /// `attemptPushInDirection` (same direction order as AOSP).
    fn attempt_push(&mut self, views: &[usize], drop: &Span, mut dir: (i32, i32)) -> bool {
        if dir.0.abs() + dir.1.abs() > 1 {
            for _ in 0..2 {
                for i in [1, 0] {
                    let mut d = dir;
                    if i == 1 { d.1 = 0 } else { d.0 = 0 }
                    if self.push(views, drop, d) {
                        return true;
                    }
                }
                dir = (-dir.0, -dir.1);
            }
        } else {
            for _ in 0..2 {
                for _ in 0..2 {
                    if self.push(views, drop, dir) {
                        return true;
                    }
                    dir = (-dir.0, -dir.1);
                }
                dir = (dir.1, dir.0);
            }
        }
        false
    }

    /// `addViewsToTempLocation`: the overlapped items move as one block.
    fn move_block(&mut self, views: &[usize], drop: &Span, dir: (i32, i32)) -> bool {
        if views.is_empty() {
            return true;
        }
        let b = self.bounds(views);
        let occ = self.occ_except(|i| views.contains(&i), drop);
        let mut block = Occ::new(b.w, b.h);
        for &i in views {
            let s = self.pos[i];
            block.mark(&Span::new(s.x - b.x, s.y - b.y, s.w, s.h), true);
        }
        let Some((x, y)) = nearest_area((b.x, b.y), b.w, b.h, dir, &occ, Some(&block)) else { return false };
        for &i in views {
            self.pos[i].x += x - b.x;
            self.pos[i].y += y - b.y;
        }
        true
    }

    /// `addViewToTempLocation`: one item to its own nearest free area.
    fn move_one(&mut self, v: usize, drop: &Span, dir: (i32, i32)) -> bool {
        let s = self.pos[v];
        let occ = self.occ_except(|i| i == v, drop);
        match nearest_area((s.x, s.y), s.w, s.h, dir, &occ, None) {
            Some((x, y)) => {
                self.pos[v].x = x;
                self.pos[v].y = y;
                true
            }
            None => false,
        }
    }

    /// `rearrangementExists`.
    fn rearrange(&mut self, drop: &Span, dir: (i32, i32)) -> bool {
        if drop.x < 0 || drop.y < 0 || drop.right() > self.cols || drop.bottom() > self.rows {
            return false;
        }
        let mut views: Vec<usize> = (0..self.pos.len()).filter(|&i| self.pos[i].intersects(drop)).collect();
        views.sort_by_key(|&i| (self.pos[i].x, self.pos[i].y));
        if views.iter().any(|&i| !self.pieces[i].movable) {
            return false;
        }
        if views.is_empty() || self.attempt_push(&views, drop, dir) || self.move_block(&views, drop, dir) {
            return true;
        }
        let saved = self.pos.clone();
        for &v in &views {
            if !self.move_one(v, drop, dir) {
                self.pos = saved;
                return false;
            }
        }
        true
    }
}

fn base(items: &[Piece]) -> Vec<Span> {
    items.iter().map(|p| p.at).collect()
}

/// `findReorderSolution` (recursive shrink, `decX` alternation).
pub fn find_reorder_solution(items: &[Piece], req: &Req, dir: (i32, i32)) -> Option<Solution> {
    let (mut w, mut h, mut dec_x) = (req.w, req.h, true);
    loop {
        let (x, y) = nearest_cell(req.cols, req.rows, req.cx, req.cy, w, h);
        let mut s = Solver { cols: req.cols, rows: req.rows, pieces: items, pos: base(items) };
        let drop = Span::new(x, y, w, h);
        if w <= req.cols && h <= req.rows && s.rearrange(&drop, dir) {
            return Some(Solution { at: drop, items: s.pos, dir });
        }
        if w > req.min_w && (req.min_h == h || dec_x) {
            w -= 1;
            dec_x = false;
        } else if h > req.min_h {
            h -= 1;
            dec_x = true;
        } else {
            return None;
        }
    }
}

/// `CellLayout#findNearestVacantArea`: nearest free area of at least the
/// minimum span, grown (width, height, alternating) up to the full span.
pub fn nearest_vacant(items: &[Piece], req: &Req) -> Option<Span> {
    let (minw, minh) = (req.min_w.max(1), req.min_h.max(1));
    if req.w < minw || req.h < minh {
        return None;
    }
    let mut occ = Occ::new(req.cols, req.rows);
    for p in items {
        occ.mark(&p.at, true);
    }
    let px = req.cx - (req.w - 1) as f32 / 2.0;
    let py = req.cy - (req.h - 1) as f32 / 2.0;
    let mut best: Option<(f32, Span)> = None;
    let mut valid: Vec<Span> = Vec::new();
    for y in 0..req.rows - (minh - 1) {
        'inner: for x in 0..req.cols - (minw - 1) {
            for i in 0..minw {
                for j in 0..minh {
                    if occ.get(x + i, y + j) {
                        continue 'inner;
                    }
                }
            }
            let (mut xs, mut ys) = (minw, minh);
            let mut inc_x = true;
            let (mut hit_x, mut hit_y) = (xs >= req.w, ys >= req.h);
            while !(hit_x && hit_y) {
                if inc_x && !hit_x {
                    if (0..ys).any(|j| x + xs > req.cols - 1 || occ.get(x + xs, y + j)) {
                        hit_x = true;
                    } else {
                        xs += 1;
                    }
                } else if !hit_y {
                    if (0..xs).any(|i| y + ys > req.rows - 1 || occ.get(x + i, y + ys)) {
                        hit_y = true;
                    } else {
                        ys += 1;
                    }
                }
                hit_x |= xs >= req.w;
                hit_y |= ys >= req.h;
                inc_x = !inc_x;
            }
            let cur = Span::new(x, y, xs, ys);
            let contained = valid.iter().any(|r| r.contains(&cur));
            valid.push(cur);
            let d = ((x as f32 + 0.5 - px).powi(2) + (y as f32 + 0.5 - py).powi(2)).sqrt();
            let better = match best {
                None => !contained,
                Some((bd, br)) => (d <= bd && !contained) || cur.contains(&br),
            };
            if better {
                best = Some((d, cur));
            }
        }
    }
    best.map(|b| b.1)
}

/// `ReorderAlgorithm#calculateReorder`.
pub fn calculate_reorder(items: &[Piece], req: &Req) -> Option<Solution> {
    if req.w <= 0 || req.h <= 0 {
        return None;
    }
    let dir = drop_direction(items, req);
    let (tx, ty) = nearest_cell(req.cols, req.rows, req.cx, req.cy, req.w, req.h);
    let here = Span::new(tx, ty, req.w, req.h);
    let in_place = (req.w <= req.cols && req.h <= req.rows && !region_occupied(items, &here)).then(|| Solution { at: here, items: base(items), dir });
    let swap = find_reorder_solution(items, req, dir);
    let empty = nearest_vacant(items, req).map(|at| Solution { at, items: base(items), dir });
    match (swap, empty) {
        (Some(s), e) if e.as_ref().map_or(true, |e| s.at.area() >= e.at.area()) => Some(s),
        (_, Some(e)) => Some(e),
        _ => in_place,
    }
}

/// `CellLayout#createAreaForResize`: make room for `at` (exact size),
/// pushing in `dir` (the handle's direction). `None` = no room.
pub fn area_for_resize(items: &[Piece], cols: i32, rows: i32, at: Span, dir: (i32, i32)) -> Option<Vec<Span>> {
    let mut s = Solver { cols, rows, pieces: items, pos: base(items) };
    s.rearrange(&at, dir).then_some(s.pos)
}

/// A resize-frame handle (Launcher3 `AppWidgetResizeFrame` has all four).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge { Left, Top, Right, Bottom }

impl ResizeEdge {
    /// Push direction for `area_for_resize`.
    pub fn dir(self) -> (i32, i32) {
        match self { ResizeEdge::Left => (-1, 0), ResizeEdge::Top => (0, -1), ResizeEdge::Right => (1, 0), ResizeEdge::Bottom => (0, 1) }
    }
}

/// One resize step from an edge drag. `start` = (col, row, w, h) when the drag
/// began, `cand` = the current candidate, `drag` = finger travel in cells since
/// start. The span steps once the handle is past 0.66 of a cell beyond the steps
/// already taken (`RESIZE_THRESHOLD`, hysteresis both ways); the opposite edge
/// stays put. `min`/`max` are span limits; returns the new (col, row, w, h).
pub fn resize_step(edge: ResizeEdge, start: (i32, i32, i32, i32), cand: (i32, i32, i32, i32), drag: (f32, f32), min: (i32, i32), max: (i32, i32), grid: (i32, i32)) -> (i32, i32, i32, i32) {
    let step = |f: f32| if f.abs() > 0.66 { f.round() as i32 } else { 0 };
    let (sc, sr, sw, sh) = start;
    let (_, _, cw, ch) = cand;
    match edge {
        ResizeEdge::Right | ResizeEdge::Left => {
            let travel = if edge == ResizeEdge::Right { drag.0 } else { -drag.0 };
            let dc = step(travel - (cw - sw) as f32);
            let room = if edge == ResizeEdge::Right { grid.0 - sc } else { sc + sw };
            let hi = room.min(max.0).max(1);
            let w = (cw + dc).clamp(min.0.min(hi).max(1), hi);
            let col = if edge == ResizeEdge::Right { sc } else { sc + sw - w };
            (col, sr.clamp(0, (grid.1 - sh).max(0)), w, sh)
        }
        ResizeEdge::Bottom | ResizeEdge::Top => {
            let travel = if edge == ResizeEdge::Bottom { drag.1 } else { -drag.1 };
            let dr = step(travel - (ch - sh) as f32);
            let hi = if edge == ResizeEdge::Bottom { max.1.max(1) } else { (sr + sh).min(max.1).max(1) };
            let h = (ch + dr).clamp(min.1.min(hi).max(1), hi);
            let row = if edge == ResizeEdge::Bottom { sr.clamp(0, (grid.1 - h).max(0)) } else { sr + sh - h };
            (sc, row, sw, h)
        }
    }
}

/// `CellLayout#getReorderRadius` in cells (cell + half gap; Tang: no gap).
pub fn reorder_radius(w: i32, h: i32) -> f32 {
    ((w as f32 / 2.0).powi(2) + (h as f32 / 2.0).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_from_left_and_top_keeps_far_edge() {
        // 2x1 widget at col 3 of a 5-col grid, against the right edge: Right can't grow, Left can.
        let start = (3, 2, 2, 1);
        assert_eq!(resize_step(ResizeEdge::Right, start, start, (1.0, 0.0), (1, 1), (5, 5), (5, 6)), (3, 2, 2, 1));
        assert_eq!(resize_step(ResizeEdge::Left, start, start, (-1.0, 0.0), (1, 1), (5, 5), (5, 6)), (2, 2, 3, 1));
        assert_eq!(resize_step(ResizeEdge::Left, start, start, (-9.0, 0.0), (1, 1), (5, 5), (5, 6)), (0, 2, 5, 1));
        // Shrinking from the left moves the left edge in.
        assert_eq!(resize_step(ResizeEdge::Left, start, start, (1.0, 0.0), (1, 1), (5, 5), (5, 6)), (4, 2, 1, 1));
        // Top grows upward, bottom edge fixed, stops at row 0.
        assert_eq!(resize_step(ResizeEdge::Top, start, start, (0.0, -1.0), (1, 1), (5, 5), (5, 6)), (3, 1, 2, 2));
        assert_eq!(resize_step(ResizeEdge::Top, start, start, (0.0, -9.0), (1, 1), (5, 5), (5, 6)), (3, 0, 2, 3));
        // Hysteresis: under 0.66 cell, nothing moves.
        assert_eq!(resize_step(ResizeEdge::Left, start, start, (-0.6, 0.0), (1, 1), (5, 5), (5, 6)), start);
        // Right / Bottom match the old behaviour.
        let s2 = (0, 0, 2, 1);
        assert_eq!(resize_step(ResizeEdge::Right, s2, s2, (1.0, 0.0), (1, 1), (5, 5), (5, 6)), (0, 0, 3, 1));
        assert_eq!(resize_step(ResizeEdge::Bottom, s2, s2, (0.0, 2.0), (1, 1), (5, 5), (5, 6)), (0, 0, 2, 3));
        assert_eq!(ResizeEdge::Left.dir(), (-1, 0));
    }

    fn icon(x: i32, y: i32) -> Piece {
        Piece { at: Span::new(x, y, 1, 1), movable: true }
    }

    fn req(cx: f32, cy: f32, w: i32, h: i32) -> Req {
        Req { cols: 4, rows: 5, cx, cy, w, h, min_w: w, min_h: h }
    }

    #[test]
    fn direction_vector_matches_aosp() {
        assert_eq!(direction(1.0, 0.0), (1, 0));
        assert_eq!(direction(0.0, -2.0), (0, -1));
        assert_eq!(direction(1.0, 1.0), (1, 1));
        assert_eq!(direction(-3.0, 1.0), (-1, 0));
        assert_eq!(direction(0.0, 0.0), (0, 0));
    }

    #[test]
    fn nearest_cell_centres_span() {
        assert_eq!(nearest_cell(4, 5, 0.5, 0.5, 1, 1), (0, 0));
        assert_eq!(nearest_cell(4, 5, 2.0, 1.0, 2, 2), (1, 0));
        assert_eq!(nearest_cell(4, 5, 9.0, 9.0, 2, 2), (2, 3));
        // Tie between cells goes to the later one, as AOSP's `<=`.
        assert_eq!(nearest_cell(4, 5, 1.0, 0.5, 1, 1), (1, 0));
    }

    #[test]
    fn free_spot_drops_in_place() {
        let items = [icon(3, 4)];
        let s = calculate_reorder(&items, &req(1.0, 1.0, 2, 2)).unwrap();
        assert_eq!(s.at, Span::new(0, 0, 2, 2));
        assert_eq!(s.items, vec![Span::new(3, 4, 1, 1)]);
    }

    #[test]
    fn cluster_is_pushed_in_drag_direction() {
        // Row 0 full: a 1×1 dropped at (0,0) coming from the left pushes
        // the whole row right? No room right, so it pushes down instead.
        let items = [icon(0, 0), icon(1, 0), icon(2, 0), icon(3, 0)];
        let s = calculate_reorder(&items, &Req { cx: 0.3, cy: 0.5, ..req(0.0, 0.0, 1, 1) }).unwrap();
        assert_eq!(s.at, Span::new(0, 0, 1, 1));
        // The icon under the drop moved and nothing overlaps.
        assert_ne!(s.items[0], Span::new(0, 0, 1, 1));
        for (i, a) in s.items.iter().enumerate() {
            assert!(!a.intersects(&s.at));
            for b in &s.items[i + 1..] {
                assert!(!a.intersects(b));
            }
        }
    }

    #[test]
    fn push_moves_touching_neighbours_along() {
        // Icons at (1,0) and (2,0); drop a 1×1 on (1,0) from its left half:
        // direction points right, the cluster (1,0)+(2,0) shifts right by 1.
        let items = [icon(1, 0), icon(2, 0)];
        let s = calculate_reorder(&items, &Req { cx: 1.3, cy: 0.5, ..req(0.0, 0.0, 1, 1) }).unwrap();
        assert_eq!(s.at, Span::new(1, 0, 1, 1));
        assert_eq!(s.items, vec![Span::new(2, 0, 1, 1), Span::new(3, 0, 1, 1)]);
        assert_eq!(s.dir, (1, 0));
    }

    #[test]
    fn widgets_move_too() {
        // A 2×1 widget at (0,1) is pushed down by a 4×1 dropped on row 1.
        let items = [Piece { at: Span::new(0, 1, 2, 1), movable: true }];
        let s = calculate_reorder(&items, &Req { cx: 2.0, cy: 1.3, ..req(0.0, 0.0, 4, 1) }).unwrap();
        assert_eq!(s.at, Span::new(0, 1, 4, 1));
        assert_eq!(s.items[0], Span::new(0, 2, 2, 1));
    }

    #[test]
    fn immovable_blocks_reorder() {
        let items = [Piece { at: Span::new(0, 0, 4, 5), movable: false }];
        assert!(calculate_reorder(&items, &req(1.0, 1.0, 2, 2)).is_none());
    }

    #[test]
    fn shrinks_to_minimum_when_full_size_cannot_fit() {
        // 4×5 page, rows 1..5 full of immovable stuff: only row 0 is free.
        let items = [Piece { at: Span::new(0, 1, 4, 4), movable: false }];
        let r = Req { min_w: 2, min_h: 1, ..req(2.0, 1.0, 4, 2) };
        let s = calculate_reorder(&items, &r).unwrap();
        assert_eq!((s.at.w, s.at.h), (4, 1));
        assert_eq!(s.at.y, 0);
    }

    #[test]
    fn nearest_vacant_grows_from_min() {
        let items = [icon(2, 0)];
        let r = Req { min_w: 1, min_h: 1, ..req(1.0, 0.5, 3, 1) };
        // The 3×1 can't sit at row 0 without the icon; nearest vacant grows to 2×1 at (0,0).
        let v = nearest_vacant(&items, &r).unwrap();
        assert_eq!(v, Span::new(0, 0, 2, 1));
    }

    #[test]
    fn full_page_has_no_solution() {
        let items: Vec<Piece> = (0..5).flat_map(|y| (0..4).map(move |x| icon(x, y))).collect();
        assert!(calculate_reorder(&items, &req(1.0, 1.0, 2, 2)).is_none());
    }

    #[test]
    fn resize_pushes_in_handle_direction() {
        // Widget grows right over the icon at (2,0): the icon goes right.
        let items = [icon(2, 0)];
        let r = area_for_resize(&items, 4, 5, Span::new(0, 0, 3, 1), (1, 0)).unwrap();
        assert_eq!(r[0], Span::new(3, 0, 1, 1));
        // No room anywhere: refused.
        let full: Vec<Piece> = (0..5).flat_map(|y| (0..4).map(move |x| icon(x, y))).filter(|p| p.at.x > 1 || p.at.y > 0).collect();
        assert!(area_for_resize(&full, 4, 5, Span::new(0, 0, 3, 1), (1, 0)).is_none());
    }

    #[test]
    fn deterministic() {
        let items = [icon(0, 0), icon(1, 0), icon(0, 1), icon(1, 1), icon(3, 3)];
        let r = req(1.0, 1.0, 2, 2);
        assert_eq!(calculate_reorder(&items, &r), calculate_reorder(&items, &r));
    }

    #[test]
    fn contained_piece_pushes_down_not_up() {
        // Lowdown (4x1, row 3) fully under a 4x3 wordmark drop at rows 2-4,
        // finger a hair below centre: it goes to row 5, not up.
        let items = [Piece { at: Span::new(0, 3, 4, 1), movable: true }];
        for cy in [3.45, 3.5, 3.55] {
            let r = Req { cols: 5, rows: 12, cx: 2.0, cy, w: 4, h: 3, min_w: 4, min_h: 3 };
            assert_eq!(drop_direction(&items, &r), (1, 0));
            let sol = calculate_reorder(&items, &r).expect("room");
            assert_eq!(sol.at, Span::new(0, 2, 4, 3));
            assert_eq!(sol.items[0], Span::new(0, 5, 4, 1));
        }
    }

    #[test]
    fn same_size_drop_follows_finger() {
        // 1x1 over a 1x1 icon: the finger's side of the cell picks the push (AOSP).
        let items = [icon(2, 3)];
        let left = Req { cols: 5, rows: 12, cx: 2.2, cy: 3.5, w: 1, h: 1, min_w: 1, min_h: 1 };
        let right = Req { cx: 2.8, ..left };
        assert_ne!(drop_direction(&items, &left), drop_direction(&items, &right));
    }

    #[test]
    fn contained_hit_follows_the_finger_not_a_forced_sideways_push() {
        // A 1x1 icon inside a 3x1 drop region: no forced (1, 0) any more.
        let items = [icon(2, 3)];
        let r = Req { cols: 5, rows: 12, cx: 2.5, cy: 3.2, w: 3, h: 1, min_w: 3, min_h: 1 };
        assert_eq!(drop_direction(&items, &r), (0, 1));
        // Dead-zone: jitter over the centre falls back to sideways.
        let r = Req { cx: 2.52, cy: 3.48, ..r };
        assert_eq!(drop_direction(&items, &r), (1, 0));
    }

    #[test]
    fn reorder_never_leaves_grid_rows() {
        // A 5x3 drop at every row over icons filling the bottom 3 rows.
        for rows in [12, 13, 14] {
            let mut items = Vec::new();
            for y in rows - 3..rows {
                for x in 0..5 {
                    items.push(icon(x, y));
                }
            }
            for i in 0..rows * 4 {
                let r = Req { cols: 5, rows, cx: 2.5, cy: i as f32 / 4.0, w: 5, h: 3, min_w: 5, min_h: 3 };
                if let Some(sol) = calculate_reorder(&items, &r) {
                    for sp in sol.items.iter().chain([&sol.at]) {
                        assert!(sp.x >= 0 && sp.y >= 0 && sp.x + sp.w <= 5 && sp.y + sp.h <= rows, "{sp:?} out of {rows} rows");
                    }
                }
            }
        }
    }
}

/// Centres of the four resize handles for a widget frame `[x, y, w, h]`,
/// in `ResizeEdge` order (Left, Top, Right, Bottom). Like Launcher3's
/// `AppWidgetResizeFrame` they sit on the frame border, not inset, so a
/// one-row widget's top and bottom handles never overlap its content or
/// each other.
pub fn handle_points(r: [f32; 4]) -> [(f32, f32); 4] {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    [(r[0], cy), (cx, r[1]), (r[0] + r[2], cy), (cx, r[1] + r[3])]
}

#[cfg(test)]
mod handle_tests {
    use super::handle_points;

    #[test]
    fn handles_sit_on_the_border_and_stay_apart_on_short_widgets() {
        // A one-row widget ~50 dp tall, 24 dp handle dots.
        let r = [16.0, 300.0, 380.0, 50.0];
        let [l, t, rt, b] = handle_points(r);
        assert_eq!((l.0, t.1, rt.0, b.1), (16.0, 300.0, 396.0, 350.0));
        assert!(b.1 - t.1 >= 24.0 * 2.0, "top/bottom dots overlap");
    }
}
