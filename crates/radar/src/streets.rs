//! Roads under the radar, from OpenFreeMap (OpenStreetMap data in the OpenMapTiles
//! schema; free, no key: openfreemap.org). Tiles are vector (Mapbox Vector Tile), so
//! Tang draws the roads itself in theme colours like the rest of the map. Online
//! only: with no network the map simply has no roads.
//!
//! Only the `transportation` layer is read. Low zooms carry motorways and trunk
//! roads; city streets arrive from zoom 10–11.

use crate::http::Fetch;
use crate::TILE;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const TILEJSON: &str = "https://tiles.openfreemap.org/planet";
/// OpenFreeMap's deepest zoom; deeper views reuse these tiles.
const MAX_Z: u8 = 14;
const CACHE_CAP: usize = 768;

pub const ATTRIBUTION: &str = "OpenFreeMap © OpenMapTiles © OpenStreetMap contributors";

/// Road importance, biggest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class { Motorway, Trunk, Primary, Secondary, Tertiary, Minor }

impl Class {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "motorway" => Self::Motorway,
            "trunk" => Self::Trunk,
            "primary" => Self::Primary,
            "secondary" => Self::Secondary,
            "tertiary" => Self::Tertiary,
            "minor" => Self::Minor,
            _ => return None, // service, track, path, rail, ferry…: not drawn
        })
    }
}

/// One road: tile-local points scaled to 0..1 of the tile.
#[derive(Clone, Debug)]
pub struct Road { pub class: Class, pub pts: Vec<(f32, f32)> }

/// What Tang draws from one vector tile: roads, water areas (rings, even-odd) and
/// rivers/streams (lines; `true` = river, wider).
#[derive(Clone, Debug, Default)]
pub struct TileData { pub roads: Vec<Road>, pub water: Vec<Vec<Vec<(f32, f32)>>>, pub rivers: Vec<(bool, Vec<(f32, f32)>)> }

pub struct Streets {
    url: Mutex<Option<String>>,
    cache: Mutex<HashMap<(u8, u32, u32), Option<Arc<TileData>>>>,
}

impl Default for Streets { fn default() -> Self { Self::new() } }

impl Streets {
    pub fn new() -> Self { Self { url: Mutex::new(None), cache: Mutex::new(HashMap::new()) } }

    /// The current tile URL template (OpenFreeMap versions its planet builds).
    fn template(&self, f: &dyn Fetch) -> Option<String> {
        if let Some(u) = self.url.lock().unwrap().clone() { return Some(u) }
        let b = f.get(TILEJSON, &[]).ok()?;
        let v: serde_json::Value = serde_json::from_slice(&b).ok()?;
        let u = v["tiles"][0].as_str()?.to_string();
        *self.url.lock().unwrap() = Some(u.clone());
        Some(u)
    }

    /// Roads of tile z/x/y (z ≤ 14). Blocking; None when offline.
    pub fn tile(&self, f: &dyn Fetch, z: u8, x: u32, y: u32) -> Option<Arc<TileData>> {
        if let Some(t) = self.cache.lock().unwrap().get(&(z, x, y)) { return t.clone() }
        let t = self.template(f).and_then(|u| {
            let url = u.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
            f.get(&url, &[]).ok()
        }).map(|b| Arc::new(decode_all(&b)));
        let mut c = self.cache.lock().unwrap();
        if c.len() >= CACHE_CAP { c.clear() }
        // A failed fetch is not cached: it's retried on the next draw.
        if t.is_some() { c.insert((z, x, y), t.clone()); }
        t
    }

