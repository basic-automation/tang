//! The long-press menu on a search result: which entries it shows, and the
//! `search.hidden` edit behind "Hide from search".

use crate::config::Config;

/// One entry of the long-press menu, in display order.
///
/// Laid out like Pixel Launcher's popup: an "Open" row, shortcut rows, a
/// divider, then the system actions as a row of round buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    Open,
    /// App shortcut by index into the list the platform returned.
    Shortcut(usize),
    AppInfo,
    Uninstall,
    /// Updated system app: remove updates, back to the factory version.
    UninstallUpdates,
    Hide,
    /// Pause the app (Digital Wellbeing / app usage settings), when available.
    Pause,
    /// Pin to the first free home cell.
    AddHome,
    /// Pin to the dock (when it has room).
    AddDock,
    /// Remove from home and dock (stays in search / drawer).
    Unpin,
    /// Open the widget picker on this app's widgets.
    Widgets,
}

/// What the platform knows about the pressed app.
#[derive(Debug, Clone, Copy, Default)]
pub struct MenuFacts {
    /// Preinstalled (FLAG_SYSTEM): uninstall would only remove updates.
    pub system: bool,
    /// System app with updates installed (FLAG_UPDATED_SYSTEM_APP).
    pub updated: bool,
    /// The launcher may start an uninstall for it (own profile, no
    /// DISALLOW_UNINSTALL_APPS / DISALLOW_APPS_CONTROL restriction).
    pub can_uninstall: bool,
    /// Number of app shortcuts available (0 when not default home).
    pub shortcuts: usize,
    /// Something handles the app-usage ("Pause app") intent for it.
    pub can_pause: bool,
}

/// At most this many shortcuts are listed (Android caps launcher shortcuts at 4–5).
pub const MAX_SHORTCUTS: usize = 4;

impl MenuItem {
    /// Open and shortcuts are rows above the divider.
    pub fn is_row(&self) -> bool {
        matches!(self, MenuItem::Open | MenuItem::Shortcut(_) | MenuItem::AddHome | MenuItem::AddDock | MenuItem::Unpin | MenuItem::Widgets)
    }
}

pub fn menu_items(f: MenuFacts) -> Vec<MenuItem> {
    let mut v: Vec<MenuItem> = vec![MenuItem::Open];
    v.extend((0..f.shortcuts.min(MAX_SHORTCUTS)).map(MenuItem::Shortcut));
    v.push(MenuItem::AppInfo);
    if f.can_uninstall {
        if !f.system {
            v.push(MenuItem::Uninstall);
        } else if f.updated {
            v.push(MenuItem::UninstallUpdates);
        }
    }
    v.push(MenuItem::Hide);
    if f.can_pause {
        v.push(MenuItem::Pause);
    }
    v
}

/// Where the popup goes relative to the pressed row (logical px, y down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Above the row (preferred: results sit on the bottom search box).
    pub above: bool,
    /// Height available on that side; the popup scrolls beyond it.
    pub max_h: f32,
}

/// Place a popup of height `want` next to the row spanning
/// `row_top..row_bottom`, `gap` away from it, inside `safe_top..safe_bottom`
/// (status bar / keyboard excluded). Above when it fits, else below when it
/// fits there, else on the roomier side. The row itself is never covered.
pub fn place(row_top: f32, row_bottom: f32, safe_top: f32, safe_bottom: f32, gap: f32, want: f32) -> Placement {
    let above = (row_top - gap - safe_top).max(0.0);
    let below = (safe_bottom - row_bottom - gap).max(0.0);
    if want <= above || (want > below && above >= below) {
        Placement { above: true, max_h: above }
    } else {
        Placement { above: false, max_h: below }
    }
}

