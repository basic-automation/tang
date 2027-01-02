//! System-settings search: a bundled catalog of Settings screens, matched
//! with the same rules as apps (see [`crate::search`]) and merged with app
//! results by score.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::{App, Hit, SearchConfig, Source, Usage};

const CATALOG: &str = include_str!("../data/settings_catalog.toml");

/// One Settings screen the launcher can open.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingEntry {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub grapheneos: bool,
    pub action: Option<String>,
    /// `pkg/.Cls` or `pkg/full.Cls` (ComponentName flattened form).
    pub component: Option<String>,
    pub data: Option<String>,
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
    /// Permission (or `not-exported`) a third-party caller lacks; the
    /// launcher never tries this entry's intent, only its fallback.
    pub requires_permission: Option<String>,
    /// Starts but closes at once (or crashes Settings) on device: skip it.
    #[serde(default)]
    pub hidden_on_device: bool,
    /// Entry id to open when this one can't be started.
    pub fallback: Option<String>,
    /// Research note; `parent-only: …` means this opens a parent screen.
    #[serde(default)]
    pub verified: String,
}

impl SettingEntry {
    /// The title or one of the keywords equals `query` (see [`exact_title`]),
    /// so an abbreviation keyword ("apn") ranks like the full name.
    pub fn exact(&self, query: &str) -> bool {
        exact_title(&self.title, query) || self.keywords.iter().any(|k| exact_title(k, query))
    }

    /// Opens a parent screen rather than the setting itself.
    pub fn parent_only(&self) -> bool {
        self.verified.starts_with("parent-only")
    }

    /// Known not to open for a launcher: go straight to the fallback.
    pub fn blocked(&self) -> bool {
        self.requires_permission.is_some() || self.hidden_on_device
    }
}

#[derive(Deserialize)]
struct CatalogFile {
    setting: Vec<SettingEntry>,
}

/// Parsed catalog plus its search index (one [`App`] per entry, same order).
pub struct Catalog {
    pub entries: Vec<SettingEntry>,
    index: Vec<App>,
    prepared: crate::search::Index,
}

impl Catalog {
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        let entries = toml::from_str::<CatalogFile>(text)?.setting;
        let index: Vec<App> = entries
            .iter()
            .map(|e| {
                let mut a = App::new(format!("setting/{}", e.id).as_str(), e.title.clone());
                a.keywords.clear(); // no package tokens
                a.add(Source::Tag, e.keywords.iter().map(String::as_str));
                if e.grapheneos {
                    a.add(Source::Tag, ["grapheneos"]);
                }
                a
            })
            .collect();
        // Every entry is visible and no keyword generic, whatever the config (see `search`).
        let cfg = SearchConfig { generic_fraction: 1.0, hidden: vec![], ..SearchConfig::default() };
        let prepared = crate::search::Index::new(&index, &cfg);
        Ok(Self { entries, index, prepared })
    }

    pub fn get(&self, id: &str) -> Option<&SettingEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// `id`, then its fallbacks: at most `1 + MAX_FALLBACKS` entries, no repeats.
    pub fn chain(&self, id: &str) -> Vec<&SettingEntry> {
        let mut out: Vec<&SettingEntry> = Vec::new();
        let mut next = Some(id);
        while let Some(id) = next {
            let Some(e) = self.get(id) else { break };
            if out.iter().any(|o| o.id == e.id) || out.len() > MAX_FALLBACKS {
                break;
            }
            out.push(e);
            next = e.fallback.as_deref();
        }
        out
    }

    /// Short name of the screen a parent-only entry actually opens
    /// ("Safety Center"), for a dim breadcrumb. `None` for direct entries.
    pub fn parent_label(&self, e: &SettingEntry) -> Option<String> {
        if !e.parent_only() {
            return None;
        }
        let same = |o: &&SettingEntry| !o.parent_only() && o.action == e.action && (e.component.is_none() || o.component == e.component);
        let p = self.entries.iter().find(same).or_else(|| e.fallback.as_deref().and_then(|f| self.get(f)))?;
        // "Security & privacy (Safety Center)" → "Safety Center".
        let t = &p.title;
        Some(match (t.find('('), t.rfind(')')) {
            (Some(a), Some(b)) if a < b => t[a + 1..b].to_string(),
            _ => t.clone(),
        })
    }

    /// Rank entries for `query` (non-empty only); scores already scaled by
    /// `cfg.settings_weight`.
    pub fn search(&self, query: &str, cfg: &SearchConfig) -> Vec<SettingHit> {
        if !cfg.settings || cfg.settings_weight <= 0.0 || query.trim().is_empty() {
            return vec![];
        }
        let mut c = cfg.clone();
        c.hidden.clear();
        c.generic_fraction = 1.0;
        // Respect the user's Tag weight / min_chars; defaults only when unset.
        c.weights.entry(Source::Tag).or_insert_with(|| Source::Tag.default_weight());
        c.min_chars.entry(Source::Tag).or_insert_with(|| Source::Tag.default_min_chars());
        let mut out: Vec<SettingHit> = crate::search::search_in(&self.prepared, &self.index, query, &Usage::default(), 0, &c)
            .into_iter()
            .map(|h| SettingHit { index: h.index, score: h.score * cfg.settings_weight, indices: h.indices })
            .collect();
        // Exact title or keyword first ("bluetooth" → Bluetooth, not "Pair
        // new device"; "apn" → Access point names, not App notifications).
        out.sort_by_key(|h| !self.entries[h.index].exact(query));
        out
    }
}

