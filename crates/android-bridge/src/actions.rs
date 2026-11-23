//! Things the user does to apps, plus app directories.

use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::JValue;

use crate::refs::{call_bridge, jstring, Result};
use crate::RawApp;

fn string_call(name: &'static str) -> Result<String> {
    call_bridge(name, |env, cls| {
        let n = jni::strings::JNIString::from(name);
        let v = env
            .call_static_method(cls, &n, jni::jni_sig!("()Ljava/lang/String;"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, v))
    })
}

static FILES: OnceLock<PathBuf> = OnceLock::new();
static CACHE: OnceLock<PathBuf> = OnceLock::new();

pub fn files_dir() -> PathBuf {
    FILES.get_or_init(|| string_call("filesDir").map(PathBuf::from).unwrap_or_else(|e| {
        log::error!("filesDir: {e}");
        PathBuf::from("/data/data/dev.physics515.launcher/files")
    })).clone()
}

pub fn cache_dir() -> PathBuf {
    CACHE.get_or_init(|| string_call("cacheDir").map(PathBuf::from).unwrap_or_else(|e| {
        log::error!("cacheDir: {e}");
        PathBuf::from("/data/data/dev.physics515.launcher/cache")
    })).clone()
}

pub fn my_serial() -> u64 {
    call_bridge("mySerial", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("mySerial"), jni::jni_sig!("()J"), &[])
            .and_then(|v| v.j())
            .map(|v| v as u64)
            .map_err(|e| e.to_string())
    })
    .unwrap_or(0)
}

/// Start the app's main activity, animating from `bounds` (l, t, r, b; physical px).
pub fn launch(app: &RawApp, bounds: [i32; 4]) -> bool {
    let r = call_bridge("launch", |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let c = env.new_string(&app.cls).map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("launch"),
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;IIII)Z"),
            &[
                JValue::Long(app.serial as i64),
                JValue::Object(&p),
                JValue::Object(&c),
                JValue::Int(bounds[0]),
                JValue::Int(bounds[1]),
                JValue::Int(bounds[2]),
                JValue::Int(bounds[3]),
            ],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    });
    match r {
        Ok(ok) => ok,
        Err(e) => {
            log::error!("launch {}: {e}", app.pkg);
            false
        }
    }
}

fn app_call(name: &'static str, app: &RawApp) {
    let r = call_bridge(name, |env, cls| {
        let p = env.new_string(&app.pkg).map_err(|e| e.to_string())?;
        let c = env.new_string(&app.cls).map_err(|e| e.to_string())?;
        let n = jni::strings::JNIString::from(name);
        env.call_static_method(
            cls,
            &n,
            jni::jni_sig!("(JLjava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Long(app.serial as i64), JValue::Object(&p), JValue::Object(&c)],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    });
    if let Err(e) = r {
        log::error!("{name} {}: {e}", app.pkg);
    }
}

pub fn app_info(app: &RawApp) {
    app_call("appInfo", app)
}

pub fn uninstall(app: &RawApp) {
    app_call("uninstall", app)
}

/// Relaunch-guard fallback: kill the process; HOME restarts it.
pub fn kill_process() {
    let _ = call_bridge("killProcess", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("killProcess"), jni::jni_sig!("()V"), &[])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}
