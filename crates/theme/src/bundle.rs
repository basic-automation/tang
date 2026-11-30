//! Phase 5 theme bundles, Omarchy-style: a theme directory sets colours,
//! wallpaper and icons together.
//!
//! ```text
//! themes/‹id›/colors.toml      required
//! themes/‹id›/backgrounds/*    zero or more images (svg/png/jpg/webp/avif);
//!                              `‹stem›.toml` beside one = its own colors.toml
//! themes/‹id›/tang.toml        optional: name, subtitle, icons = "tinted"
//! ```
//!
//! "Wallpaper (auto)" (`id = "wallpaper"`) is not a directory: colours come
//! from the system wallpaper and there is no image.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{builtin, builtin_names, contrast_ratio, Error, Gamut, Mode, Theme};

pub const WALLPAPER: &str = "wallpaper";

/// How app icons are drawn under a bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconStyle {
    Original,
    /// Monochrome layer on a `surface` tile in `accent`.
    Tinted,
    /// ADW/Nova icon pack by package name.
    Pack(String),
}

impl IconStyle {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "original" => Some(Self::Original),
            "tinted" => Some(Self::Tinted),
            _ => s.strip_prefix("pack:").filter(|p| !p.is_empty()).map(|p| Self::Pack(p.into())),
        }
    }
    /// The `icons =` / state string form ("original" | "tinted" | "pack:‹id›").
    pub fn as_config(&self) -> String {
        match self {
            Self::Original => "original".into(),
            Self::Tinted => "tinted".into(),
            Self::Pack(p) => format!("pack:{p}"),
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Self::Original => "original",
            Self::Tinted => "tinted",
            Self::Pack(_) => "pack",
        }
    }
}

/// Where a bundle's wallpaper comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Backdrop {
    /// Wallpaper (auto): the system wallpaper, nothing drawn by Tang.
    System,
    /// Images, cycled with `>theme next`.
    Images(Vec<Background>),
    /// No `backgrounds/`: ridges generated from the palette.
    Generated,
}

