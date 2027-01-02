//! Fuzzy app search, ranked by match quality plus frecency.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config as MatcherConfig, Matcher, Utf32Str};

use crate::{App, Keyword, SearchConfig, Source, Usage};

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

/// Minimum query length (non-space chars) for keyword matching: one letter
/// would match a word prefix in nearly every app's keywords and bury labels.
pub const MIN_KEYWORD_QUERY: usize = 2;
/// Generic-term damping only kicks in with at least this many apps.
const GENERIC_MIN_APPS: usize = 10;
/// Base score of a label match; keyword hits top out well below it, so a good
/// label hit always outranks a keyword hit.
const LABEL_BASE: f64 = 200.0;

/// Word starts in `chars`: after a non-alphanumeric char, at a lower→upper
/// camelCase step, or at a letter↔digit step.
fn word_starts(chars: &[char]) -> Vec<bool> {
    (0..chars.len())
        .map(|i| {
            let c = chars[i];
            if !c.is_alphanumeric() {
                return false;
            }
            if i == 0 {
                return true;
            }
            let p = chars[i - 1];
            !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() != c.is_alphabetic())
        })
        .collect()
}

/// Match `q` against `text` as a sequence of chunks, each a prefix of a word,
/// words in order ("gfi" → "Google Fi", "cal" → "Calendar", "vs" → "Visual
/// Studio"). `word_idx`: where the words start; `text`: the comparable chars
/// (lowercased or T9 digits). Returns (indices, chunks, first word).
fn chunk_match(word_idx: &[usize], text: &[char], q: &[char]) -> Option<(Vec<u32>, usize, usize)> {
    fn go(text: &[char], words: &[usize], q: &[char], qi: usize, wi: usize, out: &mut Vec<u32>, chunks: &mut usize) -> bool {
        if qi == q.len() {
            return true;
        }
        for w in wi..words.len() {
            let s = words[w];
            // Longest run first: contiguous matches beat acronyms.
            let mut k = 0;
            while qi + k < q.len() && s + k < text.len() && text[s + k] == q[qi + k] && text[s + k].is_alphanumeric() {
                k += 1;
            }
            while k > 0 {
                let len = out.len();
                out.extend((s..s + k).map(|i| i as u32));
                *chunks += 1;
                if go(text, words, q, qi + k, w + 1, out, chunks) {
                    return true;
                }
                *chunks -= 1;
                out.truncate(len);
                k -= 1;
            }
        }
        false
    }
    let q: Vec<char> = q.iter().copied().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    let mut chunks = 0;
    go(text, word_idx, &q, 0, 0, &mut out, &mut chunks).then(|| {
        let first = word_idx.iter().position(|&s| s as u32 == out[0]).unwrap_or(0);
        (out, chunks, first)
    })
}

/// Comparable form of a char: simple case fold, then accent strip
/// (`É` → `e`). Always exactly one char, so indices stay 1:1 with the label.
pub fn fold(c: char) -> char {
    nucleo_matcher::chars::normalize(nucleo_matcher::chars::to_lower_case(c))
}

/// What [`search_in`] needs of one app, worked out once.
struct Entry {
    visible: bool,
    /// The label, folded ([`fold`]), 1:1 with its chars.
    text: Vec<char>,
    /// The label is plain ASCII.
    ascii: bool,
    starts: Vec<bool>,
    /// Indices of the word starts.
    words: Vec<usize>,
    /// Order among equal scores.
    lower: String,
    /// (index into [`Index::terms`], source), in the app's order.
    keywords: Vec<(u32, Source)>,
}

/// A keyword text, shared by every app that has it.
struct Term {
    /// Its words, folded.
    words: Vec<Vec<char>>,
    /// More than `generic_fraction` of the visible apps have it.
    generic: bool,
}

/// An app list prepared for [`search_in`]: labels and keywords folded and split
/// into words, each distinct keyword once. Build it again when the apps or the
/// config change.
#[derive(Default)]
pub struct Index {
    entries: Vec<Entry>,
    terms: Vec<Term>,
}

