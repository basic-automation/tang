//! Accessibility (3.7 K): the virtual-node list the launcher hands to
//! Android's `AccessibilityNodeProvider`, and the announcement strings for
//! icon-only controls. GPUI draws everything on one surface, so without
//! these nodes TalkBack sees a single blank view.
//!
//! Nodes are built once per frame from the bounds controls were painted at
//! (logical px, topmost last) and re-sent only when [`encode`] changes.

/// Android class the node reports, which sets TalkBack's role word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// `android.widget.Button` ("button").
    Button = 0,
    /// `android.widget.EditText` ("edit box").
    EditText = 1,
    /// `android.widget.ImageView` (app tiles: label only).
    Image = 2,
    /// `android.view.View` (page dots, plain items).
    View = 3,
    /// A pane (`android.view.ViewGroup` with a pane title): the popup.
    Pane = 4,
    /// `android.widget.Switch` (checkable toggles).
    Toggle = 5,
}

/// Node flags (bit set).
pub mod flag {
    pub const CLICKABLE: u16 = 1;
    pub const LONG_CLICKABLE: u16 = 1 << 1;
    pub const CHECKABLE: u16 = 1 << 2;
    pub const CHECKED: u16 = 1 << 3;
    pub const SELECTED: u16 = 1 << 4;
    /// Shown but not usable (`setEnabled(false)`).
    pub const DISABLED: u16 = 1 << 5;
    pub const FOCUSED: u16 = 1 << 6;
    pub const EDITABLE: u16 = 1 << 7;
    /// Offers ACTION_SCROLL_FORWARD / BACKWARD.
    pub const SCROLLABLE: u16 = 1 << 8;
    /// Offers ACTION_DISMISS (mapped to Back).
    pub const DISMISSABLE: u16 = 1 << 9;
    /// A section or card title (TalkBack heading navigation; API 28+).
    pub const HEADING: u16 = 1 << 10;
}

/// One virtual view.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Stable key ("kb-toggle", "tile/<app id>", ...); hashed to the virtual id.
    pub key: String,
    /// x, y, w, h in logical px (as painted, already clipped).
    pub rect: [f32; 4],
    pub role: Role,
    /// What TalkBack reads (contentDescription).
    pub text: String,
    pub flags: u16,
}

impl Node {
    pub fn new(key: impl Into<String>, rect: [f32; 4], role: Role, text: impl Into<String>, flags: u16) -> Self {
        Self { key: key.into(), rect, role, text: text.into(), flags }
    }
}

/// Virtual view id for `key`: FNV-1a, kept positive and clear of
/// `View.NO_ID` (-1) and `HOST_VIEW_ID` (-1) on the Java side.
pub fn id(key: &str) -> i32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in key.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    let v = (h & 0x7fff_ffff) as i32;
    if v == 0 { 1 } else { v }
}

/// Wire format for `LauncherBridge.a11yUpdate(String)`: one line per node,
/// fields tab-separated: id, left, top, right, bottom (physical px, rounded
/// outward), role, flags, text. Tabs and newlines in text become spaces.
/// Empty rects are dropped; duplicate keys keep the topmost (last) node.
pub fn encode(nodes: &[Node], scale: f32) -> String {
    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    for n in nodes.iter().rev() {
        let [x, y, w, h] = n.rect;
        if !(w > 0.0 && h > 0.0) || n.text.trim().is_empty() || !seen.insert(n.key.as_str()) {
            continue;
        }
        // Every edge rounds the same way, so neighbours that touch in dp
        // share a pixel edge instead of overlapping by one (floor/ceil did).
        let (l, t, r, b) = ((x * scale).round() as i32, (y * scale).round() as i32, ((x + w) * scale).round() as i32, ((y + h) * scale).round() as i32);
        // A sub-pixel mark still gets one pixel rather than an empty rect.
        let (r, b) = (r.max(l + 1), b.max(t + 1));
        let text: String = n.text.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect();
        // Reversed while deduplicating; prepend keeps paint order (topmost last).
        out.insert_str(0, &format!("{}\t{l}\t{t}\t{r}\t{b}\t{}\t{}\t{text}\n", id(&n.key), n.role as u8, n.flags));
    }
    out
}

// ---------- announcement strings (English source; localise later) ----------

/// Keyboard toggle: names the action, matching the visible mode key.
pub fn kb_toggle(t9: bool) -> &'static str {
    if t9 { "Switch to letter keyboard" } else { "Switch to number keypad" }
}

