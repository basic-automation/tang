# Motion Framework (Tang): spec

> Status: framework built (`crates/motion`, crate `tang-motion`) and wired into the app for motion-polish items 0–3, the toggle and the chip row. Not run on the phone; checks are host tests and `cargo ndk` only. §13 is the migration guide for the rollout session.
>
> **Override from the user (supersedes §0 bullet 5, §5 "raises the refresh rate", §8.3 and §11 step 5):** Tang never forces a refresh rate. No `ANativeWindow_setFrameRate*`, no `preferredDisplayModeId`, no `preferredRefreshRate`. Android's adaptive refresh decides; the framework measures whatever rate it picks and must hold up to 120 Hz (8.3 ms) with ~no dropped frames.
> Branch inputs: `claude/motion-polish-350e40` (spec items 0–3) and `motion-entrances` (presets and Presence). Phase 3.7 items A–R are re-expressed here as presets.

## 0. Where this spec departs from the request

- **Presentation timestamps are not available.** [Certain] wgpu exposes no present-timing feedback, and gpui-mobile throws away the choreographer time it does get (`frame_source.rs:172`). The clock is therefore driven by the choreographer `frameTimeNanos`. On API 33+ it upgrades to `AChoreographer_postVsyncCallback` and uses `expectedPresentationTimeNanos`, which is the closest thing to a presentation timestamp Android offers here. A "presentation timestamp" in this spec means that value.
- **"Clamped dt" must not slow animations down after a hitch.** [Certain] The branch's `raw_dt.min(1/30)` makes animations fall behind wall time after a dropped frame. A closed-form spring can jump any distance exactly. dt is clamped only to a **stall cap of 250 ms**, which covers resume-from-background and debugger pauses. Below that cap the animation catches up.
- **"Closed form evaluated at t" and "retarget preserving velocity" conflict if t is measured from the start.** [Certain] Resolution: each Spring keeps state `(x, v, target)` and advances it with the closed-form *propagator* over `dt`. That is exact for any dt and frame-rate independent, and a retarget simply keeps `(x, v)`. A Spring does not keep a start time.
- **A per-view registry alone cannot give "one frame request per window".** Each view gets an `Animator`, and each window gets a `FrameClock` that the Animators register with. The clock issues the single `request_animation_frame`.
- ~~`Surface.setFrameRate` / `preferredDisplayModeId`~~ Superseded: all refresh-rate votes were removed (see status note).

## 1. Rules (non-negotiable)

1. **Nothing pops.** Every mount and unmount, and every value change that is visible, goes through a Presence, Transition, Spring or Tween. A reduced duration is fine; zero is not.
2. **Reduce motion shortens, never cuts.** `motion_k ∈ [0.25, 1]` multiplies *time*: a spring's stiffness is scaled by `1/k²` and a tween's duration by `k`. The value is never 0. Under reduce motion, translation distances are also scaled by 0.5, so content still moves but travels less.
3. **Never lag under the finger.** While a value is held, it equals the finger position for that frame. No spring sits between the finger and the content.
4. **Interruptible and velocity-continuous.** Every spatial animation is a Spring with state. Tweens are used only for non-spatial values (alpha, colour) where velocity is not visible. When a Tween is interrupted, the new one starts from the current value.
5. **No subtree scale.** [Certain] gpui can only clip, translate, change alpha, and scale an element by itself. `grow_from` is built from a clip rect plus a child translate. "Scale" applies only to leaf elements: icons, images, and a single quad.

## 2. Module layout

```
crates/motion/                     (new crate, no gpui-mobile dependency, gpui-pre only)
  src/lib.rs        re-exports, MotionEnv, tokens
  src/clock.rs      FrameClock (per window), FrameStamp, refresh detection, stall cap
  src/spring.rs     SpringCfg, Spring<T>, propagator cache, energy settle
  src/animatable.rs Animatable trait + impls (f32, Point, Size, Bounds, Oklab, Corners)
  src/tween.rs      Tween<T>, Easing (incl. cubic-bezier, sampled_easing shim)
  src/timeline.rs   Timeline, Keyframes, Stagger
  src/animator.rs   Animator (per view), slots, ValueRef, tick()
  src/velocity.rs   VelocityTracker (3-sample, timestamped, least-squares)
  src/gesture.rs    PanValue (hold → release handoff)
  src/presence.rs   Presence<K>, PresenceState
  src/transition.rs Transition presets (fade, slide, rise, grow_from, scale, crossfade, collapse)
  src/list.rs       AnimatedList<K> (keyed FLIP)
  src/shared.rs     SharedElement (rect morph between two places)
  src/presets.rs    RoundButton, Toggle, ChipRow, Menu, Hint, Page, Sheet, Popover, Toast…
  src/probe.rs      FrameStats (debug), perfetto markers
  src/tokens.rs     HOLD LIFT LAUNCH SETTLE SLIDE PAGE FADE CLOSE + durations
crates/ui           depends on motion; extension traits (StyledMotionExt) live in ui/src/motion_ext.rs
vendor/gpui-mobile  frame_source.rs / frame_pacer.rs / window.rs changes (§8)
```

[Likely] A separate crate is better than `crates/ui/src/motion/`. It lets `crates/core` (pager, drawer) and `crates/ui` share one solver without the dependency cycle that forced core to keep its own Euler spring. If a new crate is unwanted, the same file list goes under `crates/ui/src/motion/` and core moves its pager onto ui.

## 3. Time: FrameClock

