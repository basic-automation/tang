//! User config (hand-editable, like Omarchy's) and machine state (usage).
//! Both are TOML, written atomically.

use std::fs;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{AppId, Usage};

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

/// `config.toml`: what the user edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Theme name (builtin or user theme directory).
    pub theme: String,
    /// Open the keyboard on the search field when Home is shown.
    pub search_on_home: bool,
    /// Dock apps, left to right.
    pub dock: Vec<AppId>,
    pub workspaces: Vec<Workspace>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "tokyo-night".into(),
            search_on_home: false,
            dock: vec![],
            workspaces: vec![Workspace { name: "main".into(), apps: vec![] }],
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
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, toml::to_string_pretty(value)?)?;
    fs::rename(tmp, path)?;
    Ok(())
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
    fn bad_toml_is_an_error_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        fs::write(&p, "theme = [").unwrap();
        assert!(matches!(Config::load(&p), Err(Error::Parse { .. })));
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
