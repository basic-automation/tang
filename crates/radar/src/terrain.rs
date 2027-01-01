//! Hillshade under the map, from the open Terrain Tiles elevation data on AWS
//! (Mapzen "terrarium" PNGs: elevation = R·256 + G + B/256 − 32768 m; free, no key;
//! sources credited at github.com/tilezen/joerd). Shaded by Tang in the look's own
//! ink colour, so terrain follows the theme. Online only.

use crate::http::Fetch;
use crate::TILE;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const URL: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";
/// Deeper views reuse this zoom's tiles (≈ 38 m/px at 12: plenty for a backdrop).
const MAX_Z: u8 = 12;
const CACHE_CAP: usize = 256;

pub const ATTRIBUTION: &str = "Terrain Tiles (Mapzen / AWS)";

/// How steep the sheet is where the ground is `dz` m below a contour (negative:
/// above it) and climbs `l` m per px: a raised card's slope (10 px of foot,
/// steepest at the rim, turning over a small shoulder).
fn wall(dz: f32, l: f32) -> f32 {
    const FOOT: f32 = 11.0;
    const SHOULDER: f32 = 2.8;
    let d = dz / l;
    if d >= FOOT || d <= -SHOULDER { return 0.0 }
    let t = ((d + SHOULDER) / (2.0 * SHOULDER)).clamp(0.0, 1.0);
    (1.0 - d.max(0.0) / FOOT).powf(1.4) * t * t * (3.0 - 2.0 * t)
}

/// Metres between contours: about seven across the view's ground, a round number.
fn contour_step(g: &[f32]) -> f32 {
    let mut v: Vec<f32> = g.iter().step_by(97).copied().collect();
    v.sort_by(f32::total_cmp);
    if v.is_empty() { return 10.0 }
    let want = ((v[v.len() * 97 / 100] - v[v.len() * 3 / 100]) / 7.0).max(5.0);
    let p = 10f32.powf(want.log10().floor());
    [1.0, 2.0, 3.0, 5.0, 10.0].into_iter().map(|k| k * p).find(|s| *s >= want * 0.99).unwrap_or(want)
}

/// One box blur of radius `r`, both ways (three of them are nearly a Gaussian).
fn blur(g: &mut [f32], w: usize, h: usize, r: usize) {
    let n = (2 * r + 1) as f64;
    let mut line = vec![0.0f32; w.max(h)];
    let mut run = |g: &mut [f32], start: usize, step: usize, len: usize| {
        for i in 0..len { line[i] = g[start + i * step] }
        let at = |i: isize| line[i.clamp(0, len as isize - 1) as usize] as f64;
        let mut sum: f64 = (-(r as isize)..=r as isize).map(at).sum();
        for i in 0..len {
            g[start + i * step] = (sum / n) as f32;
            sum += at((i + r + 1) as isize) - at(i as isize - r as isize);
        }
    };
    for y in 0..h { run(g, y * w, 1, w) }
    for x in 0..w { run(g, x, w, h) }
}

#[derive(Default)]
pub struct Terrain { cache: Mutex<HashMap<(u8, u32, u32), Arc<Vec<f32>>>> }

impl Terrain {
    pub fn new() -> Self { Self::default() }

    /// Elevations (m) of tile z/x/y, 256×256. Blocking; None when offline.
    fn tile(&self, f: &dyn Fetch, z: u8, x: u32, y: u32) -> Option<Arc<Vec<f32>>> {
        if let Some(t) = self.cache.lock().unwrap().get(&(z, x, y)) { return Some(t.clone()) }
        let url = URL.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
        let rgba = crate::decode::rgba(&f.get(&url, &[]).ok()?).ok()?;
        let e: Vec<f32> = rgba.chunks_exact(4).map(|p| p[0] as f32 * 256.0 + p[1] as f32 + p[2] as f32 / 256.0 - 32768.0).collect();
        let t = Arc::new(e);
        let mut c = self.cache.lock().unwrap();
        if c.len() >= CACHE_CAP { c.clear() }
        c.insert((z, x, y), t.clone());
        Some(t)
    }

