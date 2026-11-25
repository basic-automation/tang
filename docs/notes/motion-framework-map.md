The premise needs one correction before the map. A 120 Hz-capable panel does not mean Tang runs at 120 Hz today. [Certain] The window's 120 Hz request is "seamless only", the vsync pacer assumes 60 Hz, and the vsync timestamp is thrown away. So the frame pipeline needs fixing before (or alongside) any new component layer. Everything below comes from reading code; nothing was run.

## 1. Animation code in crates/

There are four different ways of driving animation right now.

**A. GPUI's own animation elements** (gpui-pre 0.3.6, `~/.cargo/registry/.../gpui-pre-0.3.6/src/elements/animation.rs`)
- [Certain] The spring element (:263–351) reads `Instant::now()` during layout, not at vsync. It steps with the closed-form solver in `spring.rs`, so the step size doesn't matter. It requests the next frame with `window.request_animation_frame()` (:349), keeps its state per element id, and changing the target keeps the velocity.
- [Certain] Reduce motion **cuts the animation**: the spring jumps straight to its target (:300–305), and timed animations jump to delta 1.0 (:407–414). This breaks the user rule "reduce motion shortens, never cuts".
- [Certain] `Animation::with_max_fps` (:452–466) schedules frames from a background timer plus `cx.notify` instead of from vsync. Nothing in crates/ uses it today; the framework should not use it either.
- [Certain] `sampled_easing` (`spring.rs:538`) runs `settle_time` on every call: a doubling search plus 32 bisection steps. There's no allocation, but it's wasted CPU.
- Where it's used: `crates/ui/src/pill.rs` (:200, 260, 377, 477, 499, 523, 595, 643, 676, 696), `icon.rs:134,156`, `menu.rs:691,728`.

**B. Timed one-shots based on `Instant`** (the caller stores `*_at: Option<Instant>`, `progress()` reads `Instant::now()` each frame, and if still moving it calls `request_animation_frame`)
- [Certain] `crates/ui/src/icon.rs:94–106` (`progress`) and `:113–120` (`animated_icon`). On the motion-polish branch: icon.rs:128–138, 188, 217–220, plus `welcome_curve` at :275–281.
- [Certain] `menu.rs:231` `spring_since` calls `sampled_easing(spring(cfg), 0.001)` **every frame** (the settle-time search again). It's reused by `hint.rs:14–15,181,192–239`, `chip_row.rs:21,353,491–515`, and `results_motion.rs` (instants at :275–432).
- [Certain] `hint.rs:181` keeps frames coming with an empty canvas whose paint calls `request_animation_frame`. chip_row uses `window.refresh()` (:493,501,509).
- [Likely] A one-shot that is interrupted restarts from zero, because `sampled_easing` always starts at rest. So these are not velocity-continuous.

**C. Hand-stepped springs integrated with `dt`** (`crates/core/src/motion.rs`)
- [Certain] On main it is semi-implicit Euler with 4 ms substeps, dt clamped to 0.1 (:23–43), and only one config (400, ζ 0.8).
- [Certain] The motion-polish branch (`.claude/worktrees/phase-6-implementation-8eeae2`, crates/core/src/motion.rs:19–91) adds `Cfg`, `scaled`, `zeta`, `with`/`retarget`/`hold`/`release`. The integrator is the same.
- [Certain] `dt` comes from `Instant::now()` in `render` (branch ui.rs:7878–7905, `raw_dt.min(1/30)`). It's used by the drawer (:7908), the pager (`pager_view.rs:290`), and the sheet `m.p`/`m.scrim` (ui.rs:2029–2030).
- [Certain] `motion_k` (branch ui.rs:83–85) returns 0 under reduce motion, and `step` then jumps to the end. That's another cut.

