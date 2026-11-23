//! App list and search metadata from `LauncherBridge` (blocking JNI; call off
//! the UI thread).

use crate::raw::{decode_apps, decode_meta};
use crate::refs::{call_bridge, jstring, Result};
use crate::{RawApp, RawMeta};

fn flat(name: &'static str) -> Result<String> {
    call_bridge(name, |env, cls| {
        let n = jni::strings::JNIString::from(name);
        let v = env
            .call_static_method(cls, &n, jni::jni_sig!("()Ljava/lang/String;"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, v))
    })
}

/// Every launcher activity in every profile.
pub fn list_apps() -> Result<Vec<RawApp>> {
    let my = crate::actions::my_serial();
    Ok(decode_apps(&flat("listApps")?, my))
}

/// Package-level search metadata, batched device-wide (roles, mime types,
/// categories, installer, url hosts, descriptions, permissions, shortcuts).
pub fn metadata() -> Result<Vec<RawMeta>> {
    Ok(decode_meta(&flat("metadata")?))
}
