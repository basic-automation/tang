//! Tang's own settings, as one searchable index for the unified settings
//! screen (Phase 8). Rows are matched with the same rules as the system
//! settings catalog ([`crate::settings`]): word starts, initials, keywords,
//! T9, accents folded, exact title or keyword first.
//!
//! Feed and Recordings pages are not here: each such page carries its own
//! settings (two Feed pages can differ), reached from that page.

use std::sync::OnceLock;

use crate::{search as rank, settings::exact_title, App, SearchConfig, Source, Usage};

/// Categories of the settings screen, in display order. Each opens its own
/// subpage; feature long-press menus deep-link to one (`>settings ‹page›` too).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Home,
    Dock,
    Gestures,
    Drawer,
    Look,
    Workspaces,
    Lowdown,
    System,
    Hidden,
}

impl Section {
    pub const ALL: [Section; 9] = [
        Section::Home,
        Section::Dock,
        Section::Gestures,
        Section::Drawer,
        Section::Look,
        Section::Workspaces,
        Section::Lowdown,
        Section::System,
        Section::Hidden,
    ];

    /// Category title (top-level row, subpage app bar, breadcrumbs).
    pub fn header(self) -> &'static str {
        match self {
            Section::Home => "Home screen",
            Section::Dock => "Dock",
            Section::Gestures => "Gestures & feedback",
            Section::Drawer => "Drawer & search",
            Section::Look => "Look & theme",
            Section::Workspaces => "Workspaces",
            Section::Lowdown => "The Lowdown",
            Section::System => "Default home & backup",
            Section::Hidden => "Hidden apps",
        }
    }

    /// Name used by `>settings ‹page›` and deep links.
    pub fn slug(self) -> &'static str {
        match self {
            Section::Home => "home",
            Section::Dock => "dock",
            Section::Gestures => "gestures",
            Section::Drawer => "drawer",
            Section::Look => "theme",
            Section::Workspaces => "workspaces",
            Section::Lowdown => "lowdown",
            Section::System => "system",
            Section::Hidden => "hidden",
        }
    }

    /// Parse a slug or an alias (old slugs stay valid: "grid", "look", ...).
    pub fn from_slug(s: &str) -> Option<Section> {
        let s = s.trim().to_ascii_lowercase();
        Section::ALL.into_iter().find(|x| x.slug() == s).or(match s.as_str() {
            "grid" | "home screen" => Some(Section::Home),
            "search" | "app drawer" | "drawer & search" => Some(Section::Drawer),
            "look" | "themes" | "icons" | "wallpaper" => Some(Section::Look),
            "ws" | "workspace" => Some(Section::Workspaces),
            "glance" | "weather" => Some(Section::Lowdown),
            "default" | "about" | "backup" => Some(Section::System),
            "hide" | "hidden apps" => Some(Section::Hidden),
            _ => None,
        })
    }
}

/// Current values the top-level summaries are built from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub columns: u32,
    pub labels: bool,
    pub rotation: bool,
    pub dock_icons: u32,
    pub dock_rows: u32,
    pub haptics: bool,
    pub swipe_drawer: bool,
    pub swipe_down: bool,
    pub drawer_labels: bool,
    pub rail: bool,
    pub search_first: bool,
    pub theme: String,
    /// "original", "tinted", or anything else (an icon pack).
    pub icon_style: String,
    pub workspaces: usize,
    pub feed: bool,
    pub weather: bool,
    pub default_home: bool,
    pub hidden: usize,
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// One-line summary under a category on the top level.
pub fn summary(s: Section, v: &Snapshot) -> String {
    match s {
        Section::Home => format!("{} · labels {} · rotation {}", plural(v.columns as usize, "column", "columns"), on_off(v.labels), on_off(v.rotation)),
        Section::Dock => format!("{} · {}", plural(v.dock_icons as usize, "icon", "icons"), plural(v.dock_rows as usize, "row", "rows")),
        Section::Gestures => format!(
            "Haptics {} · swipe up {}",
            on_off(v.haptics),
            if v.swipe_drawer { "opens drawer" } else { "off" }
        ),
        Section::Drawer => format!("Labels {} · A–Z rail {} · search-first {}", on_off(v.drawer_labels), on_off(v.rail), on_off(v.search_first)),
        Section::Look => {
            let icons = match v.icon_style.as_str() {
                "original" => "original icons",
                "tinted" => "tinted icons",
                _ => "icon pack",
            };
            format!("{} · {icons}", v.theme)
        }
        Section::Workspaces => format!("{} · feed pages {}", plural(v.workspaces, "workspace", "workspaces"), on_off(v.feed)),
        Section::Lowdown => format!("Weather {}", on_off(v.weather)),
        Section::System => if v.default_home { "Tang is your default home".into() } else { "Tang isn't the default home".into() },
        Section::Hidden => if v.hidden == 0 { "No hidden apps".into() } else { plural(v.hidden, "hidden app", "hidden apps") },
    }
}

