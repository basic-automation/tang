//! Tang patch: mouse-as-touch for the desktop runner (`crates/desktop`).
//!
//! With `GPUI_MOUSE_AS_TOUCH=1` the left button becomes one finger: press /
//! drag / release are delivered as `PlatformInput::Touch`, so GPUI's portable
//! gesture recogniser (tap, long press, pan, fling) runs exactly as on the
//! phone. Other buttons, hover and the wheel pass through unchanged.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use gpui::{MouseButton, PlatformInput, TouchEvent, TouchId, TouchPhase};

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("GPUI_MOUSE_AS_TOUCH").is_ok_and(|v| v == "1"))
}

static DOWN: AtomicBool = AtomicBool::new(false);
static ID: AtomicU64 = AtomicU64::new(0);

fn touch(phase: TouchPhase, position: gpui::Point<gpui::Pixels>) -> PlatformInput {
    PlatformInput::Touch(TouchEvent { id: TouchId(ID.load(Ordering::Relaxed)), phase, position, predicted_position: None, force: None })
}

/// Map one platform input; identity unless mouse-as-touch is on.
pub(crate) fn map(input: PlatformInput) -> PlatformInput {
    if !enabled() {
        return input;
    }
    match input {
        PlatformInput::MouseDown(e) if e.button == MouseButton::Left => {
            ID.fetch_add(1, Ordering::Relaxed);
            DOWN.store(true, Ordering::Relaxed);
            touch(TouchPhase::Started, e.position)
        }
        PlatformInput::MouseMove(e) if DOWN.load(Ordering::Relaxed) => touch(TouchPhase::Moved, e.position),
        PlatformInput::MouseUp(e) if e.button == MouseButton::Left && DOWN.swap(false, Ordering::Relaxed) => touch(TouchPhase::Ended, e.position),
        other => other,
    }
}
