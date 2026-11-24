//! Plain data decoded from the Java bridge. Platform-independent so it can
//! be cached (`apps.cache`) and unit-tested on the desktop.

use serde::{Deserialize, Serialize};

/// Field separator of the flat strings returned by `LauncherBridge`.
pub const SEP: char = '\u{1f}';

pub const FLAG_WORK: u32 = 1;
pub const FLAG_QUIET: u32 = 2;
pub const FLAG_SYSTEM: u32 = 4;
pub const FLAG_PRIVATE: u32 = 8;

/// One launcher activity in one profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawApp {
    /// Real user serial (for JNI calls).
    pub serial: u64,
    /// True for the profile the launcher runs in (AppId omits the serial).
    pub primary: bool,
    pub pkg: String,
    pub cls: String,
    pub label: String,
    pub app_label: String,
    pub flags: u32,
    pub updated_ms: i64,
}

/// Metadata keyword: `(serial, package, source, word)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawMeta {
    /// Profile the row was read from; `None` = package-level (intent queries
    /// that only see the personal profile; see `build_apps`).
    #[serde(default)]
    pub serial: Option<u64>,
    pub pkg: String,
    pub source: String,
    pub word: String,
}

impl RawApp {
    pub fn id(&self) -> launcher_core::AppId {
        launcher_core::AppId::with_user(&self.pkg, &self.cls, if self.primary { 0 } else { self.serial })
    }
}

/// Decode `listApps()`: stride 7 (serial, pkg, cls, label, flags, updated, appLabel).
pub fn decode_apps(flat: &str, my_serial: u64) -> Vec<RawApp> {
    if flat.is_empty() {
        return vec![];
    }
    let f: Vec<&str> = flat.split(SEP).collect();
    f.chunks_exact(7)
        .map(|c| {
            let serial = c[0].parse().unwrap_or(0);
            RawApp {
                serial,
                primary: serial == my_serial,
                pkg: c[1].into(),
                cls: c[2].into(),
                label: c[3].into(),
                flags: c[4].parse().unwrap_or(0),
                updated_ms: c[5].parse().unwrap_or(0),
                app_label: c[6].into(),
            }
        })
        .collect()
}

/// An app shortcut as listed for the long-press menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawShortcut {
    pub id: String,
    /// Short label (falls back to the long one).
    pub label: String,
    /// Long label; empty when the app gave none.
    pub long_label: String,
}

impl RawShortcut {
    /// The label to show in `max_chars` columns: the long label when it
    /// fits (as Pixel Launcher does), else the short one.
    pub fn display_label(&self, max_chars: usize) -> &str {
        if !self.long_label.is_empty() && self.long_label.chars().count() <= max_chars {
            &self.long_label
        } else {
            &self.label
        }
    }
}

/// Decode `shortcuts()`: stride 3 (id, short label, long label).
pub fn decode_shortcuts(flat: &str) -> Vec<RawShortcut> {
    if flat.is_empty() {
        return vec![];
    }
    let f: Vec<&str> = flat.split(SEP).collect();
    f.chunks_exact(3).map(|c| RawShortcut { id: c[0].into(), label: c[1].into(), long_label: c[2].into() }).collect()
}

/// Decode `metadata()`: stride 4 (serial or empty, pkg, source, word).
pub fn decode_meta(flat: &str) -> Vec<RawMeta> {
    if flat.is_empty() {
        return vec![];
    }
    let f: Vec<&str> = flat.split(SEP).collect();
    f.chunks_exact(4)
        .map(|c| RawMeta { serial: c[0].parse().ok(), pkg: c[1].into(), source: c[2].into(), word: c[3].into() })
        .collect()
}

