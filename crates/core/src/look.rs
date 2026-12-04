//! Theme presets and per-workspace looks (docs/specs/theme-presets.md).
//!
//! A theme bundle is a read-only **preset**. A **look** is what a workspace
//! actually shows: wallpaper, colours and icons, each edited on its own.
//! Applying a preset copies its values into the look once; nothing reads the
//! bundle afterwards to decide what to show, so nothing is ever reverted.
//! "Modified" is derived (look vs. what its stamp would produce), never stored.

use std::collections::BTreeMap;

use tang_theme::bundle::{self, Backdrop, Bundle, IconStyle};
use tang_theme::Palette;
use serde::{Deserialize, Serialize};

use crate::config::{Config, PaletteConfig, PaletteMode, PaletteVibrance, State};
use crate::layout::Layout;

/// Key of the default look in `state.looks` (target of `inherit = true`).
pub const DEFAULT_LOOK: &str = "default";

/// Prefix of workspace look keys.
const WS_PREFIX: &str = "ws-";

/// `state.looks` key of a workspace's look.
pub fn ws_key(ws_id: &str) -> String {
    format!("{WS_PREFIX}{ws_id}")
}

/// Where a look's system wallpaper comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WallpaperSrc {
    /// Tang sets nothing: whatever the system wallpaper is.
    #[default]
    System,
    /// Background `bg` of bundle `id` (or its generated ridges).
    Bundle { id: String, bg: u32 },
    /// An image Tang owns (adopted external wallpaper, path under files/).
    File { path: String },
}

/// Where a look's UI colours come from.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ColorSrc {
    /// Monet/seed from the current system wallpaper, with the tuning that
    /// used to live in config.toml (`palette_mode`, `[palette]`).
    Wallpaper {
        #[serde(default)]
        mode: PaletteMode,
        #[serde(default)]
        vibrance: PaletteVibrance,
        #[serde(default)]
        hue_shift: f64,
    },
    /// A frozen copy of a theme's palettes (copied out of the preset, not
    /// referenced): `palette`, plus the same theme in the other mode when
    /// it has one. [`Look::dark`] picks which is shown.
    Fixed {
        palette: Palette,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other: Option<Palette>,
    },
}

impl Default for ColorSrc {
    fn default() -> Self {
        ColorSrc::Wallpaper { mode: PaletteMode::default(), vibrance: PaletteVibrance::default(), hue_shift: 0.0 }
    }
}

impl PartialEq for ColorSrc {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (ColorSrc::Wallpaper { mode: a, vibrance: b, hue_shift: c }, ColorSrc::Wallpaper { mode: x, vibrance: y, hue_shift: z }) => a == x && b == y && c == z,
            // Palettes round-trip through text at 8 decimals: compare as stored.
            (ColorSrc::Fixed { palette: a, other: x }, ColorSrc::Fixed { palette: b, other: y }) => {
                palette_eq(a, b)
                    && match (x, y) {
                        (Some(x), Some(y)) => palette_eq(x, y),
                        (None, None) => true,
                        _ => false,
                    }
            }
            _ => false,
        }
    }
}

/// Palette equality as stored (OKLCH text), so a palette read back from
/// state.toml still equals the preset's in-memory one.
pub fn palette_eq(a: &Palette, b: &Palette) -> bool {
    // Text at 8 decimals can round one digit differently on a re-read, so
    // fall back to the colours as drawn.
    a == b
        || toml::to_string(a).ok() == toml::to_string(b).ok()
        || (a.mode == b.mode && a.colors().iter().zip(b.colors().iter()).all(|((_, x), (_, y))| x.to_rgb() == y.to_rgb()))
}

impl ColorSrc {
    pub fn from_config(c: &Config) -> Self {
        ColorSrc::Wallpaper { mode: c.palette_mode, vibrance: c.palette.vibrance, hue_shift: c.palette.hue_shift }
    }
    /// Fixed colours copied from `b` with background `bg`, `dark` first.
    pub fn fixed_from(b: &Bundle, bg: usize, dark: bool) -> Option<ColorSrc> {
        let main = b.theme_for(bg, dark)?;
        let other = b.theme_for(bg, !dark).filter(|o| !palette_eq(&o.palette, &main.palette));
        Some(ColorSrc::Fixed { palette: main.palette.clone(), other: other.map(|o| o.palette.clone()) })
    }
    pub fn is_wallpaper(&self) -> bool {
        matches!(self, ColorSrc::Wallpaper { .. })
    }
    /// Tuning of a `Wallpaper` source (mode, `[palette]`).
    pub fn tuning(&self) -> Option<(PaletteMode, PaletteConfig)> {
        match self {
            ColorSrc::Wallpaper { mode, vibrance, hue_shift } => Some((*mode, PaletteConfig { vibrance: *vibrance, hue_shift: *hue_shift })),
            ColorSrc::Fixed { .. } => None,
        }
    }
}