impl Index {
    pub fn new(apps: &[App], cfg: &SearchConfig) -> Self {
        let mut ids: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
        let mut terms: Vec<Term> = Vec::new();
        let mut df: Vec<(usize, usize)> = Vec::new(); // (apps having it, last one counted + 1)
        let mut n_visible = 0usize;
        let entries: Vec<Entry> = apps
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let visible = !cfg.is_hidden(&a.id) && !a.locked_away();
                n_visible += visible as usize;
                let orig: Vec<char> = a.label.chars().collect();
                let starts = word_starts(&orig);
                let keywords = a
                    .keywords
                    .iter()
                    .map(|k| {
                        let t = *ids.entry(k.text.as_str()).or_insert_with(|| {
                            let words = k.text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.chars().map(fold).collect()).collect();
                            terms.push(Term { words, generic: false });
                            df.push((0, 0));
                            terms.len() as u32 - 1
                        });
                        let d = &mut df[t as usize];
                        if visible && d.1 != i + 1 {
                            *d = (d.0 + 1, i + 1);
                        }
                        (t, k.source)
                    })
                    .collect();
                Entry {
                    visible,
                    text: orig.iter().map(|&c| fold(c)).collect(),
                    words: (0..orig.len()).filter(|&i| starts[i]).collect(),
                    starts,
                    ascii: a.label.is_ascii(),
                    lower: a.label.to_lowercase(),
                    keywords,
                }
            })
            .collect();
        // Document frequency of each keyword text: terms most apps share
        // ("text", "image") don't discriminate and would flood short queries.
        if n_visible >= GENERIC_MIN_APPS && cfg.generic_fraction < 1.0 {
            let limit = (cfg.generic_fraction * n_visible as f64).max(1.0);
            for (t, d) in terms.iter_mut().zip(&df) {
                t.generic = d.0 as f64 > limit;
            }
        }
        Self { entries, terms }
    }
}

/// How a term meets the query words: every query word must prefix some word of
/// it (any order). `Some(true)`: a single query word equals a whole one.
fn term_match(t: &Term, qwords: &[Vec<char>], t9: bool) -> Option<bool> {
    let same = |c: char, q: char| if t9 { t9_digit(c) == q } else { c == q };
    let mut whole = false;
    for qw in qwords {
        let mut found = false;
        for w in &t.words {
            if w.len() >= qw.len() && w.iter().zip(qw).all(|(&c, &q)| same(c, q)) {
                found = true;
                if w.len() == qw.len() {
                    whole = true;
                    break;
                }
            }
        }
        if !found {
            return None;
        }
    }
    Some(whole && qwords.len() == 1)
}

/// Are all of `q`'s chars in `text`, in order? No fuzzy match without it.
fn subsequence(text: &[char], q: &[char]) -> bool {
    let mut it = text.iter();
    q.iter().all(|c| it.any(|t| t == c))
}

/// Rank `apps` for `query`.
///
/// - Empty query → all non-hidden apps, most-used first, then alphabetical.
/// - Text is compared case- and accent-folded ([`fold`]).
/// - Labels match as word-prefix chunks in order (contiguous runs or
///   initials). A multi-word query whose words are out of order still matches
///   when each word matches on its own (small penalty). For typed text, a
///   nucleo fuzzy match is also accepted when it starts at a word start, has
///   at most one gap, and spans at most query + 1 chars.
/// - Keywords (every [`Source`](crate::Source)) match only by word prefix:
///   each query word must prefix a keyword word, and the query must have at
///   least [`MIN_KEYWORD_QUERY`] chars. Score = weight × length-based raw,
///   below any label hit — except an alias equal to the whole query, which
///   outranks labels.
/// - All-digit query (2–9, if `cfg.t9`) → T9: texts are mapped to keypad
///   digits; the same rules apply (no fuzzy fallback), so highlight indices line
///   up 1:1.
pub fn search(apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig) -> Vec<Hit> {
    search_in(&Index::new(apps, cfg), apps, query, usage, now, cfg)
}

