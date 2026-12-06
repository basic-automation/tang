//! The map under the radar, drawn by Tang in theme colours: coastlines, lakes, country
//! and state/province borders from Natural Earth 1:50m (public domain,
//! naturalearthdata.com), bundled in `data/natural_earth_50m.bin`. No map service,
//! no key, works offline. In the US it adds county lines and city limits from the
//! Census Bureau's cartographic boundary files (`data/us_admin.bin`), and place
//! labels come from Natural Earth's populated places plus Census places
//! (`data/places.bin`; both built by `tools/make_admin.py`).
//!
//! File: "TNE1", then per line: u8 kind, u32 point count, then points as zigzag
//! varints of 1/1000° deltas (first point absolute), lon then lat.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Coast, Country, State, Lake, County, City }

pub struct Line { pub kind: Kind, pub pts: Vec<(f32, f32)>, bbox: (f32, f32, f32, f32) }

static LINES: OnceLock<Vec<Line>> = OnceLock::new();

pub fn lines() -> &'static [Line] {
    LINES.get_or_init(|| {
        let mut v = parse(include_bytes!("../data/natural_earth_50m.bin"));
        v.extend(parse(include_bytes!("../data/us_admin.bin")));
        v
    })
}

/// Zoom from which county lines, and city limits, are drawn.
pub const COUNTY_ZOOM: u8 = 7;
pub const CITY_ZOOM: u8 = 9;

/// A labelled place; shown from `min_zoom` on (bigger places sooner).
#[derive(Clone, Debug)]
pub struct Place { pub min_zoom: u8, pub lat: f32, pub lon: f32, pub name: String }

static PLACES: OnceLock<Vec<Place>> = OnceLock::new();

/// Every place, biggest (lowest `min_zoom`) first.
pub fn places() -> &'static [Place] {
    PLACES.get_or_init(|| {
        let b: &[u8] = include_bytes!("../data/places.bin");
        let mut out = vec![];
        if b.get(..4) != Some(b"TPL1") { return out }
        let mut i = 4;
        while i + 10 <= b.len() {
            let mz = b[i];
            let lat = i32::from_le_bytes(b[i + 1..i + 5].try_into().unwrap()) as f32 / 1e5;
            let lon = i32::from_le_bytes(b[i + 5..i + 9].try_into().unwrap()) as f32 / 1e5;
            let n = b[i + 9] as usize;
            let Some(name) = b.get(i + 10..i + 10 + n) else { break };
            out.push(Place { min_zoom: mz, lat, lon, name: String::from_utf8_lossy(name).into_owned() });
            i += 10 + n;
        }
        out
    })
}

fn parse(b: &[u8]) -> Vec<Line> {
    let mut out = vec![];
    if b.get(..4) != Some(b"TNE1") { return out }
    let mut i = 4;
    let varint = |i: &mut usize| -> Option<i64> {
        let (mut z, mut shift) = (0u64, 0);
        loop {
            let byte = *b.get(*i)?;
            *i += 1;
            z |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 { break }
            shift += 7;
        }
        Some((z >> 1) as i64 ^ -((z & 1) as i64))
    };
    while i + 5 <= b.len() {
        let kind = match b[i] { 0 => Kind::Coast, 1 => Kind::Country, 2 => Kind::State, 4 => Kind::County, 5 => Kind::City, _ => Kind::Lake };
        let n = u32::from_le_bytes([b[i + 1], b[i + 2], b[i + 3], b[i + 4]]) as usize;
        i += 5;
        let (mut x, mut y) = (0i64, 0i64);
        let mut pts = Vec::with_capacity(n);
        for _ in 0..n {
            let (Some(dx), Some(dy)) = (varint(&mut i), varint(&mut i)) else { return out };
            x += dx;
            y += dy;
            pts.push((x as f32 / 1000.0, y as f32 / 1000.0));
        }
        let bbox = pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
        out.push(Line { kind, pts, bbox });
    }
    out
}

/// Line colours and strengths for one look.
pub struct Style { pub coast: [u8; 4], pub country: [u8; 4], pub state: [u8; 4], pub county: [u8; 4], pub city: [u8; 4], pub width: f32 }

impl Style {
    /// From the look's text colour: coasts and lakes clearest, countries a touch
    /// softer, states faint.
    pub fn themed(ink: [u8; 3]) -> Self {
        let a = |al: u8| [ink[0], ink[1], ink[2], al];
        Self { coast: a(150), country: a(120), state: a(70), county: a(38), city: a(55), width: 2.4 }
    }
}

