//! Phase 7 exit-test log: `files/feed-log.csv`, one line per event,
//! `unix_ms,src,event,a,b,c` (src = ui | job). scripts/feed-report.sh reads it.
//! Events:
//!   net,<host>,<kind>,<outcome>      every HTTP request (kind: feed|article|thumb|list|discover)
//!   open,<ms>,<items>,<feeds>        −1 page enter → ranked list ready
//!   frames,<frames>,<ms>,<fps>       one scroll gesture on the list
//!   read,<host>,<secs>               article closed after reading
//!   import,<feeds>,<added>,<ms>      OPML import finished (ok) / import-error,<msg>
//!   browse,open|close                Browse lists sheet (list hosts allowed only inside)
//!   job,start,<screen>,<charging>,<unmetered> / job,end,<fetched>,<new>,<errors>
//! Capped at 512 KB (oldest half dropped). Logging never fails the caller.
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static LOG: Mutex<Option<PathBuf>> = Mutex::new(None);
thread_local! {
    /// "ui" unless this thread is the background job (the job shares the app's process).
    static SRC: std::cell::Cell<&'static str> = const { std::cell::Cell::new("ui") };
}
const CAP: u64 = 512 * 1024;

/// Start logging to `path`; `src` labels events from the calling thread ("ui" or "job").
pub fn init(path: PathBuf, src: &'static str) {
    *LOG.lock().unwrap() = Some(path);
    SRC.with(|s| s.set(src));
}

/// This thread's source label, and setting it on a worker thread (see `engine::fetch_parallel`).
pub fn src() -> &'static str { SRC.with(|s| s.get()) }
pub fn set_src(src: &'static str) { SRC.with(|s| s.set(src)) }

pub fn event(fields: &[&str]) {
    let g = LOG.lock().unwrap();
    let Some(path) = g.as_ref() else { return };
    let src = SRC.with(|s| s.get());
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let line = format!("{ms},{src},{}\n", fields.iter().map(|f| f.replace([',', '\n'], ";")).collect::<Vec<_>>().join(","));
    if std::fs::metadata(path).map(|m| m.len() > CAP).unwrap_or(false) { let _ = trim(path); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = f.write_all(line.as_bytes()); }
}

fn trim(path: &PathBuf) -> std::io::Result<()> {
    let all = std::fs::read(path)?;
    let mut from = all.len() / 2;
    while from < all.len() && all[from] != b'\n' { from += 1 }
    std::fs::write(path, &all[(from + 1).min(all.len())..])
}

pub fn host(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or("").split('@').last().unwrap_or("").to_lowercase()
}

/// Why a request is made; recorded with its host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Feed, Article, Thumb, List, Discover, Preview, Suggest }
impl Kind {
    pub fn as_str(self) -> &'static str {
        match self { Kind::Feed => "feed", Kind::Article => "article", Kind::Thumb => "thumb", Kind::List => "list", Kind::Discover => "discover", Kind::Preview => "preview", Kind::Suggest => "suggest" }
    }
}

/// Per-frame timings collected during a scroll gesture (render start → render end → list paint), ns.
pub static FRAME_T: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static RENDER_START: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static RENDER_NS: Mutex<u64> = Mutex::new(0);

/// Call at the top of the root render; the returned guard records render time when dropped.
pub fn render_begin() -> RenderGuard { *RENDER_START.lock().unwrap() = Some(std::time::Instant::now()); RenderGuard }
pub struct RenderGuard;
impl Drop for RenderGuard {
    fn drop(&mut self) {
        if let Some(t) = *RENDER_START.lock().unwrap() { *RENDER_NS.lock().unwrap() = t.elapsed().as_nanos() as u64 }
    }
}
/// Called from the list's paint hook: (render ns, render-start → paint ns) for this frame.
pub fn painted() {
    let start = *RENDER_START.lock().unwrap();
    if let Some(t) = start {
        let r = *RENDER_NS.lock().unwrap();
        let mut v = FRAME_T.lock().unwrap();
        if v.len() < 4096 { v.push((r, t.elapsed().as_nanos() as u64)) }
    }
}
/// Summarise and clear: "render p50/p90 ms, to-paint p50/p90 ms".
pub fn frame_summary() -> Option<String> {
    let mut v = std::mem::take(&mut *FRAME_T.lock().unwrap());
    if v.is_empty() { return None }
    let pct = |xs: &mut Vec<u64>, p: f64| { xs.sort(); xs[((xs.len() - 1) as f64 * p) as usize] as f64 / 1e6 };
    let mut r: Vec<u64> = v.iter().map(|x| x.0).collect();
    let mut t: Vec<u64> = v.drain(..).map(|x| x.1).collect();
    Some(format!("{:.1};{:.1};{:.1};{:.1}", pct(&mut r, 0.5), pct(&mut r, 0.9), pct(&mut t, 0.5), pct(&mut t, 0.9)))
}
