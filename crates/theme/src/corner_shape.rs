//! CSS Borders 4 `corner-shape`, as a path generator.
//!
//! Each corner keeps its `border-radius` box (R×R). Inside that box the
//! curve is `superellipse(K)`: |x/R|^e + |y/R|^e = 1 with e = 2^|K|,
//! measured from the box's inner corner for K ≥ 0 (convex) and from the
//! outer corner for K < 0 (concave). Keywords: [`BEVEL`] (K 0, a straight
//! cut), [`ROUND`] (K 1, a quarter circle), [`SQUIRCLE`] (K 2, e = 4),
//! [`SQUARE`] (K ∞, sharp), [`SCOOP`] (K −1), [`NOTCH`] (K −∞).
//!
//! Pure geometry (no gpui), shared by the GPUI fill, the desktop icon mask
//! and the tests (tang_ui re-exports it); the Android mask
//! (`LauncherBridge.cornerShapePath`) ports it.

pub const BEVEL: f32 = 0.0;
pub const ROUND: f32 = 1.0;
pub const SQUIRCLE: f32 = 2.0;
/// Tang's Squircle icon: at a 50 % radius the whole outline is one
/// superellipse |x|³ + |y|³ = 1 (n = 3, K = log₂ 3).
pub const ICON_SQUIRCLE: f32 = 1.584_962_5;
pub const SQUARE: f32 = f32::INFINITY;
pub const SCOOP: f32 = -1.0;
pub const NOTCH: f32 = f32::NEG_INFINITY;

/// One corner: radius (px, clamped to half the side) and superellipse K.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub radius: f32,
    pub k: f32,
}

impl Corner {
    pub const fn new(radius: f32, k: f32) -> Self {
        Self { radius, k }
    }
}

