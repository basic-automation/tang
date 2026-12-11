//! User config (hand-editable, like Omarchy's) and machine state (usage).
//! Both are TOML, written atomically.

use std::fs;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::{App, AppId, Role, Source, Usage};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("parse {path}: {source}")]
    Parse { path: String, source: toml::de::Error },
    #[error("serialize: {0}")]
    Ser(#[from] toml::ser::Error),
}

/// Named set of apps — one swipeable page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub name: String,
    #[serde(default)]
    pub apps: Vec<AppId>,
}

/// Theme name that selects the palette generated from the wallpaper
/// (Android `system_accent*` / `system_neutral*`). The default for new installs.
pub const WALLPAPER_THEME: &str = "wallpaper";

/// Theme used when the wallpaper palette cannot be read (API < 31, JNI error).
pub const FALLBACK_THEME: &str = "stone-light";

/// `palette_mode` in config.toml.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaletteMode {
    /// Dark wallpaper → dark theme, light wallpaper → light theme.
    #[default]
    Wallpaper,
    System,
    Dark,
    Light,
}

impl PaletteMode {
    /// Whether the wallpaper theme is dark, given the system's night mode
    /// and (when known) whether the wallpaper itself is dark.
    pub fn is_dark(self, system_dark: bool, wallpaper_dark: Option<bool>) -> bool {
        match self {
            PaletteMode::Wallpaper => wallpaper_dark.unwrap_or(system_dark),
            PaletteMode::System => system_dark,
            PaletteMode::Dark => true,
            PaletteMode::Light => false,
        }
    }
}

/// `vibrance` in the `[palette]` table: `"auto"` or a number in `0.0..=1.0`.
/// Mirrors `tang_palette::Vibrance` so this crate stays free of colour code.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PaletteVibrance {
    /// Derived from the wallpaper's seed chroma.
    #[default]
    Auto,
    Fixed(f64),
}

impl Serialize for PaletteVibrance {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => s.serialize_str("auto"),
            Self::Fixed(v) => s.serialize_f64(*v),
        }
    }
}

impl<'de> Deserialize<'de> for PaletteVibrance {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Int(i64),
            Num(f64),
            Str(String),
        }
        let v = match Raw::deserialize(d)? {
            Raw::Str(s) if s.eq_ignore_ascii_case("auto") => return Ok(Self::Auto),
            Raw::Str(s) => return Err(serde::de::Error::custom(format!("vibrance must be \"auto\" or 0.0..=1.0, got {s:?}"))),
            Raw::Int(i) => i as f64,
            Raw::Num(f) => f,
        };
        if (0.0..=1.0).contains(&v) {
            Ok(Self::Fixed(v))
        } else {
            Err(serde::de::Error::custom(format!("vibrance must be \"auto\" or 0.0..=1.0, got {v}")))
        }
    }
}

/// `[palette]` in config.toml: how the wallpaper theme is generated.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaletteConfig {
    pub vibrance: PaletteVibrance,
    /// Max degrees named colours lean toward the wallpaper hue (0 = off, max 20).
    #[serde(deserialize_with = "de_hue_shift")]
    pub hue_shift: f64,
}

/// `hue_shift` must be a finite number in 0..=20 (rejects nan/inf, like vibrance).
fn de_hue_shift<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = f64::deserialize(d)?;
    if v.is_finite() && (0.0..=20.0).contains(&v) {
        Ok(v)
    } else {
        Err(serde::de::Error::custom(format!("hue_shift must be 0..=20, got {v}")))
    }
}

impl Default for PaletteConfig {
    fn default() -> Self {
        Self { vibrance: PaletteVibrance::Auto, hue_shift: 0.0 }
    }
}

/// `display_gamut` in config.toml: which colour space the launcher's surface
/// is tagged with. `auto` uses Display-P3 when the display is wide-gamut.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayGamut {
    #[default]
    Auto,
    Srgb,
    P3,
}

impl DisplayGamut {
    /// Whether to try Display-P3, given whether the display supports wide gamut.
    pub fn wants_p3(self, display_wide: bool) -> bool {
        match self {
            Self::Auto => display_wide,
            Self::Srgb => false,
            Self::P3 => true,
        }
    }
}

