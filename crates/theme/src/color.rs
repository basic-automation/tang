//! OKLCH colour model with CSS Color 4 gamut mapping and WCAG 2.1 contrast.
//!
//! Every palette colour is stored as [`Oklch`]. Rendering converts to an
//! output [`Gamut`] (sRGB today, Display-P3 as the seam for later) using the
//! CSS Color 4 algorithm: reduce chroma by binary search in OKLCH with a
//! deltaE-OK JND of 0.02, keep L and H. Never a naive channel clamp of the
//! original colour.
//!
//! Matrices are Björn Ottosson's published OKLab ones; no colour crate at
//! runtime.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Rgb;

/// Output colour space. Both use the sRGB transfer curve; they differ only
/// in the linear primaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gamut {
    #[default]
    Srgb,
    DisplayP3,
}

/// OKLab, D65.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// OKLCH: `l` 0..1, `c` >= 0 (sRGB tops out near 0.37), `h` degrees 0..360.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

/// CSS Color 4 just-noticeable difference for gamut mapping (deltaE-OK).
pub const JND: f64 = 0.02;
const EPS: f64 = 0.0001;
/// Tolerance for "in gamut" on encoded channels; absorbs float noise so
/// exact hex inputs never get mapped.
const GAMUT_EPS: f64 = 1e-6;

impl Oklab {
    pub fn to_oklch(self) -> Oklch {
        let c = (self.a * self.a + self.b * self.b).sqrt();
        let h = if c < ACHROMATIC { 0.0 } else { self.b.atan2(self.a).to_degrees().rem_euclid(360.0) };
        Oklch { l: self.l, c, h }
    }

    pub fn delta_e(self, o: Oklab) -> f64 {
        ((self.l - o.l).powi(2) + (self.a - o.a).powi(2) + (self.b - o.b).powi(2)).sqrt()
    }

    fn to_linear_srgb(self) -> [f64; 3] {
        let l_ = self.l + 0.396_337_777_4 * self.a + 0.215_803_757_3 * self.b;
        let m_ = self.l - 0.105_561_345_8 * self.a - 0.063_854_172_8 * self.b;
        let s_ = self.l - 0.089_484_177_5 * self.a - 1.291_485_548_0 * self.b;
        let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
        ]
    }

    fn from_linear_srgb([r, g, b]: [f64; 3]) -> Self {
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        let (l_, m_, s_) = (l.cbrt(), m.cbrt(), s.cbrt());
        Oklab {
            l: 0.210_454_255_3 * l_ + 0.793_617_785_0 * m_ - 0.004_072_046_8 * s_,
            a: 1.977_998_495_1 * l_ - 2.428_592_205_0 * m_ + 0.450_593_709_9 * s_,
            b: 0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766_0 * s_,
        }
    }

    /// Encoded (non-linear) RGB in `gamut`, unclamped.
    pub fn to_encoded(self, gamut: Gamut) -> [f64; 3] {
        let lin = self.to_linear_srgb();
        let lin = match gamut {
            Gamut::Srgb => lin,
            Gamut::DisplayP3 => mul(&SRGB_TO_P3, lin),
        };
        lin.map(encode)
    }

    pub fn from_encoded(rgb: [f64; 3], gamut: Gamut) -> Self {
        let lin = rgb.map(decode);
        let lin = match gamut {
            Gamut::Srgb => lin,
            Gamut::DisplayP3 => mul(&P3_TO_SRGB, lin),
        };
        Self::from_linear_srgb(lin)
    }
}

// Linear sRGB <-> linear Display-P3 (both D65), via XYZ.
const SRGB_TO_P3: [[f64; 3]; 3] = [
    [0.822_461_968_7, 0.177_538_031_3, 0.0],
    [0.033_194_198_9, 0.966_805_801_1, 0.0],
    [0.017_082_630_7, 0.072_397_440_7, 0.910_519_928_6],
];
const P3_TO_SRGB: [[f64; 3]; 3] = [
    [1.224_940_176_3, -0.224_940_176_3, 0.0],
    [-0.042_056_954_7, 1.042_056_954_7, 0.0],
    [-0.019_637_554_2, -0.078_636_045_6, 1.098_273_599_8],
];

