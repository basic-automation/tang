//! Tang's own settings, as one searchable index for the unified settings
//! screen (Phase 8). Rows are matched with the same rules as the system
//! settings catalog ([`crate::settings`]): word starts, initials, keywords,
//! T9, accents folded, exact title or keyword first.
//!
//! Feed and Recordings pages are not here: each such page carries its own
//! settings (two Feed pages can differ), reached from that page.

use std::sync::OnceLock;

use crate::{search as rank, settings::exact_title, App, SearchConfig, Source, Usage};

/// Sections of the settings screen, in display order. Feature long-press
/// menus deep-link to one of these (`>settings ‹page›` too).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Home,
    Dock,
    Gestures,
    Look,
    Workspaces,
    Lowdown,
    System,
    Hidden,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Home,
        Section::Dock,
        Section::Gestures,
        Section::Look,
        Section::Workspaces,
        Section::Lowdown,
        Section::System,
        Section::Hidden,
    ];

    /// Header shown above the section.
    pub fn header(self) -> &'static str {
        match self {
            Section::Home => "GRID",
            Section::Dock => "DOCK",
            Section::Gestures => "GESTURES & FEEDBACK",
            Section::Look => "LOOK & THEME",
            Section::Workspaces => "WORKSPACES",
            Section::Lowdown => "THE LOWDOWN",
            Section::System => "WHO RUNS THIS THANG",
            Section::Hidden => "HIDIN' OUT",
        }
    }

    /// Name used by `>settings ‹page›` and deep links.
    pub fn slug(self) -> &'static str {
        match self {
            Section::Home => "home",
            Section::Dock => "dock",
            Section::Gestures => "gestures",
            Section::Look => "theme",
            Section::Workspaces => "workspaces",
            Section::Lowdown => "lowdown",
            Section::System => "system",
            Section::Hidden => "hidden",
        }
    }

    /// Parse a slug or a few aliases ("grid", "look", "ws", "glance").
    pub fn from_slug(s: &str) -> Option<Section> {
        let s = s.trim().to_ascii_lowercase();
        Section::ALL.into_iter().find(|x| x.slug() == s).or(match s.as_str() {
            "grid" => Some(Section::Home),
            "look" | "themes" | "icons" | "wallpaper" => Some(Section::Look),
            "ws" | "workspace" => Some(Section::Workspaces),
            "glance" | "weather" => Some(Section::Lowdown),
            "default" | "about" => Some(Section::System),
            "hide" | "hidden apps" => Some(Section::Hidden),
            _ => None,
        })
    }
}

/// One row of the settings screen. `id` is the UI element id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub id: &'static str,
    pub section: Section,
    pub title: &'static str,
    pub keywords: &'static [&'static str],
}

const fn r(id: &'static str, section: Section, title: &'static str, keywords: &'static [&'static str]) -> Row {
    Row { id, section, title, keywords }
}

