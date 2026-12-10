//! Omarchy `colors.toml` palettes generated from Android Monet (Material
//! You) tonal palettes, built in OKLCH.
//!
//! * Backgrounds and foregrounds come from the neutral palettes, accent and
//!   selection from `accent1`.
//! * Named colours keep their identity: hue is fixed to a canonical OKLCH
//!   hue (red stays red), lightness is borrowed from `accent1`, and chroma
//!   is `vibrance x` the [`Options::gamut`] edge at that L/H (see [`Vibrance`]).
//! * The accent keeps the seed hue; its chroma is at least `vibrance x` the
//!   gamut edge, so a vivid seed gives a vivid accent rather than Monet's
//!   capped TonalSpot pastel.
//! * WCAG 2.1 AA is then enforced by moving only L (H fixed, C kept as far
//!   as the gamut allows); every move is reported in [`Adjustment`]s.
//!
//! Contrast rules (checked on the rendered 8-bit bytes of [`Options::gamut`]:
//! sRGB by default, Display-P3 when the app renders P3):
//! * `foreground`, `bright_foreground`, `light_foreground` vs `background`
//!   and `lighter_background`: >= 4.5:1.
//! * `accent` and all named colours vs `background`: >= 3:1.
//! * `dark_foreground` (`Theme::text_dim()`, secondary text) vs
//!   `background`: >= 4.5:1, since the launcher renders real text with it.
//! * `muted`, `selection` and the background shades are exempt by design:
//!   they are meant to recede.
//!
//! Near-neutral (achromatic) input stays neutral: chroma is never pushed
//! from a colour whose C is below [`tang_theme::ACHROMATIC`], whose hue
//! is meaningless.
//!
//! No Android deps. The `desktop` feature adds [`desktop`] to make
//! Monet-like input from a seed colour or an image.

use tang_theme::{max_chroma, ACHROMATIC, Gamut, Mode, Oklch, Palette, Theme};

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
        tang_theme::Rgb(self.0[i] & 0x00ff_ffff).to_oklch()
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
    /// The vibrance actually used (resolved from [`Vibrance::Auto`]).
    pub vibrance: f64,
}

/// How far named colours and the accent are pushed toward the gamut edge.
/// In TOML: `vibrance = "auto"` or a number in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Vibrance {
    /// From the seed's OKLCH chroma, see [`auto_vibrance`].
    #[default]
    Auto,
    /// Fraction of the gamut edge (clamped to `0.0..=1.0`). `1.0` is the
    /// old edge behaviour, `0.0` near-greys.
    Fixed(f64),
}

impl Vibrance {
    /// The vibrance to use for a seed of OKLCH chroma `seed_c`.
    pub fn resolve(self, seed_c: f64) -> f64 {
        match self {
            Vibrance::Auto => auto_vibrance(seed_c),
            Vibrance::Fixed(v) if v.is_finite() => v.clamp(0.0, 1.0),
            Vibrance::Fixed(_) => 1.0,
        }
    }
}

impl std::str::FromStr for Vibrance {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        if s.eq_ignore_ascii_case("auto") {
            return Ok(Vibrance::Auto);
        }
        match s.parse::<f64>() {
            Ok(v) if (0.0..=1.0).contains(&v) => Ok(Vibrance::Fixed(v)),
            _ => Err(format!("vibrance must be \"auto\" or 0.0..=1.0, got {s:?}")),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Vibrance {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Num(f64),
            Str(String),
        }
        match Raw::deserialize(d)? {
            Raw::Num(v) if (0.0..=1.0).contains(&v) => Ok(Vibrance::Fixed(v)),
            Raw::Num(v) => Err(serde::de::Error::custom(format!("vibrance must be 0.0..=1.0, got {v}"))),
            Raw::Str(s) => s.parse().map_err(serde::de::Error::custom),
        }
    }
}