/// Points along one corner's curve, in the corner box's own frame: the
/// box spans (0,0)–(1,1) with the rect's outer corner at (0,0) and the
/// straight edges leaving along x = 1 (from (1,0)) and y = 1 (from (0,1)).
/// Runs from (1,0) to (0,1). `n` ≥ 1 segments.
pub fn corner_curve(k: f32, n: usize) -> Vec<(f32, f32)> {
    let n = n.max(1);
    if k == f32::INFINITY {
        return vec![(1.0, 0.0), (0.0, 0.0), (0.0, 1.0)];
    }
    if k == f32::NEG_INFINITY {
        return vec![(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    }
    let e = 2f32.powf(k.abs());
    (0..=n)
        .map(|i| {
            let th = i as f32 / n as f32 * std::f32::consts::FRAC_PI_2;
            // (cos^(2/e), sin^(2/e)) lies on |x|^e + |y|^e = 1.
            let (u, v) = (th.cos().max(0.0).powf(2.0 / e), th.sin().max(0.0).powf(2.0 / e));
            if k >= 0.0 {
                // Centre at the inner corner (1,1): convex, bulging to (0,0).
                (1.0 - v, 1.0 - u)
            } else {
                // Centre at the outer corner (0,0): concave.
                (u, v)
            }
        })
        .collect()
}

/// Closed outline of a `w`×`h` rect with per-corner shapes, clockwise from
/// the top edge: [top-left, top-right, bottom-right, bottom-left].
pub fn outline(w: f32, h: f32, corners: [Corner; 4], n: usize) -> Vec<(f32, f32)> {
    let max = w.min(h) / 2.0;
    let mut pts = Vec::new();
    // Each corner: its outer point, and the two axis directions pointing
    // into the rect along which the curve's local x/y run.
    let frames = [
        ((0.0, 0.0), (0.0, 1.0), (1.0, 0.0)), // TL: starts on left edge, ends on top edge
        ((w, 0.0), (-1.0, 0.0), (0.0, 1.0)),  // TR: starts on top edge, ends on right edge
        ((w, h), (0.0, -1.0), (-1.0, 0.0)),   // BR
        ((0.0, h), (1.0, 0.0), (0.0, -1.0)),  // BL
    ];
    for (c, ((ox, oy), (ax, ay), (bx, by))) in corners.iter().zip(frames) {
        let r = c.radius.clamp(0.0, max);
        if r <= 0.0 {
            pts.push((ox, oy));
            continue;
        }
        // Local (p, q): p along `a` (the edge we arrive on), q along `b`.
        for (p, q) in corner_curve(c.k, n) {
            pts.push((ox + (ax * p + bx * q) * r, oy + (ay * p + by * q) * r));
        }
    }
    pts
}

/// Even-odd point-in-polygon.
pub fn contains(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Antialiased coverage mask (`size`², one byte per pixel, 4×4 samples).
pub fn alpha_mask(size: u32, poly: &[(f32, f32)]) -> Vec<u8> {
    let mut out = vec![0u8; (size * size) as usize];
    for y in 0..size {
        for x in 0..size {
            let mut hit = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (px, py) = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                    hit += contains(poly, px, py) as u32;
                }
            }
            out[(y * size + x) as usize] = (hit * 255 / 16) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Distance from a corner's inner centre to the curve at 45°.
    fn at_45(k: f32) -> f32 {
        let pts = corner_curve(k, 400);
        // The point where local p == q (the diagonal).
        let (p, q) = pts.iter().copied().min_by(|a, b| (a.0 - a.1).abs().total_cmp(&(b.0 - b.1).abs())).unwrap();
        ((1.0 - p).powi(2) + (1.0 - q).powi(2)).sqrt()
    }

    #[test]
    fn points_lie_on_the_superellipse() {
        for k in [0.0f32, 0.5, 1.0, 2.0, 3.0] {
            let e = 2f32.powf(k);
            for (p, q) in corner_curve(k, 64) {
                let (x, y) = (1.0 - p, 1.0 - q);
                let f = x.abs().powf(e) + y.abs().powf(e);
                assert!((f - 1.0).abs() < 1e-3, "K {k}: {f}");
            }
        }
    }

    #[test]
    fn diagonal_radius_matches_formula() {
        // At 45°, |x|^e + |y|^e = 1 with x = y gives x = 2^(-1/e), so the
        // distance from the inner corner is √2 · 2^(-1/e).
        for k in [0.0f32, 1.0, 2.0, 3.0] {
            let e = 2f32.powf(k);
            let want = 2f32.sqrt() * 2f32.powf(-1.0 / e);
            assert!((at_45(k) - want).abs() < 2e-3, "K {k}: {} vs {want}", at_45(k));
        }
        // Squircle is not a quarter circle: it reaches further into the corner.
        assert!(at_45(SQUIRCLE) > at_45(ROUND) + 0.1);
        assert!((at_45(ROUND) - 1.0).abs() < 2e-3);
    }

    #[test]
    fn round_matches_the_old_rounded_rect() {
        // K 1 = a circular arc of radius R about the inner corner.
        let (s, r) = (100.0, 36.0);
        let poly = outline(s, s, [Corner::new(r, ROUND); 4], 128);
        for &(x, y) in &poly {
            let cx = if x < s / 2.0 { r } else { s - r };
            let cy = if y < s / 2.0 { r } else { s - r };
            let in_corner = (x < r || x > s - r) && (y < r || y > s - r);
            if in_corner {
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                assert!((d - r).abs() < 0.05, "({x}, {y}) d {d}");
            }
        }
    }

    #[test]
    fn icon_squircle_is_one_n3_superellipse() {
        // radius 50 %, K log2 3: the 45° boundary point sits at
        // R·(1 − 2^(−1/3)) from the box corner on each axis.
        let s = 100.0;
        let r = s / 2.0;
        let poly = outline(s, s, [Corner::new(r, ICON_SQUIRCLE); 4], 400);
        let want = r * (1.0 - 2f32.powf(-1.0 / 3.0));
        let (x, y) = poly.iter().copied().filter(|&(x, y)| x < r && y < r).min_by(|a, b| (a.0 - a.1).abs().total_cmp(&(b.0 - b.1).abs())).unwrap();
        assert!((x - want).abs() < 0.1 && (y - want).abs() < 0.1, "({x}, {y}) vs {want}");
        // Every point on |x|³ + |y|³ = 1 about the centre: no straight edges.
        for &(x, y) in &poly {
            let f = ((x - r) / r).abs().powi(3) + ((y - r) / r).abs().powi(3);
            assert!((f - 1.0).abs() < 1e-3, "({x}, {y}): {f}");
        }
        // Not a circular-arc rounded rect: the 45° point is further out than a circle's.
        let circle = r * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
        assert!(want < circle - 4.0, "{want} vs circle {circle}");
    }

    #[test]
    fn keywords_and_concave() {
        assert_eq!(corner_curve(SQUARE, 8), vec![(1.0, 0.0), (0.0, 0.0), (0.0, 1.0)]);
        assert_eq!(corner_curve(NOTCH, 8), vec![(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        // Bevel: a straight cut, every point on p + q = 1.
        assert!(corner_curve(BEVEL, 16).iter().all(|(p, q)| (p + q - 1.0).abs() < 1e-4));
        // Scoop bows inward: its midpoint is beyond the bevel line.
        let mid = corner_curve(SCOOP, 2)[1];
        assert!(mid.0 + mid.1 > 1.0);
    }

    #[test]
    fn squircle_mask_fills_more_than_a_circle() {
        let s = 64;
        let area = |k| alpha_mask(s, &outline(s as f32, s as f32, [Corner::new(s as f32 / 2.0, k); 4], 64)).iter().map(|&a| a as u32).sum::<u32>();
        let (circle, squircle, square) = (area(ROUND), area(SQUIRCLE), area(SQUARE));
        assert!(circle < squircle && squircle < square, "{circle} {squircle} {square}");
        // Circle ≈ π/4 of the square.
        assert!(((circle as f32 / square as f32) - std::f32::consts::FRAC_PI_4).abs() < 0.01);
    }
}