fn mul(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

/// sRGB transfer function, linear -> encoded (sign-preserving).
fn encode(x: f64) -> f64 {
    let a = x.abs();
    let y = if a <= 0.003_130_8 { 12.92 * a } else { 1.055 * a.powf(1.0 / 2.4) - 0.055 };
    y.copysign(x)
}

/// sRGB transfer function, encoded -> linear.
fn decode(x: f64) -> f64 {
    let a = x.abs();
    let y = if a <= 0.040_45 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) };
    y.copysign(x)
}

fn in_range(rgb: [f64; 3]) -> bool {
    rgb.iter().all(|&v| (-GAMUT_EPS..=1.0 + GAMUT_EPS).contains(&v))
}

fn clip(rgb: [f64; 3]) -> [f64; 3] {
    rgb.map(|v| v.clamp(0.0, 1.0))
}

impl Oklch {
    pub const fn new(l: f64, c: f64, h: f64) -> Self {
        Self { l, c, h }
    }

    pub fn to_oklab(self) -> Oklab {
        let (s, c) = self.h.to_radians().sin_cos();
        Oklab { l: self.l, a: self.c * c, b: self.c * s }
    }

    pub fn from_rgb(rgb: Rgb) -> Self {
        let e = [rgb.r(), rgb.g(), rgb.b()].map(|v| v as f64 / 255.0);
        Oklab::from_encoded(e, Gamut::Srgb).to_oklch()
    }

    pub fn in_gamut(self, gamut: Gamut) -> bool {
        in_range(self.to_oklab().to_encoded(gamut))
    }

    /// CSS Color 4 gamut mapping: encoded RGB in [0,1] for `gamut`.
    pub fn to_encoded(self, gamut: Gamut) -> [f64; 3] {
        if self.l >= 1.0 {
            return [1.0; 3];
        }
        if self.l <= 0.0 {
            return [0.0; 3];
        }
        let origin = self.to_oklab().to_encoded(gamut);
        if in_range(origin) {
            return clip(origin);
        }
        let (mut lo, mut hi, mut min_in_gamut) = (0.0, self.c, true);
        let mut clipped = clip(origin);
        while hi - lo > EPS {
            let chroma = (lo + hi) / 2.0;
            let cand = Oklch { c: chroma, ..self }.to_oklab();
            let enc = cand.to_encoded(gamut);
            if min_in_gamut && in_range(enc) {
                lo = chroma;
                continue;
            }
            clipped = clip(enc);
            let e = Oklab::from_encoded(clipped, gamut).delta_e(cand);
            if e < JND {
                if JND - e < EPS {
                    return clipped;
                }
                min_in_gamut = false;
                lo = chroma;
            } else {
                hi = chroma;
            }
        }
        clipped
    }

    /// The colour actually rendered in `gamut`, back in OKLCH.
    pub fn gamut_mapped(self, gamut: Gamut) -> Oklch {
        Oklab::from_encoded(self.to_encoded(gamut), gamut).to_oklch()
    }

    /// 8-bit sRGB after CSS Color 4 gamut mapping.
    pub fn to_rgb(self) -> Rgb {
        let [r, g, b] = self.to_encoded(Gamut::Srgb).map(|v| (v * 255.0).round() as u32);
        Rgb(r << 16 | g << 8 | b)
    }