/// Seed chroma below which `Auto` gives the minimum vibrance (greys and
/// near-greys such as a charcoal-blue photo, C ~0.01).
pub const AUTO_CHROMA_LO: f64 = 0.03;
/// Seed chroma at and above which `Auto` gives full vibrance. Typical
/// saturated primaries sit at 0.13..0.25 (dark saturated greens/blues are
/// the low end: OKLCH chroma shrinks with L), so they get full vibrance.
pub const AUTO_CHROMA_HI: f64 = 0.13;
/// `Auto` vibrance for a grey seed.
pub const AUTO_MIN: f64 = 0.35;
/// Weight of the most chromatic secondary/tertiary wallpaper colour in the
/// effective `Auto` chroma, so a vivid detail on a muted dominant colour
/// still counts, but less than the dominant colour itself.
pub const AUTO_DETAIL_WEIGHT: f64 = 0.6;
/// `Auto` ceiling when the dominant (primary) wallpaper colour is grey
/// (C < [`AUTO_CHROMA_LO`]): no neon named colours on a grey UI, however
/// vivid a small detail is.
pub const AUTO_GREY_MAX: f64 = 0.6;
/// Upper bound for [`Options::hue_shift`], so red stays red.
pub const MAX_HUE_SHIFT: f64 = 20.0;

/// Seed OKLCH chroma [`AUTO_CHROMA_LO`]..[`AUTO_CHROMA_HI`] mapped linearly
/// to vibrance [`AUTO_MIN`]..1.0 (clamped), monotonic non-decreasing.
/// Mapping (rounded): C <= 0.03 grey -> 0.35; C 0.05..0.08 pastel ->
/// 0.48..0.68; C 0.10 muted -> 0.80; C >= 0.13 saturated -> 1.0.
/// E.g. #ccd1e8 (C~0.04) -> 0.42, #1c6412 (C~0.13) -> 1.0,
/// #ff8800 (C~0.18) -> 1.0.
///
/// [`generate_report_seeds`] feeds it [`auto_chroma`] of all known
/// wallpaper colours and caps it at [`AUTO_GREY_MAX`] when the dominant
/// colour is grey.
pub fn auto_vibrance(seed_c: f64) -> f64 {
    let t = ((seed_c - AUTO_CHROMA_LO) / (AUTO_CHROMA_HI - AUTO_CHROMA_LO)).clamp(0.0, 1.0);
    AUTO_MIN + (1.0 - AUTO_MIN) * t
}

/// Effective seed chroma for `Auto`: the dominant colour's chroma, or
/// [`AUTO_DETAIL_WEIGHT`] x the most chromatic other wallpaper colour,
/// whichever is larger.
pub fn auto_chroma(primary_c: f64, others_c: &[f64]) -> f64 {
    others_c.iter().fold(primary_c, |a, &c| a.max(AUTO_DETAIL_WEIGHT * c))
}

/// Generation options; the `[palette]` table of config.toml.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub vibrance: Vibrance,
    /// Max degrees named colours' hues move toward the seed hue (0 = off,
    /// at most [`MAX_HUE_SHIFT`]; other values are rejected when parsed).
    /// Ignored for an achromatic seed.
    #[serde(deserialize_with = "de_hue_shift")]
    pub hue_shift: f64,
    /// Output gamut the palette is generated for: chroma edges (named
    /// colours, accent, tints) and every AA check use it. Pass
    /// `Gamut::DisplayP3` when the window renders P3 (`display_gamut`
    /// resolved to p3); AA is then checked on the P3-encoded bytes.
    /// TOML: `gamut = "srgb" | "p3"` (also `"display-p3"`).
    #[serde(deserialize_with = "de_gamut")]
    pub gamut: Gamut,
}

/// Parse `srgb` / `p3` / `display-p3` (case-insensitive).
pub fn parse_gamut(s: &str) -> Result<Gamut, String> {
    match s.to_ascii_lowercase().as_str() {
        "srgb" => Ok(Gamut::Srgb),
        "p3" | "display-p3" | "displayp3" => Ok(Gamut::DisplayP3),
        _ => Err(format!("gamut must be \"srgb\" or \"p3\", got {s:?}")),
    }
}

