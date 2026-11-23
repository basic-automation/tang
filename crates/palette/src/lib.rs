//! Omarchy `colors.toml` palettes generated from Android Monet (Material
//! You) tonal palettes, built in OKLCH.
//!
//! * Backgrounds and foregrounds come from the neutral palettes, accent and
//!   selection from `accent1`.
//! * Named colours keep their identity: hue is fixed to a canonical OKLCH
//!   hue (red stays red), while lightness and vividness are borrowed from
//!   `accent1`, and chroma is pushed toward the sRGB gamut edge.
//! * WCAG 2.1 AA is then enforced by moving only L (H fixed, C kept as far
//!   as the gamut allows); every move is reported in [`Adjustment`]s.
//!
//! Contrast rules (checked on the rendered 8-bit sRGB):
//! * `foreground`, `bright_foreground`, `light_foreground` vs `background`
//!   and `lighter_background`: >= 4.5:1.
//! * `accent` and all named colours vs `background`: >= 3:1.
//! * `dark_foreground` (`Theme::text_dim()`, secondary text) vs
//!   `background`: >= 4.5:1, since the launcher renders real text with it.
//! * `muted`, `selection` and the background shades are exempt by design:
//!   they are meant to recede.
//!
//! Near-neutral (achromatic) input stays neutral: chroma is never pushed
//! from a colour whose C is below [`launcher_theme::ACHROMATIC`], whose hue
//! is meaningless.
//!
//! No Android deps. The `desktop` feature adds [`desktop`] to make
//! Monet-like input from a seed colour or an image.

use launcher_theme::{max_chroma, ACHROMATIC, Gamut, Mode, Oklch, Palette, Theme};

#[cfg(feature = "desktop")]
pub mod desktop;

/// Android `system_*_N` tone suffixes, in order. Material tone = 100 - N/10.
pub const TONES: [u16; 13] = [0, 10, 50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000];

/// One Monet tonal palette: ARGB per entry of [`TONES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TonalPalette(pub [u32; 13]);

impl TonalPalette {
    /// The colour at Android tone `n` (one of [`TONES`]).
    pub fn tone(&self, n: u16) -> Oklch {
        let i = TONES.iter().position(|&t| t == n).unwrap_or_else(|| panic!("not an Android tone: {n}"));
        launcher_theme::Rgb(self.0[i] & 0x00ff_ffff).to_oklch()
    }
}

/// The five Monet palettes Android exposes as `system_accent{1,2,3}_N` and
/// `system_neutral{1,2}_N`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonetPalettes {
    pub accent1: TonalPalette,
    pub accent2: TonalPalette,
    pub accent3: TonalPalette,
    pub neutral1: TonalPalette,
    pub neutral2: TonalPalette,
}

/// Number of ARGB values in a flat Monet dump: 5 palettes x 13 tones.
pub const MONET_LEN: usize = 5 * TONES.len();

impl MonetPalettes {
    /// Decode the flat `int[]` the Android bridge returns: accent1, accent2,
    /// accent3, neutral1, neutral2, each in [`TONES`] order (ARGB, alpha ignored).
    /// `None` unless there are exactly [`MONET_LEN`] values.
    pub fn from_argb(v: &[i32]) -> Option<Self> {
        if v.len() != MONET_LEN {
            return None;
        }
        let pal = |i: usize| {
            let mut a = [0u32; 13];
            for (d, s) in a.iter_mut().zip(&v[i * 13..(i + 1) * 13]) {
                *d = *s as u32;
            }
            TonalPalette(a)
        };
        Some(Self { accent1: pal(0), accent2: pal(1), accent3: pal(2), neutral1: pal(3), neutral2: pal(4) })
    }

    /// Inverse of [`from_argb`](Self::from_argb).
    pub fn to_argb(&self) -> Vec<i32> {
        [self.accent1, self.accent2, self.accent3, self.neutral1, self.neutral2]
            .iter()
            .flat_map(|p| p.0.iter().map(|&x| x as i32))
            .collect()
    }
}