```rust
#[derive(Clone, Copy)]
pub struct FrameStamp {
    pub vsync_ns: i64,          // choreographer frameTimeNanos (CLOCK_MONOTONIC)
    pub present_ns: Option<i64>,// API33 expectedPresentationTimeNanos
    pub interval_ns: i64,       // measured refresh period (8_333_333 at 120 Hz)
    pub frame_index: u64,
}

pub struct FrameClock {
    now_ns: i64,                // animation time = present_ns.unwrap_or(vsync_ns + interval_ns)
    dt: f32,                    // seconds, 0 < dt <= STALL_CAP
    active: u32,                // count of moving slots across registered Animators
    touching: bool,
    k: f32,                     // MotionEnv::time_scale()
    stats: FrameStats,          // debug only
}
pub const STALL_CAP: f32 = 0.250;

impl FrameClock {
    pub fn global(window: &Window) -> &mut Self;          // stored in window extension map
    pub fn begin_frame(&mut self, stamp: FrameStamp);     // called by platform before layout
    pub fn now(&self) -> Instant;                          // mapped from now_ns, for legacy callers
    pub fn dt(&self) -> f32;
    pub fn wants_frame(&self) -> bool { self.active > 0 || self.touching }
}
```

- Animation time targets the time the frame will be **shown**, not when it is built. [Likely] This removes the 1–2 ms phase jitter described in the map's risk 3.
- If the platform supplies no stamp (desktop preview, tests), the clock falls back to `Instant::now()` snapped to the measured interval. Tests inject stamps directly.
- `dt = clamp(now − prev, 0, STALL_CAP)`. The first frame after idle uses `dt = interval`. It never uses the idle gap.

### MotionEnv (centralised scaling)

```rust
pub struct MotionEnv { pub reduce: bool, pub animator_scale: f32 /* Settings.Global.ANIMATOR_DURATION_SCALE */ }
impl MotionEnv {
    /// Time multiplier, never 0. animator_scale 0 ("animations off") maps to the reduce floor.
    pub fn time_scale(&self) -> f32 {
        let s = if self.animator_scale <= 0.0 { 0.25 } else { self.animator_scale.clamp(0.25, 10.0) };
        if self.reduce { (s * 0.5).max(0.25) } else { s }
    }
    pub fn distance_scale(&self) -> f32 { if self.reduce { 0.5 } else { 1.0 } }
}
```

The app must not call `cx.reduce_motion()` anywhere. GPUI's `with_animation` paths cut under reduce motion (`animation.rs:300, 407`), so they are migrated off (§10).

## 4. Primitives

### 4.1 Animatable

```rust
pub trait Animatable: Copy + 'static {
    const DIM: usize;                       // ≤ 4
    fn to_lanes(self) -> [f32; 4];
    fn from_lanes(l: [f32; 4]) -> Self;
}
// impls: f32 (1), Point<Pixels> (2), Size<Pixels> (2), Bounds<Pixels> (4: x,y,w,h),
// Oklab (3: colour animates in OKLab, converted to Rgba at read), Corners<Pixels> (4)
```

Each lane is an independent 1-D spring that shares the config. [Certain] For a linear damped spring this matches a vector spring exactly, so there's no reason to couple the lanes.

### 4.2 SpringCfg and the propagator

```rust
#[derive(Clone, Copy, PartialEq)]
pub struct SpringCfg { pub k: f32, pub c: f32, pub m: f32 }
pub mod tokens {
    pub const HOLD:   SpringCfg = SpringCfg::new(600., 22., 1.);
    pub const LIFT:   SpringCfg = SpringCfg::new(400., 28., 1.);
    pub const LAUNCH: SpringCfg = SpringCfg::new(300., 16., 1.);
    pub const SETTLE: SpringCfg = SpringCfg::new(500., 18., 1.);
    pub const SLIDE:  SpringCfg = SpringCfg::new(500., 28., 1.);
    // PAGE / FADE / CLOSE imported verbatim from motion-polish branch
}
impl SpringCfg {
    pub const fn new(k: f32, c: f32, m: f32) -> Self;
    pub fn scaled(self, time_k: f32) -> Self;   // k/τ², c/τ  (same ζ, τ× slower)
    pub fn zeta(self) -> f32;
}

/// 2×2 state-transition matrix for (x−target, v) over dt; exact for under/critical/over-damped.
struct Propagator { a: [[f32; 2]; 2] }
```

- The propagator is computed in f64 and then stored as f32. [Certain] The same algebra appears in gpui `spring.rs:43,87` (`SpringConfig::step`/`propagator`). It's reused through a thin wrapper if the API is public; if not, ~40 lines are ported with a test against it.
- **Cache:** each Animator keeps a small cache (`SmallVec<[(SpringCfg, dt_bits, Propagator); 4]>`). At a steady 120 Hz, dt repeats, so one `exp`/`sin`/`cos` call per config per frame covers every spring in the view.

### 4.3 Spring<T>

```rust
pub struct Spring<T: Animatable> {
    x: [f32; 4], v: [f32; 4], target: [f32; 4],
    cfg: SpringCfg,
    mode: Mode,               // Free | Held { tracker: VelocityTracker }
    rest: RestThreshold,      // derived from Unit
}
pub enum Unit { Dp, Alpha, Colour, Angle }   // decides settle thresholds

impl<T: Animatable> Spring<T> {
    pub fn new(at: T, cfg: SpringCfg, unit: Unit) -> Self;
    pub fn get(&self) -> T;
    pub fn velocity(&self) -> T;
    pub fn target(&self) -> T;
    pub fn set_target(&mut self, t: T);           // retarget: keeps x and v
    pub fn with(&mut self, cfg: SpringCfg);       // swap config mid-flight, keeps x and v
    pub fn jump(&mut self, t: T);                 // only for layout corrections that are invisible
    pub fn hold(&mut self, at: T, stamp_ns: i64); // finger owns value; velocity sampled
    pub fn release(&mut self, target: T);         // v := tracker.estimate(); Free
    pub fn impulse(&mut self, dv: T);
    pub fn is_moving(&self) -> bool;
    fn tick(&mut self, p: &Propagator) -> bool;   // returns still-moving
}
```

