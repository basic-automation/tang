//! Ranking algorithms for the −1 page. Everything here is pure and deterministic given a seed.
use crate::model::Subscription;
use crate::rules::{RuleSet, RuleEffect};
use crate::signals;
use crate::store::Entry;
use crate::tags::{self, TagWeights};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "name")]
pub enum Algorithm { Latest, UnreadFirst, Balanced, ForYou, Digest, Rules(String), Script(String) }

impl Default for Algorithm { fn default() -> Self { Algorithm::Latest } }

impl Algorithm {
    pub fn builtins() -> [Algorithm; 5] { [Self::Latest, Self::UnreadFirst, Self::Balanced, Self::ForYou, Self::Digest] }
    pub fn label(&self) -> String {
        match self { Self::Latest => "Latest".into(), Self::UnreadFirst => "Unread first".into(), Self::Balanced => "Balanced".into(),
                     Self::ForYou => "For you".into(), Self::Digest => "Digest".into(), Self::Rules(n) | Self::Script(n) => n.clone() }
    }
    pub fn description(&self) -> &'static str {
        match self {
            Self::Latest => "Newest first, nothing else",
            Self::UnreadFirst => "Fresh stuff up, read stuff sinks",
            Self::Balanced => "Takes turns so loud sites can't bury quiet ones",
            Self::ForYou => "Read time + your tags, fading with age",
            Self::Digest => "Top 5 per tag, twice a day",
            Self::Rules(_) => "Your rules file",
            Self::Script(_) => "Your Rhai script",
        }
    }
    pub fn editable(&self) -> bool { matches!(self, Self::ForYou | Self::Rules(_) | Self::Script(_)) }
}

/// For-you weights; each slider in the weights sheet maps to one field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weights { pub recency: f64, pub read_ratio: f64, pub tags: f64, pub priority: f64, pub diversity: f64, pub exploration: f64 }
impl Default for Weights {
    fn default() -> Self { Self { recency: 1.0, read_ratio: 0.6, tags: 0.8, priority: 0.4, diversity: 0.5, exploration: 0.10 } }
}

pub const RECENCY_HALF_LIFE_H: f64 = 18.0;
/// Opened articles needed before a feed's read ratio counts.
pub const MIN_OPENED: u32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Term { pub name: &'static str, pub reason: String, pub value: f64 }

/// "Why you're seeing this".
#[derive(Debug, Clone, PartialEq)]
pub struct Why { pub terms: Vec<Term>, pub total: f64, pub rank: usize }

#[derive(Debug, Clone)]
pub struct Ranked { pub entry: Entry, pub why: Option<Why> }

#[derive(Debug, Clone)]
pub struct DigestGroup { pub tag: String, pub items: Vec<Entry> }

pub enum Output { List(Vec<Ranked>), Digest { slot_start: i64, groups: Vec<DigestGroup> } }

pub struct Ctx<'a> {
    pub now: i64,
    pub subs: &'a [Subscription],
    pub tag_weights: &'a TagWeights,
    pub weights: &'a Weights,
    pub wpm: f64,
    pub seed: u64,
    /// Selected tag chip in the header, if any.
    pub tag_filter: Option<&'a str>,
}

impl Ctx<'_> {
    fn sub(&self, url: &str) -> Option<&Subscription> { self.subs.iter().find(|s| s.url == url) }
    fn feed_tags(&self, url: &str) -> Vec<String> { self.sub(url).map(|s| s.tags.clone()).unwrap_or_default() }
    fn feed_title(&self, url: &str) -> String { self.sub(url).map(|s| s.title.clone()).unwrap_or_else(|| url.into()) }
}

/// Finish rate per feed: mean read ratio of opened articles (None until something was opened).
pub fn feed_read_ratios(entries: &[Entry], wpm: f64) -> HashMap<String, f64> {
    let mut acc: HashMap<String, (f64, u32)> = HashMap::new();
    for e in entries { if let Some(r) = signals::entry_ratio(e, wpm) { let a = acc.entry(e.item.feed_url.clone()).or_default(); a.0 += r; a.1 += 1 } }
    // One short visit says little: a feed's finish rate counts from 3 opened articles.
    acc.into_iter().filter(|(_, (_, n))| *n >= MIN_OPENED).map(|(k, (s, n))| (k, s / n as f64)).collect()
}