/// Shortcut labels that look like an email address or a phone number are
/// personal data, not a description of the app: never index them.
pub fn looks_personal(label: &str) -> bool {
    label.contains('@') || label.chars().filter(|c| c.is_ascii_digit()).count() >= 5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_shortcuts() {
        assert!(decode_shortcuts("").is_empty());
        let v = decode_shortcuts("new\u{1f}New tab\u{1f}Open a new tab\u{1f}inc\u{1f}Incognito\u{1f}\u{1f}dangling");
        assert_eq!(v, vec![
            RawShortcut { id: "new".into(), label: "New tab".into(), long_label: "Open a new tab".into() },
            RawShortcut { id: "inc".into(), label: "Incognito".into(), long_label: "".into() },
        ]);
    }

    #[test]
    fn shortcut_label_prefers_long_when_it_fits() {
        let s = RawShortcut { id: "n".into(), label: "New tab".into(), long_label: "Open a new tab".into() };
        assert_eq!(s.display_label(30), "Open a new tab");
        assert_eq!(s.display_label(10), "New tab");
        let s = RawShortcut { long_label: "".into(), ..s };
        assert_eq!(s.display_label(30), "New tab");
    }

    #[test]
    fn decodes_apps_and_ids() {
        let s = ["0", "org.a", "org.a.Main", "Alpha", "4", "123", "Alpha", "10", "org.a", "org.a.Main", "Alpha", "1", "123", "Alpha"].join("\u{1f}");
        let v = decode_apps(&s, 0);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id().0, "org.a/org.a.Main");
        assert_eq!(v[1].id().0, "org.a/org.a.Main@10");
        assert_eq!(v[1].flags & FLAG_WORK, FLAG_WORK);
    }

    #[test]
    fn decodes_meta() {
        let v = decode_meta(&["", "p", "role", "browser", "10", "q", "installer", "fdroid"].join("\u{1f}"));
        assert_eq!(v[0].serial, None);
        assert_eq!(v[1], RawMeta { serial: Some(10), pkg: "q".into(), source: "installer".into(), word: "fdroid".into() });
        assert!(decode_meta("").is_empty());
    }
}

// ── building searchable apps ────────────────────────────────────────────────

use std::collections::{BTreeMap, HashMap};

use launcher_core::{App, Role, SearchConfig, Source};
use serde::de::{value::StrDeserializer, IntoDeserializer};

fn parse_enum<'de, T: Deserialize<'de>>(s: &'de str) -> Option<T> {
    let d: StrDeserializer<'de, serde::de::value::Error> = s.into_deserializer();
    T::deserialize(d).ok()
}

/// Per-source keyword counts, for the startup coverage log.
pub type Coverage = BTreeMap<Source, usize>;

/// Turn bridge data into searchable apps: label, package tokens, activity
/// label, profile, every metadata source, then config aliases/tags.
pub fn build_apps(raw: &[RawApp], meta: &[RawMeta], cfg: &SearchConfig) -> (Vec<App>, Coverage) {
    // Rows are matched on (profile, package): a work copy never gets the
    // personal copy's shortcuts and vice versa. Package-level rows (serial
    // None) come from intent queries that only see the personal profile, so
    // they apply to another profile's copy only when the personal profile has
    // the same package (best available: no cross-user query exists for them).
    let mut by_key: HashMap<(Option<u64>, &str), Vec<&RawMeta>> = HashMap::new();
    for m in meta {
        if m.source == "shortcut" && looks_personal(&m.word) {
            continue;
        }
        by_key.entry((m.serial, m.pkg.as_str())).or_default().push(m);
    }
    let personal: std::collections::HashSet<&str> = raw.iter().filter(|r| r.primary).map(|r| r.pkg.as_str()).collect();
    let mut cov = Coverage::new();
    let apps = raw
        .iter()
        .map(|r| {
            let mut a = App::new(r.id(), r.label.clone());
            a.work = r.flags & FLAG_WORK != 0;
            a.paused = r.flags & FLAG_QUIET != 0;
            if !r.app_label.is_empty() && !r.app_label.eq_ignore_ascii_case(&r.label) {
                a.add(Source::ActivityLabel, [&r.app_label]);
            }
            if r.flags & FLAG_WORK != 0 {
                a.add(Source::Profile, ["work"]);
            }
            if r.flags & FLAG_PRIVATE != 0 {
                a.add(Source::Profile, ["private"]);
            }
            let shared = if r.primary || personal.contains(r.pkg.as_str()) { by_key.get(&(None, r.pkg.as_str())) } else { None };
            let own = by_key.get(&(Some(r.serial), r.pkg.as_str()));
            for m in shared.into_iter().chain(own).flatten() {
                if m.source == "role" {
                    if let Some(role) = parse_enum::<Role>(&m.word) {
                        a.add(Source::Role, cfg.role_keywords(role));
                    }
                } else if let Some(src) = parse_enum::<Source>(&m.source) {
                    let word = if src == Source::UrlHost { url_host_token(&m.word) } else { Some(m.word.clone()) };
                    a.add(src, word);
                }
            }
            cfg.decorate(&mut a);
            for k in &a.keywords {
                *cov.entry(k.source).or_default() += 1;
            }
            a
        })
        .collect();
    (apps, cov)
}