**Settle by energy.** The spring is at rest when `½·k·|x−target|² + ½·m·|v|² < E_rest` **and** `|x−target| < ε_x`. On rest it snaps exactly to target and sets v = 0. The thresholds are given in device units and multiplied by `window.scale_factor()` once per frame:

| Unit | ε_x | ε_v |
|---|---|---|
| Dp | 0.25 px (physical) | 4 px/s |
| Alpha | 1/512 | 0.02 /s |
| Colour (OKLab L) | 1/1024 | 0.01 /s |

[Likely] 0.25 physical px is below what a viewer can perceive at the 10a's density, so the snap is invisible and is not a "cut".

### 4.4 VelocityTracker

```rust
pub struct VelocityTracker { s: [(i64 /*ns*/, [f32; 4]); 4], n: u8 }
impl VelocityTracker {
    pub fn push(&mut self, t_ns: i64, x: [f32; 4]);
    /// Least-squares slope over samples within 50 ms of the newest (≥2, ≤3 used).
    /// Returns 0 if the newest sample is >40 ms old (finger stopped before lift).
    pub fn estimate(&self, now_ns: i64) -> [f32; 4];
}
```

It uses the motion-event timestamps (`MotionEvent.getEventTime`, already carried in gpui-mobile input). It does not use frame stamps, because touch is sampled at 240 Hz and frames are not. The tracker is a fixed-size array with no heap allocation.

### 4.5 Tween<T> and Easing

```rust
pub enum Easing { Linear, Standard, Emphasized, Decel, Accel, Bezier(f32,f32,f32,f32), Spring(SampledSpring) }
pub struct Tween<T: Animatable> { from: [f32;4], to: [f32;4], t: f32, dur: f32, ease: Easing }
impl<T: Animatable> Tween<T> {
    pub fn to(&mut self, to: T, dur_ms: u32, ease: Easing); // from := current value (no pop)
    pub fn get(&self) -> T; pub fn is_moving(&self) -> bool;
}
/// Compatibility shim: precomputes settle_time ONCE at construction (fixes per-call search).
pub struct SampledSpring { cfg: SpringCfg, settle: f32 }
pub fn sampled_easing(cfg: SpringCfg, eps: f32) -> SampledSpring;
```

Tweens drive alpha, colour, and anything without a visible velocity. `t` advances by `dt / (dur · time_scale)`.

### 4.6 Timeline, Stagger, Keyframes

```rust
pub struct Timeline<const N: usize> { tracks: [(f32 /*start s*/, Track); N], t: f32 }
pub enum Track { Tween(SlotId), Spring(SlotId /*fired at start*/), Call(fn(&mut Animator)) }

pub struct Stagger { step_ms: u16 /*24*/, cap: u8 /*8*/ }
impl Stagger { pub fn delay(&self, i: usize) -> f32 { (i.min(self.cap as usize) as f32) * self.step_ms as f32 / 1000. } }

pub struct Keyframes<T: Animatable, const N: usize> { frames: [(f32 /*0..1*/, T, Easing); N], dur: f32 }
```

The defaults are 24 ms per step with a cap of 8, so every item after the 8th starts with the 8th. That bounds a long list's entrance to about 190 ms of delay.

### 4.7 Animator and ValueRef

```rust
pub struct Animator {
    springs: SlotMap<SpringSlot>,  // pre-sized; slot types are enum-dispatched, no Box<dyn>
    tweens:  SlotMap<TweenSlot>,
    timelines: SmallVec<[TimelineSlot; 4]>,
    moving: u32,
    cache: SmallVec<[(SpringCfg, u32, Propagator); 4]>,
}
#[derive(Clone, Copy)] pub struct ValueRef<T> { slot: SlotId, _t: PhantomData<T> }

impl Animator {
    pub fn spring<T: Animatable>(&mut self, at: T, cfg: SpringCfg, unit: Unit) -> ValueRef<T>;
    pub fn tween<T: Animatable>(&mut self, at: T) -> ValueRef<T>;
    pub fn get<T: Animatable>(&self, r: ValueRef<T>) -> T;          // cheap, read many times
    pub fn spring_mut<T>(&mut self, r: ValueRef<T>) -> &mut Spring<T>;
    pub fn free(&mut self, r: ValueRef<impl Animatable>);
    /// Once per frame, before layout. Returns whether anything is still moving.
    pub fn tick(&mut self, clock: &FrameClock, env: &MotionEnv) -> bool;
}
```

**Driver contract.** A view holds an `Animator` as a field. At the top of `render`:

```rust
let moving = self.anim.tick(FrameClock::global(window), &MotionEnv::get(cx));
FrameClock::global(window).report(moving); // clock requests ONE frame for the window if any view reported true
```

- The clock calls `window.request_animation_frame()` once per frame, at the end of the frame, if `active > 0 || touching`. **Components never call `request_animation_frame`.**
- Idle means the clock makes no request, so the platform posts no choreographer callback. That gives zero idle frames, the same as today's demand-driven loop.
- `tick` is idempotent within a frame (it is keyed by `frame_index`), so a view rendered twice does not double-step.
- Many elements can read one `ValueRef`. For example, a sheet's `p` drives the scrim alpha, the panel translate and the handle opacity.

