//! Weather radar for the Radar page (ROADMAP Phase 16).
//!
//! Every source's tiles are decoded back to reflectivity (dBZ) through the source's
//! published palette, so tiles from different providers share one scale. That lets
//! Tang (1) merge sources pixel by pixel, best source first, with the others filling
//! gaps and standing in when one fails, and (2) draw the result in theme colours
//! instead of each provider's own colours.
//!
//! Sources (see `docs/weather-radar.md` for terms and limits):
//! - Iowa State (IEM) NEXRAD n0q mosaic: observed, US, 5 min, no key.
//! - Iowa State HRRR simulated reflectivity: forecast, US, 15 min out to 18 h, no key.
//! - RainViewer: observed, global, 10 min, max zoom 7, no key, non-commercial.
//! - Rainbow: observed + 2 h nowcast (4 h available; capped to spare the metered key), global, raw dBZ tiles, user's key.
//! - WeatherAPI: observed + 1 h nowcast, US/Europe, user's key (Pro+ plan).

pub mod basemap;
pub mod blend;
pub mod budget;
pub mod decode;
pub mod http;
pub mod merge;
pub mod motion;
pub mod ramp;
pub mod sources;
pub mod streets;
pub mod terrain;
pub mod time;

pub use merge::{Radar, Slot, Timeline};
pub use ramp::Ramp;

/// Tile edge in pixels. Every source used here serves 256 px Web Mercator XYZ tiles.
pub const TILE: usize = 256;

/// Per-pixel code. 0 = no coverage (the source says nothing here; a lower-priority
/// source may fill it). 1.. = covered, `dbz = code / 2 - 33` (0.5 dBZ steps, -32.5..94.5).
pub type Code = u8;
pub const NO_DATA: Code = 0;

pub fn encode(dbz: f32) -> Code { ((dbz + 33.0) * 2.0).round().clamp(1.0, 255.0) as u8 }
pub fn dbz(code: Code) -> Option<f32> { (code != NO_DATA).then(|| code as f32 / 2.0 - 33.0) }

/// One 256×256 tile of codes.
#[derive(Clone, PartialEq)]
/// `snow[i]` is 1 where the source marks the echo as snow (RainViewer, Rainbow).
pub struct Tile { pub z: u8, pub x: u32, pub y: u32, pub px: Vec<Code>, pub snow: Vec<u8> }

impl std::fmt::Debug for Tile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let covered = self.px.iter().filter(|c| **c != NO_DATA).count();
        write!(f, "Tile {}/{}/{} ({covered} px covered)", self.z, self.x, self.y)
    }
}

impl Tile {
    pub fn empty(z: u8, x: u32, y: u32) -> Self { Self { z, x, y, px: vec![NO_DATA; TILE * TILE], snow: vec![0; TILE * TILE] } }