    /// Draw the roads touching a `w`×`h` view (top-left at global px `ox`,`oy`, zoom
    /// `z`) into `c` (RGBA, straight alpha; keeps the stronger alpha per pixel).
    pub fn render(&self, f: &dyn Fetch, z: u8, ox: f64, oy: f64, w: usize, h: usize, st: &Style, c: &mut [u8]) -> bool {
        let tz = z.min(MAX_Z);
        let scale = (1u64 << (z - tz)) as f64 * TILE as f64; // view px per source tile
        let n = 1i64 << tz;
        let (tx0, ty0) = ((ox / scale).floor() as i64, (oy / scale).floor() as i64);
        let (tx1, ty1) = (((ox + w as f64) / scale).floor() as i64, ((oy + h as f64) / scale).floor() as i64);
        let mut any = false;
        let want: Vec<(i64, i64)> = (ty0.max(0)..=ty1.min(n - 1)).flat_map(|ty| (tx0..=tx1).map(move |tx| (tx, ty))).collect();
        let tiles: Vec<_> = crate::par_map(&want, |&(tx, ty)| self.tile(f, tz, tx.rem_euclid(n) as u32, ty as u32).map(|r| (tx, ty, r)))
            .into_iter().flatten().collect();
        any |= !tiles.is_empty();
        // Water first (fill, then rivers), roads over it.
        if let Some(wc) = st.water {
            let mut layer = vec![0u8; w * h * 4];
            for (tx, ty, d) in &tiles {
                let (bx, by) = (*tx as f64 * scale - ox, *ty as f64 * scale - oy);
                for poly in &d.water {
                    let rings: Vec<Vec<(f64, f64)>> = poly.iter().map(|r| r.iter().map(|p| (bx + p.0 as f64 * scale, by + p.1 as f64 * scale)).collect()).collect();
                    fill(&mut layer, w, h, &rings, wc);
                }
                for (river, l) in &d.rivers {
                    if !river && z < 10 { continue }
                    for s in l.windows(2) {
                        let a = (bx + s[0].0 as f64 * scale, by + s[0].1 as f64 * scale);
                        let b = (bx + s[1].0 as f64 * scale, by + s[1].1 as f64 * scale);
                        crate::basemap::seg(&mut layer, w, h, a, b, wc, if *river { 1.4 } else { 0.8 });
                    }
                }
            }
            crate::basemap::over(c, &layer);
        }
        let mut layer = vec![0u8; w * h * 4];
        let c_roads = &mut layer;
        // Smallest roads first so bigger ones draw over them.
        for class in [Class::Minor, Class::Tertiary, Class::Secondary, Class::Primary, Class::Trunk, Class::Motorway] {
            let Some((col, width)) = st.of(class, z) else { continue };
            for (tx, ty, roads) in &tiles {
                let (bx, by) = (*tx as f64 * scale - ox, *ty as f64 * scale - oy);
                for r in roads.roads.iter().filter(|r| r.class == class) {
                    for s in r.pts.windows(2) {
                        let a = (bx + s[0].0 as f64 * scale, by + s[0].1 as f64 * scale);
                        let b = (bx + s[1].0 as f64 * scale, by + s[1].1 as f64 * scale);
                        crate::basemap::seg(c_roads, w, h, a, b, col, width);
                    }
                }
            }
        }
        crate::basemap::over(c, &layer);
        any
    }
}

/// Road colours from the look's text colour; which classes show at which zoom.
pub struct Style { pub ink: [u8; 3], /// lakes, sea and rivers (None: not drawn)
    pub water: Option<[u8; 4]> }

impl Style {
    fn of(&self, c: Class, z: u8) -> Option<([u8; 4], f32)> {
        let a = |al: u8| [self.ink[0], self.ink[1], self.ink[2], al];
        let (min_z, al, w) = match c {
            Class::Motorway => (5, 90, 1.8),
            Class::Trunk => (6, 75, 1.5),
            Class::Primary => (8, 60, 1.3),
            Class::Secondary => (9, 50, 1.1),
            Class::Tertiary => (10, 42, 0.9),
            Class::Minor => (11, 34, 0.7),
        };
        (z >= min_z).then(|| (a(al), w))
    }
}

/// Even-odd scanline fill of `rings` (view px) into `c`, 4× vertical supersampling
/// for soft edges.
fn fill(c: &mut [u8], w: usize, h: usize, rings: &[Vec<(f64, f64)>], col: [u8; 4]) {
    let (mut y0, mut y1) = (f64::MAX, f64::MIN);
    for r in rings { for p in r { y0 = y0.min(p.1); y1 = y1.max(p.1) } }
    let (ya, yb) = (y0.floor().max(0.0) as usize, (y1.ceil().max(0.0) as usize).min(h));
    const SS: usize = 4;
    let mut cov = vec![0f32; w];
    let mut xs: Vec<f64> = vec![];
    for y in ya..yb {
        cov.iter_mut().for_each(|v| *v = 0.0);
        for k in 0..SS {
            let sy = y as f64 + (k as f64 + 0.5) / SS as f64;
            xs.clear();
            for r in rings {
                for (a, b) in r.iter().zip(r.iter().cycle().skip(1)).take(r.len()) {
                    if (a.1 <= sy) != (b.1 <= sy) { xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0)) }
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for pair in xs.chunks_exact(2) {
                let (xa, xb) = (pair[0].max(0.0), pair[1].min(w as f64));
                if xa >= xb { continue }
                let (ia, ib) = (xa.floor() as usize, (xb.ceil() as usize).min(w));
                for x in ia..ib {
                    let lo = xa.max(x as f64);
                    let hi = xb.min(x as f64 + 1.0);
                    if hi > lo { cov[x] += ((hi - lo) / SS as f64) as f32 }
                }
            }
        }
        for (x, v) in cov.iter().enumerate() {
            if *v <= 0.0 { continue }
            let al = (col[3] as f32 * v.min(1.0)) as u8;
            let i = (y * w + x) * 4;
            if al > c[i + 3] { c[i..i + 4].copy_from_slice(&[col[0], col[1], col[2], al]) }
        }
    }
}