/// Icon-only app tile (home, dock, drawer; letter tiles too, never the letter).
pub fn app(label: &str, work: bool, private: bool, paused: bool) -> String {
    let mut s = label.to_string();
    if work {
        s.push_str(", work");
    }
    if private {
        s.push_str(", private");
    }
    if paused {
        s.push_str(", paused. Double-tap to turn on work apps");
    }
    s
}

/// Drawer A–Z rail letter (one button per letter; `#` = digits and symbols).
pub fn rail_jump(c: char) -> String {
    format!("Jump to {c}")
}

/// The bubble that follows a finger scrubbing the drawer's A–Z rail: names
/// the letter under it, re-announced per letter as the scrub crosses them.
pub fn rail_scrub_bubble(c: char) -> String {
    format!("Scrubbing {c}")
}

pub fn folder(name: &str, apps: usize) -> String {
    format!("Folder, {name}, {apps} apps")
}

/// Page dots: one node; `kind` is "Feed" / "Recordings" for special pages.
pub fn page(n: usize, of: usize, kind: Option<&str>) -> String {
    match kind {
        Some(k) => format!("Page {n} of {of}, {k}"),
        None => format!("Page {n} of {of}"),
    }
}

/// Popup round buttons, by their visible glyph's action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuButton {
    AppInfo,
    Hide,
    Uninstall,
    Pause,
    UninstallUpdates,
}

pub fn menu_button(b: MenuButton, label: &str) -> String {
    match b {
        MenuButton::AppInfo => format!("App info for {label}"),
        MenuButton::Hide => format!("Hide {label}"),
        MenuButton::Uninstall => format!("Uninstall {label}"),
        MenuButton::Pause => format!("Pause {label}"),
        MenuButton::UninstallUpdates => format!("Uninstall updates for {label}"),
    }
}

/// The popup's pane title.
pub fn menu_pane(label: &str) -> String {
    format!("{label} options")
}

pub const CLOSE_MENU: &str = "Close menu";
/// Scrim behind an open folder card.
pub const CLOSE_FOLDER: &str = "Close folder";
pub const CLOSE_SHEET: &str = "Close sheet";
/// Widgets picker: back button, group headers and provider rows.
pub const WIDGET_PICKER_BACK: &str = "Back, close Widgets";
pub fn widget_group(app: &str) -> String {
    format!("{app} widgets")
}
pub fn widget_provider(label: &str, cols: u32, rows: u32) -> String {
    format!("{label}, {cols} by {rows}, add to home")
}
pub const READ_SIZE_DOWN: &str = "Smaller text";
pub const READ_SIZE_UP: &str = "Bigger text";

/// Workspace bar chip: "<name>, workspace, N of M" (selection is a flag).
pub fn workspace(name: &str, n: usize, of: usize) -> String {
    format!("{name}, workspace, {n} of {of}")
}

/// Feed page header icon-only buttons.
pub const FEED_SORT: &str = "Sort feed";
pub const FEED_REFRESH: &str = "Refresh feed";
pub const FEED_ADD: &str = "Add feed";

/// Feed reader chrome.
pub const FEED_READER_BACK: &str = "Back to feed";
pub const FEED_READER_OPEN: &str = "Open in Vanadium";
/// Reader Aa button (reading font / theme / size sheet).
pub const FEED_READER_AA: &str = "Reading settings, make it your thang";
/// A feed card's ⋮ menu pane title.
pub fn feed_menu_pane(title: &str) -> String {
    format!("Options for {title}")
}

/// A feed card: its title, then where it came from.
pub fn feed_card(title: &str, source: &str) -> String {
    feed_card_by(title, source, None)
}
/// A feed card with its author: "Title, by Jane Doe, source".
pub fn feed_card_by(title: &str, source: &str, author: Option<&str>) -> String {
    let mut s = title.to_string();
    if let Some(a) = author.filter(|a| !a.is_empty()) { s.push_str(", by "); s.push_str(a) }
    if !source.is_empty() { s.push_str(", "); s.push_str(source) }
    s
}
/// The reader's meta line: "Lobsters · Jane Doe's thang · 4 h · 27 min read".
pub fn feed_reader_meta(source: &str, author: Option<&str>, age: &str, minutes: u32) -> String {
    let mut parts: Vec<String> = vec![];
    if !source.is_empty() { parts.push(source.to_string()) }
    if let Some(a) = author.filter(|a| !a.is_empty()) { parts.push(format!("{a}'s thang")) }
    parts.push(age.to_string());
    parts.push(format!("{minutes} min read"));
    parts.join(" · ")
}
/// A feed card's overflow (⋮) button.
/// A feed that keeps failing: the error card (long-press = that feed's settings).
pub fn feed_error(name: &str, why: &str) -> String {
    format!("{name} ain't answerin'. {why}")
}

