//! "Bring your own, level 2": a TOML rules file applied top to bottom over a base algorithm.
//! ```toml
//! base = "for_you"
//! [[rule]]
//! if = { tag = "rust" }
//! add = 0.5
//! [[rule]]
//! if = { source = "example.com", age_lt = "6h" }
//! mul = 0.5
//! [[rule]]
//! if = { read_ratio_feed_gt = 0.8 }
//! hide = true
//! ```
use crate::rank::{Algorithm, Ctx};
use crate::store::Entry;
use crate::tags;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cond {
    pub tag: Option<String>,
    /// Matches the feed URL host or the feed title (case-insensitive substring).
    pub source: Option<String>,
    /// "30m", "6h", "2d" or seconds.
    pub age_lt: Option<toml::Value>,
    pub read_ratio_feed_gt: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(rename = "if")]
    pub cond: Cond,
    pub add: Option<f64>,
    pub mul: Option<f64>,
    #[serde(default)]
    pub hide: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File { base: Option<String>, #[serde(default, rename = "rule")] rules: Vec<Rule> }

#[derive(Debug, Clone, PartialEq)]
pub struct RuleSet { pub base: Algorithm, pub rules: Vec<Rule>, age_secs: Vec<Option<i64>> }

pub enum RuleEffect { Hide, Score(f64, String) }

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {msg}")]
pub struct RuleError { pub line: usize, pub msg: String }

pub fn parse_age(v: &toml::Value) -> Option<i64> {
    match v {
        toml::Value::Integer(i) => Some(*i),
        toml::Value::String(s) => {
            let s = s.trim();
            let (n, u) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
            let n: i64 = n.parse().ok()?;
            Some(n * match u.trim() { "" | "s" => 1, "m" => 60, "h" => 3600, "d" => 86_400, _ => return None })
        }
        _ => None,
    }
}

impl RuleSet {
    pub fn parse(src: &str) -> Result<Self, RuleError> {
        let f: File = toml::from_str(src).map_err(|e| {
            let line = e.span().map_or(1, |s| src[..s.start.min(src.len())].matches('\n').count() + 1);
            RuleError { line, msg: e.message().to_string() }
        })?;
        let base = match f.base.as_deref().unwrap_or("for_you") {
            "for_you" => Algorithm::ForYou, "latest" => Algorithm::Latest,
            other => return Err(RuleError { line: 1, msg: format!("base must be \"for_you\" or \"latest\", not \"{other}\"") }),
        };
        let line_of = |i: usize| src.match_indices("[[rule]]").nth(i).map_or(1, |(p, _)| src[..p].matches('\n').count() + 1);
        let mut age_secs = vec![];
        for (i, r) in f.rules.iter().enumerate() {
            let n = r.add.is_some() as u8 + r.mul.is_some() as u8 + r.hide as u8;
            if n != 1 { return Err(RuleError { line: line_of(i), msg: "each rule needs exactly one of add, mul, hide".into() }) }
            let c = &r.cond;
            if c.tag.is_none() && c.source.is_none() && c.age_lt.is_none() && c.read_ratio_feed_gt.is_none() {
                return Err(RuleError { line: line_of(i), msg: "empty condition".into() })
            }
            let a = match &c.age_lt { Some(v) => Some(parse_age(v).ok_or(RuleError { line: line_of(i), msg: "age_lt: use 30m, 6h, 2d or seconds".into() })?), None => None };
            age_secs.push(a);
        }
        Ok(Self { base, rules: f.rules, age_secs })
    }

    fn matches(&self, i: usize, e: &Entry, c: &Ctx, ratios: &HashMap<String, f64>) -> bool {
        let r = &self.rules[i].cond;
        let feed_tags = c.subs.iter().find(|s| s.url == e.item.feed_url).map(|s| s.tags.clone()).unwrap_or_default();
        if let Some(t) = &r.tag { if !tags::effective(e, &feed_tags).iter().any(|x| x.eq_ignore_ascii_case(t)) { return false } }
        if let Some(s) = &r.source {
            let s = s.to_lowercase();
            let title = c.subs.iter().find(|x| x.url == e.item.feed_url).map(|x| x.title.to_lowercase()).unwrap_or_default();
            if !e.item.feed_url.to_lowercase().contains(&s) && !title.contains(&s) { return false }
        }
        if let Some(a) = self.age_secs[i] { if c.now - e.when() >= a { return false } }
        if let Some(g) = r.read_ratio_feed_gt { if ratios.get(&e.item.feed_url).map_or(true, |r| *r <= g) { return false } }
        true
    }

    pub fn apply(&self, e: &Entry, c: &Ctx, ratios: &HashMap<String, f64>, base: f64) -> RuleEffect {
        let mut s = base;
        let mut why = vec![];
        for (i, r) in self.rules.iter().enumerate() {
            if !self.matches(i, e, c, ratios) { continue }
            if r.hide { return RuleEffect::Hide }
            if let Some(a) = r.add { s += a; why.push(format!("rule {} {a:+}", i + 1)) }
            if let Some(m) = r.mul { s *= m; why.push(format!("rule {} ×{m}", i + 1)) }
        }
        RuleEffect::Score(s, why.join(", "))
    }

    /// "Test on feed": how many of the visible items change.
    pub fn test(&self, entries: &[Entry], c: &Ctx) -> TestReport {
        let ratios = crate::rank::feed_read_ratios(entries, c.wpm);
        let mut rep = TestReport { total: entries.len(), ..Default::default() };
        for e in entries {
            match self.apply(e, c, &ratios, 1.0) {
                RuleEffect::Hide => rep.hidden += 1,
                RuleEffect::Score(s, _) if s > 1.0 => rep.boosted += 1,
                RuleEffect::Score(s, _) if s < 1.0 => rep.lowered += 1,
                _ => {}
            }
        }
        rep
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TestReport { pub total: usize, pub hidden: usize, pub boosted: usize, pub lowered: usize }
impl TestReport {
    pub fn changed(&self) -> usize { self.hidden + self.boosted + self.lowered }
    /// "Changes X of Y items: n hidden, n boosted, n halved"
    pub fn summary(&self) -> String { format!("Changes {} of {} items: {} hidden, {} boosted, {} lowered", self.changed(), self.total, self.hidden, self.boosted, self.lowered) }
}

pub fn status_line(src: &str) -> String {
    match RuleSet::parse(src) { Ok(r) => format!("✓ valid · {} rule{}", r.rules.len(), if r.rules.len() == 1 { "" } else { "s" }), Err(e) => e.to_string() }
}
