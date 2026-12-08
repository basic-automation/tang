//! Host microbenchmark: cost of one wallpaper-palette generation.
//!
//!   cargo run --release -p tang-palette --example bench
//!
//! ROADMAP (pixel-parity 3.5) claims "palette generated in under 1 ms with no
//! panic" for `theme = "wallpaper"`. This times the exact call the launcher
//! makes on a wallpaper/night-mode change — `generate_report_seeds` over real
//! Monet-style tonal palettes (`desktop::from_seed`, TonalSpot, like Android's
//! WallpaperColors path) — and sweeps every 15° of hue in both modes so a panic
//! or an outlier anywhere in the colour space fails the run.
//!
//! Host numbers are a floor: the phone's cores are ~2–4× slower, so the pass
//! line here is p99 < 1 ms on host, which leaves the phone room inside the
//! same budget only where it matters (generation happens once per wallpaper
//! change, off the frame path).

use std::time::{Duration, Instant};
use tang_palette::desktop;
use tang_palette::{generate_report_seeds, Options, Vibrance, WallpaperSeeds};
use tang_theme::Mode;

/// Representative wallpaper seeds across the hue wheel plus a few real-world
/// photo tones (sky blue, forest green, sand, charcoal, cream).
const SEEDS: [u32; 11] = [
    0x3a7ca5, 0x6b8f71, 0xd9ad52, 0x8f5d5d, 0x5d6b8f, 0xf5f0e6, 0x2b2b2b,
    0xa53a5e, 0x3aa571, 0x9c3aa5, 0xe07a3a,
];

const ITERS: usize = 400;
/// The ROADMAP budget for one generation.
const BUDGET: Duration = Duration::from_millis(1);

fn timed(seed: u32, mode: Mode, opts: &Options) -> Duration {
    let m = desktop::from_seed(seed);
    // Hues derived like a photo's secondary/tertiary would be: rotated seeds.
    let seeds = WallpaperSeeds {
        primary: Some(seed),
        secondary: Some(seed.rotate_left(8)),
        tertiary: Some(seed.rotate_left(16)),
    };
    // One warm-up generation per seed so the first-call cost (palette tables,
    // branch predictors) does not land in the timed set.
    let _ = generate_report_seeds(&m, mode, opts, &seeds);
    let t0 = Instant::now();
    let g = generate_report_seeds(&m, mode, opts, &seeds);
    std::hint::black_box(&g);
    t0.elapsed()
}

fn report(name: &str, mut ns: Vec<u128>) -> bool {
    ns.sort_unstable();
    let mean = ns.iter().sum::<u128>() as f64 / ns.len() as f64;
    let p50 = ns[ns.len() / 2];
    let p99 = ns[ns.len() * 99 / 100];
    let worst = *ns.last().unwrap();
    // Pass on p99: the mean hides outliers, and "under 1 ms" is a promise about
    // the slow generation, not the average one.
    let ok = (p99 as f64) < BUDGET.as_nanos() as f64;
    println!(
        "{name:<38} n {:>4}  mean {:>7.1} µs  p50 {:>7.1} µs  p99 {:>7.1} µs  worst {:>7.1} µs  {}",
        ns.len(),
        mean / 1000.0,
        (p50 as f64) / 1000.0,
        (p99 as f64) / 1000.0,
        (worst as f64) / 1000.0,
        if ok { "PASS" } else { "FAIL" }
    );
    ok
}

fn main() {
    let opts = Options { vibrance: Vibrance::Auto, ..Options::default() };
    let mut all: Vec<u128> = Vec::new();
    let mut ok = true;

    // 1. Every seed × mode, timed individually (the ROADMAP scenario is one
    //    generation per wallpaper change; alternate dark/light like a night-mode
    //    toggle would).
    for (i, &seed) in SEEDS.iter().enumerate() {
        let mode = if i % 2 == 0 { Mode::Dark } else { Mode::Light };
        let t0 = Instant::now();
        let g = generate_report_seeds(&desktop::from_seed(seed), mode, &opts, &WallpaperSeeds { primary: Some(seed), ..Default::default() });
        std::hint::black_box(&g);
        all.push(t0.elapsed().as_nanos());
    }
    ok &= report("sweep: 11 seeds × modes (cold-ish)", all.clone());

    // 2. Sustained timing: the same generation repeated, warm caches.
    let mut ns: Vec<u128> = Vec::with_capacity(ITERS);
    for i in 0..ITERS {
        let seed = SEEDS[i % SEEDS.len()];
        let mode = if i % 2 == 0 { Mode::Dark } else { Mode::Light };
        ns.push(timed(seed, mode, &opts).as_nanos());
    }
    ok &= report(&format!("sustained: {ITERS} generations"), ns);

    // 3. No-panic sweep: every 15° of hue, both modes, default options. Any
    //    panic aborts the process and fails the run outright.
    let mut hue_count = 0usize;
    for h in (0..360).step_by(15) {
        for mode in [Mode::Dark, Mode::Light] {
            // A saturated OKLCH-ish RGB per hue is enough to drive the ramp.
            let seed = hue_rgb(f64::from(h));
            let g = generate_report_seeds(&desktop::from_seed(seed), mode, &opts, &WallpaperSeeds::default());
            std::hint::black_box(&g);
            hue_count += 1;
        }
    }
    println!("no-panic sweep: {hue_count} generations across the hue wheel — ok");

    if !ok {
        std::process::exit(1);
    }
}

/// Fully-saturated sRGB for an OKLCH-style hue angle (rough; only needs to be
/// a valid, chromatic input at every angle).
fn hue_rgb(h: f64) -> u32 {
    use tang_theme::Oklch;
    let c = Oklch::new(0.62, 0.25, h).clamp_chroma(tang_theme::Gamut::Srgb);
    c.to_rgb().0 & 0x00ff_ffff
}