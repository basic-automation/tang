//! The slice of gpui-mobile's API Tang's UI calls, for the desktop runner.
//! `crates/desktop` depends on this crate *as* `gpui_mobile`, so the app
//! sources compile unchanged. The soft keyboard is the desktop keyboard:
//! keystrokes go to the registered text-input callback while it is "shown",
//! and showing it reports an IME inset like the phone does.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use launcher_android_bridge::events::{self, BridgeEvent, INSETS};

type TextInputCallbackFn = Box<dyn FnMut(&str)>;

thread_local! {
    static TEXT_INPUT_CALLBACK: RefCell<Option<TextInputCallbackFn>> = RefCell::new(None);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardType {
    #[default]
    Default,
    EmailAddress,
    Phone,
    NumberPad,
    URL,
    Decimal,
}

static KEYBOARD: AtomicBool = AtomicBool::new(false);
pub static KEYBOARD_TYPE: Mutex<KeyboardType> = Mutex::new(KeyboardType::Default);

/// IME height in dp while the "soft keyboard" is up (Gboard-ish on a 10a).
pub const IME_DP: f32 = 300.0;

pub fn set_text_input_callback(callback: Option<TextInputCallbackFn>) {
    TEXT_INPUT_CALLBACK.with(|cb| *cb.borrow_mut() = callback);
}

/// Deliver committed text as the IME would ("\x08" = backspace, "\n" = enter).
/// Returns false when no field is listening (keyboard hidden).
pub fn commit_text(t: &str) -> bool {
    if !KEYBOARD.load(Ordering::Relaxed) {
        return false;
    }
    // Text fields on the mirror protocol (text_input.rs): the host mirror.
    use launcher_android_bridge::ime::host as mirror;
    if mirror::active() {
        match t {
            "\x08" => mirror::delete(false),
            "\n" => mirror::action(7, 0),
            _ => mirror::commit(t),
        }
        return true;
    }
    TEXT_INPUT_CALLBACK.with(|cb| match cb.borrow_mut().as_mut() {
        Some(f) => {
            f(t);
            true
        }
        None => false,
    })
}

pub fn keyboard_visible() -> bool {
    KEYBOARD.load(Ordering::Relaxed)
}

fn send_ime(px: f32) {
    let mut v = *INSETS.lock().unwrap();
    v[4] = px;
    *INSETS.lock().unwrap() = v;
    events::send(BridgeEvent::Insets(v));
}

pub fn show_keyboard() {
    show_keyboard_with_type(KeyboardType::Default);
}

pub fn show_keyboard_with_type(t: KeyboardType) {
    *KEYBOARD_TYPE.lock().unwrap() = t;
    if !KEYBOARD.swap(true, Ordering::Relaxed) {
        send_ime(IME_DP * launcher_android_bridge::host::density());
    }
}

pub fn hide_keyboard() {
    if KEYBOARD.swap(false, Ordering::Relaxed) {
        send_ime(0.0);
    }
}

pub fn request_display_p3(_on: bool) {}

pub fn display_p3_state() -> Option<bool> {
    Some(false)
}

pub mod android {
    pub use super::frame::{frame_stamp, FrameStamp};

    pub mod jni {
        /// Logical safe-area insets (status bar / gesture nav).
        #[derive(Debug, Clone, Copy, Default)]
        pub struct Insets {
            pub top: f32,
            pub bottom: f32,
            pub left: f32,
            pub right: f32,
        }

        pub struct Platform;
        pub struct Window;

        /// Scale factor of the desktop window (set by the runner).
        pub static SCALE: std::sync::Mutex<f32> = std::sync::Mutex::new(1.0);
        /// Logical safe-area insets reported to the UI.
        pub static SAFE: std::sync::Mutex<Insets> = std::sync::Mutex::new(Insets { top: 24.0, bottom: 24.0, left: 0.0, right: 0.0 });

        pub fn platform() -> Option<Platform> {
            Some(Platform)
        }
        impl Platform {
            pub fn primary_window(&self) -> Option<Window> {
                Some(Window)
            }
        }
        impl Window {
            pub fn scale_factor(&self) -> f32 {
                *SCALE.lock().unwrap()
            }
            pub fn safe_area_insets_logical(&self) -> Insets {
                *SAFE.lock().unwrap()
            }
        }
    }

    pub mod platform {
        use std::sync::atomic::AtomicU32;
        pub static VIEW_CONFIG_LONG_PRESS_MS: AtomicU32 = AtomicU32::new(0);
        pub static VIEW_CONFIG_TOUCH_SLOP: AtomicU32 = AtomicU32::new(0);
        pub static VIEW_CONFIG_MIN_FLING: AtomicU32 = AtomicU32::new(0);
    }
}

mod frame {
    pub struct FrameStamp {
        pub vsync_ns: i64,
        pub interval_ns: i64,
        pub frame_index: u64,
    }
    /// None: the UI falls back to its monotonic clock (no choreographer here).
    pub fn frame_stamp() -> Option<FrameStamp> {
        None
    }
}

/// Back as the phone does it: with a mirror field up the IME takes it
/// (DONE/BACK, kind 4), else the old keyboard just hides; false = nothing
/// took it (the caller sends BridgeEvent::Back).
pub fn ime_back() -> bool {
    use launcher_android_bridge::ime::host as mirror;
    if KEYBOARD.load(Ordering::Relaxed) && mirror::active() {
        mirror::action(4, 0);
        return true;
    }
    if KEYBOARD.load(Ordering::Relaxed) {
        hide_keyboard();
        return true;
    }
    false
}

/// Editing keys for mirror fields: arrows / Home / End / Delete and the
/// Ctrl+A/C/X/V context-menu items. True when handled.
pub fn ime_edit_key(key: &str, ctrl: bool, shift: bool) -> bool {
    use launcher_android_bridge::ime::{host as mirror, menu_id};
    if !(KEYBOARD.load(Ordering::Relaxed) && mirror::active()) {
        return false;
    }
    match (key, ctrl) {
        ("left", _) => mirror::move_caret(-1, shift, false),
        ("right", _) => mirror::move_caret(1, shift, false),
        ("home", _) => mirror::move_caret(-1, shift, true),
        ("end", _) => mirror::move_caret(1, shift, true),
        ("delete", _) => mirror::delete(true),
        ("a", true) => mirror::action(8, menu_id::SELECT_ALL),
        ("c", true) => mirror::action(8, menu_id::COPY),
        ("x", true) => mirror::action(8, menu_id::CUT),
        ("v", true) => mirror::action(8, menu_id::PASTE),
        _ => return false,
    }
    true
}