/// Which preset a look was last stamped from (provenance only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetStamp {
    pub id: String,
    #[serde(default)]
    pub bg: u32,
    /// [`fingerprint`] of the bundle when stamped ("" for the auto preset).
    #[serde(default)]
    pub fingerprint: String,
}

/// The live, editable state of one workspace (or the default look).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Look {
    /// Follow `[looks.default]` (migrated `theme = "default"`). Any edit forks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inherit: bool,
    pub wallpaper: WallpaperSrc,
    pub colors: ColorSrc,
    /// "original" | "tinted" | "pack:‹pkg›".
    pub icons: String,
    /// Light/dark, the user's own setting. Applying a theme sets it from
    /// the background's suggestion; changing the wallpaper never flips it.
    /// `None` (older looks): fixed colours show in their own mode and
    /// wallpaper colours follow their `mode`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<PresetStamp>,
    /// Icon shape (`IconShape::index`) this look's workspace shows. `None`
    /// (older looks): filled from the global setting on start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<u8>,
}

/// Stable content fingerprint of a bundle (backdrop, colours, icons).
pub fn fingerprint(b: &Bundle) -> String {
    use std::hash::{Hash, Hasher};
    if b.id == bundle::WALLPAPER {
        return String::new();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{:?}|{:?}|{:?}", b.backdrop, b.theme, b.icons).hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Clamp a background index into the bundle's range (0 when it has none).
pub fn clamp_bg(b: &Bundle, bg: u32) -> u32 {
    match &b.backdrop {
        Backdrop::Images(v) if !v.is_empty() => bg.min(v.len() as u32 - 1),
        _ => 0,
    }
}

impl Look {
    /// What applying preset `b` with background `bg` produces. A wallpaper
    /// preset keeps `tuning` (the look's own palette mode / vibrance), so
    /// slider tweaks are not "remixing".
    pub fn from_preset(b: &Bundle, bg: u32, tuning: Option<(PaletteMode, PaletteConfig)>) -> Look {
        let bg = clamp_bg(b, bg);
        let icons = b.icons.as_config();
        let stamp = PresetStamp { id: b.id.clone(), bg, fingerprint: fingerprint(b) };
        if bundle::uses_palette_mode(b) {
            let (mode, pc) = tuning.unwrap_or_default();
            let dark = match mode {
                PaletteMode::Dark => Some(true),
                PaletteMode::Light => Some(false),
                _ => None,
            };
            return Look {
                inherit: false,
                wallpaper: WallpaperSrc::System,
                colors: ColorSrc::Wallpaper { mode, vibrance: pc.vibrance, hue_shift: pc.hue_shift },
                icons,
                dark,
                preset: Some(stamp),
                shape: b.shape.map(|s| s.index()),
            };
        }
        let dark = b.suggests_dark(bg as usize);
        let colors = ColorSrc::fixed_from(b, bg as usize, dark).unwrap_or_else(|| {
            let (mode, pc) = tuning.unwrap_or_default();
            ColorSrc::Wallpaper { mode, vibrance: pc.vibrance, hue_shift: pc.hue_shift }
        });
        Look { inherit: false, wallpaper: WallpaperSrc::Bundle { id: b.id.clone(), bg }, colors, icons, dark: Some(dark), preset: Some(stamp), shape: b.shape.map(|s| s.index()) }
    }

    /// A look on a theme's colours whose wallpaper is another background of
    /// that same theme takes that background's colours (and light/dark), so
    /// colours always follow the theme (user, 2026-12-04). True if changed.
    pub fn follow_theme_bg(&mut self, bundles: &[Bundle]) -> bool {
        let (WallpaperSrc::Bundle { id, bg }, Some(p), ColorSrc::Fixed { .. }) = (&self.wallpaper, &self.preset, &self.colors) else { return false };
        if &p.id != id || p.bg == *bg {
            return false;
        }
        let Some(b) = bundles.iter().find(|b| &b.id == id) else { return false };
        let bg = *bg;
        let dark = b.suggests_dark(bg as usize);
        let Some(colors) = ColorSrc::fixed_from(b, bg as usize, dark) else { return false };
        self.colors = colors;
        self.dark = Some(dark);
        if let Some(p) = self.preset.as_mut() {
            p.bg = bg;
        }
        true
    }

    /// Re-stamp this look from `b` (picker tap / Re-apply). Keeps the look's
    /// wallpaper-colour tuning if it has one.
    pub fn apply_preset(&mut self, b: &Bundle, bg: u32) {
        let tuning = self.colors.tuning();
        let shape = self.shape;
        *self = Look::from_preset(b, bg, tuning);
        // A theme without a shape keeps the one this look had.
        self.shape = self.shape.or(shape);
    }

    /// The fixed palette shown now (by [`Look::dark`]); `None` for
    /// wallpaper colours.
    pub fn fixed_palette(&self) -> Option<&Palette> {
        let ColorSrc::Fixed { palette, other } = &self.colors else { return None };
        let Some(dark) = self.dark else { return Some(palette) };
        let want = if dark { tang_theme::Mode::Dark } else { tang_theme::Mode::Light };
        Some([Some(palette), other.as_ref()].into_iter().flatten().find(|p| p.mode == want).unwrap_or(palette))
    }

    /// Whether this look is shown dark, given what wallpaper colours would
    /// pick (`auto_dark`, for an unset look on wallpaper colours).
    pub fn is_dark(&self, auto_dark: bool) -> bool {
        match (self.dark, self.fixed_palette()) {
            (Some(d), _) => d,
            (None, Some(p)) => p.mode == tang_theme::Mode::Dark,
            (None, None) => auto_dark,
        }
    }

    /// The Light/Dark control: the user's choice, kept until they change it.
    pub fn set_dark(&mut self, dark: bool) {
        self.inherit = false;
        self.dark = Some(dark);
        if let ColorSrc::Wallpaper { mode, .. } = &mut self.colors {
            *mode = if dark { PaletteMode::Dark } else { PaletteMode::Light };
        }
    }

    pub fn icon_style(&self) -> IconStyle {
        IconStyle::parse(&self.icons).unwrap_or(IconStyle::Original)
    }

    /// The stamped preset, if it still exists.
    pub fn preset_bundle<'a>(&self, bundles: &'a [Bundle]) -> Option<&'a Bundle> {
        let id = &self.preset.as_ref()?.id;
        bundles.iter().find(|b| &b.id == id)
    }

    /// Any field differs from what the stamp would produce. A look with no
    /// stamp is never "modified" (it is just the user's own). A stamp whose
    /// bundle is gone compares wallpaper only against the stamp itself.
    pub fn is_modified(&self, bundles: &[Bundle]) -> bool {
        let Some(st) = &self.preset else { return false };
        match self.preset_bundle(bundles) {
            Some(b) => {
                let want = Look::from_preset(b, st.bg, self.colors.tuning());
                self.wallpaper != want.wallpaper || self.colors != want.colors || self.icons != want.icons || self.dark != want.dark
            }
            None => !matches!(&self.wallpaper, WallpaperSrc::Bundle { id, bg } if *id == st.id && *bg == st.bg),
        }
    }

    /// The stamped bundle changed since it was applied (picker "update" dot).
    pub fn preset_updated(&self, bundles: &[Bundle]) -> bool {
        match (&self.preset, self.preset_bundle(bundles)) {
            (Some(st), Some(b)) => fingerprint(b) != st.fingerprint,
            _ => false,
        }
    }

    /// `>theme next`: next background of the wallpaper's bundle. When the
    /// colours are still the stamp's, the palette follows (and the stamp
    /// moves with it); otherwise only the wallpaper moves.
    pub fn next_background(&mut self, bundles: &[Bundle]) -> bool {
        let WallpaperSrc::Bundle { id, bg } = self.wallpaper.clone() else { return false };
        let Some(b) = bundles.iter().find(|b| b.id == id) else { return false };
        if !b.can_cycle() {
            return false;
        }
        let next = b.next_background(bg as usize) as u32;
        let stamped = self.preset.as_ref().is_some_and(|s| s.id == b.id) && !self.is_modified(bundles);
        // A new wallpaper never flips light/dark.
        let dark = self.dark;
        if stamped {
            let icons = self.icons.clone();
            self.apply_preset(b, next);
            self.icons = icons;
            if let Some(d) = dark {
                self.dark = Some(d);
            }
        } else {
            self.wallpaper = WallpaperSrc::Bundle { id: b.id.clone(), bg: next };
            let d = dark.unwrap_or_else(|| b.suggests_dark(bg as usize));
            let colours_follow = ColorSrc::fixed_from(b, bg as usize, d).is_some_and(|c| c == self.colors);
            if colours_follow {
                if let Some(c) = ColorSrc::fixed_from(b, next as usize, d) {
                    self.colors = c;
                }
            }
        }
        true
    }

    /// An external wallpaper was adopted: hang `wallpaper`, and colours come
    /// from it. Returns the previous colours when they were fixed (for undo).
    pub fn adopt_wallpaper(&mut self, wallpaper: WallpaperSrc, last_tuning: Option<(PaletteMode, PaletteConfig)>) -> Option<ColorSrc> {
        self.inherit = false;
        self.wallpaper = wallpaper;
        if self.colors.is_wallpaper() {
            return None;
        }
        let (mut mode, pc) = last_tuning.unwrap_or_default();
        // The user's light/dark survives the new wallpaper.
        if let Some(d) = self.dark {
            mode = if d { PaletteMode::Dark } else { PaletteMode::Light };
        }
        Some(std::mem::replace(&mut self.colors, ColorSrc::Wallpaper { mode, vibrance: pc.vibrance, hue_shift: pc.hue_shift }))
    }
}

