Before anyone tunes motion off this report, does it know where Pixel actually animates and Tang doesn't? About half of its rival figures are recalled numbers that nobody has measured. Several of its own numbers are also wrong.

[Certain] I re-derived the spring math myself and checked part of the inventory with grep. Each claim checked out:
- **Back:** LauncherActivity.java:89 registers a plain `OnBackInvokedCallback`.
- **Toasts:** they go through `Toast.makeText` at LauncherBridge.java:1491.
- **Not called anywhere:** there are no calls to `setWallpaperOffsets`, `WindowInsetsAnimation` or `SEGMENT_TICK`.
- **Home press:** ui.rs carries the "Phase 5 animates it" marker.

Most of the rival claims are still recalled, not fetched or measured.

# Tang motion gap analysis: from "snappy" to most polished

[Likely] The snappy feel is not caused by short springs. It comes from moments that have no motion at all. A spring's settle envelope is about 8m/c, so Tang's springs settle like this:

| Spring | Settle | ζ |
|---|---|---|
| LAUNCH | ~500 ms | 0.46 |
| HOLD | ~360 ms | 0.45 |
| SETTLE | ~440 ms | 0.40 |
| LIFT | ~290 ms | 0.70 |
| SLIDE | ~290 ms | 0.63 |

That is already in Pixel's range. Treat the research note that "LAUNCH is 200 ms shorter than Pixel" as unproven, because it compares a stiffness value to a duration.

[Certain, from the inventory and grep] What reads as snappy are cuts:
- Page swipes don't follow the finger.
- Nothing plays when you return from an app.
- Folders and sheets just appear.
- Nothing changes as you swipe back.
- The keyboard jumps.

Slower springs would make Tang feel sluggish and would leave every one of those cuts in place.

The inventory is mostly [Certain] or [Likely]. The rival numbers are mostly unverified recall. Measure every rival figure on the device before it goes into a spec.

## Rules for every recommendation
- **Spatial motion bounces, fades don't.** Position, bounds and corner radius use Tang's sticker springs. Alpha, scrim and colour use a new FADE spring that never overshoots. [Likely]
- **Interruptible and velocity-continuous.** Each spring is retargeted from its current position and velocity and never restarts from rest. Gestures track the finger 1:1, and on release the velocity is handed to the spring. **No effect may add lag while the finger is down.**
- **Never hide content that is already on screen.** Home is visible behind the system's app-close animation. Entrance motion may offset or scale it, but it must not start it near alpha 0.
- **Enter long, exit short.** An exit takes about 60–75% of its enter time. A spring speeds up only by scaling *both* values: k by s² and c by s. Raising stiffness alone just changes the damping ratio ζ.
- **Haptic at the start of the settle,** not after it finishes.
- **gpui cannot scale a subtree.** Grow a surface by animating a clipped rect (its bounds and radius). Move children by translate, alpha and per-icon scale. Use stagger for choreography.

## New spring tokens
| Name | (k, c, m) | ζ | ~Settle | Overshoot | Use |
|---|---|---|---|---|---|
| PAGE | (380, 31, 1) | 0.80 | ~260 ms | ~1.5% (reads as none) | page settle, sheet rise, folder rect |
| FADE | (800, 57, 1) | 1.0 | ~200 ms (2%) | 0 | alpha, scrim, colour |
| CLOSE | (700, 42, 1) | 0.79 | ~190 ms | ~1.5% | exits |

[Likely] These values come from M3 Expressive's ladder (default spatial 380 at ζ 0.8, effects about 800–1600 at ζ 1.0), converted with c = 2ζ√(km). They are tuning starting points, not measurements.

**Tension:** PAGE is *quicker* than SETTLE, LAUNCH and HOLD, and its overshoot is invisible. If the motion is supposed to bounce, the "happy" landing has to use SETTLE or LAUNCH. PAGE only carries the travel.

---

## Recommendations, ranked by impact on "too snappy"

