# Motion entrances: nothing pops

> **Audit basis.** The inventory came from the motion-polish worktree (`claude/motion-polish-350e40`, `ui.rs` about 8715 lines). This spec targets `main` at `da99d30` (`ui.rs` 8191 lines). Line numbers would not match, so **every site is anchored by function name only** (`file::fn`). [Certain] Duplicate inventory lines (home_menu, settings, feed menu, pill error, folder footer) are grouped under one row ID, and every inventory line maps to exactly one row. [Likely] No Rust setup flow exists, so §5.7 is provisional. [Likely]

## 1. The rule

**Everything animates into view. Nothing just pops on the screen, even if it's a fast animation.** Page transitions come first.

Corollaries:

1. **Mount means enter, and unmount means exit.** A conditional child (`.when`, `.then`, `Option`, `match`, early `return`) that changes what is drawn goes through a `Presence`, which keeps it drawn until its exit finishes.
2. **Direct input stays immediate. Its results animate.** T9 keystrokes, finger-tracked drags, scrubs, slider thumbs and page_x move 1:1 under the finger. What the input *produces* (result rows, a drop ring, a highlight, a readout) animates in.
3. **Exits are shorter than entrances**, measured as settle time (§2), and travel less distance. Exits use CLOSE or FADE, never HOLD.
4. **Reduce motion shortens, never cuts.** The RM path is a fixed-duration tween (§2.4): opacity only, **120 ms in and 80 ms out**, no translate or scale. A 0 ms path is a bug, including the ones already shipped (§7 step 1b).
5. **Interruptible.** A new target retargets the running motion from its current value and velocity. An entering element that gets hidden reverses from where it is.
6. **Within gpui's limits.** There is no subtree scale. We use `overflow_hidden` wrappers with springing size, translate, per-element colour alpha and per-icon scale (§3 P3).
7. **Alpha is threaded, never inherited.** The mobile renderer does not fade child text through parent opacity (commit 8786111). [Certain] `Shown.alpha()` is multiplied into every text, icon and fill colour (`ca(color, a)`), as `popup::header` / `menu_tabs` already do with `o0`/`o1`. Where two text layers overlap in place, never draw both: draw the outgoing until its α reaches 0, then the incoming (the 8786111 pattern), or put an opaque cover rect between them.
8. **Happy and cheeky.** Entrances may overshoot in translate and scale (LAUNCH, SETTLE). Alpha never exceeds 1. Exits never overshoot. Nothing wobbles while the user waits on it.

## 2. Vocabulary

### 2.1 Springs

Tuples are **(stiffness k, damping c, mass m)**, as `icon.rs` and `pill.rs` build `SpringConfig`. [Certain] ζ = c / (2·√(k·m)). Settle times are rough ±2% figures. The authoritative number is `sampled_easing(spring(X), 0.001).0`, as `open_progress_dur` computes it, and the tests assert on that value.

| Spring | (k, c, m) | ζ | ~settle | Use |
|---|---|---|---|---|
| HOLD | 600, 22, 1 | 0.45 | 380 ms, overshoots | press-and-hold feedback only |
| LIFT | 400, 28, 1 | 0.70 | 285 ms | drag lift, popover grow, ring moves |
| LAUNCH | 300, 16, 1 | 0.46 | 500 ms, ~20% over | small bouncy pop (dots, badges, icon scale) |
| SETTLE | 500, 18, 1 | 0.40 | 450 ms, ~25% over | landing translate/scale only (FLIP, insert) |
| SLIDE | 500, 28, 1 | 0.63 | 285 ms | sheets, drawer, selection indicator |
| PAGE | 380, 31, 1 | 0.80 | 260 ms | page push/pop, pager settle |
| FADE | 800, 57, 1 | 1.01 | 235 ms | opacity, crossfades, scrims, palette |
| **CLOSE** | **700, 53, 1** | **1.00** | ~200 ms | exits (critically damped: no overshoot) |
| **GROW** (new) | **600, 50, 1** | **1.02** | ~250 ms | heights and widths (layout-affecting) |

- CLOSE changes from (700, 42) to (700, 53). At c = 42, ζ = 0.79 overshoots about 2%, which breaks corollary 8. [Certain]
- **Heights never use SETTLE.** A 25% overshoot on height relayouts every neighbour for ~450 ms. Layout-affecting sizes use GROW. SETTLE stays for translate and scale. [Likely]

### 2.2 Speed multiplier

`Spring::faster(s)` sets k' = k/s² and c' = c/s, with m unchanged. ζ is preserved and settle time scales by s. Every "×0.6" in this spec means `faster(0.6)`. Exits stay shorter than entrances by construction. Example: `CLOSE.faster(0.6)` ≈ 120 ms and `CLOSE.faster(0.5)` ≈ 100 ms.

### 2.3 Distances, stagger, budget

- Distances (dp) come from **4, 8, 12, 16, 24, 32, 48, 64, 96**, plus full extent.
- Stagger: **24 ms per item, cap 8** (item 9 and later start with item 8). The stagger applies only on `Gone → Entering`. On a reversal (re-show during an exit), every child retargets immediately with no delay.
- Exits do not stagger, except list removal (12 ms, cap 4).
- **Budget:** no single user-visible transition, last stagger included, settles later than **~450 ms** (~300 ms when the animator scale is 0.5). Tests sum stagger and settle per pattern.
- Time-based fallbacks use `sampled_easing` of the matching spring. No hand-written cubics.

### 2.4 Reduce motion and animator scale