// ── Mapbox Vector Tile (protobuf), just enough for one layer ─────────────────

struct Pb<'a> { b: &'a [u8], i: usize }

impl<'a> Pb<'a> {
    fn new(b: &'a [u8]) -> Self { Self { b, i: 0 } }
    fn varint(&mut self) -> Option<u64> {
        let (mut v, mut s) = (0u64, 0);
        loop {
            let byte = *self.b.get(self.i)?;
            self.i += 1;
            v |= ((byte & 0x7f) as u64) << s;
            if byte & 0x80 == 0 { return Some(v) }
            s += 7;
            if s > 63 { return None }
        }
    }
    /// (field, wire type, payload for length-delimited)
    fn next(&mut self) -> Option<(u64, u64, &'a [u8], u64)> {
        if self.i >= self.b.len() { return None }
        let key = self.varint()?;
        let (field, wt) = (key >> 3, key & 7);
        match wt {
            0 => { let v = self.varint()?; Some((field, wt, &[], v)) }
            1 => { self.i += 8; Some((field, wt, &[], 0)) }
            2 => {
                let n = self.varint()? as usize;
                let s = self.b.get(self.i..self.i + n)?;
                self.i += n;
                Some((field, wt, s, 0))
            }
            5 => { self.i += 4; Some((field, wt, &[], 0)) }
            _ => None,
        }
    }
}

fn packed(b: &[u8]) -> Vec<u32> {
    let mut p = Pb::new(b);
    let mut v = vec![];
    while let Some(x) = p.varint() { v.push(x as u32) }
    v
}

fn string_value(b: &[u8]) -> Option<String> {
    let mut p = Pb::new(b);
    while let Some((f, _, s, _)) = p.next() { if f == 1 { return Some(String::from_utf8_lossy(s).into_owned()) } }
    None
}

/// The roads in an MVT tile's `transportation` layer.
pub fn decode(tile: &[u8]) -> Vec<Road> { decode_all(tile).roads }

/// Raw geometry: (command-decoded parts, each a point list in 0..1 tile units).
fn parts(geom: &[u32], extent: f32) -> Vec<Vec<(f32, f32)>> {
    let (mut i, mut x, mut y) = (0usize, 0i32, 0i32);
    let (mut out, mut cur): (Vec<Vec<(f32, f32)>>, Vec<(f32, f32)>) = (vec![], vec![]);
    let zz = |v: u32| ((v >> 1) as i32) ^ -((v & 1) as i32);
    while i < geom.len() {
        let (cmd, count) = (geom[i] & 7, geom[i] >> 3);
        i += 1;
        if cmd == 7 { if cur.len() > 1 { out.push(std::mem::take(&mut cur)) } continue }
        for _ in 0..count {
            let (Some(dx), Some(dy)) = (geom.get(i), geom.get(i + 1)) else { break };
            i += 2;
            x += zz(*dx);
            y += zz(*dy);
            if cmd == 1 && cur.len() > 1 { out.push(std::mem::take(&mut cur)) }
            if cmd == 1 { cur.clear() }
            cur.push((x as f32 / extent, y as f32 / extent));
        }
    }
    if cur.len() > 1 { out.push(cur) }
    out
}

/// Signed area (shoelace); MVT outer rings are clockwise in tile coords (> 0 here).
fn area(r: &[(f32, f32)]) -> f32 { r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f32>() / 2.0 }

/// Roads, water and rivers from an MVT tile.
pub fn decode_all(tile: &[u8]) -> TileData {
    let mut data = TileData::default();
    let out = &mut data.roads;
    let mut t = Pb::new(tile);
    while let Some((f, _, layer, _)) = t.next() {
        if f != 3 { continue }
        let (mut name, mut keys, mut vals, mut feats, mut extent) = (String::new(), vec![], vec![], vec![], 4096.0f32);
        let mut l = Pb::new(layer);
        while let Some((f, _, s, v)) = l.next() {
            match f {
                1 => name = String::from_utf8_lossy(s).into_owned(),
                2 => feats.push(s),
                3 => keys.push(String::from_utf8_lossy(s).into_owned()),
                4 => vals.push(string_value(s)),
                5 => extent = v as f32,
                _ => {}
            }
        }
        if name != "transportation" && name != "water" && name != "waterway" { continue }
        let class_key = keys.iter().position(|k| k == "class");
        if name == "water" || name == "waterway" {
            for feat in feats {
                let (mut tags, mut geom, mut ty) = (vec![], vec![], 0);
                let mut p = Pb::new(feat);
                while let Some((f, _, s, v)) = p.next() { match f { 2 => tags = packed(s), 3 => ty = v, 4 => geom = packed(s), _ => {} } }
                let ps = parts(&geom, extent);
                if name == "water" && ty == 3 {
                    // Group rings into polygons: each outer ring starts one.
                    let mut poly: Vec<Vec<(f32, f32)>> = vec![];
                    for r in ps {
                        if area(&r) > 0.0 && !poly.is_empty() { data.water.push(std::mem::take(&mut poly)) }
                        poly.push(r);
                    }
                    if !poly.is_empty() { data.water.push(poly) }
                } else if name == "waterway" && ty == 2 {
                    let river = tags.chunks_exact(2).find(|kv| Some(kv[0] as usize) == class_key)
                        .and_then(|kv| vals.get(kv[1] as usize).cloned().flatten()).is_some_and(|c| c == "river");
                    data.rivers.extend(ps.into_iter().map(|l| (river, l)));
                }
            }
            continue;
        }
        for feat in feats {
            let (mut tags, mut geom, mut ty) = (vec![], vec![], 0);
            let mut p = Pb::new(feat);
            while let Some((f, _, s, v)) = p.next() {
                match f { 2 => tags = packed(s), 3 => ty = v, 4 => geom = packed(s), _ => {} }
            }
            if ty != 2 { continue } // lines only
            let class = tags.chunks_exact(2).find(|kv| Some(kv[0] as usize) == class_key)
                .and_then(|kv| vals.get(kv[1] as usize).cloned().flatten())
                .and_then(|s| Class::parse(&s));
            let Some(class) = class else { continue };
            // Geometry: MoveTo/LineTo commands with zigzag deltas.
            let (mut i, mut x, mut y) = (0usize, 0i32, 0i32);
            let mut cur: Vec<(f32, f32)> = vec![];
            let zz = |v: u32| ((v >> 1) as i32) ^ -((v & 1) as i32);
            while i < geom.len() {
                let (cmd, count) = (geom[i] & 7, geom[i] >> 3);
                i += 1;
                for _ in 0..count {
                    if cmd == 7 { break }
                    let (Some(dx), Some(dy)) = (geom.get(i), geom.get(i + 1)) else { break };
                    i += 2;
                    x += zz(*dx);
                    y += zz(*dy);
                    if cmd == 1 && cur.len() > 1 { out.push(Road { class, pts: std::mem::take(&mut cur) }) }
                    if cmd == 1 { cur.clear() }
                    cur.push((x as f32 / extent, y as f32 / extent));
                }
            }
            if cur.len() > 1 { out.push(Road { class, pts: cur }) }
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-built tile: one `transportation` layer, one motorway and one path.
    fn tile() -> Vec<u8> {
        fn key(f: u32, wt: u32) -> u8 { ((f << 3) | wt) as u8 }
        fn ld(f: u32, b: &[u8]) -> Vec<u8> { let mut v = vec![key(f, 2), b.len() as u8]; v.extend_from_slice(b); v }
        let val = |s: &str| ld(1, s.as_bytes());
        // MoveTo(1) (10,10), LineTo(1) (+20,+0)
        let geom = [9u8, 20, 20, 10, 40, 0];
        let feat = |v: u8| { let mut f = ld(2, &[0, v]); f.extend([key(3, 0), 2]); f.extend(ld(4, &geom)); f };
        let mut layer = ld(1, b"transportation");
        layer.extend(ld(2, &feat(0)));
        layer.extend(ld(2, &feat(1)));
        layer.extend(ld(3, b"class"));
        layer.extend(ld(4, &val("motorway")));
        layer.extend(ld(4, &val("path")));
        layer.extend([key(5, 0), 0x80, 0x20]); // extent 4096
        ld(3, &layer)
    }

    #[test]
    fn decodes_roads_by_class() {
        let r = decode(&tile());
        assert_eq!(r.len(), 1, "paths are skipped");
        assert_eq!(r[0].class, Class::Motorway);
        assert_eq!(r[0].pts, vec![(10.0 / 4096.0, 10.0 / 4096.0), (30.0 / 4096.0, 10.0 / 4096.0)]);
    }
}
