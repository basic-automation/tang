//! Lowdown scoring script (ROADMAP Phase 9, decision 7): one Rhai `fn score(item, hour)` re-scores
//! every candidate `lowdown::rank` built, for the current hour.
//!
//! Same sandbox as the feed scripts (`tang_feed::script`): Rhai with `no_module` + `no_time`, no
//! `eval`, `print`/`debug` go nowhere, and each item gets its own [`MAX_OPS`] budget. The only clock
//! a script sees is the `hour` argument.
//!
//! `item` is a map: `kind` ("NextUp", "Now", "LeaveBy", "DayBrief", "Between", "Tomorrow", "AllDay",
//! "Clash", "Related", "Alarm", "Battery", "WeatherTurn", "Date"), `source` ("calendar", "alarm",
//! "battery", "weather", "feed", "date"), `t_until` (minutes until it starts, or `()` when timing
//! doesn't apply), `adj` (seen penalty × smart bonus, 1.0 when neither applies), and the built-in
//! table's own `base`, `urgency` and `moment` for reference. No event or notification text goes in.
//!
//! Any compile error, runtime error, non-number or op overrun → the whole pass uses the built-in
//! table ([`ScriptRun::fallback`] says why; callers log only that it happened, never item text).
//! Returning `()` drops the candidate.
use crate::lowdown::{CandidateKind, Candidate};
use rhai::{Dynamic, Engine, Map, Scope, AST};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub const MAX_OPS: u64 = 20_000;

/// The shipped script: the built-in score table (`lowdown::SCORE_TABLE`) written out in Rhai.
/// `crates/core/tests/lowdown_day.rs` checks it ranks every fixture day exactly like `rank()`.
pub const DEFAULT_SCRIPT: &str = r#"// score(item, hour) runs once per Lowdown candidate. Bigger = higher; () hides it.
// item: kind · source · t_until (min, or ()) · adj · base · urgency · moment
fn base(k) {
    switch k {
        "Now" => 110.0, "NextUp" => 100.0, "LeaveBy" => 90.0, "Clash" => 70.0,
        "DayBrief" => 50.0, "Alarm" => 45.0, "Between" => 40.0, "Related" => 35.0,
        "Tomorrow" => 30.0, "Battery" => 25.0, "AllDay" => 20.0, "WeatherTurn" => 15.0,
        "Date" => 10.0, _ => 0.0
    }
}
// Ramps up inside 90 min, peaks at the start, gone 10 min in.
fn urgency(t) {
    if t == () { return 1.0; }
    if t < -10 { return 0.0; }
    if t <= 0 { return 1.0; }
    if t >= 90 { return 0.0; }
    1.0 - (t.to_float() / 90.0)
}
fn moment(h) {
    if h >= 5 && h < 12 { 1.0 } else if h >= 12 && h < 18 { 0.8 } else if h >= 18 && h < 22 { 0.5 } else { 0.3 }
}
fn score(item, hour) {
    base(item.kind) * urgency(item.t_until) * moment(hour) * item.adj
}
"#;

#[derive(Debug, Clone, PartialEq)]
pub struct ScriptError { pub line: Option<usize>, pub msg: String }
impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.line { Some(l) => write!(f, "line {l}: {}", self.msg), None => write!(f, "{}", self.msg) }
    }
}

/// One scored pass. `fallback` is set when the built-in table was used instead.
#[derive(Debug, Clone)]
pub struct ScriptRun { pub ranked: Vec<Candidate>, pub fallback: Option<ScriptError> }

pub struct Script { engine: Engine, ast: AST, ops: Arc<AtomicU64> }

fn source(k: CandidateKind) -> &'static str {
    match k {
        CandidateKind::Alarm => "alarm",
        CandidateKind::Battery => "battery",
        CandidateKind::WeatherTurn => "weather",
        CandidateKind::Related => "feed",
        CandidateKind::Date => "date",
        _ => "calendar",
    }
}

impl Script {
    pub fn compile(src: &str) -> Result<Self, ScriptError> {
        let ops = Arc::new(AtomicU64::new(0));
        let mut engine = Engine::new();
        engine.set_max_operations(MAX_OPS)
            .set_max_call_levels(32).set_max_expr_depths(64, 32)
            .set_max_string_size(10_000).set_max_array_size(1_000).set_max_map_size(100)
            .on_print(|_| {}).on_debug(|_, _, _| {});
        let o = ops.clone();
        engine.on_progress(move |n| { o.store(n, Ordering::Relaxed); None });
        engine.disable_symbol("eval");
        let ast = engine.compile(src).map_err(|e| ScriptError { line: e.position().line(), msg: e.err_type().to_string() })?;
        if !ast.iter_functions().any(|f| f.name == "score" && f.params.len() == 2) {
            return Err(ScriptError { line: None, msg: "needs fn score(item, hour)".into() });
        }
        Ok(Self { engine, ast, ops })
    }

    fn item(c: &Candidate) -> Map {
        let mut m = Map::new();
        m.insert("kind".into(), c.kind.name().into());
        m.insert("source".into(), source(c.kind).into());
        m.insert("t_until".into(), c.feat.t_until.map_or(Dynamic::UNIT, Dynamic::from));
        m.insert("adj".into(), c.feat.adj.into());
        m.insert("base".into(), c.feat.base.into());
        m.insert("urgency".into(), c.feat.urgency.into());
        m.insert("moment".into(), c.feat.moment.into());
        m
    }