/// [`search`] over a prepared [`Index`] of the same `apps` and `cfg`.
pub fn search_in(index: &Index, apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig) -> Vec<Hit> {
    thread_local! {
        // (Its scratch memory is ~100 KB: kept between keystrokes.)
        static MATCHER: std::cell::RefCell<Matcher> = std::cell::RefCell::new(Matcher::new(MatcherConfig::DEFAULT));
    }
    debug_assert_eq!(index.entries.len(), apps.len());
    let query = query.trim();
    let t9 = cfg.t9 && is_t9_query(query);
    let visible = index.entries.iter().zip(apps).enumerate().filter(|(_, (e, _))| e.visible);
    let mut hits: Vec<Hit> = if query.is_empty() {
        visible.map(|(index, (_, a))| Hit { index, score: usage.score(&a.id, now), indices: vec![], reason: None }).collect()
    } else {
        let m = |c: char| if t9 { t9_digit(fold(c)) } else { fold(c) };
        let qchars: Vec<char> = query.chars().map(m).collect();
        let qwords: Vec<Vec<char>> = query.split_whitespace().map(|w| w.chars().map(m).collect()).collect();
        let qlen = qchars.iter().filter(|c| !c.is_whitespace()).count();
        let fuzzy = (!t9 && qlen >= 3).then(|| Pattern::new(query, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy));
        // (A backslash can escape a space in a pattern: its words aren't ours then.
        // And the matcher folds a few accented letters, like İ, further than `fold`.)
        let prefilter = query.is_ascii() && !query.contains('\\');
        let mut buf = Vec::new();
        let mut digits: Vec<char> = Vec::new();
        let terms: Vec<Option<bool>> = if qlen >= MIN_KEYWORD_QUERY { index.terms.iter().map(|t| term_match(t, &qwords, t9)).collect() } else { vec![] };
        // Each source's weight and minimum query length, looked up once.
        let mut sources: Vec<(Source, f64, usize)> = Vec::new();
        visible
            .filter_map(|(index_, (e, a))| {
                let text: &[char] = if t9 {
                    digits.clear();
                    digits.extend(e.text.iter().map(|&c| t9_digit(c)));
                    &digits
                } else {
                    &e.text
                };
                let label_score = |chunks: usize, first: usize| LABEL_BASE + 16.0 * qlen as f64 - 12.0 * (chunks as f64 - 1.0) - 6.0 * first as f64;
                let mut label_hit: Option<(f64, Vec<u32>)> =
                    chunk_match(&e.words, text, &qchars).map(|(idx, chunks, first)| (label_score(chunks, first), idx));
                if label_hit.is_none() && qwords.len() > 1 {
                    // Words out of order: each query word must match on its own.
                    let mut all = Vec::new();
                    let (mut chunks, mut first) = (0, usize::MAX);
                    let ok = qwords.iter().all(|w| match chunk_match(&e.words, text, w) {
                        Some((idx, c, f)) => {
                            all.extend(idx);
                            chunks += c;
                            first = first.min(f);
                            true
                        }
                        None => false,
                    });
                    if ok {
                        label_hit = Some((label_score(chunks, first) - 8.0, dedup(all)));
                    }
                }
                if let Some(pattern) = fuzzy.as_ref().filter(|_| label_hit.is_none() && (!prefilter || !e.ascii || qwords.iter().all(|w| subsequence(text, w)))) {
                    let mut idx = Vec::new();
                    label_hit = MATCHER.with(|m| pattern.indices(Utf32Str::new(&a.label, &mut buf), &mut m.borrow_mut(), &mut idx)).and_then(|_| {
                        let idx = dedup(idx);
                        let (f, l) = (*idx.first()? as usize, *idx.last()? as usize);
                        let gaps = idx.windows(2).filter(|w| w[1] != w[0] + 1).count();
                        (e.starts.get(f) == Some(&true) && l - f < qlen + 1 && gaps <= 1)
                            .then(|| (LABEL_BASE * 0.5 + 8.0 * qlen as f64, idx))
                    });
                }

                // Keywords: word-prefix only, best weighted match.
                let mut best_kw: Option<(f64, &Keyword)> = None;
                if !terms.is_empty() {
                    for (&(t, source), k) in e.keywords.iter().zip(&a.keywords) {
                        let Some(whole) = terms[t as usize] else { continue };
                        let (mut w, min) = match sources.iter().find(|s| s.0 == source) {
                            Some(s) => (s.1, s.2),
                            None => {
                                let s = (source, cfg.weight(source), cfg.min_chars(source));
                                sources.push(s);
                                (s.1, s.2)
                            }
                        };
                        if w == 0.0 || qlen < min {
                            continue;
                        }
                        if source != Source::Alias && source != Source::Tag && index.terms[t as usize].generic {
                            // Shared by most apps: only a fully typed word counts, at half weight.
                            if !whole {
                                continue;
                            }
                            w *= 0.5;
                        }
                        let s = if whole && source == Source::Alias {
                            // An alias naming exactly this query overrides labels.
                            LABEL_BASE + 16.0 * qlen as f64 + 20.0
                        } else {
                            // Whole-word hits score a little higher than partial ones.
                            w * (16.0 * qlen as f64 + if whole { 40.0 } else { 20.0 })
                        };
                        if best_kw.is_none_or(|(b, _)| s > b) {
                            best_kw = Some((s, k));
                        }
                    }
                }

                if label_hit.is_none() && best_kw.is_none() {
                    return None;
                }
                let index = index_;
                let usage_boost = USAGE_WEIGHT * (1.0 + usage.score(&a.id, now)).ln();
                match (label_hit, best_kw) {
                    (Some((l, idx)), Some((k, _))) if l >= k => Some(Hit { index, score: l + usage_boost, indices: idx, reason: None }),
                    (Some((l, idx)), None) => Some(Hit { index, score: l + usage_boost, indices: idx, reason: None }),
                    (_, Some((k, kw))) => Some(Hit { index, score: k + usage_boost, indices: vec![], reason: Some(kw.clone()) }),
                    (None, None) => None,
                }
            })
            .collect()
    };
    hits.sort_by(|x, y| y.score.total_cmp(&x.score).then_with(|| index.entries[x.index].lower.cmp(&index.entries[y.index].lower)));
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

    fn generic_fixture() -> Vec<App> {
        // 12 apps that all open text/*, like a real phone.
        let mut a: Vec<App> = (0..12)
            .map(|i| App::new(format!("x.app{i}/Main").as_str(), format!("Zz App {i}")).with(Source::MimeType, ["text"]))
            .collect();
        a.push(App::new("x.term/Main", "Termux").with(Source::MimeType, ["text"]));
        a.push(App::new("x.msg/Main", "Messaging").with(Source::Role, ["texts", "sms"]));
        a.push(App::new("x.mail/Main", "Gmail").with(Source::UrlHost, ["tel"]));
        a
    }

    #[test]
    fn two_letter_query_skips_low_signal_sources() {
        let a = generic_fixture();
        let got = labels(&a, &search(&a, "te", &Usage::default(), 0, &SearchConfig::default()));
        // Label hit + a role keyword ("texts") only — no "· text" flood, no "· tel".
        assert_eq!(got[0], "Termux");
        assert!(got.contains(&"Messaging".to_string()));
        assert!(!got.contains(&"Gmail".to_string()), "{got:?}");
        assert!(!got.iter().any(|l| l.starts_with("Zz")), "{got:?}");
    }

    #[test]
    fn generic_keyword_needs_whole_word_and_ranks_low() {
        let a = generic_fixture();
        // "tex" (3 chars) would prefix-match "text" on 13 apps: generic → ignored.
        let got = labels(&a, &search(&a, "tex", &Usage::default(), 0, &SearchConfig::default()));
        assert!(!got.iter().any(|l| l.starts_with("Zz")), "{got:?}");
        // Typing the whole word still finds them, below real matches.
        let got = labels(&a, &search(&a, "text", &Usage::default(), 0, &SearchConfig::default()));
        assert!(got.iter().any(|l| l.starts_with("Zz")));
        assert_eq!(got[0], "Messaging", "role 'texts' beats generic mime 'text': {got:?}");
    }

    #[test]
    fn min_chars_and_generic_are_configurable() {
        let a = generic_fixture();
        let c = cfg(|c| {
            c.min_chars.insert(Source::MimeType, 2);
            c.generic_fraction = 1.0;
        });
        let got = labels(&a, &search(&a, "te", &Usage::default(), 0, &c));
        assert!(got.iter().any(|l| l.starts_with("Zz")), "{got:?}");
    }

    #[test]
    fn no_match_returns_empty() {
        let a = apps();
        assert!(search(&a, "zzzz", &Usage::default(), 0, &SearchConfig::default()).is_empty());
    }

    /// Mirrors the device: apps whose keywords used to leak into unrelated queries.
    fn device_fixture() -> Vec<App> {
        use crate::Role;
        let b = Role::Browser.default_keywords();
        vec![
            App::new("com.android.settings/Main", "Settings"),
            App::new("com.android.deskclock/Main", "Clock").with(Source::Shortcut, ["create new timer", "set alarm"]),
            App::new("com.android.calculator2/Main", "Calculator").with(Source::Category, ["productivity"]),
            App::new("com.android.calendar/Main", "Calendar"),
            App::new("org.mozilla.firefox/Main", "Firefox")
                .with(Source::Category, ["productivity"])
                .with(Source::Role, b)
                .with(Source::Alias, ["ff"]),
            App::new("app.vanadium.browser/Main", "Vanadium").with(Source::Role, b),
            App::new("com.google.android.apps.tycho/Main", "Google Fi").with(Source::Category, ["productivity"]),
            App::new("com.robinhood.android/Main", "Robinhood").with(Source::Shortcut, ["settings"]),
            App::new("net.sourceforge.opencamera/Main", "Open Camera").with(Source::Shortcut, ["settings"]),
            App::new("com.capigami.outofmilk/Main", "Out of Milk"),
            App::new("app.grapheneos.camera/Main", "Camera"),
        ]
    }

    fn q(a: &[App], s: &str) -> Vec<String> {
        labels(a, &search(a, s, &Usage::default(), 0, &SearchConfig::default()))
    }

    #[test]
    fn t9_settings_has_no_scattered_keyword_noise() {
        let a = device_fixture();
        let got = q(&a, "73884");
        assert_eq!(got[0], "Settings", "{got:?}");
        for bad in ["Clock", "Calculator", "Firefox", "Google Fi"] {
            assert!(!got.contains(&bad.to_string()), "{bad} in {got:?}");
        }
        // Shortcut "settings" may appear, but only below the Settings app.
        assert!(got.iter().all(|l| ["Settings", "Robinhood", "Open Camera"].contains(&l.as_str())), "{got:?}");
    }

    #[test]
    fn typed_settings_ranks_app_first() {
        let a = device_fixture();
        let got = q(&a, "settings");
        assert_eq!(got[0], "Settings");
        assert!(!got.contains(&"Clock".to_string()));
    }

    #[test]
    fn cam_does_not_match_scattered_package() {
        let a = device_fixture();
        let got = q(&a, "cam");
        assert!(!got.contains(&"Out of Milk".to_string()), "{got:?}");
        assert_eq!(got[0], "Camera");
        assert!(got.contains(&"Open Camera".to_string()));
    }

    #[test]
    fn browser_and_t9_browser_find_all_browsers() {
        let a = device_fixture();
        for query in ["browser", "2769737"] {
            let got = q(&a, query);
            for want in ["Firefox", "Vanadium"] {
                assert!(got.contains(&want.to_string()), "{query}: {want} missing from {got:?}");
            }
        }
    }

    #[test]
    fn ff_alias_works() {
        let a = device_fixture();
        assert_eq!(q(&a, "ff")[0], "Firefox");
    }

    #[test]
    fn cal_finds_calendar_and_calculator() {
        let a = device_fixture();
        let got = q(&a, "cal");
        assert_eq!(&got[..2].iter().map(String::as_str).collect::<Vec<_>>().len(), &2);
        assert!(got[..2].contains(&"Calendar".to_string()) && got[..2].contains(&"Calculator".to_string()), "{got:?}");
    }

    #[test]
    fn single_letter_uses_labels_only() {
        let a = device_fixture();
        let hits = search(&a, "p", &Usage::default(), 0, &SearchConfig::default());
        assert!(hits.iter().all(|h| h.reason.is_none()), "keyword hit on one letter");
        // "p" has no label word starting with p → nothing.
        assert!(hits.is_empty(), "{:?}", labels(&a, &hits));
    }

    #[test]
    fn label_initials_and_multiword_keywords() {
        let a = device_fixture();
        assert_eq!(q(&a, "gf")[0], "Google Fi");
        assert_eq!(q(&a, "oom")[0], "Out of Milk");
        assert_eq!(q(&a, "new tim"), vec!["Clock"]);
        assert_eq!(q(&a, "timer new"), vec!["Clock"], "keyword words in any order");
        assert!(!q(&a, "ctr").contains(&"Clock".to_string()));
    }

    #[test]
    fn alias_outranks_label_prefix() {
        let mut a = device_fixture();
        a.push(App::new("com.termux/Main", "Termux").with(Source::Alias, ["cal"]));
        assert_eq!(q(&a, "cal")[0], "Termux");
        assert!(!q(&a, "tmux").contains(&"Termux".to_string()), "scattered fallback");
    }

    #[test]
    fn accents_fold() {
        let a = vec![
            App::new("x.music/Main", "Música"),
            App::new("x.cook/Main", "Cook").with(Source::Category, ["crème brûlée recipes"]),
            App::new("x.tr/Main", "İstanbul"),
        ];
        assert_eq!(q(&a, "mu"), vec!["Música"]);
        assert_eq!(search(&a, "mus", &Usage::default(), 0, &SearchConfig::default())[0].indices, vec![0, 1, 2]);
        assert_eq!(q(&a, "68"), vec!["Música"]);
        assert_eq!(q(&a, "creme"), vec!["Cook"]);
        assert_eq!(q(&a, "ist"), vec!["İstanbul"]);
    }

    #[test]
    fn label_words_any_order() {
        let a = device_fixture();
        assert_eq!(q(&a, "milk out")[0], "Out of Milk");
        assert_eq!(q(&a, "camera open")[0], "Open Camera");
    }
}