[Likely] This keeps today's cost: the whole view's `render` and layout run on each animation frame. The framework reduces the damage by animating only paint-time properties (§9). Avoiding render entirely would need gpui changes, which are out of scope.

## 5. Gesture-driven value

```rust
pub struct PanValue<T: Animatable> { r: ValueRef<T>, origin: T, axis: Axis, rubber: Option<Rubber> }
impl<T: Animatable> PanValue<T> {
    pub fn down(&mut self, a: &mut Animator, t_ns: i64);         // stops spring where it is (no jump)
    pub fn moved(&mut self, a: &mut Animator, delta: T, t_ns: i64); // hold(origin+delta) — exact, no lag
    pub fn up(&mut self, a: &mut Animator, t_ns: i64, snap: impl Fn(T, T /*vel*/) -> T); // release(snap(x,v))
}
pub struct Rubber { pub min: f32, pub max: f32, pub k: f32 /*0.55*/ }
```

`FrameClock::set_touching(true)` keeps frames coming while a finger is down (it does not vote for a refresh rate).

## 6. Presence and Transitions

### 6.1 Presence

```rust
pub enum PresenceState { Entering, Present, Exiting, Gone }
pub struct Presence { p: ValueRef<f32> /*0 = gone, 1 = present*/, state: PresenceState, transition: Transition }
impl Presence {
    pub fn new(a: &mut Animator, t: Transition, initially: bool) -> Self;
    pub fn show(&mut self, a: &mut Animator);    // target 1; from Exiting reverses with velocity
    pub fn hide(&mut self, a: &mut Animator);    // target 0
    pub fn mounted(&self) -> bool;               // false only when Gone
    pub fn state(&self, a: &Animator) -> PresenceState;
    pub fn apply<E: Styled + ParentElement>(&self, a: &Animator, el: E) -> E; // paint-time props only
}
```

`mounted()` returns true until `p` has settled at 0. The parent does `if pres.mounted() { child = pres.apply(&anim, child) }`. A keyed `PresenceMap<K>` (`SmallVec` up to 8, then `Vec` reused across frames) handles children that come and go.

### 6.2 Transition presets

All of them are functions of one `p ∈ [0,1]` (with overshoot allowed), applied at paint time:

| Preset | Effect at p | Default driver |
|---|---|---|
| `fade()` | alpha = p | Tween FADE (ms from motion-polish) |
| `slide(dir, dp)` | translate (1−p)·dp·dir·distance_scale; alpha = min(1, 2p) | Spring SLIDE |
| `rise(dp)` | slide(Up, dp) + alpha | Spring LIFT |
| `grow_from(anchor: Bounds)` | clip rect = lerp(anchor, final, p); child translate = lerp(anchor.origin − final.origin, 0, p); alpha = smoothstep(0, 0.3, p) | Spring LIFT |
| `scale(from)` | leaf-only `scale = lerp(from, 1, p)` (icons and images; debug_assert that the element has no children) | Spring HOLD |
| `crossfade_value()` | old value alpha = 1−p, new value alpha = p, both laid out in a stack | Tween FADE |
| `collapse_height()` | height = measured·p. **This is the only preset that relayouts.** It is reserved for list removal. | Spring SETTLE |
| `scrim(max)` | alpha = max·p | follows the parent Presence's `p` |

The entrance patterns from `motion-entrances` map onto these: page slide → `slide`, sheet rise → `rise` + `scrim`, popover → `grow_from`, list insert/remove → `AnimatedList`, value crossfade → `crossfade_value`, icon pop-in → `scale(0.6)` + `fade`, toast rise → `rise(16)`.

## 7. Composite components

### 7.1 AnimatedList<K>

```rust
pub struct AnimatedList<K: Eq + Hash + Copy> { items: SmallVec<[Row<K>; 16]>, enter: Transition, exit: Transition, stagger: Stagger }
struct Row<K> { key: K, presence: Presence, offset: ValueRef<Point<Pixels>>, last_bounds: Bounds<Pixels> }
impl<K> AnimatedList<K> {
    pub fn sync(&mut self, a: &mut Animator, keys: &[K]);   // diff: insert → Entering (staggered), removed → Exiting + collapse
    pub fn after_layout(&mut self, a: &mut Animator, key: K, b: Bounds<Pixels>); // FLIP: offset += old−new, spring → 0
}
```

FLIP works through translate: the new layout is applied at once, an offset equal to `old − new` is added, and the offset springs to 0. Velocity carries over if a second reorder arrives mid-flight. `after_layout` hooks into a `canvas` prepaint that reads bounds, so the correction lands on the next frame. [Guessing] That means a one-frame late correction at 8.3 ms, so the first frame of a reorder shows rows at their new spots. To avoid it, the bounds of the previous frame are cached and used to predict the new ones; the cache is used whenever the order is the only change.

### 7.2 SharedElement

```rust
pub struct SharedElement { rect: ValueRef<Bounds<Pixels>>, radius: ValueRef<Corners<Pixels>>, active: bool }
impl SharedElement {
    pub fn fly(&mut self, a: &mut Animator, from: Bounds<Pixels>, to: Bounds<Pixels>, cfg: SpringCfg);
    pub fn retarget(&mut self, a: &mut Animator, to: Bounds<Pixels>);  // e.g. folder slot moved
    pub fn overlay<E>(&self, a: &Animator, el: E) -> impl IntoElement; // drawn in window overlay layer, absolutely positioned
}
```

During flight the source and destination elements are hidden with alpha 0, and a proxy leaf (an icon image) is drawn in the overlay at `rect`. Example: icon → folder slot.