/// `title` equals `query` ignoring case, accents and outer spaces; a T9
/// digit query matches the title's keypad spelling.
pub fn exact_title(title: &str, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    let t = title.trim();
    if crate::search::is_t9_query(q) {
        let d: String = t.chars().filter(|c| !c.is_whitespace()).map(|c| crate::search::t9_digit(crate::search::fold(c))).collect();
        return d == q;
    }
    t.chars().count() == q.chars().count() && t.chars().zip(q.chars()).all(|(a, b)| crate::search::fold(a) == crate::search::fold(b))
}

/// Max fallback hops after the first entry.
pub const MAX_FALLBACKS: usize = 3;

/// The bundled catalog, parsed once.
pub fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| Catalog::parse(CATALOG).expect("bundled settings catalog parses"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingHit {
    /// Index into [`Catalog::entries`].
    pub index: usize,
    pub score: f64,
    /// Matched char positions in the title.
    pub indices: Vec<u32>,
}

/// One row of unified results.
#[derive(Debug, Clone, PartialEq)]
pub enum AnyHit {
    App(Hit),
    Setting(SettingHit),
    /// A profile action (lock / unlock Private Space, End session).
    Action(crate::profiles::ActionHit),
}

impl AnyHit {
    pub fn score(&self) -> f64 {
        match self {
            AnyHit::App(h) => h.score,
            AnyHit::Setting(h) => h.score,
            AnyHit::Action(h) => h.score,
        }
    }
}

/// Apps and settings for `query`, best first. Ties go to apps.
pub fn search_all(apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig) -> Vec<AnyHit> {
    search_all_with(apps, query, usage, now, cfg, crate::ProfileFacts::default())
}

/// [`search_all`] plus the profile actions `facts` allows.
pub fn search_all_with(apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig, facts: crate::ProfileFacts) -> Vec<AnyHit> {
    search_all_in(&crate::search::Index::new(apps, cfg), apps, query, usage, now, cfg, facts)
}

/// [`search_all_with`] over a prepared index of the same `apps` and `cfg`.
pub fn search_all_in(index: &crate::search::Index, apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig, facts: crate::ProfileFacts) -> Vec<AnyHit> {
    let mut out: Vec<AnyHit> = crate::search::search_in(index, apps, query, usage, now, cfg).into_iter().map(AnyHit::App).collect();
    let cat = catalog();
    let mut settings = cat.search(query, cfg);
    // A setting titled like a matching app (the "Settings" home page vs the
    // Settings app) is the same destination twice: keep the app row only.
    settings.retain(|s| {
        let t = &cat.entries[s.index].title;
        !out.iter().any(|h| matches!(h, AnyHit::App(a) if apps[a.index].label.eq_ignore_ascii_case(t)))
    });
    let actions = crate::profiles::search_actions(facts, query, cfg);
    out.extend(settings.into_iter().map(AnyHit::Setting));
    out.extend(actions.into_iter().map(AnyHit::Action));
    // Stable: app order (and its tie-breaks) is preserved; apps come first in ties.
    out.sort_by(|a, b| b.score().total_cmp(&a.score()));
    promote_exact(&mut out, apps, query);
    out
}

/// Stable: rows whose full title equals the query (app label or setting
/// title) move ahead of partial / keyword matches, apps before settings.
fn promote_exact(out: &mut [AnyHit], apps: &[App], query: &str) {
    let cat = catalog();
    out.sort_by_key(|h| match h {
        AnyHit::App(h) => if exact_title(&apps[h.index].label, query) { 0 } else { 2 },
        AnyHit::Setting(h) => if cat.entries[h.index].exact(query) { 1 } else { 2 },
        AnyHit::Action(_) => 2,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(hits: &[AnyHit], apps: &[App]) -> Vec<String> {
        hits.iter()
            .map(|h| match h {
                AnyHit::App(h) => format!("app:{}", apps[h.index].label),
                AnyHit::Setting(h) => format!("set:{}", catalog().entries[h.index].id),
                AnyHit::Action(h) => format!("act:{:?}", h.action),
            })
            .collect()
    }

    fn top_setting(q: &str) -> String {
        let c = catalog();
        c.search(q, &SearchConfig::default()).first().map(|h| c.entries[h.index].id.clone()).unwrap_or_default()
    }

    #[test]
    fn catalog_parses_unique_ids_and_valid_fallbacks() {
        let c = catalog();
        assert_eq!(c.entries.len(), 100);
        let mut ids: Vec<&str> = c.entries.iter().map(|e| e.id.as_str()).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "duplicate ids");
        for e in &c.entries {
            if let Some(f) = &e.fallback {
                assert!(c.get(f).is_some(), "{}: fallback {f} missing", e.id);
                assert_ne!(f, &e.id);
            }
            assert!(e.action.is_some() || e.component.is_some() || e.fallback.is_some(), "{} can't open anything", e.id);
            // Every entry reaches something launchable.
            assert!(c.chain(&e.id).iter().any(|x| !x.blocked() && (x.action.is_some() || x.component.is_some())), "{} unreachable", e.id);
            if e.blocked() {
                assert!(e.fallback.is_some(), "{} blocked without fallback", e.id);
            }
        }
    }

    #[test]
    fn fallback_chain_is_bounded() {
        let ch: Vec<&str> = catalog().chain("auto_reboot").iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ch, ["auto_reboot", "exploit_protection", "safety_center"]);
        assert!(catalog().chain("nope").is_empty());
    }

    #[test]
    fn finds_grapheneos_entries() {
        assert_eq!(top_setting("usb"), "usb_port");
        assert_eq!(top_setting("auto reboot"), "auto_reboot");
        assert_eq!(top_setting("exploit"), "exploit_protection");
        assert_eq!(top_setting("duress"), "duress");
        assert_eq!(top_setting("wifi"), "wifi");
        assert_eq!(top_setting("bluetooth"), "bluetooth");
        assert_eq!(top_setting("dark"), "dark_theme");
        let gos = catalog().search("grapheneos", &SearchConfig::default());
        assert!(gos.len() >= 10, "{}", gos.len());
    }

    #[test]
    fn t9_finds_settings() {
        // "wifi" = 9434
        assert_eq!(top_setting("9434"), "wifi");
    }

    #[test]
    fn parent_breadcrumb() {
        let c = catalog();
        assert_eq!(c.parent_label(c.get("usb_port").unwrap()).as_deref(), Some("Safety Center"));
        assert_eq!(c.parent_label(c.get("wifi").unwrap()), None);
    }

    #[test]
    fn apps_win_over_settings() {
        let apps = vec![App::new("com.android.settings/Main", "Settings"), App::new("x.cam/Main", "Camera")];
        let got = titles(&search_all(&apps, "settings", &Usage::default(), 0, &SearchConfig::default()), &apps);
        assert_eq!(got[0], "app:Settings", "{got:?}");
        assert!(got.iter().skip(1).any(|t| t.starts_with("set:")), "{got:?}");
    }

    #[test]
    fn settings_home_not_duplicated_by_settings_app() {
        let apps = vec![App::new("com.android.settings/Main", "Settings")];
        for q in ["settings", "Settings", "sett", "7388"] {
            let got = titles(&search_all(&apps, q, &Usage::default(), 0, &SearchConfig::default()), &apps);
            assert_eq!(got.iter().filter(|t| *t == "app:Settings").count(), 1, "{got:?}");
            assert!(!got.contains(&"set:settings_home".to_string()), "{got:?}");
            assert!(got.contains(&"set:write_settings".to_string()) || q == "sett" || q == "7388", "{got:?}");
        }
        // Without the Settings app (hidden / absent) the catalog row still offers it.
        let none = vec![App::new("x.cam/Main", "Camera")];
        let got = titles(&search_all(&none, "settings", &Usage::default(), 0, &SearchConfig::default()), &none);
        assert!(got.contains(&"set:settings_home".to_string()), "{got:?}");
    }

    #[test]
    fn private_actions_and_locked_apps() {
        let mut p = App::new("x.vault/Main", "Vault").with(Source::Profile, ["private"]);
        p.private = true;
        p.paused = true;
        let apps = vec![p, App::new("x.cam/Main", "Camera")];
        let facts = crate::ProfileFacts { private: Some(true), secondary_user: false };
        let got = titles(&search_all_with(&apps, "private", &Usage::default(), 0, &SearchConfig::default(), facts), &apps);
        assert!(got.contains(&"act:UnlockPrivate".to_string()), "{got:?}");
        assert!(!got.iter().any(|t| t == "app:Vault"), "locked private app leaked: {got:?}");
        let mut apps = apps;
        apps[0].paused = false;
        let facts = crate::ProfileFacts { private: Some(false), secondary_user: false };
        let got = titles(&search_all_with(&apps, "private", &Usage::default(), 0, &SearchConfig::default(), facts), &apps);
        assert!(got.contains(&"app:Vault".to_string()) && got.contains(&"act:LockPrivate".to_string()), "{got:?}");
    }

    #[test]
    fn exact_title_outranks_partial_matches() {
        let apps = vec![
            App::new("com.android.vending/Main", "Google Play Store"),
            App::new("x.gmaps/Main", "Google Maps").with(Source::Tag, ["google"]),
            App::new("com.google.android.googlequicksearchbox/Main", "Google"),
            App::new("x.bt/Main", "Bluetooth Scanner"),
        ];
        let u = Usage::default();
        let cfg = SearchConfig::default();
        let got = titles(&search_all(&apps, "google", &u, 0, &cfg), &apps);
        assert_eq!(got[0], "app:Google", "{got:?}");
        let got = titles(&search_all(&apps, "GOOGLE ", &u, 0, &cfg), &apps);
        assert_eq!(got[0], "app:Google", "{got:?}");
        let got = titles(&search_all(&apps, "bluetooth", &u, 0, &cfg), &apps);
        assert_eq!(got[0], "set:bluetooth", "{got:?}");
        // T9 spelling of "Bluetooth" = 258386684.
        let got = titles(&search_all(&apps, "258386684", &u, 0, &cfg), &apps);
        assert_eq!(got[0], "set:bluetooth", "{got:?}");
        assert!(exact_title("Café", "cafe") && !exact_title("Google Maps", "google"));
    }

    #[test]
    fn exact_title_wins_on_app_only_results() {
        let apps = vec![App::new("x.mf/Main", "Mapsforge"), App::new("x.maps/Main", "Maps")];
        let mut u = Usage::default();
        for _ in 0..50 {
            u.record(&apps[0].id, 0);
        }
        let cfg = SearchConfig::default();
        let got = titles(&search_all(&apps, "maps", &u, 0, &cfg), &apps);
        assert_eq!(got[0], "app:Maps", "{got:?}");
        let mut no_set = SearchConfig::default();
        no_set.settings = false;
        let got = titles(&search_all(&apps, "maps", &u, 0, &no_set), &apps);
        assert_eq!(got[0], "app:Maps", "{got:?}");
    }

    #[test]
    fn blocked_entries_go_straight_to_fallback() {
        let c = catalog();
        for id in ["bluetooth", "bluetooth_pair", "permission_manager", "system_update", "cert_info", "face", "apn"] {
            assert!(c.get(id).unwrap().blocked(), "{id}");
        }
        let ch: Vec<&str> = c.chain("sensors_permission").iter().filter(|e| !e.blocked()).map(|e| e.id.as_str()).collect();
        assert_eq!(ch.first(), Some(&"privacy"));
        assert_eq!(c.chain("face")[1].id, "security");
    }

    #[test]
    fn exact_keyword_ranks_like_a_title() {
        let apps = vec![App::new("x.cam/Main", "Camera")];
        let got = titles(&search_all(&apps, "apn", &Usage::default(), 0, &SearchConfig::default()), &apps);
        assert_eq!(got.first().map(String::as_str), Some("set:apn"), "{got:?}");
        assert_eq!(top_setting("apn"), "apn");
        assert_eq!(top_setting("certificate info"), "cert_info");
        assert!(catalog().search("info", &SearchConfig::default()).iter().any(|h| catalog().entries[h.index].id == "cert_info"));
    }

    #[test]
    fn settings_can_be_disabled() {
        let apps = vec![App::new("x.cam/Main", "Camera")];
        let mut c = SearchConfig::default();
        c.settings = false;
        assert!(search_all(&apps, "wifi", &Usage::default(), 0, &c).is_empty());
        let mut c = SearchConfig::default();
        c.settings_weight = 0.0;
        assert!(search_all(&apps, "wifi", &Usage::default(), 0, &c).is_empty());
    }
}