    /// Elevations (m) under a `w`×`h` view grown by `m` px all round, one per view
    /// px, the sea flat at 0. None when offline.
    fn heights(&self, f: &dyn Fetch, z: u8, ox: f64, oy: f64, w: usize, h: usize, m: usize) -> Option<Vec<f32>> {
        let tz = z.min(MAX_Z);
        let k = (1u64 << (z - tz)) as f64;
        let n = 1i64 << tz;
        let t = TILE as i64;
        let (ox, oy, w, h) = (ox - m as f64, oy - m as f64, w + 2 * m, h + 2 * m);
        let at = |v: f64| (v + 0.5) / k - 0.5;
        let (tx0, tx1) = ((at(ox).floor() as i64).div_euclid(t), ((at(ox + w as f64)).floor() as i64 + 1).div_euclid(t));
        let (ty0, ty1) = ((at(oy).floor() as i64).div_euclid(t).clamp(0, n - 1), ((at(oy + h as f64)).floor() as i64 + 1).div_euclid(t).clamp(0, n - 1));
        let want: Vec<(i64, i64)> = (ty0..=ty1).flat_map(|y| (tx0..=tx1).map(move |x| (x, y))).collect();
        let got = crate::par_map(&want, |&(x, y)| self.tile(f, tz, x.rem_euclid(n) as u32, y as u32));
        if got.iter().all(Option::is_none) { return None }
        let cols = (tx1 - tx0 + 1) as usize;
        let e = |x: i64, y: i64| -> f32 {
            let y = y.clamp(ty0 * t, (ty1 + 1) * t - 1);
            let i = (y.div_euclid(t) - ty0) as usize * cols + (x.div_euclid(t) - tx0) as usize;
            got.get(i).and_then(Option::as_ref).map_or(0.0, |g| g[(y.rem_euclid(t) * t + x.rem_euclid(t)) as usize].max(0.0))
        };
        let mut out = vec![0.0f32; w * h];
        for vy in 0..h {
            let sy = at(oy + vy as f64);
            let (y0, fy) = (sy.floor() as i64, (sy - sy.floor()) as f32);
            for vx in 0..w {
                let sx = at(ox + vx as f64);
                let (x0, fx) = (sx.floor() as i64, (sx - sx.floor()) as f32);
                out[vy * w + vx] = (e(x0, y0) * (1.0 - fx) + e(x0 + 1, y0) * fx) * (1.0 - fy) + (e(x0, y0 + 1) * (1.0 - fx) + e(x0 + 1, y0 + 1) * fx) * fy;
            }
        }
        Some(out)
    }

    /// The terrain as a topographic relief in paper: each contour is a step the
    /// sheet is pushed up by, with the same foot and shoulder as a raised card,
    /// whatever the ground's own slope. Per view px, two signed bytes: the uphill
    /// direction times how steep the sheet is there (right, down; ±127 = 1).
    pub fn relief(&self, f: &dyn Fetch, z: u8, ox: f64, oy: f64, w: usize, h: usize) -> Option<Vec<u8>> {
        let k = (1u64 << (z - z.min(MAX_Z))) as f32;
        // Soft, rounded contours: small bumps (and the data's own pixels) are smoothed out.
        let r = (5.0f32).max(k * 0.8).round() as usize;
        let m = r * 3 + 2;
        let mut g = self.heights(f, z, ox, oy, w, h, m)?;
        let (gw, gh) = (w + 2 * m, h + 2 * m);
        for _ in 0..3 { blur(&mut g, gw, gh, r) }
        let step = contour_step(&g);
        let mut out = vec![0u8; w * h * 2];
        for y in 0..h {
            for x in 0..w {
                let i = (y + m) * gw + x + m;
                let (dx, dy) = ((g[i + 1] - g[i - 1]) / 2.0, (g[i + gw] - g[i - gw]) / 2.0);
                let l = (dx * dx + dy * dy).sqrt();
                if l < 1e-6 { continue }
                let a = (wall((g[i] / step).ceil() * step - g[i], l) + wall((g[i] / step).floor() * step - g[i], l)).min(1.0);
                let o = (y * w + x) * 2;
                out[o] = (dx / l * a * 127.0).round() as i8 as u8;
                out[o + 1] = (dy / l * a * 127.0).round() as i8 as u8;
            }
        }
        Some(out)
    }