### 7.3 Existing Phase 3.7 motions as presets

| Today | Preset | Built from |
|---|---|---|
| `RoundButtonMotion` (pill.rs FOCUS/PRESS/LAUNCH) | `presets::RoundButton { press: Spring<f32> HOLD, focus: Spring<f32> LIFT }` | leaf scale + alpha |
| `ToggleMotion` | `presets::Toggle { knob: Spring<f32> SETTLE, track: Tween<Oklab> }` | translate + colour |
| `ChipRowMotion` (chip_row.rs:353–515) | `presets::ChipRow { underline: Spring<Bounds> SLIDE }` + a widths cache stored in `SmallVec<[f32; 12]>` | clip/translate |
| Menu motion (menu.rs:691, 728) | `presets::Menu = Presence(grow_from(anchor))` + `Stagger` for rows | §6.2 |
| `HintMotion` (hint.rs) | `presets::Hint = Presence(rise(8))` with a Timeline for the auto-hide | no empty-canvas frame pump |
| results_motion.rs | `AnimatedList<ResultKey>` | §7.1 |
| Pager / drawer (core) | `PanValue<f32>` + PAGE / SLIDE | §5 |
| Sheet `m.p` / `m.scrim` | `Presence(rise)` + `scrim` sharing one `ValueRef` | §6 |

## 8. 120 Hz pipeline (gpui-mobile)

1. **Pass the time through.** In `frame_source.rs`, `on_vsync` stores `frame_time_nanos` in an `AtomicI64` next to `FRAME_DUE`. On API ≥ 33, `AChoreographer_postVsyncCallback` is used instead, and `AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos(data, preferred_index)` is stored as well. The host loop builds a `FrameStamp` and hands it to `FrameClock::begin_frame` through a window-level hook (`Window::set_frame_stamp`, a small vendored patch).
2. **Measure the interval.** `REFRESH_INTERVAL` becomes runtime state: the median of the last 8 vsync deltas, seeded from `AChoreographer_registerRefreshRateCallback` (API 30+). The pacer's "behind, draw now" threshold becomes `interval`, not 16.7 ms. The fallback clock uses the same value. [Certain] This fixes the double-vsync penalty (map risk 2).
3. **No refresh-rate vote (built).** The window's `ANativeWindow_setFrameRate*(120)` on create and Java `setAnimating` (`preferredRefreshRate`) were removed. The adaptive-refresh policy picks the rate for battery; the clock and pacer follow the measured interval, so motion is exact at 60/90/120/144 Hz and the pacer serves an overrunning frame at once at whatever rate is active.
4. **Present mode:** keep `Mailbox` with latency 2 for now. [Guessing] `Fifo` with latency 1 may cut a frame of latency at 120 Hz, but that is left as a measured experiment (§9), not part of the spec.

## 9. Frame budget and measurement

- The budget is **8.3 ms** per frame at 120 Hz, with a target of p95 < 7 ms of CPU from `render` through submit.
- **Design rule:** presets animate only translate, alpha, clip, colour, and leaf scale. `collapse_height` is the only exception that relayouts, and it lasts no more than 1 per list op.
- **No per-tick allocation.** Slots are pre-sized `SlotMap`s, propagators are cached in `SmallVec`, and `chip_w` moves into a cached `SmallVec<[f32; 12]>`. This is enforced by a test (§10).
- **FrameStats** (debug builds and the `motion-stats` feature) keeps a ring of the last 240 frame intervals and CPU times. When an "animation burst" ends (active goes from >0 to 0), it logs `tag=motion frames=N refresh=120 dropped=D p50=.. p95=.. worst=..` with `dropped = round(interval_sum / measured_interval) − N`. This replaces the ad-hoc "ws switch frames" log (branch ui.rs:7890).
- **Perfetto:** `ATrace_beginSection("tang:anim_tick")`, `"tang:render"` and `"tang:submit"`, plus `ATrace_setCounter("tang:active_anims", n)`. A new config `scripts/perfetto/motion.pbtxt` reuses the `feed-trace.sh` summariser.
- **Host benchmark:** `cargo bench -p motion`, covering `Animator::tick` with 64 springs and render of the home view in the preview crate. CI fails if tick exceeds 50 µs.

## 10. Tests (host, `cargo test -p motion`)

| Test | Assertion |
|---|---|
| `closed_form_vs_rk4` | For ζ ∈ {0.3, 0.7, 1.0, 1.5} and the 5 tokens, the propagator matches RK4 at dt = 1e-5 to within 1e-4 relative error at every sample |
| `framerate_independent` | One spring stepped at 60/90/120/144 Hz and at jittered dt (±30%) gives the same x at t = 50, 100, 200, 400 ms to within 1e-3 px, and the same settle frame time to within one interval |
| `retarget_velocity_continuous` | A mid-flight `set_target` and `with(cfg)` leave v unchanged across the call; the jump in x is 0 |
| `hold_release_handoff` | Synthetic finger at 240 Hz, 1000 dp/s, lift: v after release is 1000 ± 3% and x is continuous; a pause of more than 40 ms before lift gives v = 0 |
| `stall_cap` | A 2 s gap advances 250 ms, and the next frame is normal |
| `settle_energy` | It settles inside the ε bounds at scale factors 2.625 and 1.0; there's no endless micro-oscillation (it reaches rest in less than 3 s for every token) |
| `zero_alloc_tick` | A `#[global_allocator]` counter wraps `tick()` for 1000 frames with 64 springs, 16 tweens, a Timeline and an AnimatedList sync of unchanged keys; the alloc count is 0 |
| `presence_lifecycle` | show → Entering → Present; hide mid-enter → Exiting with v preserved; `mounted()` stays true until rest at 0 and then becomes false; show during Exiting reverses without remounting |
| `reduce_motion_never_cuts` | With reduce on and animator_scale = 0: every preset takes at least 1 frame and no more than base duration × 0.5 + one interval; the first frame's value differs from its endpoint |
| `no_idle_frames` | Once everything settles, `wants_frame()` is false within one frame; the clock makes no request |
| `stagger_cap` | delay(20) == delay(8) == 192 ms |
| `sampled_easing_shim` | Same output as today's `sampled_easing`, and settle_time is computed exactly once (call-count probe) |