/// Where an image comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Image {
    File(PathBuf),
    /// APK asset path (built-in bundles), e.g. `bundles/retro-stripe/memphis.png`.
    Asset(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    pub name: String,
    pub image: Image,
    /// Colours for this background; `None` = the bundle's `colors.toml`.
    pub theme: Option<Theme>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bundle {
    pub id: String,
    pub name: String,
    pub icons: IconStyle,
    pub backdrop: Backdrop,
    /// `None` only for Wallpaper (auto), whose colours are generated at runtime.
    pub theme: Option<Theme>,
    /// Built-in (shipped) rather than in the user themes dir.
    pub builtin: bool,
}

impl Bundle {
    pub fn wallpaper() -> Self {
        Bundle { id: WALLPAPER.into(), name: "Wallpaper (auto)".into(), icons: IconStyle::Original, backdrop: Backdrop::System, theme: None, builtin: true }
    }

    /// Picker subtitle: "wallpaper kind · icon style".
    pub fn subtitle(&self) -> String {
        let kind = match &self.backdrop {
            Backdrop::System => "system wallpaper".to_string(),
            Backdrop::Images(v) if v.len() > 1 => format!("{} backgrounds", v.len()),
            Backdrop::Images(_) => "1 background".to_string(),
            Backdrop::Generated => "generated wallpaper".to_string(),
        };
        format!("{kind} · {}", self.icons.label())
    }

    pub fn can_cycle(&self) -> bool {
        matches!(&self.backdrop, Backdrop::Images(v) if v.len() > 1)
    }

    /// Background `i` (wrapping), if the bundle has images.
    pub fn background(&self, i: usize) -> Option<&Background> {
        match &self.backdrop {
            Backdrop::Images(v) if !v.is_empty() => Some(&v[i % v.len()]),
            _ => None,
        }
    }

    /// Colours in effect with background `i`: that background's own, else
    /// the bundle's. `None` only for Wallpaper (auto).
    pub fn theme_at(&self, i: usize) -> Option<&Theme> {
        self.background(i).and_then(|b| b.theme.as_ref()).or(self.theme.as_ref())
    }

    /// Next background index after `i` for `>theme next`.
    pub fn next_background(&self, i: usize) -> usize {
        match &self.backdrop {
            Backdrop::Images(v) if v.len() > 1 => (i + 1) % v.len(),
            _ => 0,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Meta {
    name: Option<String>,
    icons: Option<String>,
}

const IMAGE_EXT: &[&str] = &["svg", "png", "jpg", "jpeg", "webp", "avif"];

fn backgrounds(dir: &Path) -> Result<Vec<Background>, Error> {
    image_files(dir)
        .into_iter()
        .map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let side = p.with_extension("toml");
            let theme = match fs::read_to_string(&side) {
                Ok(src) => Some(Theme::parse(&stem, &src)?),
                Err(_) => None,
            };
            Ok(Background { name: title(stem.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-')), image: Image::File(p), theme })
        })
        .collect()
}

fn image_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir.join("backgrounds"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXT.contains(&e.to_lowercase().as_str())))
        .collect();
    v.sort();
    v
}

fn title(id: &str) -> String {
    id.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Load a bundle directory. `default_icons` applies when `tang.toml` names none.
pub fn load_dir(dir: &Path, default_icons: IconStyle) -> Result<Bundle, Error> {
    let id = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let err = |msg: String| Error::Parse { name: id.clone(), msg };
    let src = fs::read_to_string(dir.join("colors.toml")).map_err(|e| err(e.to_string()))?;
    let theme = Theme::parse(&id, &src)?;
    let meta: Meta = match fs::read_to_string(dir.join("tang.toml")) {
        Ok(s) => toml::from_str(&s).map_err(|e| err(e.to_string()))?,
        Err(_) => Meta::default(),
    };
    let icons = match meta.icons.as_deref() {
        Some(s) => IconStyle::parse(s).ok_or_else(|| err(format!("icons = {s:?}")))?,
        None => default_icons,
    };
    let imgs = backgrounds(dir)?;
    Ok(Bundle {
        name: meta.name.unwrap_or_else(|| title(&id)),
        id,
        icons,
        backdrop: if imgs.is_empty() { Backdrop::Generated } else { Backdrop::Images(imgs) },
        theme: Some(theme),
        builtin: false,
    })
}

/// The six Retro Stripe backgrounds, in the design's order.
pub const RETRO_STRIPE: [&str; 6] = ["memphis", "chevron", "topo", "waves", "ribbon", "band"];

/// Built-in Retro Stripe: one bundle, six backgrounds (APK assets), each
/// with its own palette (`retro-stripe-‹name›` builtins).
pub fn retro_stripe() -> Bundle {
    let bgs = RETRO_STRIPE
        .iter()
        .map(|n| Background {
            name: title(n),
            image: Image::Asset(format!("bundles/retro-stripe/{n}.svg")),
            theme: builtin(&format!("retro-stripe-{n}")),
        })
        .collect::<Vec<_>>();
    Bundle {
        id: "retro-stripe".into(),
        name: "Retro Stripe".into(),
        icons: IconStyle::Original,
        theme: bgs[0].theme.clone(),
        backdrop: Backdrop::Images(bgs),
        builtin: true,
    }
}

/// Picker-order rank of built-in ids: Wallpaper (auto) · Retro Stripe ·
/// Outrun · Omarchy themes · (user themes after).
fn rank(id: &str) -> u8 {
    match id {
        WALLPAPER => 0,
        "retro-stripe" => 1,
        "outrun" => 2,
        _ => 3,
    }
}

/// Every bundle in picker order: built-ins first, then user bundles by name.
/// A broken user bundle is skipped and reported, never fatal.
pub fn list(user_dir: Option<&Path>) -> (Vec<Bundle>, Vec<Error>) {
    let mut out = vec![Bundle::wallpaper()];
    let mut errs = vec![];
    out.push(retro_stripe());
    for n in builtin_names().filter(|n| !n.starts_with("retro-stripe-")) {
        let mut theme = builtin(n).expect("builtin parses");
        enforce_contrast(&mut theme);
        out.push(Bundle { id: n.into(), name: title(n), icons: IconStyle::Original, backdrop: Backdrop::Generated, theme: Some(theme), builtin: true });
    }
    out.sort_by_key(|b| rank(&b.id));
    let mut user = vec![];
    if let Some(dir) = user_dir {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            // themes/wallpaper/ is Tang's own dump of the generated palette,
            // not a bundle: it must never shadow Wallpaper (auto).
            if p.file_name().is_some_and(|n| n == WALLPAPER) {
                continue;
            }
            if p.join("colors.toml").is_file() {
                match load_dir(&p, IconStyle::Tinted) {
                    Ok(b) => user.push(b),
                    Err(e) => errs.push(e),
                }
            }
        }
    }
    user.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    // A user bundle with a built-in's id replaces it in place.
    for u in user {
        match out.iter().position(|b| b.id == u.id) {
            Some(i) => out[i] = u,
            None => out.push(u),
        }
    }
    (out, errs)
}

/// Resolve a bundle id from config / a workspace override. `"default"`
/// means the config default; an unknown or broken id falls back to
/// Wallpaper (auto) so a removed user theme never breaks home.
pub fn resolve<'a>(bundles: &'a [Bundle], id: &str, config_default: &str) -> &'a Bundle {
    let id = if id == "default" { config_default } else { id };
    bundles.iter().find(|b| b.id == id).or_else(|| bundles.iter().find(|b| b.id == WALLPAPER)).unwrap_or(&bundles[0])
}

/// Whether light/dark is decided by `palette_mode` + wallpaper luminance
/// (only Wallpaper (auto)); fixed bundles use their `colors.toml` mode.
pub fn uses_palette_mode(b: &Bundle) -> bool {
    b.backdrop == Backdrop::System
}

/// WCAG AA ratios the import enforces (text on bg/surface, accent on bg).
pub const MIN_TEXT: f64 = 4.5;
pub const MIN_ACCENT: f64 = 3.0;
/// Dim text (`text_dim`) on bg/surface.
pub const MIN_DIM: f64 = 3.0;

/// Fix an imported palette so text and accent clear AA on background and
/// surface, moving only lightness (away from the background). Returns the
/// names of the fields that were changed.
pub fn enforce_contrast(t: &mut Theme) -> Vec<&'static str> {
    let dark = t.palette.mode == Mode::Dark;
    let bgs = [t.palette.background, t.palette.lighter_background];
    let mut changed = vec![];
    let p = &mut t.palette;
    for (name, c, min) in [
        ("bright_foreground", &mut p.bright_foreground, MIN_TEXT),
        ("foreground", &mut p.foreground, MIN_TEXT),
        ("accent", &mut p.accent, MIN_ACCENT),
        ("dark_foreground", &mut p.dark_foreground, MIN_DIM),
    ] {
        let worst = |c: crate::Oklch| bgs.iter().map(|b| contrast_ratio(c.to_rgb_in(Gamut::Srgb), b.to_rgb_in(Gamut::Srgb))).fold(f64::INFINITY, f64::min);
        if worst(*c) >= min {
            continue;
        }
        let step = if dark { 0.01 } else { -0.01 };
        while worst(*c) < min && (0.0..=1.0).contains(&(c.l + step)) {
            c.l += step;
        }
        changed.push(name);
    }
    changed
}