    /// This tile's area at a deeper zoom `z`. Sources with a lower max zoom
    /// (RainViewer stops at 7, HRRR is a 3 km grid) are shown at any zoom this way:
    /// bilinear in dBZ between covered pixels, so deep zooms are smooth rather than
    /// blocky; next to a gap it falls back to the nearest pixel.
    pub fn zoom_into(&self, z: u8, x: u32, y: u32) -> Tile {
        let d = z.saturating_sub(self.z);
        let scale = (1u32 << d) as f32;
        let (ox, oy) = ((x - (self.x << d)) as f32 * TILE as f32 / scale, (y - (self.y << d)) as f32 * TILE as f32 / scale);
        let mut out = Tile::empty(z, x, y);
        let last = TILE as i32 - 1;
        for j in 0..TILE { for i in 0..TILE {
            // Source position of this pixel's centre.
            let (sx, sy) = (ox + (i as f32 + 0.5) / scale - 0.5, oy + (j as f32 + 0.5) / scale - 0.5);
            let (x0, y0) = (sx.floor() as i32, sy.floor() as i32);
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            let at = |xx: i32, yy: i32| (yy.clamp(0, last) as usize) * TILE + xx.clamp(0, last) as usize;
            let k = [at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1)];
            let near = k[(fx >= 0.5) as usize + 2 * (fy >= 0.5) as usize];
            let o = j * TILE + i;
            out.snow[o] = self.snow[near];
            let c = k.map(|q| self.px[q]);
            out.px[o] = if d == 0 || c.contains(&NO_DATA) { self.px[near] } else {
                let w = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
                (c.iter().zip(w).map(|(c, w)| *c as f32 * w).sum::<f32>()).round().clamp(1.0, 255.0) as u8
            };
        }}
        out
    }

    /// Blank out every pixel outside a lon/lat box (sources whose transparent pixels
    /// mean "no echo" only inside their network, like the US-only IEM mosaic).
    pub fn clip(&mut self, b: &BBox) {
        for j in 0..TILE {
            let lat = tile_lat(self.z, self.y as f64 + (j as f64 + 0.5) / TILE as f64);
            for i in 0..TILE {
                let lon = tile_lon(self.z, self.x as f64 + (i as f64 + 0.5) / TILE as f64);
                if !b.contains(lon, lat) { self.px[j * TILE + i] = NO_DATA }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox { pub west: f64, pub south: f64, pub east: f64, pub north: f64 }
impl BBox {
    pub fn contains(&self, lon: f64, lat: f64) -> bool { lon >= self.west && lon <= self.east && lat >= self.south && lat <= self.north }
    /// Does any part of tile z/x/y fall inside?
    pub fn touches(&self, z: u8, x: u32, y: u32) -> bool {
        let (w, e) = (tile_lon(z, x as f64), tile_lon(z, x as f64 + 1.0));
        let (n, s) = (tile_lat(z, y as f64), tile_lat(z, y as f64 + 1.0));
        w <= self.east && e >= self.west && s <= self.north && n >= self.south
    }
}

/// Contiguous US + a margin: the IEM n0q mosaic and HRRR domain.
pub const CONUS: BBox = BBox { west: -126.0, south: 23.0, east: -65.0, north: 51.0 };

pub fn tile_lon(z: u8, x: f64) -> f64 { x / (1u64 << z) as f64 * 360.0 - 180.0 }
pub fn tile_lat(z: u8, y: f64) -> f64 {
    let n = std::f64::consts::PI * (1.0 - 2.0 * y / (1u64 << z) as f64);
    n.sinh().atan().to_degrees()
}
/// The XYZ tile holding lon/lat at zoom z.
pub fn tile_of(z: u8, lon: f64, lat: f64) -> (u32, u32) {
    let n = (1u64 << z) as f64;
    let x = ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0);
    let r = lat.to_radians();
    let y = ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n).floor().clamp(0.0, n - 1.0);
    (x as u32, y as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_round_trips_half_dbz() {
        for d in [-32.5f32, -10.0, 0.0, 17.5, 47.5, 94.5] { assert_eq!(dbz(encode(d)), Some(d)) }
        assert_eq!(dbz(NO_DATA), None);
        assert_ne!(encode(-100.0), NO_DATA, "covered-but-dry never reads as no coverage");
    }

    #[test]
    fn zoom_into_picks_the_right_quarter() {
        let mut t = Tile::empty(3, 2, 5);
        t.px[0] = 50; // top-left pixel of the parent
        t.px[TILE * TILE - 1] = 90; // bottom-right
        let tl = t.zoom_into(4, 4, 10);
        assert_eq!(tl.px[0], 50);
        assert_eq!(tl.px[1], 50, "each parent pixel covers 2×2 children");
        let br = t.zoom_into(4, 5, 11);
        assert_eq!(br.px[TILE * TILE - 1], 90);
    }

    #[test]
    fn tile_maths_matches_osm() {
        // Des Moines at z5 is tile 7/11 (OSM slippy-map numbering).
        assert_eq!(tile_of(5, -93.6, 41.6), (7, 11));
        assert!(CONUS.touches(5, 7, 11));
        assert!(!CONUS.touches(5, 16, 10), "Europe is outside the US box");
    }

    #[test]
    fn clip_blanks_outside() {
        let mut t = Tile::empty(2, 0, 1);
        t.px.iter_mut().for_each(|p| *p = 80);
        t.clip(&CONUS);
        let kept = t.px.iter().filter(|p| **p != NO_DATA).count();
        assert!(kept > 0 && kept < TILE * TILE);
    }
}

/// Map `f` over `items` on up to 8 threads (tile fetches are network-bound; one after
/// another they took seconds per view). Order is kept.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    const THREADS: usize = 8;
    if items.len() <= 1 { return items.iter().map(&f).collect() }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<R>>> = items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..THREADS.min(items.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(it) = items.get(i) else { break };
                *out[i].lock().unwrap() = Some(f(it));
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().unwrap().unwrap()).collect()
}
