//! Phase 5 theme bundles, Omarchy-style: a theme directory sets colours,
//! wallpaper and icons together.
//!
//! ```text
//! themes/‹id›/colors.toml      required
//! themes/‹id›/backgrounds/*    zero or more images (svg/png/jpg/webp/avif);
//!                              `‹stem›.toml` beside one = its own colors.toml
//! themes/‹id›/tang.toml        optional: name, icons = "tinted", shape = "squircle"
//! ```
//!
//! "Wallpaper (auto)" (`id = "wallpaper"`) is not a directory: colours come
//! from the system wallpaper and there is no image.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::corner_shape::{Corner, BEVEL, ICON_SQUIRCLE, NOTCH, ROUND, SCOOP};
use crate::{builtin, contrast_ratio, Error, Gamut, Mode, Theme};

pub const WALLPAPER: &str = "wallpaper";
/// The theme a fresh install starts on (background 1, light).
pub const FIRST_RUN: &str = "tang";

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

/// App icon mask, as the Icon shape setting numbers it (`HomePrefs::icon_shape`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconShape {
    System = 0,
    Circle = 1,
    Squircle = 2,
    Rounded = 3,
    Square = 4,
    Teardrop = 5,
    Bevel = 6,
    Notch = 7,
    Scoop = 8,
    Leaf = 9,
}

impl IconShape {
    pub const ALL: [IconShape; 10] = [Self::System, Self::Circle, Self::Squircle, Self::Rounded, Self::Square, Self::Teardrop, Self::Bevel, Self::Notch, Self::Scoop, Self::Leaf];
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.label() == s)
    }
    /// The setting's index (0 = system mask).
    pub fn index(self) -> u8 {
        self as u8
    }
    pub fn from_index(i: u8) -> Self {
        Self::ALL.get(i as usize).copied().unwrap_or(Self::System)
    }
    /// `shape =` form in `tang.toml`; also the picker subtitle word.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Circle => "circle",
            Self::Squircle => "squircle",
            Self::Rounded => "rounded",
            Self::Square => "square",
            Self::Teardrop => "teardrop",
            Self::Bevel => "bevel",
            Self::Notch => "notch",
            Self::Scoop => "scoop",
            Self::Leaf => "leaf",
        }
    }

    /// Settings / picker label ("Squircle").
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Circle => "Circle",
            Self::Squircle => "Squircle",
            Self::Rounded => "Rounded",
            Self::Square => "Square",
            Self::Teardrop => "Teardrop",
            Self::Bevel => "Bevel",
            Self::Notch => "Notch",
            Self::Scoop => "Scoop",
            Self::Leaf => "Leaf",
        }
    }

    /// The mask as CSS corner-shapes, [TL, TR, BR, BL], radii in px for a
    /// `size` px icon. `None` for System (the platform's adaptive mask).
    /// The one definition: GPUI fills, the desktop host and Android's
    /// `LauncherBridge.shapePath` all follow it.
    pub fn corners(self, size: f32) -> Option<[Corner; 4]> {
        let all = |r: f32, k: f32| Some([Corner::new(size * r, k); 4]);
        match self {
            Self::System => None,
            Self::Circle => all(0.5, ROUND),
            Self::Squircle => all(0.5, ICON_SQUIRCLE),
            Self::Rounded => all(0.30, ROUND),
            Self::Square => all(0.06, ROUND),
            Self::Teardrop => {
                let big = Corner::new(size * 0.5, ROUND);
                Some([big, big, Corner::new(size * 0.12, ROUND), big])
            }
            Self::Bevel => all(0.22, BEVEL),
            Self::Notch => all(NOTCH_R, NOTCH),
            Self::Scoop => all(0.24, SCOOP),
            Self::Leaf => {
                let (big, sharp) = (Corner::new(size * 0.5, ROUND), Corner::new(0.0, ROUND));
                Some([big, sharp, big, sharp])
            }
        }
    }
}

