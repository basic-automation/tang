//! "Bring your own, level 3": a Rhai `fn score(a, me)` per article.
//!
//! Sandbox: Rhai is built with `no_module` + `no_time`, so a script can't import, read files,
//! open sockets or read a clock; `print`/`debug` go nowhere. The only time it sees is `hour()`,
//! the local hour the caller passes in. Each article gets its own 50 000-operation budget.
//!
//! ```rhai
//! fn score(a, me) {
//!     let s = me.recency + me.weight("rust") * 0.3;
//!     if a.words > 3000 && hour() < 18 { s -= 0.5 }   // long reads after work
//!     s
//! }
//! ```
//! `a`: `title`, `words`, `tags` (array), `feed` (title), `age` (hours, float), `read`, `link`.
//! `me`: `recency` (0..1, the For-you decay), `read_ratio` (your finish rate for this feed, 0.5
//! when unknown), `weight(tag)` (−3 … +3), `priority` (feed priority −2 … +2).
//! Returning `()` hides the article; any other non-number is an error.
use crate::rank::{self, Ctx, Ranked, Term, Why, RECENCY_HALF_LIFE_H};
use crate::store::Entry;
use crate::tags::{self, TagWeights};
use rhai::{Array, Dynamic, Engine, EvalAltResult, Map, Scope, AST};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const MAX_OPS: u64 = 50_000;

pub const TEMPLATE: &str = r#"// score(a, me) runs once per article. Bigger = higher.
// a:  title · words · tags · feed · age (hours) · read · link
// me: recency · read_ratio · priority · weight("tag")
// hour() = local hour, 0–23. Return () to hide an article.
fn score(a, me) {
    let s = me.recency;
    for t in a.tags { s += me.weight(t) * 0.25; }
    s += (me.read_ratio - 0.5) * 0.6;
    if a.words > 3000 && hour() < 18 { s -= 0.4; }
    s
}
"#;

#[derive(Clone)]
struct Me { recency: f64, read_ratio: f64, priority: i64, weights: Arc<TagWeights> }

pub struct Script { engine: Engine, ast: AST, ops: Arc<AtomicU64> }

#[derive(Debug, Clone, PartialEq)]
pub struct ScriptError { pub line: Option<usize>, pub msg: String }
impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.line { Some(l) => write!(f, "line {l}: {}", self.msg), None => write!(f, "{}", self.msg) }
    }
}

fn err_of(e: &EvalAltResult) -> ScriptError {
    let line = e.position().line();
    let msg = match e {
        EvalAltResult::ErrorTooManyOperations(_) => format!("over the {MAX_OPS}-op limit"),
        _ => { let s = e.to_string(); s.split(" (line ").next().unwrap_or(&s).to_string() }
    };
    ScriptError { line, msg }
}

/// One article's result ("Test on").
#[derive(Debug, Clone, PartialEq)]
pub struct Trial { pub score: Option<f64>, pub ops: u64, pub time: Duration }

/// A whole-feed run: the ranked list, or why it fell back to For you.
pub struct FeedRun { pub ranked: Vec<Ranked>, pub fallback: Option<ScriptError>, pub time: Duration, pub max_ops: u64 }

impl Script {
    /// `hour`: local hour 0–23, the only clock a script sees.
    pub fn compile(src: &str, hour: i64) -> Result<Self, ScriptError> {
        let ops = Arc::new(AtomicU64::new(0));
        let mut engine = Engine::new();
        engine.set_max_operations(MAX_OPS)
            .set_max_call_levels(32).set_max_expr_depths(64, 32)
            .set_max_string_size(10_000).set_max_array_size(10_000).set_max_map_size(1_000)
            .on_print(|_| {}).on_debug(|_, _, _| {});
        let o = ops.clone();
        engine.on_progress(move |n| { o.store(n, Ordering::Relaxed); None });
        engine.disable_symbol("eval");
        engine.register_fn("hour", move || hour);
        engine.register_type_with_name::<Me>("Me")
            .register_get("recency", |m: &mut Me| m.recency)
            .register_get("read_ratio", |m: &mut Me| m.read_ratio)
            .register_get("priority", |m: &mut Me| m.priority)
            .register_fn("weight", |m: &mut Me, t: &str| m.weights.get(t) as i64);
        let ast = engine.compile(src).map_err(|e| ScriptError { line: e.position().line(), msg: e.err_type().to_string() })?;
        if !ast.iter_functions().any(|f| f.name == "score" && f.params.len() == 2) {
            return Err(ScriptError { line: None, msg: "needs fn score(a, me)".into() });
        }
        Ok(Self { engine, ast, ops })
    }

