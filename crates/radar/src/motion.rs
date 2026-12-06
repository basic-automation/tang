//! Echo motion. Block matching between two frames gives a coarse motion field; with
//! it the loop morphs between frames (each echo slides from where it was to where it
//! is) and the last radar frame can be extrapolated forward for the hand-off into a
//! model forecast. Tile-local: motion near a tile's border falls back to the
//! neighbouring blocks' motion.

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

/// Motion from `a` to `b`: b(p) ≈ a(p − v).
pub fn flow(a: &Tile, b: &Tile) -> Flow {
    let (la, lb) = (level(a), level(b));
    let get = |l: &[i32], x: i32, y: i32| if x < 0 || y < 0 || x >= TILE as i32 || y >= TILE as i32 { 0 } else { l[y as usize * TILE + x as usize] };
    let mut v = vec![None; N * N];
    for bj in 0..N { for bi in 0..N {
        let (x0, y0) = ((bi * BLOCK) as i32, (bj * BLOCK) as i32);
        let echo: i32 = (0..BLOCK as i32).step_by(2).flat_map(|j| (0..BLOCK as i32).step_by(2).map(move |i| (i, j))).map(|(i, j)| get(&la, x0 + i, y0 + j)).sum();
        if echo < 40 { continue } // too little rain to track
        let mut best = (i32::MAX, 0, 0);
        for dy in -RADIUS..=RADIUS { for dx in -RADIUS..=RADIUS {
            let mut sad = 0;
            for j in (0..BLOCK as i32).step_by(2) { for i in (0..BLOCK as i32).step_by(2) {
                sad += (get(&la, x0 + i, y0 + j) - get(&lb, x0 + i + dx, y0 + j + dy)).abs();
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
}
