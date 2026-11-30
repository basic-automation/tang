//! Feed reader typography and reading themes (docs/design/feed-reading.md).
//!
//! The reading font and reading theme are an explicit, reader-only override:
//! launcher chrome keeps the Tang ramp and the wallpaper theme. Faces ship
//! gzip-compressed inside the library (the `.so` is stored uncompressed in the
//! APK) and are inflated and registered only the first time they are used.

use std::io::Read;

use launcher_theme::{contrast_ratio, Rgb};

/// Reading face. `Tang` is today's DM Mono (already registered at launch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Tang,
    Serif,
    Sans,
    Hyperlegible,
    Dyslexic,
}

impl Face {
    pub const ALL: [Face; 5] = [Face::Tang, Face::Serif, Face::Sans, Face::Hyperlegible, Face::Dyslexic];

    /// Family name as written in each face's `name` table (ID 1).
    pub fn family(self) -> &'static str {
        match self {
            Face::Tang => "DM Mono",
            Face::Serif => "Literata",
            Face::Sans => "Inter",
            Face::Hyperlegible => "Atkinson Hyperlegible Next",
            Face::Dyslexic => "OpenDyslexic",
        }
    }

    /// Whether the face ships a real Bold (DM Mono is Regular only).
    pub fn has_bold(self) -> bool {
        self != Face::Tang
    }

    /// The face's font files, inflated (Regular, Bold). Empty for `Tang`.
    pub fn font_data(self) -> Vec<Vec<u8>> {
        let gz: &[&[u8]] = match self {
            Face::Tang => &[],
            Face::Serif => &[LITERATA_R, LITERATA_B],
            Face::Sans => &[INTER_R, INTER_B],
            Face::Hyperlegible => &[ATKINSON_R, ATKINSON_B],
            Face::Dyslexic => &[DYSLEXIC_R, DYSLEXIC_B],
        };
        gz.iter()
            .filter_map(|b| {
                let mut out = Vec::with_capacity(b.len() * 2);
                flate2::read::GzDecoder::new(*b).read_to_end(&mut out).ok().map(|_| out)
            })
            .collect()
    }
}

static LITERATA_R: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Literata-Regular.ttf.gz"));
static LITERATA_B: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Literata-Bold.ttf.gz"));
static INTER_R: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Inter-Regular.ttf.gz"));
static INTER_B: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Inter-Bold.ttf.gz"));
static ATKINSON_R: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/AtkinsonHyperlegibleNext-Regular.ttf.gz"));
static ATKINSON_B: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/AtkinsonHyperlegibleNext-Bold.ttf.gz"));
static DYSLEXIC_R: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/OpenDyslexic-Regular.ttf.gz"));
static DYSLEXIC_B: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/OpenDyslexic-Bold.ttf.gz"));

/// Reading theme preset. `Wallpaper` follows the wallpaper theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Palette {
    Wallpaper,
    Paper,
    Sepia,
    Dusk,
    Night,
}

/// Reader colours for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub bg: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub link: Rgb,
    pub code: Rgb,
}

pub const BODY_MIN: f64 = 7.0;
pub const DIM_MIN: f64 = 4.5;

impl Palette {
    pub const ALL: [Palette; 5] = [Palette::Wallpaper, Palette::Paper, Palette::Sepia, Palette::Dusk, Palette::Night];

    /// Fixed preset colours; `None` for `Wallpaper` (see [`wallpaper_colors`]).
    pub fn preset(self) -> Option<Colors> {
        let k = |bg, text, dim, link, code| Some(Colors { bg: Rgb(bg), text: Rgb(text), dim: Rgb(dim), link: Rgb(link), code: Rgb(code) });
        match self {
            Palette::Wallpaper => None,
            Palette::Paper => k(0xFBFAF7, 0x1F1E1C, 0x5C5850, 0x1A56A0, 0xEEECE6),
            Palette::Sepia => k(0xF4ECD8, 0x3B2F20, 0x6B5A42, 0x8A3A12, 0xE8DDC4),
            Palette::Dusk => k(0x2B2A33, 0xE6E1D6, 0xB3ADA0, 0x9DC1FF, 0x38373F),
            Palette::Night => k(0x000000, 0xC9C5BC, 0x8F8A80, 0x8FB5F0, 0x16161A),
        }
    }