/// Notch corner box, fraction of the icon size. Checked at 24 dp: the
/// cut-outs read as a notched square, not a plus, so no small-size easing.
pub const NOTCH_R: f32 = 0.16;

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
    /// APK asset path (curated themes), e.g. `bundles/stone/1.webp`.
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
    /// Icon shape the theme sets when applied; `None` leaves the user's.
    pub shape: Option<IconShape>,
    pub backdrop: Backdrop,
    /// `None` only for Wallpaper (auto), whose colours are generated at runtime.
    pub theme: Option<Theme>,
    /// The same theme in the other mode (curated themes have both); `None`
    /// = `theme` is used in light and dark alike (imported folders).
    pub alt: Option<Theme>,
    /// Built-in (shipped) rather than in the user themes dir.
    pub builtin: bool,
}

impl Bundle {
    pub fn wallpaper() -> Self {
        Bundle { id: WALLPAPER.into(), name: "Wallpaper (auto)".into(), icons: IconStyle::Original, shape: None, backdrop: Backdrop::System, theme: None, alt: None, builtin: true }
    }

    /// Picker subtitle: "wallpaper kind · icon style".
    pub fn subtitle(&self) -> String {
        let kind = match &self.backdrop {
            Backdrop::System => "system wallpaper".to_string(),
            Backdrop::Images(v) if v.len() > 1 => format!("{} backgrounds", v.len()),
            Backdrop::Images(_) => "1 background".to_string(),
            Backdrop::Generated => "generated wallpaper".to_string(),
        };
        match self.shape {
            Some(sh) => format!("{kind} · {} · {}", self.icons.label(), sh.label()),
            None => format!("{kind} · {}", self.icons.label()),
        }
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

    /// Colours background `i` suggests (its own, else the bundle's in the
    /// background's suggested mode). `None` only for Wallpaper (auto).
    pub fn theme_at(&self, i: usize) -> Option<&Theme> {
        self.theme_for(i, self.suggests_dark(i))
    }

    /// Colours with background `i` in light or dark. Light/dark is the
    /// user's: every theme has both (a one-palette theme uses it for both).
    pub fn theme_for(&self, i: usize, dark: bool) -> Option<&Theme> {
        if let Some(t) = self.background(i).and_then(|b| b.theme.as_ref()) {
            return Some(t);
        }
        let want = if dark { Mode::Dark } else { Mode::Light };
        [self.theme.as_ref(), self.alt.as_ref()].into_iter().flatten().find(|t| t.palette.mode == want).or(self.theme.as_ref())
    }

    /// Light/dark that background `i` suggests when a theme or wallpaper
    /// is first applied: curated themes, backgrounds 1–2 light and 3–4
    /// dark; otherwise the palette's own mode.
    pub fn suggests_dark(&self, i: usize) -> bool {
        if self.builtin && self.alt.is_some() {
            return matches!(&self.backdrop, Backdrop::Images(v) if !v.is_empty() && i % v.len() >= 2);
        }
        let own = self.background(i).and_then(|b| b.theme.as_ref()).or(self.theme.as_ref());
        own.is_some_and(|t| t.palette.mode == Mode::Dark)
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
    shape: Option<String>,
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
    let shape = match meta.shape.as_deref() {
        Some(s) => Some(IconShape::parse(s).ok_or_else(|| err(format!("shape = {s:?}")))?),
        None => None,
    };
    let imgs = backgrounds(dir)?;
    Ok(Bundle {
        name: meta.name.unwrap_or_else(|| title(&id)),
        id,
        icons,
        shape,
        backdrop: if imgs.is_empty() { Backdrop::Generated } else { Backdrop::Images(imgs) },
        theme: Some(theme),
        alt: None,
        builtin: false,
    })
}

/// One of Tang's five curated themes: a wallpaper set, an icon style, an
/// icon shape and colours (generated from the first wallpaper, like the
/// design file's Theme variables).
pub struct Curated {
    pub id: &'static str,
    pub name: &'static str,
    pub icons: IconStyle,
    pub shape: IconShape,
    /// Background names, in the design file's Cover order. APK asset
    /// `bundles/‹id›/‹n›.webp` is background `n` (1-based).
    pub backgrounds: [&'static str; 4],
}

/// The curated themes, in picker order (after Wallpaper (auto)).
pub const CURATED: [Curated; 5] = [
    Curated { id: "stone", name: "Stone", icons: IconStyle::Tinted, shape: IconShape::Bevel, backgrounds: STONE },
    Curated { id: "wood", name: "Wood", icons: IconStyle::Original, shape: IconShape::Rounded, backgrounds: WOOD },
    Curated { id: "steel", name: "Steel", icons: IconStyle::Tinted, shape: IconShape::Notch, backgrounds: STEEL },
    Curated { id: "craft", name: "Craft", icons: IconStyle::Original, shape: IconShape::Scoop, backgrounds: CRAFT },
    Curated { id: "tang", name: "Tang", icons: IconStyle::Original, shape: IconShape::Leaf, backgrounds: TANG },
];

const STONE: [&str; 4] = ["Macaubas Giotto", "Valcamonica", "Tropical Storm", "Nero Assoluto"];
const WOOD: [&str; 4] = ["Rapport", "Lausanne", "NV 3517", "NV 3525"];
const STEEL: [&str; 4] = ["Edelstahl", "Nital Etched", "Montank Black", "Golden Steel"];
const CRAFT: [&str; 4] = ["Craft 1", "Craft 2", "Craft 3", "Craft 4"];
const TANG: [&str; 4] = ["Tang 1", "Tang 2", "Tang 3", "Tang 4"];

impl Curated {
    pub fn bundle(&self) -> Bundle {
        let light = builtin(&format!("{}-light", self.id)).expect("curated light palette");
        let dark = builtin(&format!("{}-dark", self.id)).expect("curated dark palette");
        let bgs = self
            .backgrounds
            .iter()
            .enumerate()
            .map(|(i, n)| Background { name: (*n).into(), image: Image::Asset(format!("bundles/{}/{}.webp", self.id, i + 1)), theme: None })
            .collect();
        Bundle {
            id: self.id.into(),
            name: self.name.into(),
            icons: self.icons.clone(),
            shape: Some(self.shape),
            backdrop: Backdrop::Images(bgs),
            theme: Some(light),
            alt: Some(dark),
            builtin: true,
        }
    }
}

/// Every bundle in picker order: Wallpaper (auto), the curated themes, then
/// user (imported) bundles by name.
/// A broken user bundle is skipped and reported, never fatal.
pub fn list(user_dir: Option<&Path>) -> (Vec<Bundle>, Vec<Error>) {
    let mut out = vec![Bundle::wallpaper()];
    let mut errs = vec![];
    out.extend(CURATED.iter().map(Curated::bundle));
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

    fn wood_src() -> String {
        builtin("wood-dark").unwrap().palette.to_toml_hex()
    }

    #[test]
    fn fresh_install_is_tang_light_original_leaf() {
        let (list, _) = list(None);
        let b = list.iter().find(|b| b.id == FIRST_RUN).expect("first-run theme is curated");
        assert!(!b.suggests_dark(0), "background 1 suggests light");
        assert_eq!(b.theme_for(0, false).unwrap().palette.mode, Mode::Light);
        assert_eq!(b.shape, Some(IconShape::Leaf));
        assert_eq!(b.icons, IconStyle::Original);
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
        write_theme(&tmp.path().join("zed"), &wood_src());
        write_theme(&tmp.path().join("alpha"), &wood_src());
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
        write_theme(&tmp.path().join(WALLPAPER), &wood_src());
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
        let d = tmp.path().join("two-tone");
        write_theme(&d, &wood_src());
        fs::create_dir_all(d.join("backgrounds")).unwrap();
        for f in ["2-chevron.png", "1-memphis.png", "notes.txt"] {
            fs::write(d.join("backgrounds").join(f), b"x").unwrap();
        }
        fs::write(d.join("tang.toml"), "name = \"Two Tone\"\nicons = \"original\"\n").unwrap();
        let b = load_dir(&d, IconStyle::Tinted).unwrap();
        assert_eq!(b.name, "Two Tone");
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
        write_theme(&d, &wood_src());
        fs::create_dir_all(d.join("backgrounds")).unwrap();
        fs::write(d.join("backgrounds/day.png"), b"x").unwrap();
        fs::write(d.join("backgrounds/night.png"), b"x").unwrap();
        fs::write(d.join("backgrounds/day.toml"), builtin("stone-light").unwrap().palette.to_toml_hex()).unwrap();
        let b = load_dir(&d, IconStyle::Tinted).unwrap();
        assert_eq!(b.theme_at(0).unwrap().palette.mode, Mode::Light);
        assert_eq!(b.theme_at(1).unwrap().palette.mode, Mode::Dark);
    }

    #[test]
    fn no_backgrounds_means_generated() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("everforest-dark");
        write_theme(&d, &wood_src());
        let b = load_dir(&d, IconStyle::Tinted).unwrap();
        assert_eq!(b.backdrop, Backdrop::Generated);
        assert_eq!(b.name, "Everforest Dark");
        assert!(!b.can_cycle());
    }

    #[test]
    fn import_fixes_contrast_and_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("in/murky");
        let mut t = builtin("wood-dark").unwrap();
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
                for th in [b.theme_for(i, false), b.theme_for(i, true)].into_iter().flatten() {
                for (role, c, min) in [("text", th.text(), MIN_TEXT), ("text_dim", th.text_dim(), MIN_DIM)] {
                    for (bn, bg) in [("bg", th.bg()), ("surface", th.surface())] {
                        let r = contrast_ratio(c, bg);
                        if r < min { bad.push(format!("{}[{i}] {:?} {role}/{bn} = {r:.2}", b.id, th.palette.mode)); }
                    }
                }
                }
            }
        }
        assert!(bad.is_empty(), "contrast failures:\n{}", bad.join("\n"));
    }

    #[test]
    fn curated_themes_follow_wallpaper_auto() {
        let (b, _) = list(None);
        let ids: Vec<_> = b.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, [WALLPAPER, "stone", "wood", "steel", "craft", "tang"]);
        let want = [
            (IconStyle::Tinted, IconShape::Bevel),
            (IconStyle::Original, IconShape::Rounded),
            (IconStyle::Tinted, IconShape::Notch),
            (IconStyle::Original, IconShape::Scoop),
            (IconStyle::Original, IconShape::Leaf),
        ];
        for (x, (icons, shape)) in b[1..].iter().zip(want) {
            assert_eq!((x.icons.clone(), x.shape), (icons, Some(shape)), "{}", x.id);
            assert!(x.builtin && x.can_cycle());
            assert_eq!(x.background(0).unwrap().image, Image::Asset(format!("bundles/{}/1.webp", x.id)));
            assert_eq!(x.background(3).unwrap().image, Image::Asset(format!("bundles/{}/4.webp", x.id)));
            // Both modes for every background; 1–2 suggest light, 3–4 dark.
            assert_eq!(x.theme_for(0, false).unwrap().palette.mode, Mode::Light);
            assert_eq!(x.theme_for(0, true).unwrap().palette.mode, Mode::Dark);
            assert_eq!(x.theme_for(3, false).unwrap().palette.mode, Mode::Light);
            assert_eq!([0, 1, 2, 3].map(|i| x.suggests_dark(i)), [false, false, true, true]);
            assert_eq!(x.theme_at(2).unwrap().palette.mode, Mode::Dark);
        }
        assert_eq!(b[1].subtitle(), "4 backgrounds · tinted · bevel");
        assert_eq!(b[0].shape, None);
    }

    #[test]
    fn curated_palettes_pass_aa() {
        for c in &CURATED {
            for m in ["light", "dark"] {
                let mut t = builtin(&format!("{}-{m}", c.id)).unwrap();
                assert!(enforce_contrast(&mut t).is_empty(), "{}-{m} fails AA", c.id);
                assert_eq!(format!("{:?}", t.palette.mode).to_lowercase(), m);
            }
        }
    }

    #[test]
    fn icon_shape_round_trips() {
        for s in IconShape::ALL {
            assert_eq!(IconShape::parse(s.label()), Some(s));
            assert_eq!(IconShape::from_index(s.index()), s);
        }
        assert_eq!(IconShape::from_index(10), IconShape::System);
        assert!(IconShape::System.corners(48.0).is_none());
        let c = |s: IconShape| s.corners(100.0).unwrap().map(|x| Corner::new(x.radius.round(), x.k));
        use crate::corner_shape::*;
        assert_eq!(c(IconShape::Bevel)[0], Corner::new(22.0, BEVEL));
        assert_eq!(c(IconShape::Notch)[2], Corner::new(16.0, NOTCH));
        assert_eq!(c(IconShape::Scoop)[1], Corner::new(24.0, SCOOP));
        assert_eq!(c(IconShape::Rounded)[3], Corner::new(30.0, ROUND));
        assert_eq!(c(IconShape::Squircle)[0], Corner::new(50.0, ICON_SQUIRCLE));
        let leaf = c(IconShape::Leaf);
        assert_eq!((leaf[0].radius, leaf[1].radius, leaf[2].radius, leaf[3].radius), (50.0, 0.0, 50.0, 0.0));
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("mine");
        write_theme(&d, &wood_src());
        fs::write(d.join("tang.toml"), "shape = \"teardrop\"\n").unwrap();
        assert_eq!(load_dir(&d, IconStyle::Tinted).unwrap().shape, Some(IconShape::Teardrop));
        fs::write(d.join("tang.toml"), "shape = \"blob\"\n").unwrap();
        assert!(load_dir(&d, IconStyle::Tinted).is_err());
    }

    #[test]
    fn resolve_default_and_fallback() {
        let (b, _) = list(None);
        assert_eq!(resolve(&b, "default", "steel").id, "steel");
        assert_eq!(resolve(&b, "wood", "steel").id, "wood");
        assert_eq!(resolve(&b, "deleted-user-theme", "steel").id, WALLPAPER);
        assert_eq!(resolve(&b, "default", "wallpaper").id, WALLPAPER);
        assert!(uses_palette_mode(resolve(&b, "wallpaper", "")));
        assert!(!uses_palette_mode(resolve(&b, "wood", "")));
    }

    #[test]
    fn removed_theme_ids_fall_back_to_wallpaper_auto() {
        // Saved configs / layouts may name a theme Tang no longer ships.
        let (b, _) = list(None);
        for old in ["tokyo-night", "catppuccin", "catppuccin-latte", "gruvbox", "nord", "rose-pine", "everforest", "kanagawa", "retro-stripe", "outrun"] {
            assert_eq!(resolve(&b, old, "wallpaper").id, WALLPAPER, "{old}");
            assert_eq!(resolve(&b, "default", old).id, WALLPAPER, "default → {old}");
        }
    }

    #[test]
    fn good_palette_is_untouched() {
        // Once fixed, a palette that passes is left exactly as it is.
        let mut t = builtin("wood-dark").unwrap();
        enforce_contrast(&mut t);
        let before = t.clone();
        assert!(enforce_contrast(&mut t).is_empty());
        assert_eq!(t, before);
    }
}