`cargo ndk -t arm64-v8a check` must pass for the gpui-mobile changes. Device verification is deferred until the phone is free.

## 11. Migration (in order; each step builds and ships on its own)

1. **Create the `motion` crate** with spring, propagator, Animatable, tween, tokens and tests. No callers yet.
2. **Remove duplicates:** delete the three `fn spring()` copies (icon.rs:54, pill.rs:93, menu.rs:77) and the inline `(600,22,1)` / `(400,28,1)` in menu.rs:691,728 → `motion::tokens`. Replace `sampled_easing` with the shim (settle time cached); `menu.rs:231 spring_since` stops searching on every frame.
3. **Land FrameClock and MotionEnv**, using the `Instant` fallback first. Read `ANIMATOR_DURATION_SCALE` through LauncherBridge. Replace `motion_k` (branch ui.rs:83) with `MotionEnv::time_scale()`, which is never 0.
4. **Pass vsync through gpui-mobile:** stamp passthrough, measured interval, and pacer threshold (§8.1–8.2). Check with `cargo ndk`.
5. **High-refresh vote:** `CHANGE_FRAME_RATE_ALWAYS`, `preferredDisplayModeId`, and the 300 ms hysteresis, driven by the clock (§8.3). Remove the slide-only `setAnimating` calls (bundle_view.rs:135, ui.rs:7405).
6. **Port core `motion.rs`** (Euler spring) onto `motion::Spring`. The pager, drawer and sheet move to `PanValue` and `Presence`. Delete the `raw_dt.min(1/30)` clamp. Merge with the motion-polish branch first, because it owns these lines.
7. **Port the ui one-shots** (icon.rs progress/animated_icon, hint.rs, chip_row.rs, results_motion.rs) to Animator slots. Delete the empty-canvas frame pump in hint.rs:181 and the `window.refresh()` calls in chip_row.
8. **Replace gpui `with_animation`** in pill.rs, icon.rs and menu.rs with presets (§7.3). This removes the reduce-motion cut at gpui animation.rs:300 and 407.
9. **Land the Presence, Transition, AnimatedList and SharedElement presets** and implement the motion-entrances spec on them. Turn on a lint script (`scripts/check-motion.sh`) that fails if `request_animation_frame`, `Instant::now()` or `reduce_motion()` appear in `crates/{app,ui,core}` outside `motion`.
10. **FrameStats and perfetto markers.** Device pass when the phone is free: p95, dropped frames, and confirm the panel actually reports 120 Hz during animation and drops back when idle (check with `dumpsys SurfaceFlinger --frametimeline` / the refresh-rate overlay).

## 12. Open questions

- [Guessing] Does gpui-pre expose `SpringConfig::propagator` publicly? If not, port it (~40 lines) under test.
- [Likely] When the 10a is idle and drops below 60 Hz with LTPO, the first touch frame may arrive late. Hysteresis plus the touch-down vote should cover it; this needs measuring.
- Should `collapse_height` be replaced with a clip and a translate of the rows below? That avoids relayout but needs AnimatedList to own every row offset. Default for now: yes inside AnimatedList, relayout everywhere else.
## 13. As built, and the rollout migration guide

### 13.1 What landed (branch `motion-framework`)

| Piece | Where |
|---|---|
| Crate `tang-motion` (no gpui by default; `features = ["gpui"]` adds `Animatable` for `Point/Size/Bounds/Corners<Pixels>`) | `crates/motion` |
| Vsync passthrough: `gpui_mobile::android::frame_stamp() -> Option<FrameStamp { vsync_ns, interval_ns, frame_index }>`; interval = median of the last 8 back-to-back vsync deltas; `FramePacer` interval follows it (seeded at 8.33 ms) | `vendor/gpui-mobile/src/android/frame_source.rs`, `frame_pacer.rs` |
| Refresh-rate pinning removed (window create, Java `setAnimating`, bridge, callers) | `window.rs`, `LauncherBridge.java`, `android-bridge`, `bundle_view.rs`, `ui.rs` |
| `LauncherView.clock: FrameClock` fed by `frame_stamp()` (host fallback: monotonic ns) | `crates/app/src/ui.rs` `render` |
| `motion_k()` = `MotionEnv::time_scale()` (never 0); `motion_reduced()` gates optional flourishes | `ui.rs` |
| launcher-core `Spring` = closed-form propagator, no dt clamp, scale 0 → 0.25 floor | `crates/core/src/motion.rs` |
| Tokens, `sampled_easing` shim (settle cached), `spring_since` on tang-motion, `motion_ext::apply_look` | `crates/ui/src/{icon,pill,menu,motion_ext}.rs` |
| Toggle: `toggle_ex(.., k: f32)` (time scale, not a reduce cut); chip row: widths on the stack | `menu.rs`, `chip_row.rs` |
| `scripts/frame-check.sh` (gfxinfo framestats, SurfaceFlinger fallback, `tag=motion` lines) | `scripts/` |

