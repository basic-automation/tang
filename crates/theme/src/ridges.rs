//! Generated wallpaper for bundles without `backgrounds/` (stock Omarchy
//! palettes): layered sine ridges in surface / muted / accent2 / accent / bg
//! plus a `highlight` sun. Geometry matches `wp_omarchy` in
//! design/tools/build.py; the renderer fills each polygon and the circle.

use crate::{Rgb, Theme};

#[derive(Debug, Clone, PartialEq)]
pub struct Ridge {
    pub color: Rgb,
    pub opacity: f32,
    /// Closed polygon in pixels, running along the crest then down past the bottom.
    pub points: Vec<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ridges {
    /// Paint first, full screen.
    pub bg: Rgb,
    pub layers: Vec<Ridge>,
    /// Sun drawn last: centre, radius, colour, opacity.
    pub sun: ((f32, f32), f32, Rgb, f32),
}

/// `accent2` role: the palette's blue (see bundle mapping in themes/).
pub fn accent2(t: &Theme) -> Rgb {
    t.palette.blue.to_rgb_in(crate::output_gamut())
}

pub fn ridges(t: &Theme, w: f32, h: f32) -> Ridges {
    let g = crate::output_gamut();
    let cols = [t.surface(), t.palette.muted.to_rgb_in(g), accent2(t), t.accent(), t.bg()];
    // Design file is 360 dp wide; amplitude and step scale with width.
    let s = w / 360.0;
    // 30 dp between points: smooth enough for the 40 dp-tall waves, and
    // fewer vertices to tessellate every frame of a slide.
    let step = 30.0 * s;
    let layers = cols
        .iter()
        .enumerate()
        .map(|(i, &color)| {
            let base = h * (0.35 + i as f32 * 0.13);
            let mut points = vec![(-10.0 * s, h + 10.0 * s)];
            let mut x = -10.0 * s;
            while x < w + 20.0 * s {
                let k = std::f32::consts::PI * (2 + i) as f32;
                points.push((x, base + 40.0 * s * (x / w * k + i as f32).sin()));
                x += step;
            }
            points.push((w + 10.0 * s, h + 10.0 * s));
            Ridge { color, opacity: if i < 4 { 0.9 } else { 1.0 }, points }
        })
        .collect();
    Ridges { bg: t.bg(), layers, sun: ((w * 0.80, h * 0.36), w * 0.09, t.highlight(), 0.9) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;

    #[test]
    fn five_layers_and_sun_scale_with_screen() {
        let t = builtin("wood-dark").unwrap();
        let r = ridges(&t, 1080.0, 2424.0);
        assert_eq!(r.layers.len(), 5);
        assert_eq!(r.layers[4].color, t.bg());
        assert_eq!(r.layers[3].color, t.accent());
        assert_eq!(r.sun.2, t.highlight());
        assert!((r.sun.1 - 97.2).abs() < 0.01);
        for l in &r.layers {
            let xs: Vec<f32> = l.points.iter().map(|p| p.0).collect();
            assert!(xs[0] < 0.0 && *xs.last().unwrap() > 1080.0);
            assert!(l.points.iter().all(|p| p.1 > 0.0 && p.1 <= 2424.0 + 31.0));
        }
    }

    #[test]
    fn deterministic() {
        let t = builtin("steel-dark").unwrap();
        assert_eq!(ridges(&t, 400.0, 800.0), ridges(&t, 400.0, 800.0));
    }
}
