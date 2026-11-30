//! Config export / import (Phase 8): one TOML file carrying config.toml,
//! the feed subscriptions (feeds.toml, lossless: tags, lists, mutes), the
//! workspace → theme bundle choices and the user's own theme bundles
//! (`colors.toml`). No item cache, no layout pins, no feed.db.
//!
//! Import parses and validates everything first, then the UI shows
//! [`diff`] and applies only on confirm.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;

pub const VERSION: u32 = 1;
/// Suggested file name for the share sheet.
pub const FILE_NAME: &str = "tang-config.toml";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backup {
    pub version: u32,
    /// config.toml, verbatim.
    #[serde(default)]
    pub config: String,
    /// feeds.toml, verbatim ("" = no Feed set up).
    #[serde(default)]
    pub feeds: String,
    /// Workspace name → theme bundle id.
    #[serde(default)]
    pub workspace_themes: BTreeMap<String, String>,
    /// User theme bundle id → its colors.toml.
    #[serde(default)]
    pub themes: BTreeMap<String, String>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("not a Tang config file: {0}")]
    Parse(String),
    #[error("made by a newer Tang (format {0})")]
    Version(u32),
    #[error("config.toml in the file is broken: {0}")]
    Config(String),
    #[error("theme \u{201c}{0}\u{201d} is broken: {1}")]
    Theme(String, String),
    #[error("bad theme name \u{201c}{0}\u{201d}")]
    ThemeName(String),
}

impl Backup {
    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("backup serializes")
    }

    /// Parse and validate. `feeds` is checked by the caller (tang-feed owns
    /// that format) via `check_feeds`.
    pub fn parse(text: &str, check_feeds: impl Fn(&str) -> Result<(), String>) -> Result<Self, Error> {
        let b: Backup = toml::from_str(text).map_err(|e| Error::Parse(e.message().to_string()))?;
        if b.version > VERSION || b.version == 0 {
            return Err(Error::Version(b.version));
        }
        toml::from_str::<Config>(&b.config).map_err(|e| Error::Config(e.message().to_string()))?;
        if !b.feeds.trim().is_empty() {
            check_feeds(&b.feeds).map_err(|e| Error::Parse(format!("feeds: {e}")))?;
        }
        for (id, src) in &b.themes {
            // Written as a directory name: no paths, no hidden dirs.
            if id.is_empty() || id.starts_with('.') || id.contains(['/', '\\']) || id == "wallpaper" {
                return Err(Error::ThemeName(id.clone()));
            }
            launcher_theme::Theme::parse(id, src).map_err(|e| Error::Theme(id.clone(), e.to_string()))?;
        }
        Ok(b)
    }
}

/// Flatten a TOML document into `a.b.c = value` lines (arrays inline).
fn flat(src: &str) -> BTreeMap<String, String> {
    fn walk(prefix: &str, v: &toml::Value, out: &mut BTreeMap<String, String>) {
        match v {
            toml::Value::Table(t) => {
                for (k, v) in t {
                    let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                    walk(&key, v, out);
                }
            }
            other => {
                out.insert(prefix.to_string(), other.to_string());
            }
        }
    }
    let mut out = BTreeMap::new();
    if let Ok(v) = toml::from_str::<toml::Value>(src) {
        walk("", &v, &mut out);
    }
    out
}

fn feed_urls(src: &str) -> Vec<String> {
    let mut v: Vec<String> = flat_feeds(src);
    v.sort();
    v.dedup();
    v
}

fn flat_feeds(src: &str) -> Vec<String> {
    let Ok(toml::Value::Table(t)) = toml::from_str::<toml::Value>(src) else { return vec![] };
    t.get("feed").and_then(|f| f.as_array()).into_iter().flatten().filter_map(|f| f.get("url")?.as_str().map(str::to_string)).collect()
}