fn de_gamut<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Gamut, D::Error> {
    parse_gamut(&<String as serde::Deserialize>::deserialize(d)?).map_err(serde::de::Error::custom)
}

fn de_hue_shift<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = <f64 as serde::Deserialize>::deserialize(d)?;
    if v.is_finite() && (0.0..=MAX_HUE_SHIFT).contains(&v) {
        Ok(v)
    } else {
        Err(serde::de::Error::custom(format!("hue_shift must be 0..={MAX_HUE_SHIFT}, got {v}")))
    }
}

impl Default for Options {
    fn default() -> Self {
        Options { vibrance: Vibrance::Auto, hue_shift: 0.0, gamut: Gamut::Srgb }
    }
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

/// The palette only.
pub fn generate(m: &MonetPalettes, mode: Mode) -> Palette {
    generate_report(m, mode).palette
}

/// The palette only, with options and an optional seed colour.
pub fn generate_with(m: &MonetPalettes, mode: Mode, opts: &Options, seed: Option<u32>) -> Palette {
    generate_report_with(m, mode, opts, seed).palette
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

fn edge(l: f64, h: f64, g: Gamut) -> f64 {
    max_chroma(l, h, g) * EDGE
}

fn with_l(c: Oklch, l: f64) -> Oklch {
    Oklch { l: l.clamp(0.0, 1.0), ..c }
}

/// [`generate_report_with`] with default [`Options`] and no seed.
pub fn generate_report(m: &MonetPalettes, mode: Mode) -> Generated {
    generate_report_with(m, mode, &Options::default(), None)
}

/// Generate with options. `seed` (0xRRGGBB, alpha ignored) is the colour the
/// Monet palettes were made from (on Android: `WallpaperColors.getPrimaryColor()`).
/// It drives [`Vibrance::Auto`] and hue harmony. Android's default TonalSpot
/// style fixes accent1's chroma whatever the seed, so without a seed `Auto`
/// falls back to accent1 tone 500 and is roughly constant (about 0.6).
/// Neutral tint strength (OKLCH chroma at vibrance 1.0) per role.
const NEUTRAL_TINT_BG: f64 = 0.045;
const NEUTRAL_TINT_SURFACE: f64 = 0.06;
const NEUTRAL_TINT_TEXT: f64 = 0.025;
const LIGHT_SURFACE_MAX_L: f64 = 0.95;

pub fn generate_report_with(m: &MonetPalettes, mode: Mode, opts: &Options, seed: Option<u32>) -> Generated {
    generate_report_seeds(m, mode, opts, &WallpaperSeeds { primary: seed, secondary: None, tertiary: None })
}

/// The wallpaper's own colours (on Android: `WallpaperColors` primary /
/// secondary / tertiary, 0xRRGGBB). Each UI role takes its hue from a
/// different one, so the theme isn't a single-hue wash:
/// background ← primary (dominant), surfaces ← secondary,
/// text ← tertiary, accent/selection ← the most chromatic of the three.
/// Missing colours fall back to Monet's accent2 / accent3 hues.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WallpaperSeeds {
    pub primary: Option<u32>,
    pub secondary: Option<u32>,
    pub tertiary: Option<u32>,
}

pub fn generate_report_seeds(m: &MonetPalettes, mode: Mode, opts: &Options, seeds: &WallpaperSeeds) -> Generated {
    let dark = mode == Mode::Dark;
    let g = opts.gamut;
    let edge = |l: f64, h: f64| edge(l, h, g);
    let (n1, n2, a1) = (&m.neutral1, &m.neutral2, &m.accent1);
    let ok = |s: Option<u32>| s.map(|s| tang_theme::Rgb(s & 0x00ff_ffff).to_oklch());
    let seed = ok(seeds.primary).unwrap_or_else(|| a1.tone(500));
    // Per-role hue sources; None = keep neutral.
    let chroma_hue = |c: Oklch| (c.c >= ACHROMATIC).then_some(c.h);
    let hue_bg = chroma_hue(seed);
    let hue_surface = ok(seeds.secondary).and_then(chroma_hue).or_else(|| chroma_hue(m.accent2.tone(500))).or(hue_bg);
    let hue_text = ok(seeds.tertiary).and_then(chroma_hue).or_else(|| chroma_hue(m.accent3.tone(500))).or(hue_bg);
    // Accent: the most colourful wallpaper colour, so it pops.
    let accent_src = [ok(seeds.primary), ok(seeds.secondary), ok(seeds.tertiary)]
        .into_iter()
        .flatten()
        .filter(|c| c.c >= ACHROMATIC)
        .max_by(|a, b| a.c.total_cmp(&b.c));
    let v = match opts.vibrance {
        Vibrance::Auto => {
            let others: Vec<f64> = [ok(seeds.secondary), ok(seeds.tertiary)].into_iter().flatten().map(|c| c.c).collect();
            let v = auto_vibrance(auto_chroma(seed.c, &others));
            if seed.c < AUTO_CHROMA_LO { v.min(AUTO_GREY_MAX) } else { v }
        }
        fixed => fixed.resolve(seed.c),
    };
    let hue_shift = if opts.hue_shift.is_finite() { opts.hue_shift.clamp(0.0, MAX_HUE_SHIFT) } else { 0.0 };
    // Shift a canonical hue toward the seed hue by at most `hue_shift` degrees.
    let harmonize = |h: f64| {
        if seed.c < ACHROMATIC || hue_shift == 0.0 {
            return h;
        }
        let d = (seed.h - h + 180.0).rem_euclid(360.0) - 180.0;
        (h + d.clamp(-hue_shift, hue_shift)).rem_euclid(360.0)
    };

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
        selection = retarget(a1.tone(700), accent_src);
        accent = vivid_accent(retarget(a1.tone(200), accent_src), v, 0.62, 0.90, g);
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
        selection = retarget(a1.tone(100), accent_src);
        accent = vivid_accent(retarget(a1.tone(600), accent_src), v, 0.35, 0.55, g);
    }
    // Tint every neutral (backgrounds, surfaces, text) toward the wallpaper's
    // hue so the whole UI reads as derived from it, not just the accent.
    // Monet neutrals are nearly grey (chroma ~0.01) for any wallpaper.
    // Strength scales with vibrance; achromatic seeds stay neutral.
    let tint = |x: Oklch, k: f64, hue: Option<f64>| -> Oklch {
        let Some(h) = hue else { return x };
        // Near-white has no chroma headroom in sRGB; pull light surfaces
        // down a touch so the tint can show.
        let l = if !dark && k != NEUTRAL_TINT_TEXT { x.l.min(LIGHT_SURFACE_MAX_L) } else { x.l };
        let c = (k * v).max(x.c).min(edge(l, h) * 0.9);
        Oklch::new(l, c, h)
    };
    let (background, dark_background, darker_background) =
        (tint(background, NEUTRAL_TINT_BG, hue_bg), tint(dark_background, NEUTRAL_TINT_BG, hue_bg), tint(darker_background, NEUTRAL_TINT_BG, hue_bg));
    let lighter_background = tint(lighter_background, NEUTRAL_TINT_SURFACE, hue_surface);
    let muted = tint(muted, NEUTRAL_TINT_SURFACE, hue_surface);
    let (foreground, bright_foreground, light_foreground, dark_foreground) = (
        tint(foreground, NEUTRAL_TINT_TEXT, hue_text),
        tint(bright_foreground, NEUTRAL_TINT_TEXT, hue_text),
        tint(light_foreground, NEUTRAL_TINT_TEXT, hue_text),
        tint(dark_foreground, NEUTRAL_TINT_TEXT, hue_text),
    );

