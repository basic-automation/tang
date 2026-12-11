//! Android app widgets hosted by `WidgetHost.java` (AppWidgetHost) as real
//! Views over the GPUI surface. Rust owns placement and visibility.
//!
//! A process-local [`PreviewCache`] prevents repeated JNI/RemoteViews round
//! trips when the widget picker re-opens within the same process lifetime.
//! Staleness is acceptable: previews refresh on widget update / app restart.

use std::sync::LazyLock;
use jni::objects::JValue;

use crate::refs::{call_bridge, jstring};
use crate::widget_preview_cache::PreviewCache;

/// Preview cache shared by all calls to [`preview`].
/// Entries are evicted when a widget is removed or retained away.
static PREVIEW_CACHE: LazyLock<PreviewCache> = LazyLock::new(PreviewCache::new);

pub use crate::widget_providers::{parse_providers, Provider};

pub fn providers() -> Vec<Provider> {
    let s = call_bridge("widgetProviders", |env, cls| {
        let o = env
            .call_static_method(cls, jni::jni_str!("widgetProviders"), jni::jni_sig!("()Ljava/lang/String;"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, o))
    })
    .unwrap_or_default();
    parse_providers(&s)
}

/// Start adding a widget; `Some(id)` while bind / configure run (the result
/// arrives as `BridgeEvent::WidgetReady`).
pub fn add(provider: &str, serial: u64) -> Option<i32> {
    call_bridge("widgetAdd", |env, cls| {
        let p = env.new_string(provider).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("widgetAdd"), jni::jni_sig!("(Ljava/lang/String;J)I"), &[JValue::Object(&p), JValue::Long(serial as i64)])
            .and_then(|v| v.i())
            .map_err(|e| e.to_string())
    })
    .ok()
    .filter(|id| *id >= 0)
}

/// Place widget `id` at `rect` = (l, t, w, h) physical px; `dp` = its size in dp.
pub fn place(id: i32, rect: [i32; 4], dp: (i32, i32)) {
    let _ = call_bridge("widgetPlace", |env, cls| {
        env.call_static_method(
            cls,
            jni::jni_str!("widgetPlace"),
            jni::jni_sig!("(IIIIIII)V"),
            &[JValue::Int(id), JValue::Int(rect[0]), JValue::Int(rect[1]), JValue::Int(rect[2]), JValue::Int(rect[3]), JValue::Int(dp.0), JValue::Int(dp.1)],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    });
}

/// Keep only these widget views (others are taken off screen, ids stay bound).
/// Clears the preview cache since retained ids may change whose widget is shown.
pub fn retain(ids: &[i32]) {
    let _ = call_bridge("widgetRetain", |env, cls| {
        let arr = env.new_int_array(ids.len()).map_err(|e| e.to_string())?;
        arr.set_region(env, 0, ids).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("widgetRetain"), jni::jni_sig!("([I)V"), &[JValue::Object(&arr)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    // Invalidate cache: the retained set changed, previews may be stale.
    PREVIEW_CACHE.clear();
}

/// Preview image of a provider (falls back to its icon), w×h straight BGRA.
///
/// Results are cached in [`PREVIEW_CACHE`] so the same key re-renders from
/// memory instead of a JNI/RemoteViews round trip.
pub fn preview(provider: &str, serial: u64, w: u32, h: u32) -> Option<crate::icons::IconRgba> {
    // Fast path: return cached entry.
    if let Some(cached) = PREVIEW_CACHE.get(provider, serial, w, h) {
        return Some(cached);
    }

    // Miss: JNI round trip.
    let len = (w * h * 4) as usize;
    let mut buf = vec![0u8; len];
    let ok = call_bridge("widgetPreview", |env, cls| {
        let p = env.new_string(provider).map_err(|e| e.to_string())?;
        // SAFETY: `buf` outlives the call and isn't touched until it returns.
        let bb = unsafe { env.new_direct_byte_buffer(buf.as_mut_ptr(), len) }.map_err(|e| e.to_string())?;
        env.call_static_method(
            cls,
            jni::jni_str!("widgetPreview"),
            jni::jni_sig!("(Ljava/lang/String;JIILjava/nio/ByteBuffer;)Z"),
            &[JValue::Object(&p), JValue::Long(serial as i64), JValue::Int(w as i32), JValue::Int(h as i32), JValue::Object(&bb)],
        )
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())
    })
    .unwrap_or(false);
    if !ok {
        return None;
    }
    crate::icons::rgba_premul_to_bgra(&mut buf);
    let icon = crate::icons::IconRgba { w, h, bgra: buf, stamp: (0, 0), shape: None };

    // Cache the freshly rendered preview.
    PREVIEW_CACHE.insert(provider, serial, w, h, icon.clone());
    Some(icon)
}

/// Allocate an id without binding (pin requests bind on accept).
pub fn allocate() -> Option<i32> {
    call_bridge("widgetAllocate", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetAllocate"), jni::jni_sig!("()I"), &[]).and_then(|v| v.i()).map_err(|e| e.to_string())
    })
    .ok()
    .filter(|id| *id >= 0)
}

/// Ids bound to Tang's AppWidgetHost, except one mid-bind / configure.
/// `None` when the host can't be asked (so nothing is reconciled).
pub fn bound_ids() -> Option<Vec<i32>> {
    call_bridge("widgetBoundIds", |env, cls| {
        let o = env
            .call_static_method(cls, jni::jni_str!("widgetBoundIds"), jni::jni_sig!("()[I"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if o.is_null() {
            return Err("widgetBoundIds: host not attached".into());
        }
        let arr = env.cast_local::<jni::objects::JIntArray>(o).map_err(|e| e.to_string())?;
        let n = arr.len(env).map_err(|e| e.to_string())?;
        let mut v = vec![0i32; n];
        arr.get_region(env, 0, &mut v).map_err(|e| e.to_string())?;
        Ok(v)
    })
    .ok()
}

pub fn free(id: i32) {
    let _ = call_bridge("widgetFree", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetFree"), jni::jni_sig!("(I)V"), &[JValue::Int(id)]).map(|_| ()).map_err(|e| e.to_string())
    });
    // Invalidate cache since a freed widget may belong to a changed provider.
    PREVIEW_CACHE.clear();
}

/// Remove the widget and free its id. Clears the preview cache so stale
/// entries for the removed widget are not returned.
pub fn remove(id: i32) {
    let _ = call_bridge("widgetRemove", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetRemove"), jni::jni_sig!("(I)V"), &[JValue::Int(id)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    // Invalidate cache: a removed widget's preview is now stale.
    PREVIEW_CACHE.clear();
}

/// Translate (px) and fade every widget frame; render-thread properties only
/// (motion-entrances C23: native widgets ride page_x and the home swap).
pub fn transform(dx: f32, alpha: f32) {
    let _ = call_bridge("widgetsTransform", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetsTransform"), jni::jni_sig!("(FF)V"), &[JValue::Float(dx), JValue::Float(alpha)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

pub fn set_visible(v: bool) {
    let _ = call_bridge("widgetsVisible", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetsVisible"), jni::jni_sig!("(Z)V"), &[JValue::Bool(v)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