/// A contrast fix applied by [`generate_report`].
#[derive(Debug, Clone, PartialEq)]
pub struct Adjustment {
    pub field: &'static str,
    pub from: Oklch,
    pub to: Oklch,
    /// The required ratio.
    pub min_ratio: f64,
    /// Lowest ratio against the checked backgrounds, before and after.
    pub ratio_before: f64,
    pub ratio_after: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Generated {
    pub palette: Palette,
    pub adjustments: Vec<Adjustment>,
}

/// Minimum ratios enforced (WCAG 2.1 AA).
pub const TEXT_MIN: f64 = 4.5;
pub const GRAPHIC_MIN: f64 = 3.0;

/// Canonical OKLCH hues for the named colours.
pub mod hue {
    pub const RED: f64 = 27.0;
    pub const ORANGE: f64 = 65.0;
    pub const YELLOW: f64 = 95.0;
    pub const GREEN: f64 = 145.0;
    pub const CYAN: f64 = 200.0;
    pub const BLUE: f64 = 260.0;
    pub const MAGENTA: f64 = 330.0;
    pub const BROWN: f64 = 55.0;
}

const GAMUT: Gamut = Gamut::Srgb;

/// The palette only.
pub fn generate(m: &MonetPalettes, mode: Mode) -> Palette {
    generate_report(m, mode).palette
}

/// The palette as a theme named `"wallpaper"`.
pub fn wallpaper_theme(m: &MonetPalettes, mode: Mode) -> Theme {
    Theme { name: "wallpaper".into(), palette: generate(m, mode) }
}

/// Serialise to colors.toml text (OKLCH values).
pub fn to_toml(p: &Palette) -> String {
    p.to_toml()
}

/// Fraction of the true gamut edge used as "the edge", so that serialised
/// (6-decimal) values stay in gamut and reload to the same 8-bit sRGB.
const EDGE: f64 = 0.9999;

fn edge(l: f64, h: f64) -> f64 {
    max_chroma(l, h, GAMUT) * EDGE
}

/// Move chroma `t` of the way from `c` to the gamut edge. Achromatic input
/// (noise hue) is returned unchanged so gray stays gray.
fn push(c: Oklch, t: f64) -> Oklch {
    if c.c < ACHROMATIC {
        return Oklch { c: 0.0, h: 0.0, ..c };
    }
    let edge = edge(c.l, c.h);
    Oklch { c: c.c + (edge - c.c).max(0.0) * t, ..c }
}

fn with_l(c: Oklch, l: f64) -> Oklch {
    Oklch { l: l.clamp(0.0, 1.0), ..c }
}

pub fn generate_report(m: &MonetPalettes, mode: Mode) -> Generated {
    let dark = mode == Mode::Dark;
    let (n1, n2, a1) = (&m.neutral1, &m.neutral2, &m.accent1);

    // Neutrals.
    let (background, dark_background, darker_background, lighter_background);
    let (foreground, bright_foreground, light_foreground, dark_foreground, muted, selection, accent);
    if dark {
        background = n1.tone(900);
        dark_background = with_l(background, background.l - 0.03);
        darker_background = with_l(background, background.l - 0.06);
        lighter_background = n2.tone(800);
        foreground = n1.tone(100);
        bright_foreground = n1.tone(50);
        light_foreground = n2.tone(200);
        dark_foreground = n2.tone(400);
        muted = n2.tone(700);
        selection = a1.tone(700);
        accent = push(a1.tone(200), 0.85);
    } else {
        background = n1.tone(10);
        dark_background = n1.tone(50);
        darker_background = n1.tone(100);
        lighter_background = n2.tone(50);
        foreground = n1.tone(800);
        bright_foreground = n1.tone(900);
        light_foreground = n2.tone(700);
        dark_foreground = n2.tone(500);
        muted = n2.tone(300);
        selection = a1.tone(100);
        accent = push(a1.tone(600), 0.85);
    }

    // Named colours: canonical hue, Monet's lightness and vividness.
    let base = a1.tone(if dark { 300 } else { 600 });
    let vivid = (base.c / max_chroma(base.l, base.h, GAMUT).max(1e-6)).clamp(0.0, 1.0);
    let frac = 0.9 + 0.1 * vivid;
    let named = |h: f64, dl: f64, frac: f64| {
        let l = (base.l + dl).clamp(0.25, 0.92);
        Oklch::new(l, edge(l, h) * frac, h)
    };
    // Bright variants sit at the gamut edge and differ by L: lighter on a
    // dark background; on a light one darker (as light terminal schemes do),
    // which keeps them distinct and raises rather than lowers contrast.
    let (bl, bc) = if dark { (0.08, 1.0) } else { (-0.09, 1.0) };
    let yl = if dark { 0.10 } else { 0.06 };

    let mut p = Palette {
        mode,
        accent,
        selection,
        muted,
        background,
        dark_background,
        darker_background,
        lighter_background,
        foreground,
        dark_foreground,
        light_foreground,
        bright_foreground,
        red: named(hue::RED, 0.0, frac),
        yellow: named(hue::YELLOW, yl, frac),
        orange: named(hue::ORANGE, 0.06, frac),
        green: named(hue::GREEN, 0.02, frac),
        cyan: named(hue::CYAN, 0.02, frac),
        blue: named(hue::BLUE, 0.0, frac),
        magenta: named(hue::MAGENTA, 0.0, frac),
        brown: named(hue::BROWN, if dark { -0.15 } else { -0.08 }, 0.55),
        bright_red: named(hue::RED, bl, bc),
        bright_yellow: named(hue::YELLOW, yl + bl, bc),
        bright_green: named(hue::GREEN, 0.02 + bl, bc),
        bright_cyan: named(hue::CYAN, 0.02 + bl, bc),
        bright_blue: named(hue::BLUE, bl, bc),
        bright_magenta: named(hue::MAGENTA, bl, bc),
    };

    let mut adjustments = Vec::new();
    let dir = if dark { 1.0 } else { -1.0 };
    let text_bgs = [p.background, p.lighter_background];
    let bg = [p.background];
    macro_rules! enforce {
        ($bgs:expr, $min:expr; $($f:ident),*) => {$(
            if let Some(a) = enforce(stringify!($f), p.$f, &$bgs, $min, dir) {
                p.$f = a.to;
                adjustments.push(a);
            }
        )*};
    }
    enforce!(text_bgs, TEXT_MIN; foreground, bright_foreground, light_foreground);
    // text_dim draws on the search box (lighter_background) too; accent
    // (work badge) and yellow (match highlight) are drawn as small text.
    enforce!(text_bgs, TEXT_MIN; dark_foreground, accent, yellow);
    enforce!(bg, GRAPHIC_MIN; red, orange, green, cyan, blue, magenta, brown,
        bright_red, bright_yellow, bright_green, bright_cyan, bright_blue, bright_magenta);

    Generated { palette: p, adjustments }
}

fn min_ratio(c: Oklch, bgs: &[Oklch]) -> f64 {
    bgs.iter().map(|b| c.contrast(*b)).fold(f64::INFINITY, f64::min)
}

/// Step only L (toward `dir` first, then the other way) until `c` reaches
/// `min` against every bg. H is kept; C is kept unless the gamut at the new
/// L cannot hold it.
fn enforce(field: &'static str, c: Oklch, bgs: &[Oklch], min: f64, dir: f64) -> Option<Adjustment> {
    let before = min_ratio(c, bgs);
    if before >= min {
        return None;
    }
    let adjust = |l: f64| Oklch::new(l, c.c.min(edge(l, c.h)), c.h);
    let found = [dir, -dir].into_iter().find_map(|d| {
        (1..=500).map(|i| c.l + d * 0.002 * i as f64).take_while(|l| (0.0..=1.0).contains(l)).map(adjust).find(|x| min_ratio(*x, bgs) >= min)
    });
    // Unreachable for sane backgrounds; fall back to the extreme.
    let to = found.unwrap_or_else(|| Oklch::new(if dir > 0.0 { 1.0 } else { 0.0 }, 0.0, c.h));
    Some(Adjustment { field, from: c, to, min_ratio: min, ratio_before: before, ratio_after: min_ratio(to, bgs) })
}

#[cfg(test)]
mod tests;
