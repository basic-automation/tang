//! Radial folder geometry (motion-polish spec item 3R). Pure: dp in, dp out.
//!
//! An open folder blooms into up to two rings centred on the press point.
//! Near an edge the centre may slide up to `shift_max` (dock: `shift_max_dock`);
//! if full circles still don't fit, the rings become arcs facing open space;
//! if even that can't hold every app, the page capacity drops and the rest
//! go to further pages. Nothing is dropped, overlapped, put outside the safe
//! rect or under the finger.
//!
//! Angles: 0 = 12 o'clock, clockwise (screen y grows down). RTL mirrors θ → −θ.

use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn dist(self, o: Point) -> f32 {
        (self.x - o.x).hypot(self.y - o.y)
    }
}

/// Where slot centres may go (already including the outer edges' insets).
/// Slot centres are kept `icon/2` inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafeRect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

/// Top edge of the safe rect for a folder opened on home: the ring keeps
/// clear of the home header (wordmark, Lowdown, stacked widgets) that ends at
/// `header_bottom`, so no app lands on its text. A folder whose face sits
/// inside the header band (or a dock folder) only keeps out of the status bar.
pub fn home_safe_top(status_top: f32, header_bottom: f32, face_top: f32, in_dock: bool) -> f32 {
    if in_dock || face_top + 0.5 < header_bottom {
        status_top
    } else {
        status_top.max(header_bottom)
    }
}

