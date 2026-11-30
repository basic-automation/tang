//! Phase 5 command palette: `>` (ABC) or a leading `#` (T9 pad) in the home
//! pill. Turns the typed text into palette rows; the first row is highlighted
//! and Enter runs its [`Action`]. The drawer pill never calls this.

use crate::layout::{MIN_COLUMNS, MIN_DOCK_ICONS};
use crate::settings::catalog;
use crate::{SearchConfig, t9_digit};

/// What a palette row does when run.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Complete the pill to `>‹name› ` (row for a bare command).
    Complete(String),
    Theme(String),
    ThemeNext,
    /// Index into the settings catalog.
    Settings(usize),
    /// Tang's own settings screen: a section, or prefilled with a search.
    Tang { section: Option<crate::tang_settings::Section>, query: String },
    /// Workspace index into `Layout::workspaces`.
    Ws(usize),
    Dock(u32),
    Cols(u32),
    /// "Search for it instead": leave command mode with this text.
    Search(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub desc: String,
    /// Theme bundle whose swatches the row shows.
    pub swatches: Option<String>,
    /// `None` = informational ("No command").
    pub action: Option<Action>,
}

struct Spec {
    name: &'static str,
    usage: &'static str,
    desc: &'static str,
}

const COMMANDS: &[Spec] = &[
    Spec { name: "theme", usage: ">theme ‹name›", desc: "Switch theme bundle (next = cycle background)" },
    Spec { name: "settings", usage: ">settings ‹page›", desc: "Open a Tang or system Settings page" },
    Spec { name: "ws", usage: ">ws ‹n | name›", desc: "Switch workspace" },
    Spec { name: "dock", usage: ">dock ‹n›", desc: "Dock icons per row" },
    Spec { name: "cols", usage: ">cols ‹n›", desc: "Home grid columns" },
];

/// What the palette can see of the launcher.
pub struct Ctx<'a> {
    /// Bundle ids in picker order.
    pub themes: &'a [String],
    /// `(index into Layout::workspaces, name)` in bar order.
    pub workspaces: &'a [(usize, String)],
    /// Upper bound for `>cols` (Fit for the screen).
    pub max_cols: u32,
    /// Upper bound for `>dock`.
    pub max_dock: u32,
    pub search: &'a SearchConfig,
}

/// The command text if `input` is a palette query: `>…` from the ABC
/// keyboard, or `#…` from the T9 pad (rest of the text in digits).
pub fn command_text(input: &str, t9: bool) -> Option<&str> {
    let lead = if t9 { '#' } else { '>' };
    input.strip_prefix(lead)
}

/// T9 digits of a word (letters only).
fn digits(word: &str) -> String {
    word.chars().map(t9_digit).collect()
}

fn name_matches(name: &str, typed: &str, t9: bool) -> bool {
    if t9 { digits(name).starts_with(typed) } else { name.starts_with(&typed.to_lowercase()) }
}

/// Rows for the palette given the text after `>` / `#`.
pub fn rows(text: &str, t9: bool, ctx: &Ctx) -> Vec<Row> {
    let text = text.trim_start();
    let (head, arg) = match text.split_once(char::is_whitespace) {
        Some((h, a)) => (h, Some(a.trim())),
        None => (text, None),
    };
    let exact = COMMANDS.iter().find(|c| if t9 { digits(c.name) == head } else { c.name == head.to_lowercase() });
    match (exact, arg) {
        (Some(c), Some(a)) => args(c.name, a, ctx),
        _ => {
            let hits: Vec<Row> = COMMANDS
                .iter()
                .filter(|c| name_matches(c.name, head, t9))
                .map(|c| Row { title: c.usage.into(), desc: c.desc.into(), swatches: None, action: Some(Action::Complete(c.name.into())) })
                .collect();
            if hits.is_empty() { unknown(text) } else { hits }
        }
    }
}

fn unknown(text: &str) -> Vec<Row> {
    vec![
        Row { title: "No command".into(), desc: format!("\u{201c}{text}\u{201d}"), swatches: None, action: None },
        Row { title: "Search for it instead".into(), desc: String::new(), swatches: None, action: Some(Action::Search(text.into())) },
    ]
}

fn number(a: &str, lo: u32, hi: u32, what: &str, f: fn(u32) -> Action) -> Vec<Row> {
    match a.parse::<u32>() {
        Ok(n) if (lo..=hi).contains(&n) => vec![Row { title: format!("{what} {n}"), desc: String::new(), swatches: None, action: Some(f(n)) }],
        _ => vec![Row { title: format!("{what}: {lo}\u{2013}{hi}"), desc: "Out of range".into(), swatches: None, action: None }],
    }
}

