//! Echo motion. Block matching between two frames gives a coarse motion field; with
//! it the loop morphs between frames (each echo slides from where it was to where it
//! is) and the last radar frame can be extrapolated forward for the hand-off into a
//! model forecast.
//!
//! Tile-local: [`flow`] clips out-of-tile pixels to zero, so an echo straddling a
//! border gets a biased vector.  [`flow_stitched`] accepts a [`Neighbourhood`] for `b`
//! so edge blocks search across tile borders, giving consistent motion on both sides.

use crate::blend;
use crate::{dbz, Tile, TILE};

const BLOCK: usize = 32;
const N: usize = TILE / BLOCK;
const RADIUS: i32 = 12;

/// Pixels per frame step, one vector per 32 px block.
#[derive(Clone, Debug, PartialEq)]
pub struct Flow { pub v: Vec<(f32, f32)> }

impl Flow {
    pub fn zero() -> Self { Self { v: vec![(0.0, 0.0); N * N] } }
    /// Bilinear between block centres.
    pub fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let fx = (x / BLOCK as f32 - 0.5).clamp(0.0, (N - 1) as f32);
        let fy = (y / BLOCK as f32 - 0.5).clamp(0.0, (N - 1) as f32);
        let (i0, j0) = (fx.floor() as usize, fy.floor() as usize);
        let (i1, j1) = ((i0 + 1).min(N - 1), (j0 + 1).min(N - 1));
        let (tx, ty) = (fx - i0 as f32, fy - j0 as f32);
        let g = |i: usize, j: usize| self.v[j * N + i];
        let l = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        l(l(g(i0, j0), g(i1, j0), tx), l(g(i0, j1), g(i1, j1), tx), ty)
    }
}

/// Echo strength used for matching: only rain counts (≥ 10 dBZ).
fn level(t: &Tile) -> Vec<i32> { t.px.iter().map(|c| dbz(*c).map_or(0, |d| (d - 10.0).max(0.0) as i32)).collect() }

/// A tile with up to four same-zoom neighbours (left, right, up, down).  Pixel
/// access past the centre tile's border reads from the correct neighbour.
pub struct Neighbourhood<'a> {
    pub centre: &'a Tile,
    pub left: Option<&'a Tile>,
    pub right: Option<&'a Tile>,
    pub up: Option<&'a Tile>,
    pub down: Option<&'a Tile>,
}