/// Human-readable changes applying `new` over `cur` would make, one per line.
/// Empty = nothing would change.
pub fn diff(cur: &Backup, new: &Backup) -> Vec<String> {
    let mut out = vec![];
    let (a, b) = (flat(&cur.config), flat(&new.config));
    for (k, v) in &b {
        match a.get(k) {
            None => out.push(format!("Setting {k}: {v} (new)")),
            Some(o) if o != v => out.push(format!("Setting {k}: {o} \u{2192} {v}")),
            _ => {}
        }
    }
    for k in a.keys().filter(|k| !b.contains_key(*k)) {
        out.push(format!("Setting {k}: back to default"));
    }
    let (fa, fb) = (feed_urls(&cur.feeds), feed_urls(&new.feeds));
    let added = fb.iter().filter(|u| !fa.contains(u)).count();
    let removed = fa.iter().filter(|u| !fb.contains(u)).count();
    if added + removed > 0 {
        out.push(format!("Feeds: +{added} \u{2212}{removed} ({} total)", fb.len()));
    } else if cur.feeds.trim() != new.feeds.trim() {
        out.push("Feeds: tags, lists or mutes change".into());
    }
    for (ws, th) in &new.workspace_themes {
        match cur.workspace_themes.get(ws) {
            Some(o) if o != th => out.push(format!("Workspace {ws}: theme {o} \u{2192} {th}")),
            None => out.push(format!("Workspace {ws}: theme {th} (no such workspace here, skipped)")),
            _ => {}
        }
    }
    for (id, src) in &new.themes {
        match cur.themes.get(id) {
            None => out.push(format!("Theme {id}: added")),
            Some(o) if o != src => out.push(format!("Theme {id}: replaced")),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_feeds(_: &str) -> Result<(), String> {
        Ok(())
    }

    fn sample() -> Backup {
        let nord = launcher_theme::builtin("nord").unwrap().palette.to_toml_hex();
        Backup {
            version: VERSION,
            config: toml::to_string(&Config::default()).unwrap(),
            feeds: "[[feed]]\nurl = \"https://a.example/rss\"\ntitle = \"A\"\n".into(),
            workspace_themes: [("Home".to_string(), "outrun".to_string())].into(),
            themes: [("murky".to_string(), nord)].into(),
        }
    }

    #[test]
    fn round_trips() {
        let b = sample();
        assert_eq!(Backup::parse(&b.to_toml(), ok_feeds).unwrap(), b);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(matches!(Backup::parse("nope = [", ok_feeds), Err(Error::Parse(_))));
        let mut b = sample();
        b.version = 99;
        assert_eq!(Backup::parse(&b.to_toml(), ok_feeds), Err(Error::Version(99)));
        let mut b = sample();
        b.config = "search_on_home = \"lots\"".into();
        assert!(matches!(Backup::parse(&b.to_toml(), ok_feeds), Err(Error::Config(_))));
        let mut b = sample();
        b.themes.insert("../evil".into(), b.themes["murky"].clone());
        assert!(matches!(Backup::parse(&b.to_toml(), ok_feeds), Err(Error::ThemeName(_))));
        let mut b = sample();
        b.themes.insert("broken".into(), "x = 1".into());
        assert!(matches!(Backup::parse(&b.to_toml(), ok_feeds), Err(Error::Theme(..))));
        let b = sample();
        assert!(matches!(Backup::parse(&b.to_toml(), |_| Err("bad".into())), Err(Error::Parse(_))));
    }

    #[test]
    fn diff_lists_changes() {
        let cur = sample();
        assert!(diff(&cur, &cur).is_empty());
        let mut new = cur.clone();
        new.config = format!("{}\nsearch_on_home = true\n", new.config.replace("search_on_home = false\n", ""));
        new.feeds.push_str("[[feed]]\nurl = \"https://b.example/rss\"\ntitle = \"B\"\n");
        new.workspace_themes.insert("Home".into(), "nord".into());
        new.themes.insert("fresh".into(), cur.themes["murky"].clone());
        let d = diff(&cur, &new);
        assert!(d.iter().any(|l| l.starts_with("Setting search_on_home")), "{d:?}");
        assert!(d.contains(&"Feeds: +1 \u{2212}0 (2 total)".to_string()), "{d:?}");
        assert!(d.contains(&"Workspace Home: theme outrun \u{2192} nord".to_string()), "{d:?}");
        assert!(d.contains(&"Theme fresh: added".to_string()), "{d:?}");
    }
}
