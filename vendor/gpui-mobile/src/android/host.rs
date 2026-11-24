//! Host-driven Android entry point: a plain Java `Activity` owns a `SurfaceView`,
//! and GPUI runs on a **process-lived** render thread of our own.
//!
//! # Why this exists next to [`super::jni`]
//!
//! The `android-activity` path in `jni.rs` spawns a fresh native thread per Activity
//! and blocks the Java `onDestroy` until that thread stops ([`notify_destroyed`]).
//! A recreated Activity therefore always runs on a *new* thread, while
//! `AndroidDispatcher::new()` captured `ALooper_forThread()` of the *old* one — so
//! GPUI's `App::new_app` trips `assert!(is_main_thread(), "must construct App on main
//! thread")` and the screen goes black with nothing but a log line.
//!
//! Here the render thread is created once and outlives every Activity. Surfaces are
//! handed in and taken back through [`surface_created`] / [`surface_destroyed`], which
//! is the same mechanism the background/foreground cycle already uses
//! (`AndroidWindow::term_window` keeps the renderer and its atlas alive, `init_window`
//! re-attaches a new surface to it).
//!
//! This module is **additive**: the `android-activity` path is untouched, so both
//! entry points can coexist while hosts migrate.
//!
//! # What the host has to do
//!
//! From the Java UI thread, in this order:
//!
//! 1. In `Activity.onCreate` — every time, recreation included — call
//!    [`super::jni::set_host_activity`] from a JNI entry point, then [`start`] (a no-op
//!    after the first call).
//! 2. From `SurfaceHolder.Callback`: [`surface_created`] in both `surfaceCreated` and
//!    `surfaceChanged`, [`surface_destroyed`] in `surfaceDestroyed`.
//! 3. From `onResume` / `onPause`: [`resumed`] / [`paused`].
//! 4. From `onTouchEvent`, `dispatchKeyEvent` and the `InputConnection`:
//!    [`motion_event`], [`key`], [`ime_event`].
//!
//! The Activity must also expose the Java methods `jni.rs` calls back into for the IME
//! (`gpuiShowKeyboard`, `gpuiHideKeyboard`, `gpuiResetComposition`); `GpuiInputActivity`
//! in the example project is the reference implementation.
//!
//! # Threading contract
//!
//! - `render thread` — owns the `ALooper`, the `AndroidPlatform`, GPUI's `App` and the
//!   `ApplicationHandle` that keeps it alive. Everything GPUI touches stays here. It
//!   sleeps on the looper between commands and draws once per vsync that GPUI asked
//!   for (see [`super::frame_source`]).
//! - `Java UI thread` — calls the functions below. They only touch the command queue
//!   and a few atomics, never GPUI state.
//! - [`surface_destroyed`] **blocks** (bounded, [`RELEASE_WAIT`]) until the render
//!   thread has dropped the wgpu surface and its `ANativeWindow` reference. Past the
//!   bound it returns anyway: the render thread's own reference keeps the window object
//!   valid, and a surface whose destroy is outstanding is never attached or drawn into.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use gpui::{App, Application, ApplicationHandle};
use ndk::native_window::NativeWindow;

use super::platform::{AndroidPlatform, SharedPlatform};
use crate::android::{AndroidKeyEvent, TouchPoint};

/// The render thread's `ALooper`, so other threads can wake it.
static LOOPER: Mutex<Option<LooperPtr>> = Mutex::new(None);

/// Commands posted from the Java UI thread, drained on the render thread.
static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());

/// Set once the render thread is running; guards against a second spawn.
static STARTED: OnceLock<()> = OnceLock::new();