- Source of truth: `tang_ui::pill::reduce_motion()` (the atomic set from Java). The gpui flag can be missed (`pill.rs` comment). [Certain] It is read once per frame into `Shown.rm`.
- **Animator scale 0 or "Remove animations"** selects the RM path. Springs are bypassed, and a fixed-duration `sampled_easing(FADE)` tween runs for 120 ms in and 80 ms out, on α only. Layout sizes (P4 heights) use the same 80 ms tween, so layout never jumps.
- **Animator scale 0.5×, 2× and so on** keep full motion with `faster(scale)`.
- The RM pager settle (§5.3) uses `PAGE.faster(s)`, with s chosen so it settles in ≤ 120 ms, because page_x is direct input and must stay continuous.

## 3. Patterns

Each pattern lists **In**, **Out**, **RM** and **Stagger**. Every α in every pattern is threaded to colours per corollary 7.

### P1 Page push (slide + fade)
For full-screen destinations entered from a page: settings, the edit screen, the feed reader and sub-screens, rec sub-pages, and the widget-picker drill-in.
- **In:** incoming tx +48 → 0 along the push direction, α 0→1, PAGE. Outgoing tx 0 → −24 with α 1→0.6, PAGE, and it stays drawn until settle.
- **Text overlap:** the outgoing layer's *text* goes to α 0 by 50% of the push. The incoming text starts at 50%. Backgrounds and icons may overlap. (Corollary 7.)
- **Out (pop):** the old page returns from −24 with α→1. The leaving page goes tx 0→+32 with α→0, `CLOSE.faster(0.6)`.
- **RM:** crossfade 120/80 ms, text sequenced (out then in).
- **Stagger:** the incoming page's first 8 rows rise 8 dp, 24 ms apart.
- Predictive back (gap #4): pop progress is finger-driven for 0→0.5 of the travel, then CLOSE on commit or PAGE back on cancel.

### P2 Sheet rise (with scrim)
For bottom sheets and dialogs.
- **In:** ty from +96 (tall sheets do not travel their full height) → 0, α 0→1 over the first 40%, SLIDE. The scrim follows P7.
- **Out:** ty → +64 with α→0, `CLOSE.faster(0.6)`. A drag-down dismiss follows the finger 1:1, then CLOSE.
- **RM:** α only, 120/80 ms.
- **Stagger:** rows rise 8 dp, 24 ms apart, starting after 64 ms (total ≤ budget).

### P3 Popover grow-from-anchor
For long-press menus, the weather details card and the app preview.
- **Mechanism (no clip-mask API exists):** wrap the content in an `overflow_hidden` div whose `w`/`h` spring (LIFT) from an anchor-sized rect (about 48 dp) to full size, with the wrapper's origin on the anchor corner. The inner content is counter-translated so it stays put while the window grows. Alternatively, use the shipped popup approach (top-offset plus per-row α, in `ui.rs::menu_view` / `popup.rs`), which is proven on the device. Step 1 picks whichever passes parity.
- **In:** grow (LIFT) plus ty 8→0 toward the anchor, α 0→1. Rows rise 4 dp with stagger.
- **Out:** shrink toward the anchor to 60%, α→0, `CLOSE.faster(0.6)`. `interactive()` is false from the first exit frame.
- **RM:** α only, 120/80 ms.
- Reference consumer: `crates/ui/src/menu.rs::open_progress_dur` and `popup.rs`. Port them, do not re-invent.

### P4 List insert / remove
For rows and cards added or removed.
- **Insert:** slot height 0→h (**GROW**). Content α 0→1 and ty 8→0 start at 50% height (FADE).
- **Remove:** content α→0 and tx −16 (ty −8 in grids), `CLOSE.faster(0.5)`, then height h→0 (GROW). The row is kept drawn by `presence_list`.
- **Reorder (FLIP):** bounds are recorded in **prepaint** into the owner's `presence_list` map. On the first render after a reflow is detected, apply ty = old − new and spring ty→0 (SETTLE). Measuring in render is not allowed, because it gives a one-frame pop or stale bounds.
- **Rapid retarget** (T9 rerank, C8): if a retarget arrives within 80 ms of the last one, keep the velocity and switch to `SETTLE.faster(0.6)`. A cell that leaves and comes back within the window reverses instead of exiting and re-entering.
- **Grid cells:** exit per-icon scale 1→0.6 plus α. Enter scale 0.6→1 (LAUNCH) plus α. Reflowed cells FLIP.
- **RM:** α only, plus an 80 ms height tween.
- **Stagger:** 24 ms cap 8 for batch insert, 12 ms cap 4 for batch remove.

### P5 Crossfade with shift (value change)
For text and number changes, labels, the wordmark, glance values, age labels and counts.
- Old value α→0 and ty −8 (`CLOSE.faster(0.5)`). New value α 0→1 and ty +8→0 (FADE). Because of corollary 7, the new text starts once the old α < 0.05 (sequenced), or both are drawn inside an `overflow_hidden` box where they never overlap vertically (a roll). Numbers going up roll up, numbers going down roll down.
- **Width:** no text measurement exists in the view code. [Certain] Numbers, clocks and counts use a fixed-width box (tabular digits). Variable labels spring `max_w` (GROW) inside `overflow_hidden`, from the old cap to a generous new cap. The width never snaps.
- **Selection indicator:** one rect tweens x/w (SLIDE). The accent colour tweens (FADE).
- **swap holds at most 2 values.** A third change retargets the newest and immediately sets the oldest to `Gone`.
- **RM:** sequenced crossfade, 120 ms.

### P6 Icon / image pop-in on async load
For icon faces, widget previews, feed thumbs, frequent-strip icons and the workspace backdrop.
- The placeholder (letter face, muted rect or the last good image) is drawn immediately. On arrival, the image α 0→1 (`FADE.faster(0.5)`) is drawn over it. The placeholder is released once the image reaches α 1. Icons also scale 0.92→1 (LAUNCH).
- Reserve heights from aspect ratio up front. Otherwise the slot springs with GROW.
- On drop or failure, fade back to the placeholder or the last good image. Never show an empty slot.
- If the image arrives within 1 frame of mount, draw it directly and let the parent's entrance carry it.
- **RM:** α only, 120 ms.

### P7 Scrim fade
- **In:** α 0→target, FADE. The scrim leads the content in.
- **Out:** α→0 on the **same** timing as the content exit (`CLOSE.faster(0.6)`), not trailing it. `interactive()` is false from the first exit frame, so taps reach the surface below.
- **RM:** the same, 120/80 ms.

### P8 Toast / chip / ring
- **Lines and banners:** ty +8→0 with α 0→1, LAUNCH (translate only; α is clamped), inside a P4 slot when they push content.
- **Dots and badges:** per-element scale 0→1 (LAUNCH) plus α. Out: scale →0.6 with α→0, `CLOSE.faster(0.5)`.
- **Rings and borders:** stroke α 0→1 and width 0→2 dp (FADE). A move between cells springs tx/ty (LIFT) and never lags more than 1 cell behind the finger's target.
- **RM:** α only.

### P9 Overlay swap (shared-screen replace)
For one surface replacing another in place.
- Outgoing α→0 and ty −8 (`CLOSE.faster(0.5)`). Incoming α 0→1 and ty +8→0 (FADE). Backgrounds overlap by 50%, and text is sequenced (corollary 7). Both stay drawn through `Presence`.
- **Full-screen variant** (safe mode, C31): the `Presence` lives in `render`, above the early return, and both trees are drawn during the swap.
- **RM:** sequenced crossfade, 120 ms.

### P10 Dim / tint tween
For paused-app opacity, disabled rows (0.55), theme recolour, accents, the page-dot colour and the drag ghost.
- The value tweens over FADE.
- **Palette:** lerped **once per frame** into a cached `Palette` struct that every lookup reads. `themes.active()` returns the cached struct and is never lerped per lookup. Lerp over `FADE.faster(0.6)` (gap #18).
- **RM:** 120 ms tween.

### API sketch (`crates/ui/src/enter.rs`, host-only, no gpui types)

This vendored gpui-mobile has no `WindowContext`. Views render with `(window, cx: &mut Context<Self>)`, and the app keeps animation state in view fields (`Menu.opened`, `closing: Option<Instant>`), not in keyed element state. [Certain] `Presence` follows that pattern.

```rust
pub enum Phase { Entering, Shown, Exiting, Gone }

/// One clock per surface (an overlay, a list, a page). Stored in the view:
/// `self.p_settings: Presence`. Children are evaluated in closed form, with no per-child state.
pub struct Presence { pat: Pattern, target: bool, phase: Phase, from: f32, vel: f32, t0: Option<Instant> }

impl Presence {
    /// Advance from render. Returns None only when Gone.
    /// Tolerates a first frame where t0 is in the past (t0 is set in a click handler).
    pub fn frame(&mut self, now: Instant, visible: bool, rm: bool) -> Option<Shown>;
    pub fn settled(&self) -> bool;            // fast path: true when Shown and at rest
}

#[derive(Clone, Copy)]
pub struct Shown { pub t: f32, pub phase: Phase, pub rm: bool }
impl Shown {
    pub const FULL: Shown;                    // settled fast path; touches no spring
    pub fn alpha(&self) -> f32;               // clamped to [0,1]
    pub fn dy(&self) -> f32;                  // dp; may overshoot on entrance only
    pub fn size(&self, from: Size, to: Size) -> Size;   // P3 / P4 wrapper size
    pub fn scale(&self) -> f32;               // per-icon only
    pub fn child(&self, idx: usize) -> Shown; // closed-form stagger at t - idx*24ms (cap 8),
                                              // no delay when reversing
    pub fn interactive(&self) -> bool;        // false while Exiting
}

pub enum Pattern { Push{dir: i8}, Sheet, Popover{anchor: Corner}, Item, Swap, Toast, Dot, Ring, Scrim(f32), Image }

/// Keyed list presence held by the owner. Diffs keys, keeps removed rows until Gone,
/// FLIPs moved rows from bounds recorded in prepaint. Drops its map when settled;
/// sweeps Gone entries at end of frame.
pub struct PresenceList<K: Hash + Eq> { /* HashMap<K, RowState>, clock: Presence */ }
impl<K> PresenceList<K> {
    pub fn frame(&mut self, now: Instant, keys: &[K], rm: bool) -> Vec<(K, Shown)>;
    pub fn record_bounds(&mut self, key: &K, b: Bounds<Pixels>);   // call from prepaint
}

/// Value crossfade: at most 2 values; a third retargets the newest and drops the oldest.
pub struct Swap<T: Clone + PartialEq> { /* ... */ }
impl<T> Swap<T> { pub fn frame(&mut self, now: Instant, value: &T, rm: bool) -> SmallVec<[(T, Shown); 2]>; }
```

Rules for callers:
- Replace `.when(cond, |d| d.child(x))` with `.children(self.p_x.frame(now, cond, rm).map(|s| x(s)))`, where `x` threads `s.alpha()` into its colours.
- Replace `.take()` on Back or HOME with `close_*()`. That sets the target to false, and state is cleared when the phase reaches `Gone`.
- The overlay `Option` keeps its data until `Gone` (`closing: Option<T>` next to the live value, as `folder_card_view` already does).
- Request animation frames **only from render** while any presence is unsettled, as `ui.rs` already does for `slide_progress`. Never from click listeners (4fe1c51). Setting `closing = Some(Instant::now())` in a handler is fine.
- **Z-order:** the drag ghost and the lifted icon always draw above every exiting overlay (B4).
- **Folder:** folder open/close belongs to `crates/ui/src/folder_motion.rs` (motion-polish branch) and `docs/specs/motion-polish.md`. This spec only requires that HOME and Back go through it.

## 4. Site → pattern map

ID = group. Anchors are `file::fn` (ui.rs unless stated).

### A. Full-screen surfaces

| ID | Site | Pattern | Tweak |
|---|---|---|---|
| A1 | Settings open/close (`settings_view`; opened from `home_menu_view`; Back/HOME handlers in `render`) | P1 from home | Pushed from the right (+48). HOME pops with CLOSE. Rows stagger. |
| A2 | Settings conditional sections and rec row (`settings_view`) | P4 | Sections collapse with GROW height. Inner rows stagger. |
| A3 | Settings segmented/toggles/choice borders (`settings_view`, `edit_view` choice rows) and cycle button | P5 indicator | One sliding indicator (SLIDE). Cycle button uses P8 dot. |
| A4 | Shape picker (`shape_picker_view`) | P2 | Over settings, scrim 0x60. |
| A5 | Column confirm (`confirm_columns_view`) and grid rebuild | P2 + P4 grid FLIP | Cells FLIP to the new columns. New cells scale in. |
| A6 | Edit pages/workspaces screen (`edit_view::render`, Done, HOME) | P2 full-height | Choreography in §5.5. |
| A7 | Edit Workspaces↔Pages body swap and workspace bar (`edit_view`) | P1 lateral | ±32 tx by tab order. Bar uses P8 rise. |
| A8 | Add-page sheet and new page insert (`edit_view`) | P2, then P4 | New card inserts. Pager dot pops (P8 dot). |
| A9 | Theme picker (`edit_view`) | P2 | Swatch recolour P10. Applying a theme uses the palette lerp. |
| A10 | Edit confirm sheet and removed card (`edit_view`) | P2, then P4 remove | Removal starts after the sheet's exit. |
| A11 | Edit lists: move, add, remove, tags, buttons, rename border, 0.55 opacity (`edit_view`) | P4 FLIP; P8 ring; P10 | Up/down buttons use P8 dot when `pos>0` flips. |
| A12 | Widget picker, drill-in and empty state (`widget_picker_view`) | P2 full-height; drill-in P1; empty P9 | Previews per C29. |
| A13 | Recordings overlay (`rec_view.rs`; host in `render`) | P1 from settings | As a page, uses §5.3. |
| A14 | Rec sub-pages List/Access/Storage (`rec_view.rs` page match) | P1 | Back pops. |
| A15 | Rec back chrome and hosted 20 px padding (`rec_view.rs`) | P8 dot; padding GROW | — |
| A16 | Feed List↔Reader↔sub-sheets and `feed_back` (`feed_view.rs`) | Reader P1; Why/Tags/Browse P2 | Back pops with CLOSE. |
| A17 | Feed sub-screens (`feed_view.rs`) | P1 | Same as A16. |

### B. Menus and overlays

| ID | Site | Pattern | Tweak |
|---|---|---|---|
| B1 | Home long-press menu (`home_menu_view`) | P3 + P7 | Anchored at the touch. Workspace chip P10. Chip/feed/rec rows P4. |
| B2 | Widget menu and accent ring (`widget_menu_view`) | P3 | Notch grows with the wrapper. Ring P8. |
| B3 | Glance menu (`glance_menu_view`) | P3 | — |
| B4 | Folder menu and early return on drag lift (`folder_card_view` menu) | P3 | On drag lift: `CLOSE.faster(0.5)` (~100 ms). The drag stays 1:1 and draws **above** the fading menu. |
| B5 | Folder remove confirm (`folder_card_view`) | P2 + P7 | Scrim 0x80. Via `folder_motion.rs`. |
| B6 | Weather details (`weather_details_view`) | P3 from the glance weather segment | If `forecast` is None, shimmer placeholder then P9. |
| B7 | Weather sheet and edit toggles (`weather_sheet_view`) | P2; rows P4/P9 | Details→sheet: P9, details CLOSE, sheet rises with 64 ms overlap. |
| B8 | Icon picker, loading→grid, coverage text (`icon_picker_view`) | P2; P9; P5 | Grid icons stagger (cap 8). |
| B9 | Pin-widget sheet (`pin_widget_view`) | P2 | — |
| B10 | Widget resize overlay and cand rect (`resize_view`) | P3; cand P8 ring move | Cand rect springs (LIFT). Handles LAUNCH. |
| B11 | Recordings overflow menu (`rec_view.rs`) | P3 | Anchored at ⋮. |
| B12 | Feed item menu and scrim (`feed_view.rs`) | P3 + P7 | — |
| B13 | Drag drop bar and hover highlight (`drop_bar`) | P8 rise from top (ty −24→0) | Highlight P10 (`FADE.faster(0.5)`). |
| B14 | Drop-target rings (`drop_hint`, its `ring` closure) | P8 ring | Moves spring (LIFT) to the target cell. |
| B15 | App long-press preview and backdrop (`preview_view`, mounted from `render`) | P3 + P7 | — |
| B16 | Long-press menu notification row (`menu_view`) | P4 insert | Text P5. |
| B17 | HOME clears every overlay (`render` HOME handler) | Each overlay's own exit | With more than one overlay open, exits run at `CLOSE.faster(0.5)` and `go_page_animated` starts on the frame after the first exit frame. Folder goes through `folder_motion.rs`. |
| B18 | Back pops (`render` Back handler) | Each overlay's own exit + predictive back | Drawer filter `query.clear()` uses P9 results→grid. |
| B19 | Hint text (`hint_el`, via `drop_hint`) | P5 for text change; P8 for Some↔None | `hint_el` already reads `menu_k`. Keep that and add the Some↔None presence. [Guessing] |

### C. Home, pager and search

| ID | Site | Pattern | Tweak |
|---|---|---|---|
| C1 | Pill/dock/Tang widgets on special pages (`render`, `pager.rs`) | Ride page_x | Chrome translates 1:1 with α = 1 − page fraction toward a special page. No commit-point cut. §5.3. |
| C2 | Special vs grid render (`render`) | Both pages drawn during the swipe | §5.3 cost limits apply. |
| C3 | Non-adjacent jump and `page_snap` (`pager.rs`) | Far jump | §5.3. Snap only when not visible. |
| C4 | Home hidden while typing/keyboard (`render`, `home_view`) | P9 | §5.2. |
| C5 | Frequent strip/card (`frequent_view`) | P8 rise + P4 stagger; icons P6; rank FLIP | Wrap in `results_motion`. |
| C6 | Pill error/retry line (`pill_view`) | P8 in a P4 slot | PillMotion keeps the ring. |
| C7 | Drawer filtering block, empty state, rail, scrub bubble, match badge (`drawer_view`) | P9; P4; P8 dot; P5 | Scrub bubble uses P3 from the rail. |
| C8 | Drawer grid on filter/rerank (`drawer_view`) | P4 grid FLIP + scale | Typing immediate. Rapid-retarget rule (P4). New cells stagger at most 2 deep. |
| C9 | Workspace switch (`render`, `slide_progress`) | §5.6 | Both homes drawn. RM fade, no cut. |
| C10 | Folder rename finish and wordmark edit toggle | P9 field↔label; P8 ring | — |
| C11 | Page dots (`page_dots`) | P10 colour + jelly (gap #16) | The dot pill background rides page_x. |
| C12 | Results card with rec_rows non-empty (`results_view`) | Remove the forced 0/1 | Use `card_dy`/`card_op`. |
| C13 | Results fade bands and scroll thumb (`results_view`) | P8 α; thumb height GROW | — |
| C14 | Icon face async and `icons.retain` fallback (`icon_face`) | P6 | — |
| C15 | App installed/removed on home (`home_view`, package events) | P4 grid | Install: LAUNCH pop plus a 1-shot sparkle ring. Remove: scale out, neighbours FLIP. |
| C16 | Notification / uncovered dots (`cell_view`) | P8 dot | — |
| C17 | Paused-app dimming (`cell_view`) | P10 | — |
| C18 | Glance first appear/toggle (`glance_view`) | P4 slot + P8 | — |
| C19 | Glance values, line2, weather segment, `fit()` variant (`glance_view`) | P5; P4; P8; P9 | Clock values roll in fixed-width boxes. |
| C20 | Wordmark text/date change and fit (`wordmark_view`, `tang_widgets.rs`) | P5 + `max_w` GROW | Per-character roll optional. |
| C21 | Tang widgets add/remove/resize and big gate (`tang_widgets.rs`) | P4 grid; rect GROW; gate P9 | Gate follows §5.2. |
| C22 | Widget/glance/wordmark selection border | P8 ring | — |
| C23 | Android widget host spacers and frames (`sync_widgets`) | Spacer GROW; frames per §5.3 | Native frames need a bridge call (§5.3). |
| C24 | Folder footer "N apps" and folder app removal | Count P5; removal P4 grid | Via `folder_motion.rs`. |
| C25 | Theme/wallpaper recolour | P10 palette lerp (cached) | Gap #18. |
| C26 | Palette rows and first-row highlight (`palette_view.rs`) | P4 FLIP; P5 indicator; P10 | — |
| C27 | Safe-mode rows, tags, reason, glyph, crumb (`safe_view`) | P4; P8 | — |
| C28 | Weather hourly strip and sub-line | P5 per hour; P4 | — |
| C29 | Widget picker previews | P6 | — |
| **C30** | Bundle/workspace backdrop (`bundle_view.rs::backdrop_view`, mounted from `render`): async `Images` arrival, `ridges_view` → cached `ridges_image`, and `bundles.failed` → system wallpaper | P6 crossfade | Old backdrop α→0 under the new α 0→1 (FADE). The last good backdrop stays drawn until the new one reaches α 1. On failure, fade back to the system wallpaper. Joins §5.6. |
| **C31** | Safe-mode enter/exit (`render` early return to `safe_view`; `safe_view` sets `safe_mode = false`) | P9 full-screen | `Presence` lives in `render` above the early return. Home is drawn under `safe_view` during the exit, then runs the §5.7 home entrance. |
| **C32** | Drag ghost (`ghost_tile`, swapped into the cell on lift) | P10 | Ghost α `FADE.faster(0.5)`. The lifted icon stays 1:1 under the finger. |
| **C33** | Slider value readout (slider in `settings_view`; snap-back on `slider_drag.take()`) | P5 roll | Thumb stays 1:1. Readout uses a fixed-width box. |

### D. Feed and recordings contents

| ID | Site | Pattern | Tweak |
|---|---|---|---|
| D1 | Feed list refresh/rerank/new and windowed spacers (`feed_view.rs`) | P4 FLIP | New items stagger from the top. Spacers GROW. |
| D2 | Feed pull/refreshing, state cards, digest, status, report | P8 in P4 slot; P5; digest P9 | — |
| D3 | Feed hero thumbnail | P6 with reserved height | — |
| D4 | Feed unread dot, age label, more button | P8 dot; P5; P8 dot | — |
| D5 | Feed pickers: checkbox, mine border, rename/retag fields, rules_test, list delete, discover errors | P8 dot; P10; P4; P8 | — |
| D6 | Rec notice banner (`rec_view.rs`) | P8 in P4 slot | — |
| D7 | Rec error/empty/loading | P9 | — |
| D8 | Rec select header and action bar, n==0 dim | P9; bar P8 rise; P10; counts P5 | — |
| D9 | Rec now-playing | P8 rise from bottom (ty +24) | — |
| D10 | Rec list rows: filter/search/delete/new | P4 | Search hits stagger. |
| D11 | Rec retry, note line, reveal, storage idx | P4 / P8 | Reveal uses P3. |

**Coverage:** 80 rows (A 17, B 19, C 33, D 11).

**Not sites:** `a11y.rs::mark` / `mark_slop` return invisible semantic nodes and are exempt from the lint (§6).

## 5. Page-transition choreography

Times are measured settle times from the trigger. Exits never stagger, except P4 removal. All α is threaded to colours (corollary 7).

### 5.1 Home ↔ drawer
Already spring-driven (Phase 3.7). Keep it, and add:
- **Open:** the sheet (SLIDE) follows the finger 1:1, then settles. From 30% travel, the home grid α 1→0.4 and ty 0→−16, driven by sheet fraction. Tabs fade in at 40% (8786111 tab rule holds). Icons stagger 24 ms (cap 8) from settle −120 ms.
- **Close:** reverse with CLOSE. Icons ride the sheet without staggering out. Home returns by fraction.
- **Filter clear (Back with query):** P9 results→grid. A second Back closes.
- **RM:** sheet α 0→1 over 120 ms with no travel. Grid dims via α.

### 5.2 Home ↔ search
- **First keystroke / keyboard show:** the key lands in the pill immediately. Home grid, dock and Tang widgets exit together (α→0, ty −8, `CLOSE.faster(0.5)`). The results card rises (`card_dy`) starting at t = 60 ms. The frequent card (C5) rises if the query is empty. Rows stagger via `results_motion`.
- **Query clears / keyboard hides:** the results card sinks (CLOSE). Home returns (α 0→1, ty +8→0, FADE). Dock row first, then widgets, 24 ms apart.
- Never block typing. If the user types while home is exiting, keep exiting.
- **RM:** sequenced crossfade, 120 ms.

### 5.3 Home ↔ Feed/Recordings pages
- **During the swipe:** draw outgoing and incoming pages at page_x. Pill, dock and Tang widgets ride the grid page layer, with α = 1 − |fraction toward a special page|.
- **Cost limits:** while page_x moves, the off-screen page renders only rows inside the viewport (feed is already windowed). Row staggers on the incoming page are off until its fraction exceeds 0.5. The palette is read from the per-frame cache.
- **Native widget frames:** `sync_widgets` places Android Views for one layout only. [Certain] During a two-page transition, the bridge receives a per-frame `page_x` offset and α for each widget host frame. If that bridge call is not ready, a placeholder rect is drawn in the widget's slot (snapshot colour) for the duration of the transition, and the native view fades back in after settle. They must not pop or sit at stale positions.
- **Commit / settle:** PAGE (existing). Special-page content fires `feed_page_enter` at 50% visible. Rows stagger 24 ms. The dot pill background crossfades by fraction.
- **Far jump (HOME, a11y, drag flip):** no snap. Draw only source and target. Target tx ±96 → 0 with α 0→1 (PAGE). Source tx 0 → ∓48 with α→0 (`CLOSE.faster(0.6)`). Text is sequenced. Dots jelly (gap #16).
- **page_snap** stays immediate only when the launcher is not visible (Paused, or rotation behind a config change). Visible snaps become the far jump.
- **RM:** page_x still follows the finger. The settle uses `PAGE.faster(s)` ≤ 120 ms. The far jump becomes a 120 ms crossfade.

### 5.4 Settings push/pop
- **Open from the home menu:** the menu exits (`CLOSE.faster(0.5)`). At t = 40 ms settings pushes in (P1). Home dims to α 0.6 with tx −24. Rows stagger 24 ms cap 8. The header title rolls in (P5).
- **Sub-dialogs** (shape, columns): P2 over settings. Settings dims through the scrim.
- **Recordings from settings:** nested P1. Settings becomes the outgoing layer.
- **Back:** P1 pop, with finger-driven predictive back. **HOME:** nested layers exit in parallel at `CLOSE.faster(0.5)`. Home returns from tx −24.
- **RM:** crossfades, 120/80 ms.

### 5.5 Edit mode enter/exit
- **Enter:** the menu closes. The edit sheet (0xf0 bg) rises as a full-height P2 (SLIDE, travel 96 dp plus α). The workspace bar drops from the top (ty −24, LAUNCH) at t = 80 ms. Cards stagger 24 ms cap 8 with an 8 dp rise.
- **Workspaces ↔ Pages:** lateral P1 (±32). The selected chip uses the P5 indicator.
- **Add/remove/reorder:** P4. Confirm sheets use P2 over edit.
- **Done/Back/HOME:** no stagger out. The sheet uses `CLOSE.faster(0.6)` (ty +64, α→0). The bar goes ty −16 with α→0. Home behind FLIPs changed pages, and new pages get a dot pop.
- **RM:** crossfade.

### 5.6 Workspace switch (gap #8)
- **Swipe on the bar or chip drag:** the outgoing home tracks the finger 1:1, and the incoming home is drawn adjacent (C9). The cached palette lerps by the same fraction (C25), and the backdrops crossfade by fraction (C30).
- **Release:** PAGE settle with velocity carried, or snap back with PAGE.
- **Chip tap:** incoming tx ±96 → 0 with α 0→1 (PAGE). Outgoing tx 0 → ∓48 with α→0 (`CLOSE.faster(0.6)`). The palette lerps and the backdrop crossfades over `FADE.faster(0.6)`. The incoming grid gets a light stagger (24 ms cap 8, rise 8).
- **RM:** crossfade both homes and the backdrops at 120 ms, with the palette lerping alongside. *Never cut.* This replaces the shipped "none with reduce motion" at `slide_progress`.

### 5.7 Setup flow (provisional) and home entrance
No Rust setup flow exists yet. [Likely] When one is built:
- Each step is a P1 push. Progress dots use P10 with jelly. Primary buttons rise (P8) 120 ms after the step settles. A permission return uses the welcome-back motion (`render`, welcome-back path), not a cut.
- **Home entrance** (also used after safe mode, C31): the previous surface exits with CLOSE (ty −16, α→0). The home grid enters with a full icon stagger (24 ms cap 8, LAUNCH scale 0.6→1), and the wordmark rolls in (P5). Cheeky by design.
- **RM:** crossfades, 120 ms.

## 6. Tests and device checks

### Unit (`crates/ui`, host, no gpui)
- `Presence`: false→true→false gives Entering→Shown→Exiting→Gone. `Shown` is returned while Exiting. `interactive()` is false while Exiting.
- Interrupt: hiding at 40% of an entrance reverses with |Δα| < 0.02 on the next frame. Re-showing during an exit applies no stagger delay to children.
- Late start: `frame()` with `t0` 50 ms in the past gives a mid-animation value, not a jump to the end.
- **Overshoot:** every exit pattern's outputs stay within [start, target] for the whole run. `alpha()` is within [0,1] for every pattern, including LAUNCH and SETTLE.
- **Durations** (measured with `sampled_easing(…, 0.001)`): for every pattern, exit settle < entrance settle and exit distance ≤ entrance distance. `faster(s)` preserves ζ and scales settle by s ±5%. Stagger plus settle ≤ 450 ms per pattern.
- **RM:** every pattern's in-duration is 120 ms and out-duration is 80 ms, with translate and scale at 0. No pattern returns 0 ms. Animator scale 0.5 uses `faster(0.5)`, not the RM path.
- Distances: every dp constant is in {4,8,12,16,24,32,48,64,96}.
- `PresenceList`: insert/remove/move phases, FLIP offsets from recorded bounds, stagger cap 8, rapid-retarget keeps velocity, map is dropped when settled, Gone entries are swept.
- `Swap`: holds the old value until Gone. A third value retargets the newest and drops the oldest.
- Cost: `Presence::frame` with `settled()` true returns `Shown::FULL` without evaluating a spring. O(1) for 0–8 children.

### Lint (`tools/check-pops.sh`)
- In `crates/app/src/**` view functions, fail on `.when(` / `.then(` / `.children(… .then` whose child is an overlay or section, unless wrapped in a `Presence`/`Swap` frame or annotated `// motion: static <reason>`.
- **Whitelist** `a11y::mark*` (invisible semantic nodes).
- Fail on `.take()` of overlay state outside `on_gone` paths.
- Fail on `request_animation_frame` inside click listeners.
- Fail on `k <= 0.0` / end-state early returns in `crates/ui` motion helpers (the RM-cut pattern).

### Render-trace tests (app, headless)
- For each A–D site: toggle state, step 1 frame, assert the element is present with 0 < α < 1. Toggle back, step 1 frame, assert it is still present.
- HOME with 4 overlays open: all present on frame 1, all gone by about 400 ms.
- **Backdrop (C30):** inject a loaded backdrop image, step 1 frame, and assert the new backdrop has 0 < α < 1 with the old one still drawn.
- **Safe mode (C31):** toggle `safe_mode`, step 1 frame, and assert both `safe_view` and the home tree are present.
- **Text alpha:** for P1 and P9 sites, assert that every text run's colour alpha equals the layer's `Shown.alpha()` (threaded, not inherited).

### Device (the 10a; phone-sharing protocol: claim, back up layout.toml)
Record at 120 fps and step frame by frame:
1. Every §5 transition, normal and with animator scale 0 / Remove animations: a 120 ms fade, never a cut. Also at animator scale 0.5: full motion, faster.
2. **Text alpha:** on P1 settings push, P9 search swap and the far jump, text fades with its layer. No full-opacity text over a fading background, and no doubled text.
3. Finger checks: drawer, pager, workspace swipe, slider thumb and predictive back stay ≤ 1 frame behind the finger.
4. T9: type 10 characters fast. Keys are never delayed, the home exit does not restart, and drawer cells settle within 300 ms of the last key.
5. Spam HOME and Back during entrances: no stuck half-α overlays, and no taps eaten by exiting scrims.
6. Slow network / cold icon cache: icons, feed thumbs, widget previews and backdrops fade in, and the feed does not jump.
7. Wallpaper/workspace change: palette and backdrop blend with no single-frame flash. Native widgets do not pop or misplace during a two-page swipe.
8. Frame time: no frames over 16 ms during a 9-item stagger, and none during a two-page swipe with native widgets on the grid page (perfetto or the gpui frame log).
Leave `stayon usb` on afterwards. Release the phone.

## 7. Build order

1. **`tang_ui::enter`** (`Presence`, `PresenceList`, `Swap`, `Pattern`, `Spring::faster`, CLOSE c=53, GROW, RM tween, cached-palette hook) with unit tests. Port `menu.rs::open_progress_dur` / `popup.rs` onto it as the first parity consumer, and `folder_motion.rs` (motion-polish) as the second. No visual change.
1b. **Remove shipped RM cuts.** Change the `k <= 0.0` end-state branches in `tang_ui` (`menu.rs::open_progress_dur`, `pill.rs` one-shots, `chip_row`, `hint`) and the workspace "none with reduce motion" path to the 120/80 ms FADE tween. Update `reduce_motion_end_states` / `reduce_motion_not_moving` to assert the tween. Read RM from `pill::reduce_motion()`.
2. **Lint script** in report-only mode, with the a11y whitelist, to produce the live pop list.
3. **Overlay sweep, P2/P3/P7** (B1–B16, B19, A4, A9, A10), with threaded α. Rewrite HOME/Back (B17/B18) to call exits.
4. **Page transitions:** §5.3 pager including native widget frames (C1–C3, C23), then §5.4 settings (A1, A13, A14), §5.5 edit (A6–A8), §5.2 search (C4, C5, C12, C13), §5.6 workspace (C9, C25 cached palette, C30 backdrop), and C31 safe mode.
5. **Feed/rec internals:** A16, A17, D1–D11.
6. **Lists and value changes:** P4 FLIP with prepaint bounds (A11, C8, C15, C21, C26, D1, D10), P5 (A3, C19, C20, C33, counts).
7. **Async and small:** P6 (C14, C29, D3), P8 dots/rings (C16, C22, B14), P10 (C17, C32).
8. **Lint to enforcing.** Device pass (§6). Phase summary to the roadmap.
9. **Setup flow** (§5.7) when it exists.

Do not edit `docs/specs/motion-polish.md`. Radial folder 3R is in progress on `motion-spec`. Where they overlap (folder open/close), this spec defers to it and `folder_motion.rs`.

## Review corrections

Applied:
- Spring tuples relabelled to (k, c, m), with ζ and measured settle times. Every derived duration was recomputed.
- CLOSE raised to c = 53 (critically damped). `alpha()` clamped. Exit-overshoot test added.
- `faster(s)` defined (k/s², c/s). Every "0.5×"/"0.6×" now uses it.
- Line numbers dropped for `fn` anchors. Audit branch named.
- Alpha threading rule (8786111) added as corollary 7, with a device check and a render-trace check.
- Shipped RM cuts handled in step 1b. RM read from `pill::reduce_motion()`. Animator scale is separate from the RM path.
- API reshaped to view-field `Presence` (no `WindowContext`, no keyed element state). One clock per surface, closed-form stagger, settled fast path, Gone sweep.
- P3 grow mechanism defined (`overflow_hidden` wrapper or the shipped popup approach).
- GROW spring for heights. FLIP bounds come from prepaint. Rapid-retarget rule for T9. No stagger on reversal. Scrim non-interactive and no longer trailing. Drag z-order stated. HOME sequencing with the pager. Palette cache. Off-screen page windowing. Native widget frames during two-page transitions. Transition budget. Swap third-value rule.
- New rows: C30 backdrop, C31 safe mode, C32 drag ghost, C33 slider readout, B19 hint text. B14 and B15 re-anchored. a11y markers whitelisted. Trace tests for backdrop and safe mode. `popup.rs` and `folder_motion.rs` named as parity consumers.
- Text width: fixed-width boxes or a springing `max_w`.

Rejected:
- **"Allow the width to snap while α carries the change"** (review 3, item 9, option). That is a pop, and the user rule is "nothing should just pop … even if it's a fast animation". Only the fixed-width and springing `max_w` options are kept.

## 8. Rollout status (branch `motion-rollout`, on `motion-framework` 26b2cfe)

Host checks and the Android `cargo ndk` check are green at every step. Nothing has been run on the phone yet. `scripts/check-pops.sh --enforce` runs inside `cargo test` (`tang_ui::enter::no_new_pops`). `scripts/check-pops.allow` is the live list of remaining pops: each line is either static content or a deferred row.

**How it is built.** `tang_ui::enter::Fx<T>` pairs a tang-motion `Presence` with a snapshot of the last value shown. `LauncherView.fx` (`crates/app/src/fx_view.rs`) holds one `Animator` and every `Fx`. Each `Fx` is synced from state before `Animator::tick` and reported to the window `FrameClock`. Handlers still clear state (HOME and Back included). While an overlay exits, its snapshot is swapped back into the field for that one view call, and an occluding cover stops the fading overlay's handlers from firing. `OnChange<K>` handles content replaced in place, and `Swap::text` handles sequenced text.

**Covered (42 of 80):**
- A1, A4, A5 (sheet), A6, A8 (sheet), A9, A10, A12, A13, A14, A16, A17
- B1, B2, B3, B4, B5, B6, B7, B8, B9, B11, B12, B13, B15, B17, B18, B19 (already animated)
- C1, C2 (surface-card stand-in), C3, C4, C9 (reduce-motion cut removed), C12, C14, C16 (entrance), C20, C22, C31, C32, C33
- D6
- Step 1b, across tang_ui: all shipped reduce-motion cuts

**Deferred (38):**
- A2, A3, A7, A11, A15
- B10, B14, B16
- C5, C6, C7, C8, C10, C11, C13, C15, C17, C18, C19, C21, C23, C24, C25 (the existing `step_slide_theme` lerp stays), C26, C27, C28, C29, C30
- D1–D5, D7–D11

FLIP reorder (P4) still needs prepaint-bounds plumbing and a device pass. C23 native widget frames need the bridge call (§5.3).

**Known deviations:**
- A single-element sheet with its scrim inside rises only 24 dp in and 16 dp out (`SHEET_IN_ONE`). This avoids an unscrimmed band.
- Exiting overlays eat taps (cover) rather than passing them through. `interactive()` is honoured by blocking, not by forwarding.
- P3 popovers use α + ty (no clip grow) through the wrapper.
- During the C4 exit, home's native widget Views are hidden at once (depends on C23).
- The feed reader's own exit is not drawn because its article is closed on Back. The list enters over it.
- gpui's reduce flag is now always off. gpui `with_animation`/`with_spring` sites play at full length under reduce motion instead of being cut, until they move to the Animator.