impl Config {
    /// True when the generated wallpaper theme should be active.
    pub fn wants_wallpaper(&self) -> bool {
        self.theme == WALLPAPER_THEME
    }
}

/// Soft keyboard shown for the search field: letters, or the phone keypad
/// (digits drive T9 matching).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyboardMode {
    #[default]
    Text,
    T9,
}

impl KeyboardMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Text => Self::T9,
            Self::T9 => Self::Text,
        }
    }
}

/// `config.toml`: what the user edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Theme name (builtin or user theme directory), or [`WALLPAPER_THEME`]
    /// for the palette generated from the system's Monet colours.
    pub theme: String,
    /// Light/dark for the wallpaper theme: follow the system, or force one.
    pub palette_mode: PaletteMode,
    /// Surface colour space; read at startup only.
    pub display_gamut: DisplayGamut,
    /// Open the keyboard on the search field when Home is shown.
    pub search_on_home: bool,
    /// Show times as 24-hour ("13:00") instead of 12-hour ("1:00 PM"), app-wide
    /// (Settings › Home screen › "24-hour time"; [`crate::clock`]).
    pub clock_24h: bool,
    /// Dock apps, left to right.
    pub dock: Vec<AppId>,
    pub workspaces: Vec<Workspace>,
    pub search: SearchConfig,
    /// Wallpaper-theme generation options.
    pub palette: PaletteConfig,
}

/// `[search]` in config.toml. Everything optional; defaults are sensible.
///
/// ```toml
/// [search]
/// t9 = true
/// show_reason = true          # "Firefox · browser"
/// max_results = 12
/// settings = true            # system-settings results
/// settings_weight = 0.85      # 0 disables them
/// hidden = ["com.example.bloat"]
///
/// [search.weights]            # 0 disables a source; label match = 1.0
/// permission = 0.3
/// description = 0
///
/// [search.min_chars]          # chars before a source is consulted
/// mime_type = 4
///
/// [search.roles]              # replace the terms a role contributes
/// browser = ["browser", "web", "internet", "www"]
///
/// [search.aliases]            # by package or package/activity
/// "org.mozilla.firefox" = ["ff"]
///
/// [search.tags]
/// "org.thoughtcrime.securesms" = ["family", "work"]
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    /// Treat all-digit queries (2–9) as T9 keypad input.
    pub t9: bool,
    /// Show why a result matched when it wasn't the label.
    pub show_reason: bool,
    /// Show a matched app-shortcut label as the reason. Shortcut labels can be
    /// personal (account, contact), so this can be turned off on its own.
    pub shortcut_reason: bool,
    pub max_results: usize,
    /// AppIds or packages never shown in search.
    pub hidden: Vec<String>,
    /// Keyboard used until the user toggles it (the last choice is then
    /// remembered in state.toml).
    pub default_keyboard: KeyboardMode,
    /// Per-source weight overrides (see [`Source::default_weight`]).
    pub weights: BTreeMap<Source, f64>,
    /// Per-source minimum query length (see [`Source::default_min_chars`]).
    pub min_chars: BTreeMap<Source, usize>,
    /// A keyword shared by more than this fraction of apps is "generic"
    /// (e.g. mime "text"): prefix hits on it are ignored and whole-word hits
    /// count half. 1.0 disables. Only applies with ≥ 10 apps.
    pub generic_fraction: f64,
    /// Per-role keyword overrides (see [`Role::default_keywords`]).
    pub roles: BTreeMap<Role, Vec<String>>,
    pub aliases: BTreeMap<String, Vec<String>>,
    pub tags: BTreeMap<String, Vec<String>>,
    /// Include system-settings screens in results.
    pub settings: bool,
    /// Score multiplier for settings results (below 1.0 so an equally good
    /// app label hit ranks first). 0 disables settings results.
    pub settings_weight: f64,
    /// Include contacts (needs READ_CONTACTS; off until the user turns it on).
    pub contacts: bool,
    /// Shortest query that searches contacts (names are short and common:
    /// one letter would flood the list).
    pub contacts_min_chars: usize,
    /// Send what's typed to DuckDuckGo for suggestions. Off until the user
    /// opts in through the explicit sheet (see `web_suggest`).
    pub web_suggestions: bool,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            t9: true,
            show_reason: true,
            shortcut_reason: true,
            max_results: 12,
            hidden: vec![],
            default_keyboard: KeyboardMode::Text,
            weights: BTreeMap::new(),
            min_chars: BTreeMap::new(),
            generic_fraction: 0.3,
            roles: BTreeMap::new(),
            aliases: BTreeMap::new(),
            tags: BTreeMap::new(),
            settings: true,
            settings_weight: 0.85,
            contacts: false,
            contacts_min_chars: 2,
            web_suggestions: false,
        }
    }
}

