use super::*;
use tang_theme::{Oklch, Rgb};

fn hue_dist(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// A synthetic Monet set: OKLCH ramps, for tests without the desktop feature.
fn synthetic(h: f64, c: f64) -> MonetPalettes {
    let ramp = |h: f64, c: f64| {
        TonalPalette(TONES.map(|n| {
            let l = 1.0 - n as f64 / 1000.0;
            let col = Oklch::new(l, c, h).clamp_chroma(Gamut::Srgb);
            0xff00_0000 | col.to_rgb().0
        }))
    };
    MonetPalettes {
        accent1: ramp(h, c),
        accent2: ramp(h, c / 3.0),
        accent3: ramp(h + 60.0, c / 2.0),
        neutral1: ramp(h, 0.01),
        neutral2: ramp(h, 0.02),
    }
}

fn check_aa(p: &Palette, ctx: &str) {
    for (name, c) in [("foreground", p.foreground), ("bright_foreground", p.bright_foreground), ("light_foreground", p.light_foreground)] {
        for (bn, b) in [("background", p.background), ("lighter_background", p.lighter_background)] {
            let r = tang_theme::contrast_ratio(c.to_rgb(), b.to_rgb());
            assert!(r >= TEXT_MIN, "{ctx}: {name} vs {bn} = {r:.2}");
        }
    }
    // Match highlight on the results card (surface).
    let r = tang_theme::contrast_ratio(p.yellow.to_rgb(), p.lighter_background.to_rgb());
    assert!(r >= TEXT_MIN, "{ctx}: yellow vs lighter_background = {r:.2}");
    let r = tang_theme::contrast_ratio(p.dark_foreground.to_rgb(), p.background.to_rgb());
    assert!(r >= TEXT_MIN, "{ctx}: dark_foreground = {r:.2}");
    for (name, c) in p.colors() {
        if matches!(name, "accent") || NAMED.iter().any(|(n, _)| *n == name) {
            let r = tang_theme::contrast_ratio(c.to_rgb(), p.background.to_rgb());
            assert!(r >= GRAPHIC_MIN, "{ctx}: {name} = {r:.2}");
        }
    }
}

#[test]
fn gray_accent_stays_gray() {
    let gray = |l0: u32| TonalPalette(TONES.map(|n| {
        let v = (255 - (n as u32 * 255 / 1000)).min(255) ^ l0;
        0xff00_0000 | v << 16 | v << 8 | v
    }));
    let m = MonetPalettes { accent1: gray(0), accent2: gray(0), accent3: gray(0), neutral1: gray(0), neutral2: gray(0) };
    for mode in [Mode::Dark, Mode::Light] {
        let p = generate(&m, mode);
        assert!(p.accent.c < ACHROMATIC, "{mode:?}: {:?}", p.accent);
        assert!(Rgb(0x808080).to_oklch().c < ACHROMATIC || Rgb(0x808080).to_oklch().h == 0.0);
        check_aa(&p, &format!("gray {mode:?}"));
    }
}

#[test]
fn toml_round_trips_to_same_srgb() {
    for h in (0..360).step_by(5) {
        for c in [0.0, 0.05, 0.2] {
            for mode in [Mode::Dark, Mode::Light] {
                let p = generate(&synthetic(h as f64, c), mode);
                let q = tang_theme::Theme::parse("x", &to_toml(&p)).unwrap().palette;
                for ((n, a), (_, b)) in p.colors().into_iter().zip(q.colors()) {
                    assert_eq!(a.to_rgb(), b.to_rgb(), "h{h} c{c} {mode:?} {n}");
                }
            }
        }
    }
}

const NAMED: [(&str, f64); 14] = [
    ("red", hue::RED), ("yellow", hue::YELLOW), ("orange", hue::ORANGE), ("green", hue::GREEN),
    ("cyan", hue::CYAN), ("blue", hue::BLUE), ("magenta", hue::MAGENTA), ("brown", hue::BROWN),
    ("bright_red", hue::RED), ("bright_yellow", hue::YELLOW), ("bright_green", hue::GREEN),
    ("bright_cyan", hue::CYAN), ("bright_blue", hue::BLUE), ("bright_magenta", hue::MAGENTA),
];

fn check_hues(p: &Palette, ctx: &str) {
    let colors = p.colors();
    for (name, h) in NAMED {
        let c = colors.iter().find(|(n, _)| *n == name).unwrap().1;
        assert!(hue_dist(c.h, h) < 1e-9, "{ctx}: stored {name} hue {}", c.h);
        assert!(c.in_gamut(Gamut::Srgb), "{ctx}: {name} out of gamut {c:?}");
        let rendered = c.to_rgb().to_oklch();
        if rendered.c > 0.03 {
            assert!(hue_dist(rendered.h, h) < 8.0, "{ctx}: rendered {name} hue {} want {h}", rendered.h);
        }
    }
}

#[test]
fn tone_lookup() {
    let m = synthetic(250.0, 0.1);
    assert_eq!(m.neutral1.tone(0).to_rgb(), Rgb(0xffffff));
    assert_eq!(m.neutral1.tone(1000).to_rgb(), Rgb(0));
    assert!(m.accent1.tone(100).l > m.accent1.tone(900).l);
}

#[test]
#[should_panic]
fn bad_tone_panics() {
    synthetic(0.0, 0.1).accent1.tone(150);
}

#[test]
fn aa_and_hue_identity_for_synthetic_inputs() {
    for h in 0..360 {
        for c in [0.02, 0.12, 0.3] {
            for mode in [Mode::Dark, Mode::Light] {
                let g = generate_report(&synthetic(h as f64, c), mode);
                let ctx = format!("h{h} c{c} {mode:?}");
                assert_eq!(g.palette.mode, mode);
                check_aa(&g.palette, &ctx);
                check_hues(&g.palette, &ctx);
                for a in &g.adjustments {
                    assert!(hue_dist(a.from.h, a.to.h) < 1e-9, "{ctx}: {a:?}");
                    assert!(a.ratio_after >= a.min_ratio && a.ratio_before < a.min_ratio, "{ctx}: {a:?}");
                }
            }
        }
    }
}

#[test]
fn adjustments_only_move_l_keep_chroma_when_gamut_allows() {
    // A mid-grey-ish light-mode background forces fixes.
    let mut m = synthetic(30.0, 0.15);
    m.neutral1.0[1] = 0xffb0b0b0; // tone 10 -> background
    let g = generate_report(&m, Mode::Light);
    assert!(!g.adjustments.is_empty());
    for a in &g.adjustments {
        let cap = edge(a.to.l, a.to.h, Gamut::Srgb);
        assert!((a.to.c - a.from.c.min(cap)).abs() < 1e-9, "{a:?}");
        assert!(a.to.l < a.from.l, "light mode darkens: {a:?}");
    }
    check_aa(&g.palette, "grey bg");
}

#[test]
fn named_colors_pushed_toward_gamut_edge() {
    let full = Options { vibrance: Vibrance::Fixed(1.0), hue_shift: 0.0, ..Options::default() };
    let p = generate_with(&synthetic(250.0, 0.2), Mode::Dark, &full, None);
    for c in [p.bright_red, p.bright_green, p.bright_blue] {
        let edge = max_chroma(c.l, c.h, Gamut::Srgb);
        assert!(c.c > 0.95 * edge, "{c:?} edge {edge}");
    }
    let b = p.bright_red;
    assert!(b.l >= p.red.l, "bright is lighter");
}

#[test]
fn dark_light_structure() {
    let m = synthetic(140.0, 0.12);
    let d = generate(&m, Mode::Dark);
    assert!(d.background.l < 0.3 && d.foreground.l > 0.8);
    assert!(d.darker_background.l < d.dark_background.l && d.dark_background.l < d.background.l);
    let l = generate(&m, Mode::Light);
    assert!(l.background.l > 0.9 && l.foreground.l < 0.4);
    assert_eq!(wallpaper_theme(&m, Mode::Light).name, "wallpaper");
}

#[test]
fn toml_round_trip() {
    for mode in [Mode::Dark, Mode::Light] {
        let p = generate(&synthetic(10.0, 0.2), mode);
        let text = to_toml(&p);
        let t = Theme::parse("wallpaper", &text).unwrap();
        for ((k, a), (_, b)) in p.colors().into_iter().zip(t.palette.colors()) {
            assert_eq!(a.to_rgb(), b.to_rgb(), "{k}");
        }
        check_aa(&t.palette, "reparsed");
    }
}

#[cfg(feature = "desktop")]
mod desktop_tests {
    use super::*;

    #[test]
    fn seed_palettes_look_like_monet() {
        let m = desktop::from_seed(0x4285f4);
        assert_eq!(m.accent1.tone(0).to_rgb(), Rgb(0xffffff));
        assert_eq!(m.accent1.tone(1000).to_rgb(), Rgb(0));
        let a = m.accent1.tone(500);
        assert!(hue_dist(a.h, Rgb(0x4285f4).to_oklch().h) < 15.0, "{a:?}");
        assert!(m.neutral1.tone(500).c < a.c / 3.0);
    }

    #[test]
    fn aa_for_many_seeds() {
        for h in 0..360 {
            for (l, c) in [(0.6, 0.15), (0.45, 0.05), (0.8, 0.25)] {
                let seed = Oklch::new(l, c, h as f64).to_rgb().0;
                let m = desktop::from_seed(seed);
                for mode in [Mode::Dark, Mode::Light] {
                    let p = generate(&m, mode);
                    let ctx = format!("seed {seed:06x} {mode:?}");
                    check_aa(&p, &ctx);
                    check_hues(&p, &ctx);
                }
            }
        }
    }

    #[test]
    fn seed_from_pixels_finds_dominant_color() {
        let mut px = vec![[20u8, 160, 60]; 900];
        px.extend(vec![[240u8, 240, 240]; 100]);
        let seed = desktop::seed_from_pixels(&px);
        let h = Rgb(seed).to_oklch().h;
        assert!(hue_dist(h, Rgb(0x14a03c).to_oklch().h) < 20.0, "{seed:06x}");
    }

    #[test]
    fn from_argb_decodes_android_order() {
        // Tone index i of palette p = 0xFF000000 | p<<16 | i  (alpha set, as getColor returns).
        let v: Vec<i32> = (0..5u32).flat_map(|p| (0..13u32).map(move |i| (0xff00_0000 | p << 16 | i) as i32)).collect();
        let m = MonetPalettes::from_argb(&v).unwrap();
        assert_eq!(m.accent1.0[0], 0xff00_0000);
        assert_eq!(m.accent2.0[12], 0xff01_000c);
        assert_eq!(m.accent3.0[5], 0xff02_0005);
        assert_eq!(m.neutral1.0[1], 0xff03_0001);
        assert_eq!(m.neutral2.0[12], 0xff04_000c);
        // Alpha is ignored when reading a tone.
        assert_eq!(m.neutral2.tone(1000).to_rgb(), tang_theme::Rgb(0x04000c));
        assert_eq!(m.to_argb(), v);
        assert!(MonetPalettes::from_argb(&v[..64]).is_none());
        assert!(MonetPalettes::from_argb(&[]).is_none());
    }

    #[test]
    fn from_argb_generates_both_modes() {
        let m = desktop::from_seed(0x4285f4);
        let back = MonetPalettes::from_argb(&m.to_argb()).unwrap();
        assert_eq!(back, m);
        assert_eq!(wallpaper_theme(&back, Mode::Dark).palette.mode, Mode::Dark);
        assert_eq!(wallpaper_theme(&back, Mode::Light).palette.mode, Mode::Light);
    }
}

/// Every keyboard label/surface pair from [`KeyboardPalette`] clears WCAG AA
/// (>= 4.5:1) for every synthetic preset in both light and dark modes.
#[test]
fn keyboard_palette_key_pairs_reach_wcag_aa_for_all_presets() {
    for h in (0..360).step_by(30) {
        for c in [0.02, 0.12, 0.3] {
            for mode in [Mode::Dark, Mode::Light] {
                let palette = generate(&synthetic(h as f64, c), mode);
                let kb = KeyboardPalette::from(palette);
                let ctx = format!("h{} c{} {mode:?}", h, c);
                for (pair_name, label, surface) in &kb.key_pairs() {
                    let label_rgb = label.to_rgb();
                    let surface_rgb = surface.to_rgb();
                    let r = tang_theme::contrast_ratio(label_rgb, surface_rgb);
                    assert!(
                        r >= 4.5,
                        "{ctx}: {pair_name} label {label} vs surface {surface} = {r:.3} (need >= 4.5)"
                    );
                }
            }
        }
    }
}

fn mean_named_chroma(p: &Palette) -> f64 {
    let cs: Vec<f64> = p.colors().into_iter().filter(|(n, _)| NAMED.iter().any(|(m, _)| m == n)).map(|(_, c)| c.c).collect();
    cs.iter().sum::<f64>() / cs.len() as f64
}

#[test]
fn auto_vibrance_mapping() {
    assert!((auto_vibrance(0.0) - AUTO_MIN).abs() < 1e-12);
    assert!((auto_vibrance(0.5) - 1.0).abs() < 1e-12);
    assert!(auto_vibrance(0.05) < auto_vibrance(0.15));
    assert_eq!(Vibrance::Fixed(3.0).resolve(0.0), 1.0);
    assert_eq!(Vibrance::Fixed(f64::NAN).resolve(0.0), 1.0);
}

#[test]
fn fixed_vibrance_extremes() {
    let m = synthetic(250.0, 0.12);
    for mode in [Mode::Dark, Mode::Light] {
        let full = generate_report_with(&m, mode, &Options { vibrance: Vibrance::Fixed(1.0), hue_shift: 0.0, ..Options::default() }, None);
        assert_eq!(full.vibrance, 1.0);
        // Fixed(1.0): every bright named colour is at the gamut edge (AA moves
        // only L, keeping C unless the gamut shrinks).
        for c in [full.palette.bright_red, full.palette.bright_green, full.palette.bright_blue, full.palette.red] {
            assert!(c.c > 0.95 * max_chroma(c.l, c.h, Gamut::Srgb), "{mode:?} {c:?}");
        }
        check_aa(&full.palette, "fixed 1.0");
        let zero = generate_with(&m, mode, &Options { vibrance: Vibrance::Fixed(0.0), hue_shift: 0.0, ..Options::default() }, None);
        for (n, h) in NAMED {
            let c = zero.colors().into_iter().find(|(x, _)| *x == n).unwrap().1;
            assert!(c.c < 0.005, "{mode:?} {n} {c:?}");
            assert!(hue_dist(c.h, h) < 1e-9);
        }
        check_aa(&zero, "fixed 0.0");
    }
}

#[test]
fn hue_shift_moves_toward_seed_bounded() {
    let m = synthetic(250.0, 0.12);
    let seed = Oklch::new(0.6, 0.15, 250.0).to_rgb().0;
    let p = generate_with(&m, Mode::Dark, &Options { vibrance: Vibrance::Auto, hue_shift: 8.0, ..Options::default() }, Some(seed));
    let seed_h = Rgb(seed).to_oklch().h;
    for (n, h) in NAMED {
        let c = p.colors().into_iter().find(|(x, _)| *x == n).unwrap().1;
        let moved = hue_dist(c.h, h);
        assert!(moved <= 8.0 + 1e-9, "{n} moved {moved}");
        assert!(hue_dist(c.h, seed_h) <= hue_dist(h, seed_h) + 1e-9, "{n} moved away from seed");
    }
    // Huge requests are clamped; a grey seed shifts nothing.
    let p = generate_with(&m, Mode::Dark, &Options { vibrance: Vibrance::Auto, hue_shift: 90.0, ..Options::default() }, Some(seed));
    assert!(hue_dist(p.red.h, hue::RED) <= MAX_HUE_SHIFT + 1e-9);
    let p = generate_with(&m, Mode::Dark, &Options { vibrance: Vibrance::Auto, hue_shift: 15.0, ..Options::default() }, Some(0x808080));
    assert!(hue_dist(p.red.h, hue::RED) < 1e-9);
    check_aa(&p, "hue shift");
}

#[test]
fn options_deserialize() {
    let o: Options = toml::from_str("").unwrap();
    assert_eq!(o, Options::default());
    let o: Options = toml::from_str("vibrance = \"auto\"\nhue_shift = 8").unwrap();
    assert_eq!(o, Options { vibrance: Vibrance::Auto, hue_shift: 8.0, ..Options::default() });
    let o: Options = toml::from_str("vibrance = 0.7").unwrap();
    assert_eq!(o.vibrance, Vibrance::Fixed(0.7));
    assert!(toml::from_str::<Options>("vibrance = 1.5").is_err());
    for bad in ["nan", "inf", "-1", "21"] {
        assert!(toml::from_str::<Options>(&format!("hue_shift = {bad}")).is_err(), "{bad}");
    }
    assert!(toml::from_str::<Options>("vibrance = \"loud\"").is_err());
    assert!(toml::from_str::<Options>("vibrancy = 1").is_err());
    assert_eq!(toml::from_str::<Options>("gamut = \"p3\"").unwrap().gamut, Gamut::DisplayP3);
    assert_eq!(toml::from_str::<Options>("gamut = \"Display-P3\"").unwrap().gamut, Gamut::DisplayP3);
    assert_eq!(toml::from_str::<Options>("gamut = \"srgb\"").unwrap().gamut, Gamut::Srgb);
    assert!(toml::from_str::<Options>("gamut = \"rec2020\"").is_err());
}

#[test]
fn p3_palette_is_wider_and_aa_on_p3_bytes() {
    for (h, c) in [(145.0, 0.2), (27.0, 0.15), (260.0, 0.1)] {
        let m = synthetic(h, c);
        for mode in [Mode::Dark, Mode::Light] {
            let o = |gamut| Options { vibrance: Vibrance::Fixed(1.0), gamut, ..Options::default() };
            let s = generate_report_with(&m, mode, &o(Gamut::Srgb), None).palette;
            let p = generate_report_with(&m, mode, &o(Gamut::DisplayP3), None).palette;
            // P3 green/red edges are well beyond sRGB's.
            assert!(p.green.c > s.green.c + 0.02, "{mode:?} green {} vs {}", p.green.c, s.green.c);
            assert!(p.red.c > s.red.c, "{mode:?} red {} vs {}", p.red.c, s.red.c);
            assert!(!p.green.in_gamut(Gamut::Srgb) && p.green.in_gamut(Gamut::DisplayP3));
            let tb = [p.background, p.lighter_background];
            for f in [p.foreground, p.bright_foreground, p.light_foreground, p.dark_foreground, p.accent, p.yellow] {
                assert!(min_ratio(f, &tb, Gamut::DisplayP3) >= TEXT_MIN, "{mode:?} {f}");
            }
            for (n, f) in [p.red, p.orange, p.green, p.cyan, p.blue, p.magenta, p.brown, p.bright_red, p.bright_green].into_iter().enumerate() {
                assert!(f.contrast_in(p.background, Gamut::DisplayP3) >= GRAPHIC_MIN, "{mode:?} #{n} {f}");
            }
        }
    }
}

#[test]
fn auto_grey_dominant_caps_vibrance() {
    // Grey dominant colour with a vivid red detail: lifted, but capped.
    let m = synthetic(27.0, 0.15);
    let seeds = WallpaperSeeds { primary: Some(0x808080), secondary: Some(0xff0000), tertiary: None };
    let g = generate_report_seeds(&m, Mode::Dark, &Options::default(), &seeds);
    assert!(g.vibrance > AUTO_MIN && g.vibrance <= AUTO_GREY_MAX, "{}", g.vibrance);
    let only = generate_report_seeds(&m, Mode::Dark, &Options::default(), &WallpaperSeeds { primary: Some(0x808080), ..Default::default() });
    assert!((only.vibrance - AUTO_MIN).abs() < 1e-12);
}

#[cfg(feature = "desktop")]
mod vibrance_seeds {
    use super::*;

    #[test]
    fn grey_seed_is_calmer_than_vivid_seed() {
        for mode in [Mode::Dark, Mode::Light] {
            let o = Options::default();
            let grey = generate_report_with(&desktop::from_seed(0xccd1e8), mode, &o, Some(0xccd1e8));
            let vivid = generate_report_with(&desktop::from_seed(0xff8800), mode, &o, Some(0xff8800));
            let (g, v) = (mean_named_chroma(&grey.palette), mean_named_chroma(&vivid.palette));
            assert!(g < 0.65 * v, "{mode:?}: grey {g:.3} vivid {v:.3}");
            // Light mode needs L <= ~0.55 for 4.5:1 on a near-white bg, where
            // sRGB orange tops out near C 0.13; dark mode can reach 0.15+.
            let min_c = if mode == Mode::Dark { 0.15 } else { 0.12 };
            assert!(vivid.palette.accent.c >= min_c, "{mode:?}: accent {:?}", vivid.palette.accent);
            let monet = desktop::from_seed(0xff8800).accent1.tone(if mode == Mode::Dark { 200 } else { 600 });
            assert!(vivid.palette.accent.c > monet.c + 0.01, "{mode:?}: not above Monet {monet:?}");
            assert!((vivid.palette.accent.h - Rgb(0xff8800).to_oklch().h).abs() < 15.0);
            check_aa(&grey.palette, "grey seed");
            check_aa(&vivid.palette, "vivid seed");
        }
    }

    #[test]
    fn aa_for_many_seeds_and_options() {
        for h in (0..360).step_by(7) {
            for (l, c) in [(0.6, 0.15), (0.45, 0.03), (0.8, 0.25)] {
                let seed = Oklch::new(l, c, h as f64).to_rgb().0;
                let m = desktop::from_seed(seed);
                for vib in [Vibrance::Auto, Vibrance::Fixed(0.0), Vibrance::Fixed(0.5), Vibrance::Fixed(1.0)] {
                    for mode in [Mode::Dark, Mode::Light] {
                        let p = generate_with(&m, mode, &Options { vibrance: vib, hue_shift: 0.0, ..Options::default() }, Some(seed));
                        let ctx = format!("seed {seed:06x} {vib:?} {mode:?}");
                        check_aa(&p, &ctx);
                        check_hues(&p, &ctx);
                    }
                }
            }
        }
    }
}


#[test]
fn neutrals_follow_wallpaper_hue() {
    use tang_theme::Rgb;
    // Vivid magenta seed: surfaces and text must carry its hue, not grey.
    let seed = 0xc020c0u32;
    let m = crate::desktop::from_seed(seed);
    for mode in [tang_theme::Mode::Dark, tang_theme::Mode::Light] {
        let p = crate::generate_with(&m, mode, &crate::Options::default(), Some(seed));
        let sh = Rgb(seed).to_oklch().h;
        for (name, c) in [("background", p.background), ("lighter_background", p.lighter_background), ("foreground", p.foreground)] {
            assert!(c.c > 0.015, "{mode:?} {name} still grey: {c:?}");
            // Only the background follows the primary seed; other roles take
            // their own wallpaper colour (see roles_take_hues_from_...).
            if name == "background" {
                let d = ((c.h - sh + 180.0).rem_euclid(360.0) - 180.0).abs();
                assert!(d < 25.0, "{mode:?} {name} hue {} far from seed {}", c.h, sh);
            }
        }
    }
    // Grey seed keeps neutrals neutral.
    let grey = 0x808080u32;
    let m = crate::desktop::from_seed(grey);
    let p = crate::generate_with(&m, tang_theme::Mode::Dark, &crate::Options::default(), Some(grey));
    assert!(p.background.c < 0.03, "{:?}", p.background);
}


#[test]
fn roles_take_hues_from_different_wallpaper_colours() {
    use tang_theme::Rgb;
    // Blue-dominant wallpaper with teal secondary and orange tertiary.
    let (p1, p2, p3) = (0x1a2a80u32, 0x20a0a0u32, 0xe08020u32);
    let m = crate::desktop::from_seed(p1);
    let seeds = crate::WallpaperSeeds { primary: Some(p1), secondary: Some(p2), tertiary: Some(p3) };
    let hd = |a: f64, b: f64| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs();
    for mode in [tang_theme::Mode::Dark, tang_theme::Mode::Light] {
        let g = crate::generate_report_seeds(&m, mode, &crate::Options::default(), &seeds);
        let p = g.palette;
        let (h1, h2, h3) = (Rgb(p1).to_oklch().h, Rgb(p2).to_oklch().h, Rgb(p3).to_oklch().h);
        assert!(hd(p.background.h, h1) < 15.0, "{mode:?} bg {} vs primary {}", p.background.h, h1);
        assert!(hd(p.lighter_background.h, h2) < 15.0, "{mode:?} surface {} vs secondary {}", p.lighter_background.h, h2);
        assert!(hd(p.foreground.h, h3) < 15.0, "{mode:?} text {} vs tertiary {}", p.foreground.h, h3);
        // Most chromatic of the three (orange here) drives the accent.
        let most = [p1, p2, p3].into_iter().map(|c| Rgb(c).to_oklch()).max_by(|a, b| a.c.total_cmp(&b.c)).unwrap();
        assert!(hd(p.accent.h, most.h) < 15.0, "{mode:?} accent {} vs {}", p.accent.h, most.h);
        assert!(hd(p.background.h, p.lighter_background.h) > 30.0, "bg and surface should differ");
    }
}

/// Phase 3.7 F: the match highlight on the (opaque) results card reaches AA
/// with the shipped margin for every synthetic wallpaper in both modes.
#[test]
fn highlight_on_results_card_reaches_aa_with_margin() {
    for h in (0..360).step_by(10) {
        for c in [0.0, 0.05, 0.12, 0.2] {
            for mode in [Mode::Dark, Mode::Light] {
                let p = generate(&synthetic(h as f64, c), mode);
                let r = tang_theme::contrast_ratio(p.yellow.to_rgb(), p.lighter_background.to_rgb());
                assert!(r >= TEXT_MIN + AA_MARGIN, "h{h} c{c} {mode:?}: yellow vs surface = {r:.3}");
            }
        }
    }
}