/// `[user_wallpaper]`: the user's own system wallpaper from before Tang's
/// first hang (restored when an auto look follows a Tang-hung one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UserWallpaper {
    pub path: String,
}

/// Look in effect for `key` (inherit resolved). Missing → the default look.
pub fn resolve<'a>(looks: &'a BTreeMap<String, Look>, key: &str) -> Option<&'a Look> {
    match looks.get(key) {
        Some(l) if !l.inherit => Some(l),
        _ => looks.get(DEFAULT_LOOK),
    }
}

/// Legacy look for bundle id `id` (config.theme or a workspace's own).
fn legacy_look(bundles: &[Bundle], id: &str, cfg: &Config, state: &State) -> Look {
    let b = bundle::resolve(bundles, id, &cfg.theme);
    let bg = state.bundle_bg.get(&b.id).copied().unwrap_or(0);
    let tuning = Some((cfg.palette_mode, cfg.palette));
    let mut look = Look::from_preset(b, bg, tuning);
    if let Some(i) = state.bundle_icons.get(&b.id).filter(|s| IconStyle::parse(s).is_some()) {
        look.icons = i.clone();
    }
    look
}

/// One-shot migration from `config.theme` / `Workspace.theme` / `bundle_bg`
/// / `bundle_icons` (+ `palette_mode` / `[palette]`) into looks. Gate:
/// `state.looks` empty. Returns whether anything changed. Idempotent.
pub fn migrate(state: &mut State, cfg: &Config, layout: &Layout, bundles: &[Bundle]) -> bool {
    if !state.looks.is_empty() || bundles.is_empty() {
        return false;
    }
    let default = legacy_look(bundles, &cfg.theme, cfg, state);
    let mut looks = BTreeMap::new();
    for w in &layout.workspaces {
        let look = if w.theme.is_empty() || w.theme == "default" {
            Look { inherit: true, ..default.clone() }
        } else {
            legacy_look(bundles, &w.theme, cfg, state)
        };
        looks.insert(ws_key(&w.id), look);
    }
    looks.insert(DEFAULT_LOOK.to_string(), default);
    state.looks = looks;
    state.bundle_bg.clear();
    state.bundle_icons.clear();
    true
}