/// Surface handoff, as two counters instead of a flag.
///
/// [`surface_destroyed`] bumps `DESTROY_REQUESTED` on the Java UI thread *before*
/// posting, and waits until the render thread has raised `DESTROY_DONE` to that value.
/// A plain "released" flag raced: it was still `true` from the previous handoff when
/// `surfaceDestroyed` arrived before the render thread had even picked up the
/// matching `surfaceCreated`, so the wait returned at once and the render thread then
/// built a Vulkan surface on an abandoned BufferQueue
/// (`ERROR_NATIVE_WINDOW_IN_USE_KHR`, a panic inside wgpu-hal).
///
/// Each `SurfaceCreated` also records `DESTROY_REQUESTED` at post time: if the counter
/// has moved on by the time the render thread gets to it, that surface is already
/// being torn down and must not be touched.
static DESTROY_REQUESTED: AtomicU64 = AtomicU64::new(0);
static DESTROY_DONE: AtomicU64 = AtomicU64::new(0);
/// Bookkeeping for requested destroys, written only by [`surface_destroyed`] (with the
/// `DESTROY_REQUESTED` bump done under the same lock, so entries are in seq order).
///
/// - `pending`: `(seq, requested_at_ms)` per destroy. The stuck detector drops entries
///   with `seq <= DESTROY_DONE` and times the oldest remaining one, so a time is always
///   tied to its own destroy; the render thread never writes here, which removes the
///   old race on a shared "pending since" slot.
/// - `by_window`: latest destroy seq per `ANativeWindow` address (0 = unknown, which
///   means "any surface"). A `SurfaceCreated` is skipped only when *its own* window
///   was destroyed after it was posted, so a stale instance's destroy cannot cancel
///   the new instance's surface.
struct DestroyLog {
    pending: std::collections::VecDeque<(u64, u64)>,
    by_window: Vec<(usize, u64)>,
}
static DESTROY_LOG: Mutex<DestroyLog> = Mutex::new(DestroyLog {
    pending: std::collections::VecDeque::new(),
    by_window: Vec::new(),
});
/// Bound on `DestroyLog::by_window`; old entries only matter for surfaces still queued.
const DESTROY_LOG_WINDOWS: usize = 16;

/// Latest destroy seq requested for `addr` (or for an unknown surface).
fn destroyed_seq_for(addr: usize) -> u64 {
    let log = DESTROY_LOG.lock().expect("poisoned");
    log.by_window
        .iter()
        .filter(|(a, _)| *a == addr || *a == 0)
        .map(|(_, seq)| *seq)
        .max()
        .unwrap_or(0)
}

/// How long [`surface_destroyed`] blocks the Java UI thread. Far below the 5 s input
/// ANR, far above a frame. Running past it is *not* fatal: the render thread holds its
/// own `ANativeWindow` reference, so a late release only means the BufferQueue is
/// already abandoned when it gets there — every use of the window is guarded for that.
const RELEASE_WAIT: Duration = Duration::from_secs(2);

/// A destroy still unacknowledged after this long means the render thread is truly
/// stuck (not merely busy, e.g. in the ~2 s first GPU initialisation). Only then does
/// the 445a1d5 safety net exit the process.
const STUCK_AFTER: Duration = Duration::from_secs(10);

/// Retry schedule for a surface whose wgpu/Vulkan creation failed. After the last
/// step it keeps retrying at that interval while the surface is alive.
const SURFACE_RETRY_BACKOFF_MS: [u64; 6] = [16, 50, 100, 250, 500, 1000];

/// A live surface that still cannot be attached after this long means Home would stay
/// blank with nothing else to wake it (no new `surfaceCreated` is coming): fire the
/// safety net.
const ATTACH_GIVE_UP_AFTER: Duration = Duration::from_secs(20);

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

fn now_ms() -> u64 {
    epoch().elapsed().as_millis() as u64
}

/// A `surfaceDestroyed` has been requested that the render thread has not handled yet.
fn destroy_outstanding() -> bool {
    DESTROY_DONE.load(Ordering::SeqCst) < DESTROY_REQUESTED.load(Ordering::SeqCst)
}

/// Whether an `ANativeWindow` still has a live BufferQueue behind it. An abandoned one
/// answers `ANativeWindow_getWidth` with an error code (`-19`, `NO_INIT`). Vulkan's
/// `vkCreateAndroidSurfaceKHR` maps *any* `native_window_api_connect` failure —
/// including "BufferQueue has been abandoned" — to `ERROR_NATIVE_WINDOW_IN_USE_KHR`.
fn window_alive(window: &NativeWindow) -> bool {
    window.width() > 0 && window.height() > 0
}

