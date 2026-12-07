//! JNI natives for `LauncherActivity` / `LauncherBridge`. Each one is wrapped
//! in `catch_unwind` and never touches GPUI directly: it forwards to
//! gpui-mobile's host commands or to [`crate::events`].

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering};

use gpui_mobile::android::{host, jni as gjni};
use jni::objects::{JFloatArray, JObject};

use crate::events::{send, BridgeEvent};

extern "Rust" {
    /// Defined (`#[no_mangle]`) by the launcher crate: builds the UI on gpui-main.
    fn launcher_ui_launch(cx: &mut gpui::App);
}

static CREATES: AtomicU32 = AtomicU32::new(0);

fn guard(name: &str, f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        log::error!("native {name} panicked");
    }
}

fn init_logging() {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("tang"),
    );
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeOnCreate(
    env: *mut c_void,
    _cls: *mut c_void,
    activity: *mut c_void,
) {
    guard("onCreate", || {
        init_logging();
        let n = CREATES.fetch_add(1, Ordering::SeqCst);
        log::info!("nativeOnCreate #{n} pid={}", std::process::id());
        // `with_env` needs the JavaVM that `set_host_activity` records, so the
        // first step must use the caller's own JNIEnv.
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let first = unowned.with_env(|env| -> Result<(), jni::errors::Error> {
            let act = unsafe { JObject::from_raw(env, activity as jni::sys::jobject) };
            let r = gjni::set_host_activity(env, &act);
            std::mem::forget(act);
            if let Err(e) = r {
                log::error!("set_host_activity: {e}");
            }
            Ok(())
        });
        if let jni::Outcome::Err(e) = first.into_outcome() {
            log::error!("nativeOnCreate env: {e}");
        }
        let r = gjni::with_env(|env| {
            crate::refs::init_bridge_class(env)?;
            if n == 0 {
                crate::refs::self_test(env);
            }
            Ok(())
        });
        if let Err(e) = r {
            log::error!("nativeOnCreate: {e}");
        }
        if n == 0 {
            gjni::install_panic_hook();
            // Compiled GPU pipelines persist here (vendored gpui-pre-wgpu patch):
            // later cold starts skip most shader compilation.
            // SAFETY: before any other thread reads the environment.
            unsafe { std::env::set_var("GPUI_PIPELINE_CACHE", crate::actions::cache_dir().join("gpui-pipelines.bin")) };
            host::set_transparent(true);
            host::start(|cx| unsafe { launcher_ui_launch(cx) });
        } else {
            send(BridgeEvent::Recreated);
        }
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeSurface(
    env: *mut c_void,
    _cls: *mut c_void,
    surface: *mut c_void,
    density: f32,
) {
    guard("surface", || {
        // SAFETY: valid JNIEnv + Surface from the JVM for this call.
        match unsafe { ndk::native_window::NativeWindow::from_surface(env as *mut _, surface as *mut _) } {
            Some(w) => host::surface_created(w, density),
            None => log::error!("nativeSurface: no ANativeWindow"),
        }
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeSurfaceDestroyed(
    env: *mut c_void,
    _cls: *mut c_void,
    surface: *mut c_void,
) {
    guard("surfaceDestroyed", || {
        // Only the identity is needed: the temporary reference is dropped right away.
        // SAFETY: valid JNIEnv + Surface from the JVM for this call.
        let addr = if surface.is_null() {
            0
        } else {
            unsafe { ndk::native_window::NativeWindow::from_surface(env as *mut _, surface as *mut _) }
                .map_or(0, |w| w.ptr().as_ptr() as usize)
        };
        host::surface_destroyed(addr)
    })
}

/// `onDestroy`: release gpui-mobile's global ref to this Activity once unused.
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeDestroyed(
    env: *mut c_void,
    _cls: *mut c_void,
    activity: *mut c_void,
) {
    guard("destroyed", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let r = unowned.with_env(|env| -> Result<(), jni::errors::Error> {
            let act = unsafe { JObject::from_raw(env, activity as jni::sys::jobject) };
            let r = gjni::host_activity_destroyed(env, &act);
            std::mem::forget(act);
            if let Err(e) = r {
                log::error!("host_activity_destroyed: {e}");
            }
            Ok(())
        });
        if let jni::Outcome::Err(e) = r.into_outcome() {
            log::error!("nativeDestroyed env: {e}");
        }
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeResumed(_env: *mut c_void, _cls: *mut c_void) {
    guard("resumed", || {
        host::resumed();
        send(BridgeEvent::Resumed);
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativePaused(_env: *mut c_void, _cls: *mut c_void) {
    guard("paused", || {
        host::paused();
        send(BridgeEvent::Paused);
    })
}

/// `xy` is stride 3: pointer id, x, y (physical px).
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeMotion(
    _env: *mut c_void,
    _cls: *mut c_void,
    action: i32,
    index: i32,
    xy: *mut c_void,
) -> u8 {
    let mut handled = true;
    guard("motion", || {
        let pts = gjni::with_env(|env| {
            let arr = unsafe { JFloatArray::from_raw(env, xy as jni::sys::jfloatArray) };
            let len = arr.len(env).map_err(|e| e.to_string())?;
            let mut buf = vec![0f32; len];
            arr.get_region(env, 0, &mut buf).map_err(|e| e.to_string())?;
            std::mem::forget(arr);
            Ok(buf)
        });
        if let Ok(buf) = pts {
            let ptrs: Vec<host::Pointer> =
                buf.chunks_exact(3).map(|c| host::Pointer { id: c[0] as i32, x: c[1], y: c[2] }).collect();
            handled = host::motion_event(action as u32, index.max(0) as usize, &ptrs);
        }
    });
    handled as u8
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeKey(
    _env: *mut c_void,
    _cls: *mut c_void,
    code: i32,
    action: i32,
    meta: i32,
) {
    crate::keytrace::mark("jni-key", format_args!("code={code} action={action}"));
    guard("key", || host::key(code, action, meta))
}

/// IME mirror snapshots and actions (docs/design/text-fields.md §5.2). They
/// bypass gpui-mobile's text_input path into the app-owned queue
/// ([`crate::ime`]), which keeps full fidelity (selection, composing span, seq).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeIme(
    _env: *mut c_void,
    _cls: *mut c_void,
    _session: i64,
    kind: i32,
    text: *mut c_void,
    a: i32,
    b: i32,
    comp_start: i32,
    comp_end: i32,
    seq: i32,
) {
    guard("ime", || {
        let text = gjni::with_env(|env| {
            let o = unsafe { JObject::from_raw(env, text as jni::sys::jobject) };
            let s = gjni::get_string(env, &o);
            std::mem::forget(o);
            Ok(s)
        })
        .unwrap_or_default();
        crate::keytrace::mark("jni-ime", format_args!("kind={kind} seq={seq} text={text:?}"));
        crate::ime::push(crate::ime::ImeEvent { kind, text, a, b, comp: (comp_start, comp_end), seq });
        gpui_mobile::mark_text_input_dirty();
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeInsets(
    _env: *mut c_void,
    _cls: *mut c_void,
    top: i32,
    bottom: i32,
    left: i32,
    right: i32,
    ime: i32,
) {
    guard("insets", || {
        let v = [top as f32, bottom as f32, left as f32, right as f32, ime as f32];
        *crate::events::INSETS.lock().unwrap() = v;
        send(BridgeEvent::Insets(v));
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeHome(_env: *mut c_void, _cls: *mut c_void) {
    guard("home", || send(BridgeEvent::Home))
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherActivity_nativeBack(_env: *mut c_void, _cls: *mut c_void) {
    guard("back", || send(BridgeEvent::Back))
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativeAppsChanged(_env: *mut c_void, _cls: *mut c_void) {
    guard("appsChanged", || send(BridgeEvent::AppsChanged))
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativePackageRemoved(
    env: *mut c_void,
    _cls: *mut c_void,
    pkg: *mut c_void,
    serial: i64,
) {
    guard("packageRemoved", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let r = unowned.with_env(|env| -> Result<(), jni::errors::Error> {
            let o = unsafe { JObject::from_raw(env, pkg as jni::sys::jobject) };
            let s = gjni::get_string(env, &o);
            std::mem::forget(o);
            if !s.is_empty() {
                crate::events::REMOVED.lock().unwrap().push((serial as u64, s));
            }
            Ok(())
        });
        if let jni::Outcome::Err(e) = r.into_outcome() {
            log::error!("nativePackageRemoved env: {e}");
        }
        send(BridgeEvent::AppsChanged);
    })
}

/// `WallpaperManager.OnColorsChangedListener` or `onConfigurationChanged`.
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativeThemeChanged(_env: *mut c_void, _cls: *mut c_void) {
    guard("themeChanged", || send(BridgeEvent::ThemeChanged))
}

/// Lowdown receivers / calendar observer (registered only while home is visible).
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativeLowdownChanged(_env: *mut c_void, _cls: *mut c_void) {
    guard("lowdownChanged", || send(BridgeEvent::LowdownChanged))
}

/// `Recordings.nativeRecordingEvent`: list / playback / waveform / trash outcome.
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_Recordings_nativeRecordingEvent(_env: *mut c_void, _cls: *mut c_void, kind: i32) {
    guard("recordingEvent", || send(BridgeEvent::Recordings(kind)))
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativeWidgetReady(_env: *mut c_void, _cls: *mut c_void, id: i32, ok: u8) {
    guard("widgetReady", || send(BridgeEvent::WidgetReady(id, ok != 0)))
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativeWidgetLongPress(_env: *mut c_void, _cls: *mut c_void, id: i32) {
    guard("widgetLongPress", || send(BridgeEvent::WidgetLongPress(id)))
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativePinRequested(
    env: *mut c_void,
    _cls: *mut c_void,
    kind: i32,
    pkg: *mut c_void,
    key: *mut c_void,
    label: *mut c_void,
    serial: i64,
) {
    guard("pinRequested", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let r = unowned.with_env(|env| -> Result<(), jni::errors::Error> {
            let get = |env: &mut jni::Env, p: *mut c_void| {
                let o = unsafe { JObject::from_raw(env, p as jni::sys::jobject) };
                let s = gjni::get_string(env, &o);
                std::mem::forget(o);
                s
            };
            let req = crate::events::PinRequest { kind, package: get(env, pkg), key: get(env, key), label: get(env, label), serial: serial as u64 };
            *crate::events::PIN_REQUEST.lock().unwrap() = Some(req);
            Ok(())
        });
        if let jni::Outcome::Err(e) = r.into_outcome() {
            log::error!("nativePinRequested env: {e}");
        }
        send(BridgeEvent::PinRequested);
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_LauncherBridge_nativeNotifications(env: *mut c_void, _cls: *mut c_void, lines: *mut c_void) {
    guard("notifications", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let r = unowned.with_env(|env| -> Result<(), jni::errors::Error> {
            let o = unsafe { JObject::from_raw(env, lines as jni::sys::jobject) };
            let s = gjni::get_string(env, &o);
            std::mem::forget(o);
            *crate::events::NOTIFICATIONS.lock().unwrap() = crate::events::parse_notifs(&s);
            Ok(())
        });
        if let jni::Outcome::Err(e) = r.into_outcome() {
            log::error!("nativeNotifications env: {e}");
        }
        send(BridgeEvent::NotificationsChanged);
    })
}

/// `SmartJob.nativeSmartPass(filesDir)`: hourly smart-topics pass (Phase 7.5). Returns embedded count, −1 on error/skip.
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_SmartJob_nativeSmartPass(env: *mut c_void, _cls: *mut c_void, dir: *mut c_void) -> i32 {
    let mut out = -1;
    guard("smartPass", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let files = unowned
            .with_env(|env| -> Result<String, jni::errors::Error> {
                let o = unsafe { JObject::from_raw(env, dir as jni::sys::jobject) };
                let s = gjni::get_string(env, &o);
                std::mem::forget(o);
                Ok(s)
            })
            .into_outcome();
        if let jni::Outcome::Ok(f) = files {
            let files = std::path::Path::new(&f);
            tang_feed::flog::init(files.join("feed-log.csv"), "smart");
            if let Some(p) = crate::feed::smart_run(files, "hourly") { out = p.embedded as i32 }
        }
    });
    out
}

/// `FeedJob.nativeRefresh(filesDir)`: periodic feed refresh on the job's worker thread.
/// Returns new-item count, or −1 on error (the job then reschedules with backoff).
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_FeedJob_nativeRefresh(env: *mut c_void, _cls: *mut c_void, dir: *mut c_void, ctx: *mut c_void) -> i32 {
    let mut out = -1;
    guard("feedRefresh", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let files = unowned
            .with_env(|env| -> Result<(String, String), jni::errors::Error> {
                let o = unsafe { JObject::from_raw(env, dir as jni::sys::jobject) };
                let s = gjni::get_string(env, &o);
                std::mem::forget(o);
                let o = unsafe { JObject::from_raw(env, ctx as jni::sys::jobject) };
                let c = gjni::get_string(env, &o);
                std::mem::forget(o);
                Ok((s, c))
            })
            .into_outcome();
        if let jni::Outcome::Ok((f, c)) = files {
            match crate::feed::job_refresh(std::path::Path::new(&f), &c) {
                Ok(n) => out = n as i32,
                Err(e) => log::error!("feed job: {e}"),
            }
        }
    });
    out
}

/// `ReadAloud.nativeTangSynth(filesDir, text, voice, speed)`: one sentence in a Tang voice as
/// 24 kHz mono 16-bit PCM, or null (no voice files / model error). Runs on ReadAloud's synth
/// thread; the model stays loaded between calls.
#[no_mangle]
pub extern "system" fn Java_dev_physics515_tang_ReadAloud_nativeTangSynth(env: *mut c_void, _cls: *mut c_void, dir: *mut c_void, text: *mut c_void, voice: *mut c_void, speed: f32) -> *mut c_void {
    use std::sync::Mutex;
    type Slot = Mutex<Option<(tang_feed::voice_ort::Kokoro, String, Vec<f32>)>>;
    // Two models: ReadAloud runs two synth workers side by side; "Hear it" takes whichever is free.
    static K: [Slot; 2] = [Mutex::new(None), Mutex::new(None)];
    let mut out: *mut c_void = std::ptr::null_mut();
    guard("tangSynth", || {
        let mut unowned = unsafe { jni::EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv) };
        let _ = unowned.with_env(|env| -> Result<(), jni::errors::Error> {
            let s = |p: *mut c_void, env: &mut jni::Env| { let o = unsafe { JObject::from_raw(env, p as jni::sys::jobject) }; let r = gjni::get_string(env, &o); std::mem::forget(o); r };
            let (files, text, voice) = (s(dir, env), s(text, env), s(voice, env));
            let vd = tang_feed::speak::voice_dir(&crate::feed::dir(std::path::Path::new(&files)));
            let name = voice.strip_prefix(tang_feed::speak::TANG_PREFIX).unwrap_or(&voice).to_string();
            if let Some(kv) = voice.strip_prefix("kitten:") {
                // Fast tier: Kitten nano beside Kokoro's files (feed/kitten), two models for two workers.
                type KSlot = Mutex<Option<(tang_feed::voice_ort::Kitten, String, Vec<f32>)>>;
                static KT: [KSlot; 2] = [Mutex::new(None), Mutex::new(None)];
                let kd = crate::feed::dir(std::path::Path::new(&files)).join("kitten");
                let mut g = KT.iter().find_map(|k| k.try_lock().ok()).unwrap_or_else(|| KT[0].lock().unwrap_or_else(|e| e.into_inner()));
                if g.is_none() {
                    match tang_feed::voice_ort::Kitten::load(&kd, 2) { Ok(k) => *g = Some((k, String::new(), vec![])), Err(e) => { log::error!("kitten load: {e}"); return Ok(()) } }
                }
                let (k, vname, style) = g.as_mut().unwrap();
                if vname != kv { match k.voice(kv) { Ok(v) => { *style = v; *vname = kv.to_string() } Err(e) => { log::error!("kitten voice: {e}"); return Ok(()) } } }
                let t0 = std::time::Instant::now();
                let pcm = match k.synth(&text, style, speed.clamp(0.5, 2.0)) { Ok(a) => a, Err(e) => { log::error!("kitten synth: {e}"); return Ok(()) } };
                tang_feed::flog::event(&["speak", "kitten", &format!("{:.0}", t0.elapsed().as_secs_f64() * 1000.0), &format!("{:.0}", pcm.len() as f64 / 24.0)]);
                let shorts: Vec<i16> = pcm.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
                let arr = env.new_short_array(shorts.len())?;
                arr.set_region(env, 0, &shorts)?;
                out = arr.into_raw() as *mut c_void;
                return Ok(());
            }
            let mut g = K.iter().find_map(|k| k.try_lock().ok()).unwrap_or_else(|| K[0].lock().unwrap_or_else(|e| e.into_inner()));
            if g.is_none() {
                match tang_feed::voice_ort::Kokoro::load(&vd) { Ok(k) => *g = Some((k, String::new(), vec![])), Err(e) => { log::error!("tang voice load: {e}"); return Ok(()) } }
            }
            let (k, vname, style) = g.as_mut().unwrap();
            if *vname != name {
                match k.voice(&name) { Ok(v) => { *style = v; *vname = name } Err(e) => { log::error!("tang voice: {e}"); return Ok(()) } }
            }
            let t0 = std::time::Instant::now();
            let pcm = match k.synth(&text, style, speed.clamp(0.5, 2.0)) { Ok(a) => a, Err(e) => { log::error!("tang synth: {e}"); return Ok(()) } };
            tang_feed::flog::event(&["speak", "synth", &format!("{:.0}", t0.elapsed().as_secs_f64() * 1000.0), &format!("{:.0}", pcm.len() as f64 / 24.0)]);
            let shorts: Vec<i16> = pcm.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
            let arr = env.new_short_array(shorts.len())?;
            arr.set_region(env, 0, &shorts)?;
            out = arr.into_raw() as *mut c_void;
            Ok(())
        }).into_outcome();
    });
    out
}