/// Import an Omarchy theme folder (already copied out of SAF into `src`):
/// validate `colors.toml`, enforce contrast, copy backgrounds into
/// `themes_dir/‹id›`. Icon style defaults to tinted.
pub fn import(src: &Path, themes_dir: &Path) -> Result<Bundle, Error> {
    let id = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "imported".into());
    let err = |msg: String| Error::Parse { name: id.clone(), msg };
    let mut b = load_dir(src, IconStyle::Tinted)?;
    let theme = b.theme.as_mut().expect("dir bundles have a theme");
    enforce_contrast(theme);
    let dest = themes_dir.join(&id);
    fs::create_dir_all(dest.join("backgrounds")).map_err(|e| err(e.to_string()))?;
    fs::write(dest.join("colors.toml"), theme.palette.to_toml_hex()).map_err(|e| err(e.to_string()))?;
    if let Ok(meta) = fs::read_to_string(src.join("tang.toml")) {
        fs::write(dest.join("tang.toml"), meta).map_err(|e| err(e.to_string()))?;
    }
    for img in image_files(src) {
        let to = dest.join("backgrounds").join(img.file_name().unwrap());
        fs::copy(&img, to).map_err(|e| err(e.to_string()))?;
        let side = img.with_extension("toml");
        if side.is_file() {
            fs::copy(&side, dest.join("backgrounds").join(side.file_name().unwrap())).map_err(|e| err(e.to_string()))?;
        }
    }
    b = load_dir(&dest, IconStyle::Tinted)?;
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_theme(dir: &Path, src: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("colors.toml"), src).unwrap();
    }

    fn nord_src() -> String {
        builtin("nord").unwrap().palette.to_toml_hex()
    }

    #[test]
    fn icon_style_parses() {
        assert_eq!(IconStyle::parse("tinted"), Some(IconStyle::Tinted));
        assert_eq!(IconStyle::parse("pack:com.x"), Some(IconStyle::Pack("com.x".into())));
        assert_eq!(IconStyle::parse("pack:"), None);
        assert_eq!(IconStyle::parse("neon"), None);
    }

    #[test]
    fn picker_order_and_wallpaper_first() {
        let tmp = tempfile::tempdir().unwrap();
        write_theme(&tmp.path().join("zed"), &nord_src());
        write_theme(&tmp.path().join("alpha"), &nord_src());
        let (b, errs) = list(Some(tmp.path()));
        assert!(errs.is_empty());
        assert_eq!(b[0].id, WALLPAPER);
        assert_eq!(b[0].backdrop, Backdrop::System);
        let n = b.len();
        assert_eq!([b[n - 2].id.as_str(), b[n - 1].id.as_str()], ["alpha", "zed"]);
        assert!(b.iter().all(|x| x.id == WALLPAPER || x.theme.is_some()));
    }

    #[test]
    fn wallpaper_dump_dir_does_not_shadow_auto() {
        let tmp = tempfile::tempdir().unwrap();
        write_theme(&tmp.path().join(WALLPAPER), &nord_src());
        let (b, _) = list(Some(tmp.path()));
        assert_eq!(b[0].backdrop, Backdrop::System);
        assert_eq!(b.iter().filter(|x| x.id == WALLPAPER).count(), 1);
    }

    #[test]
    fn broken_user_bundle_is_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        write_theme(&tmp.path().join("bad"), "mode = \"dark\"");
        let (b, errs) = list(Some(tmp.path()));
        assert_eq!(errs.len(), 1);
        assert!(!b.iter().any(|x| x.id == "bad"));
    }

    #[test]
    fn backgrounds_cycle_and_meta() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("retro-stripe");
        write_theme(&d, &nord_src());
        fs::create_dir_all(d.join("backgrounds")).unwrap();
        for f in ["2-chevron.png", "1-memphis.png", "notes.txt"] {
            fs::write(d.join("backgrounds").join(f), b"x").unwrap();
        }
        fs::write(d.join("tang.toml"), "name = \"Retro Stripe\"\nicons = \"original\"\n").unwrap();
        let b = load_dir(&d, IconStyle::Tinted).unwrap();
        assert_eq!(b.name, "Retro Stripe");
        assert_eq!(b.icons, IconStyle::Original);
        assert!(b.can_cycle());
        assert_eq!(b.background(0).unwrap().image, Image::File(d.join("backgrounds/1-memphis.png")));
        assert_eq!(b.background(0).unwrap().name, "Memphis");
        assert_eq!(b.next_background(1), 0);
        assert_eq!(b.subtitle(), "2 backgrounds · original");
    }

    #[test]
    fn per_background_palette_sidecar() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("duo");
        write_theme(&d, &nord_src());
        fs::create_dir_all(d.join("backgrounds")).unwrap();
        fs::write(d.join("backgrounds/day.png"), b"x").unwrap();
        fs::write(d.join("backgrounds/night.png"), b"x").unwrap();
        fs::write(d.join("backgrounds/day.toml"), builtin("catppuccin-latte").unwrap().palette.to_toml_hex()).unwrap();
        let b = load_dir(&d, IconStyle::Tinted).unwrap();
        assert_eq!(b.theme_at(0).unwrap().palette.mode, Mode::Light);
        assert_eq!(b.theme_at(1).unwrap().palette.mode, Mode::Dark);
    }

    #[test]
    fn no_backgrounds_means_generated() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("everforest-dark");
        write_theme(&d, &nord_src());
        let b = load_dir(&d, IconStyle::Tinted).unwrap();
        assert_eq!(b.backdrop, Backdrop::Generated);
        assert_eq!(b.name, "Everforest Dark");
        assert!(!b.can_cycle());
    }

    #[test]
    fn import_fixes_contrast_and_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("in/murky");
        let mut t = builtin("nord").unwrap();
        // Text nearly the colour of the background.
        t.palette.bright_foreground = t.palette.background;
        t.palette.bright_foreground.l += 0.05;
        write_theme(&src, &t.palette.to_toml_hex());
        fs::create_dir_all(src.join("backgrounds")).unwrap();
        fs::write(src.join("backgrounds/a.jpg"), b"x").unwrap();
        let themes = tmp.path().join("themes");
        let b = import(&src, &themes).unwrap();
        assert_eq!(b.icons, IconStyle::Tinted);
        assert!(themes.join("murky/backgrounds/a.jpg").is_file());
        let th = b.theme.unwrap();
        assert!(contrast_ratio(th.text(), th.bg()) >= MIN_TEXT - 0.05);
    }

    /// Phase 8 a11y gate: every built-in bundle (each background's theme
    /// too) as drawn: `text` on `bg`/`surface` ≥ 4.5:1, `text_dim` ≥ 3:1.
    #[test]
    fn every_builtin_bundle_meets_text_contrast() {
        let (bundles, _) = list(None);
        let mut bad = vec![];
        for b in bundles.iter().filter(|b| b.id != WALLPAPER) {
            let n = match &b.backdrop { Backdrop::Images(v) => v.len().max(1), _ => 1 };
            for i in 0..n {
                let Some(th) = b.theme_at(i) else { continue };
                for (role, c, min) in [("text", th.text(), MIN_TEXT), ("text_dim", th.text_dim(), MIN_DIM)] {
                    for (bn, bg) in [("bg", th.bg()), ("surface", th.surface())] {
                        let r = contrast_ratio(c, bg);
                        if r < min { bad.push(format!("{}[{i}] {role}/{bn} = {r:.2}", b.id)); }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "contrast failures:\n{}", bad.join("\n"));
    }

    #[test]
    fn retro_stripe_and_outrun_pass_aa() {
        for n in builtin_names().filter(|n| n.starts_with("retro-stripe") || *n == "outrun") {
            let mut t = builtin(n).unwrap();
            assert!(enforce_contrast(&mut t).is_empty(), "{n} fails AA: {:?}", enforce_contrast(&mut builtin(n).unwrap()));
        }
        assert_eq!(builtin("retro-stripe-topo").unwrap().palette.mode, Mode::Dark);
    }

    #[test]
    fn retro_stripe_sorts_before_omarchy() {
        let (b, _) = list(None);
        let ids: Vec<_> = b.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids[0], WALLPAPER);
        assert_eq!(ids[1], "retro-stripe");
        assert_eq!(ids[2], "outrun");
        assert!(!ids.iter().any(|i| i.starts_with("retro-stripe-")));
        let rs = &b[1];
        assert!(rs.can_cycle());
        assert_eq!(rs.subtitle(), "6 backgrounds · original");
        assert_eq!(rs.background(2).unwrap().image, Image::Asset("bundles/retro-stripe/topo.svg".into()));
        assert_eq!(rs.theme_at(2).unwrap().palette.mode, Mode::Dark);
        assert_eq!(rs.theme_at(0).unwrap().palette.mode, Mode::Light);
    }

    #[test]
    fn resolve_default_and_fallback() {
        let (b, _) = list(None);
        assert_eq!(resolve(&b, "default", "outrun").id, "outrun");
        assert_eq!(resolve(&b, "nord", "outrun").id, "nord");
        assert_eq!(resolve(&b, "deleted-user-theme", "outrun").id, WALLPAPER);
        assert_eq!(resolve(&b, "default", "wallpaper").id, WALLPAPER);
        assert!(uses_palette_mode(resolve(&b, "wallpaper", "")));
        assert!(!uses_palette_mode(resolve(&b, "nord", "")));
    }

    #[test]
    fn old_config_theme_names_still_resolve() {
        // Pre-bundle configs name a builtin palette or "wallpaper".
        let (b, _) = list(None);
        for old in ["wallpaper", "tokyo-night", "catppuccin", "catppuccin-latte", "gruvbox", "nord", "rose-pine", "everforest", "kanagawa"] {
            assert_eq!(resolve(&b, old, "wallpaper").id, old);
        }
    }

    #[test]
    fn good_palette_is_untouched() {
        // Once fixed, a palette that passes is left exactly as it is.
        let mut t = builtin("tokyo-night").unwrap();
        assert_eq!(enforce_contrast(&mut t), vec!["dark_foreground"]);
        let before = t.clone();
        assert!(enforce_contrast(&mut t).is_empty());
        assert_eq!(t, before);
    }
}
