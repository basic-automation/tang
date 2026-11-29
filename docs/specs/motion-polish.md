# Motion polish: pages, welcome back, folder grow

Owner: Phase 5, built on `tang_ui` and `launcher_core::motion`. Source: `docs/motion-gap-analysis.md`, recommendations #1–#3 and build-order step 1. House style follows `docs/specs/phase-3.7.md` items O–R. Design: Components → Motion tokens, and storyboards Home → "Page swipe", "Welcome back" and "Folder grow".

**This spec rests on an assumption that nobody has measured.** Items 1–3 assume the PAGE/FADE/CLOSE values feel right on the 10a. They come from M3 Expressive's ladder, not from Tang or Pixel. [Likely] they are sound starting points. [Guessing] they are final. Every value marked **(measure)** gets checked on the device before tuning stops.

**Rules that apply to every item below.** These are the gap analysis rules, plus two added in review.
- Spatial motion uses sticker springs and may bounce. Alpha and colour use FADE and never overshoot.
- Every spring is retargeted from its current pos and vel. Nothing restarts from rest.
- **Anything a touch or a retarget can interrupt runs on `Spring::with`.** One-shot `sampled_easing` is only for decorative motion that a touch jumps to its end (follow-through lag, the welcome rise, the puff, the wobble, the burst).
- Nothing lags under the finger.
- Haptics fire when the settle starts.
- gpui cannot scale a div subtree. Grow is a clipped rect plus translate, alpha and per-icon scale.
- dp values are powers of two or sums of two powers of two. rem values are exempt.
- **Motion scale.** Every spring and every one-shot reads `fn motion_k(&self, cx) -> f32` = `if cx.reduce_motion() { 0.0 } else { self.anim_scale }` (the rule already used at ui.rs:5754 `menu_k` and 7589). Springs pass it as `duration_scale`. One-shots divide their elapsed time by it. `motion_k == 0` shows end states. Direct manipulation still tracks the finger.

---

## 0 · Tokens and helpers

### Goal
Add three springs (PAGE, FADE, CLOSE) and one physics engine that every item uses, so retargeting and speed scaling work the same way everywhere.

### Current behaviour
- [Certain] `launcher_core::motion::Spring` (crates/core/src/motion.rs:5-47) has hard-coded `STIFFNESS = 400` and `DAMPING_RATIO = 0.8`. Only the drawer uses it, always through `Spring::new` (ui.rs:712, 1179, 3702, 4942, 5086, 5099, 5104, 5927). The only struct literal is inside `Spring::new` itself (motion.rs:17).
- [Certain] The sticker springs are `(k, c, m)` tuples in `tang_ui::icon::motion` (crates/ui/src/icon.rs:47-50). `SLIDE_SPRING` and `STAGGER_CAP = 8` are in results_motion.rs:22-24. They feed gpui `sampled_easing` for one-shot motion only. Nothing retargets them.
- [Certain] `stagger` is `tang_ui::icon::motion::stagger` (icon.rs:199-201, inside the module).
- [Certain] `tang_ui` does not depend on `launcher-core`.

### Behaviour

**Tokens**, in `tang_ui::icon::motion`, same tuple form:

| Const | (k, c, m) | ζ | 2% settle | Overshoot (4 ms Euler) | Use |
|---|---|---|---|---|---|
| `PAGE_SPRING` | (380.0, 31.0, 1.0) | 0.795 | < 280 ms | ~1.1% | page settle, page edge release, folder open |
| `FADE_SPRING` | (800.0, 57.0, 1.0) | 1.008 | ~200 ms | 0 | alpha, scrim, colour |
| `CLOSE_SPRING` | (700.0, 42.0, 1.0) | 0.794 | < 210 ms | ~0.9% | exits, folder close |

[Certain] ζ = c / (2√(km)); overshoots simulated with the same integrator as `Spring::step`. [Likely] they feel right. **(measure)**