    /// Score one candidate: Some(score), None = hide.
    pub fn score(&self, c: &Candidate, hour: i64) -> Result<Option<f64>, ScriptError> {
        self.ops.store(0, Ordering::Relaxed);
        let r = self.engine.call_fn::<Dynamic>(&mut Scope::new(), &self.ast, "score", (Dynamic::from_map(Self::item(c)), hour));
        match r {
            Ok(d) if d.is_unit() => Ok(None),
            Ok(d) => match d.as_float().ok().or_else(|| d.as_int().ok().map(|i| i as f64)) {
                Some(f) if f.is_finite() => Ok(Some(f)),
                Some(_) => Err(ScriptError { line: None, msg: "score isn't a finite number".into() }),
                None => Err(ScriptError { line: None, msg: format!("score returned {}, not a number", d.type_name()) }),
            },
            Err(e) => Err(match *e {
                rhai::EvalAltResult::ErrorTooManyOperations(p) => ScriptError { line: p.line(), msg: format!("over the {MAX_OPS}-op limit") },
                ref e => { let s = e.to_string(); ScriptError { line: e.position().line(), msg: s.split(" (line ").next().unwrap_or(&s).to_string() } }
            }),
        }
    }

    /// Re-score `built_in` (the output of `lowdown::rank`) and sort it. Any error → `built_in` as is.
    pub fn rank(&self, built_in: Vec<Candidate>, hour: i64) -> ScriptRun {
        let mut out = Vec::with_capacity(built_in.len());
        for c in &built_in {
            match self.score(c, hour) {
                Ok(Some(s)) => { let mut c = c.clone(); c.score = s; out.push(c) }
                Ok(None) => {}
                Err(e) => return ScriptRun { ranked: built_in, fallback: Some(e) },
            }
        }
        // Stable sort, same as rank(): ties keep the built-in order.
        out.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        ScriptRun { ranked: out, fallback: None }
    }
}

/// Rank with an optional user script; `None` or a script that won't compile → built-in table.
/// The editor's status line: "✓ legit · fn score(item, hour)" or the compile error ("line 3: …").
pub fn status_line(src: &str) -> String {
    match Script::compile(src) { Ok(_) => "✓ legit · fn score(item, hour)".into(), Err(e) => e.to_string() }
}

/// Where a user's ranking script lives (`files/`); absent = the built-in table.
pub const SCRIPT_FILE: &str = "lowdown-script.rhai";

pub fn rank_with(src: Option<&str>, f: &crate::lowdown::Facts, s: &crate::lowdown::Signals) -> ScriptRun {
    let built_in = crate::lowdown::rank(f, s);
    let Some(src) = src else { return ScriptRun { ranked: built_in, fallback: None } };
    match Script::compile(src) {
        Ok(sc) => sc.rank(built_in, f.now.secs.div_euclid(3600).rem_euclid(24)),
        Err(e) => ScriptRun { ranked: built_in, fallback: Some(e) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lowdown::{tests::base_facts, Event, Facts, Instant, SelfStatus, Signals};

    fn day() -> Facts {
        let mut f = base_facts();
        let s = f.now.secs + 30 * 60;
        f.day = vec![Event { title: "Standup".into(), start: Instant { secs: s }, end: Some(Instant { secs: s + 900 }), id: 7, time_range: "x".into(), location: Some("Room 3".into()), colour: None, all_day: false, calendar_id: "dev-1".into(), self_status: SelfStatus::Accepted }];
        f
    }

    #[test]
    fn default_script_compiles_and_matches() {
        let f = day();
        let r = rank_with(Some(DEFAULT_SCRIPT), &f, &Signals::default());
        assert!(r.fallback.is_none());
        assert_eq!(r.ranked, crate::lowdown::rank(&f, &Signals::default()));
    }

    #[test]
    fn broken_script_falls_back_silently() {
        let f = day();
        let want = crate::lowdown::rank(&f, &Signals::default());
        for bad in ["fn score(item, hour) { item.nope.x }", "fn score(a, h) { \"x\" }", "fn score(a, h) { loop {} }", "fn nope() {}", "fn score(a, h) {"] {
            let r = rank_with(Some(bad), &f, &Signals::default());
            assert!(r.fallback.is_some(), "{bad}");
            assert_eq!(r.ranked, want, "{bad}");
        }
    }

    #[test]
    fn script_can_reorder_and_hide() {
        let f = day();
        let r = rank_with(Some(r#"fn score(i, h) { if i.kind == "NextUp" { () } else { 1.0 } }"#), &f, &Signals::default());
        assert!(r.fallback.is_none());
        assert!(r.ranked.iter().all(|c| c.kind != CandidateKind::NextUp));
    }

    #[test]
    fn editor_status_line() {
        assert!(super::status_line(super::DEFAULT_SCRIPT).starts_with('✓'));
        assert!(super::status_line("fn score(item, hour) { 1 +").starts_with("line "), "{}", super::status_line("fn score(item, hour) { 1 +"));
    }
}
