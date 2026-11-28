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
    // Smart topics: embed new articles. This job only runs while charging (+ unmetered).
    if tang_feed::prefs::Prefs::load(&e.store).smart_topics && tang_feed::smart::installed(&dir(files)) {
        match smart_pass(&mut e, &dir(files)) {
            Ok(p) => {
                log::info!("smart pass: {} embedded, {} left, {:?}", p.embedded, p.left, p.time);
                tang_feed::flog::event(&["smart", "pass", &p.embedded.to_string(), &p.left.to_string(), &p.time.as_millis().to_string()]);
            }
            Err(err) => { log::error!("smart pass: {err}"); tang_feed::flog::event(&["smart", "error", &err]); }
        }
    }
    Ok(r.new_items)
}

/// One embedding pass, capped at 2000 articles / 3 minutes (a fresh library catches up over several charges).
fn smart_pass(e: &mut Engine, feed_dir: &Path) -> Result<tang_feed::smart::Pass, String> {
    use tang_feed::smart;
    let mut emb = tang_feed::smart_ort::OrtEmbedder::load(&smart::dir(feed_dir))?;
    smart::embed_pending(&mut e.store, &mut emb, smart::PASS_LIMIT, std::time::Duration::from_secs(180))
}

#[cfg(target_os = "android")]
pub use jni_calls::*;

#[cfg(not(target_os = "android"))]
mod desktop {
    pub fn configure_job(_on: bool) {}
    pub fn open_url(url: &str, _vanadium: bool) -> bool { log::info!("open {url}"); true }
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