/// The search as it was before [`Index`] (2027-01-01), to compare against.
#[cfg(test)]
mod reference {
    use super::{dedup, fold, is_t9_query, t9_digit, word_starts, Hit, GENERIC_MIN_APPS, LABEL_BASE, MIN_KEYWORD_QUERY, USAGE_WEIGHT};
    use crate::{App, Keyword, SearchConfig, Source, Usage};
    use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
    use nucleo_matcher::{Config as MatcherConfig, Matcher, Utf32Str};

    /// Match `q` against `text` as a sequence of chunks, each a prefix of a word,
    /// words in order ("gfi" → "Google Fi", "cal" → "Calendar", "vs" → "Visual
    /// Studio"). `orig` gives word boundaries (case), `text` the comparable chars
    /// (lowercased or T9 digits, same length). Returns (indices, chunks, first word).
    fn chunk_match(orig: &[char], text: &[char], q: &[char]) -> Option<(Vec<u32>, usize, usize)> {
        let starts = word_starts(orig);
        let word_idx: Vec<usize> = (0..text.len()).filter(|&i| starts[i]).collect();
        fn go(text: &[char], words: &[usize], q: &[char], qi: usize, wi: usize, out: &mut Vec<u32>, chunks: &mut usize) -> bool {
            if qi == q.len() {
                return true;
            }
            for w in wi..words.len() {
                let s = words[w];
                // Longest run first: contiguous matches beat acronyms.
                let mut k = 0;
                while qi + k < q.len() && s + k < text.len() && text[s + k] == q[qi + k] && text[s + k].is_alphanumeric() {
                    k += 1;
                }
                while k > 0 {
                    let len = out.len();
                    out.extend((s..s + k).map(|i| i as u32));
                    *chunks += 1;
                    if go(text, words, q, qi + k, w + 1, out, chunks) {
                        return true;
                    }
                    *chunks -= 1;
                    out.truncate(len);
                    k -= 1;
                }
            }
            false
        }
        let q: Vec<char> = q.iter().copied().filter(|c| !c.is_whitespace()).collect();
        if q.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        let mut chunks = 0;
        go(text, &word_idx, &q, 0, 0, &mut out, &mut chunks).then(|| {
            let first = word_idx.iter().position(|&s| s as u32 == out[0]).unwrap_or(0);
            (out, chunks, first)
        })
    }

