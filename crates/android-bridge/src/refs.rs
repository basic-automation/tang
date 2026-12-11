//! JNI plumbing: the cached `LauncherBridge` class and a checked call helper.

use std::sync::OnceLock;

use gpui_mobile::android::jni as gjni;
use jni::objects::{JClass, JObject};
use jni::refs::Global;
use jni::Env;

pub type Result<T> = std::result::Result<T, String>;

pub(crate) static BRIDGE_CLASS: OnceLock<Global<JClass<'static>>> = OnceLock::new();

/// Resolve `LauncherBridge` through the Activity's class loader (native
/// threads only see the system loader). Call after `set_host_activity`.
pub(crate) fn init_bridge_class(env: &mut Env) -> Result<()> {
    if BRIDGE_CLASS.get().is_some() {
        return Ok(());
    }
    let cls = gjni::find_app_class(env, "dev.physics515.tang.LauncherBridge")?;
    let global = env.new_global_ref(&cls).map_err(|e| e.to_string())?;
    let _ = BRIDGE_CLASS.set(global);
    Ok(())
}

/// Describe and clear a pending Java exception, turning it into an error.
pub(crate) fn check_exception(env: &mut Env, what: &str) -> Result<()> {
    if env.exception_check() {
        env.exception_describe();
        env.exception_clear();
        return Err(format!("{what}: java exception"));
    }
    Ok(())
}

/// Run `f` with an attached env, a fresh local frame and the bridge class.
pub type Cls = Global<JClass<'static>>;

pub fn call_bridge<T>(what: &str, f: impl FnOnce(&mut Env, &Cls) -> Result<T>) -> Result<T> {
    let cls = BRIDGE_CLASS.get().ok_or("LauncherBridge class not resolved")?;
    gjni::with_env(|env| {
        env.with_local_frame(32, |env| -> std::result::Result<Result<T>, jni::errors::Error> {
            let r = f(env, cls);
            if let Err(e) = check_exception(env, what) {
                return Ok(Err(e));
            }
            Ok(r)
        })
        .map_err(|e| e.to_string())?
    })
}

/// Java String object → Rust String ("" on null).
pub(crate) fn jstring(env: &mut Env, obj: JObject) -> String {
    gjni::get_string(env, &obj)
}

/// Every static method Rust calls, resolved once at startup so a signature
/// drift shows up in logcat immediately instead of on first use.
pub const METHODS: &[(&str, &str)] = &[
    ("speakStart", "(Ljava/lang/String;IFLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z"),
    ("speakPause", "()V"),
    ("speakResume", "()V"),
    ("speakStop", "()V"),
    ("speakPoll", "()Ljava/lang/String;"),
    ("speakVoices", "()Ljava/lang/String;"),
    ("listApps", "()Ljava/lang/String;"),
    ("metadata", "()Ljava/lang/String;"),
    ("iconInto", "(JLjava/lang/String;Ljava/lang/String;ILjava/nio/ByteBuffer;)Z"),
    ("launch", "(JLjava/lang/String;Ljava/lang/String;IIII)Z"),
    ("appInfo", "(JLjava/lang/String;Ljava/lang/String;)V"),
    ("uninstall", "(JLjava/lang/String;Ljava/lang/String;)V"),
    ("filesDir", "()Ljava/lang/String;"),
    ("cacheDir", "()Ljava/lang/String;"),
    ("densityDpi", "()I"),
    ("mySerial", "()J"),
    ("killProcess", "()V"),
    ("shortcuts", "(JLjava/lang/String;)Ljava/lang/String;"),
    ("shortcutIconInto", "(JLjava/lang/String;Ljava/lang/String;ILjava/nio/ByteBuffer;)Z"),
    ("startShortcut", "(JLjava/lang/String;Ljava/lang/String;IIII)Z"),
    ("canUninstall", "(JLjava/lang/String;)Z"),
    ("haptic", "()V"),
    ("monetColors", "()[I"),
    ("nightMode", "()Z"),
    ("lowdownFacts", "()Ljava/lang/String;"),
    ("lowdownWatch", "(Z)V"),
    ("lowdownOpen", "(IJ)V"),
    ("requestCalendar", "()V"),
    ("weatherGeocode", "(Ljava/lang/String;)Ljava/lang/String;"),
    ("weatherConfigure", "(ZLjava/lang/String;I)V"),
    ("openWeatherApp", "()V"),
    ("setIconStyle", "(Ljava/lang/String;III)V"),
    ("iconPacks", "()Ljava/lang/String;"),
    ("iconPackComponents", "(Ljava/lang/String;)Ljava/lang/String;"),
    ("monochromeShare", "()Ljava/lang/String;"),
    ("recAccess", "()I"),
    ("recPickFolder", "()Z"),
    ("recReleaseFolder", "()V"),
    ("recRequestPermission", "(I)Z"),
    ("recList", "(ZZ)Ljava/lang/String;"),
    ("recPlay", "(Ljava/lang/String;I)Z"),
    ("recPause", "()V"),
    ("recResume", "()V"),
    ("recSeek", "(I)V"),
    ("recSpeed", "(F)V"),
    ("recStop", "()V"),
    ("recPosition", "()[J"),
    ("recWaveform", "(Ljava/lang/String;Ljava/lang/String;JI)[B"),
    ("recShare", "(Ljava/lang/String;Ljava/lang/String;)Z"),
    ("recOpen", "(Ljava/lang/String;Ljava/lang/String;)Z"),
    ("recTrash", "(Ljava/lang/String;Z)Z"),
    ("recHasPhoneSettings", "()Z"),
    ("recOpenPhoneSettings", "()Z"),
    ("a11yUpdate", "(Ljava/lang/String;)V"),
    ("assetBytes", "(Ljava/lang/String;)[B"),
    ("decodeArgb", "([B)[I"),
    ("setSystemWallpaper", "(Ljava/nio/ByteBuffer;III)Z"),
    ("themeImportPick", "()Z"),
    ("calImportPick", "()Z"),
    ("setLightBars", "(Z)V"),
    ("setArticleAwake", "(Z)V"),
    ("imeSync", "(Ljava/lang/String;IIIIIZZ)V"),
    ("clipSet", "(Ljava/lang/String;Ljava/lang/String;)V"),
    ("clipGet", "()Ljava/lang/String;"),
    ("clipHas", "()Z"),
    ("sdkInt", "()I"),
];

pub(crate) fn self_test(env: &mut Env) {
    let Some(cls) = BRIDGE_CLASS.get() else { return };
    let mut bad = 0;
    for (name, sig) in METHODS {
        let ok = env
            .with_local_frame(4, |env| -> std::result::Result<bool, jni::errors::Error> {
                let n = jni::strings::JNIString::from(*name);
                let Ok(s) = jni::signature::RuntimeMethodSignature::from_str(*sig) else { return Ok(false) };
                let r = env.get_static_method_id(cls, &n, s.method_signature()).is_ok();
                if env.exception_check() {
                    env.exception_describe();
                    env.exception_clear();
                    return Ok(false);
                }
                Ok(r)
            })
            .unwrap_or(false);
        if !ok {
            bad += 1;
            log::error!("self-test: NoSuchMethodError LauncherBridge.{name}{sig}");
        }
    }
    log::info!("self-test: {}/{} bridge methods resolved", METHODS.len() - bad, METHODS.len());
}
