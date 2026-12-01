//! In-app memory soak (Phase 8): entering the Feed starts a 60-minute
//! recording if none is running; leaving the Feed stops it (the CSV ends
//! with a `# stopped` line), so only a full hour on the Feed counts. Every minute it samples this process's
//! /proc/self/smaps_rollup (Pss, Pss_Anon = Tang's heaps, Pss_File) into
//! files/mem-soak/<start>.csv, so normal daily use yields 1 h growth runs
//! without the phone sitting still. Pull: `adb exec-out run-as
//! dev.physics515.tang tar c files/mem-soak | tar x`.
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
const MINUTES: u64 = 60;

fn rollup() -> Option<(u64, u64, u64)> {
    let s = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok());
    Some((get("Pss:")?, get("Pss_Anon:").unwrap_or(0), get("Pss_File:").unwrap_or(0)))
}

/// Start a run unless one is going. Cheap: one atomic check when busy.
pub fn feed_entered() {
    STOP.store(false, Ordering::Release);
    if RUNNING.swap(true, Ordering::AcqRel) { return }
    std::thread::Builder::new().name("mem-soak".into()).spawn(|| {
        let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let dir = tang_android_bridge::actions::files_dir().join("mem-soak");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{start}.csv"));
        let mut first = None;
        if let Ok(mut f) = std::fs::File::create(&path) {
            let _ = writeln!(f, "minute,pss_kb,pss_anon_kb,pss_file_kb");
            for m in 0..=MINUTES {
                if let Some((p, a, fl)) = rollup() {
                    let _ = writeln!(f, "{m},{p},{a},{fl}");
                    // Growth is judged after a 5-minute warm-up (caches fill on entry).
                    if m == 5 { first = Some(a) }
                    if m == MINUTES {
                        let g = first.map(|a0| a as i64 - a0 as i64).unwrap_or(0);
                        let _ = writeln!(f, "# anon growth 5..60 min: {g} kB");
                        log::info!("mem-soak done: anon growth {g} kB ({})", path.display());
                    }
                }
                if m < MINUTES {
                    // Sleep a minute in 1 s steps so leaving the Feed stops promptly.
                    let mut stopped = false;
                    for _ in 0..60 {
                        if STOP.load(Ordering::Acquire) { stopped = true; break }
                        std::thread::sleep(std::time::Duration::from_secs(1));
                    }
                    if stopped { let _ = writeln!(f, "# stopped at minute {m}: left the Feed"); break }
                }
            }
        }
        RUNNING.store(false, Ordering::Release);
    }).ok();
}

/// Leaving the Feed ends the run in progress.
pub fn feed_left() { STOP.store(true, Ordering::Release); }