impl<'a> Neighbourhood<'a> {
    pub fn new(centre: &'a Tile) -> Self { Self { centre, left: None, right: None, up: None, down: None } }
    pub fn with_left(mut self, t: &'a Tile) -> Self { self.left = Some(t); self }
    pub fn with_right(mut self, t: &'a Tile) -> Self { self.right = Some(t); self }
    pub fn with_up(mut self, t: &'a Tile) -> Self { self.up = Some(t); self }
    pub fn with_down(mut self, t: &'a Tile) -> Self { self.down = Some(t); self }
}

/// Internal SAD block matching parametrised by a pixel getter for `b`.
fn flow_with<Get>(a: &Tile, get_b: Get) -> Flow
where Get: Fn(i32, i32) -> i32
{
    let la = level(a);
    let get_a = |x: i32, y: i32| if x < 0 || y < 0 || x >= TILE as i32 || y >= TILE as i32 { 0 } else { la[y as usize * TILE + x as usize] };
    let mut v = vec![None; N * N];
    for bj in 0..N { for bi in 0..N {
        let (x0, y0) = ((bi * BLOCK) as i32, (bj * BLOCK) as i32);
        let echo: i32 = (0..BLOCK as i32).step_by(2).flat_map(|j| (0..BLOCK as i32).step_by(2).map(move |i| (i, j))).map(|(i, j)| get_a(x0 + i, y0 + j)).sum();
        if echo < 40 { continue } // too little rain to track
        let mut best = (i32::MAX, 0, 0);
        for dy in -RADIUS..=RADIUS { for dx in -RADIUS..=RADIUS {
            let mut sad = 0;
            for j in (0..BLOCK as i32).step_by(2) { for i in (0..BLOCK as i32).step_by(2) {
                sad += (get_a(x0 + i, y0 + j) - get_b(x0 + i + dx, y0 + j + dy)).abs();
            }}
            let cost = sad * 16 + dx * dx + dy * dy; // prefer the smaller move on ties
            if cost < best.0 { best = (cost, dx, dy) }
        }}
        v[bj * N + bi] = Some((best.1 as f32, best.2 as f32));
    }}
    // Blocks without rain take the mean of the tracked ones (storms move together).
    let tracked: Vec<(f32, f32)> = v.iter().flatten().copied().collect();
    let mean = if tracked.is_empty() { (0.0, 0.0) } else {
        let n = tracked.len() as f32;
        (tracked.iter().map(|p| p.0).sum::<f32>() / n, tracked.iter().map(|p| p.1).sum::<f32>() / n)
    };
    Flow { v: v.into_iter().map(|p| p.unwrap_or(mean)).collect() }
}

/// Motion from `a` to `b`: b(p) ≈ a(p − v).  Tile-local: out-of-bounds pixels in `b`
/// read as zero, so edge blocks near a tile border get a biased vector.  For
/// border-consistent motion use [`flow_stitched`] with a [`Neighbourhood`].
pub fn flow(a: &Tile, b: &Tile) -> Flow {
    let lb = level(b);
    flow_with(a, |x, y| if x < 0 || y < 0 || x >= TILE as i32 || y >= TILE as i32 { 0 } else { lb[y as usize * TILE + x as usize] })
}

/// Like [`flow`] but `b` is a [`Neighbourhood`] so block matching looks across
/// tile borders.  Edge blocks get the same motion as their counterparts in the
/// adjacent tile.
pub fn flow_stitched(a: &Tile, b_hood: &Neighbourhood) -> Flow {
    let ll = b_hood.left.map(level);
    let lr = b_hood.right.map(level);
    let lu = b_hood.up.map(level);
    let ld = b_hood.down.map(level);
    let lb_c = level(b_hood.centre);
    flow_with(a, |x: i32, y: i32| -> i32 {
        // Inside the centre tile → direct lookup.
        if x >= 0 && x < TILE as i32 && y >= 0 && y < TILE as i32 {
            return lb_c[y as usize * TILE + x as usize];
        }
        // Outside: route to the correct neighbour.  Pixels that fall into a
        // corner region (both x and y out of bounds) are not recoverable without
        // diagonal neighbours; return 0, matching today's isolated behaviour.
        if x < 0 && y >= 0 && y < TILE as i32 {
            if let Some(ref l) = ll {
                let nx = (x + TILE as i32) as usize;
                return l[y as usize * TILE + nx];
            }
        } else if x >= TILE as i32 && y >= 0 && y < TILE as i32 {
            if let Some(ref r) = lr {
                let nx = (x - TILE as i32) as usize;
                return r[y as usize * TILE + nx];
            }
        } else if y < 0 && x >= 0 && x < TILE as i32 {
            if let Some(ref u) = lu {
                let ny = (y + TILE as i32) as usize;
                return u[ny * TILE + x as usize];
            }
        } else if y >= TILE as i32 && x >= 0 && x < TILE as i32 {
            if let Some(ref d) = ld {
                let ny = (y - TILE as i32) as usize;
                return d[ny * TILE + x as usize];
            }
        }
        0
    })
}

fn sample(x: f32, y: f32) -> usize {
    let xi = (x.round() as i32).clamp(0, TILE as i32 - 1) as usize;
    let yi = (y.round() as i32).clamp(0, TILE as i32 - 1) as usize;
    yi * TILE + xi
}

/// Move `t` along `flow` by `k` steps.
pub fn advect(t: &Tile, flow: &Flow, k: f32) -> Tile {
    let mut out = Tile::empty(t.z, t.x, t.y);
    for j in 0..TILE { for i in 0..TILE {
        let (x, y) = (i as f32, j as f32);
        let (vx, vy) = flow.at(x, y);
        let s = sample(x - vx * k, y - vy * k);
        out.px[j * TILE + i] = t.px[s];
        out.snow[j * TILE + i] = t.snow[s];
    }}
    out
}

/// The frame `f` (0..1) of the way from `a` to `b`: both slide to the in-between
/// position, then blend.
pub fn interpolate(a: &Tile, b: &Tile, flow: &Flow, f: f32) -> Tile {
    let wa = advect(a, flow, f);
    let wb = advect(b, flow, -(1.0 - f));
    blend::mix(&wa, &wb, f)
}

pub use blend::mix;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode, NO_DATA};

    fn blob(cx: usize, cy: usize) -> Tile {
        let mut t = Tile::empty(5, 0, 0);
        for p in t.px.iter_mut() { *p = encode(-32.5) }
        for j in 0..TILE { for i in 0..TILE {
            let d = ((i as f32 - cx as f32).powi(2) + (j as f32 - cy as f32).powi(2)).sqrt();
            if d < 20.0 { t.px[j * TILE + i] = encode(45.0 - d) }
        }}
        t
    }
    fn centre(t: &Tile) -> (f32, f32) {
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
        for j in 0..TILE { for i in 0..TILE { if dbz(t.px[j * TILE + i]).is_some_and(|d| d > 20.0) { sx += i as f32; sy += j as f32; n += 1.0 } } }
        (sx / n, sy / n)
    }

    #[test]
    fn tracks_a_moving_storm() {
        let (a, b) = (blob(100, 120), blob(108, 115));
        let f = flow(&a, &b);
        let (vx, vy) = f.at(100.0, 120.0);
        assert!((vx - 8.0).abs() <= 1.0 && (vy + 5.0).abs() <= 1.0, "{vx},{vy}");
    }

    #[test]
    fn halfway_frame_is_halfway() {
        let (a, b) = (blob(100, 120), blob(110, 120));
        let mid = interpolate(&a, &b, &flow(&a, &b), 0.5);
        let (cx, cy) = centre(&mid);
        assert!((cx - 105.0).abs() < 1.5 && (cy - 120.0).abs() < 1.5, "{cx},{cy}");
        // A cross-fade would leave two half-strength blobs; the morph keeps one at full strength.
        assert!(mid.px.iter().filter_map(|c| dbz(*c)).any(|d| d > 43.0));
    }

    #[test]
    fn extrapolates_forward() {
        let (a, b) = (blob(100, 120), blob(106, 120));
        let ext = advect(&b, &flow(&a, &b), 2.0);
        let (cx, _) = centre(&ext);
        assert!((cx - 118.0).abs() < 1.5, "{cx}");
    }

    #[test]
    fn no_rain_no_motion() { assert_eq!(flow(&Tile::empty(1, 0, 0), &Tile::empty(1, 0, 0)), Flow::zero()) }

    #[test]
    fn missing_data_yields() {
        let a = blob(50, 50);
        let mut b = blob(50, 50);
        b.px[0] = NO_DATA;
        assert_ne!(mix(&a, &b, 0.5).px[0], NO_DATA);
    }

    fn straddle_blob(tile_x: u32, tile_y: u32, gcx: f32, gcy: f32, r: f32, peak: f32) -> Tile {
        let mut t = Tile::empty(5, tile_x, tile_y);
        for p in t.px.iter_mut() { *p = encode(-32.5) }
        for j in 0..TILE { for i in 0..TILE {
            let gx = tile_x as f32 * TILE as f32 + i as f32;
            let gy = tile_y as f32 * TILE as f32 + j as f32;
            let d = ((gx - gcx).powi(2) + (gy - gcy).powi(2)).sqrt();
            if d < r { t.px[j * TILE + i] = encode(peak - d) }
        }}
        t
    }

    /// Regression: isolated `flow()` gives DIFFERENT vectors on opposite sides of a
    /// tile border even though both sides describe the same physical motion (a blob
    /// straddling the border).  This test asserts the vectors should be equal — and
    /// FAILS because out-of-tile pixels read as zero, biasing each side's match.
    /// Expected failure: [`flow`] clips out-of-tile pixels to zero, so the same
    /// physical motion gives different vectors on opposite sides of a tile border.
    #[test]
    #[should_panic(expected = "same physical motion should give same vector")]
    fn border_blob_flow_is_inconsistent_without_neighbours() {
        // A large blob (radius 36) centred at global (248, 128), straddling the
        // x=256 border.  Frame B shifts right+up → true motion (+4, -5).
        let a_l = straddle_blob(0, 0, 248.0, 128.0, 36.0, 48.0);
        let a_r = straddle_blob(1, 0, 248.0, 128.0, 36.0, 48.0);
        let b_l = straddle_blob(0, 0, 252.0, 123.0, 36.0, 48.0);
        let b_r = straddle_blob(1, 0, 252.0, 123.0, 36.0, 48.0);

        let f_l = flow(&a_l, &b_l);
        let v_l = f_l.at(240.0, 128.0);
        let f_r = flow(&a_r, &b_r);
        let v_r = f_r.at(0.0, 128.0);

        // Same physical motion → vectors should be equal.  Isolated flow clips
        // the far side to zero, so they diverge.
        assert_eq!(v_l, v_r,
            "same physical motion should give same vector; got l=({vlx:.1},{vly:.1}) r=({vrx:.1},{vry:.1})",
            vlx=v_l.0, vly=v_l.1, vrx=v_r.0, vry=v_r.1);
    }

    /// `flow_stitched` with a neighbour tile gives consistent motion across the
    /// border, matching the true motion (4, -5) within tolerance.
    #[test]
    fn border_blob_flow_is_consistent_with_neighbours() {
        let a_l = straddle_blob(0, 0, 248.0, 128.0, 20.0, 45.0);
        let a_r = straddle_blob(1, 0, 248.0, 128.0, 20.0, 45.0);
        let b_l = straddle_blob(0, 0, 252.0, 123.0, 20.0, 45.0);
        let b_r = straddle_blob(1, 0, 252.0, 123.0, 20.0, 45.0);

        // Left tile with right neighbour → border block sees the full blob.
        let hood_l = Neighbourhood::new(&b_l).with_right(&b_r);
        let f_l = flow_stitched(&a_l, &hood_l);
        let v_l = f_l.at(240.0, 128.0);
        assert!((v_l.0 - 4.0).abs() <= 1.0 && (v_l.1 + 5.0).abs() <= 1.0,
            "stitched left border block: expected ~(4, -5), got ({:.1},{:.1})", v_l.0, v_l.1);

        // Right tile with left neighbour → same result.
        let hood_r = Neighbourhood::new(&b_r).with_left(&b_l);
        let f_r = flow_stitched(&a_r, &hood_r);
        let v_r = f_r.at(0.0, 128.0);
        assert!((v_r.0 - 4.0).abs() <= 1.0 && (v_r.1 + 5.0).abs() <= 1.0,
            "stitched right border block: expected ~(4, -5), got ({:.1},{:.1})", v_r.0, v_r.1);
    }
}
