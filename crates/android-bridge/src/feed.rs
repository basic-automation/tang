//! −1 feed (Phase 7): background refresh job, opening links in Vanadium, sharing,
//! and the metered-network check used for thumbnails.
use std::path::{Path, PathBuf};
use tang_feed::engine::Engine;
use tang_feed::fetch::HttpTransport;

/// The feed store lives in `files/feed/` next to layout.toml.
pub fn dir(files: &Path) -> PathBuf { files.join("feed") }

/// One periodic refresh pass: only due feeds, then prune. Runs on the job's thread.
/// `ctx` = "screen,charging,unmetered" as 0/1 from the job (logged for the exit test).
pub fn job_refresh(files: &Path, ctx: &str) -> Result<usize, String> {
    tang_feed::flog::init(files.join("feed-log.csv"), "job");
    let c: Vec<&str> = ctx.split(',').collect();
    tang_feed::flog::event(&["job", "start", c.first().unwrap_or(&"?"), c.get(1).unwrap_or(&"?"), c.get(2).unwrap_or(&"?")]);
    let mut e = Engine::open(&dir(files)).map_err(|e| e.to_string())?;
    e.read_only_subs = true;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let due = e.due(now, false).map_err(|e| e.to_string())?;
    let fetched = tang_feed::engine::fetch_parallel(&HttpTransport::default(), e.requests(&due), tang_feed::engine::FETCH_WORKERS);
    let r = e.refresh(&tang_feed::engine::Replay::new(fetched), &due, now).map_err(|e| e.to_string())?;
    log::info!("feed job: {} fetched, {} new, {} errors", r.fetched, r.new_items, r.errors.len());
    tang_feed::flog::event(&["job", "end", &r.fetched.to_string(), &r.new_items.to_string(), &r.errors.len().to_string()]);
    // Smart topics: embed what just arrived (this job only runs while charging).
    smart_run(files, "feed-job");
    Ok(r.new_items)
}

/// Smart topics pass: embeds articles without a vector (≤ 2000 / 3 min) when the user opted in
/// and the model is installed. One pass at a time per process (UI, FeedJob and SmartJob share
/// it; a busy pass is skipped, not queued) and the ONNX session is loaded for the pass and dropped after it (kept, it
/// held ~45 MB of native heap in the launcher process all day; reload is ~1 s, hourly at most).
/// Callers decide when: after a refresh while charging, and the hourly SmartJob otherwise.
pub fn smart_run(files: &Path, why: &str) -> Option<tang_feed::smart::Pass> {
    use std::sync::Mutex;
    use tang_feed::smart;
    static EMB: Mutex<Option<tang_feed::smart_ort::OrtEmbedder>> = Mutex::new(None);
    let fd = dir(files);
    if !smart::installed(&fd) { return None }
    let mut store = tang_feed::store::Store::open(&fd.join(tang_feed::engine::DB_FILE)).ok()?;
    if !tang_feed::prefs::Prefs::load(&store).smart_topics { return None }
    let Ok(mut slot) = EMB.try_lock() else { log::info!("smart pass ({why}): another pass is running"); return None };
    if slot.is_none() {
        match tang_feed::smart_ort::OrtEmbedder::load(&smart::dir(&fd)) {
            Ok(e) => *slot = Some(e),
            Err(err) => { log::error!("smart pass ({why}): {err}"); tang_feed::flog::event(&["smart", "error", why, &err]); return None }
        }
    }
    // Lowdown step first (ROADMAP Phase 9): embeds the resume snapshot of today's events, no
    // calendar query here. Shares the session and the 180 s cap with the feed step.
    let cap = std::time::Duration::from_secs(180);
    let t0 = std::time::Instant::now();
    // The Models page: live flag while the pass runs, and one log line per step (counts, times).
    use tang_core::models as mm;
    let _live = mm::start(mm::SMART.id, "Lowdown events");
    let log = |task: &str, items: u64, ms: u64, ok: bool| mm::record(files, &mm::Run { at_ms: mm::now_ms(), model: mm::SMART.id.into(), task: task.into(), why: why.into(), items, ms, ok });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let inputs = tang_feed::lowdown_smart::FeedInputs::load(&store, now);
    match tang_feed::lowdown_smart::run(files, slot.as_mut().unwrap(), &inputs.side(), now, cap) {
        // Counts and time only: never event text (feed-log.csv `cal_embedded, cal_ms`).
        Ok(p) => { log("Lowdown events", p.embedded as u64, p.time.as_millis() as u64, true); tang_feed::flog::event(&["smart", "lowdown", why, &p.embedded.to_string(), &p.time.as_millis().to_string()]) }
        Err(err) => { log("Lowdown events", 0, t0.elapsed().as_millis() as u64, false); log::error!("smart pass ({why}): lowdown step failed"); let _ = err; tang_feed::flog::event(&["smart", "lowdown-error", why]) }
    }
    let _live = mm::start(mm::SMART.id, "Feed stories");
    let t1 = std::time::Instant::now();
    let r = smart::embed_pending(&mut store, slot.as_mut().unwrap(), smart::PASS_LIMIT, cap.saturating_sub(t0.elapsed()));
    *slot = None;
    match &r {
        Ok(p) => log("Feed stories", p.embedded as u64, p.time.as_millis() as u64, true),
        Err(_) => log("Feed stories", 0, t1.elapsed().as_millis() as u64, false),
    }
    match r {
        Ok(p) => {
            if p.embedded > 0 { log::info!("smart pass ({why}): {} embedded, {} left, {:?}", p.embedded, p.left, p.time) }
            tang_feed::flog::event(&["smart", "pass", why, &p.embedded.to_string(), &p.left.to_string(), &p.time.as_millis().to_string()]);
            Some(p)
        }
        Err(err) => { log::error!("smart pass ({why}): {err}"); tang_feed::flog::event(&["smart", "error", why, &err]); None }
    }
}

