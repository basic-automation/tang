//! Fuzzy app search, ranked by match quality plus frecency.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config as MatcherConfig, Matcher, Utf32Str};

use crate::{App, Keyword, SearchConfig, Usage};
#[cfg(test)]
use crate::Source;

/// A ranked result.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Index into the input slice.
    pub index: usize,
    pub score: f64,
    /// Matched char positions in the label (empty if matched via keyword).
    pub indices: Vec<u32>,
    /// The keyword that matched, when it wasn't the label — for "· browser".
    pub reason: Option<Keyword>,
}

/// How many fuzzy-score points one unit of frecency is worth.
const USAGE_WEIGHT: f64 = 12.0;
/// Bonus when the query is a prefix of the text (or of any word in it).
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

fn has_word_prefix(text: &str, q: &str) -> bool {
    text.starts_with(q) || text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q))
}

/// Rank `apps` for `query`.
///
/// - Empty query → all non-hidden apps, most-used first, then alphabetical.
/// - Each app scores the best of its label match (weight 1.0) and every
///   keyword match × that keyword's source weight ([`SearchConfig::weight`]).
/// - All-digit query (2–9, if `cfg.t9`) → T9: texts are mapped to keypad digits
///   and matched with the same scorer, so highlight indices line up 1:1.
pub fn search(apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig) -> Vec<Hit> {
    let query = query.trim();
    let t9 = cfg.t9 && is_t9_query(query);
    let visible = apps.iter().enumerate().filter(|(_, a)| !cfg.is_hidden(&a.id));
    let mut hits: Vec<Hit> = if query.is_empty() {
        visible.map(|(index, a)| Hit { index, score: usage.score(&a.id, now), indices: vec![], reason: None }).collect()
    } else {
        let mut matcher = Matcher::new(MatcherConfig::DEFAULT);
        let pattern = Pattern::new(query, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
        let q = query.to_lowercase();
        let mut buf = Vec::new();
        let prep = |text: &str| -> String { if t9 { text.chars().map(t9_digit).collect() } else { text.to_lowercase() } };
        visible
            .filter_map(|(index, a)| {
                // Label: weight 1.0, with highlight indices.
                let label = prep(&a.label);
                let mut indices = Vec::new();
                let label_score = pattern
                    .indices(Utf32Str::new(&label, &mut buf), &mut matcher, &mut indices)
                    .map(|s| s as f64 + if has_word_prefix(&label, &q) { PREFIX_BONUS } else { 0.0 });

                // Keywords: best weighted match.
                let mut best_kw: Option<(f64, &Keyword)> = None;
                for k in &a.keywords {
                    let w = cfg.weight(k.source);
                    if w == 0.0 {
                        continue;
                    }
                    let text = prep(&k.text);
                    let raw = if k.source.word_prefix_only() {
                        has_word_prefix(&text, &q).then_some(q.len() as f64 * 16.0)
                    } else {
                        pattern.score(Utf32Str::new(&text, &mut buf), &mut matcher).map(|s| s as f64)
                    };
                    if let Some(raw) = raw {
                        let s = w * (raw + if has_word_prefix(&text, &q) { PREFIX_BONUS } else { 0.0 });
                        if best_kw.is_none_or(|(b, _)| s > b) {
                            best_kw = Some((s, k));
                        }
                    }
                }

                let usage_boost = USAGE_WEIGHT * (1.0 + usage.score(&a.id, now)).ln();
                match (label_score, best_kw) {
                    (Some(l), Some((k, _))) if l >= k => Some(Hit { index, score: l + usage_boost, indices: dedup(indices), reason: None }),
                    (Some(l), None) => Some(Hit { index, score: l + usage_boost, indices: dedup(indices), reason: None }),
                    (_, Some((k, kw))) => Some(Hit { index, score: k + usage_boost, indices: vec![], reason: Some(kw.clone()) }),
                    (None, None) => None,
                }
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

fn dedup(mut v: Vec<u32>) -> Vec<u32> {
    v.sort_unstable();
    v.dedup();
    v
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
        let got = labels(&a, &search(&a, "", &Usage::default(), 0, &SearchConfig::default()));
        let mut want: Vec<String> = a.iter().map(|x| x.label.clone()).collect();
        want.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn empty_query_puts_used_apps_first() {
        let a = apps();
        let mut u = Usage::default();
        u.record(&a[6].id, 0); // Molly
        let got = labels(&a, &search(&a, "", &u, 0, &SearchConfig::default()));
        assert_eq!(got[0], "Molly");
    }

    #[test]
    fn fuzzy_filters_and_prefers_prefix() {
        let a = apps();
        let got = labels(&a, &search(&a, "cal", &Usage::default(), 0, &SearchConfig::default()));
        assert_eq!(got.first().map(String::as_str), Some("Calendar"));
        assert!(!got.contains(&"Signal".to_string()));
    }

    #[test]
    fn case_insensitive_and_returns_highlight_indices() {
        let a = apps();
        let hits = search(&a, "SIG", &Usage::default(), 0, &SearchConfig::default());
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
        let got = labels(&a, &search(&a, "s", &u, 0, &SearchConfig::default()));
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
        let hits = search(&a, "744", &Usage::default(), 0, &SearchConfig::default());
        assert_eq!(a[hits[0].index].label, "Signal");
        assert_eq!(hits[0].indices, vec![0, 1, 2]);
        // 2255 = Cal… beats other 2-words by prefix
        assert_eq!(a[search(&a, "225", &Usage::default(), 0, &SearchConfig::default())[0].index].label, "Calendar");
    }

    #[test]
    fn keyword_search_finds_all_browsers_but_label_wins() {
        use crate::Role;
        let mut a = apps();
        let b = Role::Browser.default_keywords();
        a.push(App::new("org.mozilla.firefox/Main", "Firefox").with(Source::Role, b));
        a.push(App::new("com.android.chrome/Main", "Chrome").with(Source::Role, b));
        a.push(App::new("org.example.foo/Main", "Browser"));
        a[2] = App::new("app.vanadium.foo/Main", "Vanadium").with(Source::Role, b);
        let got = labels(&a, &search(&a, "browser", &Usage::default(), 0, &SearchConfig::default()));
        assert_eq!(got[0], "Browser", "exact label beats keyword hits");
        for want in ["Firefox", "Chrome", "Vanadium"] {
            assert!(got.contains(&want.to_string()), "{want} missing from {got:?}");
        }
        assert!(!got.contains(&"Clock".to_string()));
        let hits = search(&a, "browser", &Usage::default(), 0, &SearchConfig::default());
        let ff = hits.iter().find(|h| a[h.index].label == "Firefox").unwrap();
        assert_eq!(ff.reason.as_ref().map(|k| (k.source, k.text.as_str())), Some((Source::Role, "browser")));
    }

    fn cfg(f: impl FnOnce(&mut SearchConfig)) -> SearchConfig {
        let mut c = SearchConfig::default();
        f(&mut c);
        c
    }

    #[test]
    fn zero_weight_disables_a_source() {
        let a = vec![App::new("org.mozilla.firefox/Main", "Fennec")];
        let off = cfg(|c| { c.weights.insert(Source::Package, 0.0); });
        assert!(search(&a, "mozilla", &Usage::default(), 0, &off).is_empty());
    }

    #[test]
    fn weights_reorder_results() {
        let a = vec![
            App::new("x.one/Main", "One").with(Source::Tag, ["work"]),
            App::new("x.two/Main", "Two").with(Source::Category, ["work"]),
        ];
        let d = labels(&a, &search(&a, "work", &Usage::default(), 0, &SearchConfig::default()));
        assert_eq!(d[0], "One");
        let flipped = cfg(|c| { c.weights.insert(Source::Category, 1.0); c.weights.insert(Source::Tag, 0.1); });
        assert_eq!(labels(&a, &search(&a, "work", &Usage::default(), 0, &flipped))[0], "Two");
    }

    #[test]
    fn description_matches_word_prefix_not_fuzzy() {
        let a = vec![App::new("x.y/Main", "Thing").with(Source::Description, ["privacy focused camera app"])];
        assert_eq!(search(&a, "cam", &Usage::default(), 0, &SearchConfig::default()).len(), 1);
        // c…a…m scattered across words must not match a description
        assert!(search(&a, "pcm", &Usage::default(), 0, &SearchConfig::default()).is_empty());
    }

    #[test]
    fn hidden_apps_never_show() {
        let a = apps();
        let c = cfg(|c| c.hidden.push("pkg.signal".into()));
        assert!(!labels(&a, &search(&a, "sig", &Usage::default(), 0, &c)).contains(&"Signal".to_string()));
        assert!(!labels(&a, &search(&a, "", &Usage::default(), 0, &c)).contains(&"Signal".to_string()));
    }

    #[test]
    fn t9_can_be_disabled() {
        let a = apps();
        let c = cfg(|c| c.t9 = false);
        assert!(search(&a, "744", &Usage::default(), 0, &c).is_empty());
    }

    #[test]
    fn t9_matches_keywords_too() {
        let a = vec![App::new("x.ff/Main", "Firefox").with(Source::Role, ["browser"])];
        // browser = 2769737
        assert_eq!(search(&a, "2769737", &Usage::default(), 0, &SearchConfig::default()).len(), 1);
    }

    #[test]
    fn package_token_is_searchable() {
        let a = vec![App::new("org.mozilla.firefox/Main", "Fennec")];
        assert_eq!(search(&a, "mozilla", &Usage::default(), 0, &SearchConfig::default()).len(), 1);
    }

    #[test]
    fn no_match_returns_empty() {
        let a = apps();
        assert!(search(&a, "zzzz", &Usage::default(), 0, &SearchConfig::default()).is_empty());
    }
}