pub(crate) fn visible<'e>(entries: &'e [Entry], c: &Ctx) -> Vec<&'e Entry> {
    entries.iter()
        .filter(|e| !e.less_like && c.sub(&e.item.feed_url).map_or(true, |s| !s.muted))
        .filter(|e| c.tag_filter.map_or(true, |t| tags::effective(e, &c.feed_tags(&e.item.feed_url)).iter().any(|x| x.eq_ignore_ascii_case(t))))
        .collect()
}

fn latest_order(v: &mut [&Entry]) { v.sort_by(|a, b| b.when().cmp(&a.when()).then(a.item.key.cmp(&b.item.key))) }

/// The For-you terms for one entry.
pub fn terms(e: &Entry, c: &Ctx, ratios: &HashMap<String, f64>) -> Vec<Term> {
    let w = c.weights;
    let age_h = ((c.now - e.when()).max(0)) as f64 / 3600.0;
    let rec = 0.5f64.powf(age_h / RECENCY_HALF_LIFE_H);
    let tg = tags::effective(e, &c.feed_tags(&e.item.feed_url));
    let matched: Vec<(String, i8)> = tg.iter().map(|t| (t.clone(), c.tag_weights.get(t))).filter(|x| x.1 != 0).collect();
    let tag_sum = (matched.iter().map(|x| x.1 as f64).sum::<f64>() / 3.0).clamp(-1.0, 1.0);
    let fr = ratios.get(&e.item.feed_url).copied();
    let pr = c.sub(&e.item.feed_url).map_or(0, |s| s.priority) as f64 / 2.0;
    let age_txt = crate::engine::age_label(c.now, e.when());
    vec![
        Term { name: "Recency", reason: format!("{age_txt} old"), value: w.recency * rec },
        Term { name: "Tag affinity", reason: if matched.is_empty() { "no weighted tags".into() } else {
            matched.iter().map(|(t, x)| format!("{t} {x:+}")).collect::<Vec<_>>().join(", ") }, value: w.tags * tag_sum },
        Term { name: "Read ratio", reason: match fr { Some(r) => format!("you finish {:.0} % of {}", r * 100.0, c.feed_title(&e.item.feed_url)),
            None => "nothing opened from this feed yet".into() }, value: w.read_ratio * (fr.unwrap_or(0.5) - 0.5) * 2.0 },
        Term { name: "Feed priority", reason: format!("priority {:+}", pr * 2.0), value: w.priority * pr },
    ]
}

/// Tiny deterministic PRNG (SplitMix64) so exploration is reproducible in tests.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self { Self(seed) }
    pub fn next(&mut self) -> u64 { self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15); let mut z = self.0; z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9); z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB); z ^ (z >> 31) }
    pub fn below(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }
}

/// Base scores and terms for every visible entry (For you).
fn scored<'e>(v: &[&'e Entry], c: &Ctx, ratios: &HashMap<String, f64>) -> Vec<(&'e Entry, f64, Vec<Term>)> {
    v.iter().map(|e| { let t = terms(e, c, ratios); let s = t.iter().map(|x| x.value).sum(); (*e, s, t) }).collect()
}

/// Greedy diversity pass + exploration slice. Penalty per same-feed item among the last 3 picks.
fn for_you_order<'e>(mut pool: Vec<(&'e Entry, f64, Vec<Term>)>, c: &Ctx) -> Vec<Ranked> {
    pool.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(b.0.when().cmp(&a.0.when())));
    let mut rng = Rng::new(c.seed);
    let explore_every = if c.weights.exploration > 0.0 { (1.0 / c.weights.exploration).round().max(2.0) as usize } else { usize::MAX };
    let mut out: Vec<Ranked> = Vec::with_capacity(pool.len());
    while !pool.is_empty() {
        let pos = out.len();
        let recent: Vec<&str> = out.iter().rev().take(3).map(|r| r.entry.item.feed_url.as_str()).collect();
        let explore = (pos + 1) % explore_every == 0;
        let pick = if explore {
            // a random unread item from the lower half of what's left
            let half = pool.len() / 2;
            let cands: Vec<usize> = (half..pool.len()).filter(|&i| !pool[i].0.read).collect();
            if cands.is_empty() { None } else { Some(cands[rng.below(cands.len())]) }
        } else { None };
        let (idx, pen) = match pick {
            Some(i) => (i, 0.0),
            None => {
                let mut best = (0usize, f64::MIN, 0.0);
                for (i, (e, s, _)) in pool.iter().enumerate() {
                    let same = recent.iter().filter(|u| **u == e.item.feed_url).count() as f64;
                    let pen = c.weights.diversity * 0.3 * same;
                    if s - pen > best.1 { best = (i, s - pen, pen) }
                }
                (best.0, best.2)
            }
        };
        let (e, s, mut t) = pool.remove(idx);
        t.push(Term { name: "Diversity", reason: if pen > 0.0 { "same feed just above".into() } else { "no penalty".into() }, value: -pen });
        if explore && pick.is_some() { t.push(Term { name: "Exploration", reason: format!("random unread pick ({:.0} % of slots)", c.weights.exploration * 100.0), value: 0.0 }) }
        let total = s - pen;
        out.push(Ranked { entry: e.clone(), why: Some(Why { terms: t, total, rank: pos + 1 }) });
    }
    out
}

