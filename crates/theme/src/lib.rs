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

use serde::{Deserialize, Deserializer};

/// 0xRRGGBB.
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

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Dark,
    Light,
}

/// Omarchy's colors.toml, field for field.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Palette {
    pub mode: Mode,
    pub accent: Rgb,
    pub selection: Rgb,
    pub muted: Rgb,
    pub background: Rgb,
    pub dark_background: Rgb,
    pub darker_background: Rgb,
    pub lighter_background: Rgb,
    pub foreground: Rgb,
    pub dark_foreground: Rgb,
    pub light_foreground: Rgb,
    pub bright_foreground: Rgb,
    pub red: Rgb,
    pub yellow: Rgb,
    pub orange: Rgb,
    pub green: Rgb,
    pub cyan: Rgb,
    pub blue: Rgb,
    pub magenta: Rgb,
    pub brown: Rgb,
    pub bright_red: Rgb,
    pub bright_yellow: Rgb,
    pub bright_green: Rgb,
    pub bright_cyan: Rgb,
    pub bright_blue: Rgb,
    pub bright_magenta: Rgb,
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

    // Launcher roles, mapped onto the palette in one place.
    pub fn bg(&self) -> Rgb { self.palette.background }
    pub fn surface(&self) -> Rgb { self.palette.lighter_background }
    pub fn text(&self) -> Rgb { self.palette.bright_foreground }
    pub fn text_dim(&self) -> Rgb { self.palette.dark_foreground }
    pub fn accent(&self) -> Rgb { self.palette.accent }
    pub fn highlight(&self) -> Rgb { self.palette.yellow }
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
    use super::*;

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
        assert_eq!(s.set("mine").unwrap().palette.accent, Rgb(0xff0000));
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
}