**Generalised spring** in `launcher_core::motion`:
```rust
pub type Cfg = (f32, f32, f32); // (k, c, m)
pub struct Spring { pub pos: f32, pub vel: f32, pub target: f32, pub cfg: Cfg }
impl Spring {
    pub fn new(pos: f32, vel: f32, target: f32) -> Self; // = with(DRAWER, …), call sites unchanged
    pub fn with(cfg: Cfg, pos: f32, vel: f32, target: f32) -> Self;
    /// Semi-implicit Euler, 4 ms substeps, dt capped at 0.1 s, duration_scale 0 → jump.
    pub fn step(&mut self, dt: f32, duration_scale: f32);
    /// Move the goal; keep pos AND vel.
    pub fn retarget(&mut self, target: f32);
    /// Finger grabbed it: pos = p, vel = 0, target = p.
    pub fn hold(&mut self, p: f32);
    /// Finger let go: pos stays, vel = v (units/s), target = t.
    pub fn release(&mut self, v: f32, t: f32);
    pub fn settled(&self) -> bool; // |pos-target| < 0.001 && |vel| < 0.01
}
pub const DRAWER: Cfg = (400.0, 32.0, 1.0); // = 2·0.8·√400
pub fn scaled((k, c, m): Cfg, s: f32) -> Cfg { (k * s * s, c * s, m) } // s > 1 = faster, same ζ
```
- `STIFFNESS` and `DAMPING_RATIO` stay as `#[deprecated] pub const`, documented as the source of `DRAWER`. [Certain] nothing outside motion.rs reads them today.
- The app passes the `tang_ui` tuples into `Spring::with`, so tokens live in one place.
- `CLOSE_SPRING` ≈ `scaled(PAGE_SPRING, 1.36)` = (702.8, 42.16). The table keeps rounded literals.

**Stagger.** `tang_ui::icon::motion::stagger(start, i.min(STAGGER_CAP))`. `STAGGER_CAP` and `SLIDE_SPRING` move to `icon::motion`; `results_motion` imports them from there. No double re-export.

### Implementation
- crates/core/src/motion.rs: add `cfg`, `with`, `hold`, `release`, `retarget`, `DRAWER`, `scaled`. `should_open` unchanged.
- crates/ui/src/icon.rs `motion`: add the three tuples; move `SLIDE_SPRING`, `STAGGER_CAP` in.
- ui.rs: add `fn motion_k(&self, cx)`. The drawer tick (ui.rs:7400) switches from `self.anim_scale` to `motion_k(cx)`, which fixes the drawer ignoring reduce motion on desktop preview.

### Tests (launcher_core)
- `scaled((380.,31.,1.), 2.0) == (1520., 62., 1.)`; ζ matches within 1e-4.
- `retarget` keeps vel: 50 ms on PAGE toward 1.0 from rest, then `retarget(0.0)`: vel > 0, and one 4 ms step still moves pos up.
- `hold(0.3)` then any steps leaves pos at exactly 0.3.
- FADE 0 → 1 never exceeds 1.0 + 1e-4 over 2 s at 1/120 s.
- PAGE and CLOSE peak overshoot each in 1.005–1.025.
- 2% settle (`|pos − target| < 0.02` for good): PAGE < 280 ms, CLOSE < 210 ms.
- `settled()` true by 500 ms for PAGE, 400 ms for CLOSE.
- `duration_scale = 0` jumps for every cfg.
- Existing drawer tests pass through `Spring::new`.
- App: `motion_k` with reduce on and scale 1 → 0.

### Storyboard frames (build.py)
Components → Motion tokens: three curve plots (pos vs t, 0–400 ms) for PAGE, FADE, CLOSE captioned with (k, c, m), ζ, 2% settle, overshoot; a fourth shows PAGE against `scaled(PAGE, 1.36)`.

---

## 1 · Page swipe follows the finger

### Goal
Pages slide under the thumb 1:1. On release they settle onto the chosen page from the release velocity. The leading column follows through cheekily and catches up. The ends rubber-band.

### Current behaviour
- [Certain] `page_pan` (pager_view.rs:89-160) accumulates dx; at `|dx| ≥ 0.18·vw` (`FLIP`, line 25) it calls `go_page`, which sets `layout.current_page` (line 80) and plays ClockTick. A cut.
- [Certain] Momentum after a decided pan is swallowed for up to 3 s (lines 93-110). Android pans often arrive with no `Started` (comment at 88-91).
- [Certain] Only the current page renders (`pager_state`/`current_page`, pager_view.rs:43). It registers `icon_anchor`s and hit targets.
- [Certain] `flip_page` (ui.rs:3831) sets `current_page` directly via `next_grid`, skipping non-grid pages and possibly calling `insert_grid_after`. It bypasses `go_page`.
- [Certain] HOME sets `layout.current_page = None` (ui.rs:975), commented "Phase 5 animates it".
- [Certain] The drawer computes velocity over a 100 ms window (ui.rs:5090-5104) and decides with `should_open(progress, v, self.fling)`. ViewConfiguration slop is read at ui.rs:7350.

### Behaviour

**State machine** (`PageMotion`, in `LauncherView`):
```
Idle ──pan locks horizontal──▶ Tracking ──Ended/Cancelled──▶ Settling ──settled──▶ Idle
                                  ▲                              │
                                  └── touch-down / Started (grab)┘
```
`page_x: Spring` on `PAGE_SPRING`, in **rendered-slot** units. 0 = current page centred; −1 = next slot fully shown. The rendered row is pager order (all page kinds, Feed and Recordings included).