### 1. Page swipe that follows the finger
- **Rivals:** [Likely] Launcher3 pages track the finger 1:1. On release it hands the velocity to an OverScroller fling-and-snap, which is a scroller rather than a spring. Android 12+ adds the stretch EdgeEffect at the ends. [Guessing] Whether Pixel plays a haptic at page snap is unknown, so check it on the device.
- **Tang now:** [Certain] `current_page` switches as soon as the swipe passes a threshold, with no settle (pager_view.rs:90-140, ui.rs:3831).
- **Proposal:** Add a continuous `page_x` that tracks the pan 1:1.
  - On release, choose the target page with the drawer's `should_open(progress, velocity)`.
  - Settle on PAGE starting from the release velocity.
  - Moving icons across pages and adding a page also go through this path (fixes #20).
- **Happy touch, applied on release only:** In the settle, the leading column follows through by up to 6 dp on SETTLE and catches up. Nothing lags while the finger is down.
  - At the first and last page, rubber-band with `d·(1−1/(x·0.55/d+1))`.
  - Spring back on SETTLE and wobble the indicator dot.
- **Feasibility:** [Certain] High. It is pure translate, and the drawer already has the spring and velocity machinery.
- **Confidence:** [Likely] that this is the largest single gap.

### 2. "Welcome back" when returning to home
- **Rivals:** [Likely] On Pixel the closing window springs back into its icon, and the workspace settles from a slight scale-down. [Certain] Tang can't drive the window, because remote animation needs the signature-level `CONTROL_REMOTE_APP_TRANSITION_ANIMATIONS` permission.
- **Tang now:** [Likely] The system close plays, and then home simply appears.
- **Proposal:** On the first frame after an onResume that follows a launch:
  - Start the content at a +16 dp offset and **alpha ≥ 0.85**. Never start from 0, because home is visible behind the closing app.
  - Rise on SETTLE with a row stagger of 24 ms, capped at 8 rows.
  - Run alpha on FADE.
  - Scale each icon texture from 0.94 to 1.0.
- **Happy touch:** The last-launched icon wiggles once and plays a mini wavy burst. Keep it to icon scale and the burst, with no toast.
- **Guards:**
  - Skip the welcome if the app was open for less than about 1 s, or if the user is already touching the screen.
  - Content takes touches immediately, and any touch snaps the welcome to its end state.
  - It is valid only within about 10 minutes of the launch.
- **Confidence:** [Likely]. Measure onResume timing against the system close animation first (verify item 2).

### 3. Folder grows out of its icon
- **Rivals:** [Likely] Pixel's FolderAnimationManager grows the background rect and radius from the preview, and the preview icons fly to their cells. Close mirrors open at a faster speed. [Guessing] The duration is about 300–400 ms.
- **Tang now:** [Likely] Instant open and close (ui.rs:1808/1820/1857).
- **Proposal:**
  - The clipped card rect grows from the icon's bounds and radius on PAGE, and the scrim fades on FADE.
  - Children fly from their preview slots on LIFT with a 24 ms stagger.
  - Close runs in reverse on CLOSE, landing back in the icon.
- **Happy touch:** On tap the icon puffs to 1.08 *in parallel* with the open, not before it, so the open isn't delayed. On close, the icon gives one SETTLE bounce as it catches its children.
- **Feasibility:** High. Clip-rect grow is the documented gpui workaround. **Confidence:** [Likely]

### 4. Predictive back that tracks progress
- **Rivals:** [Likely] Android 14+ in-app predictive back follows `BackEvent.progress`, shrinking the surface to about 0.9 and shifting it about 8 dp. On commit it closes, and on cancel it springs back.
- **Tang now:** [Certain] A plain `OnBackInvokedCallback` that fires once (LauncherActivity.java:89), followed by an instant close.
- **Proposal:**
  - Use `OnBackAnimationCallback`, which is public on API 34. Note that the user must still enable the predictive back setting, or the target SDK must be 35 or later.
  - Forward `progress` and `swipeEdge` over JNI.
  - The surface translates 0 to 48 dp toward the swiped edge, the clip rect insets up to 16 dp in place of scaling, and alpha drops to 0.9.
  - Commit closes on CLOSE from the current offset. Cancel returns on SETTLE.
- **Happy touch:** At the commit threshold, play a GESTURE_THRESHOLD_ACTIVATE haptic (API 34) and tuck the corner with a small wavy edge.
- **Confidence:** [Certain] for the API. [Likely] for the feel.

### 5. Sheets and scrims (settings, edit, feed, widget picker, confirm)
- **Rivals:** [Likely] Pixel's widget picker and its bottom sheets slide up with the scrim coupled to their position, and can be dragged down to dismiss.
- **Tang now:** [Likely] The state toggles instantly (edit_view.rs:562, feed_view.rs:1209).
- **Proposal:** One shared `sheet()` motion:
  - It rises 48 dp to 0 on PAGE, with alpha on FADE.
  - Scrim alpha equals sheet progress × 0.55.
  - Drag-to-dismiss hands the velocity to the spring.
  - Exit runs on CLOSE.
  - Rows stagger 24 ms, capped at 8.
- **Happy touch:** The grab handle widens by 8 dp while moving and returns on SETTLE.
- **Confidence:** [Likely]

### 6. Wallpaper parallax across pages
- **Rivals:** [Certain, public API] Launcher3 calls `WallpaperManager.setWallpaperOffsets(windowToken, x, y)` as it scrolls.
- **Tang now:** [Certain] No call. Tang draws over the system wallpaper.
- **Proposal:** On each frame, send `xOffset = page_x/(n−1)` along with `setWallpaperOffsetSteps`. This requires #1.
- **Caveats:**
  - It needs the Activity's window token and a window that shows the wallpaper.
  - Many static wallpapers on recent Pixel builds don't pan, and some live wallpapers ignore offsets.
  - **Do not plan on `setWallpaperZoomOut`.** [Likely] It is a hidden API.
- **Confidence:** [Certain] for the API. [Guessing] that the effect is visible on this phone (verify item 10).

### 7. Home press while already on home
- **Rivals:** [Likely] Pixel closes any open overlay and then scrolls to the default page.
- **Tang now:** [Certain] Everything resets in a single frame (ui.rs:954-990, marked "Phase 5 animates it").
- **Proposal:**
  - Overlays close on CLOSE.
  - The pages scroll on PAGE through #1, and only the last 1.5 page-widths play.
  - **Overlay close and page scroll run in parallel, never one after the other.**
- **Happy touch:** The wordmark hops on landing. **Confidence:** [Certain] for the gap.

### 8. Workspace switch on a spring, following the finger
- **Tang now:** [Certain] A fixed 250 ms cubic ease-out (bundle_view.rs:126-140). It is the only spatial motion in Tang on a curve rather than a spring, so it can't be interrupted.
- **Proposal:** Put `ws_slide` on PAGE with velocity handoff, and drive the theme crossfade from slide progress.
- **Happy touch:** The workspace name chip bounces once on SETTLE. **Confidence:** [Certain] for the gap.

### 9. Search moves with the keyboard
- **Rivals:** [Likely] Pixel's all-apps search rides the IME through WindowInsetsAnimation.
- **Tang now:** [Certain] No `WindowInsetsAnimation` in the code. [Likely] The content jumps.
- **Proposal:** Use `WindowInsetsAnimation.Callback` (public on API 30). Pass the IME inset for each frame to Rust, and anchor the results card to it exactly, with no spring of Tang's own.
- **Feasibility:** Medium. It needs a JNI hook and a check that it stays in sync with Tang's frames. **Confidence:** [Likely]

### 10. Drag reflow
- **Rivals:** [Likely] Pixel shows a reorder-preview wiggle over occupied cells and flies the icon to its cell on drop. iOS adds jiggle.
- **Tang now:** [Likely] Reflow is instant. Drop and refuse already animate.
- **Proposal:**
  - Displaced icons move from old to new cell on SLIDE.
  - Stagger 24 ms by distance from the drag, capped at 8.
  - Play a CLOCK_TICK or SEGMENT_TICK haptic once per cell change, never once per frame.
- **Happy touch:** In edit mode, icons bob 2 dp on sine waves with a random phase each. Add a ±1.5° rotation only if gpui can rotate a texture, which is unconfirmed.
- **Confidence:** [Likely]

### 11. Popup menu grows from the icon
- [Guessing] It is unknown whether Tang's menu grows from the icon today. It opens on LIFT. Check this on the device before doing any work.
- **Proposal:** Grow the clip rect from the icon's bounds, stagger rows at 24 ms, and fade the scrim on FADE.

### 12. Tang-styled toasts
- **Tang now:** [Certain] System Toasts (LauncherBridge.java:1491).
- **Proposal:** Reuse the spec R hint. It rises 24 dp on LIFT, stays for about 2 s, and fades on FADE. Copy uses the -ang rhyme. **Confidence:** [Likely]

### 13. Feed and recordings list insert/remove
- Reuse ResultsMotion: insert pops in, and remove collapses height on CLOSE while the rows below slide on SLIDE. **Confidence:** [Likely]

### 14. Overscroll stretch on every list
- Use the same rubber-band formula as #1, and spring back on SETTLE.
- [Likely] Android 12+'s stretch scales content instead of widening gaps. Widening gaps is Tang's own idea, not a copy of Android. **Confidence:** [Likely]

### 15. Unlock reveal
- **Rivals:** [Likely] Launcher3's workspace rises from a locked y-offset. [Guessing] The value is about 80 dp, recalled and not fetched.
- **Proposal:** A variant of #2: a +32 dp rise with alpha ≥ 0.85, and the wordmark lands last.
- **Guards:**
  - Register ACTION_USER_PRESENT dynamically and play only when Tang is on top.
  - Keep the reveal under about 350 ms in total, because unlocks are frequent.
- **Confidence:** [Likely]

### 16. Page indicator jelly
- The active dot stretches into a pill that tracks `page_x`, then shrinks on SETTLE. It fades in on touch and fades out 800 ms after scrolling stops. This needs #1.

### 17. Widget add and resize
- **Proposal:** A newly placed widget's clip rect grows from 0.94 on LIFT. During a resize the rect follows the finger, and on release it settles on SETTLE.
- **Note:** A hosted AppWidget view is a separate surface. [Guessing] Whether it can follow Tang's clip rect frame by frame is unknown.

### 18. Theme change outside a workspace switch
- Crossfade chrome colours on FADE, reusing `step_slide_theme`.

### 19. Rotation and config change
- Low priority: a crossfade plus a 16 dp settle. [Guessing]

### Haptics pass
| Moment | Haptic |
|---|---|
| Page settle | SEGMENT_TICK (API 34). [Guessing] whether rivals do this; it is a Tang choice. |
| Back or drop-target commit | GESTURE_THRESHOLD_ACTIVATE (API 34) |
| Accepted drop | CONFIRM (API 30), plus a PRIMITIVE_THUD composition when supported |
| Refusal | REJECT (API 30), paired with the shake |
| HOLD lift | LONG_PRESS |

[Certain, API] Use composition primitives (API 31) only when `areAllPrimitivesSupported` returns true. Fall back to the constants otherwise.

### Optional "motion speed" setting
[Certain] Nova does have an animation speed setting, but it has no "Pep" setting. The name in the draft was invented.

A Tang slider for speed s from 0.75× to 1.3× would scale **k by s² and c by s**, which keeps ζ and the bounce character. It stacks with the system animator scale, and scale 0 means instant (LauncherBridge already reads it).

### Out of reach
- **Icon-to-window and window-to-icon morph.** [Certain] Remote animation is signature-permissioned. Public `ActivityOptions.makeClipRevealAnimation` and `makeScaleUpAnimation` are available for the launch side only.
- **`setWallpaperZoomOut`.** [Likely] Hidden. Use a dim scrim on FADE as a stand-in.
- **Blurring the wallpaper behind Tang.** [Likely] `Window.setBackgroundBlurRadius` (API 31) is public, but it requires a translucent window and is disabled by battery saver or low-end devices. It is a maybe, so test it.

---

## Keep these snappy
- T9 keystrokes: text and highlight update on the same frame. Only result rows animate (spec N).
- Press-down: HOLD responds immediately.
- Launch: the system clip-reveal starts on the tap frame, never after Tang's own animation.
- List scrolling and page drags: 1:1, with no smoothing or lag-behind effects while touching.
- Repeated actions: skip or truncate the welcome and unlock reveal.
- Animator scale 0: everything is instant.
- Any entrance motion is cancelled the moment the user touches the screen.

---

## Top-10 build order
1. **Tokens and helpers:** PAGE, FADE and CLOSE, a `retarget(pos, vel)` helper, and an s-scaling helper.
2. **Finger-tracked pages** (#1), with the edge rubber-band and the settle tick.
3. **Welcome back** (#2), then **unlock reveal** (#15), after measuring onResume timing.
4. **Shared `sheet()`** (#5).
5. **Folder clip-rect grow** (#3).
6. **Predictive back** (#4).
7. **Animated home press** (#7) and **workspace slide on PAGE** (#8).
8. **Wallpaper offsets** (#6, only if verified on the device) and **jelly indicator** (#16).
9. **Drag reflow and edit bob** (#10).
10. **IME-synced search** (#9), **Tang toasts** (#12) and **list motion** (#13).

---

## Verify on the device (Tang and Pixel Launcher side by side, `adb shell screenrecord`, step frame by frame)
1. **App launch.** Does the clip-reveal read as one motion with the LAUNCH squash?
2. **Return home.** When does onResume fire relative to the close animation? Is Tang visible behind it? This sets the welcome-back start alpha and delay.
3. **Page swipe.** Pixel's frames to settle, whether it overshoots, any haptic at the snap, and edge behaviour.
4. **Folder open and close.** Duration and close ratio.
5. **All-apps drawer.** Settle time, scrim curve and status-bar flip point.
6. **Predictive back.** Is the system setting on? Offset and inset in dp, and commit duration.
7. **Long-press popup.** Does Tang's menu grow from the icon? Pixel's row stagger.
8. **Unlock.** Pixel's rise distance and timing.
9. **Keyboard.** IME duration, and whether Tang's search jumps.
10. **Wallpaper.** Does `setWallpaperOffsets` move this wallpaper? Is wallpaper zoom visible on Pixel?
11. **Bounce character.** Do LAUNCH (ζ 0.46) and SETTLE (ζ 0.40) read as cheeky, not wobbly, next to Pixel's ζ of about 0.8?
12. **Frame pacing.** Any dropped frames during a stagger plus a page settle at max refresh rate.

Follow the phone-sharing protocol: claim and release the 10a, back up layout.toml, and leave stayon usb on.

---

## Corrections made
1. **FADE settle time:** a critically damped spring at ω≈28 takes about 200 ms to reach 2%, not 140 ms.
2. **PAGE overshoot:** PAGE (ζ 0.8) overshoots about 1.5%, which is invisible. The draft's "lands on the PAGE overshoot" in #1 can't happen, so happy bounces now use SETTLE. I flagged that PAGE is quicker than most existing tokens.
3. **Speed slider math:** multiplying stiffness alone doesn't change settle time (8m/c) and only changes ζ. Speed now scales k by s² and c by s. "Nova Pep" was invented; Nova's real setting is "animation speed".
4. **Exit ratio:** CLOSE is about 73% of PAGE, not 60%. The rule now says 60–75%.
5. **Laggy proposals fixed:**
   - #1's jelly lag broke 1:1 tracking; it now applies on release only.
   - #2 and #15 started visible content at alpha 0, which would blank home behind the closing app; they now start at ≥ 0.85.
   - #3's puff ran before the open; it now runs in parallel.
   - #7 now runs overlay close and page scroll in parallel.
   - #15 is shortened.
6. **Rival claims downgraded:**
   - Launcher3 paging uses an OverScroller, not a spring.
   - The page-snap SEGMENT_TICK is not attested for rivals.
   - The −80 dp locked offset is recalled, not certain.
   - Stagger and duration numbers are guesses.
   - Android's stretch scales content rather than widening gaps.
7. **API precision:**
   - Remote animation is signature-permissioned (now [Certain]).
   - Predictive back also needs the user setting or target SDK 35+.
   - Wallpaper offsets need the window token, and many static Pixel wallpapers don't pan.
   - Blur needs a translucent window and is disabled under battery saver.
   - API levels added to the haptic constants.
8. **Inventory confirmed by grep:** the plain back callback (LauncherActivity.java:89), Toasts (LauncherBridge.java:1491), and no calls to wallpaper offsets, insets animation or SEGMENT_TICK. The draft's Toast location at ui.rs is corrected to point to the bridge. The widget-surface sync caveat is added.