pub fn rank(entries: &[Entry], algo: &Algorithm, c: &Ctx, rules: Option<&RuleSet>) -> Output {
    let mut v = visible(entries, c);
    let ratios = feed_read_ratios(entries, c.wpm);
    let plain = |v: Vec<&Entry>| Output::List(v.into_iter().map(|e| Ranked { entry: e.clone(), why: None }).collect());
    match algo {
        Algorithm::Latest => { latest_order(&mut v); plain(v) }
        Algorithm::UnreadFirst => { latest_order(&mut v); v.sort_by_key(|e| e.read); plain(v) }
        Algorithm::Balanced => { latest_order(&mut v); plain(balance(v, 3)) }
        Algorithm::ForYou => Output::List(for_you_order(scored(&v, c, &ratios), c)),
        Algorithm::Digest => digest(&v, c, &ratios),
        // Scripts run through script::Script::rank (the caller compiles once); without one, For you.
        Algorithm::Script(_) => Output::List(for_you_order(scored(&v, c, &ratios), c)),
        Algorithm::Rules(_) => {
            let rs = match rules { Some(r) => r, None => return Output::List(for_you_order(scored(&v, c, &ratios), c)) };
            let base = scored(&v, c, &ratios);
            let mut kept = vec![];
            for (e, s, mut t) in base {
                let base_score = if rs.base == Algorithm::Latest { t[0].value } else { s };
                match rs.apply(e, c, &ratios, base_score) {
                    RuleEffect::Hide => {}
                    RuleEffect::Score(n, why) => { if n != base_score { t.push(Term { name: "Rules", reason: why, value: n - base_score }) } kept.push((e, n, t)) }
                }
            }
            if rs.base == Algorithm::ForYou { Output::List(for_you_order(kept, c)) } else {
                kept.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
                Output::List(kept.into_iter().enumerate().map(|(i, (e, s, t))| Ranked { entry: e.clone(), why: Some(Why { terms: t, total: s, rank: i + 1 }) }).collect())
            }
        }
    }
}

/// At most `max_run` consecutive items from one feed, otherwise newest-first.
pub fn balance<'e>(mut v: Vec<&'e Entry>, max_run: usize) -> Vec<&'e Entry> {
    let mut out: Vec<&Entry> = Vec::with_capacity(v.len());
    while !v.is_empty() {
        let run_feed = out.last().map(|e| e.item.feed_url.clone());
        let run = run_feed.as_ref().map_or(0, |f| out.iter().rev().take_while(|e| &e.item.feed_url == f).count());
        let i = if run >= max_run { v.iter().position(|e| Some(&e.item.feed_url) != run_feed.as_ref()).unwrap_or(0) } else { 0 };
        out.push(v.remove(i));
    }
    out
}

/// Digest slots start at 00:00 and 12:00 (UTC offset applied by the caller via `now`).
pub fn digest_slot(now: i64) -> i64 { now - now.rem_euclid(12 * 3600) }

fn digest(v: &[&Entry], c: &Ctx, ratios: &HashMap<String, f64>) -> Output {
    let slot = digest_slot(c.now);
    let window: Vec<&Entry> = v.iter().copied().filter(|e| e.when() >= slot - 24 * 3600 && e.when() < slot.max(c.now)).collect();
    let mut groups: Vec<DigestGroup> = Vec::new();
    let mut s = scored(&window, c, ratios);
    s.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    for (e, _, _) in s {
        for t in tags::effective(e, &c.feed_tags(&e.item.feed_url)).into_iter().take(1) {
            let g = match groups.iter_mut().position(|g| g.tag == t) { Some(i) => &mut groups[i], None => { groups.push(DigestGroup { tag: t, items: vec![] }); groups.last_mut().unwrap() } };
            if g.items.len() < 5 { g.items.push(e.clone()) }
        }
    }
    groups.sort_by(|a, b| b.items.len().cmp(&a.items.len()).then(a.tag.cmp(&b.tag)));
    Output::Digest { slot_start: slot, groups }
}