fn args(cmd: &str, a: &str, ctx: &Ctx) -> Vec<Row> {
    let lower = a.to_lowercase();
    match cmd {
        "theme" => {
            let mut out = vec![];
            if "next".starts_with(&lower) {
                out.push(Row { title: "next".into(), desc: "Next background of this bundle".into(), swatches: None, action: Some(Action::ThemeNext) });
            }
            out.extend(ctx.themes.iter().filter(|t| t.contains(&lower)).map(|t| Row {
                title: t.clone(),
                desc: "Theme bundle".into(),
                swatches: Some(t.clone()),
                action: Some(Action::Theme(t.clone())),
            }));
            if out.is_empty() { unknown(&format!("theme {a}")) } else { out }
        }
        "settings" => {
            use crate::tang_settings as ts;
            // Tang first: a section by name (`>settings dock`), then its rows,
            // then system Settings pages from the catalog.
            let mut out: Vec<Row> = vec![];
            if let Some(sec) = ts::Section::from_slug(a) {
                out.push(Row { title: format!("Tang \u{203a} {}", sec.header()), desc: "Tang settings".into(), swatches: None, action: Some(Action::Tang { section: Some(sec), query: String::new() }) });
            }
            for r in ts::search(a).unwrap_or_default().into_iter().take(3) {
                out.push(Row { title: r.title.into(), desc: format!("Tang \u{203a} {}", r.section.header()), swatches: None, action: Some(Action::Tang { section: None, query: r.title.into() }) });
            }
            out.extend(catalog().search(a, ctx.search).into_iter().take(8).map(|h| {
                let e = &catalog().entries[h.index];
                Row { title: e.title.clone(), desc: "Settings".into(), swatches: None, action: Some(Action::Settings(h.index)) }
            }));
            if out.is_empty() { unknown(&format!("settings {a}")) } else { out }
        }
        "ws" => {
            let by_pos = a.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|k| ctx.workspaces.get(k));
            let rows: Vec<Row> = match by_pos {
                Some(w) => vec![w.clone()],
                None => ctx.workspaces.iter().filter(|(_, n)| n.to_lowercase().starts_with(&lower)).cloned().collect(),
            }
            .into_iter()
            .map(|(i, n)| Row { title: n, desc: "Workspace".into(), swatches: None, action: Some(Action::Ws(i)) })
            .collect();
            if rows.is_empty() { unknown(&format!("ws {a}")) } else { rows }
        }
        "dock" => number(a, MIN_DOCK_ICONS, ctx.max_dock, "Dock icons", Action::Dock),
        "cols" => number(a, MIN_COLUMNS, ctx.max_cols, "Columns", Action::Cols),
        _ => unknown(cmd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with<R>(f: impl FnOnce(&Ctx) -> R) -> R {
        let themes = vec!["wallpaper".to_string(), "retro-stripe".into(), "outrun".into(), "tokyo-night".into()];
        let ws = vec![(0, "Home".to_string()), (2, "Work".into()), (1, "Play".into())];
        let search = SearchConfig::default();
        f(&Ctx { themes: &themes, workspaces: &ws, max_cols: 12, max_dock: 7, search: &search })
    }

    #[test]
    fn prefix_switches_mode() {
        assert_eq!(command_text(">theme", false), Some("theme"));
        assert_eq!(command_text("theme", false), None);
        assert_eq!(command_text("#84", true), Some("84"));
        assert_eq!(command_text(">x", true), None);
    }

    #[test]
    fn bare_prompt_lists_all_commands() {
        let r = with(|c| rows("", false, c));
        assert_eq!(r.len(), COMMANDS.len());
        assert!(r.iter().all(|r| !r.desc.is_empty()));
    }

    #[test]
    fn theme_argument_filters_live() {
        let r = with(|c| rows("theme to", false, c));
        assert_eq!(r[0].action, Some(Action::Theme("tokyo-night".into())));
        assert_eq!(r[0].swatches.as_deref(), Some("tokyo-night"));
        let r = with(|c| rows("theme ne", false, c));
        assert_eq!(r[0].action, Some(Action::ThemeNext));
    }

    #[test]
    fn ws_by_number_and_name() {
        assert_eq!(with(|c| rows("ws 2", false, c))[0].action, Some(Action::Ws(2)));
        assert_eq!(with(|c| rows("ws pl", false, c))[0].action, Some(Action::Ws(1)));
    }

    #[test]
    fn numbers_are_range_checked() {
        assert_eq!(with(|c| rows("cols 6", false, c))[0].action, Some(Action::Cols(6)));
        assert_eq!(with(|c| rows("cols 2", false, c))[0].action, None);
        assert_eq!(with(|c| rows("dock 3", false, c))[0].action, Some(Action::Dock(3)));
    }

    #[test]
    fn unknown_offers_search() {
        let r = with(|c| rows("zap", false, c));
        assert_eq!(r[0].title, "No command");
        assert_eq!(r[1].action, Some(Action::Search("zap".into())));
    }

    #[test]
    fn t9_matches_command_names() {
        // 8 = t: "theme" only.
        let r = with(|c| rows("8", true, c));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].action, Some(Action::Complete("theme".into())));
    }

    #[test]
    fn settings_reuse_catalog() {
        let r = with(|c| rows("settings wifi", false, c));
        assert!(matches!(r[0].action, Some(Action::Settings(_))), "{r:?}");
    }

    #[test]
    fn settings_tang_sections_first() {
        use crate::tang_settings::Section;
        let r = with(|c| rows("settings dock", false, c));
        assert_eq!(r[0].action, Some(Action::Tang { section: Some(Section::Dock), query: String::new() }), "{r:?}");
        let r = with(|c| rows("settings haptics", false, c));
        assert_eq!(r[0].action, Some(Action::Tang { section: None, query: "Haptics".into() }), "{r:?}");
        // Feed has its own per-page settings: not a Tang section here.
        let r = with(|c| rows("settings feed", false, c));
        assert!(!r.iter().any(|x| matches!(x.action, Some(Action::Tang { section: Some(_), .. }))), "{r:?}");
    }
}