/// Every workspace has a look: a new one inherits the default.
pub fn ensure(state: &mut State, layout: &Layout) -> bool {
    let mut changed = false;
    for w in &layout.workspaces {
        let k = ws_key(&w.id);
        if !state.looks.contains_key(&k) {
            state.looks.insert(k, Look { inherit: true, ..state.looks.get(DEFAULT_LOOK).cloned().unwrap_or_default() });
            changed = true;
        }
    }
    // Looks of deleted workspaces: dropped, so a new workspace that reuses
    // the id starts on the default instead of the dead one's look.
    let before = state.looks.len();
    state.looks.retain(|k, _| k == DEFAULT_LOOK || !k.starts_with(WS_PREFIX) || layout.workspaces.iter().any(|w| ws_key(&w.id) == *k));
    changed |= state.looks.len() != before;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::WorkspaceLayout;

    fn bundles() -> Vec<Bundle> {
        bundle::list(None).0
    }

    fn layout(themes: &[(&str, &str)]) -> Layout {
        let mut l = Layout::migrate(&Config::default());
        l.workspaces = themes
            .iter()
            .enumerate()
            .map(|(i, (id, t))| {
                let mut w = WorkspaceLayout::new(id, id, i as u32);
                w.theme = t.to_string();
                w
            })
            .collect();
        l
    }

    fn round_trip(s: &State) -> State {
        let txt = toml::to_string_pretty(s).unwrap();
        toml::from_str(&txt).unwrap()
    }

    #[test]
    fn reapply_restores_remixed_preset_exactly() {
        // Device case: Wood stamp, then an external wallpaper adopted
        // (System wallpaper, colours from it) = remixed; a tap restores it.
        let bs = bundles();
        let rs = bs.iter().find(|b| b.id == "wood").unwrap();
        let mut l = Look::from_preset(rs, 2, None);
        l.adopt_wallpaper(WallpaperSrc::System, None);
        assert!(l.is_modified(&bs));
        let bg = l.preset.as_ref().unwrap().bg;
        l.apply_preset(rs, bg);
        assert!(!l.is_modified(&bs));
        assert!(!l.inherit);
        assert_eq!(l.wallpaper, WallpaperSrc::Bundle { id: "wood".into(), bg: 2 });
        assert_eq!(l.colors, ColorSrc::fixed_from(rs, 2, true).unwrap());
        assert_eq!(l, Look::from_preset(rs, 2, None));
    }

    #[test]
    fn auto_default_migrates_to_wallpaper_colours() {
        let mut cfg = Config::default();
        cfg.palette_mode = PaletteMode::Dark;
        cfg.palette.hue_shift = 7.0;
        let mut st = State::default();
        st.bundle_icons.insert("wallpaper".into(), "tinted".into());
        assert!(migrate(&mut st, &cfg, &layout(&[("a", "default")]), &bundles()));
        let d = &st.looks[DEFAULT_LOOK];
        assert_eq!(d.wallpaper, WallpaperSrc::System);
        assert_eq!(d.colors, ColorSrc::Wallpaper { mode: PaletteMode::Dark, vibrance: PaletteVibrance::Auto, hue_shift: 7.0 });
        assert_eq!(d.icons, "tinted");
        assert_eq!(d.preset.as_ref().unwrap().id, "wallpaper");
        assert!(st.looks[&ws_key("a")].inherit);
        assert!(st.bundle_icons.is_empty() && st.bundle_bg.is_empty());
        assert!(d.is_modified(&bundles()), "icon override = remixed");
    }

    #[test]
    fn fixed_bundle_with_bg_and_pack_override() {
        let bs = bundles();
        let cfg = Config { theme: "wood".into(), ..Config::default() };
        let mut st = State::default();
        st.bundle_bg.insert("wood".into(), 3);
        st.bundle_icons.insert("wood".into(), "pack:com.example.icons".into());
        migrate(&mut st, &cfg, &layout(&[("a", "default")]), &bs);
        let d = &st.looks[DEFAULT_LOOK];
        let rs = bs.iter().find(|b| b.id == "wood").unwrap();
        assert_eq!(d.wallpaper, WallpaperSrc::Bundle { id: "wood".into(), bg: 3 });
        assert_eq!(d.colors, ColorSrc::fixed_from(rs, 3, true).unwrap());
        assert_eq!(d.icons, "pack:com.example.icons");
        assert_eq!(d.preset, Some(PresetStamp { id: "wood".into(), bg: 3, fingerprint: fingerprint(rs) }));
        // The icon override counts as an edit; colours and wallpaper are the preset's.
        assert!(d.is_modified(&bs));
    }

    #[test]
    fn per_workspace_override_unknown_and_default() {
        let bs = bundles();
        let cfg = Config { theme: "steel".into(), ..Config::default() };
        let mut st = State::default();
        migrate(&mut st, &cfg, &layout(&[("a", "default"), ("b", "craft"), ("c", "no-such-theme"), ("d", "")]), &bs);
        assert!(st.looks[&ws_key("a")].inherit);
        assert!(st.looks[&ws_key("d")].inherit);
        let b = &st.looks[&ws_key("b")];
        assert!(!b.inherit);
        assert_eq!(b.wallpaper, WallpaperSrc::Bundle { id: "craft".into(), bg: 0 });
        // Unknown id falls back to auto, as before.
        let c = &st.looks[&ws_key("c")];
        assert_eq!(c.wallpaper, WallpaperSrc::System);
        assert!(c.colors.is_wallpaper());
        assert_eq!(resolve(&st.looks, &ws_key("a")).unwrap().preset.as_ref().unwrap().id, "steel");
        assert_eq!(resolve(&st.looks, &ws_key("b")).unwrap().preset.as_ref().unwrap().id, "craft");
    }

    #[test]
    fn removed_builtin_themes_migrate_to_wallpaper_auto() {
        // Retro Stripe, Outrun and the bundled Omarchy themes are gone.
        let bs = bundles();
        let cfg = Config { theme: "retro-stripe".into(), ..Config::default() };
        let mut st = State::default();
        st.bundle_bg.insert("retro-stripe".into(), 4);
        migrate(&mut st, &cfg, &layout(&[("a", "default"), ("b", "tokyo-night"), ("c", "outrun")]), &bs);
        for k in [DEFAULT_LOOK.to_string(), ws_key("b"), ws_key("c")] {
            let l = &st.looks[&k];
            assert_eq!(l.wallpaper, WallpaperSrc::System, "{k}");
            assert!(l.colors.is_wallpaper(), "{k}");
            assert_eq!(l.preset.as_ref().unwrap().id, bundle::WALLPAPER, "{k}");
        }
        // A look already stamped from a removed theme keeps its values.
        let mut l = Look::from_preset(bs.iter().find(|b| b.id == "wood").unwrap(), 1, None);
        l.preset.as_mut().unwrap().id = "outrun".into();
        assert!(l.preset_bundle(&bs).is_none());
        assert!(!l.preset_updated(&bs));
    }

    #[test]
    fn migration_is_idempotent_and_round_trips() {
        let bs = bundles();
        let cfg = Config { theme: "wood".into(), ..Config::default() };
        let mut st = State::default();
        st.bundle_bg.insert("wood".into(), 2);
        let l = layout(&[("a", "default"), ("b", "wallpaper")]);
        assert!(migrate(&mut st, &cfg, &l, &bs));
        let once = st.clone();
        assert!(!migrate(&mut st, &cfg, &l, &bs));
        assert_eq!(st, once);
        let back = round_trip(&st);
        assert_eq!(back.looks, st.looks);
        assert!(!back.looks[DEFAULT_LOOK].is_modified(&bs), "a stored palette still equals the preset");
    }

    #[test]
    fn edits_are_independent_of_the_preset() {
        let bs = bundles();
        let rs = bs.iter().find(|b| b.id == "wood").unwrap();
        let mut look = Look::from_preset(rs, 1, None);
        assert!(!look.is_modified(&bs));
        // Change only the wallpaper: colours and icons stay put.
        let colors = look.colors.clone();
        look.wallpaper = WallpaperSrc::File { path: "looks/x/1.jpg".into() };
        assert_eq!(look.colors, colors);
        assert!(look.is_modified(&bs));
        assert_eq!(look.preset.as_ref().unwrap().id, "wood", "stamp survives edits");
        // Change only the icons.
        let mut l2 = Look::from_preset(rs, 1, None);
        l2.icons = "tinted".into();
        assert_eq!(l2.wallpaper, WallpaperSrc::Bundle { id: "wood".into(), bg: 1 });
        assert!(l2.is_modified(&bs));
        // Re-apply snaps back exactly.
        look.apply_preset(rs, 1);
        assert_eq!(look, Look::from_preset(rs, 1, None));
    }

    #[test]
    fn adopting_a_wallpaper_switches_fixed_colours_to_wallpaper() {
        let bs = bundles();
        let rs = bs.iter().find(|b| b.id == "wood").unwrap();
        let mut look = Look::from_preset(rs, 0, None);
        let undo = look.adopt_wallpaper(WallpaperSrc::File { path: "p.png".into() }, None);
        assert!(matches!(undo, Some(ColorSrc::Fixed { .. })));
        assert!(look.colors.is_wallpaper());
        assert_eq!(look.icons, "original");
        assert!(look.is_modified(&bs));
        // Already from the wallpaper: nothing to undo.
        assert!(look.adopt_wallpaper(WallpaperSrc::System, None).is_none());
    }

    #[test]
    fn next_background_moves_stamp_only_when_unmodified() {
        let bs = bundles();
        let rs = bs.iter().find(|b| b.id == "wood").unwrap();
        let mut look = Look::from_preset(rs, 0, None);
        assert!(look.next_background(&bs));
        assert_eq!(look, Look::from_preset(rs, 1, None));
        // Remixed colours: only the wallpaper moves.
        look.colors = ColorSrc::default();
        assert!(look.next_background(&bs));
        assert_eq!(look.wallpaper, WallpaperSrc::Bundle { id: "wood".into(), bg: 2 });
        assert!(look.colors.is_wallpaper());
        assert_eq!(look.preset.as_ref().unwrap().bg, 1);
    }

    #[test]
    fn removed_bundle_and_out_of_range_bg() {
        let bs = bundles();
        let mut look = Look::from_preset(bs.iter().find(|b| b.id == "craft").unwrap(), 0, None);
        assert!(!look.is_modified(&[]), "gone bundle: compare against the stamp");
        look.wallpaper = WallpaperSrc::System;
        assert!(look.is_modified(&[]));
        let rs = bs.iter().find(|b| b.id == "wood").unwrap();
        assert_eq!(Look::from_preset(rs, 99, None).wallpaper, WallpaperSrc::Bundle { id: "wood".into(), bg: 3 });
    }

    #[test]
    fn ensure_gives_new_workspaces_an_inheriting_look() {
        let bs = bundles();
        let mut st = State::default();
        let mut l = layout(&[("a", "craft")]);
        migrate(&mut st, &Config::default(), &l, &bs);
        l.workspaces.push(WorkspaceLayout::new("z", "z", 1));
        assert!(ensure(&mut st, &l));
        assert!(st.looks[&ws_key("z")].inherit);
        assert!(!ensure(&mut st, &l));
    }

    #[test]
    fn ensure_drops_looks_of_deleted_workspaces() {
        let bs = bundles();
        let mut st = State::default();
        let mut l = layout(&[("a", "craft"), ("z", "craft")]);
        migrate(&mut st, &Config::default(), &l, &bs);
        st.looks.get_mut(&ws_key("z")).unwrap().inherit = false;
        l.workspaces.retain(|w| w.id != "z");
        assert!(ensure(&mut st, &l));
        assert!(!st.looks.contains_key(&ws_key("z")));
        assert!(st.looks.contains_key(DEFAULT_LOOK) && st.looks.contains_key(&ws_key("a")));
        l.workspaces.push(WorkspaceLayout::new("z", "z", 1));
        ensure(&mut st, &l);
        assert!(st.looks[&ws_key("z")].inherit);
    }

    /// Repro (a fixed preset, then a home-only system wallpaper the image of
    /// which can't be copied): an inheriting ws look adopts as System, colours
    /// from the wallpaper, and that survives the state.toml round trip.
    #[test]
    fn adopt_system_into_inheriting_look_round_trips() {
        let b = bundles().into_iter().find(|b| b.id != bundle::WALLPAPER).expect("a fixed preset");
        let palette = b.theme_at(0).expect("a theme").palette.clone();
        let fixed = ColorSrc::Fixed { palette, other: None };
        let mut l = Look { inherit: true, wallpaper: WallpaperSrc::Bundle { id: b.id.clone(), bg: 0 }, colors: fixed.clone(), ..Default::default() };
        let undo = l.adopt_wallpaper(WallpaperSrc::System, None);
        assert_eq!(undo, Some(fixed), "fixed colours handed back for undo");
        assert!(!l.inherit);
        assert_eq!(l.wallpaper, WallpaperSrc::System);
        assert!(l.colors.is_wallpaper());

        let mut looks = BTreeMap::new();
        looks.insert(ws_key("home"), l.clone());
        let text = toml::to_string(&looks).unwrap();
        assert!(!text.contains("inherit"), "inherit=false is written by omission: {text}");
        let back: BTreeMap<String, Look> = toml::from_str(&text).unwrap();
        assert_eq!(back[&ws_key("home")], l);
        assert_eq!(resolve(&back, &ws_key("home")), Some(&l), "resolves to itself, not the default");
    }

    #[test]
    fn light_dark_is_the_users_and_wallpapers_only_suggest() {
        let bs = bundles();
        let stone = bs.iter().find(|b| b.id == "stone").unwrap();
        // Backgrounds 1–2 suggest light, 3–4 dark.
        assert_eq!(Look::from_preset(stone, 0, None).dark, Some(false));
        assert_eq!(Look::from_preset(stone, 2, None).dark, Some(true));
        // Dark mode on Stone 1: allowed, and the dark palette shows.
        let mut l = Look::from_preset(stone, 0, None);
        l.set_dark(true);
        assert_eq!(l.fixed_palette().unwrap().mode, tang_theme::Mode::Dark);
        assert_eq!(l.wallpaper, WallpaperSrc::Bundle { id: "stone".into(), bg: 0 });
        assert!(l.is_modified(&bs));
        // Cycling the wallpaper never flips it, stamped or not.
        for _ in 0..4 {
            assert!(l.next_background(&bs));
            assert_eq!(l.dark, Some(true));
            assert_eq!(l.fixed_palette().unwrap().mode, tang_theme::Mode::Dark);
        }
        let mut m = Look::from_preset(stone, 0, None);
        m.next_background(&bs);
        m.next_background(&bs);
        assert_eq!(m.dark, Some(false), "stamped look keeps light on background 3");
        // An adopted wallpaper keeps it too.
        l.adopt_wallpaper(WallpaperSrc::System, None);
        assert_eq!(l.dark, Some(true));
        assert!(matches!(l.colors, ColorSrc::Wallpaper { mode: PaletteMode::Dark, .. }));
        // Survives state.toml.
        let back: Look = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        // Older looks (no `dark`) show their stored palette's own mode.
        let old = Look { colors: ColorSrc::Fixed { palette: tang_theme::builtin("wood-dark").unwrap().palette, other: None }, ..Default::default() };
        assert!(old.is_dark(false));
        let old: Look = toml::from_str(&toml::to_string(&old).unwrap()).unwrap();
        assert_eq!(old.dark, None);
    }

    /// Each look carries its own icon shape: a theme copies its shape in,
    /// a theme without one (Wallpaper) keeps the look's, and it survives
    /// state.toml.
    #[test]
    fn look_carries_its_shape() {
        let bs = bundles();
        let stone = bs.iter().find(|b| b.id == "stone").unwrap();
        let mut l = Look::from_preset(stone, 0, None);
        assert_eq!(l.shape, Some(bundle::IconShape::Bevel.index()));
        l.shape = Some(bundle::IconShape::Squircle.index());
        l.apply_preset(&Bundle::wallpaper(), 0);
        assert_eq!(l.shape, Some(bundle::IconShape::Squircle.index()));
        l.apply_preset(stone, 0);
        assert_eq!(l.shape, Some(bundle::IconShape::Bevel.index()));
        let back: Look = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back.shape, l.shape);
    }

    /// Icon shape is its own setting (`HomePrefs::icon_shape`): picking one
    /// after a theme leaves the look, and the theme stamp, untouched, and
    /// both survive a restart (state.toml + layout.toml round trip).
    #[test]
    fn shape_change_keeps_the_theme() {
        let bs = bundles();
        let stone = bs.iter().find(|b| b.id == "stone").unwrap();
        let mut st = State::default();
        let mut layout = layout(&[("a", "default")]);
        st.looks.insert(DEFAULT_LOOK.into(), Look::from_preset(stone, 0, None));
        layout.home.icon_shape = stone.shape.unwrap().index();
        let before = st.looks[DEFAULT_LOOK].clone();
        // The user picks Squircle.
        layout.home.icon_shape = bundle::IconShape::Squircle.index();
        let l = &st.looks[DEFAULT_LOOK];
        assert_eq!(l, &before);
        assert_eq!(l.preset.as_ref().unwrap().id, "stone");
        assert!(!l.is_modified(&bs), "still Stone, not remixed");
        assert_eq!((l.icons.as_str(), l.dark), ("tinted", Some(false)));
        assert_eq!(l.wallpaper, WallpaperSrc::Bundle { id: "stone".into(), bg: 0 });
        assert_eq!(l.fixed_palette(), Some(&stone.theme_for(0, false).unwrap().palette));
        // Restart: both files read back.
        let st2 = round_trip(&st);
        let layout2: Layout = toml::from_str(&toml::to_string(&layout).unwrap()).unwrap();
        assert_eq!(bundle::IconShape::from_index(layout2.home.icon_shape), bundle::IconShape::Squircle);
        assert_eq!(st2.looks[DEFAULT_LOOK].preset.as_ref().unwrap().id, "stone");
        assert!(!st2.looks[DEFAULT_LOOK].is_modified(&bs));
    }

    /// Adopting over wallpaper colours keeps them (no undo, no flip).
    #[test]
    fn adopt_keeps_wallpaper_colours() {
        let mut l = Look { inherit: true, ..Default::default() };
        let before = l.colors.clone();
        assert_eq!(l.adopt_wallpaper(WallpaperSrc::System, None), None);
        assert!(!l.inherit);
        assert_eq!(l.colors, before);
    }
}
