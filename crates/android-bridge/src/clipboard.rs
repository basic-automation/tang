//! System clipboard via `ClipboardManager` (docs/design/text-fields.md §8),
//! through the `LauncherBridge` statics. Host builds get an in-memory stub so
//! app logic tests off-device. gpui-mobile's `clipboard` feature stays off.

#[cfg(target_os = "android")]
mod imp {
    use jni::objects::JValue;

    use crate::refs::{call_bridge, jstring};

    pub fn set_text(s: &str, label: &str) {
        let r = call_bridge("clipSet", |env, cls| {
            let t = env.new_string(s).map_err(|e| e.to_string())?;
            let l = env.new_string(label).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("clipSet"), jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[JValue::Object(&t), JValue::Object(&l)])
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        if let Err(e) = r {
            log::warn!("clipSet: {e}");
        }
    }

    pub fn get_text() -> Option<String> {
        call_bridge("clipGet", |env, cls| {
            let o = env.call_static_method(cls, jni::jni_str!("clipGet"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            if o.is_null() {
                return Ok(None);
            }
            Ok(Some(jstring(env, o)))
        })
        .map_err(|e| log::warn!("clipGet: {e}"))
        .ok()
        .flatten()
    }

    pub fn has_text() -> bool {
        call_bridge("clipHas", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("clipHas"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        })
        .unwrap_or(false)
    }

    pub fn sdk_int() -> i32 {
        static SDK: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
        *SDK.get_or_init(|| {
            call_bridge("sdkInt", |env, cls| {
                env.call_static_method(cls, jni::jni_str!("sdkInt"), jni::jni_sig!("()I"), &[]).and_then(|v| v.i()).map_err(|e| e.to_string())
            })
            .unwrap_or(0)
        })
    }
}

#[cfg(not(target_os = "android"))]
mod imp {
    use std::sync::Mutex;

    static CLIP: Mutex<Option<String>> = Mutex::new(None);

    pub fn set_text(s: &str, _label: &str) {
        *CLIP.lock().unwrap() = Some(s.to_string());
    }
    pub fn get_text() -> Option<String> {
        CLIP.lock().unwrap().clone()
    }
    pub fn has_text() -> bool {
        CLIP.lock().unwrap().as_deref().is_some_and(|s| !s.is_empty())
    }
    pub fn sdk_int() -> i32 {
        0
    }
}

/// `ClipboardManager.setPrimaryClip(ClipData.newPlainText(label, s))`.
pub fn set_text(s: &str, label: &str) {
    imp::set_text(s, label)
}

/// Primary clip item 0, coerced to text.
pub fn get_text() -> Option<String> {
    imp::get_text()
}

/// `hasPrimaryClip` with a `text/*` description. Checked when the toolbar
/// opens, never per frame.
pub fn has_text() -> bool {
    imp::has_text()
}

/// Android 13+ shows its own "Copied" chip; skip Tang's copy toast there.
pub fn system_shows_copy_chip() -> bool {
    imp::sdk_int() >= 33
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_stub_round_trips() {
        super::set_text("", "t");
        assert!(!super::has_text());
        super::set_text("bang", "t");
        assert!(super::has_text());
        assert_eq!(super::get_text().as_deref(), Some("bang"));
        assert!(!super::system_shows_copy_chip());
    }
}