    /// Colours for this preset, or the wallpaper theme's held to [`BODY_MIN`].
    pub fn colors(self, wall: Colors) -> Colors {
        self.preset().unwrap_or_else(|| wallpaper_colors(wall))
    }
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round().clamp(0.0, 255.0) as u32;
    Rgb((ch(a.r(), b.r()) << 16) | (ch(a.g(), b.g()) << 8) | ch(a.b(), b.b()))
}

/// Linear blend of two colour sets, `k` in 0..=1 (the theme cross-fade).
pub fn lerp(a: Colors, b: Colors, k: f32) -> Colors {
    let k = k.clamp(0.0, 1.0);
    Colors { bg: mix(a.bg, b.bg, k), text: mix(a.text, b.text, k), dim: mix(a.dim, b.dim, k), link: mix(a.link, b.link, k), code: mix(a.code, b.code, k) }
}

/// Follow-wallpaper reader colours: the theme's own, with the solid reader
/// backdrop nudged toward black or white (whichever the text contrasts with)
/// until body text clears [`BODY_MIN`] and dim text [`DIM_MIN`].
pub fn wallpaper_colors(wall: Colors) -> Colors {
    let away = if contrast_ratio(wall.text, Rgb(0)) >= contrast_ratio(wall.text, Rgb(0xFFFFFF)) { Rgb(0) } else { Rgb(0xFFFFFF) };
    let mut bg = wall.bg;
    let mut k = 0.0;
    while k < 1.0 && (contrast_ratio(wall.text, bg) < BODY_MIN || contrast_ratio(wall.dim, bg) < DIM_MIN) {
        k += 0.05;
        bg = mix(wall.bg, away, k);
    }
    // A backdrop pushed all the way to black/white can still leave a dark dim (Tokyo
    // Night): walk dim toward the body text until it clears DIM_MIN as well.
    let mut dim = wall.dim;
    let mut d = 0.0;
    while d < 1.0 && contrast_ratio(dim, bg) < DIM_MIN {
        d += 0.05;
        dim = mix(wall.dim, wall.text, d);
    }
    let code = mix(bg, wall.text, 0.08);
    // The accent was picked for the wallpaper, not this backdrop: walk it toward the body
    // text (which clears 7:1 here) until links clear DIM_MIN too.
    let mut link = wall.link;
    let mut j = 0.0;
    while j < 1.0 && contrast_ratio(link, bg) < DIM_MIN {
        j += 0.05;
        link = mix(wall.link, wall.text, j);
    }
    Colors { bg, dim, code, link, ..wall }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_themes_contrast() {
        for p in Palette::ALL {
            let Some(k) = p.preset() else { continue };
            assert!(contrast_ratio(k.text, k.bg) >= BODY_MIN, "{p:?} body {}", contrast_ratio(k.text, k.bg));
            assert!(contrast_ratio(k.dim, k.bg) >= DIM_MIN, "{p:?} dim");
            assert!(contrast_ratio(k.link, k.bg) >= DIM_MIN, "{p:?} link {}", contrast_ratio(k.link, k.bg));
            assert!(contrast_ratio(k.text, k.code) >= DIM_MIN, "{p:?} code");
        }
    }

    #[test]
    fn wallpaper_reader_clears_body_contrast() {
        for name in launcher_theme::builtin_names() {
            let t = launcher_theme::builtin(name).unwrap();
            let wall = Colors { bg: t.bg(), text: t.text(), dim: t.text_dim(), link: t.accent(), code: t.surface() };
            let k = Palette::Wallpaper.colors(wall);
            assert!(contrast_ratio(k.text, k.bg) >= BODY_MIN, "{name}: {}", contrast_ratio(k.text, k.bg));
            assert!(contrast_ratio(k.dim, k.bg) >= DIM_MIN, "{name} dim");
            assert!(contrast_ratio(k.link, k.bg) >= DIM_MIN, "{name} link {}", contrast_ratio(k.link, k.bg));
            assert!(contrast_ratio(k.text, k.code) >= DIM_MIN, "{name} code");
        }
        // A pale accent on a light page is darkened until links read.
        let pale = Colors { bg: Rgb(0xF2F2F2), text: Rgb(0x202020), dim: Rgb(0x555555), link: Rgb(0xFFE8A0), code: Rgb(0xE0E0E0) };
        let k = wallpaper_colors(pale);
        assert!(contrast_ratio(k.link, k.bg) >= DIM_MIN, "pale link {}", contrast_ratio(k.link, k.bg));
        // A deliberately weak pair is pushed to 7:1 too.
        let weak = Colors { bg: Rgb(0x777777), text: Rgb(0xEEEEEE), dim: Rgb(0xCCCCCC), link: Rgb(0xFFFF00), code: Rgb(0x666666) };
        let k = wallpaper_colors(weak);
        assert!(contrast_ratio(k.text, k.bg) >= BODY_MIN);
    }

    #[test]
    fn every_face_inflates_and_names_its_family() {
        for f in Face::ALL {
            let data = f.font_data();
            if f == Face::Tang {
                assert!(data.is_empty());
                continue;
            }
            assert_eq!(data.len(), 2, "{f:?}");
            for d in &data {
                let face = ttf_parser::Face::parse(d, 0).expect("parses");
                let fam = face.names().into_iter().find(|n| n.name_id == ttf_parser::name_id::FAMILY && n.is_unicode()).and_then(|n| n.to_string());
                assert_eq!(fam.as_deref(), Some(f.family()), "{f:?}");
                assert!(face.glyph_index('g').is_some() && face.glyph_index('é').is_some());
            }
        }
    }

    /// Advances of a sample line, per em, straight from each face's hmtx (what cosmic-text /
    /// harfrust lay out glyph for glyph). Catches a broken build: units-per-em mismatch, zeroed or
    /// garbage hmtx, or padded side bearings. The upstream OpenDyslexic 0.91 CFF build pads every
    /// letter with 0.153 em each side and a 0.85 em space ("R e a d   y o u r"); the v2.001 TTF
    /// we ship sits at ~0.07 em per side and a 0.39 em space.
    #[test]
    fn sample_advances_are_sane_per_em() {
        let sample = "Read your way";
        for f in Face::ALL.into_iter().filter(|f| *f != Face::Tang) {
            for d in f.font_data() {
                let face = ttf_parser::Face::parse(&d, 0).expect("parses");
                let em = face.units_per_em() as f32;
                assert!((256.0..=4096.0).contains(&em), "{f:?} upem {em}");
                let mut total = 0.0;
                for ch in sample.chars() {
                    let g = face.glyph_index(ch).unwrap_or_else(|| panic!("{f:?} lacks {ch:?}"));
                    let adv = face.glyph_hor_advance(g).expect("hmtx") as f32 / em;
                    let lim = if ch == ' ' { 0.15..=0.6 } else { 0.3..=1.1 };
                    assert!(lim.contains(&adv), "{f:?} {ch:?} advance {adv} em");
                    if let Some(bb) = face.glyph_bounding_box(g) {
                        let ink = (bb.x_max - bb.x_min) as f32 / em;
                        let lsb = face.glyph_hor_side_bearing(g).unwrap_or(0) as f32 / em;
                        assert!(ink <= adv + 0.05 && lsb.abs() <= 0.12 && adv - ink - lsb <= 0.12 && adv - ink <= 0.22, "{f:?} {ch:?} adv {adv} ink {ink} lsb {lsb}");
                    }
                    total += adv;
                }
                let per = total / sample.chars().count() as f32;
                assert!((0.4..=0.9).contains(&per), "{f:?} mean advance {per} em");
            }
        }
    }
}