/// One row of the settings screen. `id` is the UI element id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub id: &'static str,
    pub section: Section,
    pub title: &'static str,
    /// Secondary line under the title: what the row does.
    pub desc: &'static str,
    pub keywords: &'static [&'static str],
}

const fn r(id: &'static str, section: Section, title: &'static str, desc: &'static str, keywords: &'static [&'static str]) -> Row {
    Row { id, section, title, desc, keywords }
}

/// Every searchable row, in display order within its section.
pub const ROWS: &[Row] = &[
    r("set-cols", Section::Home, "Grid columns", "Icons per row on home", &["columns", "grid", "size", "icons per row"]),
    r("set-labels", Section::Home, "App labels on home", "Show app names under home screen icons", &["labels", "names", "home labels"]),
    r("set-newapps", Section::Home, "Add new apps to home screen", "Put newly installed apps on the home screen", &["new apps", "add to home", "install"]),
    r("set-clock24", Section::Home, "24-hour time", "Show times as 13:00 instead of 1:00 PM", &["24 hour", "military time", "clock", "time format", "am pm"]),
    r("set-rotate", Section::Home, "Allow home screen rotation", "Turn the home screen when the phone turns", &["rotation", "rotate", "landscape"]),
    r("set-dock-icons", Section::Dock, "Icons per row", "Lowering moves the rightmost dock apps to home", &["dock", "dock icons"]),
    r("set-dock-rows", Section::Dock, "Rows", "Number of dock rows", &["dock rows", "dock"]),
    r("set-haptics", Section::Gestures, "Haptics", "Vibrate on taps, drags and long-presses", &["vibration", "vibrate", "feedback", "touch"]),
    r("set-swipe", Section::Gestures, "Swipe up to open the app drawer", "Swipe up on home to see all apps", &["swipe up", "drawer", "app drawer", "gesture"]),
    r("set-notif", Section::Gestures, "Swipe down for notifications", "Swipe down on home to open the notification shade", &["swipe down", "shade", "notifications", "gesture"]),
    r("set-dots", Section::Gestures, "Notification dots", "Needs notification access", &["badges", "dots", "notification access"]),
    r("set-drawer-cols", Section::Drawer, "Drawer columns", "Apps per row in the drawer", &["drawer columns", "drawer icon size", "apps per row", "drawer grid"]),
    r("set-drawer-labels", Section::Drawer, "App labels in drawer and folders", "Show app names in the drawer and in folders", &["drawer labels", "folder labels", "names", "labels"]),
    r("set-rail", Section::Drawer, "A–Z rail in drawer", "Letter scrubber along the drawer's edge", &["alphabet", "az", "scrubber", "drawer"]),
    r("set-contacts", Section::Drawer, "Contacts in the command bar", "Command bar results include your contacts", &["contacts", "people", "search", "command bar"]),
    r("set-web", Section::Drawer, "Web suggestions in the command bar (DuckDuckGo)", "Sends what you type in the command bar to DuckDuckGo", &["web", "suggestions", "duckduckgo", "internet", "search", "command bar"]),
    r("set-searchfirst", Section::Drawer, "Search-first", "Home opens the command bar with the keyboard and frequent apps; dock hides", &["keyboard", "search on home", "command bar", "frequent"]),
    r("set-theme", Section::Look, "Theme", "Wallpaper, colours, icon style and shape", &["theme", "colors", "colours", "palette", "wallpaper", "omarchy", "stone", "wood", "steel", "craft", "tang"]),
    r("set-dark", Section::Look, "Dark mode", "Light or dark colours for this theme; a new wallpaper never flips it", &["dark mode", "light mode", "dark", "light", "night", "mode"]),
    r("set-wallpaper", Section::Look, "Wallpaper", "Opens the system wallpaper picker", &["wallpaper", "background", "picture"]),
    r("set-background", Section::Look, "Background", "Your wallpaper photo, or a solid colour (tap to change)", &["background", "colour", "color", "solid", "paper", "wallpaper"]),
    r("set-icons", Section::Look, "Icon style", "Original, tinted, or an icon pack", &["icons", "icon pack", "tinted", "original"]),
    r("set-shape", Section::Look, "Icon shape", "Mask applied to app icons", &["shape", "circle", "squircle", "rounded", "square", "teardrop", "bevel", "notch", "scoop", "leaf"]),
    r("set-workspaces", Section::Workspaces, "Edit workspaces", "Add, rename and reorder workspaces and pages", &["workspaces", "pages", "spaces", "ws"]),
    r("set-feed", Section::Workspaces, "Feed pages", "Allow Feed pages in workspaces", &["feed", "rss", "news", "-1 screen", "pages"]),
    r("set-day", Section::Lowdown, "Your day in the lowdown", "Rank today's whole day; off shows only the next event", &["day", "today", "lowdown", "glance", "ranking"]),
    r("set-lowdown", Section::Lowdown, "Calendars to show", "Which calendars show in the Lowdown", &["calendar", "events", "lowdown", "glance", "agenda"]),
    r("set-morning", Section::Lowdown, "Mornin' brief", "How many events today, before the first one", &["morning", "brief", "summary", "lowdown"]),
    r("set-evening", Section::Lowdown, "Evenin' look-ahead", "Tomorrow's first event once today is done, from this hour", &["evening", "tomorrow", "look-ahead", "lowdown"]),
    r("set-leave", Section::Lowdown, "Leave-by buffer", "Minutes before an event with a place to say leave by", &["leave", "buffer", "travel", "lowdown"]),
    r("set-smartpicks", Section::Lowdown, "Smart picks", "Related reads and a Between pick from your feed (needs smart topics)", &["smart", "related", "reads", "between", "lowdown"]),
    r("set-notes", Section::Lowdown, "Event notes", "Show the first line of an event's description; read on the phone, never saved", &["description", "notes", "event", "lowdown"]),
    r("set-notiftext", Section::Lowdown, "Notification text", "Who messaged you before your next event; needs notification access, never saved", &["notifications", "messages", "text", "lowdown"]),
    r("set-reminders", Section::Lowdown, "Screen-off reminders", "A notification when it's time to leave or an event starts; uses one alarm", &["reminder", "alarm", "notification", "leave", "screen off", "lowdown"]),
    r("set-script", Section::Lowdown, "Ranking script", "Edit the Rhai script that ranks the Lowdown (opens on a Feed page)", &["script", "rhai", "ranking", "score", "lowdown"]),
    r("set-forget", Section::Lowdown, "Forget mutes", "Bring back what you hid from the Lowdown today", &["mute", "not this", "forget", "hidden", "lowdown"]),
    r("set-privacy", Section::Lowdown, "Your day stays on this phone", "Calendar, ranking and smart picks run here; nothing goes to the cloud", &["privacy", "cloud", "lowdown"]),
    r("set-weather", Section::Lowdown, "Weather in the Lowdown", "Location and units (Open-Meteo)", &["weather", "open-meteo", "location", "lowdown", "glance"]),
    r("set-default", Section::System, "Set Tang as default home", "Home button opens Tang", &["default", "home app", "launcher", "role"]),
    r("set-export", Section::System, "Export settings", "Share a backup file", &["backup", "export", "save", "share", "config"]),
    r("set-import", Section::System, "Import settings", "Restore from a backup file", &["restore", "import", "load", "config"]),
    r("set-hidden", Section::Hidden, "Hidden apps", "Unhide apps you hid from the drawer", &["hide", "unhide", "hidden"]),
];

/// "Home screen › Grid columns": a search result's second line.
pub fn breadcrumb(r: &Row) -> String {
    format!("{} \u{203a} {}", r.section.header(), r.title)
}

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
        assert_eq!(Section::from_slug("grid"), Some(Section::Home));
        assert_eq!(Section::from_slug("drawer"), Some(Section::Drawer));
        assert_eq!(Section::from_slug("search"), Some(Section::Drawer));
        assert_eq!(Section::from_slug("look"), Some(Section::Look));
        assert_eq!(Section::from_slug("nope"), None);
    }

    #[test]
    fn rows_have_literal_copy() {
        for r in ROWS {
            assert!(!r.desc.is_empty(), "{} has no description", r.id);
            for t in [r.title, r.desc, r.section.header()] {
                assert!(!t.to_lowercase().contains("thang"), "{t}");
            }
        }
        assert_eq!(breadcrumb(row("set-cols").unwrap()), "Home screen \u{203a} Grid columns");
        assert_eq!(row("set-rail").unwrap().section, Section::Drawer);
    }

    #[test]
    fn summaries() {
        let v = Snapshot {
            columns: 5,
            labels: false,
            rotation: false,
            dock_icons: 9,
            dock_rows: 1,
            haptics: true,
            swipe_drawer: true,
            drawer_labels: true,
            rail: true,
            theme: "Stone".into(),
            icon_style: "tinted".into(),
            workspaces: 1,
            feed: true,
            ..Default::default()
        };
        assert_eq!(summary(Section::Home, &v), "5 columns · labels off · rotation off");
        assert_eq!(summary(Section::Dock, &v), "9 icons · 1 row");
        assert_eq!(summary(Section::Gestures, &v), "Haptics on · swipe up opens drawer");
        assert_eq!(summary(Section::Drawer, &v), "Labels on · A–Z rail on · search-first off");
        assert_eq!(summary(Section::Look, &v), "Stone · tinted icons");
        assert_eq!(summary(Section::Workspaces, &v), "1 workspace · feed pages on");
        assert_eq!(summary(Section::System, &v), "Tang isn't the default home");
        assert_eq!(summary(Section::Hidden, &v), "No hidden apps");
        let w = Snapshot { dock_rows: 2, swipe_drawer: false, default_home: true, hidden: 1, icon_style: "pack.x".into(), ..v };
        assert_eq!(summary(Section::Dock, &w), "9 icons · 2 rows");
        assert_eq!(summary(Section::Gestures, &w), "Haptics on · swipe up off");
        assert_eq!(summary(Section::System, &w), "Tang is your default home");
        assert_eq!(summary(Section::Hidden, &w), "1 hidden app");
        assert_eq!(summary(Section::Look, &w), "Stone · icon pack");
    }
}
