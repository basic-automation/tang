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
