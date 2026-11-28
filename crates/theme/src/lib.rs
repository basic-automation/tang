//! Themes in Omarchy's `colors.toml` format.
//!
//! Sources, later wins: built-in palettes → `<themes_dir>/<name>.toml` →
//! `<themes_dir>/<name>/colors.toml` (an Omarchy theme dir dropped in as-is).
//! [`ThemeStore::reload_if_changed`] gives cheap live reload by mtime.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize};

pub mod bundle;
pub mod ridges;
pub mod color;
pub use color::{contrast_ratio, srgb8_to_p3_in_place, ACHROMATIC, max_chroma, relative_luminance, Gamut, Oklab, Oklch};

static OUTPUT_P3: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The gamut [`Theme`] role colours are encoded in. Set once the renderer
/// knows whether its surface is tagged Display-P3; defaults to sRGB.
pub fn set_output_gamut(g: Gamut) {
    OUTPUT_P3.store(g == Gamut::DisplayP3, std::sync::atomic::Ordering::Relaxed);
}

pub fn output_gamut() -> Gamut {
    if OUTPUT_P3.load(std::sync::atomic::Ordering::Relaxed) { Gamut::DisplayP3 } else { Gamut::Srgb }
}

/// 0xRRGGBB, 8-bit sRGB: the render output of an [`Oklch`] after gamut
/// mapping. Palette storage is OKLCH; this is what UIs paint with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl Rgb {
    pub fn r(self) -> u8 { (self.0 >> 16) as u8 }
    pub fn g(self) -> u8 { (self.0 >> 8) as u8 }
    pub fn b(self) -> u8 { self.0 as u8 }
}

