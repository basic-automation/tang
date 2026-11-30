//! Tang patch: frame readback for the desktop runner's screenshots
//! (`crates/desktop`). With `GPUI_FRAME_CAPTURE=1` the surface is created
//! with COPY_SRC; [`request`] asks for the next presented frame as straight
//! RGBA. Compiled out on Android/iOS; a no-op unless the env var is set.

use std::sync::Mutex;

pub type Sink = Box<dyn FnOnce(u32, u32, Vec<u8>) + Send>;

pub(crate) static PENDING: Mutex<Option<Sink>> = Mutex::new(None);

pub(crate) fn enabled() -> bool {
    std::env::var("GPUI_FRAME_CAPTURE").is_ok_and(|v| v == "1")
}

/// Deliver the next frame drawn (call `window.refresh()` after this).
pub fn request(sink: Sink) {
    *PENDING.lock().unwrap() = Some(sink);
}