    // Selection: same hue as the accent, Monet L, chroma raised consistently
    // but kept at half the accent's share so it still recedes.
    let selection = if selection.c < ACHROMATIC {
        selection
    } else {
        Oklch { c: selection.c.max(0.5 * v * edge(selection.l, selection.h)), ..selection }
    };

    // Named colours: canonical hue (optionally nudged toward the seed),
    // Monet's lightness, chroma = vibrance x gamut edge.
    let base = a1.tone(if dark { 300 } else { 600 });
    let frac = v;
    let named = |h: f64, dl: f64, frac: f64| {
        let h = harmonize(h);
        let l = (base.l + dl).clamp(0.25, 0.92);
        Oklch::new(l, edge(l, h) * frac, h)
    };
    // Bright variants share the vibrance and differ by L: lighter on a
    // dark background; on a light one darker (as light terminal schemes do),
    // which keeps them distinct and raises rather than lowers contrast.
    let (bl, bc) = if dark { (0.08, v) } else { (-0.09, v) };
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
        brown: named(hue::BROWN, if dark { -0.15 } else { -0.08 }, 0.55 * v),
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
            if let Some(a) = enforce(stringify!($f), p.$f, &$bgs, $min, dir, g) {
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

    Generated { palette: p, adjustments, vibrance: v }
}

/// Accent: Monet's hue and (as a floor) chroma; L pulled from Monet's tone
/// toward the hue's chroma cusp (within the mode's `[lo, hi]` text-friendly
/// window) by `v`, then chroma raised to `v x` the gamut edge there.
/// Achromatic input stays grey.
/// Monet's tone (L, C) moved to the hue of `src`, the chosen wallpaper colour.
fn retarget(tone: Oklch, src: Option<Oklch>) -> Oklch {
    match src {
        Some(s) if tone.c >= ACHROMATIC || s.c >= ACHROMATIC => Oklch::new(tone.l, tone.c.max(ACHROMATIC * 2.0), s.h),
        _ => tone,
    }
}

fn vivid_accent(monet: Oklch, v: f64, lo: f64, hi: f64, g: Gamut) -> Oklch {
    let edge = |l: f64, h: f64| edge(l, h, g);
    if monet.c < ACHROMATIC {
        return Oklch { c: 0.0, h: 0.0, ..monet };
    }
    let h = monet.h;
    let cusp = (0..=100).map(|i| i as f64 / 100.0).fold((0.5, 0.0), |b, l| {
        let c = max_chroma(l, h, g);
        if c > b.1 { (l, c) } else { b }
    }).0;
    let l = monet.l + (cusp.clamp(lo, hi) - monet.l) * v;
    let c = monet.c.min(edge(l, h)).max(v * edge(l, h));
    Oklch::new(l, c, h)
}

/// Keyboard-relevant subset of the palette, derived from an existing
/// [`Palette`] after its WCAG AA corrections.
///
/// Every field maps to a single palette role that has already been
/// contrast-checked by [`generate_report`] etc. — no second colour
/// system. The [`key_pairs`](Self::key_pairs) method returns every
/// key-surface/label-colour pair so drivers can build their colour map
/// and tests can assert WCAG AA.
///
/// WCAG AA = contrast ratio >= 4.5:1 (normal-size text,
/// [`tang_theme::contrast_ratio`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyboardPalette {
    /// Keyboard overall background (behind the keys).
    pub background: Oklch,
    /// Regular key-cap surface.
    pub key_cap: Oklch,
    /// Regular key-cap label.
    pub key_label: Oklch,
    /// Accent (modifier/action) key-cap surface.
    pub key_cap_accent: Oklch,
    /// Accent key-cap label.
    pub key_label_accent: Oklch,
}