Deviations from §3–§9, all deliberate:
- `present_ns` is always `None`: the API 33 `postVsyncCallback` path is not wired yet; animation time = `vsync + interval`.
- Rest thresholds are per `Unit` in value units (`Dp` 0.1 dp / 4 dp/s, `Progress` 1e-3 / 1e-2/s, `Alpha`, `Colour`, `Angle`), not multiplied by the scale factor. The rest speed is divided by the time scale, so a 2× faster spring rests in half the time.
- `Timeline` is a generic cue list `Timeline<C, N>` (`advance(dt, |cue| …)`), not slot-typed tracks. `Keyframes<T, N>` samples piecewise with per-segment easing.
- `Presence::apply` is `Presence::look(..) -> Look`; gpui application is `tang_ui::motion_ext::apply_look` (alpha + offset; clip and leaf scale stay with the caller).
- `AnimatedList::after_layout` corrects one frame late (no bounds prediction yet).
- Toggle press still uses gpui `with_spring` (now on HOLD scaled by `k`); gpui cuts it when `cx.reduce_motion()` is set. Move it to an `Animator` slot in the rollout.
- `spring_since` keeps its legacy "k ≤ 0 → at the end" branch for callers not yet on `motion_k`; the app no longer passes 0.
- The `tag=motion` burst log only sees what reports to `LauncherView.clock` (drawer, pager, folder, welcome). The other 18 `request_animation_frame` sites still request frames themselves.

### 13.1a Aligned with motion-entrances (branch `motion-entrances` 214ba81)

- **Tokens:** `CLOSE` = (700, 53, 1), critically damped. `GROW` = (600, 50, 1) is for heights and widths. The old CLOSE (700, 42) lives on as `FOLDER_CLOSE`, used only by the folder close and its catch bounce (motion polish 3), so that close is unchanged.
- **`SpringCfg::faster(s)`:** k/s², c/s.
- **`Stagger`:** `ENTER` is 24 ms with a cap of 8. `EXIT` is 12 ms with a cap of 4, used only for list removal.
- **`Pattern`:** the P1–P10 names (`Push{dir}`, `Sheet`, `Popover{anchor: Corner}`, `Item`, `Swap`, `Toast`, `Dot`, `Ring`, `Scrim(max)`, `Image`, `Custom(Transition)`). Each pattern carries the entrance spec's in and out springs and its in and out geometry; exits travel less.
- **`Presence`:** `Presence::new(a, pattern, initially)` · `set(a, visible, rm)` · `phase()` → `Phase::{Entering, Shown, Exiting, Gone}` · `settled()` · `interactive()` (false from the first exit frame) · `look()`. `PresenceState` remains as an alias.
- **Reduce-motion path:** `rm = MotionEnv::reduced()`. It animates α only on the FADE curve, 120 ms in and 80 ms out (`tokens::RM_IN_MS/RM_OUT_MS`). Heights and wrapper sizes still follow `p`, so layout never jumps. At animator scale 0.5× or 2×, motion stays full and runs through `MotionEnv::time_scale()`.
- **`PresenceList<K>`:** an alias of `AnimatedList<K>`. The default enter pattern is `Pattern::Item`.
- **`Swap<T>`:** keeps at most 2 values; a third retargets the newest and drops the oldest.
- **Not yet built:** `Look::size(from, to)` exists for P3/P4 wrapper sizes, but `Shown::child(idx)` closed-form stagger and the exit stagger are not wired into `AnimatedList`. The entrance spec's host-only `tang_ui::enter` (Instant-based `frame(now, visible, rm)`) maps onto these types: one `Animator` per view, with `Presence::set` called from render.

### 13.2 Public API (tang-motion)

```text
SpringCfg { k, c, m }  new · from_tuple · tuple · scaled(time_k) · zeta · omega · propagator(dt) · response(t) · settle_time(eps)
Spring<T>              new(at, cfg, Unit) · get/velocity/target · set_target · with(cfg) · to(t, cfg) · jump · set_state · impulse
                       hold(at, t_ns) · release(target, t_ns) · release_with(target, v) · is_moving · tick(&Propagator) · step(dt, k)
Tween<T>, Easing       to(v, ms, ease) (from current value) · tick(scaled dt) · Easing::{Linear, Standard, Emphasized, Decel, Accel, Bezier, spring(cfg)}
sampled                sampled_easing(cfg, eps) · cached(cfg) · since(cfg, elapsed, k) · Sampled::new(cfg) (static, one settle computation)
Animator               spring/tween → SpringRef<T>/TweenRef<T> · get/velocity/target/is_moving · set_target/to/with/jump/set_state/impulse
                       hold/release/release_with · tween_get/tween_to/tween_jump · free · tick(&FrameClock, &MotionEnv) -> moving count
FrameClock, FrameStamp begin_frame(stamp) · begin_frame_at(mono_ns) · dt · now_ns · refresh_hz · report(n) · set_touching · end_frame() -> want frame
MotionEnv              new(reduce, animator_scale) · time_scale() ∈ [0.25, 10] · distance_scale() · reduced()
Presence, Phase        new(a, Pattern|Transition, initially) · show/hide · set(a, visible, rm) · phase/mounted/settled/interactive/progress · look(a, ds) -> Look
Swap<T>                new(a, v) · set(a, v, rm) · items(a, ds) -> (T, Look)…
Pattern                Push{dir} Sheet Popover{anchor} Item Swap Toast Dot Ring Scrim(max) Image Custom · enter_spring/exit_spring · look(p, exiting, rm, ds)
Transition, Look       Fade · Slide(Dir, dp) · Rise(dp) · GrowFrom { anchor, to } · Scale(from) · CollapseHeight · Scrim(max) · crossfade(p)
AnimatedList<K>        new(enter, Stagger) · sync(a, keys, initial) · advance(a, dt) · after_layout(a, key, Rect) · look(a, key, ds) · rows()
SharedElement          new · fly(a, from, to, radius, cfg) · retarget · in_flight · rect · corner
PanValue, Rubber       down(a, t_ns) · moved(a, delta, t_ns) · up(a, t_ns, snap(x, v)) · Rubber::new(min, max, limit).apply(x)
Stagger, Timeline, Keyframes   Stagger::default() = 24 ms, cap 8 · Timeline::new([(t, cue); N]).advance(dt, f) · Keyframes::sample(t)
VelocityTracker        push(t_ns, lanes) · estimate(now_ns)   (≤ 3 samples within 50 ms; 0 if the finger stopped > 40 ms)
FrameStats, trace      frame(gap, interval) · burst_end -> BurstReport (frames, dropped, p50/p95/p99/worst, janky_pct) · trace::section(c"tang:…") · trace::counter
tokens                 HOLD LIFT LAUNCH SETTLE SLIDE PAGE FADE CLOSE GROW FOLDER_CLOSE DRAWER · FADE_MS CROSSFADE_MS RM_IN_MS RM_OUT_MS · ALL
SpringCfg::faster(s)   k/s², c/s (motion-entrances §2.2)
```