impl Placement {
    /// Card height on this side: the natural height `want` when it fits,
    /// else the side's space, but never below `min_h` (fixed chrome, one
    /// list row and the footer; the card may then overlap the scrim side).
    pub fn height(&self, want: f32, min_h: f32) -> f32 {
        want.min(self.max_h).max(min_h)
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum HideError {
    #[error("config.toml does not parse: {0}")]
    Parse(String),
    #[error("couldn't slot that thang in safe; add it to search.hidden by hand")]
    Unsafe,
}

/// Add `entry` to `search.hidden` in the config file text, keeping the
/// user's comments and layout. Only the `hidden = [...]` line(s) are
/// rewritten (keeping a trailing comment on a one-line array); when absent it
/// is inserted under `[search]`, or a `[search]` table is appended. The
/// result is re-parsed and must equal the old config plus the entry, else
/// nothing is changed. Returns `Ok(None)` when already hidden.
pub fn add_hidden(text: &str, entry: &str) -> Result<Option<String>, HideError> {
    let before: Config = toml::from_str(text).map_err(|e| HideError::Parse(e.to_string()))?;
    if before.search.hidden.iter().any(|h| h == entry) {
        return Ok(None);
    }
    let mut want = before.clone();
    want.search.hidden.push(entry.to_string());
    rewrite_hidden(text, want).map(Some)
}

/// Remove `entry` from `search.hidden` ("Unhide" in Home settings), with the
/// same comment-preserving rewrite as [`add_hidden`]. `Ok(None)` when absent.
pub fn remove_hidden(text: &str, entry: &str) -> Result<Option<String>, HideError> {
    let before: Config = toml::from_str(text).map_err(|e| HideError::Parse(e.to_string()))?;
    if !before.search.hidden.iter().any(|h| h == entry) {
        return Ok(None);
    }
    let mut want = before.clone();
    want.search.hidden.retain(|h| h != entry);
    rewrite_hidden(text, want).map(Some)
}

fn rewrite_hidden(text: &str, want: Config) -> Result<String, HideError> {
    let array = toml_array(&want.search.hidden);

    let lines: Vec<&str> = text.lines().collect();
    let header = |l: &str| l.trim_start().starts_with('[');
    let search_at = lines.iter().position(|l| strip_comment(l).trim() == "[search]");
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 3);
    match search_at {
        Some(s) => {
            let end = (s + 1..lines.len()).find(|&i| header(lines[i])).unwrap_or(lines.len());
            let key = (s + 1..end).find(|&i| {
                let l = strip_comment(lines[i]).trim_start();
                l.strip_prefix("hidden").is_some_and(|r| r.trim_start().starts_with('='))
            });
            match key {
                Some(k) => {
                    // Find the line closing the array (bracket depth outside strings).
                    let mut depth = 0i32;
                    let mut close = None;
                    for (i, l) in lines.iter().enumerate().take(end).skip(k) {
                        depth += bracket_delta(strip_comment(l));
                        if depth <= 0 && i >= k && strip_comment(l).contains(']') {
                            close = Some(i);
                            break;
                        }
                    }
                    let close = close.ok_or(HideError::Unsafe)?;
                    let indent: String = lines[k].chars().take_while(|c| c.is_whitespace()).collect();
                    let comment = if close == k { comment_of(lines[k]) } else { "" };
                    out.extend(lines[..k].iter().map(|s| s.to_string()));
                    let pad = if comment.is_empty() { String::new() } else { "  ".to_string() };
                    out.push(format!("{indent}hidden = {array}{pad}{comment}"));
                    out.extend(lines[close + 1..].iter().map(|s| s.to_string()));
                }
                None => {
                    out.extend(lines[..=s].iter().map(|s| s.to_string()));
                    out.push(format!("hidden = {array}"));
                    out.extend(lines[s + 1..].iter().map(|s| s.to_string()));
                }
            }
        }
        None => {
            out.extend(lines.iter().map(|s| s.to_string()));
            out.push(String::new());
            out.push("[search]".into());
            out.push(format!("hidden = {array}"));
        }
    }
    let mut new = out.join("\n");
    if text.ends_with('\n') || search_at.is_none() {
        new.push('\n');
    }
    match toml::from_str::<Config>(&new) {
        Ok(after) if after == want => Ok(new),
        _ => Err(HideError::Unsafe),
    }
}

fn toml_array(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|s| toml::Value::String(s.clone()).to_string()).collect();
    format!("[{}]", items.join(", "))
}