    /// 8-bit encoded RGB in `gamut` after CSS Color 4 gamut mapping. With
    /// `Gamut::DisplayP3` the bytes are only correct on a surface the
    /// compositor interprets as Display-P3.
    pub fn to_rgb_in(self, gamut: Gamut) -> Rgb {
        let [r, g, b] = self.to_encoded(gamut).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u32);
        Rgb(r << 16 | g << 8 | b)
    }

    /// Same L and H with chroma at the edge of `gamut` (maximum vibrance).
    pub fn with_max_chroma(self, gamut: Gamut) -> Oklch {
        Oklch { c: max_chroma(self.l, self.h, gamut), ..self }
    }

    /// Chroma clamped to what `gamut` can show at this L and H.
    pub fn clamp_chroma(self, gamut: Gamut) -> Oklch {
        Oklch { c: self.c.min(max_chroma(self.l, self.h, gamut)), ..self }
    }

    /// WCAG 2.1 contrast ratio of the rendered sRGB colours.
    pub fn contrast(self, other: Oklch) -> f64 {
        contrast_ratio(self.to_rgb(), other.to_rgb())
    }

    /// WCAG 2.1 contrast ratio of the colours as `gamut` will show them:
    /// both are gamut-mapped and quantized to 8-bit in `gamut` (the bytes
    /// the surface receives), then luminance is taken with that gamut's
    /// primaries. Equal to [`contrast`](Self::contrast) for `Gamut::Srgb`.
    pub fn contrast_in(self, other: Oklch, gamut: Gamut) -> f64 {
        let (x, y) = (luminance_in(self.to_rgb_in(gamut), gamut), luminance_in(other.to_rgb_in(gamut), gamut));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
}

/// Largest chroma at (`l`, `h`) that is still inside `gamut`, strictly (no
/// JND slack). Use it to push generated colours to the gamut edge.
pub fn max_chroma(l: f64, h: f64, gamut: Gamut) -> f64 {
    if l <= 0.0 || l >= 1.0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0, 0.5);
    for _ in 0..32 {
        let mid = (lo + hi) / 2.0;
        if Oklch::new(l, mid, h).in_gamut(gamut) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// WCAG 2.1 relative luminance of an sRGB colour.
pub fn relative_luminance(c: Rgb) -> f64 {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| decode(v as f64 / 255.0));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Relative luminance (CIE Y, D65) of 8-bit bytes encoded in `gamut`.
/// For `Gamut::Srgb` this is exactly [`relative_luminance`]; for
/// Display-P3 it uses P3's Y row (0.2290, 0.6917, 0.0793).
fn luminance_in(c: Rgb, gamut: Gamut) -> f64 {
    match gamut {
        Gamut::Srgb => relative_luminance(c),
        Gamut::DisplayP3 => {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| decode(v as f64 / 255.0));
            0.228_974_564_1 * r + 0.691_738_521_8 * g + 0.079_286_914_1 * b
        }
    }
}

/// WCAG 2.1 contrast ratio, 1..21.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (relative_luminance(a), relative_luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl From<Rgb> for Oklch {
    fn from(c: Rgb) -> Self {
        Oklch::from_rgb(c)
    }
}

fn num(tok: &str, what: &str) -> Result<f64, String> {
    tok.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("bad {what} {tok:?}"))
}

/// Accepts `#rrggbb` or CSS `oklch(L C H [/ alpha])` with L as 0..1 or %,
/// C as a number or % (100% = 0.4), H in degrees (optional `deg`). Alpha
/// is accepted and ignored. Out-of-range L and negative C clamp as in CSS.
impl FromStr for Oklch {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let t = s.trim();
        if t.starts_with('#') {
            return t.parse::<Rgb>().map(Oklch::from_rgb);
        }
        let lower = t.to_ascii_lowercase();
        let inner = lower
            .strip_prefix("oklch(")
            .and_then(|r| r.strip_suffix(')'))
            .ok_or_else(|| format!("expected #rrggbb or oklch(L C H), got {s:?}"))?;
        let body = inner.split('/').next().unwrap_or("");
        let toks: Vec<&str> = body.split_whitespace().collect();
        let [l, c, h] = toks[..] else {
            return Err(format!("oklch needs 3 components, got {s:?}"));
        };
        let l = match l.strip_suffix('%') {
            Some(p) => num(p, "lightness")? / 100.0,
            None if l == "none" => 0.0,
            None => num(l, "lightness")?,
        };
        let c = match c.strip_suffix('%') {
            Some(p) => num(p, "chroma")? * 0.4 / 100.0,
            None if c == "none" => 0.0,
            None => num(c, "chroma")?,
        };
        let h = if h == "none" { 0.0 } else { num(h.strip_suffix("deg").unwrap_or(h), "hue")? };
        Ok(Oklch { l: l.clamp(0.0, 1.0), c: c.max(0.0), h: h.rem_euclid(360.0) })
    }
}