/// Every searchable row, in display order.
pub const ROWS: &[Row] = &[
    r("set-cols", Section::Home, "Grid columns", &["columns", "grid", "size", "icons per row"]),
    r("set-shape", Section::Look, "Icon shape", &["shape", "circle", "squircle", "rounded", "square", "teardrop"]),
    r("set-labels", Section::Home, "Name tags on the home gang", &["labels", "names", "home labels"]),
    r("set-newapps", Section::Home, "Brang new apps home", &["new apps", "add to home", "install"]),
    r("set-rotate", Section::Home, "Let Home spin sideways", &["rotation", "rotate", "landscape"]),
    r("set-dock-icons", Section::Dock, "Icons per row", &["dock", "dock icons"]),
    r("set-dock-rows", Section::Dock, "Rows", &["dock rows", "dock"]),
    r("set-haptics", Section::Gestures, "Haptics", &["vibration", "vibrate", "feedback", "touch"]),
    r("set-swipe", Section::Gestures, "Swipe up, the app gang sprangs out", &["swipe up", "drawer", "app drawer", "gesture"]),
    r("set-notif", Section::Gestures, "Swipe down for notifications", &["swipe down", "shade", "notifications", "gesture"]),
    r("set-drawer-labels", Section::Gestures, "Name tags in the drawer & folder gang", &["drawer labels", "folder labels", "names"]),
    r("set-rail", Section::Gestures, "A–Z rail in drawer", &["alphabet", "az", "scrubber", "drawer"]),
    r("set-dots", Section::Gestures, "Notification dots", &["badges", "dots", "notification access"]),
    r("set-contacts", Section::Gestures, "Find your gang too", &["contacts", "people", "search"]),
    r("set-web", Section::Gestures, "Web suggestangs (DuckDuckGo)", &["web", "suggestions", "duckduckgo", "internet", "search"]),
    r("set-searchfirst", Section::Gestures, "Search-first", &["keyboard", "search on home", "frequent"]),
    r("set-theme", Section::Look, "Theme thang", &["theme", "colors", "colours", "palette", "wallpaper", "omarchy", "dark", "light"]),
    r("set-icons", Section::Look, "Icon style", &["icons", "icon pack", "tinted", "original"]),
    r("set-workspaces", Section::Workspaces, "Wrangle workspaces", &["workspaces", "pages", "spaces", "ws"]),
    r("set-weather", Section::Lowdown, "Weather in the lowdown", &["weather", "open-meteo", "location", "lowdown", "glance"]),
    r("set-lowdown", Section::Lowdown, "Calendar gang", &["calendar", "events", "lowdown", "glance", "agenda"]),
    r("set-feed", Section::Workspaces, "Feed pages hangin' around", &["feed", "rss", "news", "-1 screen", "pages"]),
    r("set-default", Section::System, "Set Tang as default home", &["default", "home app", "launcher", "role"]),
    r("set-export", Section::System, "Sling your settangs out", &["backup", "export", "save", "share", "config"]),
    r("set-import", Section::System, "Haul settangs in", &["restore", "import", "load", "config"]),
    r("set-hidden", Section::Hidden, "Hidden apps", &["hide", "unhide", "hidden"]),
];

pub fn row(id: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.id == id)
}

fn index() -> &'static [App] {
    static I: OnceLock<Vec<App>> = OnceLock::new();
    I.get_or_init(|| {
        ROWS.iter()
            .map(|r| {
                let mut a = App::new(format!("tang-setting/{}", r.id).as_str(), r.title.to_string());
                a.keywords.clear();
                a.add(Source::Tag, r.keywords.iter().copied());
                a.add(Source::Tag, [r.section.slug()]);
                a
            })
            .collect()
    })
}

/// Rows matching `query`, best first. Empty query → `None` (show all).
pub fn search(query: &str) -> Option<Vec<&'static Row>> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let mut c = SearchConfig::default();
    c.generic_fraction = 1.0;
    c.weights.entry(Source::Tag).or_insert_with(|| Source::Tag.default_weight());
    c.min_chars.entry(Source::Tag).or_insert(1);
    let mut hits: Vec<&'static Row> = rank(index(), q, &Usage::default(), 0, &c).into_iter().map(|h| &ROWS[h.index]).collect();
    hits.sort_by_key(|r| !(exact_title(r.title, q) || r.keywords.iter().any(|k| exact_title(k, q))));
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_every_section_has_rows() {
        let mut ids: Vec<_> = ROWS.iter().map(|r| r.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), ROWS.len());
        for s in Section::ALL {
            assert!(ROWS.iter().any(|r| r.section == s), "{s:?} empty");
            assert_eq!(Section::from_slug(s.slug()), Some(s));
        }
    }

    #[test]
    fn finds_by_title_keyword_and_t9() {
        let first = |q: &str| search(q).unwrap().first().map(|r| r.id);
        assert_eq!(first("haptics"), Some("set-haptics"));
        assert_eq!(first("vibration"), Some("set-haptics"));
        assert_eq!(first("rss"), Some("set-feed"));
        // Feed and Recordings keep their own per-page settings.
        assert!(search("recordings").unwrap().is_empty());
        assert_eq!(first("weather"), Some("set-weather"));
        assert_eq!(first("theme"), Some("set-theme"));
        // T9 for "dock" = 3625.
        assert!(search("3625").unwrap().iter().any(|r| r.section == Section::Dock));
        assert!(search("zzzz").unwrap().is_empty());
        assert!(search("  ").is_none());
    }

    #[test]
    fn slugs_and_aliases() {
        assert_eq!(Section::from_slug("feed"), None);
        assert_eq!(Section::from_slug("glance"), Some(Section::Lowdown));
        assert_eq!(Section::from_slug("nope"), None);
    }
}