impl std::str::FromStr for Rgb {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let hex = s.trim().trim_start_matches('#');
        if hex.len() != 6 {
            return Err(format!("expected #rrggbb, got {s:?}"));
        }
        u32::from_str_radix(hex, 16).map(Rgb).map_err(|e| format!("{s:?}: {e}"))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl Rgb {
    pub fn to_oklch(self) -> Oklch {
        Oklch::from_rgb(self)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Dark,
    Light,
}

/// Omarchy's colors.toml, field for field. Colours are stored as OKLCH;
/// files may use `#rrggbb` or `oklch(L C H)` per field.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Palette {
    pub mode: Mode,
    pub accent: Oklch,
    pub selection: Oklch,
    pub muted: Oklch,
    pub background: Oklch,
    pub dark_background: Oklch,
    pub darker_background: Oklch,
    pub lighter_background: Oklch,
    pub foreground: Oklch,
    pub dark_foreground: Oklch,
    pub light_foreground: Oklch,
    pub bright_foreground: Oklch,
    pub red: Oklch,
    pub yellow: Oklch,
    pub orange: Oklch,
    pub green: Oklch,
    pub cyan: Oklch,
    pub blue: Oklch,
    pub magenta: Oklch,
    pub brown: Oklch,
    pub bright_red: Oklch,
    pub bright_yellow: Oklch,
    pub bright_green: Oklch,
    pub bright_cyan: Oklch,
    pub bright_blue: Oklch,
    pub bright_magenta: Oklch,
}

impl Palette {
    /// Field names in Omarchy order, paired with their values.
    pub fn colors(&self) -> [(&'static str, Oklch); 25] {
        [
            ("accent", self.accent), ("selection", self.selection), ("muted", self.muted),
            ("background", self.background), ("dark_background", self.dark_background),
            ("darker_background", self.darker_background), ("lighter_background", self.lighter_background),
            ("foreground", self.foreground), ("dark_foreground", self.dark_foreground),
            ("light_foreground", self.light_foreground), ("bright_foreground", self.bright_foreground),
            ("red", self.red), ("yellow", self.yellow), ("orange", self.orange), ("green", self.green),
            ("cyan", self.cyan), ("blue", self.blue), ("magenta", self.magenta), ("brown", self.brown),
            ("bright_red", self.bright_red), ("bright_yellow", self.bright_yellow),
            ("bright_green", self.bright_green), ("bright_cyan", self.bright_cyan),
            ("bright_blue", self.bright_blue), ("bright_magenta", self.bright_magenta),
        ]
    }

    /// Blend towards `o` by `k` (0 = self, 1 = `o`) in Oklab: the theme
    /// cross-fade while a workspace switch slides. Mode snaps at the midpoint.
    pub fn mix(&self, o: &Palette, k: f64) -> Palette {
        let k = k.clamp(0.0, 1.0);
        let m = |a: Oklch, b: Oklch| {
            let (x, y) = (a.to_oklab(), b.to_oklab());
            Oklab { l: x.l + (y.l - x.l) * k, a: x.a + (y.a - x.a) * k, b: x.b + (y.b - x.b) * k }.to_oklch()
        };
        macro_rules! mix_fields { ($($f:ident),*) => { Palette { mode: if k < 0.5 { self.mode } else { o.mode }, $($f: m(self.$f, o.$f)),* } } }
        mix_fields!(accent, selection, muted, background, dark_background, darker_background, lighter_background, foreground,
            dark_foreground, light_foreground, bright_foreground, red, yellow, orange, green, cyan, blue, magenta, brown,
            bright_red, bright_yellow, bright_green, bright_cyan, bright_blue, bright_magenta)
    }

    /// colors.toml text with `oklch()` values (and the sRGB hex each renders
    /// to as a comment), loadable by [`Theme::parse`] and by hand edits.
    pub fn to_toml(&self) -> String {
        self.to_toml_as(false)
    }

    /// colors.toml with `"#rrggbb"` values (gamut-mapped sRGB), the form
    /// Omarchy's desktop templates (hyprland, terminals, waybar) accept.
    pub fn to_toml_hex(&self) -> String {
        self.to_toml_as(true)
    }

    fn to_toml_as(&self, hex: bool) -> String {
        let mode = match self.mode { Mode::Dark => "dark", Mode::Light => "light" };
        let mut out = format!("mode = \"{mode}\"\n");
        for (i, (name, c)) in self.colors().into_iter().enumerate() {
            if matches!(i, 0 | 3 | 7 | 11 | 19) {
                out.push('\n');
            }
            if hex {
                out.push_str(&format!("{name} = \"{}\" # {c}\n", c.to_rgb()));
            } else {
                out.push_str(&format!("{name} = \"{c}\" # {}\n", c.to_rgb()));
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub palette: Palette,
}

impl Theme {
    pub fn parse(name: &str, src: &str) -> Result<Self, Error> {
        let palette = toml::from_str(src).map_err(|e| Error::Parse { name: name.into(), msg: e.to_string() })?;
        Ok(Self { name: name.into(), palette })
    }

    // Launcher roles, mapped onto the palette in one place. Returned as
    // gamut-mapped bytes in [`output_gamut`] (sRGB unless the surface is
    // tagged Display-P3); use `palette` directly for the OKLCH values.
    pub fn bg(&self) -> Rgb { self.palette.background.to_rgb_in(output_gamut()) }
    pub fn surface(&self) -> Rgb { self.palette.lighter_background.to_rgb_in(output_gamut()) }
    pub fn text(&self) -> Rgb { self.palette.bright_foreground.to_rgb_in(output_gamut()) }
    pub fn text_dim(&self) -> Rgb { self.palette.dark_foreground.to_rgb_in(output_gamut()) }
    pub fn accent(&self) -> Rgb { self.palette.accent.to_rgb_in(output_gamut()) }
    /// Search match letters, drawn on the results card (`surface`). Starts
    /// from the palette's yellow and, if it misses WCAG AA (4.5:1) against
    /// `surface` in the output gamut, steps only OKLCH L away from `surface`
    /// (hue kept, chroma gamut-mapped) until it passes.
    pub fn highlight(&self) -> Rgb {
        self.highlight_in(output_gamut())
    }

    fn highlight_in(&self, g: Gamut) -> Rgb {
        const AA: f64 = 4.5;
        let surface = self.palette.lighter_background.to_rgb_in(g);
        let mut c = self.palette.yellow;
        let mut out = c.to_rgb_in(g);
        // Dark surface -> lighter yellow; light surface -> darker.
        let dark_surface = contrast_ratio(surface, Rgb(0xffffff)) > contrast_ratio(surface, Rgb(0));
        let step = if dark_surface { 0.01 } else { -0.01 };
        for _ in 0..100 {
            if contrast_ratio(surface, out) >= AA {
                break;
            }
            c = launcher_theme_oklch_with_l(c, (c.l + step).clamp(0.0, 1.0));
            out = c.to_rgb_in(g);
        }
        out
    }
    /// Destructive actions (design `accent2`: Delete, Move to trash), drawn
    /// with a `bg` label: whichever palette red reads better against `bg`.
    pub fn danger(&self) -> Rgb {
        self.danger_pair().0
    }
    /// Label on a [`Theme::danger`] fill: `bg` or `text`.
    pub fn on_danger(&self) -> Rgb {
        self.danger_pair().1
    }

    /// (fill, label) for destructive actions. Starts from the palette's red
    /// and, if the label wouldn't reach WCAG AA (4.5:1) on it, steps only the
    /// red's OKLCH lightness away from the label (hue kept, chroma
    /// gamut-mapped) until it does. Themes whose red already passes are
    /// untouched.
    fn danger_pair(&self) -> (Rgb, Rgb) {
        const AA: f64 = 4.5;
        let g = output_gamut();
        let base = self.palette.red;
        let mut best: Option<(f64, Rgb, Rgb)> = None;
        for label in [self.bg(), self.text()] {
            let start = base.to_rgb_in(g);
            // Move away from the label: darker red under a light label, lighter under a dark one.
            let lighter_label = contrast_ratio(label, Rgb(0)) > contrast_ratio(label, Rgb(0xffffff));
            let step = if lighter_label { -0.01 } else { 0.01 };
            let mut c = base;
            let mut fill = start;
            for _ in 0..100 {
                if contrast_ratio(label, fill) >= AA {
                    break;
                }
                c = launcher_theme_oklch_with_l(c, (c.l + step).clamp(0.0, 1.0));
                fill = c.to_rgb_in(g);
            }
            let r = contrast_ratio(label, fill);
            // Prefer: label AA, then the button edge visible against bg (3:1,
            // WCAG non-text), then the smallest change from the palette red.
            let edge_ok = contrast_ratio(fill, self.bg()) >= 3.0;
            let moved = (fill.to_oklch().l - start.to_oklch().l).abs();
            let score = if r >= AA { 10.0 + if edge_ok { 10.0 } else { 0.0 } - moved } else { r };
            if best.is_none_or(|(b, _, _)| score > b) {
                best = Some((score, fill, label));
            }
        }
        let (_, fill, label) = best.unwrap();
        (fill, label)
    }
}

fn launcher_theme_oklch_with_l(c: Oklch, l: f64) -> Oklch {
    Oklch { l, ..c }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("theme {name}: {msg}")]
    Parse { name: String, msg: String },
    #[error("unknown theme {0:?}")]
    Unknown(String),
}

const BUILTIN: &[(&str, &str)] = &[
    ("tokyo-night", include_str!("../themes/tokyo-night.toml")),
    ("catppuccin", include_str!("../themes/catppuccin.toml")),
    ("catppuccin-latte", include_str!("../themes/catppuccin-latte.toml")),
    ("gruvbox", include_str!("../themes/gruvbox.toml")),
    ("nord", include_str!("../themes/nord.toml")),
    ("rose-pine", include_str!("../themes/rose-pine.toml")),
    ("everforest", include_str!("../themes/everforest.toml")),
    ("kanagawa", include_str!("../themes/kanagawa.toml")),
    ("retro-stripe-memphis", include_str!("../themes/retro-stripe-memphis.toml")),
    ("retro-stripe-chevron", include_str!("../themes/retro-stripe-chevron.toml")),
    ("retro-stripe-topo", include_str!("../themes/retro-stripe-topo.toml")),
    ("retro-stripe-waves", include_str!("../themes/retro-stripe-waves.toml")),
    ("retro-stripe-ribbon", include_str!("../themes/retro-stripe-ribbon.toml")),
    ("retro-stripe-band", include_str!("../themes/retro-stripe-band.toml")),
    ("outrun", include_str!("../themes/outrun.toml")),
];

pub const DEFAULT: &str = "tokyo-night";

/// Built-in theme names.
pub fn builtin_names() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().map(|(n, _)| *n)
}

pub fn builtin(name: &str) -> Option<Theme> {
    BUILTIN.iter().find(|(n, _)| *n == name).map(|(n, src)| Theme::parse(n, src).expect("builtin theme parses"))
}

/// Resolves theme names against builtins and an optional user directory,
/// and reloads when the active file changes.
pub struct ThemeStore {
    dir: Option<PathBuf>,
    active: Theme,
    source: Option<(PathBuf, SystemTime)>,
}

impl ThemeStore {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, active: builtin(DEFAULT).unwrap(), source: None }
    }

