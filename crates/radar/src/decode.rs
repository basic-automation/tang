//! Provider colours → dBZ codes. Each palette is the provider's published one; a tile
//! pixel that matches no entry (rare: edge resampling) takes the nearest colour.

use crate::{encode, Code, Tile, NO_DATA, TILE};
use std::collections::HashMap;

/// What a fully transparent pixel means for a source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clear { Dry, NoData }

pub struct Palette { exact: HashMap<[u8; 3], (Code, bool)>, list: Vec<([u8; 3], (Code, bool))>, clear: Clear }

impl Palette {
    pub fn new(entries: impl IntoIterator<Item = ([u8; 3], f32)>, clear: Clear) -> Self {
        Self::with_snow(entries.into_iter().map(|(c, d)| (c, d, false)), clear)
    }

    pub fn with_snow(entries: impl IntoIterator<Item = ([u8; 3], f32, bool)>, clear: Clear) -> Self {
        let mut exact = HashMap::new();
        let mut list = vec![];
        for (c, d, snow) in entries {
            let code = (encode(d), snow);
            exact.entry(c).or_insert(code); // a colour reused for several values keeps the lowest
            list.push((c, code));
        }
        Self { exact, list, clear }
    }

    pub fn code(&self, p: [u8; 4]) -> Code { self.lookup(p).0 }

    /// (code, snow)
    pub fn lookup(&self, p: [u8; 4]) -> (Code, bool) {
        if p[3] == 0 { return (match self.clear { Clear::Dry => encode(-32.5), Clear::NoData => NO_DATA }, false) }
        let c = [p[0], p[1], p[2]];
        if let Some(v) = self.exact.get(&c) { return *v }
        let d = |a: [u8; 3]| (0..3).map(|i| (a[i] as i32 - c[i] as i32).pow(2)).sum::<i32>();
        self.list.iter().min_by_key(|(a, _)| d(*a)).map_or((NO_DATA, false), |(_, v)| *v)
    }

    pub fn decode(&self, rgba: &[u8], z: u8, x: u32, y: u32) -> Tile {
        let mut t = Tile::empty(z, x, y);
        for (i, p) in rgba.chunks_exact(4).take(TILE * TILE).enumerate() {
            let (c, s) = self.lookup([p[0], p[1], p[2], p[3]]);
            t.px[i] = c;
            t.snow[i] = s as u8;
        }
        t
    }
}

/// IEM n0q (and IEM's HRRR REFD tiles, which use the same ramp): index i ↔ i/2 − 32.5 dBZ.
pub fn iem_n0q() -> Palette {
    let raw = include_bytes!("../data/iem_n0q.rgb");
    Palette::new(raw.chunks_exact(3).enumerate().map(|(i, c)| ([c[0], c[1], c[2]], i as f32 * 0.5 - 32.5)), Clear::Dry)
}

/// RainViewer "Universal Blue" (scheme 2), from its published colour table: rows 0–127
/// are rain −32..95 dBZ, rows 128–255 the same values as snow.
pub fn rainviewer_universal_blue() -> Palette {
    let raw = include_bytes!("../data/rainviewer_ub.rgba");
    Palette::with_snow(raw.chunks_exact(4).enumerate().filter(|(_, c)| c[3] != 0).map(|(i, c)| ([c[0], c[1], c[2]], (i % 128) as f32 - 32.0, i >= 128)), Clear::Dry)
}

/// Rainbow `color=dbz_u8`: `dbz = (R & 127) − 32`, bit 7 = snow, transparent = no coverage.
pub fn rainbow_dbz_u8(rgba: &[u8], z: u8, x: u32, y: u32) -> Tile {
    let mut t = Tile::empty(z, x, y);
    for (i, p) in rgba.chunks_exact(4).take(TILE * TILE).enumerate() {
        t.px[i] = if p[3] == 0 { NO_DATA } else { encode((p[0] & 127) as f32 - 32.0) };
        t.snow[i] = (p[3] != 0 && p[0] & 128 != 0) as u8;
    }
    t
}

/// Rain rate (mm/h) → reflectivity, Marshall–Palmer Z = 200 R^1.6.
pub fn mmh_to_dbz(r: f32) -> f32 { 10.0 * (200.0 * r.max(1e-3).powf(1.6)).log10() }

/// WeatherAPI ships its legend with every `radar.json` (`from_mm_h` + `#rrggbb`).
pub fn weatherapi_legend(legend: &[(f32, [u8; 3])]) -> Palette {
    Palette::new(legend.iter().map(|(r, c)| (*c, mmh_to_dbz(*r))), Clear::Dry)
}

pub fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() < 6 { return None }
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

/// PNG or WebP bytes → RGBA8, checked to be one 256 px tile.
pub fn rgba(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("image: {e}"))?.to_rgba8();
    if img.width() as usize != TILE || img.height() as usize != TILE { return Err(format!("tile is {}×{}", img.width(), img.height())) }
    Ok(img.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbz;

    #[test]
    fn n0q_palette_is_exact() {
        let p = iem_n0q();
        // Values read from the live palette (index 130 = 32.5 dBZ, 160 = 47.5).
        assert_eq!(dbz(p.code([9, 111, 12, 255])), Some(32.5));
        assert_eq!(dbz(p.code([255, 143, 0, 255])), Some(47.5));
        assert_eq!(dbz(p.code([0, 0, 0, 0])), Some(-32.5), "transparent = covered and dry");
    }

    #[test]
    fn universal_blue_rain_and_snow_share_the_scale() {
        let raw = include_bytes!("../data/rainviewer_ub.rgba");
        let p = rainviewer_universal_blue();
        let at = |i: usize| [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], 255];
        assert_eq!(dbz(p.code(at(32 + 30))), Some(30.0));
        assert_eq!(dbz(p.code(at(128 + 32 + 30))), Some(30.0), "snow row reads the same dBZ");
        assert!(p.lookup(at(128 + 32 + 30)).1 && !p.lookup(at(32 + 30)).1, "and is flagged snow");
    }

    #[test]
    fn near_colours_snap() {
        let p = iem_n0q();
        assert_eq!(dbz(p.code([10, 112, 12, 255])), Some(32.5));
    }

    #[test]
    fn rainbow_raw() {
        let mut px = vec![0u8; TILE * TILE * 4];
        px[..4].copy_from_slice(&[32 + 40, 0, 0, 255]); // 40 dBZ rain
        px[4..8].copy_from_slice(&[128 | (32 + 20), 0, 0, 255]); // 20 dBZ snow
        let t = rainbow_dbz_u8(&px, 0, 0, 0);
        assert_eq!((dbz(t.px[0]), dbz(t.px[1]), dbz(t.px[2])), (Some(40.0), Some(20.0), None));
        assert_eq!((t.snow[0], t.snow[1]), (0, 1));
    }

    #[test]
    fn marshall_palmer() {
        assert!((mmh_to_dbz(1.0) - 23.0).abs() < 0.1);
        assert!((mmh_to_dbz(32.0) - 47.1).abs() < 0.2);
    }
}