impl KeyboardPalette {
    /// Build from a [`Palette`], repairing any key-label pair that fails
    /// WCAG AA (>= 4.5:1) by trying alternative label colours in order of
    /// preference: the palette's `foreground`, `bright_foreground` and
    /// `dark_foreground`, then black/white extremes.
    ///
    /// * Regular key: surface = `lighter_background`, label = `foreground`
    ///   (pre-checked by [`generate_report`]).
    /// * Accent key: surface = `accent`, label chosen to contrast.
    pub fn from_palette(p: &Palette) -> Self {
        // Regular pair — foreground is already WCAG AA-checked against
        // lighter_background by generate_report.
        let key_label = p.foreground;
        let key_cap = p.lighter_background;

        // Accent pair — the accent surface may be too light (dark mode)
        // or too dark (light mode) for a single label colour.  Try label
        // candidates in preference order until one passes WCAG AA.
        let key_cap_accent = p.accent;
        // Try palette label colours first (they preserve hue), then pure
        // black and white as fallbacks.  Black/white always pass WCAG AA
        // against any surface because contrast_ratio(0|1, surface) >= 4.5
        // for all sane surface luminance (the accent's gamut-mapped L is
        // at least ~0.08 away from either extreme).
        let candidates = [p.foreground, p.bright_foreground, p.dark_foreground,
            Oklch::new(0.0, 0.0, 0.0), Oklch::new(1.0, 0.0, 0.0)];
        let key_label_accent = candidates.into_iter().find(|&c| {
            tang_theme::contrast_ratio(c.to_rgb(), key_cap_accent.to_rgb()) >= 4.5
        }).unwrap_or(candidates[0]);

        Self { background: p.background, key_cap, key_label, key_cap_accent, key_label_accent }
    }