fn by_id_or_package<'a>(map: &'a BTreeMap<String, Vec<String>>, id: &AppId) -> impl Iterator<Item = &'a String> {
    [map.get(&id.0), map.get(id.package())].into_iter().flatten().flatten()
}

impl SearchConfig {
    /// Whether a matched keyword may be shown next to the label.
    pub fn shows_reason(&self, k: &crate::Keyword) -> bool {
        self.show_reason && (self.shortcut_reason || k.source != Source::Shortcut)
    }

    pub fn weight(&self, source: Source) -> f64 {
        self.weights.get(&source).copied().unwrap_or_else(|| source.default_weight()).max(0.0)
    }

    pub fn min_chars(&self, source: Source) -> usize {
        self.min_chars.get(&source).copied().unwrap_or_else(|| source.default_min_chars())
    }

    pub fn role_keywords(&self, role: Role) -> Vec<String> {
        match self.roles.get(&role) {
            Some(v) => v.clone(),
            None => role.default_keywords().iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn aliases_for(&self, id: &AppId) -> impl Iterator<Item = &String> {
        by_id_or_package(&self.aliases, id)
    }

    pub fn tags_for(&self, id: &AppId) -> impl Iterator<Item = &String> {
        by_id_or_package(&self.tags, id)
    }

    pub fn is_hidden(&self, id: &AppId) -> bool {
        self.hidden.iter().any(|h| *h == id.0 || h == id.package())
    }

    /// Attach config-driven keywords (aliases, tags) to an app. Platform
    /// code calls this after adding platform-derived keywords.
    pub fn decorate(&self, app: &mut App) {
        let aliases: Vec<String> = self.aliases_for(&app.id).cloned().collect();
        let tags: Vec<String> = self.tags_for(&app.id).cloned().collect();
        app.add(Source::Alias, aliases);
        app.add(Source::Tag, tags);
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: WALLPAPER_THEME.into(),
            palette_mode: PaletteMode::Wallpaper,
            display_gamut: DisplayGamut::Auto,
            search_on_home: false,
            clock_24h: false,
            dock: vec![],
            workspaces: vec![Workspace { name: "main".into(), apps: vec![] }],
            search: SearchConfig::default(),
            palette: PaletteConfig::default(),
        }
    }
}

/// `state.toml`: what the launcher writes on its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub usage: Usage,
    /// Last keyboard mode the user picked; `None` = use the config default.
    pub keyboard: Option<KeyboardMode>,
    /// Call-recording notes, keyed by file name (see [`crate::recordings`]).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub rec_notes: std::collections::BTreeMap<String, String>,
    /// Recordings: show contact names (READ_CONTACTS asked when enabled).
    pub rec_names: bool,
    /// Recordings: show call direction (READ_CALL_LOG asked when enabled).
    pub rec_direction: bool,
    /// Recordings: remind (only while Tang is open) to review old recordings.
    pub rec_remind: bool,
    /// Last time the review reminder was shown or acted on (epoch s).
    pub rec_reminded: i64,
    /// Theme bundles: background index in use per bundle id (`>theme next`).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bundle_bg: std::collections::BTreeMap<String, u32>,
    /// Theme bundles: icon style override per bundle id ("original" |
    /// "tinted" | "pack:‹pkg›"); missing = the bundle's own.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bundle_icons: std::collections::BTreeMap<String, String>,
    /// Per-workspace looks (`default` + `ws-‹id›`); see [`crate::look`].
    /// Empty = not migrated yet.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub looks: std::collections::BTreeMap<String, crate::look::Look>,
    /// The user's own wallpaper from before Tang first set one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_wallpaper: Option<crate::look::UserWallpaper>,
    /// What Tang last set as the system wallpaper (a look's wallpaper), so a
    /// System-wallpaper look can preview what the phone shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_shows: Option<crate::look::WallpaperSrc>,
    /// How many times the radar's "two fingers move the map" hint has shown (stops at 2).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub radar_hint_seen: u8,
    /// Radar page zoom per page id (Phase 16).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub radar_zoom: std::collections::BTreeMap<String, u8>,
    /// Optional radar source keys the user pasted in (never shipped in the APK).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub radar_rainbow_key: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub radar_weatherapi_key: String,
    /// Requests per month the user's plan allows per metered source (0 = no limit).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub radar_rainbow_limit: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub radar_weatherapi_limit: u32,
    /// Day of the month each plan resets (1–31; 0 = the 1st).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub radar_rainbow_reset: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub radar_weatherapi_reset: u8,
    /// Requests sent per metered source this month (by source id).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub radar_usage: std::collections::BTreeMap<String, RadarUsage>,
}