/// Grid rows of home header above row `face_row`: the bottom of the lowest
/// placed widget (wordmark, Lowdown, …; `(row, rows)`) that ends at or above it.
pub fn header_rows(widgets: impl IntoIterator<Item = (u32, u32)>, face_row: u32) -> u32 {
    widgets.into_iter().map(|(r, n)| r + n).filter(|&end| end <= face_row).max().unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialSpec {
    pub icon: f32,
    pub gap: f32,
    pub shift_max: f32,
    pub shift_max_dock: f32,
}

impl RadialSpec {
    pub const fn new(icon: f32) -> Self {
        Self { icon, gap: 16.0, shift_max: 64.0, shift_max_dock: 96.0 }
    }
    pub fn chord(&self) -> f32 {
        self.icon + self.gap
    }
    /// Minimum distance between a slot centre and the press point.
    pub fn exclusion(&self) -> f32 {
        self.icon / 2.0 + 24.0
    }
    /// Smallest angle between neighbours on a ring of radius `r`.
    pub fn dmin(&self, r: f32) -> f32 {
        2.0 * (self.chord() / (2.0 * r)).min(1.0).asin()
    }
    /// Slots a full circle of radius `r` holds (one slot of slack).
    pub fn cap(&self, r: f32) -> usize {
        ((TAU / self.dmin(r)).floor() as usize).saturating_sub(1).max(1)
    }
    /// `[(radius, capacity); 2]`, radii snapped up to a power of two or a sum of two.
    pub fn rings(&self) -> [(f32, usize); 2] {
        let c = self.chord();
        let r1 = snap_up(c / (2.0 * (PI / 8.0).sin()));
        let r2 = snap_up((c / (2.0 * (PI / 14.0).sin())).max(r1 + c));
        [(r1, self.cap(r1)), (r2, self.cap(r2))]
    }
}

/// Next value ≥ x that is a power of two or a sum of two distinct powers of two.
pub fn snap_up(x: f32) -> f32 {
    let mut best = f32::INFINITY;
    for a in 0..16 {
        for b in 0..16 {
            let v = if a == b { (1u32 << a) as f32 } else { ((1u32 << a) + (1u32 << b)) as f32 };
            if v >= x - 1e-4 && v < best {
                best = v;
            }
        }
    }
    best
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingMode {
    Unused,
    Full,
    Arc,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub ring: u8,
    pub theta: f32,
    pub pos: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RadialLayout {
    pub centre: Point,
    /// Distance the centre slid from the (clamped) press point.
    pub shift: f32,
    /// Slots of the requested page, in reading order (ring, clockwise from the start).
    pub slots: Vec<Slot>,
    pub page_cap: usize,
    pub pages: usize,
    pub mode: [RingMode; 2],
}

const EPS: f32 = 1e-3;
const GRID: f32 = 8.0;

fn pos(c: Point, r: f32, t: f32) -> Point {
    Point::new(c.x + r * t.sin(), c.y - r * t.cos())
}

fn wrap(t: f32) -> f32 {
    t.rem_euclid(TAU)
}

/// Largest free arc `(start, span)` on the circle (c, r), or None if nothing
/// on it is free. Each constraint is `cos(θ − φ) ≥ k`; the blocked set is an
/// open interval centred on φ + π. Analytic, no sampling.
fn free_arc(c: Point, r: f32, s: &SafeRect, spec: &RadialSpec, press: Point) -> Option<(f32, f32)> {
    let h = spec.icon / 2.0;
    // (φ, k): r·cos(θ−φ) ≥ d  ⇔  cos(θ−φ) ≥ d / r
    let mut cons: Vec<(f32, f32)> = vec![
        (PI / 2.0, (s.l + h - c.x) / r),       // x ≥ l + h
        (3.0 * PI / 2.0, (c.x - (s.r - h)) / r), // x ≤ r − h
        (PI, (s.t + h - c.y) / r),             // y ≥ t + h
        (0.0, (c.y - (s.b - h)) / r),          // y ≤ b − h
    ];
    // |c − press + r·u| ≥ e
    let v = Point::new(c.x - press.x, c.y - press.y);
    let vl = v.x.hypot(v.y);
    let e = spec.exclusion();
    if vl < 1e-4 {
        if r < e {
            return None;
        }
    } else {
        let phi = v.x.atan2(-v.y);
        cons.push((phi, (e * e - vl * vl - r * r) / (2.0 * r * vl)));
    }
    // Blocked intervals as (start, len), a little widened so endpoints stay inside.
    let mut blocked: Vec<(f32, f32)> = Vec::new();
    for (phi, k) in cons {
        let k = k + EPS / r;
        if k <= -1.0 {
            continue;
        }
        if k > 1.0 {
            return None;
        }
        let a = k.acos(); // free: |θ−φ| ≤ a
        blocked.push((wrap(phi + a), TAU - 2.0 * a));
    }
    if blocked.is_empty() {
        return Some((0.0, TAU));
    }
    // Split wrapping intervals, sort, merge within [0, TAU).
    let mut iv: Vec<(f32, f32)> = Vec::new();
    for (st, len) in blocked {
        let en = st + len;
        if en > TAU {
            iv.push((st, TAU));
            iv.push((0.0, en - TAU));
        } else {
            iv.push((st, en));
        }
    }
    iv.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut m: Vec<(f32, f32)> = Vec::new();
    for (st, en) in iv {
        match m.last_mut() {
            Some(last) if st <= last.1 => last.1 = last.1.max(en),
            _ => m.push((st, en)),
        }
    }
    let mut best: Option<(f32, f32)> = None;
    let mut take = |st: f32, span: f32| {
        if span > 1e-6 && best.map_or(true, |b: (f32, f32)| span > b.1) {
            best = Some((wrap(st), span));
        }
    };
    for w in m.windows(2) {
        take(w[0].1, w[1].0 - w[0].1);
    }
    let (first, last) = (m[0], m[m.len() - 1]);
    take(last.1, TAU - last.1 + first.0);
    best
}

fn full_angles(k: usize, ring: usize) -> Vec<f32> {
    match (ring, k) {
        (0, 2) => vec![1.5 * PI, 0.5 * PI],
        (0, 3) => vec![1.5 * PI, 0.0, 0.5 * PI],
        _ => {
            let d = TAU / k as f32;
            let off = if ring == 0 { -PI / 4.0 } else { d / 2.0 };
            (0..k).map(|i| wrap(off + i as f32 * d)).collect()
        }
    }
}

fn ring_place(
    c: Point,
    ri: usize,
    n: usize,
    s: &SafeRect,
    spec: &RadialSpec,
    rings: &[(f32, usize); 2],
    press: Point,
    allow_arc: bool,
) -> Option<(Vec<f32>, RingMode)> {
    let (r, cap) = rings[ri];
    let (st, span) = free_arc(c, r, s, spec, press)?;
    let k = n.min(cap);
    if span >= TAU - 1e-6 {
        return Some((full_angles(k, ri), RingMode::Full));
    }
    if !allow_arc {
        return None;
    }
    let k = k.min((span / spec.dmin(r)).floor() as usize + 1);
    let used = if k > 1 { span.min((k - 1) as f32 * TAU / cap as f32) } else { 0.0 };
    let s0 = st + (span - used) / 2.0;
    let d = if k > 1 { used / (k - 1) as f32 } else { 0.0 };
    Some(((0..k).map(|i| wrap(s0 + i as f32 * d)).collect(), RingMode::Arc))
}

fn place(
    c: Point,
    n: usize,
    s: &SafeRect,
    spec: &RadialSpec,
    rings: &[(f32, usize); 2],
    press: Point,
    allow_arc: bool,
) -> Option<(Vec<Slot>, [RingMode; 2])> {
    let mut slots = Vec::with_capacity(n);
    let mut mode = [RingMode::Unused; 2];
    let mut left = n;
    for ri in 0..2 {
        if left == 0 {
            break;
        }
        match ring_place(c, ri, left, s, spec, rings, press, allow_arc) {
            Some((ang, m)) => {
                mode[ri] = m;
                left -= ang.len();
                slots.extend(ang.into_iter().map(|t| Slot { ring: ri as u8, theta: t, pos: pos(c, rings[ri].0, t) }));
            }
            None if !allow_arc => return None,
            None => {}
        }
    }
    (left == 0).then_some((slots, mode))
}

fn inside(p: Point, s: &SafeRect, h: f32) -> bool {
    p.x >= s.l + h && p.x <= s.r - h && p.y >= s.t + h && p.y <= s.b - h
}

/// Candidate centres within `cap` of `c0` on an 8 dp grid, nearest first
/// (stable over x-major grid order, matching the prototype).
fn candidates(c0: Point, s: &SafeRect, h: f32, cap: f32) -> Vec<Point> {
    let n = (cap / GRID).floor() as i32;
    let mut v = Vec::new();
    for i in -n..=n {
        for j in -n..=n {
            let p = Point::new(c0.x + i as f32 * GRID, c0.y + j as f32 * GRID);
            if p.dist(c0) <= cap + 1e-4 && inside(p, s, h) {
                v.push(p);
            }
        }
    }
    v.sort_by(|a, b| a.dist(c0).total_cmp(&b.dist(c0)));
    v
}

/// Lay out page `page` of an `n`-app folder pressed at `press`.
/// `dock`: the folder lives in the dock (bigger shift allowance; the caller's
/// safe rect then includes the dock band).
/// Top-left of an inner-ring label box (`lw`×`lh`) for an icon of size `icon`
/// centred at `pos`, slot angle `theta` (0 = up, clockwise). It sits radially
/// outward just past the icon; if keeping it on screen (`vw`, 4 dp margin)
/// would push it back over the icon, it mirrors to the icon's other side, and
/// failing that drops below the icon.
pub fn label_box(pos: (f32, f32), theta: f32, icon: f32, lw: f32, lh: f32, vw: f32) -> (f32, f32) {
    let (sx, cy) = (theta.sin(), theta.cos());
    let d = icon / 2.0 + 6.0;
    let ly = pos.1 - cy * (d + lh / 2.0 + 2.0) - lh / 2.0;
    let place = |sx: f32| pos.0 + sx * (d + lw / 2.0 * sx.abs().powf(2.0)) - lw / 2.0;
    let clamp = |x: f32| x.clamp(4.0, (vw - 4.0 - lw).max(4.0));
    let half = icon / 2.0;
    // Overlap only matters when the box is level with the icon.
    let level = (ly + lh > pos.1 - half) && (ly < pos.1 + half);
    let hits = |x: f32| level && x < pos.0 + half && x + lw > pos.0 - half;
    let want = place(sx);
    let x = clamp(want);
    if !hits(x) || !hits(want) && (x - want).abs() < 0.5 { return (x, ly) }
    let m = clamp(place(-sx));
    if !hits(m) { return (m, ly) }
    (clamp(pos.0 - lw / 2.0), pos.1 + half + 4.0)
}

pub fn radial_layout(press: Point, n: usize, page: usize, safe: SafeRect, spec: &RadialSpec, dock: bool, rtl: bool) -> RadialLayout {
    let h = spec.icon / 2.0;
    let rings = spec.rings();
    let shift_cap = if dock { spec.shift_max_dock } else { spec.shift_max };
    let c0 = Point::new(
        press.x.max(safe.l + h).min(safe.r - h),
        press.y.max(safe.t + h).min(safe.b - h),
    );
    let n = n.max(1);
    let cands = candidates(c0, &safe, h, shift_cap);
    let full = rings[0].1 + rings[1].1;
    for k in (1..=n.min(full)).rev() {
        for allow_arc in [false, true] {
            for &c in &cands {
                if let Some(res) = place(c, k, &safe, spec, &rings, press, allow_arc) {
                    let pages = n.div_ceil(k);
                    let page = page.min(pages - 1);
                    let m = k.min(n - page * k);
                    let (mut slots, mode) =
                        if m == k { res } else { place(c, m, &safe, spec, &rings, press, allow_arc).unwrap_or(res) };
                    if rtl {
                        for sl in &mut slots {
                            sl.theta = wrap(-sl.theta);
                            sl.pos = pos(c, rings[sl.ring as usize].0, sl.theta);
                        }
                    }
                    return RadialLayout { centre: c, shift: c.dist(c0), slots, page_cap: k, pages, mode };
                }
            }
        }
    }
    // Unreachable for any safe rect that fits one icon beside the press; degrade
    // to a single slot at the clamped centre's farthest-from-press side.
    let t = (c0.x - press.x).atan2(-(c0.y - press.y));
    RadialLayout {
        centre: c0,
        shift: 0.0,
        slots: vec![Slot { ring: 0, theta: t, pos: pos(c0, rings[0].0, t) }],
        page_cap: 1,
        pages: n,
        mode: [RingMode::Arc, RingMode::Unused],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 412.0;
    const H: f32 = 915.0;
    // Prototype frame: status 32, nav 48, dock 96, sides 16.
    fn frame(w: f32, h: f32, dock: bool) -> SafeRect {
        SafeRect { l: 16.0, t: 32.0, r: w - 16.0, b: h - 48.0 - if dock { 0.0 } else { 96.0 } }
    }
    #[test]
    fn ring_keeps_clear_of_home_header() {
        // Folder on the first free cell under the Lowdown, at the left edge
        // ("The Gang" on the 10a): no slot may rise into the header text.
        // Wordmark rows 0–1, Lowdown row 2, folder row 3 (the 10a layout);
        // a widget below the folder doesn't count.
        assert_eq!(header_rows([(0, 2), (2, 1), (5, 2)], 3), 3);
        assert_eq!(header_rows([(4, 1)], 3), 0);
        let header = 130.0;
        assert_eq!(home_safe_top(32.0, header, 130.0, false), header);
        assert_eq!(home_safe_top(32.0, header, 600.0, true), 32.0);
        assert_eq!(home_safe_top(32.0, header, 60.0, false), 32.0);
        let spec = RadialSpec::new(48.0);
        let safe = SafeRect { t: home_safe_top(32.0, header, 130.0, false), ..frame(W, H, false) };
        let l = radial_layout(Point::new(36.0, 145.0), 2, 0, safe, &spec, false, false);
        assert_eq!(l.slots.len(), 2);
        for s in &l.slots {
            assert!(s.pos.y - 24.0 >= header - 0.5, "slot {:?} over the header", s.pos);
        }
    }
    fn deg(t: f32) -> f32 {
        t.to_degrees().rem_euclid(360.0)
    }
    fn ang_eq(a: f32, b: f32, tol: f32) -> bool {
        let d = (deg(a) - b).rem_euclid(360.0);
        d.min(360.0 - d) <= tol
    }
    fn min_pair(s: &[Slot]) -> f32 {
        let mut m = f32::INFINITY;
        for i in 0..s.len() {
            for j in i + 1..s.len() {
                m = m.min(s[i].pos.dist(s[j].pos));
            }
        }
        m
    }
    fn lay(p: (f32, f32), n: usize, page: usize, w: f32, h: f32, icon: f32, dock: bool) -> RadialLayout {
        radial_layout(Point::new(p.0, p.1), n, page, frame(w, h, dock), &RadialSpec::new(icon), dock, false)
    }
    fn check_invariants(l: &RadialLayout, press: Point, n: usize, s: &SafeRect, spec: &RadialSpec, dock: bool) {
        assert!(l.page_cap >= 1);
        assert_eq!(l.slots.len(), n.min(l.page_cap));
        assert_eq!(l.pages, n.div_ceil(l.page_cap));
        assert!(min_pair(&l.slots) >= spec.chord() - 0.05, "min pair {}", min_pair(&l.slots));
        assert!(l.shift <= if dock { spec.shift_max_dock } else { spec.shift_max } + 1e-3);
        for sl in &l.slots {
            assert!(inside(sl.pos, s, spec.icon / 2.0 - 0.05), "{:?} outside {:?}", sl.pos, s);
            assert!(sl.pos.dist(press) >= spec.exclusion() - 0.05, "slot under finger");
        }
    }

    #[test]
    fn radii_scale_with_icon() {
        assert_eq!(RadialSpec::new(48.0).rings(), [(96.0, 8), (160.0, 14)]);
        assert_eq!(RadialSpec::new(64.0).rings(), [(128.0, 8), (256.0, 19)]);
    }

    #[test]
    fn centre_eight_full_inner() {
        let l = lay((206.0, 420.0), 8, 0, W, H, 48.0, false);
        assert_eq!(l.shift, 0.0);
        assert_eq!(l.mode, [RingMode::Full, RingMode::Unused]);
        for (i, s) in l.slots.iter().enumerate() {
            assert_eq!(s.ring, 0);
            assert!(ang_eq(s.theta, (-45.0 + 45.0 * i as f32).rem_euclid(360.0), 0.01));
        }
    }

    #[test]
    fn centre_small_counts() {
        let a = |n| lay((206.0, 420.0), n, 0, W, H, 48.0, false).slots.iter().map(|s| deg(s.theta).round()).collect::<Vec<_>>();
        assert_eq!(a(1), vec![315.0]); // 4+ rule; a single app also sits at 10:30 in the prototype
        assert_eq!(a(2), vec![270.0, 90.0]);
        assert_eq!(a(3), vec![270.0, 0.0, 90.0]);
        let l = lay((206.0, 420.0), 12, 0, W, H, 48.0, false);
        assert_eq!(l.slots.iter().filter(|s| s.ring == 0).count(), 8);
        let outer: Vec<f32> = l.slots.iter().filter(|s| s.ring == 1).map(|s| deg(s.theta).round()).collect();
        assert_eq!(outer, vec![45.0, 135.0, 225.0, 315.0]);
    }

    #[test]
    fn centre_twenty_four_pages() {
        let l = lay((206.0, 420.0), 24, 0, W, H, 48.0, false);
        assert_eq!((l.page_cap, l.pages), (22, 2));
        assert_eq!(lay((206.0, 420.0), 24, 1, W, H, 48.0, false).slots.len(), 2);
    }

    #[test]
    fn edges_arc_away() {
        let spec = RadialSpec::new(48.0);
        let s = frame(W, H, false);
        // (press, facing angle of the arc's middle, inner count, outer count)
        for (p, face) in [((206.0, 60.0), 180.0), ((206.0, 757.0), 0.0), ((20.0, 420.0), 90.0), ((400.0, 420.0), 270.0)] {
            let l = lay(p, 8, 0, W, H, 48.0, false);
            check_invariants(&l, Point::new(p.0, p.1), 8, &s, &spec, false);
            assert_eq!(l.mode, [RingMode::Arc, RingMode::Arc], "{p:?}");
            assert_eq!(l.slots.iter().filter(|s| s.ring == 0).count(), 5, "{p:?}");
            assert_eq!(l.slots.iter().filter(|s| s.ring == 1).count(), 3, "{p:?}");
            // middle slot of each ring faces away from the edge
            for ring in 0..2u8 {
                let r: Vec<&Slot> = l.slots.iter().filter(|s| s.ring == ring).collect();
                assert!(ang_eq(r[r.len() / 2].theta, face, 1.0), "{p:?} ring {ring}: {}", deg(r[r.len() / 2].theta));
            }
        }
    }

    #[test]
    fn corner_pages_and_shift() {
        let l = lay((30.0, 60.0), 22, 0, W, H, 48.0, false);
        check_invariants(&l, Point::new(30.0, 60.0), 22, &frame(W, H, false), &RadialSpec::new(48.0), false);
        assert_eq!((l.page_cap, l.pages), (10, 3));
        assert!((l.shift - 51.2).abs() < 0.5, "shift {}", l.shift);
    }

    #[test]
    fn small_frame() {
        let l = lay((180.0, 300.0), 22, 0, 360.0, 640.0, 48.0, false);
        assert_eq!((l.page_cap, l.pages), (20, 2));
        assert_eq!(l.slots.len(), 20);
    }

    #[test]
    fn landscape() {
        let a = lay((890.0, 200.0), 12, 0, 915.0, 412.0, 48.0, false);
        check_invariants(&a, Point::new(890.0, 200.0), 12, &frame(915.0, 412.0, false), &RadialSpec::new(48.0), false);
        assert_eq!((a.page_cap, a.pages), (10, 2));
        let b = lay((20.0, 40.0), 9, 0, 640.0, 360.0, 48.0, false);
        check_invariants(&b, Point::new(20.0, 40.0), 9, &frame(640.0, 360.0, false), &RadialSpec::new(48.0), false);
        assert_eq!((b.page_cap, b.pages), (7, 2));
    }

    #[test]
    fn icon_64() {
        let spec = RadialSpec::new(64.0);
        let l = lay((206.0, 420.0), 8, 0, W, H, 64.0, false);
        assert!(min_pair(&l.slots) >= 80.0);
        assert!(l.slots.iter().all(|s| (s.pos.dist(l.centre) - 128.0).abs() < 0.01));
        check_invariants(&l, Point::new(206.0, 420.0), 8, &frame(W, H, false), &spec, false);
    }

    #[test]
    fn dock_folder_faces_up() {
        let s = frame(W, H, true);
        let l = lay((140.0, 819.0), 6, 0, W, H, 48.0, true);
        check_invariants(&l, Point::new(140.0, 819.0), 6, &s, &RadialSpec::new(48.0), true);
        assert_eq!(l.slots.len(), 6);
        assert!(l.slots.iter().all(|sl| sl.pos.y <= H - 48.0 - 24.0 + 0.05)); // never in the nav band
        let mid = &l.slots[l.slots.len() / 2];
        assert!(mid.pos.y < 819.0, "arc should face up");
    }

    #[test]
    fn rtl_mirrors() {
        let s = frame(W, H, false);
        let spec = RadialSpec::new(48.0);
        for p in [(206.0, 420.0), (206.0, 60.0)] {
            let a = radial_layout(Point::new(p.0, p.1), 12, 0, s, &spec, false, false);
            let b = radial_layout(Point::new(p.0, p.1), 12, 0, s, &spec, false, true);
            for (x, y) in a.slots.iter().zip(&b.slots) {
                assert!(ang_eq(y.theta, (360.0 - deg(x.theta)).rem_euclid(360.0), 0.01));
            }
        }
    }

    #[test]
    fn property() {
        // xorshift, deterministic
        let mut st: u64 = 0x9e3779b97f4a7c15;
        let mut rnd = move || {
            st ^= st << 13;
            st ^= st >> 7;
            st ^= st << 17;
            (st >> 11) as f32 / (1u64 << 53) as f32
        };
        for (w, h) in [(412.0, 915.0), (360.0, 640.0), (915.0, 412.0), (640.0, 360.0)] {
            for icon in [48.0, 64.0] {
                let spec = RadialSpec::new(icon);
                for _ in 0..150 {
                    let p = Point::new(rnd() * w, rnd() * h);
                    let n = 1 + (rnd() * 30.0) as usize;
                    let dock = rnd() < 0.2;
                    let s = frame(w, h, dock);
                    let l = radial_layout(p, n, 0, s, &spec, dock, false);
                    check_invariants(&l, p, n, &s, &spec, dock);
                    // every page together holds every app
                    let total: usize = (0..l.pages).map(|pg| radial_layout(p, n, pg, s, &spec, dock, false).slots.len()).sum();
                    assert_eq!(total, n);
                }
            }
        }
    }
}

#[cfg(test)]
mod label_box_tests {
    use super::label_box;
    #[test]
    fn edge_label_never_covers_its_icon() {
        let (icon, lw, lh, vw) = (56.0, 80.0, 16.0, 411.0);
        // Icon hard against the right edge, label wants to go further right (θ = 90°).
        let pos = (vw - 30.0, 600.0);
        let (x, _) = label_box(pos, std::f32::consts::FRAC_PI_2, icon, lw, lh, vw);
        assert!(x + lw <= pos.0 - icon / 2.0, "label at {x} overlaps icon at {}", pos.0);
        // Room on its own side: unchanged outward placement.
        let pos = (200.0, 600.0);
        let (x, _) = label_box(pos, std::f32::consts::FRAC_PI_2, icon, lw, lh, vw);
        assert!(x >= pos.0 + icon / 2.0);
        // Left edge mirrors to the right.
        let pos = (30.0, 600.0);
        let (x, _) = label_box(pos, -std::f32::consts::FRAC_PI_2, icon, lw, lh, vw);
        assert!(x >= pos.0 + icon / 2.0);
        // Straight up: above the icon, no horizontal overlap check needed.
        let (_, y) = label_box((200.0, 600.0), 0.0, icon, lw, lh, vw);
        assert!(y + lh <= 600.0 - icon / 2.0);
    }
}