    fn args(e: &Entry, c: &Ctx, ratios: &HashMap<String, f64>, weights: &Arc<TagWeights>) -> (Map, Me) {
        let sub = c.subs.iter().find(|s| s.url == e.item.feed_url);
        let feed_tags = sub.map(|s| s.tags.clone()).unwrap_or_default();
        let age_h = ((c.now - e.when()).max(0)) as f64 / 3600.0;
        let mut a = Map::new();
        a.insert("title".into(), e.item.title.clone().into());
        a.insert("words".into(), (e.item.words as i64).into());
        a.insert("tags".into(), tags::effective(e, &feed_tags).into_iter().map(Dynamic::from).collect::<Array>().into());
        a.insert("feed".into(), sub.map_or_else(|| e.item.feed_url.clone(), |s| s.title.clone()).into());
        a.insert("age".into(), age_h.into());
        a.insert("read".into(), e.read.into());
        a.insert("link".into(), e.item.link.clone().unwrap_or_default().into());
        let me = Me {
            recency: 0.5f64.powf(age_h / RECENCY_HALF_LIFE_H),
            read_ratio: ratios.get(&e.item.feed_url).copied().unwrap_or(0.5),
            priority: sub.map_or(0, |s| s.priority) as i64,
            weights: weights.clone(),
        };
        (a, me)
    }

    /// One call: Some(score), None = hide; plus operations used.
    fn run(&self, a: Map, me: Me) -> (Result<Option<f64>, ScriptError>, u64) {
        self.ops.store(0, Ordering::Relaxed);
        let r = self.engine.call_fn::<Dynamic>(&mut Scope::new(), &self.ast, "score", (Dynamic::from_map(a), Dynamic::from(me)));
        let ops = self.ops.load(Ordering::Relaxed);
        let out = match r {
            Ok(d) if d.is_unit() => Ok(None),
            Ok(d) => match d.as_float().ok().or_else(|| d.as_int().ok().map(|i| i as f64)) {
                Some(f) if f.is_finite() => Ok(Some(f)),
                Some(_) => Err(ScriptError { line: None, msg: "score isn't a finite number".into() }),
                None => Err(ScriptError { line: None, msg: format!("score returned {}, not a number", d.type_name()) }),
            },
            Err(e) => Err(err_of(&e)),
        };
        (out, ops)
    }

    /// "Test on" one article. `all` gives the feed's read ratios their real context.
    pub fn trial(&self, e: &Entry, all: &[Entry], c: &Ctx) -> Result<Trial, ScriptError> {
        let ratios = rank::feed_read_ratios(all, c.wpm);
        let (a, me) = Self::args(e, c, &ratios, &Arc::new(c.tag_weights.clone()));
        let t0 = Instant::now();
        let (r, ops) = self.run(a, me);
        Ok(Trial { score: r?, ops, time: t0.elapsed() })
    }

    /// Score every visible article. Any error or op overrun → the whole feed falls back to For you,
    /// with the reason, so one bad article never leaves a half-scripted list.
    pub fn rank(&self, entries: &[Entry], c: &Ctx) -> FeedRun {
        let t0 = Instant::now();
        let ratios = rank::feed_read_ratios(entries, c.wpm);
        let w = Arc::new(c.tag_weights.clone());
        let mut kept: Vec<(&Entry, f64, u64)> = vec![];
        let mut max_ops = 0;
        for e in rank::visible(entries, c) {
            let (a, me) = Self::args(e, c, &ratios, &w);
            let (r, ops) = self.run(a, me);
            max_ops = max_ops.max(ops);
            match r {
                Ok(Some(s)) => kept.push((e, s, ops)),
                Ok(None) => {}
                Err(mut err) => {
                    err.msg = format!("{} on “{}”", err.msg, e.item.title);
                    let ranked = match rank::rank(entries, &rank::Algorithm::ForYou, c, None) { rank::Output::List(v) => v, _ => vec![] };
                    return FeedRun { ranked, fallback: Some(err), time: t0.elapsed(), max_ops };
                }
            }
        }
        kept.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(b.0.when().cmp(&a.0.when())).then(a.0.item.key.cmp(&b.0.item.key)));
        let ranked = kept.into_iter().enumerate().map(|(i, (e, s, ops))| Ranked {
            entry: e.clone(),
            why: Some(Why { terms: vec![Term { name: "Script", reason: format!("score(a, me) · {ops} ops"), value: s }], total: s, rank: i + 1 }),
        }).collect();
        FeedRun { ranked, fallback: None, time: t0.elapsed(), max_ops }
    }
}

pub fn status_line(src: &str) -> String {
    match Script::compile(src, 12) { Ok(_) => "✓ legit · fn score(a, me)".into(), Err(e) => e.to_string() }
}
