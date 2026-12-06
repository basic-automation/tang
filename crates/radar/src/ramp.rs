//! dBZ → theme colours. The page builds a `Ramp` from the shown look's colours, so the
//! radar follows every theme, wallpaper and workspace change like the rest of Tang.

use crate::{dbz, Tile};

pub struct Ramp { lut: [[u8; 4]; 256], snow: [[u8; 4]; 256] }

impl Ramp {
    /// `stops` = (dBZ, RGBA), ascending. Below the first stop is clear; between stops
    /// colours blend; above the last stop the last colour holds.
    pub fn new(stops: &[(f32, [u8; 4])]) -> Self { let lut = Self::lut(stops); Self { lut, snow: lut } }

    /// Snow gets its own stops (same dBZ scale, its own colours).
    pub fn with_snow(mut self, stops: &[(f32, [u8; 4])]) -> Self { self.snow = Self::lut(stops); self }

    fn lut(stops: &[(f32, [u8; 4])]) -> [[u8; 4]; 256] {
        let mut lut = [[0u8; 4]; 256];
        for (code, out) in lut.iter_mut().enumerate() {
            let Some(d) = dbz(code as u8) else { continue };
            let Some(first) = stops.first() else { continue };
            if d < first.0 { continue }
            *out = stops.windows(2).find(|w| d < w[1].0).map_or(stops[stops.len() - 1].1, |w| {
                let f = (d - w[0].0) / (w[1].0 - w[0].0);
                std::array::from_fn(|i| (w[0].1[i] as f32 + (w[1].1[i] as f32 - w[0].1[i] as f32) * f).round() as u8)
            });
        }
        lut
    }

    /// Four bands from a look: light rain in a translucent `soft` (the look's muted
    /// text), moderate in `accent`, heavy in `hot`, severe in `severe`. Snow runs from
    /// `snow` (light) to near-white (heavy), so it never reads as rain.
    pub fn themed(soft: [u8; 3], accent: [u8; 3], hot: [u8; 3], severe: [u8; 3], snow: [u8; 3]) -> Self {
        let a = |c: [u8; 3], al: u8| [c[0], c[1], c[2], al];
        let white = |c: [u8; 3], f: f32| c.map(|v| (v as f32 + (255.0 - v as f32) * f) as u8);
        Self::new(&[(10.0, a(soft, 70)), (20.0, a(soft, 150)), (30.0, a(accent, 200)), (45.0, a(hot, 230)), (58.0, a(severe, 245))])
            .with_snow(&[(5.0, a(snow, 90)), (15.0, a(snow, 170)), (25.0, a(white(snow, 0.5), 220)), (35.0, a(white(snow, 0.85), 245))])
    }

    pub fn color(&self, code: u8) -> [u8; 4] { self.lut[code as usize] }
    pub fn snow_color(&self, code: u8) -> [u8; 4] { self.snow[code as usize] }

    /// RGBA8, ready for a GPUI image. Straight (not premultiplied) alpha.
    pub fn paint(&self, t: &Tile) -> Vec<u8> {
        t.px.iter().zip(&t.snow).flat_map(|(c, s)| if *s != 0 { self.snow[*c as usize] } else { self.lut[*c as usize] }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode, NO_DATA};

    #[test]
    fn bands_and_blend() {
        let r = Ramp::themed([200, 200, 200], [0, 0, 255], [255, 0, 0], [255, 0, 255], [120, 200, 255]);
        assert_eq!(r.color(NO_DATA)[3], 0, "no coverage is clear");
        assert_eq!(r.color(encode(0.0))[3], 0, "below 10 dBZ is clear");
        assert_eq!(r.color(encode(30.0)), [0, 0, 255, 200]);
        let mid = r.color(encode(37.5));
        assert!(mid[0] > 100 && mid[2] > 100, "blends accent → hot: {mid:?}");
        assert_eq!(r.color(encode(80.0)), [255, 0, 255, 245]);
        assert_eq!(r.snow_color(encode(15.0)), [120, 200, 255, 170], "snow has its own colours");
        let mut t = Tile::empty(0, 0, 0);
        t.px[0] = encode(15.0); t.px[1] = encode(15.0); t.snow[1] = 1;
        let p = r.paint(&t);
        assert_ne!(p[0..4], p[4..8], "same strength, rain vs snow, different colour");
    }
}