    /// Hillshade for a `w`×`h` view (top-left global px `ox`,`oy` at zoom `z`):
    /// light from the north-west; slopes facing away get `ink` at up to `max_a`
    /// alpha, flat ground and lit slopes stay clear. None when offline.
    pub fn render(&self, f: &dyn Fetch, z: u8, ox: f64, oy: f64, w: usize, h: usize, ink: [u8; 3], max_a: u8) -> Option<Vec<u8>> {
        let tz = z.min(MAX_Z);
        let k = (1u64 << (z - tz)) as f64; // view px per source px
        let n = 1i64 << tz;
        // Gather the source tiles under the view (+1 px margin for gradients).
        let (sx0, sy0) = ((ox / k).floor() as i64 - 1, (oy / k).floor() as i64 - 1);
        let (sx1, sy1) = (((ox + w as f64) / k).ceil() as i64 + 1, ((oy + h as f64) / k).ceil() as i64 + 1);
        let (gw, gh) = ((sx1 - sx0 + 1) as usize, (sy1 - sy0 + 1) as usize);
        let mut g = vec![f32::NAN; gw * gh];
        let mut any = false;
        let want: Vec<(i64, i64)> = ((sy0.div_euclid(TILE as i64)).max(0)..=(sy1.div_euclid(TILE as i64)).min(n - 1))
            .flat_map(|ty| (sx0.div_euclid(TILE as i64)..=sx1.div_euclid(TILE as i64)).map(move |tx| (tx, ty))).collect();
        let got = crate::par_map(&want, |&(tx, ty)| self.tile(f, tz, tx.rem_euclid(n) as u32, ty as u32));
        for (&(tx, ty), t) in want.iter().zip(got) {
            {
                let Some(t) = t else { continue };
                any = true;
                for j in 0..TILE as i64 {
                    let gy = ty * TILE as i64 + j - sy0;
                    if gy < 0 || gy >= gh as i64 { continue }
                    for i in 0..TILE as i64 {
                        let gx = tx * TILE as i64 + i - sx0;
                        if gx < 0 || gx >= gw as i64 { continue }
                        g[gy as usize * gw + gx as usize] = t[(j * TILE as i64 + i) as usize];
                    }
                }
            }
        }
        if !any { return None }
        // Metres per source pixel at this latitude.
        let lat = crate::tile_lat(tz, ((oy + h as f64 / 2.0) / k) / TILE as f64).to_radians();
        let mpp = (40_075_016.686 * lat.cos() / (TILE as f64 * n as f64)) as f32;
        // Exaggerate gentle terrain at low zoom so it reads at all.
        let exag = 1.0 + (11.0 - tz as f32).max(0.0) * 0.6;
        let (lx, ly, lz) = (-0.5f32, -0.5f32, 0.707f32); // NW, 45°
        let mut shade = vec![0u8; gw * gh];
        for y in 1..gh - 1 {
            for x in 1..gw - 1 {
                let e = |dx: i64, dy: i64| g[(y as i64 + dy) as usize * gw + (x as i64 + dx) as usize];
                let dzdx = (e(1, 0) - e(-1, 0)) / (2.0 * mpp) * exag;
                let dzdy = (e(0, 1) - e(0, -1)) / (2.0 * mpp) * exag;
                if !dzdx.is_finite() || !dzdy.is_finite() { continue }
                let l = (dzdx * dzdx + dzdy * dzdy + 1.0).sqrt();
                let lit = (-dzdx * lx - dzdy * ly + lz) / l; // 1 = facing the light
                // Flat ground (lit = lz) is clear; darker as slopes turn away.
                let d = ((lz - lit) / lz).clamp(0.0, 1.0);
                shade[y * gw + x] = (d * max_a as f32) as u8;
            }
        }
        // Sample (bilinear) into the view.
        let mut out = vec![0u8; w * h * 4];
        for vy in 0..h {
            let sy = (oy + vy as f64 + 0.5) / k - 0.5 - sy0 as f64;
            let (y0, fy) = (sy.floor().clamp(0.0, gh as f64 - 2.0) as usize, (sy - sy.floor()) as f32);
            for vx in 0..w {
                let sx = (ox + vx as f64 + 0.5) / k - 0.5 - sx0 as f64;
                let (x0, fx) = (sx.floor().clamp(0.0, gw as f64 - 2.0) as usize, (sx - sx.floor()) as f32);
                let s = |x: usize, y: usize| shade[y * gw + x] as f32;
                let a = s(x0, y0) * (1.0 - fx) * (1.0 - fy) + s(x0 + 1, y0) * fx * (1.0 - fy) + s(x0, y0 + 1) * (1.0 - fx) * fy + s(x0 + 1, y0 + 1) * fx * fy;
                let i = (vy * w + vx) * 4;
                out[i..i + 4].copy_from_slice(&[ink[0], ink[1], ink[2], a as u8]);
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contours_are_round_and_walls_face_their_foot() {
        let g: Vec<f32> = (0..97 * 100).map(|i| i as f32 / 97.0 * 3.2).collect(); // 0..320 m
        assert_eq!(contour_step(&g), 50.0);
        assert_eq!(contour_step(&vec![5.0; 9700]), 5.0); // flat ground: never the data's noise
        // Steepest just below the contour, gone past the foot and over the shoulder.
        assert!(wall(3.0, 1.0) > wall(8.0, 1.0) && wall(8.0, 1.0) > 0.0);
        assert_eq!((wall(12.0, 1.0), wall(-3.0, 1.0)), (0.0, 0.0));
    }

    #[test]
    fn blur_keeps_the_mean() {
        let mut g = vec![0.0f32; 21 * 21];
        g[10 * 21 + 10] = 100.0;
        blur(&mut g, 21, 21, 2);
        assert!((g.iter().sum::<f32>() - 100.0).abs() < 0.01 && (g[10 * 21 + 10] - 4.0).abs() < 1e-3);
    }
}