/// CSS `oklch(L C H)`, precise enough to round-trip to the same 8-bit sRGB.
/// Below this OKLCH chroma a colour is treated as achromatic (hue = 0).
/// Exact sRGB grays come out of the Oklab matrices with C ~1e-8 and a noise
/// hue near 90 deg (yellow); CSS/colorjs use a similar 'none' threshold.
pub const ACHROMATIC: f64 = 2e-4;

impl fmt::Display for Oklch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (c, h) = if self.c < ACHROMATIC { (0.0, 0.0) } else { (self.c, self.h) };
        let c = (c * 1e8).floor() / 1e8;
        write!(f, "oklch({:.8} {:.8} {:.6})", self.l, c, h)
    }
}

impl<'de> Deserialize<'de> for Oklch {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl Serialize for Oklch {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// Re-encode 8-bit sRGB pixels as Display-P3 in place, so sRGB bitmaps keep
/// their look on a surface tagged Display-P3. `px` is 4 bytes per pixel;
/// `bgra` says whether red is byte 2 (BGRA) or byte 0 (RGBA). Alpha is left
/// alone and channels are converted as stored: exact for opaque and grey
/// pixels (P3 and sRGB share D65 white), approximate for premultiplied
/// coloured edge pixels.
pub fn srgb8_to_p3_in_place(px: &mut [u8], bgra: bool) {
    use std::sync::OnceLock;
    const N: usize = 4096;
    static T: OnceLock<(Box<[f32; 256]>, Box<[u8]>)> = OnceLock::new();
    let (dec, enc) = T.get_or_init(|| {
        let mut d = Box::new([0f32; 256]);
        for (i, v) in d.iter_mut().enumerate() {
            *v = decode(i as f64 / 255.0) as f32;
        }
        let e: Box<[u8]> = (0..N).map(|i| (encode(i as f64 / (N - 1) as f64) * 255.0).round() as u8).collect();
        (d, e)
    });
    let m = SRGB_TO_P3.map(|r| r.map(|v| v as f32));
    let (ri, bi) = if bgra { (2, 0) } else { (0, 2) };
    for p in px.chunks_exact_mut(4) {
        let lin = [dec[p[ri] as usize], dec[p[1] as usize], dec[p[bi] as usize]];
        let out = [0, 1, 2].map(|i| {
            let v = m[i][0] * lin[0] + m[i][1] * lin[1] + m[i][2] * lin[2];
            enc[(v.clamp(0.0, 1.0) * (N - 1) as f32 + 0.5) as usize]
        });
        p[ri] = out[0];
        p[1] = out[1];
        p[bi] = out[2];
    }
}

#[cfg(test)]
mod contrast_in_tests {
    use super::*;

    #[test]
    fn srgb_matches_contrast_and_p3_is_close() {
        for (a, b) in [(0x101010, 0xf0f0f0), (0xe06c75, 0x1e1e2e), (0x40a02b, 0xeff1f5), (0x0000ff, 0xffffff)] {
            let (a, b) = (Rgb(a).to_oklch(), Rgb(b).to_oklch());
            assert!((a.contrast_in(b, Gamut::Srgb) - a.contrast(b)).abs() < 1e-12);
            // Same colours, re-encoded for P3: only 8-bit quantization differs.
            let p3 = a.contrast_in(b, Gamut::DisplayP3);
            assert!((p3 - a.contrast(b)).abs() < 0.05 * a.contrast(b), "{p3} vs {}", a.contrast(b));
        }
        // Greys are identical in both (shared D65 white and transfer curve).
        let (k, w) = (Oklch::new(0.0, 0.0, 0.0), Oklch::new(1.0, 0.0, 0.0));
        assert!((k.contrast_in(w, Gamut::DisplayP3) - 21.0).abs() < 1e-6);
    }
}