/// `www.youtube.com` → `youtube`; `m.wikipedia.org` → `wikipedia`.
pub fn url_host_token(host: &str) -> Option<String> {
    let host = host.trim_start_matches("*.").to_lowercase();
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    const SKIP: &[&str] = &["www", "m", "mobile", "app", "web", "co", "com", "org", "net"];
    let core = match parts.len() {
        0 => return None,
        1 => parts[0],
        n => {
            let mut i = n - 2;
            while i > 0 && SKIP.contains(&parts[i]) {
                i -= 1;
            }
            parts[i]
        }
    };
    (!SKIP.contains(&core) && core.len() >= 2).then(|| core.to_string())
}

/// `apps.cache`: the last good listing, for an instant first frame.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AppsCache {
    pub apps: Vec<RawApp>,
    pub meta: Vec<RawMeta>,
}

impl AppsCache {
    pub fn load(path: &std::path::Path) -> Option<Self> {
        toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }
    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        let s = toml::to_string(self).map_err(std::io::Error::other)?;
        let tmp = launcher_core::config_tmp(path);
        let r = std::fs::write(&tmp, s).and_then(|_| std::fs::rename(&tmp, path));
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }
}

#[cfg(test)]
mod build_tests {
    use super::*;

    fn raw(pkg: &str, label: &str, app_label: &str, serial: u64, flags: u32) -> RawApp {
        RawApp { serial, primary: serial == 0, pkg: pkg.into(), cls: format!("{pkg}.Main"), label: label.into(), app_label: app_label.into(), flags, updated_ms: 1 }
    }

    #[test]
    fn paused_profile_flag_marks_apps_paused() {
        let cfg = SearchConfig::default();
        let raws = vec![
            raw("org.mozilla.firefox", "Firefox", "Firefox", 0, 0),
            raw("org.mozilla.firefox", "Firefox", "Firefox", 10, FLAG_WORK | FLAG_QUIET),
        ];
        let (apps, _) = build_apps(&raws, &[], &cfg);
        assert!(!apps[0].paused);
        assert!(apps[1].paused && apps[1].work);
    }