**Lock.** Horizontal once `|dx| > slop && |dx| > |dy|`; vertical on `|dy| > slop && |dy| > |dx|` (drawer and shade take it, `page_x` untouched). `slop` is the ViewConfiguration value (ui.rs:7350), the same for both axes so the drawer and pages never disagree near the diagonal. After the lock, tracking includes the slop already travelled, so the page jumps to meet the finger once. [Likely] invisible. **(measure)**

**Tracking.** `page_x.hold(base + page_dir()·dx / vw)`, `base` = page_x at the grab. Neighbours render at `(i + page_x)·vw`, translate only, with `interactive = false`: no hit targets, no `icon_anchor`s. Item 3's `from` and launch bounds read only the current page's anchors. Dock, search pill, workspace bar and wordmark stay fixed.

**Edge rubber-band.** Past the first/last page (`pager.swipe_target` → None), and both sides of a single page: overshoot x dp is drawn as `rubber(x, 48) = 48·(1 − 1/(x·0.55/48 + 1))`. The raw finger delta is kept, so dragging back retraces the curve. Why 48 dp and not R's `8·tanh(o/8)`: R stretches a list inside its own box; here the whole page moves and 8 dp would read as stuck. 48 = 32 + 16 lets the next-page absence read as "nothing there, gang". **(measure)**

**Release.** Decision order is explicit (`fn decide(progress, v, fling, has_target) -> Outcome`):
1. `!has_target` → **Edge**.
2. `|v| > fling` → Commit if v points toward the neighbour, else Cancel.
3. `progress > 0.4` → Commit, else Cancel.

`progress` is the un-rubber-banded fraction `|page_x − base|`; `v` is the drawer-style 100 ms velocity in px/s; `fling = self.fling.max(50.0)`. This replaces `FLIP = 0.18`.
- **Commit:** `go_page(target)` now (leave hooks, ClockTick **at settle start**); re-base `page_x.pos += ±1` (no visible jump); `page_x.release(clamp(v/vw, ±6 pages/s), 0.0)`. [Certain] at ±6 with 0.2 page left the peak is ~3.5% of vw. **(measure)** At most one page per gesture [Likely, as Launcher3].
- **Overshoot with no page beyond:** while the settling page has no neighbour in the direction of travel, the drawn overshoot past 0 goes through `rubber()`, so no blank strip shows.
- **Cancel:** `release(v/vw, 0.0)`, no haptic, no leave hooks.
- **Edge:** stays on PAGE: `page_x.release(v/vw, 0.0)` (velocity-continuous, grabbable). The "happy" bounce lives only on the end page's indicator dot: wobble with item O's ripple env, n = 4, a = 0.08, 280 ms, one-shot. No haptic on edge, in any mode.

**Follow-through** (release only, decorative one-shot). On commit the leading column (j = 0 = nearest the direction of travel, via `page_dir`) lags `lag = 6·clamp(|v| / (4·vw), 0, 1)` dp opposite to travel, decaying on `sampled_easing(SETTLE_SPRING)` from release; column j carries `lag·(cols − 1 − j)/(cols − 1)`. Grid icons only. A grab jumps it to 0.