/// The line without a trailing `# comment` (a `#` inside a string is kept).
fn strip_comment(l: &str) -> &str {
    let (mut q, mut esc) = (None::<char>, false);
    for (i, ch) in l.char_indices() {
        match q {
            Some(c) => {
                if esc {
                    esc = false;
                } else if ch == '\\' && c == '"' {
                    esc = true;
                } else if ch == c {
                    q = None;
                }
            }
            None if ch == '"' || ch == '\'' => q = Some(ch),
            None if ch == '#' => return &l[..i],
            None => {}
        }
    }
    l
}

fn comment_of(l: &str) -> &str {
    &l[strip_comment(l).len()..]
}

fn bracket_delta(code: &str) -> i32 {
    let (mut d, mut q, mut esc) = (0, None::<char>, false);
    for ch in code.chars() {
        match q {
            Some(c) => {
                if esc {
                    esc = false;
                } else if ch == '\\' && c == '"' {
                    esc = true;
                } else if ch == c {
                    q = None;
                }
            }
            None if ch == '"' || ch == '\'' => q = Some(ch),
            None if ch == '[' => d += 1,
            None if ch == ']' => d -= 1,
            None => {}
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unhide_round_trips() {
        let text = "theme = \"x\"\n[search]\nhidden = [\"a/A\", \"b\"]  # mine\n";
        let out = remove_hidden(text, "a/A").unwrap().unwrap();
        assert!(out.contains("hidden = [\"b\"]  # mine"), "{out}");
        assert_eq!(remove_hidden(&out, "a/A").unwrap(), None);
    }

    #[test]
    fn items_for_user_app_with_shortcuts() {
        let v = menu_items(MenuFacts { system: false, updated: false, can_uninstall: true, shortcuts: 7, can_pause: false });
        assert_eq!(
            v,
            vec![
                MenuItem::Open,
                MenuItem::Shortcut(0),
                MenuItem::Shortcut(1),
                MenuItem::Shortcut(2),
                MenuItem::Shortcut(3),
                MenuItem::AppInfo,
                MenuItem::Uninstall,
                MenuItem::Hide
            ]
        );
    }

    #[test]
    fn pause_only_when_available() {
        let f = MenuFacts { can_pause: true, ..Default::default() };
        assert_eq!(menu_items(f).last(), Some(&MenuItem::Pause));
        assert!(!menu_items(MenuFacts::default()).contains(&MenuItem::Pause));
    }

    #[test]
    fn system_or_disallowed_apps_have_no_uninstall() {
        for f in [
            MenuFacts { system: true, updated: false, can_uninstall: true, shortcuts: 0, can_pause: false },
            MenuFacts { system: false, updated: false, can_uninstall: false, shortcuts: 0, can_pause: false },
            MenuFacts { system: true, updated: true, can_uninstall: false, shortcuts: 0, can_pause: false },
        ] {
            let v = menu_items(f);
            assert!(!v.contains(&MenuItem::Uninstall));
            assert_eq!(v, vec![MenuItem::Open, MenuItem::AppInfo, MenuItem::Hide]);
            assert_eq!(v.iter().filter(|i| i.is_row()).count(), 1);
        }
    }

    #[test]
    fn updated_system_apps_offer_uninstall_updates() {
        let v = menu_items(MenuFacts { system: true, updated: true, can_uninstall: true, shortcuts: 0, can_pause: false });
        assert_eq!(v, vec![MenuItem::Open, MenuItem::AppInfo, MenuItem::UninstallUpdates, MenuItem::Hide]);
        assert!(!MenuItem::UninstallUpdates.is_row());
        // A user app never gets the updates entry, even if the flag leaked.
        let v = menu_items(MenuFacts { system: false, updated: true, can_uninstall: true, shortcuts: 0, can_pause: false });
        assert!(v.contains(&MenuItem::Uninstall) && !v.contains(&MenuItem::UninstallUpdates));
    }

    #[test]
    fn popup_prefers_above_then_below_then_roomier() {
        // Room above.
        assert_eq!(place(500.0, 556.0, 40.0, 800.0, 8.0, 200.0), Placement { above: true, max_h: 452.0 });
        // Row near the top: goes below.
        assert_eq!(place(60.0, 116.0, 40.0, 800.0, 8.0, 200.0), Placement { above: false, max_h: 676.0 });
        // Fits nowhere: roomier side, clamped to it.
        let p = place(300.0, 356.0, 40.0, 700.0, 8.0, 1000.0);
        assert_eq!(p, Placement { above: false, max_h: 336.0 });
        // Never negative when the row is under the status bar.
        assert_eq!(place(10.0, 66.0, 40.0, 100.0, 8.0, 500.0), Placement { above: false, max_h: 26.0 });
        // Height: natural when it fits, capped by the side, floored at min_h.
        let p = Placement { above: true, max_h: 300.0 };
        assert_eq!(p.height(200.0, 150.0), 200.0);
        assert_eq!(p.height(500.0, 150.0), 300.0);
        assert_eq!(Placement { above: false, max_h: 26.0 }.height(500.0, 150.0), 150.0);
    }

    const CFG: &str = "# my launcher\ntheme = \"nord\"\n\n[search]\nt9 = true  # keypad\nhidden = []           # never shown\nmax_results = 9\n\n[search.aliases]\n\"a.b\" = [\"x\"]\n";

    #[test]
    fn hide_rewrites_only_the_hidden_line() {
        let out = add_hidden(CFG, "org.foo/Main").unwrap().unwrap();
        assert_eq!(out, CFG.replace("hidden = []           # never shown", "hidden = [\"org.foo/Main\"]  # never shown"));
        let c: Config = toml::from_str(&out).unwrap();
        assert!(c.search.is_hidden(&"org.foo/Main".into()));
        assert_eq!(c.search.max_results, 9);
        // Second add appends; same entry again is a no-op.
        let out2 = add_hidden(&out, "com.bar").unwrap().unwrap();
        assert!(out2.contains("hidden = [\"org.foo/Main\", \"com.bar\"]  # never shown"));
        assert_eq!(add_hidden(&out2, "com.bar").unwrap(), None);
    }

    #[test]
    fn hide_multiline_array() {
        let t = "[search]\nhidden = [\n  \"a\", # first\n  \"b]#\",\n]\nt9 = false\n";
        let out = add_hidden(t, "c").unwrap().unwrap();
        assert_eq!(out, "[search]\nhidden = [\"a\", \"b]#\", \"c\"]\nt9 = false\n");
    }

    #[test]
    fn hide_inserts_key_or_table() {
        let out = add_hidden("[search]\nt9 = true\n[search.tags]\n", "x").unwrap().unwrap();
        assert_eq!(out, "[search]\nhidden = [\"x\"]\nt9 = true\n[search.tags]\n");
        let out = add_hidden("theme = \"nord\"", "x").unwrap().unwrap();
        assert_eq!(out, "theme = \"nord\"\n\n[search]\nhidden = [\"x\"]\n");
        let out = add_hidden("", "x").unwrap().unwrap();
        assert!(toml::from_str::<Config>(&out).unwrap().search.is_hidden(&"x".into()));
    }

    #[test]
    fn hide_refuses_what_it_cannot_place() {
        assert!(matches!(add_hidden("theme = [", "x"), Err(HideError::Parse(_))));
        // Inline table: appending a [search] table would duplicate it.
        assert_eq!(add_hidden("search = { t9 = true }\n", "x"), Err(HideError::Unsafe));
    }

    #[test]
    fn default_template_round_trips() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.search.default_keyboard, crate::KeyboardMode::Text);
        let c: Config = toml::from_str("[search]\ndefault_keyboard = \"t9\"").unwrap();
        assert_eq!(c.search.default_keyboard, crate::KeyboardMode::T9);
    }
}