/// The phone's battery, for the Models page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery { pub level: u8, pub temp_c: Option<f32>, pub plugged: bool }

impl Battery {
    /// Parses `modelsBattery()`: "level\ttenths °C\tplugged".
    pub fn parse(s: &str) -> Option<Self> {
        let mut f = s.split('\t');
        let level = f.next()?.parse().ok()?;
        let temp_c = f.next().and_then(|t| t.parse::<f32>().ok()).map(|t| t / 10.0);
        Some(Battery { level, temp_c, plugged: f.next() == Some("1") })
    }
}

#[cfg(target_os = "android")]
pub use jni_calls::*;

#[cfg(not(target_os = "android"))]
mod desktop {
    pub fn configure_job(_on: bool) {}
    pub fn configure_smart_job(_on: bool) {}
    /// Desktop: treated as plugged in, so passes run on demand.
    pub fn charging() -> bool { true }
    /// Desktop: no battery to read.
    pub fn battery() -> Option<super::Battery> { None }
    pub fn open_url(url: &str, _vanadium: bool) -> bool { crate::host::record(format!("open url {url}")); true }
    pub fn share_text(_subject: &str, _text: &str) -> bool { true }
    pub fn unmetered() -> bool { true }
    pub fn pick_document(_tag: &str) {}
    pub fn take_document() -> Option<(String, String)> { None }
}
#[cfg(not(target_os = "android"))]
pub use desktop::*;

#[cfg(target_os = "android")]
mod jni_calls {
    use crate::refs::call_bridge;
    use jni::objects::JValue;

    /// Schedule (charging + unmetered, ≥ 2 h, persisted) or cancel the refresh job.
    pub fn configure_job(on: bool) {
        let _ = call_bridge("feedConfigure", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("feedConfigure"), jni::jni_sig!("(Z)V"), &[JValue::Bool(on)]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("feedConfigure: {e}"));
    }

    /// Schedule (hourly, battery not low, persisted) or cancel the smart-topics job.
    pub fn configure_smart_job(on: bool) {
        let _ = call_bridge("smartConfigure", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("smartConfigure"), jni::jni_sig!("(Z)V"), &[JValue::Bool(on)]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("smartConfigure: {e}"));
    }

    /// Battery level, temperature and plug state (Models page).
    pub fn battery() -> Option<super::Battery> {
        let s = call_bridge("modelsBattery", |env, cls| {
            let v = env.call_static_method(cls, jni::jni_str!("modelsBattery"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            Ok(crate::refs::jstring(env, v))
        }).ok()?;
        super::Battery::parse(&s)
    }

    /// Plugged in (a full battery that paused charging still counts).
    pub fn charging() -> bool {
        call_bridge("feedCharging", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("feedCharging"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or(false)
    }

    /// ACTION_VIEW, preferring Vanadium when `vanadium` (Custom Tabs not used).
    pub fn open_url(url: &str, vanadium: bool) -> bool {
        call_bridge("feedOpenUrl", |env, cls| {
            let u = env.new_string(url).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("feedOpenUrl"), jni::jni_sig!("(Ljava/lang/String;Z)Z"), &[JValue::Object(&u), JValue::Bool(vanadium)])
                .and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or_else(|e| { log::error!("feedOpenUrl: {e}"); false })
    }

    pub fn share_text(subject: &str, text: &str) -> bool {
        call_bridge("feedShare", |env, cls| {
            let s = env.new_string(subject).map_err(|e| e.to_string())?;
            let t = env.new_string(text).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("feedShare"), jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Z"), &[JValue::Object(&s), JValue::Object(&t)])
                .and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or(false)
    }

    /// SAF ACTION_OPEN_DOCUMENT; the text comes back through [`take_document`].
    pub fn pick_document(tag: &str) {
        let _ = call_bridge("feedPick", |env, cls| {
            let t = env.new_string(tag).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("feedPick"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&t)]).map(|_| ()).map_err(|e| e.to_string())
        }).map_err(|e| log::error!("feedPick: {e}"));
    }

    /// (tag, text) of a finished pick, once.
    pub fn take_document() -> Option<(String, String)> {
        let s = call_bridge("feedTakeDocument", |env, cls| {
            let v = env.call_static_method(cls, jni::jni_str!("feedTakeDocument"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            Ok(crate::refs::jstring(env, v))
        }).ok()?;
        let (tag, text) = s.split_once('\n')?;
        Some((tag.to_string(), text.to_string()))
    }

    pub fn unmetered() -> bool {
        call_bridge("feedUnmetered", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("feedUnmetered"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or(false)
    }
}

#[cfg(test)]
mod battery_tests {
    use super::Battery;
    #[test]
    fn parses_bridge_string() {
        assert_eq!(Battery::parse("78\t312\t1"), Some(Battery { level: 78, temp_c: Some(31.2), plugged: true }));
        assert_eq!(Battery::parse("50\t\t0"), Some(Battery { level: 50, temp_c: None, plugged: false }));
        assert_eq!(Battery::parse(""), None);
    }
}