**D. Ad-hoc `request_animation_frame` and timers in the app**
- [Certain] 18 `request_animation_frame` calls in `crates/app/src/ui.rs` (:5442, 7342–7653, ...), 49 `Instant::now()` calls in ui.rs, and more in `bundle_view.rs:132` (ws_slide), `pager_view.rs:112,135`, `feed_view.rs:209,881`.
- [Certain] Timers: `ui.rs:870` (150 ms), `:1103` (1500 ms), `:663`, `rec_view.rs:450` (poll). [Likely] These are delays or state changes, not per-frame drivers.
- `crates/preview/src/main.rs:100–469` is a desktop harness that sequences with timers. It isn't on the device path.

**Duplication**
- [Certain] The same one-line `fn spring((k,d,m)) -> SpringConfig` is copied in `icon.rs:54`, `pill.rs:93`, and `menu.rs:77`.
- [Certain] Spring constants are copied too: pill `FOCUS_SPRING`/`PRESS_SPRING`/`LAUNCH_SPRING` duplicate icon's `LIFT`/`HOLD`/`LAUNCH`, and `menu.rs:691,728` hard-code `(600,22,1)` and `(400,28,1)` inline.
- [Certain] There are two spring solvers (GPUI's closed form and core's Euler) and two time models (start instant vs. accumulated dt).

**Per-frame allocation**
- [Certain] `chip_row.rs:355` builds a new `Vec` (`chip_w`) on every render. `chip_row.rs:244` re-measures only when the labels change.
- [Certain] The branch's slide diagnostics push into `slide_frames` (ui.rs:7884). That's fine.
- [Likely] The bigger per-frame cost is not allocation: it's a full `render()` → layout → paint of the whole view tree on every animation frame, because every one of these paths dirties the whole window.

## 2. gpui-mobile Android frame loop

- [Certain] **Demand-driven, no drawing when idle.** `vendor/gpui-mobile/src/android/frame_source.rs:1–39` (design notes) and `frame_pacer.rs`: a frame request posts one `AChoreographer_postFrameCallback` from a dedicated `gpui-vsync` thread (:133–169). The callback sets `FRAME_DUE` and wakes the main looper (:171–177). The host loop draws at most one frame per vsync (`host.rs:456–458`) and otherwise sleeps up to `IDLE_POLL_CAP` = 1 s (:55).
- [Certain] **The vsync timestamp is discarded.** `on_vsync(_frame_time_nanos, ...)` at frame_source.rs:171–172. Every animation samples `Instant::now()` later, during layout, so the phase jitters by however long the thread hop plus input handling took. Neither `postVsyncCallback` (API 33: vsync id, expected present time, deadline) nor any presentation-timing feedback is used.
- [Certain] **The pacer assumes 60 Hz.** `REFRESH_INTERVAL = 16_667 µs` (:57–61). At 120 Hz the "behind, so draw immediately" rule (frame_pacer.rs:86–107) only kicks in after 16.7 ms. A frame that takes 8.4–16.7 ms waits for an extra vsync instead, so a missed 120 Hz frame turns into roughly 60 Hz cadence. The no-choreographer fallback clock also runs at 60 Hz.
- [Certain] **The 120 Hz request is weak.**
  - `android/window.rs:96–138, 247–276` calls `ANativeWindow_setFrameRateWithChangeStrategy(120, DEFAULT compat, ONLY_IF_SEAMLESS=0)` (:100–102) on surface create (:464, :557).
  - [Likely] On a panel switching 60→120, seamless-only can be ignored when the mode change isn't seamless.
  - Java side: `LauncherBridge.java:156–172` `setAnimating` sets `WindowManager.LayoutParams.preferredRefreshRate` to the highest supported mode. It's only called for the workspace slide (`bundle_view.rs:135` on, `ui.rs:7405` off).
  - No `preferredDisplayModeId` is set, and `LauncherActivity.java:47–100` has nothing frame-rate related.
- [Certain] **Present mode is `Mailbox`** (`window.rs:1265`), with `desired_maximum_frame_latency: 2` (gpui-wgpu `wgpu_renderer.rs:423`). [Likely] Together with choreographer pacing this is acceptable, but presentation timing is not available through wgpu.
- [Certain] `momentum.rs` (577 lines) handles fling momentum inside gpui-mobile.

## 3. Perf tooling