/// Draw every line touching the view into a transparent RGBA canvas (`w`×`h`,
/// top-left at global pixel `ox`,`oy` at zoom `z`).
pub fn render(z: u8, ox: f64, oy: f64, w: usize, h: usize, st: &Style) -> Vec<u8> {
    let mut c = vec![0u8; w * h * 4];
    let n = (1u64 << z) as f64 * crate::TILE as f64;
    let gx = |lon: f32| (lon as f64 + 180.0) / 360.0 * n - ox;
    let gy = |lat: f32| {
        let r = (lat as f64).clamp(-85.05, 85.05).to_radians();
        (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n - oy
    };
    // View bounds in degrees (with a margin) for a cheap reject.
    let lon_at = |x: f64| ((x + ox) / n * 360.0 - 180.0) as f32;
    let lat_at = |y: f64| crate::tile_lat(z, (y + oy) / crate::TILE as f64) as f32;
    let (w0, e0) = (lon_at(-8.0), lon_at(w as f64 + 8.0));
    let (n0, s0) = (lat_at(-8.0), lat_at(h as f64 + 8.0));
    for kind in [Kind::County, Kind::City, Kind::State, Kind::Country, Kind::Lake, Kind::Coast] {
        if (kind == Kind::County && z < COUNTY_ZOOM) || (kind == Kind::City && z < CITY_ZOOM) { continue }
        let col = match kind { Kind::Coast | Kind::Lake => st.coast, Kind::Country => st.country, Kind::State => st.state, Kind::County => st.county, Kind::City => st.city };
        let width = match kind { Kind::State => st.width * 0.8, Kind::County | Kind::City => st.width * 0.55, _ => st.width };
        for l in lines().iter().filter(|l| l.kind == kind) {
            if l.bbox.2 < w0 || l.bbox.0 > e0 || l.bbox.3 < s0 || l.bbox.1 > n0 { continue }
            for s in l.pts.windows(2) {
                // Skip the antimeridian wrap.
                if (s[0].0 - s[1].0).abs() > 180.0 { continue }
                seg(&mut c, w, h, (gx(s[0].0), gy(s[0].1)), (gx(s[1].0), gy(s[1].1)), col, width);
            }
        }
    }
    c
}

/// Anti-aliased segment: coverage by distance to the segment, alpha kept as max.
pub(crate) fn seg(c: &mut [u8], w: usize, h: usize, a: (f64, f64), b: (f64, f64), col: [u8; 4], width: f32) {
    let r = width as f64 / 2.0 + 0.7;
    let (x0, x1) = ((a.0.min(b.0) - r).floor().max(0.0), (a.0.max(b.0) + r).ceil().min(w as f64 - 1.0));
    let (y0, y1) = ((a.1.min(b.1) - r).floor().max(0.0), (a.1.max(b.1) + r).ceil().min(h as f64 - 1.0));
    if x0 > x1 || y0 > y1 { return }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-9);
    for y in y0 as usize..=y1 as usize {
        for x in x0 as usize..=x1 as usize {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let t = (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (a.0 + t * dx - px, a.1 + t * dy - py);
            let d = (qx * qx + qy * qy).sqrt();
            let cov = (width as f64 / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 { continue }
            let al = (col[3] as f64 * cov) as u8;
            let i = (y * w + x) * 4;
            if al > c[i + 3] { c[i..i + 4].copy_from_slice(&[col[0], col[1], col[2], al]) }
        }
    }
}

/// Straight-alpha "over": `src` onto `dst` (both RGBA, same size).
pub fn over(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let sa = s[3] as f32 / 255.0;
        if sa <= 0.0 { continue }
        let da = d[3] as f32 / 255.0;
        let oa = sa + da * (1.0 - sa);
        for i in 0..3 { d[i] = ((s[i] as f32 * sa + d[i] as f32 * da * (1.0 - sa)) / oa).round() as u8 }
        d[3] = (oa * 255.0).round() as u8;
    }
}

pub const ATTRIBUTION: &str = "Natural Earth · US Census";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_parses() {
        let l = lines();
        assert!(l.len() > 2500, "{}", l.len());
        for k in [Kind::Coast, Kind::Country, Kind::State, Kind::Lake, Kind::County, Kind::City] { assert!(l.iter().any(|x| x.kind == k), "{k:?}") }
        // Lake Michigan's shore is near Chicago.
        assert!(l.iter().filter(|x| x.kind != Kind::State).any(|x| x.pts.iter().any(|p| (p.0 + 87.6).abs() < 0.3 && (p.1 - 41.9).abs() < 0.3)));
    }

    #[test]
    fn places_parse_biggest_first() {
        let p = places();
        assert!(p.len() > 20000, "{}", p.len());
        assert!(p.windows(2).all(|w| w[0].min_zoom <= w[1].min_zoom));
        let austin = p.iter().find(|x| x.name == "Austin" && (x.lon + 97.7).abs() < 0.3).expect("Austin");
        assert!(austin.min_zoom <= 5, "a state capital shows early: {}", austin.min_zoom);
        assert!(p.iter().any(|x| x.name == "Round Rock"), "Census towns are in");
    }

    #[test]
    fn draws_lines_in_view_only() {
        let (z, (cx, cy)) = (5u8, (7u32, 11u32)); // central US
        let c = render(z, cx as f64 * 256.0, cy as f64 * 256.0, 256, 256, &Style::themed([255, 255, 255]));
        let drawn = c.chunks_exact(4).filter(|p| p[3] > 0).count();
        assert!(drawn > 300, "state lines drawn: {drawn}");
        let (px, py) = crate::tile_of(5, -135.0, -35.0); // open South Pacific
        let open = render(5, px as f64 * 256.0, py as f64 * 256.0, 256, 256, &Style::themed([255, 255, 255]));
        assert!(open.chunks_exact(4).filter(|p| p[3] > 0).count() < 50);
    }
}