/// The error card's ⋮ (that feed's settings).
pub fn feed_error_more(name: &str) -> String {
    format!("Settangs for {name}")
}

/// A reader paragraph with links: TalkBack hears which words are links.
pub fn reader_para(text: &str, links: &[&str]) -> String {
    match links {
        [] => text.to_string(),
        [one] => format!("{text} (link: {one})"),
        many => format!("{text} (links: {})", many.join(", ")),
    }
}

pub fn feed_more(title: &str) -> String {
    format!("More options for {title}")
}

/// Home long-press menu: pane title and rows. Each row's visible text IS its
/// spoken label (the UI renders these constants), so TalkBack says what is shown.
pub const HOME_MENU: &str = "Workspaces menu";
pub const HM_THEMES: &str = "Themes";
pub const HM_LOOK: &str = "Look & theme";
pub const HM_WORKSPACES: &str = "Edit workspaces";
pub const HM_PAGES: &str = "Edit pages";
pub const HM_FEED: &str = "Add a Feed page";
pub const HM_WIDGETS: &str = "Widgets";
pub const HM_WALLPAPER: &str = "Wallpaper";
pub const HM_ICONS: &str = "Icon style";
pub const HM_SHAPE: &str = "Icon shape";
pub const HM_SETTINGS: &str = "Settings";

/// Command bar (home pill) and drawer filter hints, shown with a trailing
/// "…" (`pill_hint`) and spoken bare.
macro_rules! pill_search { () => { "Do that thang" } }
macro_rules! pill_filter { () => { "Filter apps" } }
pub const PILL_SEARCH: &str = pill_search!();
pub const PILL_FILTER: &str = pill_filter!();
/// What the home pill is called (spoken before its hint or query).
pub const COMMAND_BAR: &str = "Command bar";

/// The pill's visible placeholder: the spoken hint plus "…".
/// The command bar's placeholder as typed on the T9 keypad (in T9 mode):
/// "Do that thang…" and "Filter apps…" spelled in keypad digits.
pub fn pill_hint_t9(drawer: bool) -> &'static str {
    if drawer { "345837 2777…" } else { "36 8428 84264…" }
}

pub fn pill_hint(drawer: bool) -> &'static str {
    if drawer { concat!(pill_filter!(), "…") } else { concat!(pill_search!(), "…") }
}

