//! Accessibility bridge (3.7 K): Rust sends the frame's virtual nodes to
//! `A11yProvider.java` (an `AccessibilityNodeProvider` on the GPUI surface);
//! Java reports whether an accessibility service is on, so node building
//! costs nothing otherwise. Actions (click, long click) are replayed by
//! Java as synthetic touches at the node's centre, so they reach the same
//! GPUI handlers as a finger; dismiss is replayed as Back.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use jni::objects::JValue;

use crate::events::{send, BridgeEvent};
use crate::refs::call_bridge;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// An accessibility service (TalkBack, Switch Access, ...) is on.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Replace the node list (see `launcher_core::a11y::encode`).
pub fn update(encoded: &str) {
    let r = call_bridge("a11yUpdate", |env, cls| {
        let s = env.new_string(encoded).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("a11yUpdate"), jni::jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&s)])
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    if let Err(e) = r {
        log::warn!("a11yUpdate: {e}");
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_launcher_A11yProvider_nativeEnabled(_env: *mut c_void, _cls: *mut c_void, on: u8) {
    let _ = std::panic::catch_unwind(|| {
        if ENABLED.swap(on != 0, Ordering::Relaxed) != (on != 0) {
            send(BridgeEvent::A11yChanged);
        }
    });
}
