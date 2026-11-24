//! Android app widgets hosted by `WidgetHost.java` (AppWidgetHost) as real
//! Views over the GPUI surface. Rust owns placement and visibility.

use jni::objects::JValue;

use crate::refs::{call_bridge, jstring};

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
pub fn retain(ids: &[i32]) {
    let _ = call_bridge("widgetRetain", |env, cls| {
        let arr = env.new_int_array(ids.len()).map_err(|e| e.to_string())?;
        arr.set_region(env, 0, ids).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("widgetRetain"), jni::jni_sig!("([I)V"), &[JValue::Object(&arr)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// Allocate an id without binding (pin requests bind on accept).
pub fn allocate() -> Option<i32> {
    call_bridge("widgetAllocate", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetAllocate"), jni::jni_sig!("()I"), &[]).and_then(|v| v.i()).map_err(|e| e.to_string())
    })
    .ok()
    .filter(|id| *id >= 0)
}

pub fn free(id: i32) {
    let _ = call_bridge("widgetFree", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetFree"), jni::jni_sig!("(I)V"), &[JValue::Int(id)]).map(|_| ()).map_err(|e| e.to_string())
    });
}

/// Remove the widget and free its id.
pub fn remove(id: i32) {
    let _ = call_bridge("widgetRemove", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("widgetRemove"), jni::jni_sig!("(I)V"), &[JValue::Int(id)])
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

