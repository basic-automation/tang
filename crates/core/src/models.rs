//! On-device models: the run log and the live "running now" flag the Models page reads.
//!
//! `files/model-runs.csv`, one line per finished run:
//! `unix_ms,model,task,why,items,ms,ok`. Counts and times only, never content.
//! Capped at 64 KB (the oldest half is dropped). Writing never fails the caller.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const FILE: &str = "model-runs.csv";
const CAP: u64 = 64 * 1024;

/// A model Tang can run on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Key in the run log.
    pub id: &'static str,
    pub name: &'static str,
    /// What it does for the user.
    pub role: &'static str,
}

/// Smart topics: the sentence embedder behind the Feed's smart sort and the Lowdown.
pub const SMART: Model = Model { id: "smart", name: "MiniLM L6", role: "Smart topics" };

/// One finished run.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub at_ms: i64,
    pub model: String,
    pub task: String,
    pub why: String,
    pub items: u64,
    pub ms: u64,
    pub ok: bool,
}

impl Run {
    /// Items per second (0 when it took no time).
    pub fn rate(&self) -> f64 {
        if self.ms == 0 { 0.0 } else { self.items as f64 * 1000.0 / self.ms as f64 }
    }
}

/// What is running right now: (model id, task, started unix ms).
static LIVE: Mutex<Option<(&'static str, &'static str, i64)>> = Mutex::new(None);

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Marks a run as started; the guard clears it when dropped.
pub fn start(model: &'static str, task: &'static str) -> LiveGuard {
    *LIVE.lock().unwrap() = Some((model, task, now_ms()));
    LiveGuard
}

pub struct LiveGuard;
impl Drop for LiveGuard {
    fn drop(&mut self) { *LIVE.lock().unwrap() = None; }
}

pub fn live() -> Option<(&'static str, &'static str, i64)> { *LIVE.lock().unwrap() }

pub fn path(files: &Path) -> PathBuf { files.join(FILE) }

/// Appends one run.
pub fn record(files: &Path, r: &Run) {
    let p = path(files);
    if std::fs::metadata(&p).map(|m| m.len() > CAP).unwrap_or(false) { let _ = trim(&p); }
    let clean = |s: &str| s.replace([',', '\n'], ";");
    let line = format!("{},{},{},{},{},{},{}\n", r.at_ms, clean(&r.model), clean(&r.task), clean(&r.why), r.items, r.ms, r.ok as u8);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) { let _ = f.write_all(line.as_bytes()); }
}

fn trim(p: &Path) -> std::io::Result<()> {
    let all = std::fs::read(p)?;
    let mut from = all.len() / 2;
    while from < all.len() && all[from] != b'\n' { from += 1; }
    std::fs::write(p, &all[(from + 1).min(all.len())..])
}

pub fn parse(src: &str) -> Vec<Run> {
    src.lines().filter_map(|l| {
        let f: Vec<&str> = l.split(',').collect();
        if f.len() != 7 { return None; }
        Some(Run { at_ms: f[0].parse().ok()?, model: f[1].into(), task: f[2].into(), why: f[3].into(), items: f[4].parse().ok()?, ms: f[5].parse().ok()?, ok: f[6] == "1" })
    }).collect()
}

/// All runs, oldest first.
pub fn load(files: &Path) -> Vec<Run> {
    std::fs::read_to_string(path(files)).map(|s| parse(&s)).unwrap_or_default()
}

/// Totals over runs in `[from_ms, to_ms)`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals { pub runs: u64, pub items: u64, pub ms: u64 }

pub fn totals(runs: &[Run], from_ms: i64, to_ms: i64) -> Totals {
    runs.iter().filter(|r| r.at_ms >= from_ms && r.at_ms < to_ms).fold(Totals::default(), |t, r| Totals { runs: t.runs + 1, items: t.items + r.items, ms: t.ms + r.ms })
}

/// Runs per local day for the last `days` days ending today (oldest first).
/// `day_of` maps unix ms to a local day number (the caller owns the time zone).
pub fn per_day(runs: &[Run], today: i64, days: usize, day_of: impl Fn(i64) -> i64) -> Vec<u32> {
    let mut v = vec![0u32; days];
    for r in runs {
        let back = today - day_of(r.at_ms);
        if back >= 0 && (back as usize) < days { v[days - 1 - back as usize] += 1; }
    }
    v
}

// ---- Phone readings (Tang's own process; work on Android and Linux) ----

/// Tang's CPU time so far (utime + stime) in clock ticks, from /proc/self/stat.
pub fn cpu_ticks() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split(' ').collect();
    // After the name: state is field 3, utime 14, stime 15 (1-based in proc(5)).
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

/// Tang's resident memory, bytes.
pub fn rss_bytes() -> Option<u64> { kb_field(&std::fs::read_to_string("/proc/self/status").ok()?, "VmRSS:") }

/// The phone's total memory, bytes.
pub fn mem_total_bytes() -> Option<u64> { kb_field(&std::fs::read_to_string("/proc/meminfo").ok()?, "MemTotal:") }

fn kb_field(s: &str, key: &str) -> Option<u64> {
    s.lines().find(|l| l.starts_with(key))?.split_whitespace().nth(1)?.parse::<u64>().ok().map(|k| k * 1024)
}

pub fn cores() -> usize { std::thread::available_parallelism().map_or(1, |n| n.get()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn run(at: i64, items: u64, ms: u64) -> Run { Run { at_ms: at, model: "smart".into(), task: "feed".into(), why: "job".into(), items, ms, ok: true } }

    #[test]
    fn record_then_load_round_trips() {
        let d = std::env::temp_dir().join(format!("tang-models-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let _ = std::fs::remove_file(path(&d));
        let mut r = run(1000, 38, 900);
        r.why = "a,b".into();
        record(&d, &r);
        record(&d, &run(2000, 0, 5));
        let got = load(&d);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].why, "a;b");
        assert_eq!(got[0].items, 38);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn parse_skips_bad_lines() {
        assert_eq!(parse("x\n1,smart,feed,job,3,10,1\n1,2\n").len(), 1);
    }

    #[test]
    fn rate_and_totals() {
        assert_eq!(run(0, 38, 1000).rate(), 38.0);
        assert_eq!(run(0, 5, 0).rate(), 0.0);
        let rs = [run(10, 2, 100), run(20, 3, 200), run(30, 4, 300)];
        assert_eq!(totals(&rs, 15, 31), Totals { runs: 2, items: 7, ms: 500 });
    }

    #[test]
    fn per_day_buckets_oldest_first() {
        let rs = [run(0, 1, 1), run(86_400_000, 1, 1), run(86_400_001, 1, 1), run(-86_400_000 * 9, 1, 1)];
        let day = |ms: i64| ms.div_euclid(86_400_000);
        assert_eq!(per_day(&rs, 1, 3, day), vec![0, 1, 2]);
    }

    #[test]
    fn live_guard_clears() {
        { let _g = start("smart", "feed"); assert!(live().is_some()); }
        assert!(live().is_none());
    }

    #[test]
    fn proc_readings_on_linux() {
        assert!(cpu_ticks().is_some());
        assert!(rss_bytes().unwrap() > 0);
        assert!(mem_total_bytes().unwrap() > rss_bytes().unwrap());
    }
}