    pub fn active(&self) -> &Theme {
        &self.active
    }

    /// All theme names: builtins plus anything in the user dir.
    pub fn names(&self) -> Vec<String> {
        let mut set: BTreeMap<String, ()> = builtin_names().map(|n| (n.to_string(), ())).collect();
        if let Some(dir) = &self.dir {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = entry.path();
                let name = if p.is_dir() && p.join("colors.toml").is_file() {
                    p.file_name()
                } else if p.extension().is_some_and(|e| e == "toml") {
                    p.file_stem()
                } else {
                    None
                };
                if let Some(n) = name {
                    set.insert(n.to_string_lossy().into_owned(), ());
                }
            }
        }
        set.into_keys().collect()
    }

    fn user_file(&self, name: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        [dir.join(name).join("colors.toml"), dir.join(format!("{name}.toml"))]
            .into_iter()
            .find(|p| p.is_file())
    }

    /// Switch to `name`. On error the current theme stays active.
    pub fn set(&mut self, name: &str) -> Result<&Theme, Error> {
        if let Some(path) = self.user_file(name) {
            let src = fs::read_to_string(&path).map_err(|e| Error::Parse { name: name.into(), msg: e.to_string() })?;
            self.active = Theme::parse(name, &src)?;
            self.source = Some((path.clone(), mtime(&path)));
        } else if let Some(t) = builtin(name) {
            self.active = t;
            self.source = None;
        } else {
            return Err(Error::Unknown(name.into()));
        }
        Ok(&self.active)
    }