    /// Keyword match without allocating: every query word must prefix some word
    /// of `text` (any order). Returns `Some(whole)`, where `whole` means a single
    /// query word equals a whole keyword word.
    fn keyword_match(text: &str, qwords: &[Vec<char>], m: &impl Fn(char) -> char) -> Option<bool> {
        let words = || text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        let prefix = |w: &str, qw: &[char]| {
            let mut it = w.chars().map(m);
            qw.iter().all(|&c| it.next() == Some(c)).then(|| it.next().is_none())
        };
        let mut whole = false;
        for qw in qwords {
            let mut found = false;
            for w in words() {
                if let Some(exact) = prefix(w, qw) {
                    found = true;
                    whole |= exact;
                    if exact {
                        break;
                    }
                }
            }
            if !found {
                return None;
            }
        }
        Some(whole && qwords.len() == 1)
    }

    pub fn search(apps: &[App], query: &str, usage: &Usage, now: u64, cfg: &SearchConfig) -> Vec<Hit> {
        let query = query.trim();
        let t9 = cfg.t9 && is_t9_query(query);
        let visible: Vec<(usize, &App)> = apps.iter().enumerate().filter(|(_, a)| !cfg.is_hidden(&a.id) && !a.locked_away()).collect();
        // Document frequency of each keyword text: terms most apps share
        // ("text", "image") don't discriminate and would flood short queries.
        let generic_limit = (visible.len() >= GENERIC_MIN_APPS && cfg.generic_fraction < 1.0)
            .then(|| (cfg.generic_fraction * visible.len() as f64).max(1.0));
        let mut df: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        if generic_limit.is_some() {
            for (_, a) in &visible {
                let mut seen: Vec<&str> = Vec::new();
                for k in &a.keywords {
                    if !seen.contains(&k.text.as_str()) {
                        seen.push(&k.text);
                        *df.entry(&k.text).or_default() += 1;
                    }
                }
            }
        }
        let is_generic = |text: &str| generic_limit.is_some_and(|lim| df.get(text).copied().unwrap_or(0) as f64 > lim);
        let visible = visible.into_iter();
        let mut hits: Vec<Hit> = if query.is_empty() {
            visible.map(|(index, a)| Hit { index, score: usage.score(&a.id, now), indices: vec![], reason: None }).collect()
        } else {
            let mut matcher = Matcher::new(MatcherConfig::DEFAULT);
            let pattern = Pattern::new(query, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
            let m = |c: char| if t9 { t9_digit(fold(c)) } else { fold(c) };
            let qchars: Vec<char> = query.chars().map(m).collect();
            let qwords: Vec<Vec<char>> = query.split_whitespace().map(|w| w.chars().map(m).collect()).collect();
            let qlen = qchars.iter().filter(|c| !c.is_whitespace()).count();
            let mut buf = Vec::new();
            visible
                .filter_map(|(index, a)| {
                    let orig: Vec<char> = a.label.chars().collect();
                    let text: Vec<char> = orig.iter().map(|&c| m(c)).collect();
                    let label_score = |chunks: usize, first: usize| LABEL_BASE + 16.0 * qlen as f64 - 12.0 * (chunks as f64 - 1.0) - 6.0 * first as f64;
                    let mut label_hit: Option<(f64, Vec<u32>)> =
                        chunk_match(&orig, &text, &qchars).map(|(idx, chunks, first)| (label_score(chunks, first), idx));
                    if label_hit.is_none() && qwords.len() > 1 {
                        // Words out of order: each query word must match on its own.
                        let mut all = Vec::new();
                        let (mut chunks, mut first) = (0, usize::MAX);
                        let ok = qwords.iter().all(|w| match chunk_match(&orig, &text, w) {
                            Some((idx, c, f)) => {
                                all.extend(idx);
                                chunks += c;
                                first = first.min(f);
                                true
                            }
                            None => false,
                        });
                        if ok {
                            label_hit = Some((label_score(chunks, first) - 8.0, dedup(all)));
                        }
                    }
                    if label_hit.is_none() && !t9 && qlen >= 3 {
                        let mut idx = Vec::new();
                        label_hit = pattern.indices(Utf32Str::new(&a.label, &mut buf), &mut matcher, &mut idx).and_then(|_| {
                            let idx = dedup(idx);
                            let (f, l) = (*idx.first()? as usize, *idx.last()? as usize);
                            let gaps = idx.windows(2).filter(|w| w[1] != w[0] + 1).count();
                            let starts = word_starts(&orig);
                            (starts.get(f) == Some(&true) && l - f < qlen + 1 && gaps <= 1)
                                .then(|| (LABEL_BASE * 0.5 + 8.0 * qlen as f64, idx))
                        });
                    }

                    // Keywords: word-prefix only, best weighted match.
                    let mut best_kw: Option<(f64, &Keyword)> = None;
                    if qlen >= MIN_KEYWORD_QUERY {
                        for k in &a.keywords {
                            let mut w = cfg.weight(k.source);
                            if w == 0.0 || qlen < cfg.min_chars(k.source) {
                                continue;
                            }
                            let Some(whole) = keyword_match(&k.text, &qwords, &m) else { continue };
                            if k.source != Source::Alias && k.source != Source::Tag && is_generic(&k.text) {
                                // Shared by most apps: only a fully typed word counts, at half weight.
                                if !whole {
                                    continue;
                                }
                                w *= 0.5;
                            }
                            let s = if whole && k.source == Source::Alias {
                                // An alias naming exactly this query overrides labels.
                                LABEL_BASE + 16.0 * qlen as f64 + 20.0
                            } else {
                                // Whole-word hits score a little higher than partial ones.
                                w * (16.0 * qlen as f64 + if whole { 40.0 } else { 20.0 })
                            };
                            if best_kw.is_none_or(|(b, _)| s > b) {
                                best_kw = Some((s, k));
                            }
                        }
                    }

                    let usage_boost = USAGE_WEIGHT * (1.0 + usage.score(&a.id, now)).ln();
                    match (label_hit, best_kw) {
                        (Some((l, idx)), Some((k, _))) if l >= k => Some(Hit { index, score: l + usage_boost, indices: idx, reason: None }),
                        (Some((l, idx)), None) => Some(Hit { index, score: l + usage_boost, indices: idx, reason: None }),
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
}

#[cfg(test)]
mod index_tests {
    use super::*;

    /// A made-up phone: labels and keywords of the shapes Tang really sees.
    fn phone(n: usize) -> Vec<App> {
        let words = ["Google", "Signal", "Photo", "Organic", "Maps", "Calendar", "Vanadium", "YouTube", "Été", "Café", "İstanbul", "Łódź", "F-Droid", "Visual", "Studio", "mail", "iNaturalist", "2FA", "Notes", "Camera", "Auditor", "PDF", "Viewer", "Messages", "Clock", "Wallet", "Zulip"];
        let kws = ["browser", "text", "image", "video", "open document", "new tab", "compose", "camera", "microphone", "maps", "navigation", "play services", "org", "android", "fdroid", "scan qr code", "calendrier", "work"];
        let src = [Source::Package, Source::MimeType, Source::Role, Source::Shortcut, Source::Alias, Source::Tag, Source::Permission, Source::Description, Source::Category];
        let mut r = 7usize;
        let mut next = |m: usize| { r = r.wrapping_mul(1103515245).wrapping_add(12345) % 2147483648; (r >> 8) % m };
        (0..n)
            .map(|i| {
                let label = (0..1 + next(3)).map(|_| words[next(words.len())]).collect::<Vec<_>>().join(if next(6) == 0 { "" } else { " " });
                let mut a = App::new(format!("org.x{i}.app/Main").as_str(), label);
                a.add(Source::MimeType, ["text"]);
                for _ in 0..next(24) {
                    a.add(src[next(src.len())], [kws[next(kws.len())]]);
                }
                a.private = next(20) == 0;
                a.paused = next(3) == 0;
                a
            })
            .collect()
    }

    const QUERIES: [&str; 43] = ["", " ", "s", "si", "sig", "sgnl", "signal", "signla", "go ma", "maps google", "gm", "cal", "calnder", "ete", "É", "cafe", "istanbul", "lodz", "stnbul", "text", "tex", "te", "browser", "brow", "new", "tab new", "qr", "scan code", "7", "74", "744", "62", "2", "22", "f-", "fd", "f droid", "vs", "vsl stdio", "work", "camera", "ca me", "a\\ b"];

    #[test]
    fn index_ranks_exactly_as_before() {
        for n in [0, 5, 9, 60, 250] {
            let apps = phone(n);
            let mut usage = Usage::default();
            for a in apps.iter().step_by(7) { usage.record(&a.id, 1000) }
            let mut b = SearchConfig::default();
            b.hidden = apps.iter().step_by(11).map(|a| a.id.0.clone()).collect();
            b.t9 = false;
            b.weights.insert(Source::Package, 0.0);
            b.min_chars.insert(Source::Role, 4);
            b.generic_fraction = 1.0;
            for cfg in [SearchConfig::default(), b] {
                let ix = Index::new(&apps, &cfg);
                for q in QUERIES {
                    assert_eq!(search_in(&ix, &apps, q, &usage, 5000, &cfg), reference::search(&apps, q, &usage, 5000, &cfg), "{n} apps, {q:?}");
                }
            }
        }
    }

    /// `cargo test -p tang-core --release bench_index -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_index() {
        let (apps, cfg, usage) = (phone(250), SearchConfig::default(), Usage::default());
        let t = std::time::Instant::now();
        let ix = Index::new(&apps, &cfg);
        println!("index {:?}", t.elapsed());
        for q in ["s", "sig", "signal", "744", "camera", "xyzzy"] {
            let time = |f: &dyn Fn()| { let t = std::time::Instant::now(); for _ in 0..200 { f() } t.elapsed().as_secs_f64() * 5000.0 };
            let (old, new) = (time(&|| drop(std::hint::black_box(reference::search(&apps, q, &usage, 0, &cfg)))), time(&|| drop(std::hint::black_box(search_in(&ix, &apps, q, &usage, 0, &cfg)))));
            println!("{q:8} before {old:7.1} us  now {new:7.1} us");
        }
    }
}
