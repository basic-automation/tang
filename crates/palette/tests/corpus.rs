//! Auto-vibrance corpus: synthetic wallpapers (plus Omarchy backgrounds when
//! present on the desktop) through seed extraction and generation, in both
//! gamuts and both modes. Run with `--nocapture` to see the report table.
#![cfg(feature = "desktop")]

use launcher_theme::{Gamut, Mode, Oklch, Rgb};
use tang_palette::{auto_vibrance, desktop, generate_report_seeds, min_ratio, Options, WallpaperSeeds, GRAPHIC_MIN, TEXT_MIN};

const W: usize = 96;
const H: usize = 64;

/// Tiny deterministic PRNG (xorshift), so the corpus never changes.
struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn px(c: Oklch) -> [u8; 3] {
    let Rgb(v) = c.to_rgb();
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn image(f: impl Fn(f64, f64, &mut Rng) -> Oklch, seed: u64) -> Vec<[u8; 3]> {
    let mut r = Rng(seed);
    (0..W * H).map(|i| px(f((i % W) as f64 / W as f64, (i / W) as f64 / H as f64, &mut r))).collect()
}

/// Expected Auto behaviour class of a wallpaper.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Class {
    Grey,
    Pastel,
    Saturated,
    /// Grey dominant colour with vivid details: lifted, but capped.
    GreyDominant,
    Any,
}

fn corpus() -> Vec<(&'static str, Class, Vec<[u8; 3]>)> {
    let lin = |a: f64, b: f64, t: f64| a + (b - a) * t;
    vec![
        ("grey-gradient", Class::Grey, image(|x, y, _| Oklch::new(lin(0.2, 0.9, (x + y) / 2.0), 0.0, 0.0), 1)),
        ("grey-noise", Class::Grey, image(|_, _, r| Oklch::new(0.3 + 0.5 * r.f(), 0.004 * r.f(), 360.0 * r.f()), 2)),
        ("charcoal-blue", Class::Grey, image(|x, _, r| Oklch::new(0.25 + 0.1 * x + 0.03 * r.f(), 0.012, 250.0), 3)),
        ("pastel-pink-lavender", Class::Pastel, image(|x, y, _| Oklch::new(0.86, 0.06, lin(350.0, 300.0, (x + y) / 2.0)), 4)),
        ("pastel-mint-peach", Class::Pastel, image(|x, _, _| if x < 0.5 { Oklch::new(0.9, 0.05, 165.0) } else { Oklch::new(0.88, 0.06, 55.0) }, 5)),
        ("pastel-sky-noise", Class::Pastel, image(|_, y, r| Oklch::new(0.82 + 0.08 * y, 0.05 + 0.02 * r.f(), 230.0 + 20.0 * r.f()), 6)),
        ("rainbow-gradient", Class::Saturated, image(|x, _, _| Oklch::new(0.7, 0.3, 360.0 * x).clamp_chroma(Gamut::Srgb), 7)),
        ("sunset-photo", Class::Saturated, image(|_, y, r| {
            let h = lin(30.0, 330.0 - 360.0, y).rem_euclid(360.0) + 15.0 * (r.f() - 0.5);
            Oklch::new(0.45 + 0.3 * (1.0 - y) + 0.08 * r.f(), 0.17 + 0.05 * r.f(), h).clamp_chroma(Gamut::Srgb)
        }, 8)),
        ("two-tone-orange-blue", Class::Saturated, image(|x, y, _| {
            if ((x * 8.0) as i32 + (y * 6.0) as i32) % 3 == 0 { Rgb(0xe6781e).to_oklch() } else { Rgb(0x1e46a0).to_oklch() }
        }, 9)),
        ("neon-on-black", Class::GreyDominant, image(|x, y, _| {
            let d = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt();
            if (d * 20.0).fract() < 0.15 { Rgb(if x < 0.5 { 0xff00ff } else { 0x00ffff }).to_oklch() } else { Oklch::new(0.12, 0.0, 0.0) }
        }, 10)),
        ("jungle-photo", Class::Saturated, image(|_, _, r| Oklch::new(0.35 + 0.35 * r.f(), 0.12 + 0.08 * r.f(), 135.0 + 25.0 * r.f()).clamp_chroma(Gamut::Srgb), 11)),
        ("muted-forest", Class::Any, image(|x, _, r| Oklch::new(0.4 + 0.2 * x, 0.05 + 0.02 * r.f(), 140.0), 12)),
    ]
}