std::thread_local! {
    /// Set while the render thread builds a wgpu surface. wgpu-hal `expect`s on
    /// `vkCreateAndroidSurfaceKHR`, so a window that dies between our liveness check
    /// and the call panics; [`guard_surface_op`] catches that and the panic hook
    /// must neither report it as fatal nor fire the safety net.
    static IN_SURFACE_OP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// True on the render thread while a surface is being built (see [`IN_SURFACE_OP`]).
pub(crate) fn in_surface_op() -> bool {
    IN_SURFACE_OP.with(|f| f.get())
}

fn guard_surface_op<T>(f: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    IN_SURFACE_OP.with(|flag| flag.set(true));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    IN_SURFACE_OP.with(|flag| flag.set(false));
    match result {
        Ok(result) => result,
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic".into());
            if !is_surface_creation_panic(&msg) {
                // A genuine bug (a RefCell borrow, a missing GPU context, ...), not
                // the transient wgpu-hal surface `expect`: do not turn it into a
                // silent retry loop. The panic hook stayed quiet because the flag
                // was set, so take the safety net here, then keep unwinding.
                log::error!("gpui-main: panic while attaching a surface: {msg}");
                safety_exit("panic while attaching a surface");
                std::panic::resume_unwind(payload);
            }
            Err(anyhow::anyhow!("surface creation panicked: {msg}"))
        }
    }
}

/// The panics worth retrying: wgpu-hal's `expect` on Vulkan surface creation
/// (`"AndroidSurface failed: ERROR_NATIVE_WINDOW_IN_USE_KHR"`) and similar
/// surface/swapchain creation failures.
fn is_surface_creation_panic(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("surface") || m.contains("swapchain") || m.contains("native_window")
}

/// Scale factor of the current surface (`f32` bits), for the platform-view hit test
/// in [`motion_event`], which runs on the Java UI thread and must not touch the window.
static SCALE_BITS: AtomicU32 = AtomicU32::new(0);

/// The `ANativeWindow` the renderer is currently attached to.
///
/// `SurfaceHolder.Callback` fires `surfaceCreated` **and** `surfaceChanged` for the
/// same `Surface`, and Vulkan allows only one surface per `ANativeWindow`: building a
/// second one fails with `ERROR_NATIVE_WINDOW_IN_USE_KHR`. So a repeat of the window
/// we already hold is treated as a resize, not as a re-attach.
static CURRENT_SURFACE: AtomicPtr<ndk_sys::ANativeWindow> = AtomicPtr::new(std::ptr::null_mut());

struct LooperPtr(*mut ndk_sys::ALooper);
// SAFETY: `ALooper_wake` is documented as safe to call from any thread.
unsafe impl Send for LooperPtr {}

enum Command {
    SurfaceCreated {
        window: NativeWindow,
        scale: f32,
        /// `DESTROY_REQUESTED` when this surface was handed over.
        generation: u64,
    },
    SurfaceDestroyed {
        /// The `DESTROY_REQUESTED` value this destroy acknowledges.
        seq: u64,
        /// `ANativeWindow` address of the surface being destroyed; 0 when unknown,
        /// which is treated as "whatever surface is current".
        window: usize,
    },
    Resumed,
    Paused,
    /// Input arrives on the Java UI thread but GPUI may only be touched from the
    /// render thread, so both go through the queue like everything else.
    Touch(TouchPoint),
    Key(AndroidKeyEvent),
}

/// `MotionEvent.getActionMasked()` values.
const ACTION_DOWN: u32 = 0;
const ACTION_UP: u32 = 1;
const ACTION_MOVE: u32 = 2;
const ACTION_CANCEL: u32 = 3;
const ACTION_POINTER_DOWN: u32 = 5;
const ACTION_POINTER_UP: u32 = 6;