/// One metered radar source's count for a billing period (yyyymm of its first day).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadarUsage {
    pub month: u32,
    pub used: u32,
    #[serde(default)]
    pub blocked_until: i64,
}

fn is_zero_u32(v: &u32) -> bool { *v == 0 }

/// Load TOML from `path`; a missing file yields `T::default()`.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T, Error> {
    match fs::read_to_string(path) {
        Ok(s) => toml::from_str(&s).map_err(|source| Error::Parse { path: path.display().to_string(), source }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

/// Write TOML atomically (temp file + rename) so a crash never leaves a
/// half-written config.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), Error> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = unique_tmp(path);
    let r = fs::write(&tmp, toml::to_string_pretty(value)?).and_then(|_| fs::rename(&tmp, path));
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(r?)
}

/// `<path>.<pid>.<n>.tmp`: concurrent writers never share a temp file, so one
/// cannot truncate or rename away another's. (Ordering between snapshots is
/// the caller's job; see the launcher's serial writer.)
pub fn unique_tmp(path: &Path) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let mut name = path.file_name().map(|s| s.to_os_string()).unwrap_or_default();
    name.push(format!(".{}.{n}.tmp", std::process::id()));
    path.with_file_name(name)
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, Error> {
        load(path)
    }
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        save(path, self)
    }
}

