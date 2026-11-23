use super::*;
use launcher_theme::{Oklch, Rgb};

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
            let r = launcher_theme::contrast_ratio(c.to_rgb(), b.to_rgb());
            assert!(r >= TEXT_MIN, "{ctx}: {name} vs {bn} = {r:.2}");
        }
    }
    let r = launcher_theme::contrast_ratio(p.dark_foreground.to_rgb(), p.background.to_rgb());
    assert!(r >= TEXT_MIN, "{ctx}: dark_foreground = {r:.2}");
    for (name, c) in p.colors() {
        if matches!(name, "accent") || NAMED.iter().any(|(n, _)| *n == name) {
            let r = launcher_theme::contrast_ratio(c.to_rgb(), p.background.to_rgb());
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
                let q = launcher_theme::Theme::parse("x", &to_toml(&p)).unwrap().palette;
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
        let cap = edge(a.to.l, a.to.h);
        assert!((a.to.c - a.from.c.min(cap)).abs() < 1e-9, "{a:?}");
        assert!(a.to.l < a.from.l, "light mode darkens: {a:?}");
    }
    check_aa(&g.palette, "grey bg");
}

#[test]
fn named_colors_pushed_toward_gamut_edge() {
    let p = generate(&synthetic(250.0, 0.2), Mode::Dark);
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
        assert_eq!(m.neutral2.tone(1000).to_rgb(), launcher_theme::Rgb(0x04000c));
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
