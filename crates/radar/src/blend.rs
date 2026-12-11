//! Soft seams. Where a better source stops (its coverage box, or holes in its data),
//! it fades out over `FEATHER_PX` screen pixels into whatever lies below, and with
//! nothing below it fades to clear — so source borders read as a gentle gradient,
//! not a hard line.

use crate::{encode, BBox, Code, Tile, NO_DATA, TILE};

pub const FEATHER_PX: f32 = 24.0;

pub fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

fn lerp_code(a: Code, b: Code, f: f32) -> Code {
    match (a, b) {
        (NO_DATA, v) | (v, NO_DATA) => v,
        _ => (a as f32 + (b as f32 - a as f32) * f).round().clamp(1.0, 255.0) as Code,
    }
}

/// Per-pixel weight 0..1 of this layer: 0 where it has no data, rising to 1 one
/// feather width inside its edge.
pub fn weights(t: &Tile, bbox: Option<&BBox>, feather: f32) -> Vec<f32> {
    let dist = match bbox {
        Some(b) => box_distance(t, b),
        None => chamfer(t),
    };
    t.px.iter().zip(dist).map(|(c, d)| if *c == NO_DATA { 0.0 } else { smooth(d / feather) }).collect()
}

/// Distance in screen pixels to the box's border (consistent across tiles).
fn box_distance(t: &Tile, b: &BBox) -> Vec<f32> {
    let n = (1u64 << t.z) as f64 * TILE as f64;
    let gx = |lon: f64| (lon + 180.0) / 360.0 * n;
    let gy = |lat: f64| { let r = lat.to_radians(); (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n };
    let (w, e, nn, s) = (gx(b.west), gx(b.east), gy(b.north), gy(b.south));
    let mut out = vec![0.0; TILE * TILE];
    for j in 0..TILE { for i in 0..TILE {
        let x = t.x as f64 * TILE as f64 + i as f64 + 0.5;
        let y = t.y as f64 * TILE as f64 + j as f64 + 0.5;
        out[j * TILE + i] = (x - w).min(e - x).min(y - nn).min(s - y).max(0.0) as f32;
    }}
    out
}

/// Distance to the nearest no-data pixel inside the tile (two-pass chamfer). Tile
/// borders are not edges: a source that covers the whole tile stays at full weight.
fn chamfer(t: &Tile) -> Vec<f32> {
    const BIG: f32 = 1e6;
    let mut d: Vec<f32> = t.px.iter().map(|c| if *c == NO_DATA { 0.0 } else { BIG }).collect();
    if d.iter().all(|v| *v == BIG) { return d }
    let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
    let n = TILE as isize;
    let at = |i: isize, j: isize| (j * n + i) as usize;
    for j in 0..n { for i in 0..n {
        let mut v = d[at(i, j)];
        if i > 0 { v = v.min(d[at(i - 1, j)] + a) }
        if j > 0 { v = v.min(d[at(i, j - 1)] + a); if i > 0 { v = v.min(d[at(i - 1, j - 1)] + b) } if i < n - 1 { v = v.min(d[at(i + 1, j - 1)] + b) } }
        d[at(i, j)] = v;
    }}
    for j in (0..n).rev() { for i in (0..n).rev() {
        let mut v = d[at(i, j)];
        if i < n - 1 { v = v.min(d[at(i + 1, j)] + a) }
        if j < n - 1 { v = v.min(d[at(i, j + 1)] + a); if i < n - 1 { v = v.min(d[at(i + 1, j + 1)] + b) } if i > 0 { v = v.min(d[at(i - 1, j + 1)] + b) } }
        d[at(i, j)] = v;
    }}
    d
}

/// Lay `top` over `out` with per-pixel weights. Where `out` has nothing, `top` fades
/// toward dry, which reads as fading out.
pub fn over(out: &mut Tile, top: &Tile, w: &[f32]) {
    let dry = encode(-32.5);
    for (i, w) in w.iter().enumerate() {
        let t = top.px[i];
        if t == NO_DATA { continue }
        let o = &mut out.px[i];
        let lower = *o != NO_DATA;
        let base = if lower { *o } else { dry };
        *o = lerp_code(base, t, *w);
        if !lower || *w >= 0.5 { out.snow[i] = top.snow[i] }
    }
}

/// Per-pixel mix of two whole tiles (0 = a, 1 = b); a side without data yields.
pub fn mix(a: &Tile, b: &Tile, f: f32) -> Tile {
    let mut out = a.clone();
    for (i, (o, v)) in out.px.iter_mut().zip(b.px.iter()).enumerate() {
        if (f >= 0.5 && *v != NO_DATA) || *o == NO_DATA { out.snow[i] = b.snow[i] }
        *o = lerp_code(*o, *v, f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dbz, CONUS};

    #[test]
    fn box_edge_fades_and_deep_inside_is_full() {
        let mut t = Tile::empty(4, 3, 6); // straddles the US west coast
        t.px.iter_mut().for_each(|p| *p = encode(40.0));
        t.clip(&CONUS);
        let w = weights(&t, Some(&CONUS), FEATHER_PX);
        assert!(w.iter().any(|v| *v > 0.0 && *v < 1.0), "a gradient at the edge");
        assert!(w.iter().any(|v| *v == 1.0), "full weight inside");
        assert!(t.px.iter().zip(&w).all(|(c, v)| *c != NO_DATA || *v == 0.0));
    }

    #[test]
    fn seam_blends_between_sources() {
        let mut low = Tile::empty(0, 0, 0);
        low.px.iter_mut().for_each(|p| *p = encode(20.0));
        let mut top = Tile::empty(0, 0, 0);
        for j in 0..TILE { for i in 0..128 { top.px[j * TILE + i] = encode(40.0) } }
        let w = weights(&top, None, FEATHER_PX);
        let mut out = Tile::empty(0, 0, 0);
        over(&mut out, &low, &vec![1.0; TILE * TILE]);
        over(&mut out, &top, &w);
        let row: Vec<f32> = (0..TILE).map(|i| dbz(out.px[100 * TILE + i]).unwrap()).collect();
        assert_eq!(row[0], 40.0);
        assert_eq!(row[200], 20.0);
        assert!(row[120] > 20.0 && row[120] < 40.0, "in between at the seam: {}", row[120]);
        assert!(row.windows(2).all(|w| w[1] <= w[0] + 0.01), "monotonic, no hard step back up");
    }

    #[test]
    fn whole_tile_coverage_is_full_weight() {
        let mut t = Tile::empty(3, 1, 1);
        t.px.iter_mut().for_each(|p| *p = encode(30.0));
        assert!(weights(&t, None, FEATHER_PX).iter().all(|v| *v == 1.0));
    }
}