Counters and markers compile only in debug builds or with `--features tang-motion/motion-stats`.

### 13.3 Migration guide (rollout session)

Order: one surface per commit, `cargo test --workspace` + `cargo ndk … check -p launcher --tests` after each.

1. **Driver.** Views other than `LauncherView` (feed, recordings, bundle, edit, pager) either share the window clock or own an `Animator` and report to it. Pattern at the top of `render`:
   ```rust
   let env = MotionEnv::new(cx.reduce_motion(), self.anim_scale);
   let moving = self.anim.tick(&clock, &env);   // clock: the window's FrameClock (begin_frame already called this frame)
   clock.report(moving);
   // … build elements reading self.anim.get(ref) …
   if clock.end_frame() { window.request_animation_frame(); }   // exactly once per window
   ```
   Move `LauncherView.clock` to a window-level owner (a `Global` keyed by window, or pass `&mut FrameClock` down) when a second view needs it; then delete every other `request_animation_frame` in `crates/{app,ui,core}` (18 in ui.rs, `hint.rs:181` empty-canvas pump, chip_row `window.refresh()`).
2. **Stored-instant one-shots → slots.** `x_at: Option<Instant>` + `spring_since(at, now, CFG, k)` becomes `r: SpringRef<f32>` created once, `a.to(r, 1.0, tokens::X)` on the event, `a.get(r)` in render. This makes them interruptible with velocity. Where the start must stay an `Instant` (persisted, scheduled), use `tang_motion::sampled::since(cfg, elapsed, k)` (cached settle).
3. **Reduce motion.** Pass `motion_k(anim_scale, reduce)` (never 0) everywhere a `k` is taken; then delete the `if k <= 0.0 { return end }` branches in `menu.rs`, `chip_row.rs`, `results_motion.rs`, `icon.rs`, `pager_view.rs` (`follow_dx`, `edge_wobble_dx`) and `spring_since`. Use `MotionEnv::reduced()` only to skip optional flourishes. Never call `cx.reduce_motion()` to cut.
4. **gpui `with_animation` / `with_spring`** (pill.rs, icon.rs, menu.rs, toggle press): replace with Animator slots or `Presence` + `apply_look`; gpui cuts these under reduce motion (`animation.rs:300, 407`).
5. **Enter/exit (motion-entrances spec).** Map each site in its §4 table to its `Pattern` (P1 `Push`, P2 `Sheet`, P3 `Popover`, P4 `Item` via `PresenceList`, P5/P9 `Swap`, P6 `Image`, P7 `Scrim`, P8 `Toast`/`Dot`/`Ring`; for P10, use a `Tween` on the cached palette). For each mount/unmount: `Presence::new(a, Pattern::…, false)`, then call `set(a, visible, env.reduced())` from render, render while `mounted(a)`, style with `look(a, env.distance_scale())`, and gate taps on `interactive(a)`. Sheets: `Rise` + a second `Presence`/`Scrim` reading the same `p`. Popovers/folder: `GrowFrom { anchor, to }` (clip + child translate; never scale a subtree). Lists: `AnimatedList` (`sync` each render, `after_layout` from a canvas prepaint, `advance` after `tick`).
6. **Gestures.** Pager, drawer and sheet drags: `PanValue` over a `SpringRef<f32>` with `Rubber` at the edges; feed it motion-event times (ns), not frame times. `up(..)` hands the tracker velocity to the spring.
7. **Shared elements.** Icon → folder slot, folder preview apps: `SharedElement::fly`, hide both ends while `in_flight`, draw the proxy leaf in the overlay.
8. **Lint.** Add `scripts/check-motion.sh`: fail on `request_animation_frame`, `Instant::now()` used for animation, or `reduce_motion()` in `crates/{app,ui,core}` outside the driver.
9. **Measure** (phone, when free): `scripts/frame-check.sh pages`, `… drawer`, `… tap X Y` on a folder. Target: janky % ≈ 0 at whatever rate the panel reports, debug `tag=motion` p95 < 7 ms, p99 < 8.3 ms at 120 Hz. If SurfaceFlinger shows 120 Hz only intermittently, that is the adaptive policy, not a bug: do not add a vote.