impl State {
    pub fn load(path: &Path) -> Result<Self, Error> {
        load(path)
    }
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        save(path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::load(&dir.path().join("nope.toml")).unwrap(), Config::default());
    }

    #[test]
    fn config_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/config.toml");
        let mut c = Config::default();
        c.theme = "wood".into();
        c.dock = vec!["org.signal/Main".into()];
        c.workspaces.push(Workspace { name: "work".into(), apps: vec!["a/B".into()] });
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p).unwrap(), c);
    }

    #[test]
    fn partial_config_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "theme = \"gruvbox\"\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.theme, "gruvbox");
        assert_eq!(c.workspaces, Config::default().workspaces);
    }

    #[test]
    fn wallpaper_is_the_default_theme() {
        let c = Config::default();
        assert_eq!(c.theme, WALLPAPER_THEME);
        assert!(c.wants_wallpaper());
        assert_eq!(c.palette_mode, PaletteMode::Wallpaper);
        // An empty / theme-less file (new-style install) gets the wallpaper too.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "[search]\nt9 = true\n").unwrap();
        assert!(Config::load(&p).unwrap().wants_wallpaper());
    }

    #[test]
    fn explicit_theme_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "theme = \"wood\"\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.theme, "wood");
        assert!(!c.wants_wallpaper());
    }

    #[test]
    fn display_gamut_parses() {
        let c: Config = toml::from_str("display_gamut = \"p3\"\n").unwrap();
        assert_eq!(c.display_gamut, DisplayGamut::P3);
        assert_eq!(Config::default().display_gamut, DisplayGamut::Auto);
        assert!(DisplayGamut::Auto.wants_p3(true) && !DisplayGamut::Auto.wants_p3(false));
        assert!(!DisplayGamut::Srgb.wants_p3(true) && DisplayGamut::P3.wants_p3(false));
    }

    #[test]
    fn palette_table_parses() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.palette, PaletteConfig::default());
        let c: Config = toml::from_str("[palette]\nvibrance = \"auto\"\nhue_shift = 10\n").unwrap();
        assert_eq!(c.palette, PaletteConfig { vibrance: PaletteVibrance::Auto, hue_shift: 10.0 });
        for bad in ["nan", "inf", "-1", "21"] {
            assert!(toml::from_str::<Config>(&format!("[palette]\nhue_shift = {bad}\n")).is_err(), "{bad}");
        }
        let c: Config = toml::from_str("[palette]\nvibrance = 0.7\n").unwrap();
        assert_eq!(c.palette.vibrance, PaletteVibrance::Fixed(0.7));
        let c: Config = toml::from_str("[palette]\nvibrance = 1\n").unwrap();
        assert_eq!(c.palette.vibrance, PaletteVibrance::Fixed(1.0));
        for bad in ["vibrance = 1.5", "vibrance = \"loud\"", "vibrance = -0.1", "colour = 1"] {
            assert!(toml::from_str::<Config>(&format!("[palette]\n{bad}\n")).is_err(), "{bad}");
        }
        // Round-trips through the serializer.
        let c = Config { palette: PaletteConfig { vibrance: PaletteVibrance::Fixed(0.5), hue_shift: 3.0 }, ..Config::default() };
        let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.palette, c.palette);
    }

    #[test]
    fn palette_mode_parses_and_resolves() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "palette_mode = \"light\"\n").unwrap();
        let m = Config::load(&p).unwrap().palette_mode;
        assert_eq!(m, PaletteMode::Light);
        assert!(!m.is_dark(true, Some(true)));
        assert!(PaletteMode::Dark.is_dark(false, Some(false)));
        assert!(PaletteMode::System.is_dark(true, Some(false)));
        assert!(!PaletteMode::System.is_dark(false, Some(true)));
        // Wallpaper mode follows the wallpaper, falling back to the system.
        assert!(PaletteMode::Wallpaper.is_dark(false, Some(true)));
        assert!(!PaletteMode::Wallpaper.is_dark(true, Some(false)));
        assert!(PaletteMode::Wallpaper.is_dark(true, None));
        fs::write(&p, "palette_mode = \"sepia\"\n").unwrap();
        assert!(Config::load(&p).is_err());
    }

    #[test]
    fn bad_toml_is_an_error_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "theme = [").unwrap();
        assert!(matches!(Config::load(&p), Err(Error::Parse { .. })));
    }

    #[test]
    fn aliases_match_by_id_or_package() {
        let mut c = SearchConfig::default();
        c.aliases.insert("org.mozilla.firefox".into(), vec!["ff".into()]);
        c.aliases.insert("org.mozilla.firefox/Main".into(), vec!["web".into()]);
        let got: Vec<&String> = c.aliases_for(&"org.mozilla.firefox/Main".into()).collect();
        assert_eq!(got, vec!["web", "ff"]);
    }

    #[test]
    fn search_section_parses_from_toml() {
        let c: Config = toml::from_str(
            r#"
            [search]
            t9 = false
            hidden = ["com.bloat"]
            [search.weights]
            permission = 0.3
            description = 0
            [search.roles]
            browser = ["www"]
            [search.tags]
            "org.signal" = ["family"]
            "#,
        )
        .unwrap();
        let s = &c.search;
        assert!(!s.t9);
        assert_eq!(s.weight(Source::Permission), 0.3);
        assert_eq!(s.weight(Source::Description), 0.0);
        assert_eq!(s.weight(Source::Role), Source::Role.default_weight());
        assert_eq!(s.role_keywords(Role::Browser), vec!["www"]);
        assert_eq!(s.role_keywords(Role::Camera), Role::Camera.default_keywords());
        assert!(s.is_hidden(&"com.bloat/Main".into()));
        let mut app = App::new("org.signal/Main", "Signal");
        s.decorate(&mut app);
        assert_eq!(app.keywords_from(Source::Tag).collect::<Vec<_>>(), vec!["family"]);
    }

    #[test]
    fn unknown_source_name_is_a_parse_error() {
        assert!(toml::from_str::<Config>("[search.weights]\nnonsense = 1").is_err());
    }

    #[test]
    fn state_round_trips_usage() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.toml");
        let mut s = State::default();
        s.usage.record(&"a/A".into(), 100);
        s.save(&p).unwrap();
        assert_eq!(State::load(&p).unwrap(), s);
    }
}

fn is_zero_u8(v: &u8) -> bool { *v == 0 }