/// One pointer of a `MotionEvent`, in physical pixels relative to the surface.
#[derive(Debug, Clone, Copy)]
pub struct Pointer {
    /// `MotionEvent.getPointerId(i)`.
    pub id: i32,
    pub x: f32,
    pub y: f32,
}

type Launch = Box<dyn FnOnce(&mut App) + Send>;
/// Applied to the `Application` before `run_embedded`, so a host can register things
/// that must exist before the first frame — an asset source, most importantly.
type Configure = Box<dyn FnOnce(Application) -> Application + Send>;

/// Request a pre-multiplied-alpha (see-through) surface for the window. Must be set
/// before the first surface arrives. Launcher patch: lets the wallpaper show through.
static TRANSPARENT: AtomicBool = AtomicBool::new(false);

/// Ask for a transparent window surface (call before [`start`]).
pub fn set_transparent(transparent: bool) {
    TRANSPARENT.store(transparent, Ordering::SeqCst);
}

/// Set by [`start_with_assets`], consumed when the app is built.
static CONFIGURE: Mutex<Option<Configure>> = Mutex::new(None);

/// GPUI's application, owned by the render thread.
struct HostApp {
    /// Consumed when the first surface arrives.
    launch: Option<Launch>,
    /// Keeps the `App` alive: `Platform::run` returns immediately on this path, so
    /// nothing else holds the `Rc<AppCell>`.
    handle: Option<ApplicationHandle>,
}

fn post(command: Command) {
    COMMANDS.lock().expect("poisoned").push(command);
    wake_render_thread();
}

fn wake_render_thread() {
    if let Some(looper) = LOOPER.lock().expect("poisoned").as_ref() {
        // SAFETY: the pointer stays valid for the lifetime of the render thread,
        // which is the lifetime of the process.
        unsafe { ndk_sys::ALooper_wake(looper.0) };
    }
}

/// Like [`start`], but also registers an [`gpui::AssetSource`] on the `Application`
/// GPUI builds on the render thread.
///
/// `Application::with_assets` consumes the builder before `run_embedded`, so a host that
/// only gets `&mut App` in its launch closure has no way to install one — anything
/// resolved through the asset source (icons, SVGs) would silently come back empty.
pub fn start_with_assets<A, F>(assets: A, launch: F)
where
    A: gpui::AssetSource,
    F: FnOnce(&mut App) + Send + 'static,
{
    *CONFIGURE.lock().expect("poisoned") = Some(Box::new(move |application: Application| {
        application.with_assets(assets)
    }));
    start(launch);
}

/// Start the render thread. Idempotent — later calls are no-ops, which is what makes
/// an Activity recreation cheap: the thread, the platform and the GPUI `App` all survive.
///
/// `launch` runs **on the render thread** once the first surface is available, with
/// the same `&mut App` an `Application::run` closure gets. The application is built
/// with `Application::run_embedded` and kept alive by this module.
pub fn start<F>(launch: F)
where
    F: FnOnce(&mut App) + Send + 'static,
{
    let mut launch: Option<Launch> = Some(Box::new(launch));
    STARTED.get_or_init(move || {
        std::thread::Builder::new()
            .name("gpui-main".into())
            .spawn(move || render_thread(launch.take().expect("launch closure")))
            .expect("spawn gpui-main");
    });
}

