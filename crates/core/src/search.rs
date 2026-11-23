//! Fuzzy app search, ranked by match quality plus frecency.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config as MatcherConfig, Matcher, Utf32Str};

use crate::{App, Usage};

/// A ranked result: index into the input slice, plus matched char positions
/// in the label for highlighting.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub index: usize,
    pub score: f64,
    pub indices: Vec<u32>,
}

/// How many fuzzy-score points one unit of frecency is worth.
const USAGE_WEIGHT: f64 = 12.0;
/// Bonus when the query is a prefix of the label (or of any word in it).
const PREFIX_BONUS: f64 = 40.0;

/// Phone-keypad digit for a char (`a`→2 … `z`→9); other chars pass through.
pub fn t9_digit(c: char) -> char {
    match c.to_ascii_lowercase() {
        'a'..='c' => '2', 'd'..='f' => '3', 'g'..='i' => '4', 'j'..='l' => '5',
        'm'..='o' => '6', 'p'..='s' => '7', 't'..='v' => '8', 'w'..='z' => '9',
        other => other,
    }
}

/// A query of only keypad digits 2–9 is treated as T9 ("744" → "Signal").
pub fn is_t9_query(q: &str) -> bool {
    !q.is_empty() && q.chars().all(|c| ('2'..='9').contains(&c))
}

/// Rank `apps` for `query`.
/// Empty query → all apps, most-used first, then alphabetical.
/// All-digit query (2–9) → T9: labels are mapped to keypad digits and matched
/// with the same fuzzy scorer, so highlight indices still line up 1:1.
pub fn search(apps: &[App], query: &str, usage: &Usage, now: u64) -> Vec<Hit> {
    let query = query.trim();
    let t9 = is_t9_query(query);
    let mut hits: Vec<Hit> = if query.is_empty() {
        apps.iter()
            .enumerate()
            .map(|(index, a)| Hit { index, score: usage.score(&a.id, now), indices: vec![] })
            .collect()
    } else {
        let mut matcher = Matcher::new(MatcherConfig::DEFAULT);
        let pattern = Pattern::new(query, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
        let q = query.to_lowercase();
        let mut buf = Vec::new();
        apps.iter()
            .enumerate()
            .filter_map(|(index, a)| {
                let mut indices = Vec::new();
                let label = if t9 { a.label.chars().map(t9_digit).collect() } else { a.label.to_lowercase() };
                let fuzzy = pattern.indices(Utf32Str::new(&label, &mut buf), &mut matcher, &mut indices)?;
                indices.sort_unstable();
                indices.dedup();
                let prefix = label.starts_with(&q) || label.split_whitespace().any(|w| w.starts_with(&q));
                let score = fuzzy as f64
                    + if prefix { PREFIX_BONUS } else { 0.0 }
                    + USAGE_WEIGHT * (1.0 + usage.score(&a.id, now)).ln();
                Some(Hit { index, score, indices })
            })
            .collect()
    };
    hits.sort_by(|x, y| {
        y.score
            .total_cmp(&x.score)
            .then_with(|| apps[x.index].label.to_lowercase().cmp(&apps[y.index].label.to_lowercase()))
    });
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<App> {
        ["Signal", "Settings", "Vanadium", "Camera", "Calendar", "Clock", "Molly", "Messages"]
            .iter()
            .map(|l| App::new(format!("pkg.{}/Main", l.to_lowercase()).as_str(), *l))
            .collect()
    }

    fn labels(apps: &[App], hits: &[Hit]) -> Vec<String> {
        hits.iter().map(|h| apps[h.index].label.clone()).collect()
    }

    #[test]
    fn empty_query_is_alphabetical_without_usage() {
        let a = apps();
        let got = labels(&a, &search(&a, "", &Usage::default(), 0));
        let mut want: Vec<String> = a.iter().map(|x| x.label.clone()).collect();
        want.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn empty_query_puts_used_apps_first() {
        let a = apps();
        let mut u = Usage::default();
        u.record(&a[6].id, 0); // Molly
        let got = labels(&a, &search(&a, "", &u, 0));
        assert_eq!(got[0], "Molly");
    }

    #[test]
    fn fuzzy_filters_and_prefers_prefix() {
        let a = apps();
        let got = labels(&a, &search(&a, "cal", &Usage::default(), 0));
        assert_eq!(got.first().map(String::as_str), Some("Calendar"));
        assert!(!got.contains(&"Signal".to_string()));
    }

    #[test]
    fn case_insensitive_and_returns_highlight_indices() {
        let a = apps();
        let hits = search(&a, "SIG", &Usage::default(), 0);
        assert_eq!(a[hits[0].index].label, "Signal");
        assert_eq!(hits[0].indices, vec![0, 1, 2]);
    }

    #[test]
    fn usage_breaks_ties_between_similar_matches() {
        let a = apps();
        let mut u = Usage::default();
        for _ in 0..10 {
            u.record(&a[1].id, 0); // Settings
        }
        let got = labels(&a, &search(&a, "s", &u, 0));
        assert_eq!(got[0], "Settings");
    }

    #[test]
    fn t9_digit_map() {
        assert_eq!("Signal".chars().map(t9_digit).collect::<String>(), "744625");
        assert!(is_t9_query("744"));
        assert!(!is_t9_query("7a"));
        assert!(!is_t9_query("1"));
    }

    #[test]
    fn t9_query_finds_by_keypad() {
        let a = apps();
        // 744 = s/p/q/r · g/h/i · g/h/i → "Sig…"
        let hits = search(&a, "744", &Usage::default(), 0);
        assert_eq!(a[hits[0].index].label, "Signal");
        assert_eq!(hits[0].indices, vec![0, 1, 2]);
        // 2255 = Cal… beats other 2-words by prefix
        assert_eq!(a[search(&a, "225", &Usage::default(), 0)[0].index].label, "Calendar");
    }

    #[test]
    fn no_match_returns_empty() {
        let a = apps();
        assert!(search(&a, "zzzz", &Usage::default(), 0).is_empty());
    }
}