/// Omarchy theme backgrounds, if this machine has them (read-only).
fn omarchy() -> Vec<std::path::PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut out = Vec::new();
    for root in [format!("{home}/.config/omarchy/themes"), "/usr/share/omarchy/themes".into()] {
        let Ok(themes) = std::fs::read_dir(root) else { continue };
        for t in themes.flatten() {
            let Ok(files) = std::fs::read_dir(t.path().join("backgrounds")) else { continue };
            for f in files.flatten() {
                let p = f.path();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

/// Generate in every gamut x mode, assert AA on the bytes that gamut shows,
/// and print one report row per gamut/mode.
fn check(name: &str, seed: u32, ws: WallpaperSeeds) -> f64 {
    let seed_c = Rgb(ws.primary.unwrap()).to_oklch().c;
    let mut v_out = 0.0;
    for gamut in [Gamut::Srgb, Gamut::DisplayP3] {
        for mode in [Mode::Dark, Mode::Light] {
            let opts = Options { gamut, ..Options::default() };
            let g = generate_report_seeds(&desktop::from_seed(seed), mode, &opts, &ws);
            let p = &g.palette;
            v_out = g.vibrance;
            let tb = [p.background, p.lighter_background];
            let ctx = format!("{name} {gamut:?} {mode:?}");
            for (f, c) in [("foreground", p.foreground), ("bright_foreground", p.bright_foreground), ("light_foreground", p.light_foreground), ("dark_foreground", p.dark_foreground), ("accent", p.accent), ("yellow", p.yellow)] {
                let r = min_ratio(c, &tb, gamut);
                assert!(r >= TEXT_MIN, "{ctx}: {f} {r:.2}");
            }
            for (f, c) in p.colors() {
                if matches!(f, "red" | "orange" | "green" | "cyan" | "blue" | "magenta" | "brown" | "bright_red" | "bright_yellow" | "bright_green" | "bright_cyan" | "bright_blue" | "bright_magenta") {
                    let r = c.contrast_in(p.background, gamut);
                    assert!(r >= GRAPHIC_MIN, "{ctx}: {f} {r:.2}");
                }
            }
            println!(
                "{name:<24} {} {:<4} C={seed_c:.3} v={:.2} {:<5} | accent {} C={:.3} {:.1}:1 | bg {} C={:.3} | surface {} | text {} {:.1}:1",
                Rgb(ws.primary.unwrap()),
                if gamut == Gamut::Srgb { "srgb" } else { "p3" },
                g.vibrance,
                if mode == Mode::Dark { "dark" } else { "light" },
                p.accent.to_rgb_in(gamut),
                p.accent.c,
                p.accent.contrast_in(p.background, gamut),
                p.background.to_rgb_in(gamut),
                p.background.c,
                p.lighter_background.to_rgb_in(gamut),
                p.foreground.to_rgb_in(gamut),
                p.foreground.contrast_in(p.background, gamut),
            );
        }
    }
    v_out
}

#[test]
fn synthetic_corpus_classes_and_aa() {
    for (name, class, pixels) in corpus() {
        let seed = desktop::seed_from_pixels(&pixels);
        let ws = desktop::wallpaper_seeds_from_pixels(&pixels);
        let c = Rgb(ws.primary.unwrap()).to_oklch().c;
        let v = check(name, seed, ws);
        match class {
            Class::Grey => assert!(v <= 0.40, "{name}: grey wallpaper (seed C {c:.3}) got vibrance {v:.2}"),
            Class::Pastel => assert!((0.40..=0.80).contains(&v), "{name}: pastel (seed C {c:.3}) got vibrance {v:.2}"),
            Class::Saturated => assert!(v >= 0.90, "{name}: saturated (seed C {c:.3}) got vibrance {v:.2}"),
            Class::GreyDominant => assert!(v > 0.40 && v <= tang_palette::AUTO_GREY_MAX, "{name}: grey-dominant (seed C {c:.3}) got vibrance {v:.2}"),
            Class::Any => {}
        }
    }
}

/// Slow in debug (image decode); run with `--ignored` (ideally `--release`).
#[test]
#[ignore]
fn omarchy_backgrounds_aa() {
    let files = omarchy();
    if files.is_empty() {
        eprintln!("no Omarchy backgrounds on this machine; skipped");
        return;
    }
    for f in files {
        let Ok((seed, ws)) = desktop::analyze_image(&f) else { continue };
        let name = format!("{}/{}", f.parent().and_then(|p| p.parent()).and_then(|p| p.file_name()).unwrap().to_string_lossy(), f.file_name().unwrap().to_string_lossy());
        let name: String = name.chars().take(24).collect();
        check(&name, seed, ws);
    }
}

#[test]
fn auto_vibrance_monotonic_in_seed_chroma() {
    let mut last = 0.0;
    for i in 0..=400 {
        let v = auto_vibrance(i as f64 * 0.001);
        assert!(v >= last - 1e-12, "not monotonic at C={}", i as f64 * 0.001);
        assert!((0.0..=1.0).contains(&v));
        last = v;
    }
    // And through the whole pipeline: seeds at one hue, rising chroma.
    let mut last = 0.0;
    for i in 0..=30 {
        let seed = Oklch::new(0.6, i as f64 * 0.01, 30.0).clamp_chroma(Gamut::Srgb).to_rgb().0;
        let g = generate_report_seeds(&desktop::from_seed(seed), Mode::Dark, &Options::default(), &WallpaperSeeds { primary: Some(seed), ..Default::default() });
        assert!(g.vibrance >= last - 1e-9, "seed {} vibrance {} < {last}", Rgb(seed), g.vibrance);
        last = g.vibrance;
    }
}