**Interruption.**
- Any touch-down on home during Settling (root `MouseDown`, not only a pan `Started`) calls `page_x.hold(page_x.pos)` and becomes Tracking-pending with `base = pos`. The page stops dead under the finger. A tap that never locks just leaves the page to resume settling from rest on up.
- After a committed settle, a second flick may move one more page.
- Momentum swallow: a pan event with no `Started` during `ended_h` is still swallowed (today's rule, kept), but the window shrinks from 3 s to "until the momentum `Ended`, or `page_x` settled + 300 ms", whichever first. **(measure)**: does the 10a send `Started` on every new touch?

**Edge cases.**
- **Drag in progress:** `flip_page` routes through `go_page` (gaining leave hooks and haptic). If the target is adjacent in the rendered row, re-base by the signed slot distance and `release(0.0, 0.0)`: the page slides on PAGE under the dragged icon. If not adjacent (non-grid pages skipped), snap. The page created by `insert_grid_after` is adjacent by construction and is drawn by the neighbour renderer. Dwell timing unchanged.
- **HOME:** HOME during Tracking cancels the pan. Then if the home page is one slot away, `go_page(home)` with re-base and PAGE settle (or retarget if already Settling); otherwise snap.
- **Paused** (ui.rs:1162-1186) resets `hpan` to default and jumps `page_x` to its target (`pos = target, vel = 0`), so no stuck `hpan.start` can freeze the tick.
- **Edit mode:** identical; jiggle composes additively.
- **Single page / no neighbours:** rubber-band both sides, never commits.
- **Workspace switch mid-settle:** the switch wins; snap `page_x` to 0 (gap #8 out of scope).
- **New drawer gesture mid-settle:** `page_x` keeps settling underneath.
- **Folder or menu open:** no page pan (existing guards).
- **RTL:** [Likely] none in Tang today. All signs (dx, rubber side, follow-through j = 0, swipe targets) go through `fn page_dir(&self) -> f32` (1.0 now).
- **Accessibility:** TalkBack / switch scroll actions call `go_page` and play a PAGE settle from rest (jump under `motion_k == 0`); haptic unchanged.
- **Reduce motion / `motion_k == 0`:** tracking still 1:1; release jumps; no follow-through, no wobble; rubber-band while dragging, snaps back at once.

### Implementation
- pager_view.rs: `HPan { start, dx, dy, lock: Option<Axis>, samples: VecDeque<(Instant, f32)>, base: f32, ended_h }` replaces `dx/dy/done`; the debug log at line 92 changes to print `lock`. New `page_release(vw)`, pure `decide(...)`, `page_offset_px(vw)`. `FLIP` goes. `go_page` stays the commit point.
- ui.rs: field `page_x: Spring`; tick next to the drawer's (7400): `if self.hpan.lock != Some(H) && !self.page_x.settled() { step(dt, motion_k); request_animation_frame }`. Root `MouseDown` grabs. Grid render places current + neighbours in a clipped absolute row translated by `page_offset_px`, neighbours with `interactive = false` and only while `page_x ≠ 0` or tracking. `flip_page`, HOME (975) and `Paused` per above.
- tang_ui `icon::motion`: pure `rubber(x, d)`, `follow_lag(v_px_s, vw, j, cols)`.

### Tests
- `rubber(0, 48) == 0`; `< 48` up to x = 10 000; monotonic.
- `follow_lag` ≤ 6; 0 for the trailing column; 6 for j = 0 at `|v| ≥ 4·vw`; mirrored with `page_dir = −1`.
- `decide`: (0.39, 0, 50, true) → Cancel; (0.41, 0, 50, true) → Commit; (0.05, +60, 50, true) → Commit; (0.6, −60, 50, true) → Cancel; (any, any, any, false) → Edge.
- Re-base continuity: drawn offset before == after within 0.5 px.
- Grab: touch-down during Settling → drawn offset equals previous frame ± 0.5 px, vel == 0.
- Release at −8 pages/s from 0.2 → clamped, peak overshoot < 4%.
- `Paused` mid-settle leaves `page_x` settled and `hpan` empty.
- Four rapid flicks where the 2nd–4th lack `Started`: each moves one page after the shortened window.
- `motion_k == 0`: one step after release lands on target.

### Device checks
- Tang vs Pixel side by side (`adb shell screenrecord`, frame-stepped): frames to settle, overshoot, snap haptic, edge stretch, slop catch-up.
- Slow drag finger-to-page offset ≤ 1 px (`pointer_location`).
- 120 Hz with grid + neighbours + follow-through: no dropped frames (frame log as at ui.rs:7395).
- Fast flings through 4 pages: no stuck momentum, no eaten touch; whether every touch sends `Started`.
- Follow the phone-sharing protocol: claim/release the 10a, back up layout.toml, leave stayon usb on.

### Storyboard frames (Home → "Page swipe", Chevron + Topo, recoloured per wallpaper)
1. Rest, page 1 of 3. 2. Tracking at −30% (finger dot, both pages). 3. Commit release: leading column lags 6 dp ("follow-through, release only"). 4. Mid-settle at ~1.1% overshoot. 5. Settled on page 2, indicator updated, haptic glyph at frame 3. 6. Cancel at 25%, sliding back. 7. Edge stretch at the last page, 40 dp drawn for 120 dp finger. 8. Edge release on PAGE + indicator dot wobble. 9. Drag in progress, page sliding under the held icon. 10. Reduce motion: tracking frame, then the jump.

---

## 2 · Welcome back on return home

### Goal
Coming back from an app, home settles into place with a small staggered rise and the icon you launched gives a happy wiggle. Nothing already visible ever blinks.

### Current behaviour
- [Certain] `BridgeEvent::Resumed` (ui.rs:1108-1140) refreshes state and may call `show_keyboard()` for Search-first (1127-1130). Nothing animates.
- [Certain] The main launch is `actions::launch(&raw, bounds)` at ui.rs:5910 with only the app `id` and `raw` in hand; it clears query and snaps the drawer shut (5919-5929). Other paths (e.g. `launch_setting`, ui.rs:6370) don't go through it.
- [Certain] `Paused` (1162-1186) clears drag, press, sheet.
- [Likely] The system close animation plays over home, then home is just there.

### Behaviour

**State.**
```rust
pub struct Welcome {
    launched: Option<(AppId, Instant)>, // set at ui.rs:5910 on success only
    posed: bool,                        // rows are in the start pose (hidden under the app)
    at: Option<Instant>,                // start of the rise
    wiggle: Option<WiggleTarget>,       // resolved at arming: Cell | Dock | Folder(id)
    screen_off_since_launch: bool,
}
```
Settings and shortcut launches get no welcome.

**Pose at launch.** When `actions::launch` succeeds, set `launched` and `posed = true`: rows render in the start pose (+16 dp, alpha 0.85, face 0.94) while the app covers home. Nothing on screen changes from the user's view.

**Arming on `Resumed`**, called *before* the Search-first block. Pure `launcher_core::shell::welcome_ok(...)`; plays only if all hold:
- `launched` Some, `1 s ≤ elapsed ≤ 10 min` (`Instant` = CLOCK_MONOTONIC, which skips deep sleep: accepted, and backed by the next gate).
- `!screen_off_since_launch` (set on screen-off / ACTION_SCREEN_OFF).
- `!touch_down` (new field, set in the root mouse-down/up handlers).
- Drawer closed, `query` empty, no popup, folder closed (item 3 clears `folder_open` immediately on launch-from-card, so folder launches pass), not in edit mode.
- The Search-first keyboard is explicitly allowed; the pill rides its row.

On a special page (Feed, Recordings) the rise applies to the page content, no wiggle. [Guessing] fine; revisit after device check 2.

Armed: `at = now + WELCOME_DELAY` (0 ms, **(measure)**), resolve `wiggle` (home cell on the shown page, dock, or the folder containing it; from search or drawer only if also on home). Not armed: `posed = false` before the first paint, so rows show at rest with no jump. `launched` clears either way.

**Motion** (decorative one-shots from `at`, elapsed ÷ `motion_k`; rows top to bottom: wordmark/lowdown 0, grid rows 1…, dock last):
- **Offset:** +16 dp → 0 on `sampled_easing(SETTLE_SPRING)` from `stagger(at, i.min(STAGGER_CAP))`. ζ ≈ 0.40, so it overshoots ~4 dp: the happy landing.
- **Alpha:** 0.85 → 1.0 on `sampled_easing(FADE_SPRING)` from the same start. Never below 0.85.
- **Icon face scale:** 0.94 → 1.0 per icon on SETTLE. Labels don't scale.
- **Search pill and widgets:** row offset and alpha, no scale.

**Wiggle.** `IconMotion.settle_at = at + stagger(row) + 120 ms` on the resolved target, plus a mini burst: item O's ripple ring behind it at radius `icon/2 + 4` dp, n = 6, a = 0.06, 360 ms, `Theme::accent()`. No toast, no text, no copy.

**Haptic.** None; welcome is ambient. [Likely] Pixel has none either **(measure)**.

**Interruption.** Any touch-down jumps every row to its end state that frame; input works from frame one (Q's budget rule).

**Edge cases.**
- **Paused:** clears `at` and `posed` stays as set by a fresh launch only. A second launch mid-welcome re-poses (hidden under the app).
- **Screen on / unlock without a launch:** no welcome (gap #15).
- **Rotation during the welcome:** jump to end.
- **RTL:** vertical only.
- **`motion_k == 0`:** never pose, never welcome, no wiggle, no burst.

### Implementation
- ui.rs:5910: on success `welcome.launched = Some((id, now)); welcome.posed = true`.
- ui.rs:1108 `Resumed`: `arm_welcome()` first, then Search-first.
- Screen-off hook sets `screen_off_since_launch`; root mouse handlers set `touch_down`.
- `Paused`: clear `welcome.at`.
- Grid, dock and header renders read `welcome_row(i) -> (dy, alpha, face_scale, moving)`.
- tang_ui: `welcome_curve(now, start, k) -> (dy, alpha, scale, moving)` in icon.rs. **`tile()` gains `fx: TileFx { dx, dy, alpha, face_scale }`** (default identity) because `IconMotion` has no scale field (icon.rs:60-73) and `tile` builds its motion internally. Item 3 depends on this.
- Request frames while any row is `moving`.

### Tests
- `welcome_ok`: 0.9 s → false; 1.1 s → true; 10 min + 1 s → false; screen off since launch → false; touch down → false; drawer open → false; query non-empty → false; no launch → false; keyboard shown → true.
- `welcome_curve`: t = 0 → (16, 0.85, 0.94); alpha in [0.85, 1.0] over 0–1 s; dy ≥ −4.5 and 0 at end; `moving` false after the SETTLE duration; `k = 0` → (0, 1, 1, false); at `k = 2` the curve at 2t equals `k = 1` at t.
- Stagger: row 9 start == row 8 (cap 8).
- Touch-down: every row reports end state next frame.
- Folder launch then resume arms the welcome with `wiggle = Folder(id)`.
- Not-armed resume: `posed` false before first render.

### Device checks
- **Check 2 first:** onResume vs close-animation end; whether Tang shows behind it; that no frame shows rows at rest before the pose (sets `WELCOME_DELAY`, confirms the 0.85 floor).
- Side by side with Pixel's workspace scale-in.
- A 0.5 s visit gets no welcome; a launch + 30 min screen-off gets none.
- 120 Hz pacing with 6 rows + burst.
- Wiggle placement: dock, folder, from search.

### Storyboard frames (Home → "Welcome back", Chevron + Topo)
1. App closing into the icon (system, hatched "not ours"; rows already posed underneath). 2. t = 0: rows at +16 dp, alpha 0.85. 3. t = 72 ms: rows 0–3 rising, rest waiting. 4. t = 200 ms: ~4 dp overshoot on top rows, wiggle + burst on the launched icon. 5. Settled. 6. Touch-down mid-welcome: snap to end ("input wins"). 7. Reduce motion: frame 5 directly.

---

## 3 · Folder grows out of its icon

### Goal
The folder card grows out of the folder icon's own box and its apps fly out of the preview into their cells. Close runs the same path in reverse, faster, and the icon catches its apps with a bounce.

### Current behaviour
- [Certain] A tap (`on_mouse_up` on the whole tile, ui.rs:1806) sets `folder_open` (1808); opening is blocked while dragging (1805). The face is the inner `div().size(px(icon))` (1800). No face bounds are recorded.
- [Certain] `folder_card_view` (1819-1900): scrim `ca(bg, 0x8c)` with `.occlude()` (1847-1852), centred `tang_ui::card`, `card_w = min(vw − 48, 360)`, radius 20; grid `#folder-grid` with `overflow_y_scroll` (1836). Centred by flex: only `card_w` is numeric.
- [Certain] Closes, all instant: back `folder_open.take()` (1016), HOME (979), scrim (1857), drag take (3695). Drop-merge opens at 1932/1939. Launch-from-card (5912 reads `folder_open` as `from_folder`) never closes. `Paused` doesn't close.
- [Certain] Gates read `folder_open.is_none()` (e.g. 3496).
- [Certain] Preview: first 4 apps in 2×2, `mini = floor((icon − 12)/2)`, gap 2 (1718-1732); icons < 40 dp have no 2×2. Face radius `icon·0.3`. The dock folder tile is a separate render path.

### Behaviour

**State.** `folder_open` keeps today's meaning, "the card is interactive", and is cleared **at once** on close. The visual lives in:
```rust
pub struct FolderMotion {
    id: String,
    from: Bounds,     // live folder face bounds (canvas on the face div, keyed by folder id)
    p: Spring,        // 0 = icon, 1 = card; PAGE_SPRING open, CLOSE_SPRING close
    scrim: Spring,    // FADE_SPRING → alpha 0x8c·scrim
    opened_at: Instant,
    closing: bool,
    caught: bool,     // catch bounce fired
}
```
While `closing`, the card draws with no `occlude` and no hit-testing: input passes to home, gates see `folder_open == None`, a second back reaches the next layer, a long-press can't start a drag from it. Dropped when `p.settled()`.

**Card target.** `card_bounds` computed explicitly: x = (vw − card_w)/2, h = title + rows·cell + padding **(measure against today's flex layout)**, y centred minus the IME inset.

**Open** (tap on the folder face):
- `p.release(0.0, 1.0)` on PAGE; `scrim.retarget(1.0)` on FADE.
- **Rect** = `lerp_rect(from, card_bounds, max(p, 0))`, radius lerp(icon·0.3, 20); overshoot follows p. Drawn as `tang_ui::card` with `overflow_hidden`. In-card content is laid out relative to the **live** rect origin's final-size frame, so a retarget (IME) moves content with the rect, never jumping.
- **Shadow:** `shadow_drop(p) = 4·clamp((p − 0.9)/0.1, 0, 1)` dp.
- **Flying apps live in their own absolute layer above the card**, like the drag overlay, so neither the card clip nor `#folder-grid`'s scroll clip cuts them. The in-grid tile for app k is hidden until its flight lands, then the layer hands off.
- **Children are driven by `p`, both directions** (velocity-continuous, no LIFT curve; they inherit ζ 0.795): `k' = k.min(STAGGER_CAP)`, `p_k = clamp((p − k'·0.06)/(0.7 − k'·0.06), 0, 1)` on open.
  - Preview apps (k < 4): from preview slot centre at face scale `mini/icon` to their cell at scale 1, via `fly(k, p_k) -> TileFx`.
  - Rest (k ≥ 4): rise 6 dp and fade in by `p_k`.
- **Title row and Rename:** fade with `scrim`.
- **Icon puff** (decorative one-shot): face scale `1 + 0.08·sin(π·clamp(t/240 ms, 0, 1))` from `opened_at`, via `TileFx.face_scale`.
- **Haptic:** ClockTick at `opened_at`.
- **Input:** hit-testable from frame one.

**Close** (`fn close_folder(&mut self)`: back 1016, scrim 1857, drag take 3695, launch-from-card):
- Read the folder id first (launch path needs `from_folder`), then `folder_open = None`, `closing = true`, `p.cfg = CLOSE_SPRING; p.retarget(0.0)`, `scrim.retarget(0.0)`.
- Children follow `q = clamp(p/0.7, 0, 1)`, arriving before the rect lands; k ≥ 4 fade with q.
- **Catch:** the first frame `p ≤ 0` (rect reaches the icon), fire the icon's `IconMotion.settle_at = now` (SETTLE bounce, "catches its apps") and ClockTick: it's a commit like the page snap. `caught = true`. The rect lerp clamps at p ≥ 0, so the undershoot never draws smaller than the icon.
- **Launch from card:** close as above and launch at once; the app covers it.
- **HOME (979):** instant close (jump, no catch): HOME resets everything and the page may jump.
- **Paused:** jump `FolderMotion` to its end state; a closing one is dropped.

**Interruption.** A face tap during close: `p.cfg = PAGE_SPRING; retarget(1.0)`, keep vel, `folder_open = Some(id)`, `closing = false`; children re-map from q to `p_k` at the same p (the windows agree at p ≥ 0.7 and are both continuous). Back or scrim during open: `close_folder` (keeps vel).

**Edge cases.**
- **Dock folder:** its own face canvas on the dock render path. Rect grows upward from the dock; scrim covers the dock as today. Under a hidden dock (special page) no dock folder can open.
- **Folder on a page mid-settle:** the touch-down grabs `page_x` (item 1), so `from` is stable at tap; `from` is also read live each frame.
- **Drop-merge opens (1932/1939):** `from` is the drop cell's face bounds.
- **Small icons (< 40 dp):** all apps use the k ≥ 4 rule; the rect still grows from the icon.
- **Scrolled folder at close:** off-screen children don't fly; they fade with the clip. Visible ones fly from their current spot.
- **Drag an app out (3695):** `close_folder`; the dragged app is owned by the drag overlay and excluded from the fly-back.
- **Rename keyboard:** `card_bounds` moves with the IME; rect retargets (p unchanged, live lerp), content rides the rect.
- **Folder deleted or emptied while open:** jump closed.
- **Rotation:** jump to end in the new geometry.
- **RTL:** card centred; preview order follows the grid. No sign flips.
- **`motion_k == 0`:** card and scrim appear/vanish at once; no puff, fly, stagger or catch bounce. Haptic stays on open (and catch fires as a haptic only).

### Implementation
- ui.rs: face canvases on the grid tile (~1800) and the dock folder tile; tap at 1808 creates `FolderMotion`; `folder_card_view` computes `card_bounds`, draws rect from p, scrim alpha, and the flying layer; closes at 979/1016/1857/3695/launch route through `close_folder` (979 jumps); `Paused` jumps; tick next to the drawer's (7400) with `motion_k`; back chain unchanged (it only sees `folder_open`, which is None while closing).
- tang_ui: pure `lerp_rect`, `fly(k, p_k, slot, cell, mini, icon) -> TileFx`, `child_p(p, k)`, `shadow_drop(p)`, `puff(t)`; `TileFx` from item 2.

### Tests
- `lerp_rect(a,b,0) == a`, `(…,1) == b`; radius at 0.5 = `(icon·0.3 + 20)/2`; `lerp_rect` at p = −0.01 == a.
- `shadow_drop(0.89) == 0`, `shadow_drop(1.0) == 4`.
- `fly(0, 0)` sits on preview slot 0 centre at `mini/icon`; `fly(0, 1)` = identity.
- `child_p`: k = 0 reaches 1 at p = 0.7; k = 9 equals k = 8; continuous in p.
- Puff: 1.0 at 0 and 240 ms, 1.08 at 120 ms; at `k = 2` 1.08 at 240 ms.
- Close mapping: q = 0 at p = 0; q == 1 for p ≥ 0.7.
- App logic: `close_folder` clears `folder_open` at once and keeps `FolderMotion` until `p.settled()`; back during a close reaches the next layer; re-tap during close keeps vel sign on the first step; catch fires on first `p ≤ 0`, once; reduce motion leaves no `FolderMotion` after one tick; launch-from-card leaves `folder_open` None and launches with the right `from_folder`.

### Device checks
- **Check 4:** Pixel's open/close durations and ratio vs PAGE (~260 ms) and CLOSE (~190 ms).
- Rect visibly starts on the icon for a dock folder and on a non-home page.
- Fly-back lands on the 2×2 cells with no 1 px jump at hand-off.
- 16-app folder at 120 Hz.
- Back gesture mid-open reverses with no snap; second back mid-close goes through.

### Storyboard frames (Home → "Folder grow", Chevron + Topo, one board per wallpaper)
1. Tap: icon puffs 1.08, rect still the icon box. 2. p = 0.3: rect partly grown, radius between, scrim ~40%, preview apps leaving their slots. 3. p = 0.7: apps 0–3 mid-flight (stagger visible), 4+ rising. 4. p ≈ 1.011: overshoot, shadow dropping in. 5. Open, settled. 6. Close at q = 0.5: apps heading home over a shrinking rect. 7. Close landed: catch bounce (caption "caught 'em, gang"). 8. Dock folder growing upward. 9. Reduce motion: frames 5 and 7 only.

Frame 7's caption is board copy only, never in the app; it follows docs/copy/tang-copy.md and needs the copy owner's sign-off.

---

## Review corrections

Applied:
- Folder close clears `folder_open` at once; closing visual is a separate non-occluding, non-hit-testable `FolderMotion` (fixes gate, back-chain, drag-take, launch-welcome and drag-from-closing issues together).
- Flying folder apps drawn in their own layer above the card and scroll clip.
- `motion_k` (reduce motion aware) for every spring and one-shot; one-shots divide elapsed by it.
- `launched` stores `AppId`; wiggle target resolved at arming; settings/shortcut launches excluded.
- `TileFx` override on `tile()` for per-icon translate/alpha/face scale.
- Neighbour pages rendered non-interactive with no anchors.
- Folder face canvas on both the grid and dock tile paths; `card_bounds` computed explicitly (height measured).
- `STIFFNESS`/`DAMPING_RATIO` kept as deprecated consts; `stagger` path corrected; tokens moved, not double-exported.
- `HPan` debug log updated; `flip_page` routed through `go_page` with slot-distance re-base or snap.
- `touch_down` field added.
- `decide` order explicit: has_target → fling → progress, un-rubber-banded progress.
- Settle tests use the 2% band plus a separate `settled()` bound; overshoot quoted as Euler ~1.1% / ~0.9%.
- Fling clamp ±6 pages/s; `rubber()` on overshoot with no page beyond.
- Edge release on PAGE via `Spring` (velocity-continuous); bounce kept on the indicator wobble only; 48 dp asymptote justified.
- Welcome start pose applied at launch while hidden; un-armed resumes un-pose before first paint.
- Welcome overshoot stated as ~4 dp (kept SETTLE for the cheeky landing).
- Folder children driven by p in both directions; LIFT curve dropped.
- Catch on first `p ≤ 0`; rect lerp clamped; drop on `p.settled()`; catch gets ClockTick.
- Lock threshold uses ViewConfiguration slop on both axes.
- Interruptible-vs-one-shot rule added to the global rules.
- `arm_welcome` runs before Search-first; keyboard explicitly allowed.
- Monotonic clock accepted and backed by a screen-off gate.
- `Paused` resets `hpan`, `page_x`, `FolderMotion`, `welcome.at`.
- HOME animates one-slot returns, snaps otherwise; HOME closes folders instantly.
- Momentum swallow window shortened; Started-less touches still swallowed inside it.
- Touch-down (not only pan Started) grabs `page_x`, so folder `from` is stable.
- RTL signs (rubber side, follow-through j) through `page_dir`, with a test.
- Accessibility page actions specified.
- Rename IME: content laid out relative to the live rect.
- Drop-merge opens (1932/1939) specced; dock folder canvas and hidden-dock case stated.
- Edge haptic: none, in both modes.

Rejected or superseded:
- "Gate the back chain on `!closing`" and "make a closing card non-hit-testable via a flag on `folder_open`": superseded by clearing `folder_open` at once.
- "Exempt `folder_open == from_folder` from the welcome gate": unnecessary, launch-from-card now clears `folder_open`.
- "Keep the 3 s swallow unchanged" vs "drop the swallow for Started-less events": both rejected in favour of keeping the rule with a shorter window, since the 10a's `Started` behaviour is unmeasured.
- "Make the alpha floor 1.0 until measured": rejected; the floor is applied at launch under the app, so 0.85 can't blink, and check 2 confirms it.
- "Ramp the post-lock catch-up over 8 dp": rejected; with the lock at slop the catch-up is a few dp and already marked (measure).
- "Rise on LIFT instead of SETTLE": rejected; the welcome is decorative and the ~4 dp landing is the happy disposition.
