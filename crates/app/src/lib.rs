//! Phase 0 hello-world: a NativeActivity that fills the screen with a theme
//! color by locking the window buffer directly (no GPU). Proves build →
//! package → install → launch works end to end.

use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use ndk::{hardware_buffer_format::HardwareBufferFormat, native_window::NativeWindow};

/// Tokyo Night background / accent — a nod to Omarchy's default theme.
const BG: [u8; 4] = [0x1a, 0x1b, 0x26, 0xff];
const ACCENT: [u8; 4] = [0x7a, 0xa2, 0xf7, 0xff];

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("launcher"),
    );
    log::info!("launcher started");

    let mut window: Option<NativeWindow> = None;
    let mut quit = false;
    while !quit {
        app.poll_events(None, |event| match event {
            PollEvent::Main(MainEvent::InitWindow { .. }) => {
                window = app.native_window();
                if let Some(w) = &window {
                    draw(w);
                }
            }
            PollEvent::Main(MainEvent::RedrawNeeded { .. })
            | PollEvent::Main(MainEvent::WindowResized { .. }) => {
                if let Some(w) = &window {
                    draw(w);
                }
            }
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => window = None,
            PollEvent::Main(MainEvent::Destroy) => quit = true,
            _ => {}
        });
        // Drain input so the system doesn't flag us as unresponsive.
        if let Ok(mut iter) = app.input_events_iter() {
            while iter.next(|_| InputStatus::Unhandled) {}
        }
    }
}

fn draw(window: &NativeWindow) {
    if let Err(e) = window.set_buffers_geometry(0, 0, Some(HardwareBufferFormat::R8G8B8A8_UNORM)) {
        log::error!("set_buffers_geometry: {e}");
        return;
    }
    let mut buf = match window.lock(None) {
        Ok(b) => b,
        Err(e) => {
            log::error!("lock: {e}");
            return;
        }
    };
    let (w, h, stride) = (buf.width(), buf.height(), buf.stride());
    // Accent bar in the lower third, where the dock will live.
    let bar = (h * 7 / 8 - h / 40)..(h * 7 / 8 + h / 40);
    let side = (w / 8)..(w - w / 8);
    let Some(bytes) = buf.bytes() else { return };
    for y in 0..h {
        for x in 0..w {
            let c = if bar.contains(&y) && side.contains(&x) { ACCENT } else { BG };
            let i = (y * stride + x) * 4;
            for k in 0..4 {
                bytes[i + k].write(c[k]);
            }
        }
    }
}