fn render_thread(launch: Launch) {
    // SAFETY: called once, on this thread, before anything registers with the looper.
    let looper = unsafe { ndk_sys::ALooper_prepare(0) };
    assert!(
        !looper.is_null(),
        "ALooper_prepare failed; AndroidDispatcher requires a looper on this thread"
    );
    *LOOPER.lock().expect("poisoned") = Some(LooperPtr(looper));
    log::info!("gpui-main: render thread started, looper={looper:p}");
    super::frame_source::install();

    // The platform must be built **here**: `AndroidDispatcher::new()` captures
    // `ALooper_forThread()`, and GPUI compares it against the calling thread forever after.
    let platform = Arc::new(AndroidPlatform::new(false));
    super::jni::set_host_platform(Arc::clone(&platform));

    let mut app = HostApp {
        launch: Some(launch),
        handle: None,
    };
    // A surface whose creation failed, to retry with bounded backoff.
    let mut retry: Option<PendingSurface> = None;

    loop {
        // Drain into a local first: a `for` over `COMMANDS.lock()…` would keep the
        // guard alive for the whole loop body (temporaries in the iterator expression
        // live until the loop ends), blocking every `post()` from the Java UI thread
        // while surfaces are rebuilt or the UI is first constructed.
        let commands: Vec<Command> = COMMANDS.lock().expect("poisoned").drain(..).collect();
        for command in commands {
            match command {
                Command::SurfaceCreated {
                    window,
                    scale,
                    generation,
                } => {
                    // A newer surface supersedes any pending retry (overwritten below).
                    let pending = PendingSurface {
                        window,
                        scale,
                        generation,
                        attempt: 0,
                        due: Instant::now(),
                        since: Instant::now(),
                    };
                    retry = attach_surface(&platform, pending, &mut app);
                }
                Command::SurfaceDestroyed { seq, window: target } => {
                    if retry
                        .as_ref()
                        .is_some_and(|p| target == 0 || p.addr() == target)
                    {
                        retry = None;
                    }
                    let current = CURRENT_SURFACE.load(Ordering::SeqCst) as usize;
                    if target == 0 || target == current {
                        if let Some(win) = platform.primary_window() {
                            // Drops the wgpu surface (and the swapchain's BufferQueue
                            // connection) and our `ANativeWindow` reference; keeps the
                            // renderer's atlas alive for the next surface.
                            win.term_window();
                        }
                        CURRENT_SURFACE.store(std::ptr::null_mut(), Ordering::SeqCst);
                        log::info!("gpui-main: surface released (destroy #{seq})");
                    } else {
                        // A stale Activity's surface that was already replaced (or
                        // never attached): nothing of ours is bound to it.
                        log::info!(
                            "gpui-main: destroy #{seq} is for a surface no longer attached; acknowledged"
                        );
                    }
                    DESTROY_DONE.fetch_max(seq, Ordering::SeqCst);
                }
                Command::Resumed => {
                    platform.did_become_active();
                    if let Some(win) = platform.primary_window() {
                        win.set_active(true);
                    }
                }
                Command::Paused => {
                    platform.did_enter_background();
                    if let Some(win) = platform.primary_window() {
                        win.set_active(false);
                    }
                }
                Command::Touch(point) => match platform.primary_window() {
                    Some(win) => win.handle_touch(point),
                    None => log::warn!("gpui-main: touch dropped — no window"),
                },
                Command::Key(event) => {
                    if let Some(win) = platform.primary_window() {
                        win.handle_key_event(event);
                    }
                }
            }
        }

        if retry.as_ref().is_some_and(|p| Instant::now() >= p.due) {
            let pending = retry.take().expect("checked");
            retry = attach_surface(&platform, pending, &mut app);
        }

        platform.tick();
        platform.flush_main_thread_tasks();
        if crate::TEXT_INPUT_DIRTY.load(Ordering::Acquire) {
            // Software-keyboard text bypasses GPUI's invalidator; the frame
            // callback turns it into a forced render.
            super::frame_source::schedule_frame();
        }
        let window = platform.primary_window();
        // Never draw into a surface that is being torn down: the destroy is queued
        // (or about to be) and is handled at the top of the next iteration.
        let can_draw =
            window.as_ref().is_some_and(|win| win.is_active()) && !destroy_outstanding();
        if can_draw && super::frame_source::take_frame() {
            if let Some(win) = &window {
                win.request_frame();
            }
        }

        // Sleep on the looper until a command, a dispatcher task or the vsync
        // callback for a wanted frame arrives; the timeout only covers delayed
        // dispatcher tasks and the clock fallback without a choreographer.
        let mut timeout =
            super::frame_source::poll_timeout(platform.next_delayed_due(), can_draw);
        if let Some(pending) = &retry {
            timeout = timeout.min(pending.due.saturating_duration_since(Instant::now()));
        }
        // SAFETY: called only from the thread that owns this looper.
        unsafe {
            ndk_sys::ALooper_pollOnce(
                timeout.as_millis().min(i32::MAX as u128) as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
    }
}

/// A surface handed over by Java, possibly waiting for a retry.
struct PendingSurface {
    window: NativeWindow,
    scale: f32,
    generation: u64,
    attempt: usize,
    due: Instant,
    /// When the first attach attempt was made.
    since: Instant,
}

impl PendingSurface {
    fn addr(&self) -> usize {
        self.window.ptr().as_ptr() as usize
    }
}

/// Attach `pending` to the renderer. Returns it back (with the next due time) when
/// creation failed and is worth retrying.
fn attach_surface(
    platform: &Arc<AndroidPlatform>,
    mut pending: PendingSurface,
    app: &mut HostApp,
) -> Option<PendingSurface> {
    if destroyed_seq_for(pending.addr()) > pending.generation {
        // `surfaceDestroyed` for this surface has already been requested: it is
        // being (or has been) torn down. Building on it is what panicked before.
        log::info!("gpui-main: skipping a surface that was destroyed before it was attached");
        return None;
    }
    if !window_alive(&pending.window) {
        log::warn!(
            "gpui-main: surface is already abandoned ({}×{}); waiting for the next one",
            pending.window.width(),
            pending.window.height()
        );
        return None;
    }
    let window = pending.window.clone();
    match on_surface_created(platform, window, pending.scale, app) {
        Ok(()) => None,
        Err(err) => {
            if pending.since.elapsed() >= ATTACH_GIVE_UP_AFTER {
                // The surface is alive and Home is in front, so no new
                // `surfaceCreated` will come: without this Home stays blank forever.
                log::error!(
                    "gpui-main: surface attach still failing after {} attempts: {err:#}",
                    pending.attempt + 1
                );
                safety_exit("surface attach failed permanently");
                return None;
            }
            let delay = SURFACE_RETRY_BACKOFF_MS
                .get(pending.attempt)
                .or(SURFACE_RETRY_BACKOFF_MS.last())
                .copied()
                .expect("non-empty backoff");
            log::warn!(
                "gpui-main: surface attach failed (attempt {}), retrying in {delay} ms: {err:#}",
                pending.attempt + 1
            );
            pending.attempt += 1;
            pending.due = Instant::now() + Duration::from_millis(delay);
            Some(pending)
        }
    }
}

fn on_surface_created(
    platform: &Arc<AndroidPlatform>,
    window: NativeWindow,
    scale: f32,
    app: &mut HostApp,
) -> anyhow::Result<()> {
    let incoming = window.ptr().as_ptr();
    if CURRENT_SURFACE.load(Ordering::SeqCst) == incoming {
        // `surfaceChanged` for a surface we are already rendering into: the size may
        // have changed, but the Vulkan surface must not be rebuilt.
        if let Some(existing) = platform.primary_window() {
            existing.handle_resize();
        }
        return Ok(());
    }

    if let Some(existing) = platform.primary_window() {
        // Recreated Activity (or a resumed one): re-attach the new surface to the
        // renderer we already have. GPUI's scene cache and the texture atlas survive.
        let gpu = platform.gpu_context();
        if let Err(err) = guard_surface_op(|| existing.init_window(window, gpu)) {
        // `init_window` already left the window inert; make sure nothing believes
        // a surface is attached while the retry backs off.
        existing.set_active(false);
        CURRENT_SURFACE.store(std::ptr::null_mut(), Ordering::SeqCst);
        return Err(err);
    }
        CURRENT_SURFACE.store(incoming, Ordering::SeqCst);
        log::info!("gpui-main: surface re-attached to existing window");
        // The Java `InputProxy` died with the old Activity while GPUI still
        // considers the same field focused; ask the new Activity for the IME.
        super::jni::restore_keyboard();
        existing.set_active(true);
        return Ok(());
    }

    // First surface: create the window, then let the host build its UI.
    let transparent = TRANSPARENT.load(Ordering::SeqCst);
    match guard_surface_op(|| platform.open_window(window, scale, transparent)) {
        Ok(win) => {
            CURRENT_SURFACE.store(incoming, Ordering::SeqCst);
            win.set_active(true);
            log::info!("gpui-main: first window opened");
            if let Some(launch) = app.launch.take() {
                // Without an `AndroidApp` to drive, `AndroidPlatform::run` invokes the
                // callback immediately and returns — the shape `run_embedded` expects.
                // The handle is what keeps the `App` alive afterwards.
                let mut application =
                    Application::with_platform(SharedPlatform::new(Arc::clone(platform)).into_rc());
                if let Some(configure) = CONFIGURE.lock().expect("poisoned").take() {
                    application = configure(application);
                }
                app.handle = Some(application.run_embedded(launch));
            }
        }
        Err(err) => return Err(err.context("open_window failed")),
    }
    Ok(())
}

/// Hand a `Surface` to the render thread. Call from both `surfaceCreated` and
/// `surfaceChanged`; a repeat of the surface already held is treated as a resize.
pub fn surface_created(window: NativeWindow, scale: f32) {
    check_stuck();
    SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);
    let generation = DESTROY_REQUESTED.load(Ordering::SeqCst);
    post(Command::SurfaceCreated {
        window,
        scale,
        generation,
    });
}

/// Last-resort detector: a destroy the render thread has not handled for
/// [`STUCK_AFTER`] means it will never draw again.
fn check_stuck() {
    let oldest = {
        let done = DESTROY_DONE.load(Ordering::SeqCst);
        let mut log = DESTROY_LOG.lock().expect("poisoned");
        while log.pending.front().is_some_and(|&(seq, _)| seq <= done) {
            log.pending.pop_front();
        }
        log.pending.front().map(|&(_, at)| at)
    };
    if oldest.is_some_and(|at| now_ms().saturating_sub(at) > STUCK_AFTER.as_millis() as u64) {
        safety_exit("render thread has not released a surface for 10 s");
    }
}

/// Take the surface back and **block until the render thread has let go of it**.
///
/// Call this from `SurfaceHolder.Callback.surfaceDestroyed` before returning to the
/// framework, otherwise the `Surface` is torn down underneath a thread that may be
/// inside `ANativeWindow_lock`.
///
/// `window` is the `ANativeWindow` address of the surface going away (0 if unknown).
/// Call it for *every* `surfaceDestroyed`, including a stale Activity instance's: the
/// render thread then tears down only if that surface is the one it holds.
pub fn surface_destroyed(window: usize) {
    check_stuck();
    let seq = {
        let mut log = DESTROY_LOG.lock().expect("poisoned");
        let seq = DESTROY_REQUESTED.fetch_add(1, Ordering::SeqCst) + 1;
        log.pending.push_back((seq, now_ms()));
        log.by_window.retain(|(a, _)| *a != window);
        log.by_window.push((window, seq));
        if log.by_window.len() > DESTROY_LOG_WINDOWS {
            log.by_window.remove(0);
        }
        seq
    };
    post(Command::SurfaceDestroyed { seq, window });

    let deadline = Instant::now() + RELEASE_WAIT;
    while DESTROY_DONE.load(Ordering::SeqCst) < seq {
        if Instant::now() >= deadline {
            // The render thread is busy (the first GPU initialisation alone takes
            // ~2 s on a Pixel 10a). Letting Java proceed is safe: our
            // `ANativeWindow` reference keeps the window object alive, its
            // BufferQueue merely becomes abandoned, and the render thread neither
            // attaches nor draws into a surface whose destroy is outstanding.
            log::warn!(
                "gpui-main: render thread busy; surface #{seq} will be released late"
            );
            return;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// Last-resort recovery (commit 445a1d5): a render thread that panicked or missed a
/// surface handoff never draws again, so a Home app is better off exiting — the
/// system restarts it with a fresh surface. The surface lifecycle is meant to make
/// this unreachable; if it fires, it is a bug and is logged as loudly as we can.
///
/// Build with `TANG_NO_SAFETY_EXIT=1` to disable the exit while reproducing failures.
pub(crate) fn safety_exit(reason: &str) {
    for _ in 0..3 {
        log::error!("gpui-main: SAFETY NET FIRED ({reason}) — this is a bug");
    }
    if option_env!("TANG_NO_SAFETY_EXIT").is_some() {
        log::error!("gpui-main: safety exit disabled at build time (TANG_NO_SAFETY_EXIT); staying alive");
        return;
    }
    log::error!("gpui-main: {reason}; exiting so the system restarts Home");
    std::process::exit(0);
}

/// Deliver a whole `MotionEvent`.
///
/// `action` is `getActionMasked()`, `action_index` is `getActionIndex()`, and
/// `pointers` lists every pointer in index order (`getPointerId(i)`, `getX(i)`,
/// `getY(i)`), in physical pixels relative to the surface. The per-pointer fan-out
/// (`POINTER_DOWN`/`POINTER_UP` collapsed to `DOWN`/`UP` for the affected pointer
/// only) is the same one [`super::jni`] applies on the `android-activity` path.
///
/// Returns `false` when the touch lands on a platform view. The host should then
/// return `false` from `onTouchEvent` so the Java view hierarchy handles it.
pub fn motion_event(action: u32, action_index: usize, pointers: &[Pointer]) -> bool {
    let registry = crate::platform_view::PlatformViewRegistry::global();
    if registry.active_view_count() > 0 {
        let primary_index = match action {
            ACTION_POINTER_DOWN | ACTION_POINTER_UP => action_index,
            _ => 0,
        };
        if let Some(primary) = pointers.get(primary_index) {
            let scale = f32::from_bits(SCALE_BITS.load(Ordering::Relaxed)).max(f32::EPSILON);
            if registry.hit_test(primary.x / scale, primary.y / scale) {
                log::debug!("gpui-main: touch hits platform view, skipping GPUI dispatch");
                return false;
            }
        }
    }

    for (index, pointer) in pointers.iter().enumerate() {
        let touch_action = match action {
            ACTION_DOWN => ACTION_DOWN,
            ACTION_UP => ACTION_UP,
            ACTION_MOVE => ACTION_MOVE,
            ACTION_CANCEL => ACTION_CANCEL,
            ACTION_POINTER_DOWN if index == action_index => ACTION_DOWN,
            ACTION_POINTER_UP if index == action_index => ACTION_UP,
            _ => continue,
        };
        post(Command::Touch(TouchPoint {
            id: pointer.id,
            x: pointer.x,
            y: pointer.y,
            action: touch_action,
        }));
    }
    true
}

/// Deliver a key event. `action` is `0` for down and `1` for up.
///
/// The unicode character is resolved here rather than in Java so that the mapping stays
/// identical to the `android-activity` path.
pub fn key(key_code: i32, action: i32, meta_state: i32) {
    let unicode_char = super::jni::unicode_char_for_key_event(key_code, action, meta_state);
    post(Command::Key(AndroidKeyEvent {
        key_code,
        action,
        meta_state,
        unicode_char,
    }));
}

/// Forward an IME update from a host-owned `InputConnection`.
///
/// Mirrors what [`super::jni`]'s `nativeIme` does for `GpuiInputActivity`, exposed
/// publicly so a host with its own Activity class can route its own JNI entry point
/// here. Safe to call from the Java UI thread — the event is queued, not applied.
///
/// `kind` matches the Java side: `0` composing, `1` commit, `2` delete-surrounding,
/// `3` delete-in-code-points, `4` done/dismiss.
pub fn ime_event(session: u64, kind: i32, text: String, start: usize, end: usize) {
    super::text_input::enqueue(super::text_input::ImeEvent {
        session,
        kind,
        text,
        start,
        end,
    });
}

pub fn resumed() {
    post(Command::Resumed);
}

pub fn paused() {
    post(Command::Paused);
}