    /// Show `palette` on the active theme without changing which theme (or
    /// file) is active: a recolour in progress (motion-entrances P10 / C25).
    pub fn show_palette(&mut self, palette: Palette) {
        self.active.palette = palette;
    }

    /// Activate a theme made in memory (e.g. generated from the wallpaper).
    /// It is not tied to a file, so [`reload_if_changed`](Self::reload_if_changed) leaves it alone.
    pub fn set_generated(&mut self, theme: Theme) -> &Theme {
        self.active = theme;
        self.source = None;
        &self.active
    }

    /// Re-read the active user theme if its file changed. Returns true if
    /// the theme was reloaded. A broken edit keeps the previous theme.
    pub fn reload_if_changed(&mut self) -> Result<bool, Error> {
        let Some((path, seen)) = self.source.clone() else { return Ok(false) };
        let now = mtime(&path);
        if now == seen {
            return Ok(false);
        }
        self.source = Some((path.clone(), now));
        let src = fs::read_to_string(&path).map_err(|e| Error::Parse { name: self.active.name.clone(), msg: e.to_string() })?;
        self.active = Theme::parse(&self.active.name.clone(), &src)?;
        Ok(true)
    }
}

fn mtime(p: &Path) -> SystemTime {
    fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    #[test]
    fn danger_contrast() {
        // Delete / Move to trash: the label on a danger fill must reach AA.
        for n in builtin_names() {
            let t = builtin(n).unwrap();
            let r = contrast_ratio(t.on_danger(), t.danger());
            eprintln!("danger {n}: label {r:.2}, vs bg {:.2}", contrast_ratio(t.bg(), t.danger()));
            assert!(r >= 4.5, "{n}: label on danger {r:.2}");
            assert!(contrast_ratio(t.bg(), t.danger()) >= 3.0, "{n}: danger fill vs bg");
        }
    }
    use super::*;

    #[test]
    fn mix_ends_and_middle() {
        let (a, b) = (builtin("nord").unwrap().palette, builtin("catppuccin-latte").unwrap().palette);
        assert_eq!(a.mix(&b, 0.0).accent.to_rgb(), a.accent.to_rgb());
        assert_eq!(a.mix(&b, 1.0).accent.to_rgb(), b.accent.to_rgb());
        let mid = a.mix(&b, 0.5);
        assert_eq!(mid.mode, b.mode);
        assert!(mid.background.l > a.background.l && mid.background.l < b.background.l);
    }

    #[test]
    fn highlight_contrast_on_surface() {
        // Match letters on the results card must reach AA in both gamuts.
        for g in [Gamut::Srgb, Gamut::DisplayP3] {
            for n in builtin_names() {
                let t = builtin(n).unwrap();
                let r = contrast_ratio(t.highlight_in(g), t.palette.lighter_background.to_rgb_in(g));
                assert!(r >= 4.5, "{n} {g:?}: highlight on surface {r:.2}");
            }
        }
    }

    #[test]
    fn all_builtins_parse() {
        for n in builtin_names() {
            assert!(builtin(n).is_some(), "{n}");
        }
    }

    #[test]
    fn tokyo_night_values() {
        let t = builtin("tokyo-night").unwrap();
        assert_eq!(t.bg(), Rgb(0x1a1b26));
        assert_eq!(t.accent(), Rgb(0x7aa2f7));
        assert_eq!(t.palette.mode, Mode::Dark);
    }

    #[test]
    fn light_theme_mode() {
        assert_eq!(builtin("catppuccin-latte").unwrap().palette.mode, Mode::Light);
    }

    #[test]
    fn rgb_parse_and_display() {
        assert_eq!("#A1b2C3".parse::<Rgb>(), Ok(Rgb(0xa1b2c3)));
        assert!("#fff".parse::<Rgb>().is_err());
        assert_eq!(Rgb(0x0a0b0c).to_string(), "#0a0b0c");
    }

    #[test]
    fn missing_field_is_error() {
        assert!(Theme::parse("x", "mode = \"dark\"\naccent = \"#000000\"").is_err());
    }

    #[test]
    fn unknown_theme_keeps_current() {
        let mut s = ThemeStore::new(None);
        assert_eq!(s.set("nope"), Err(Error::Unknown("nope".into())));
        assert_eq!(s.active().name, DEFAULT);
    }

    fn tokyo_src() -> &'static str {
        BUILTIN[0].1
    }

    #[test]
    fn user_omarchy_dir_overrides_and_lists() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("mine")).unwrap();
        fs::write(d.path().join("mine/colors.toml"), tokyo_src().replace("#7aa2f7", "#ff0000")).unwrap();
        let mut s = ThemeStore::new(Some(d.path().into()));
        assert!(s.names().contains(&"mine".to_string()));
        assert_eq!(s.set("mine").unwrap().accent(), Rgb(0xff0000));
    }

    #[test]
    fn live_reload_on_edit_and_survives_broken_edit() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("live.toml");
        fs::write(&p, tokyo_src()).unwrap();
        let mut s = ThemeStore::new(Some(d.path().into()));
        s.set("live").unwrap();
        assert_eq!(s.reload_if_changed(), Ok(false));

        // Force a distinct mtime regardless of filesystem resolution.
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        fs::write(&p, tokyo_src().replace("#7aa2f7", "#00ff00")).unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_modified(later).unwrap();
        assert_eq!(s.reload_if_changed(), Ok(true));
        assert_eq!(s.active().accent(), Rgb(0x00ff00));

        fs::write(&p, "garbage").unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_modified(later + std::time::Duration::from_secs(5)).unwrap();
        assert!(s.reload_if_changed().is_err());
        assert_eq!(s.active().accent(), Rgb(0x00ff00));
    }

    // ---- OKLCH storage ----

    fn hex_fields(src: &str) -> Vec<(String, Rgb)> {
        src.lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                let v = v.trim().trim_matches('"');
                v.starts_with('#').then(|| (k.trim().to_string(), v.parse().unwrap()))
            })
            .collect()
    }

    #[test]
    fn bundled_hex_themes_render_identically() {
        for (name, src) in BUILTIN {
            let t = builtin(name).unwrap();
            let fields = hex_fields(src);
            assert_eq!(fields.len(), 25, "{name}");
            let colors = t.palette.colors();
            for (k, want) in fields {
                let got = colors.iter().find(|(n, _)| *n == k).unwrap().1;
                assert!(got.in_gamut(Gamut::Srgb), "{name}.{k}");
                assert_eq!(got.to_rgb(), want, "{name}.{k}");
            }
        }
    }

    #[test]
    fn every_hex_round_trips() {
        for v in (0..=0xff_ffffu32).step_by(97).chain([0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff]) {
            assert_eq!(Rgb(v).to_oklch().to_rgb(), Rgb(v), "{v:06x}");
        }
    }

    #[test]
    fn serialized_toml_round_trips_for_every_builtin() {
        for n in builtin_names() {
            let t = builtin(n).unwrap();
            let text = t.palette.to_toml();
            assert!(text.contains("oklch("), "{text}");
            let back = Theme::parse(n, &text).unwrap();
            assert_eq!(back.palette.mode, t.palette.mode);
            for ((k, a), (_, b)) in t.palette.colors().into_iter().zip(back.palette.colors()) {
                assert_eq!(a.to_rgb(), b.to_rgb(), "{n}.{k}");
            }
        }
    }

    #[test]
    fn oklch_parsing_forms() {
        let p = |s: &str| s.parse::<Oklch>().unwrap();
        assert_eq!(p("oklch(0.5 0.1 120)"), Oklch::new(0.5, 0.1, 120.0));
        assert_eq!(p("oklch(50% 0.1 120deg)"), Oklch::new(0.5, 0.1, 120.0));
        assert_eq!(p("OKLCH(0.5 25% -30 / 0.5)"), Oklch::new(0.5, 0.1, 330.0));
        assert_eq!(p(" oklch( 1.2 -0.1 none ) "), Oklch::new(1.0, 0.0, 0.0));
        assert_eq!(p("#ffffff").to_rgb(), Rgb(0xffffff));
        for bad in ["oklch(0.5 0.1)", "oklch(a b c)", "rgb(1 2 3)", "oklch(0.5 0.1 1", "#12345", "oklch(NaN 0 0)"] {
            assert!(bad.parse::<Oklch>().is_err(), "{bad}");
        }
    }

    #[test]
    fn mixed_hex_and_oklch_file_parses() {
        let src = tokyo_src().replace("\"#7aa2f7\"", "\"oklch(0.7 0.15 260)\"");
        let t = Theme::parse("m", &src).unwrap();
        assert_eq!(t.palette.accent, Oklch::new(0.7, 0.15, 260.0));
        assert_eq!(t.bg(), Rgb(0x1a1b26));
    }

    #[test]
    fn matches_palette_crate() {
        use palette::{IntoColor, Oklch as POklch, Srgb};
        for v in (0..=0xff_ffffu32).step_by(4099) {
            let ours = Rgb(v).to_oklch();
            let s = Srgb::new(Rgb(v).r(), Rgb(v).g(), Rgb(v).b()).into_format::<f64>();
            let theirs: POklch<f64> = s.into_color();
            assert!((ours.l - theirs.l).abs() < 1e-4, "{v:06x}");
            assert!((ours.c - theirs.chroma).abs() < 1e-4, "{v:06x}");
            if ours.c > 0.02 {
                let dh = (ours.h - theirs.hue.into_positive_degrees()).rem_euclid(360.0);
                assert!(dh.min(360.0 - dh) < 0.1, "{v:06x}");
            }
        }
    }

    #[test]
    fn contrast_matches_palette_crate() {
        use palette::{color_difference::Wcag21RelativeContrast, Srgb};
        let to = |c: Rgb| Srgb::new(c.r(), c.g(), c.b()).into_format::<f64>();
        for (a, b) in [(0x000000, 0xffffff), (0x1a1b26, 0x7aa2f7), (0x777777, 0x888888), (0xff0000, 0x00ff00)] {
            let ours = contrast_ratio(Rgb(a), Rgb(b));
            let theirs = to(Rgb(a)).relative_contrast(to(Rgb(b)));
            assert!((ours - theirs).abs() < 1e-3, "{a:06x}/{b:06x}: {ours} vs {theirs}");
        }
        assert!((contrast_ratio(Rgb(0), Rgb(0xffffff)) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn gamut_mapping_keeps_l_and_h_and_lands_in_gamut() {
        let (mut naive_differs, mut total) = (0, 0);
        for gamut in [Gamut::Srgb, Gamut::DisplayP3] {
            for h in (0..360).step_by(15) {
                for l in [0.1, 0.3, 0.5, 0.7, 0.9] {
                    let c = Oklch::new(l, 0.4, h as f64);
                    assert!(!c.in_gamut(gamut));
                    let enc = c.to_encoded(gamut);
                    assert!(enc.iter().all(|v| (0.0..=1.0).contains(v)));
                    let m = c.gamut_mapped(gamut);
                    // CSS4 allows up to a JND of difference from the
                    // chroma-reduced colour, so L/H drift stays tiny.
                    assert!((m.l - l).abs() < 0.02, "{gamut:?} L {l} h {h}: {m:?}");
                    // Within a JND of the same-L/H chroma-reduced colour.
                    let ideal = Oklch::new(l, m.c, h as f64).to_oklab();
                    assert!(m.to_oklab().delta_e(ideal) <= color::JND + 1e-3, "{gamut:?} H {h} l {l}: {m:?}");
                    assert!(m.c < 0.4);
                    // Never a naive clamp of the original.
                    let naive = c.to_oklab().to_encoded(gamut).map(|v| v.clamp(0.0, 1.0));
                    let differs = naive.iter().zip(enc).any(|(a, b)| (a - b).abs() > 1.0 / 255.0);
                    naive_differs += differs as u32;
                    total += 1;
                }
            }
        }
        assert!(naive_differs * 10 > total * 9, "{naive_differs}/{total}");
        assert_eq!(Oklch::new(1.2, 0.3, 10.0).to_rgb(), Rgb(0xffffff));
        assert_eq!(Oklch::new(-0.1, 0.3, 10.0).to_rgb(), Rgb(0));
    }

    #[test]
    fn max_chroma_is_the_edge() {
        for gamut in [Gamut::Srgb, Gamut::DisplayP3] {
            for h in (0..360).step_by(10) {
                for l in [0.2, 0.5, 0.8] {
                    let h = h as f64;
                    let m = max_chroma(l, h, gamut);
                    assert!(m > 0.02, "{l} {h}");
                    assert!(Oklch::new(l, m, h).in_gamut(gamut));
                    assert!(!Oklch::new(l, m + 0.002, h).in_gamut(gamut));
                    assert_eq!(Oklch::new(l, m, h).to_rgb(), Oklch::new(l, m, h).to_rgb());
                }
            }
        }
        // P3 is wider than sRGB.
        assert!(max_chroma(0.6, 145.0, Gamut::DisplayP3) > max_chroma(0.6, 145.0, Gamut::Srgb));
        // sRGB bitmap pixels re-encoded as P3 match the OKLCH path.
        for v in [0xff0000u32, 0x00ff00, 0x0000ff, 0x808080, 0xffffff, 0x123456] {
            let mut px = [(v >> 16) as u8, (v >> 8) as u8, v as u8, 200];
            srgb8_to_p3_in_place(&mut px, false);
            let want = Rgb(v).to_oklch().to_rgb_in(Gamut::DisplayP3).0;
            for (i, sh) in [16, 8, 0].into_iter().enumerate() {
                assert!((px[i] as i32 - ((want >> sh) & 0xff) as i32).abs() <= 1, "{v:06x} -> {px:?} want {want:06x}");
            }
            assert_eq!(px[3], 200);
        }
        let (mut rgba, mut bgra) = ([200u8, 30, 90, 255], [90u8, 30, 200, 255]);
        srgb8_to_p3_in_place(&mut rgba, false);
        srgb8_to_p3_in_place(&mut bgra, true);
        assert_eq!([rgba[2], rgba[1], rgba[0]], [bgra[0], bgra[1], bgra[2]]);
        assert_eq!(max_chroma(1.0, 0.0, Gamut::Srgb), 0.0);
        // sRGB red primary sits at the edge.
        let red = Rgb(0xff0000).to_oklch();
        assert!((max_chroma(red.l, red.h, Gamut::Srgb) - red.c).abs() < 1e-3);
    }

    #[test]
    fn p3_matrices_invert() {
        for v in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.0], [0.0, 1.0, 0.3]] {
            let lab = Oklab::from_encoded(v, Gamut::DisplayP3);
            let back = lab.to_encoded(Gamut::DisplayP3);
            for i in 0..3 {
                assert!((back[i] - v[i]).abs() < 1e-6, "{v:?} {back:?}");
            }
        }
    }
}
