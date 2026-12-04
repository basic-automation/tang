//! App drawer: alphabetical order, name / T9 filter, section letters and
//! the A–Z rail. Pure, so it tests on the desktop.

use crate::search::{is_t9_query, t9_digit};
use crate::App;

/// Section key of a label: its first letter A–Z, `#` for anything else.
pub fn section(label: &str) -> char {
    match label.trim_start().chars().next().map(|c| c.to_ascii_uppercase()) {
        Some(c) if c.is_ascii_alphabetic() => c,
        _ => '#',
    }
}

fn sort_key(label: &str) -> (u8, String) {
    // '#' sorts after Z, like Pixel Launcher.
    let s = section(label);
    (if s == '#' { 1 } else { 0 }, label.to_lowercase())
}

/// Does `label` match the drawer filter? Case-insensitive substring of the
/// name; an all-digit query (2–9) with `t9` also matches a word prefix typed
/// on the keypad ("744" → "Signal", "62" → "Organic Maps").
pub fn matches(label: &str, query: &str, t9: bool) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let lower = label.to_lowercase();
    if lower.contains(&q.to_lowercase()) {
        return true;
    }
    if t9 && is_t9_query(q) {
        return lower.split(|c: char| !c.is_alphanumeric()).any(|w| {
            let digits: String = w.chars().map(t9_digit).collect();
            digits.starts_with(q)
        });
    }
    false
}

/// Indices into `apps` for the drawer, alphabetical, filtered by `query`.
/// `hidden` apps never show.
pub fn entries(apps: &[App], query: &str, t9: bool, hidden: impl Fn(&App) -> bool) -> Vec<usize> {
    let mut v: Vec<usize> = (0..apps.len()).filter(|&i| !hidden(&apps[i]) && matches(&apps[i].label, query, t9)).collect();
    v.sort_by_cached_key(|&i| sort_key(&apps[i].label));
    v
}

/// Section letters present, in order, with the index (into `entries`) of
/// each section's first app. Drives the in-grid letters and the rail.
pub fn sections(apps: &[App], entries: &[usize]) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::new();
    for (k, &i) in entries.iter().enumerate() {
        let s = section(&apps[i].label);
        if out.last().is_none_or(|(c, _)| *c != s) {
            out.push((s, k));
        }
    }
    out
}

/// Rail letters: A–Z then `#`. Letters with no apps are drawn dim and
/// scrub to the next present section.
pub const RAIL: [char; 27] = [
    'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X',
    'Y', 'Z', '#',
];

/// Rail letter under `y` (0 at the rail's top, `h` its height).
pub fn rail_letter(y: f32, h: f32) -> char {
    let n = RAIL.len() as f32;
    let k = ((y / h) * n).floor().clamp(0.0, n - 1.0) as usize;
    RAIL[k]
}

/// Distance (dp) a pan on the rail moves before it is judged scrub vs
/// the drawer's close swipe.
pub const RAIL_DECIDE: f32 = 16.0;
/// Speed (dp/s) above which a mostly-downward start on the rail is a swipe.
pub const RAIL_SWIPE_SPEED: f32 = 800.0;

/// Whether a pan that started on the rail, having moved (`dx`, `dy`) dp in
/// `secs`, is the drawer's close swipe rather than a scrub: mostly downward
/// (|dy| ≥ 2 |dx|) and faster than [`RAIL_SWIPE_SPEED`]. Slow drags, upward
/// drags and taps keep scrubbing.
pub fn rail_is_close_swipe(dx: f32, dy: f32, secs: f32) -> bool {
    dy > 0.0 && dy >= 2.0 * dx.abs() && dy / secs.max(1e-3) >= RAIL_SWIPE_SPEED
}

/// Entry index to scroll to for rail letter `c`: that section, else the next
/// present one, else the last.
pub fn scroll_target(sections: &[(char, usize)], c: char) -> Option<usize> {
    let rank = |c: char| RAIL.iter().position(|r| *r == c).unwrap_or(RAIL.len());
    sections
        .iter()
        .find(|(s, _)| rank(*s) >= rank(c))
        .or(sections.last())
        .map(|(_, k)| *k)
}

#[cfg(test)]
mod tests {
    #[test]
    fn rail_close_swipe_vs_scrub() {
        use super::rail_is_close_swipe as f;
        assert!(f(0.0, 16.0, 0.010)); // fast flick down
        assert!(f(6.0, 16.0, 0.016)); // slightly diagonal, fast
        assert!(!f(0.0, 16.0, 0.080)); // slow scrub down (200 dp/s)
        assert!(!f(0.0, -16.0, 0.005)); // fast up: scrub
        assert!(!f(12.0, 16.0, 0.005)); // too sideways
        assert!(f(0.0, 16.0, 0.0)); // same-frame step counts as fast
    }

    use super::*;

    fn apps(labels: &[&str]) -> Vec<App> {
        labels.iter().enumerate().map(|(i, l)| App::new(format!("p{i}/A").as_str(), *l)).collect()
    }

    #[test]
    fn alphabetical_with_hash_last() {
        let a = apps(&["signal", "1Password", "Amazon", "Bitwarden", "Ébène"]);
        let e = entries(&a, "", true, |_| false);
        let labels: Vec<&str> = e.iter().map(|&i| a[i].label.as_str()).collect();
        assert_eq!(labels, ["Amazon", "Bitwarden", "signal", "1Password", "Ébène"]);
    }

    /// Host micro-benchmark for the drawer's per-frame cost before the app
    /// memoized it (docs/perf/jank-notes.md D1). Run with
    /// `cargo test -p tang-core --release drawer::tests::bench_entries -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_entries() {
        let labels: Vec<String> = (0..300).map(|i| format!("App Number {:03} Ünïcode", (i * 7919) % 300)).collect();
        let a = apps(&labels.iter().map(String::as_str).collect::<Vec<_>>());
        let n = 2000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(entries(&a, "", true, |_| false));
        }
        let per = t.elapsed() / n;
        println!("entries(300 apps): {per:?} per call (one drawer frame before the memo)");
    }

    #[test]
    fn filter_by_name_and_t9() {
        assert!(matches("Organic Maps", "map", true));
        assert!(matches("Signal", "744", true));
        assert!(matches("Organic Maps", "62", true));
        assert!(!matches("Signal", "744", false));
        assert!(!matches("Signal", "xyz", true));
    }

    #[test]
    fn hidden_apps_never_show() {
        let a = apps(&["A", "B"]);
        assert_eq!(entries(&a, "", false, |x| x.label == "A"), vec![1]);
    }

    #[test]
    fn sections_and_rail() {
        let a = apps(&["Amazon", "Apple", "Clock", "2048"]);
        let e = entries(&a, "", false, |_| false);
        let s = sections(&a, &e);
        assert_eq!(s, vec![('A', 0), ('C', 2), ('#', 3)]);
        assert_eq!(scroll_target(&s, 'B'), Some(2));
        assert_eq!(scroll_target(&s, 'Z'), Some(3));
        assert_eq!(rail_letter(0.0, 270.0), 'A');
        assert_eq!(rail_letter(269.0, 270.0), '#');
        assert_eq!(rail_letter(-5.0, 270.0), 'A');
    }
}
