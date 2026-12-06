//! dBZ → theme colours. The page builds a `Ramp` from the shown look's colours, so the
//! radar follows every theme, wallpaper and workspace change like the rest of Tang.

use crate::{dbz, Tile};

pub struct Ramp { lut: [[u8; 4]; 256] }

impl Ramp {
    /// `stops` = (dBZ, RGBA), ascending. Below the first stop is clear; between stops
    /// colours blend; above the last stop the last colour holds.
    pub fn new(stops: &[(f32, [u8; 4])]) -> Self {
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
        Self { lut }
    }

    /// Four bands from a look: light rain in a translucent `soft` (the look's muted
    /// text), moderate in `accent`, heavy in `hot`, severe in `severe`.
    pub fn themed(soft: [u8; 3], accent: [u8; 3], hot: [u8; 3], severe: [u8; 3]) -> Self {
        let a = |c: [u8; 3], al: u8| [c[0], c[1], c[2], al];
        Self::new(&[(10.0, a(soft, 70)), (20.0, a(soft, 150)), (30.0, a(accent, 200)), (45.0, a(hot, 230)), (58.0, a(severe, 245))])
    }

    pub fn color(&self, code: u8) -> [u8; 4] { self.lut[code as usize] }

    /// RGBA8, ready for a GPUI image. Straight (not premultiplied) alpha.
    pub fn paint(&self, t: &Tile) -> Vec<u8> { t.px.iter().flat_map(|c| self.lut[*c as usize]).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode, NO_DATA};

    #[test]
    fn bands_and_blend() {
        let r = Ramp::themed([200, 200, 200], [0, 0, 255], [255, 0, 0], [255, 0, 255]);
        assert_eq!(r.color(NO_DATA)[3], 0, "no coverage is clear");
        assert_eq!(r.color(encode(0.0))[3], 0, "below 10 dBZ is clear");
        assert_eq!(r.color(encode(30.0)), [0, 0, 255, 200]);
        let mid = r.color(encode(37.5));
        assert!(mid[0] > 100 && mid[2] > 100, "blends accent → hot: {mid:?}");
        assert_eq!(r.color(encode(80.0)), [255, 0, 255, 245]);
    }
}
