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
pub const FALLBACK_THEME: &str = "tokyo-night";

/// `palette_mode` in config.toml.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaletteMode {
    #[default]
    System,
    Dark,
    Light,
}

impl PaletteMode {
    /// Whether the wallpaper theme is dark, given the system's night mode.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            PaletteMode::System => system_dark,
            PaletteMode::Dark => true,
            PaletteMode::Light => false,
        }
    }
}

impl Config {
    /// True when the generated wallpaper theme should be active.
    pub fn wants_wallpaper(&self) -> bool {
        self.theme == WALLPAPER_THEME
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
    /// Open the keyboard on the search field when Home is shown.
    pub search_on_home: bool,
    /// Dock apps, left to right.
    pub dock: Vec<AppId>,
    pub workspaces: Vec<Workspace>,
    pub search: SearchConfig,
}

/// `[search]` in config.toml. Everything optional; defaults are sensible.
///
/// ```toml
/// [search]
/// t9 = true
/// show_reason = true          # "Firefox · browser"
/// max_results = 12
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
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            t9: true,
            show_reason: true,
            shortcut_reason: true,
            max_results: 12,
            hidden: vec![],
            weights: BTreeMap::new(),
            min_chars: BTreeMap::new(),
            generic_fraction: 0.3,
            roles: BTreeMap::new(),
            aliases: BTreeMap::new(),
            tags: BTreeMap::new(),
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
            palette_mode: PaletteMode::System,
            search_on_home: false,
            dock: vec![],
            workspaces: vec![Workspace { name: "main".into(), apps: vec![] }],
            search: SearchConfig::default(),
        }
    }
}

/// `state.toml`: what the launcher writes on its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub usage: Usage,
}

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
        c.theme = "nord".into();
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
        assert_eq!(c.palette_mode, PaletteMode::System);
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
        fs::write(&p, "theme = \"tokyo-night\"\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.theme, "tokyo-night");
        assert!(!c.wants_wallpaper());
    }

    #[test]
    fn palette_mode_parses_and_resolves() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "palette_mode = \"light\"\n").unwrap();
        let m = Config::load(&p).unwrap().palette_mode;
        assert_eq!(m, PaletteMode::Light);
        assert!(!m.is_dark(true));
        assert!(PaletteMode::Dark.is_dark(false));
        assert!(PaletteMode::System.is_dark(true));
        assert!(!PaletteMode::System.is_dark(false));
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