/// Folder long-press menu.
/// The folder menu pane: name plus the count its header shows ("N in the gang").
pub fn folder_menu(name: &str, apps: usize) -> String {
    format!("Folder {name} options, {apps} in the gang")
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderAction {
    Open,
    Rename,
}
pub fn folder_action(a: FolderAction, name: &str) -> String {
    match a {
        FolderAction::Open => format!("Open {name}"),
        FolderAction::Rename => format!("Rename {name}"),
    }
}

/// Folder long-press menu rows: node label == visible text.
pub const FM_OPEN: &str = "Open";
pub const FM_RENAME: &str = "Rename";
pub const FM_UNGROUP: &str = "Ungroup (apps go to free home cells)";
pub const FM_REMOVE: &str = "Remove folder\u{2026}";

/// Edit workspaces / Edit pages controls.
pub const EDIT_DONE: &str = "Done";
pub const NEW_WORKSPACE: &str = "New workspace";
pub const ADD_PAGE: &str = "Add page";
pub const IMPORT_THEME: &str = "Import…  (Omarchy theme folder)";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsAction {
    Rename,
    Theme,
    Left,
    Right,
    Default,
    Delete,
}
/// A workspace card control; `extra` is the theme name for `Theme`.
pub fn ws_action(a: WsAction, name: &str, extra: &str) -> String {
    match a {
        WsAction::Rename => format!("Rename {name}"),
        WsAction::Theme => format!("Theme for {name}, {extra}"),
        WsAction::Left => format!("Move {name} left"),
        WsAction::Right => format!("Move {name} right"),
        WsAction::Default => format!("Set default, {name}"),
        WsAction::Delete => format!("Delete…, {name}"),
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAction {
    Remove,
    Left,
    Right,
    Home,
}
/// A page card control (`n` is 1-based).
pub fn page_action(a: PageAction, n: usize) -> String {
    match a {
        PageAction::Remove => format!("Remove page {n}"),
        PageAction::Left => format!("Move page {n} left"),
        PageAction::Right => format!("Move page {n} right"),
        PageAction::Home => format!("Make page {n} home"),
    }
}
/// A page card: "Page N of M, <kind>[, home]".
pub fn page_card(n: usize, of: usize, kind: &str, home: bool) -> String {
    format!("Page {n} of {of}, {kind}{}", if home { ", home" } else { "" })
}
/// System wallpaper target in the theme picker: 1 home, 2 lock, 3 both.
pub fn set_wallpaper(which: u32) -> &'static str {
    match which {
        1 => "Set wallpaper on home screen",
        2 => "Set wallpaper on lock screen",
        _ => "Set wallpaper on home and lock screens",
    }
}

/// The Lowdown segment: its visible text, plus "weather" for the forecast
/// segment (its glyph carries the meaning otherwise).
pub fn lowdown(text: &str, weather: bool) -> String {
    if weather { format!("Weather, {text}") } else { text.to_string() }
}

/// A Permissions-tab row: "<Permission>: on|off, opens system page" (the
/// switch is read-only; a tap opens the app's system details page).
pub fn perm(label: &str, on: bool) -> String {
    format!("{label}: {}, opens system page", if on { "on" } else { "off" })
}

/// "<tab name>, tab, N of M" (selection is a flag, not text).
pub fn tab(name: &str, n: usize, of: usize) -> String {
    format!("{name}, tab, {n} of {of}")
}

/// Search pill text: the query, else the hint; Loading / Error override.
pub fn pill(query: &str, drawer: bool, loading: bool, error: bool) -> String {
    if error {
        "Search failed. Retry".into()
    } else if loading {
        "Searching".into()
    } else if drawer {
        if query.is_empty() { PILL_FILTER.into() } else { query.into() }
    } else if query.is_empty() {
        format!("{COMMAND_BAR}, {PILL_SEARCH}")
    } else {
        format!("{COMMAND_BAR}, {query}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_picker_labels() {
        assert_eq!(widget_group("Clock"), "Clock widgets");
        assert_eq!(widget_provider("Alarm", 4, 2), "Alarm, 4 by 2, add to home");
    }

    #[test]
    fn home_menu_rows_say_what_they_do() {
        // Context-menu rows are literal (user, 2026-11-30): no slang, no rhymes.
        for l in [HM_LOOK, HM_THEMES, HM_WORKSPACES, HM_PAGES, HM_WIDGETS, HM_WALLPAPER, HM_ICONS, HM_SHAPE, HM_SETTINGS] {
            let low = l.to_lowercase();
            assert!(!["thang", "gang", "bang", "shebang"].iter().any(|w| low.contains(w)), "{l} should be a plain label");
        }
    }

    #[test]
    fn feed_card_labels() {
        assert_eq!(feed_card("Rust 2.0", "blog.rust-lang.org"), "Rust 2.0, blog.rust-lang.org");
        assert_eq!(feed_card("Rust 2.0", ""), "Rust 2.0");
        assert_eq!(feed_card_by("Rust 2.0", "Lobsters", Some("Jane Doe")), "Rust 2.0, by Jane Doe, Lobsters");
        assert_eq!(feed_reader_meta("Lobsters", Some("Jane Doe"), "4 h", 27), "Lobsters · Jane Doe's thang · 4 h · 27 min read");
        assert_eq!(feed_reader_meta("Lobsters", None, "4 h", 27), "Lobsters · 4 h · 27 min read");
        assert_eq!(feed_more("Rust 2.0"), "More options for Rust 2.0");
    }

    #[test]
    fn adjacent_hits_share_an_edge() {
        // Two touching 48 dp hits at a fractional dp offset, density 2.625.
        let a = Node::new("a", [10.3, 0.0, 48.0, 48.0], Role::Button, "A", 0);
        let b = Node::new("b", [58.3, 0.0, 48.0, 48.0], Role::Button, "B", 0);
        let s = encode(&[a, b], 2.625);
        let f: Vec<Vec<&str>> = s.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(f[0][3], f[1][1]);
        assert_eq!(f[0][3].parse::<i32>().unwrap() - f[0][1].parse::<i32>().unwrap(), 126);
    }

    #[test]
    fn sub_pixel_mark_keeps_one_pixel() {
        let a = Node::new("a", [10.0, 10.0, 0.1, 0.1], Role::Button, "A", 0);
        let f: Vec<i32> = encode(&[a], 2.625).lines().next().unwrap().split('\t').skip(1).take(4).map(|v| v.parse().unwrap()).collect();
        assert!(f[2] > f[0] && f[3] > f[1]);
    }

    #[test]
    fn editor_and_menu_labels_are_plain() {
        assert_eq!(ws_action(WsAction::Left, "Work", ""), "Move Work left");
        assert_eq!(ws_action(WsAction::Theme, "Work", "Stone"), "Theme for Work, Stone");
        assert_eq!(page_action(PageAction::Home, 2), "Make page 2 home");
        assert_eq!(page_card(1, 3, "Feed", true), "Page 1 of 3, Feed, home");
        assert_eq!(folder_action(FolderAction::Rename, "The Gang"), "Rename The Gang");
        assert_eq!(folder_menu("The Gang", 3), "Folder The Gang options, 3 in the gang");
    }

    #[test]
    fn perm_rows_say_state_and_destination() {
        assert_eq!(perm("Camera", true), "Camera: on, opens system page");
        assert_eq!(perm("Network", false), "Network: off, opens system page");
    }

    #[test]
    fn ids_are_stable_positive_and_distinct() {
        assert_eq!(id("kb-toggle"), id("kb-toggle"));
        assert_ne!(id("kb-toggle"), id("search"));
        for k in ["", "a", "tile/x", "menu-btn/0"] {
            assert!(id(k) > 0, "{k}");
        }
    }

    #[test]
    fn encode_scales_rounds_out_and_keeps_paint_order() {
        let nodes = [
            Node::new("a", [1.2, 2.0, 10.0, 10.0], Role::Image, "Maps", flag::CLICKABLE | flag::LONG_CLICKABLE),
            Node::new("b", [0.0, 0.0, 0.0, 10.0], Role::Button, "empty rect", 0),
            Node::new("c", [0.0, 0.0, 5.0, 5.0], Role::Button, "Tab\there\nnow", flag::CLICKABLE),
            Node::new("a", [0.0, 0.0, 4.0, 4.0], Role::Image, "Maps on top", 0),
        ];
        let s = encode(&nodes, 2.0);
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines.len(), 2, "{s}");
        assert_eq!(lines[0], format!("{}\t0\t0\t10\t10\t0\t1\tTab here now", id("c")));
        assert_eq!(lines[1], format!("{}\t0\t0\t8\t8\t2\t0\tMaps on top", id("a")));
        assert_eq!(encode(&[Node::new("x", [0.0, 0.0, 1.0, 1.0], Role::View, "  ", 0)], 1.0), "");
    }

    #[test]
    fn visible_text_labels_match_what_is_shown() {
        assert_eq!(pill("", false, false, false), "Command bar, Do that thang");
        // The command bar is named, then its visible hint; the drawer filter is the hint.
        assert!(pill("", false, false, false).ends_with(pill_hint(false).trim_end_matches('…')));
        assert_eq!(pill_hint(false), "Do that thang…");
        assert_eq!(pill_hint_t9(false), "36 8428 84264…");
        assert_eq!(pill_hint(true).trim_end_matches('…'), pill("", true, false, false));
        assert_eq!(pill("mail", false, false, false), "Command bar, mail");
        assert_eq!(HM_WIDGETS, "Widgets");
        assert_eq!(HM_SETTINGS, "Settings");
        assert_eq!(HM_FEED, "Add a Feed page");
    }

    #[test]
    fn strings() {
        assert_eq!(kb_toggle(false), "Switch to number keypad");
        assert_eq!(kb_toggle(true), "Switch to letter keyboard");
        assert_eq!(app("Gmail", true, false, true), "Gmail, work, paused. Double-tap to turn on work apps");
        assert_eq!(app("Bank", false, true, false), "Bank, private");
        assert_eq!(menu_button(MenuButton::UninstallUpdates, "Chrome"), "Uninstall updates for Chrome");
        assert_eq!(tab("Permissions", 2, 2), "Permissions, tab, 2 of 2");
        assert_eq!(page(1, 3, Some("Feed")), "Page 1 of 3, Feed");
        assert_eq!(folder("Games", 4), "Folder, Games, 4 apps");
        assert_eq!(pill("", true, false, false), "Filter apps");
        assert_eq!(pill("ma", false, true, false), "Searching");
        assert_eq!(page(2, 4, None), "Page 2 of 4");
        assert_eq!(workspace("Work", 2, 3), "Work, workspace, 2 of 3");
        assert_eq!(lowdown("18°", true), "Weather, 18°");
        assert_eq!(lowdown("Lunch at 12:00", false), "Lunch at 12:00");
        assert_eq!(FEED_REFRESH, "Refresh feed");
    }
}

/// Text-field toolbar screen-reader labels: plain Android terms, not the
/// -ang button copy (docs/design/text-fields.md §6.7).
pub const TF_CUT: &str = "Cut";
pub const TF_COPY: &str = "Copy";
pub const TF_PASTE: &str = "Paste";
pub const TF_SELECT_ALL: &str = "Select all";