- [Certain] `scripts/feed-trace.sh` with `scripts/perfetto/feed-scroll.pbtxt`: records a trace, runs scripted swipes on the feed, and summarises frames, janky frames, and per-thread CPU. It needs the phone.
- [Certain] `crates/feed/src/flog.rs:86` `frame_summary()` is in-app frame logging for the feed scroll (`feed_view.rs:857`).
- [Certain] The branch's ui.rs:7890–7902 logs "ws switch frames": frame count, dropped frames at 60/90/120 Hz inferred from the median interval, worst, and late frames.
- [Certain] `crates/spike/src/lib.rs:41–56` tracks `worst_ms` / `avg_ms`.
- [Guessing] I found no reusable per-animation frame-time probe and no host-side benchmark of render cost.

## Main 120 Hz risks, ranked

1. **The display may not actually run at 120 Hz.** Seamless-only `setFrameRate`, and `preferredRefreshRate` is raised only during workspace slides (window.rs:101, LauncherBridge.java:156).
2. **A missed frame costs two vsyncs.** The pacer's 60 Hz interval turns any frame over 8.3 ms into roughly 60 Hz cadence (frame_source.rs:61).
3. **Time isn't tied to vsync.** Every path samples `Instant::now()` during layout or render, and the choreographer's `frame_time_nanos` is dropped (frame_source.rs:172). At 8.3 ms per frame, ±1–2 ms of jitter is visible.
4. **Reduce motion cuts everywhere** (gpui animation.rs:300,407, branch `motion_k`), against the user rule. The framework has to own the reduce-motion scale instead of using `cx.reduce_motion()`.
5. **Two spring models.** The duration-based `sampled_easing` one-shots restart from rest when interrupted (not velocity-continuous), and they recompute settle time every frame (menu.rs:231, icon.rs:188/217/280). Core's Euler spring is velocity-continuous but uses a fixed 4 ms substep. The substep is fine for accuracy; the dt clamp at 1/30 s (branch ui.rs:7905) slows animations down after a hitch instead of catching up.
6. **The whole window re-lays out every animation frame.** Every driver dirties the whole view; nothing limits re-layout to the part that changed, and GPUI can't do subtree transforms. Animating only paint-time values (translate, alpha, clip, per-element scale) keeps layout constant, but render() still runs.
7. **Small per-frame allocations and duplication:** `chip_row.rs:355` `Vec`, three copies of `spring()`, and inline magic springs in `menu.rs:691,728`.

For a framework where the entrance/exit patterns and the Presence API are thin presets: one closed-form spring (reuse `SpringConfig::step`/`propagator` from gpui `spring.rs:43,87`) that holds pos/vel/target. Use it for held springs and one-shots alike, so `sampled_easing` drops out. Drive it from a per-window frame clock stamped with the vsync time, and have it report whether it is still moving. That way a single `request_animation_frame` covers the whole window and none is wired up per component. Reduce motion becomes a speed multiplier that is never zero. In gpui-mobile: pass `frame_time_nanos` through (or move to `postVsyncCallback` on API 33+), read the refresh interval from the display instead of the 16.7 ms constant, and request 120 Hz with change strategy ALWAYS whenever the clock has active animations.

Files that matter most:
- /mnt/deepmem/Development/launcher/vendor/gpui-mobile/src/android/frame_source.rs
- /mnt/deepmem/Development/launcher/vendor/gpui-mobile/src/frame_pacer.rs
- /mnt/deepmem/Development/launcher/vendor/gpui-mobile/src/android/window.rs
- /mnt/deepmem/Development/launcher/android/java/dev/physics515/launcher/LauncherBridge.java
- /mnt/deepmem/Development/launcher/crates/core/src/motion.rs
- /mnt/deepmem/Development/launcher/.claude/worktrees/phase-6-implementation-8eeae2/crates/core/src/motion.rs
- /mnt/deepmem/Development/launcher/crates/ui/src/{icon,pill,menu,hint,chip_row,results_motion}.rs
- /mnt/deepmem/Development/launcher/scripts/feed-trace.sh