    /// Every key-cap surface paired with its label colour, as
    /// `(pair_name, label_colour, surface_colour)`.
    ///
    /// Drivers iterate these to build their keyboard colour maps; tests
    /// assert each pair passes WCAG AA (>= 4.5:1).
    pub fn key_pairs(&self) -> Vec<(&'static str, Oklch, Oklch)> {
        vec![
            ("regular", self.key_label, self.key_cap),
            ("accent", self.key_label_accent, self.key_cap_accent),
        ]
    }
}

impl From<Palette> for KeyboardPalette {
    /// Convenience delegating to [`from_palette`](Self::from_palette).
    fn from(p: Palette) -> Self {
        Self::from_palette(&p)
    }
}

/// Lowest WCAG ratio of `c` against `bgs`, on the bytes `g` will show.
pub fn min_ratio(c: Oklch, bgs: &[Oklch], g: Gamut) -> f64 {
    bgs.iter().map(|b| c.contrast_in(*b, g)).fold(f64::INFINITY, f64::min)
}

/// Step only L (toward `dir` first, then the other way) until `c` reaches
/// `min` against every bg. H is kept; C is kept unless the gamut at the new
/// L cannot hold it.
/// Headroom over the WCAG minimum, so the pair still clears it after the
/// colour is re-quantized to another gamut's 8-bit grid (Display-P3 output).
pub const AA_MARGIN: f64 = 0.05;

fn enforce(field: &'static str, c: Oklch, bgs: &[Oklch], min: f64, dir: f64, g: Gamut) -> Option<Adjustment> {
    let min_ratio = |c: Oklch, bgs: &[Oklch]| min_ratio(c, bgs, g);
    let before = min_ratio(c, bgs);
    let target = min + AA_MARGIN;
    if before >= target {
        return None;
    }
    let adjust = |l: f64| Oklch::new(l, c.c.min(edge(l, c.h, g)), c.h);
    let found = [dir, -dir].into_iter().find_map(|d| {
        (1..=500).map(|i| c.l + d * 0.002 * i as f64).take_while(|l| (0.0..=1.0).contains(l)).map(adjust).find(|x| min_ratio(*x, bgs) >= target)
    });
    // Unreachable for sane backgrounds; fall back to the extreme.
    let to = found.unwrap_or_else(|| Oklch::new(if dir > 0.0 { 1.0 } else { 0.0 }, 0.0, c.h));
    Some(Adjustment { field, from: c, to, min_ratio: target, ratio_before: before, ratio_after: min_ratio(to, bgs) })
}

#[cfg(test)]
mod tests;