    #[test]
    fn metadata_becomes_keywords() {
        let mut cfg = SearchConfig::default();
        cfg.aliases.insert("org.mozilla.firefox".into(), vec!["ff".into()]);
        let raw = vec![raw("org.mozilla.firefox", "Firefox", "Firefox", 0, 0), raw("org.mozilla.firefox", "Firefox", "Firefox", 10, FLAG_WORK)];
        let m = |serial: Option<u64>, source: &str, word: &str| RawMeta { serial, pkg: "org.mozilla.firefox".into(), source: source.into(), word: word.into() };
        let meta = vec![
            m(None, "role", "browser"),
            m(Some(0), "installer", "fdroid"),
            m(Some(0), "url_host", "www.mozilla.org"),
            m(None, "bogus", "x"),
        ];
        let (apps, cov) = build_apps(&raw, &meta, &cfg);
        let a = &apps[0];
        assert!(a.keywords_from(Source::Role).any(|k| k == "web"));
        assert_eq!(a.keywords_from(Source::Installer).collect::<Vec<_>>(), vec!["fdroid"]);
        assert_eq!(a.keywords_from(Source::UrlHost).collect::<Vec<_>>(), vec!["mozilla"]);
        assert_eq!(a.keywords_from(Source::Alias).collect::<Vec<_>>(), vec!["ff"]);
        assert!(apps[1].work);
        assert_eq!(apps[1].keywords_from(Source::Profile).collect::<Vec<_>>(), vec!["work"]);
        assert_ne!(apps[0].id, apps[1].id);
        assert_eq!(cov[&Source::Role], 2 * cfg.role_keywords(Role::Browser).len());
        let hits = launcher_core::search(&apps, "browser", &Default::default(), 0, &cfg);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].reason.as_ref().unwrap().text, "browser");
    }

    #[test]
    fn metadata_is_per_profile() {
        let gm = |serial: u64, flags| raw("com.mail", "Mail", "Mail", serial, flags);
        let m = |serial: Option<u64>, pkg: &str, source: &str, word: &str| RawMeta { serial, pkg: pkg.into(), source: source.into(), word: word.into() };
        let meta = vec![
            m(Some(10), "com.mail", "shortcut", "Work inbox"),
            m(Some(10), "com.mail", "shortcut", "me@work.example"),
            m(Some(0), "com.mail", "shortcut", "Compose"),
            m(None, "com.mail", "role", "email"),
            m(None, "com.only", "role", "messaging"),
            m(Some(10), "com.only", "category", "social"),
        ];
        let raws = vec![gm(0, 0), gm(10, FLAG_WORK), raw("com.only", "Only", "Only", 10, FLAG_WORK)];
        let (apps, _) = build_apps(&raws, &meta, &SearchConfig::default());
        assert_eq!(apps[0].keywords_from(Source::Shortcut).collect::<Vec<_>>(), vec!["compose"]);
        assert_eq!(apps[1].keywords_from(Source::Shortcut).collect::<Vec<_>>(), vec!["work inbox"]);
        assert!(apps[1].keywords_from(Source::Role).next().is_some());
        // Work-only package: no personal copy, so no package-level rows.
        assert!(apps[2].keywords_from(Source::Role).next().is_none());
        assert_eq!(apps[2].keywords_from(Source::Category).collect::<Vec<_>>(), vec!["social"]);
    }

    #[test]
    fn activity_label_added_when_different() {
        let (apps, _) = build_apps(&[raw("com.x", "Compose", "Mail", 0, 0)], &[], &SearchConfig::default());
        assert_eq!(apps[0].keywords_from(Source::ActivityLabel).collect::<Vec<_>>(), vec!["mail"]);
    }

    #[test]
    fn url_hosts() {
        assert_eq!(url_host_token("www.youtube.com").as_deref(), Some("youtube"));
        assert_eq!(url_host_token("m.wikipedia.org").as_deref(), Some("wikipedia"));
        assert_eq!(url_host_token("*.bbc.co.uk").as_deref(), Some("bbc"));
        assert_eq!(url_host_token("com"), None);
    }

    #[test]
    fn cache_round_trips() {
        let dir = std::env::temp_dir().join(format!("lb-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("apps.cache");
        let c = AppsCache { apps: vec![raw("a.b", "A", "A", 0, 0)], meta: vec![] };
        c.save(&p).unwrap();
        assert_eq!(AppsCache::load(&p).unwrap().apps, c.apps);
    }
}
