//! Tags: user weights (−3…+3), feed categories, and TF-IDF suggestions over the local library.
use crate::store::Entry;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TagWeights(pub BTreeMap<String, i8>);

impl TagWeights {
    pub fn get(&self, t: &str) -> i8 { self.0.get(&t.to_lowercase()).copied().unwrap_or(0) }
    pub fn set(&mut self, t: &str, w: i8) { self.0.insert(t.to_lowercase(), w.clamp(-3, 3)); }
    pub fn step(&mut self, t: &str, d: i8) { let w = self.get(t); self.set(t, w.saturating_add(d)) }
    /// "Show less like this": every matching tag goes down one.
    pub fn less_like(&mut self, tags: &[String]) { for t in tags { self.step(t, -1) } }
}

/// The tags an entry counts as having: the feed's categories and yours, minus rejected.
pub fn effective(e: &Entry, feed_tags: &[String]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for t in e.item.categories.iter().chain(&e.user_tags).chain(feed_tags) {
        let l = t.to_lowercase();
        if !e.rejected_tags.iter().any(|r| r.eq_ignore_ascii_case(&l)) && !v.contains(&l) { v.push(l) }
    }
    v
}

const STOP: &[&str] = &["the","a","an","and","or","of","to","in","on","for","with","is","are","was","were","be","been","it","its","this","that","these","those","at","by","from","as","but","not","no","you","your","we","our","they","their","he","she","his","her","i","my","me","how","what","why","when","who","which","will","can","has","have","had","do","does","did","new","more","about","into","than","then","so","if","just","all","up","out","over","after","before","now","one","two","get","here","there","also","like","may","via","vs","s","t"];

pub(crate) fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '+' && c != '#')
        .map(|w| w.trim_matches('-').to_lowercase())
        .filter(|w| w.chars().count() > 2 && !STOP.contains(&w.as_str()) && !w.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// Up to `n` suggested tags for `target` by TF-IDF against the whole library (titles weigh 3×).
/// Excludes tags it already has or rejected.
pub fn suggest(target: &Entry, library: &[Entry], n: usize) -> Vec<String> {
    let docs = library.len().max(1) as f64;
    let mut df: HashMap<String, usize> = HashMap::new();
    for e in library {
        let mut seen: Vec<String> = tokens(&format!("{} {}", e.item.title, e.item.summary.as_deref().unwrap_or("")));
        seen.sort(); seen.dedup();
        for t in seen { *df.entry(t).or_default() += 1 }
    }
    let mut tf: HashMap<String, f64> = HashMap::new();
    for t in tokens(&target.item.title) { *tf.entry(t).or_default() += 3.0 }
    for t in tokens(target.item.summary.as_deref().unwrap_or("")) { *tf.entry(t).or_default() += 1.0 }
    let have = effective(target, &[]);
    let mut scored: Vec<(String, f64)> = tf.into_iter()
        .filter(|(t, _)| !have.contains(t) && !target.rejected_tags.iter().any(|r| r.eq_ignore_ascii_case(t)))
        // a term found in only this article says nothing about your library; one in everything neither
        .filter(|(t, _)| { let d = *df.get(t).unwrap_or(&0); d >= 2 && (d as f64) <= docs * 0.5 })
        .map(|(t, f)| { let idf = (docs / (*df.get(&t).unwrap_or(&1) as f64)).ln(); let s = f * idf; (t, s) })
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
    scored.into_iter().take(n).map(|x| x.0).collect()
}

/// Article count per tag across the library (for "Your tags").
pub fn counts(library: &[Entry], feed_tags: impl Fn(&str) -> Vec<String>) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for e in library { for t in effective(e, &feed_tags(&e.item.feed_url)) { *m.entry(t).or_default() += 1 } }
    m
}
