# Phase 3.7 — implementation specs

Owner: design (search-pill session). Implementer: Phase 3 session (branch `phase-3.7-p3`).

**How to read this.** Each item has the spec (drafted from the code and the design generator, with sources), **Decisions** (values the sources did not settle; the designer's proposal is adopted unless the user overrides it), and **Review corrections** (an independent reviewer checked every number against the sources; where a correction conflicts with the spec text, **the correction wins**).

Global rules: sizes are powers of two or sums of two powers of two (1 dp borders exempt); every text size is `tang_ui::rem(n)`; type ramp H1 Shrikhand 34 · H2/H3/H4 Righteous 24/18/16 · P/Details/Label DM Mono 12/10/9; all motion respects reduce motion (end states only). Design source of truth: `design/tools/build.py`, `design/tools/polish.py`, `design/Tang-design-system.figcraft`.

Status: **all sections ready to implement** (2026-11-24).


## 1 · Context menu

### A. Context menu as a tang-ui component (card, header, icon tabs, rows, footer buttons, glyphs, notch, lift-spring open)

**Component:** tang-ui: new module crates/ui/src/menu.rs (ContextMenu builder + card(), notch(), round_button(), glyph(), row(), tabs()); crates/app/src/popup.rs shrinks to app wiring; menu_view in crates/app/src/ui.rs calls it

**Note first:** [Certain] the current shipped code and the design disagree on several numbers (scrim, header inset, footer), and some design numbers break the size rule. Every such case is listed under decisions_needed rather than settled here.

#### Structure, top to bottom (all dp)
- **Card** [Certain, popup.rs:15-17,44-51]: radius 20, fill `surface`, 2 dp `text` border, hard no-blur `accent` shadow offset (4, 4). Width = min(256, viewport − 32 − left inset) (popup.rs:28, ui.rs menu_view). Vertical padding 8 (`PAD`).
- **Tiles:** centre the card on the icon's x, clamped to [16 + inset_l, vw − 16 − width]. **Result rows:** left = 16 + inset_l (ui.rs menu_view).
- **Header** [Certain]: height 24, app name in caps (`small_caps`: uppercase, joined with U+200A hair spaces), one line with an ellipsis. Text `tang_ui::rem(10.0)` (Details, DM Mono 10) in `text_dim`. Horizontal padding 16 in code (ui.rs); the design uses 14 (build.py popup_v2), see decisions.
- **Icon tabs** [Certain, build.py popup_v2 / tabs2; ROADMAP 3.7 line 91]: a segmented pill with two segments, bolt = Actions and shield = Permissions. Track fill `muted`. The selected segment is filled with `text` and its glyph is drawn in `bg`. The unselected glyph is drawn in `text`. Glyphs are 18 dp. Each segment's hit target is 48 dp. The tab band takes 34 dp (`TABS`). Card height = the taller tab's natural height, so switching never moves or resizes the card (polish STATE_NOTES). Switching tabs: swap content with no animation [Guessing, the sources are silent].
- **List rows** [Certain, popup.rs:19-20; ROADMAP 78]: 40 dp visual height, 48 dp hit area (4 dp of hit slop above and below), 12 dp left inset, 20 dp glyph or icon, label starts 30 dp from the inset. The label is one line with an ellipsis, in `text`.
  - *Open*: the Open glyph (arrow out of a box) at 20 dp.
  - *Shortcut* (at most 4, matching Android's cap): the shortcut icon (24 dp in code, `SHORTCUT_ICON`), the label, and a drag handle on the right (2×3 dots, r 1.3, 5 dp pitch, `text_dim`). The label keeps clear of the handle by 30 dp. Dragging a shortcut out of the menu pins it.
  - *Permission*: glyph, label, an optional sub-line in Details `text_dim`, and a toggle on the right (36×20, radius 10, knob r 7). On: track `accent`, knob `surface`. Off: track `muted`, knob `text_dim` (build.py toggle). Tapping the toggle opens ACTION_APPLICATION_DETAILS_SETTINGS. Tang never flips the toggle itself (ROADMAP 63).
  - *Pressed state* for any row: a `muted` band [Likely, the same convention as result rows].
- **Footer, Actions tab**: a divider (1 dp `text` at 25% opacity, 12 dp side inset), then round buttons App info, Hide and Uninstall (plus Pause and Widgets when available). Each button is a 36 dp `muted` circle (popup.rs:22,54) with an 18 dp glyph in `text`. Each needs a 48 dp hit area: wrap the 36 dp circle in a 48×48 transparent target so the targets touch rather than overlap. Every button needs a TalkBack label (ROADMAP 107).
- **Footer, Permissions tab**: the hint "Tap a switch → its system page." in Details `text_dim`.
- **Notch** [Certain, popup.rs:77-104]: a 16×8 triangle filled `surface` with a 2 dp `text` stroke on the two slanted sides only. It sits on the card edge facing the anchor and its tip points at the anchor's x (icon centre for tiles). Its x is clamped to at least radius + 4 from either card corner [Guessing].
- **Glyphs**: stroke-drawn outline Material-style icons on a 24-unit grid (popup.rs `glyph`): Open, Info, Uninstall, Hide, Pause, Keyboard. Add Bolt and Shield (from build.py glyph_bolt and glyph_shield) and the permission glyphs. The enum moves into tang-ui as `tang_ui::Glyph`.

#### Type
- Header: rem(10), Details.
- Hint and permission sub-line: rem(10), Details. The design's 9.5 is not on the ramp.
- Row labels: the ramp has no 15 (the design uses SUBF 15). See decisions.
- All text in rem; every size above that is not text stays in dp.

#### Motion
- **Open (new)**: drive the open progress `p` with a SpringAnimation using tang_ui icon `LIFT_SPRING` = (stiffness 400, damping 28, mass 1) (icon.rs:48), from 0 to 1. Start it on the same frame as the anchor icon's lift (icon.rs:156), so card and icon settle together.
- From `p`:
  - opacity = p
  - width = width × (0.92 + 0.08p)
  - the card slides 12(1 − p) dp toward the anchor
  - scrim alpha = SCRIM × p
  (ui.rs menu_view, today's mapping)
- Clamp opacity and alpha to [0, 1]. The spring at ζ≈0.7 overshoots by about 1%, so let only the width and slide overshoot.
- **Close**: keep 100 ms accelerate, `from·(1 − t²)` (popup.rs:14,113-131). If a close starts mid-open, start it from the current `p`. Drop the menu when the close finishes.
- **Animator scale k**: stretch every duration by k. For the spring, scale time by 1/k.
- **Reduce motion** (k = 0 / App::reduce_motion): open shows `p` = 1 at once; close removes the menu at once.
- Haptic: LONG_PRESS on open (already on the long-press path).

#### Edge cases
- **Layout moves while open** (rotation, keyboard, insets): drop the menu (ui.rs `m.layout` check).
- **Long app name**: ellipsize the header; the full name goes to TalkBack.
- **No shortcuts**: the Actions list shows only Open, and the card height still follows the taller tab.
- **Permissions unavailable** (not GrapheneOS, or no permission data): hide the tab bar [Guessing].
- **Width**: at width < 160 the footer buttons may not fit 3×48. Never shrink a target; let the footer row scroll or wrap [Guessing].

**Decisions** (adopted proposals):

- The tab track is 28 dp tall in build.py, which breaks the size rule (28 = 16+8+4). Propose 24 dp for the track with a 20 dp selected segment (2 dp inset), keeping the 34 dp tab band and the 48 dp touch target.
- The footer row is 53 dp in build.py (ACT_FOOT = 9 + 44) and the buttons sit at a 44 dp pitch; neither fits the size rule. Propose: 8 dp divider band (1 dp line in the middle) + 48 dp button row (36 dp circles centred in 48 dp targets, 0 gap, starting at the 12 dp inset) = 56 dp footer. Each target is 48 dp (32+16).
- Header inset is 16 dp in code and 14 dp in the design; 14 breaks the size rule. Propose 16 dp.
- The notch sits 28 dp from the card's left edge in the design (breaks the size rule) and centred on the icon in code for tiles. Propose: tip at the anchor x, clamped to at least 24 dp from either card edge.
- Row label size: the design uses 15, which is not on the ramp. Propose rem(16) H4 Righteous, matching result rows. The alternative is P rem(12) DM Mono if 16 overflows a 256 dp card.
- The permission sub-line and hint are 9.5 in the design. Propose rem(10) Details.
- Shortcut icon: 24 dp in code, 22 dp in the design. Propose 24 dp (22 breaks the size rule).
- Tab switch animation: none in the sources. Propose the selected segment sliding on LIFT_SPRING (400/28/1), with an instant swap under reduce motion.
- Should the spring open also be used when a menu opens from a result row, where no icon lifts? Propose yes, the same spring, for consistency.

**Review corrections** (win over the text above):

- **Footer = 8 dp divider band + 48 dp button row = 56 dp, which fits the size rule**: 56 = 32+16+8 is a sum of three powers of two, so it breaks the size rule the proposal is meant to satisfy. → Use a 48 dp footer with the 1 dp divider drawn on its top edge (no extra band), or 64 dp (8 divider band + 48 row + 8 bottom), and update the min_h and natural-height formulas to match.
- **Toggle 36x20, radius 10, knob r 7 (build.py toggle)**: A knob of r 7 gives a 14 dp diameter, and 14 = 8+4+2 breaks the size rule. The draft states it as fact and does not flag it. → Add a decision: knob 16 dp diameter (2 dp inset in a 20 dp track) or 12 dp; propose 16.
- **Drag handle dots r 1.3, 5 dp pitch, adopted as fact**: r 1.3 (2.6 dp dot) is not a size-rule value and is not a 1 dp border. → Move it to decisions_needed and propose 2 dp dots (r 1) at a 5 dp pitch, or 3 dp dots.

<details><summary>Sources</summary>

- crates/app/src/popup.rs:13-30 (OPEN 180ms, CLOSE 100ms, RADIUS 20, BORDER 2, SHADOW 4, HEADER_H 24, ROW_H 40, SHORTCUT_ICON 24, BUTTON 36, GLYPH 18, PAD 8, GAP 10, NOTCH 8, MAX_W 256, SCRIM 0.40)
- crates/app/src/popup.rs:44-66 card/round_button/tint, 71-75 small_caps, 77-104 notch, 109-141 progress/decelerate/stretch, 144-283 glyphs
- crates/ui/src/icon.rs:47-50 HOLD/LIFT/LAUNCH/SETTLE springs; icon.rs:156 LIFT spring usage
- crates/app/src/ui.rs:4081-4130 menu_view (width, left clamp, slide 12*(1-p), width 0.92+0.08p, opacity p, header rem(10) text_dim px 16)
- design/tools/build.py:544 ACT_FOOT=53 PERM_FOOT=24; 529 LH=40; 547-610 popup_v2 (TABS 34, tab track 28 r14, segment 24 r12, glyph 18, notch x+28, drag handle, footer buttons r16 at 44 pitch); 449 toggle 36x20
- design/tools/polish.py:217-220 DOCS Context menu; 253-258 MOTION; 273 STATE_NOTES
- ROADMAP.md lines 63, 72, 78, 85, 91, 107

</details>

### B. Popup overflow: pinned chrome, scrolling list with fade + thumb, placement, notch flip, minimum height

**Component:** tang-ui menu.rs (ContextMenu layout + scroll list); placement stays in launcher_core::menu::place (crates/core/src/menu.rs)

#### Layout
- The card is a flex column with three pinned parts:
  - **header (24) + tabs (34)**, flex_none
  - **list**, flex_1, min_h_0, overflow_y_scroll
  - **footer**, flex_none
- Only the list scrolls; header, tabs and footer never do (polish STATE_NOTES; ROADMAP 94).
- Natural height = PAD + 24 + 34 + max(actions list + action footer, permissions list + permissions footer) + PAD + 2×BORDER. The max over both tabs means switching tabs never changes the height.
- Action list = (1 + shortcuts) × 40; permission list = perms × 40.
- Today's `popup::height(rows)` has no tabs term and must be replaced.

#### Placement
- Space available [Certain, core menu.rs:81-89 and build.py popup_v2]:
  - above = row_top − GAP(10) − safe_top
  - below = safe_bottom − row_bottom − GAP
  - safe_top = status bar inset; safe_bottom = viewport − max(nav bar, IME)
- Rules:
  1. If natural ≤ above → open **above** at natural height.
  2. Else if natural ≤ below → open **below** at natural height.
  3. Else → open on the larger side (ties go above), height = max(min_h, that side's space).
- min_h = fixed chrome + one list row + footer = PAD + 24 + 34 + 40 + footer + PAD + 2×BORDER (build.py `max(fixed + LH + ACT_FOOT, …)`; ROADMAP 96).
- The footer in min_h is the current tab's footer. Because both tabs share one height, use the larger footer.
- Today's code uses `max_h.max(ROW_H)`, which is wrong: it must clamp to min_h.
- If min_h is larger than both sides, the card may overlap the anchor's far edge. Keep the anchor visible and overlap the scrim side instead [Guessing].
- Card edge position:
  - above: bottom = vh − row_top + GAP
  - below: top = row_bottom + GAP
- **Tile anchors** (home and dock icons): row_top/bottom = the icon's lifted bounds, not y ± ROW_H/2 [Likely; today the code reuses ROW_H for tiles].

#### Notch
- Above → on the bottom edge, pointing down.
- Below → on the top edge, pointing up (`notch(.., down=false)`, path mirrored).
- It overlaps the border by 2 dp so the stroke joins (build.py draws its base 2 dp inside the edge).

#### Scroll cue (only when content height > list height)
- **Bottom fade**: 20 dp tall at the bottom of the list, `surface` ramping from 0 to about 0.95 alpha. The design steps it as four 5 dp bands at 0.25/0.47/0.69/0.91; implement it as a gradient.
  - The fade is clipped inside the card's inner radius 18 (20 − 2 border).
  - It hides at scroll end [Guessing, sources silent; propose it fades out over the last 20 dp of scroll].
- **Thumb**:
  - width 3, radius 1.5
  - fill `text_dim` at 70%
  - 5 dp from the list's right edge (design: x = PW − 4 − 5) and 3 dp from its top
  - length = max(18, H² / content_h)
  - position = scroll fraction × (H − length)
  - Non-interactive.
- **Scrolling**: the list scroll is the only drag target inside the card. A scroll-wheel or drag on the list must not close the menu; only the scrim does that.
- **Reduce motion**: the fade and thumb appear and move with the scroll, with no animation.

#### Edge cases
- Keyboard open: safe_bottom shrinks and placement is recomputed. A layout change drops the menu (existing behaviour).
- Font scale 2.0: rows stay 40 dp, so labels ellipsize and nothing reflows (ROADMAP 107).
- Five or more permissions (PERMS_LONG, 8 rows): the list scrolls, and the Actions tab gets the same height with empty space below its rows.

**Decisions** (adopted proposals):

- min_h must count the footer of one tab or the larger of the two. Propose the larger, since both tabs share one height.
- The bottom fade hides at scroll end? Propose it fades out linearly over the last 20 dp of scroll.
- Thumb fades out when idle? Propose it always shows while the list overflows (it matches the design and avoids extra motion).
- Thumb right offset: the design gives 5 dp, which breaks the size rule (5 = 4+1, fine as two powers but not on the listed steps). It is allowed as 4+1, so keep 4 dp for a cleaner step? Propose 4 dp.
- Anchor bounds for home/dock tiles in place(): propose the icon's visual bounds plus its LIFT offset (4 dp), replacing y ± 20.

**Review corrections** (win over the text above):

- **Thumb 5 dp from the list's right edge (design x = PW-4-5); decision says 5 breaks the size rule, then says it is allowed, then proposes 4**: The list clip is PW-4 wide, so a 3 dp thumb at x = PW-4-5 sits 2 dp from the clip's right edge, not 5. The decision also contradicts itself: 5 = 4+1 complies with the rule. → State the thumb's right gap as 2 dp (design value, rule-compliant) and delete the contradictory decision.
- **Natural height = PAD + 24 + 34 + max(...) + PAD + 2xBORDER (build.py)**: build.py:550 uses fixed = PAD+HEAD+TABS+PAD with no border term, so the formula as cited disagrees with its source. → Either drop the 2xBORDER term to match build.py, or note that it is a code-side addition (popup::height adds 2*BORDER) and record the choice as a decision.

<details><summary>Sources</summary>

- design/tools/build.py:547-560 placement + min height, 562-564 notch flip, 579-604 list clip, fade, thumb
- crates/core/src/menu.rs:81-89 place()
- crates/app/src/ui.rs:4090,4106,4115-4119 place call, max_h.max(ROW_H), above/below positioning
- crates/app/src/popup.rs:33-36 height(), 77-104 notch(down)
- design/tools/polish.py:218 variants, 273 STATE_NOTES
- design/tools/build.py spec_card (Pinned, Scroll cue, Placement, Height rules)
- ROADMAP.md lines 94, 96, 107

</details>

### C. Popup scrim: bg ~55% except the anchor, tap to close

**Component:** tang-ui menu.rs (Scrim element with an anchor cut-out / redraw slot); wired in crates/app/src/ui.rs replacing the scrim-top / scrim-row / scrim-bottom divs at ~4674-4693

**Gap first:** [Certain] today's scrim is **black at 40%** (popup.rs:30 `SCRIM = 0.40`, ui.rs:4674 `Rgb(0)`). The design and ROADMAP 95 say **`bg` at 55%**. The memory rule that colours always come from the wallpaper theme also points to `bg`.

#### Spec
- **Colour**: the theme `bg` at alpha 0.55 × p, where p is the open progress from item A. It fades with open and close and is 0 when the menu is gone.
- **Coverage**: the whole viewport, including under the status bar and nav bar, except the anchor.
  - **Result-row anchor**: cut out the pressed row's band, which stays bright and keeps its `muted` pressed highlight.
    - The band runs from row_top + 2 to row_top + ROWH − 2 (ROWH 48, so the clear band is 44 dp tall).
    - It is inset 16 dp from each screen edge: the side strips stay scrimmed (build.py frame_v2, four scrim rects).
    - Code today clears ROW_H 40 across the full width; move to the design's band.
  - **Home/dock/drawer icon anchor**: scrim the whole screen, then redraw the pressed icon above the scrim in its lifted state (LIFT 4 dp, accent shadow), next to the notch (ROADMAP 95). The tile label is not redrawn [Guessing]. The redrawn icon keeps its badge and notification dot.
  - **Folder tile** (later phase): the tile stays above the scrim (ROADMAP 144).
- **Z-order**: content, then scrim, then the redrawn anchor, then card + notch.
- **Input**:
  - Mouse-down or a scroll/drag anywhere on the scrim closes the menu: `close_menu()` starts the 100 ms close, and the event is occluded so nothing underneath gets it.
  - A tap on the anchor band or the redrawn icon also closes it (today's `scrim-row`).
  - Taps inside the card never reach the scrim.
  - Back gesture or key closes the menu.
  - A drag that starts on the lifted icon continues into an icon drag (existing long-press state machine): the scrim fades out with the close and does not swallow that drag.
- **Motion**: alpha follows p, so it springs in with the card (item A) and fades with the 100 ms accelerate close. Under reduce motion it appears and disappears at once at 0.55.
- **Accessibility**: the scrim is announced as "Close menu" and focus moves into the card [Guessing].

#### Edge cases
- Anchor near the screen top under the status bar: clamp the clear band to the viewport.
- Theme switch while the menu is open: the scrim uses the new `bg` on the next frame.
- Dark `bg` against a dark wallpaper keeps 55%. Do not raise it per theme.

**Decisions** (adopted proposals):

- Scrim alpha: code 0.40 black versus design and ROADMAP bg 0.55. Propose bg at 0.55 and change popup::SCRIM.
- Redraw the tile label above the scrim along with the icon? Propose icon only, matching the 'icon redrawn' wording.
- Should the 16 dp side strips beside the result band be scrimmed (design) or not (code)? Propose scrimmed, as designed.
- Should the drawer-grid anchor behave like home and dock (icon redrawn above the scrim)? Propose yes.
- TalkBack: propose a scrim node labelled 'Close menu', with initial focus on the menu header.

**Review corrections** (win over the text above):

- **Result-row clear band runs row_top+2 to row_top+ROWH-2 (44 dp) with 16 dp side strips scrimmed (build.py frame_v2, four rects)**: build.py:508-509 draws only two full-width scrim rects (0..W): top ends at pY+2, bottom starts at pY+42. That leaves a 40 dp band clear across the full width. There are no side strips and no four rects, so the decision 'side strips scrimmed, as designed' cites a design that does not exist. → Spec the clear band as pY+2 to pY+42 (40 dp) across the full viewport width, which matches both code ROW_H 40 and the design. Drop the side-strip decision.

<details><summary>Sources</summary>

- crates/app/src/popup.rs:29-30 SCRIM = 0.40
- crates/app/src/ui.rs:4666-4695 scrim-top/row/bottom, dismiss on mouse down and scroll
- design/tools/build.py frame_v2 (bg at opacity 0.55, four rects leaving the pressed band clear with 16 dp side strips)
- design/tools/polish.py:255 MOTION (scrim fades with close, anchor stays bright)
- ROADMAP.md lines 95, 144

</details>


## 2 · Search pill states

### (D) Search-pill states Loading, Error, Disabled, Read-only

**Component:** tang_ui::pill (crates/ui/src/pill.rs: animated_search_pill, PillMotion, focus_ring) + call site crates/app/src/ui.rs (~L4746 search pill block)

**Gap to flag first:** [Certain] the design draws Error in `accent2`, but `crates/theme` has no `accent2` accessor. The public roles are bg, surface, text, text_dim, accent and highlight (theme/src/lib.rs:170-175). So the Error colour has to be decided (see decisions). [Certain] Disabled exists as a caption only ("Search turned off for this workspace"). Nothing in the app or settings model turns search off today, so its trigger has to be decided too.

#### API
```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PillState { #[default] Live, Loading, Error, Disabled, ReadOnly }
pub struct PillMotion { pub focused: bool, pub key_seq: u32, pub miss_seq: u32, pub launch_seq: u32, pub mode_seq: u32, pub state: PillState, pub reduce_motion: bool }
```
- Empty, Focused and Filled stay as they are: they come from `empty` and `focused` while `state == Live`.
- `PillMotion` stays `Copy + Default`. `Default` gives `Live`, so existing callers are unchanged.
- `animated_search_pill(t, m, empty, height, label, key)` keeps its signature. Callers pass their copy text as `label`.
- Helpers: `pill_error_message(t) -> impl IntoElement` (the line below the pill) and `pill_progress(t, frac: Option<f32>)`. `None` means indeterminate.
- Layout constants: keep `RESERVED_ABOVE` (8), `RESERVED_LEFT` (8), `RESERVED_BELOW` (4) and `RESERVED_RIGHT` (4).
- Add `pub const ERROR_LINE: f32 = 24.0;` for the message row below the pill. In polish.py the Error frame is 96 dp tall against 72 for the other states, so the message adds 24 dp. In ui.rs, push results and the drawer slot down by `ERROR_LINE` only while `state == Error`.

#### Shared geometry (unchanged)
All states keep the same geometry. Source: pill.rs, lib.rs tokens and build.py:1025.
- Body: `SEARCH_H` = 48 dp tall, `RADIUS_PILL` 24 dp, fill `t.text()`.
- Hard shadow: `SHADOW` 4 dp down-right, fill `t.accent()`.
- Label: `rem(TEXT)` (16), with a 16 dp inset made of 8 dp padding plus 8 dp inside the clip.

#### Loading
**When:** from launch until the first app index (the app listing) has been built. Leave Loading as soon as the list is ready.

**Visual** (polish.py:335-337):
- Body and shadow look as at rest: no lift, no ring.
- Label: the placeholder at the empty colour, `ca(t.bg(), 0xb8)`.
- Progress bar inside the body, 24 dp in from each side (x 24 → w-24).
- Bar is 4 dp tall with a 2 dp radius. Its top sits 36 dp below the body top, which leaves 8 dp above the body bottom.
- Track: `t.text_dim()` at 50 % opacity.
- Fill: `t.accent()`. The design shows it 40 % full.
- The bar is drawn over the label row's lower part.
- The mode key still shows.
- The bar itself is the non-colour signal.

**Input:**
- Tapping focuses the pill and the keyboard opens. Typing is allowed and filtering runs once the index lands.
- Enter does nothing until then.
- No miss shake while Loading. An empty result is not a miss yet.

**Motion:**
- Determinate if the indexer reports progress: the fill width animates to the new fraction.
- Otherwise indeterminate: a 40 % segment slides across the track.
- Exit: the bar fades out (see decisions).
- Reduce motion: a static bar at the current fraction (40 % when indeterminate), with no slide and no fade.

#### Error
**When:** the app listing fails (package query error or empty listing failure). Stay in Error until a retry succeeds. A successful retry goes to Live, passing through Loading while it rebuilds.

**Visual** (polish.py:331-334). Ring, icon and message together, so the state never relies on colour alone:
- Ring: 2 dp stroke, radius 28 dp. It is drawn at the focus-ring box, x 12 → w-12 and y body-4 for 60 dp, the same box `focus_ring` uses: 4 dp lift + 2 dp gap + 2 dp ring top-left, flush with the shadow bottom-right. Colour = ERROR role (decision).
- Body: unchanged, not lifted.
- Message row under the pill, 8 dp below the shadow (64 dp below the body top):
  - Dot: a 12 dp circle (radius 6) in the ERROR role, centred x 24, with a '!' in `t.bg()` in Righteous (SUBF) 12.
  - Text starts at x 36: "Couldn't load your apps · tap to retry". The design uses 12 dp, so this is P: DM Mono `rem(12)` in `t.text()`.
  - At a large font scale the text wraps to a second line and the message row grows.
- The pill label keeps the placeholder.

**Input:** tapping the pill or the message retries the listing and switches to Loading. The keyboard does not open in Error.

**Motion:**
- Entering Error plays the existing miss head-shake once (bump `miss_seq`, 192 ms beat + 768 ms ±16 dp).
- The ring fades in over the FOCUS_SPRING (400/28/1).
- Reduce motion: no shake, ring shown at once.

#### Disabled
**When:** search is turned off for the current workspace (caption polish.py:285).

**Visual:**
- The whole sticker (body, shadow and key) at 40 % opacity (polish.py:300 `dim`, op 0.4, and the generic Disabled caption "40 % opacity; does nothing").
- No ring, no caret. Label = placeholder.

**Input:**
- Tap, key toggle and typing are all no-ops. The keyboard is not shown.
- Swipe-up still opens the drawer, because it is a navigation gesture, not a search one. The drawer filter is hidden.

**Motion:**
- Opacity goes from 1 to 0.4 over 160 ms (MODE_MS, ease_out_quint).
- Reduce motion: instant.

#### Read-only
**When:**
- Previews and screenshots: the design system, the workspace preview in edit mode, and share images.
- The query is shown but cannot be edited.

**Visual** (polish.py:318-320):
- Body fill `t.surface()` with a 1 dp `t.text()` outline, the same radius and height.
- No hard shadow, no mode key, no caret, no ring.
- Query text in `t.text()` at `rem(TEXT)` with the same 16 dp inset.
- If the query is empty, show the placeholder in `t.text_dim()`.
- Keep the RESERVED_* space so the layout does not shift.

**Input:** no handlers are attached. Hit-testing passes through to the parent.

**Motion:** none.

#### Precedence and edge cases
- Precedence: ReadOnly > Disabled > Error > Loading > Live.
- When the pill moves out of Live, `focused` is forced to false and the keyboard is hidden.
- A query typed during Loading survives into Live.
- A drawer opened during Error shows the same message under the sheet's pill slot.
- Thread `reduce_motion` from `cx.reduce_motion()` (already used at ui.rs:1098) into `PillMotion` for every new animation.

**Decisions** (adopted proposals):

- ERROR role: crates/theme has no accent2. Proposal: add `Theme::accent2()` mapped from `palette.orange` (build.py Memphis uses accent2 #F54900, an orange next to accent red), gamut-mapped like the others. The fallback without a new role is `t.accent()`: the ring is still told apart from focus by the icon and message.
- Loading bar inset and timing: polish.py draws 24 dp in from the body sides (x 40 vs body 16). Proposal: keep 24 dp. Indeterminate sweep: a 40 % segment, a 1024 ms loop (matches CARET_BLINK_MS), linear. Exit fade: 160 ms (MODE_MS).
- Error message row height: proposal ERROR_LINE = 24 dp (power of two) plus wrap growth at a large font scale. The design gap above the message (64 - 56 = 8 dp) is kept.
- Error dot glyph: the design uses Righteous 12, which is off the type ramp (H4 is 16). Proposal: draw '!' as a vector (an 8 dp tall, 2 dp stroke) and keep text out of the dot.
- Disabled trigger: no workspace setting exists. Proposal: a `search_enabled: bool` per workspace in the layout/home settings, default true.
  **Decided (p37-close):** no new setting. Disabled = `search.max_results == 0` (search configured to return nothing, so the pill is inert); `PillState::resolve` gets it in `pill_state()` (crates/app/src/ui.rs). A per-workspace `search_enabled` stays a later option. Crash-loop fallback and edit modes were rejected: the fallback draws `safe_view` with no pill, and edit modes hide the pill rather than dim it.
- Read-only consumers: confirm which surfaces use it. Proposal: the design-system preview, the edit-mode page thumbnails and share/screenshot renders only.
  **Decided (p37-close):** no app surface draws a non-interactive pill today (edit-pages thumbnails and the Home-settings mini preview draw none; the Recordings pill is live), so the app always passes read_only = false. The preview crate's PREVIEW_DEMO loop now steps through Disabled and Read-only (with a typed query) before returning to Live.
- Typing during Loading: proposal allow it (the query is kept); the alternative is to block the keyboard until ready.
- Retry policy: proposal manual tap only, plus one automatic retry on the next PACKAGE_ADDED/CHANGED broadcast.

**Review corrections** (win over the text above):

- **Message row sits 8 dp below the shadow (64 dp below the body top); decisions: 'design gap above the message (64 - 56 = 8 dp)'**: [Certain] The shadow bottom is body top + 48 + SHADOW 4 = 52. polish.py draws the message text at Y0+64, so it is 12 dp below the shadow. 12 dp is the gap measured from the shadow, not 8. The 8 dp gap is measured from the ring bottom (Y0-4+60 = Y0+56). The spec states two different references for the same gap. → State it as: 'message text top at body top + 64 dp, which is 8 dp below the Error ring's bottom edge (body top + 56) and 12 dp below the shadow.' Use the same reference in the decisions entry.
- **Ring: 2 dp stroke, radius 28 dp, box y body-4 for 60 dp**: [Certain] Neither 28 (16+8+4) nor 60 (32+16+8+4) passes the size rule. [Likely] Both are derived values: pill.rs:306 rounds the focus ring at RADIUS_PILL + out, and 60 = 48 + LIFT/gap + SHADOW. An implementer who hard-codes them creates off-rule constants that drift from focus_ring. → Say: 'draw the Error ring with the existing focus_ring geometry (radius RADIUS_PILL + RING_GAP + RING, box from RESERVED_ABOVE/RESERVED_LEFT to the shadow's outer edge) with the body unlifted, colour = ERROR role.' Do not introduce constants of 28 or 60. Note in the spec that these are derived values and exempt from the size rule.
- **The ring fades in over the FOCUS_SPRING (400/28/1)**: [Likely] FOCUS_SPRING drives the lift offset through sampled_easing. Using it as an opacity curve gives the overshoot (damping ratio 0.7) on opacity, so alpha goes above 1 and then clamps. Today's focus ring fades with the lift, so the two only agree if the ring is tied to the same animation. Error has no lift, so 'fade over the spring' is ambiguous. → Specify: 'ring opacity 0 → 1 over MODE_MS (160 ms) with ease_out_quint, the same curve as the mode key (pill.rs:350).' Alternatively, use sampled_easing(FOCUS_SPRING) with the value clamped to 0..1. Reduce motion: shown at once.
- **Dot with a '!' in Righteous (SUBF) 12 (main spec body) vs decisions: draw '!' as a vector**: [Certain] The spec body tells the implementer to use Righteous 12, which is off the type ramp (Righteous sizes are 24/18/16), while decisions proposes a vector. The two conflict, so the body leaves an off-ramp style as the default. → In the body, write: 'dot 12 dp (r 6) in the ERROR role, centre x 24, centre y body top + 72; glyph pending decision (proposed: a vector "!" 8 dp tall, 2 dp stroke, in t.bg())'. Remove the Righteous 12 text instruction.
- **The bar is drawn over the label row's lower part**: [Likely] build.py:1033 centres the label at ty = y + (48 - 20*FS)/2. At font scale 1 the line box spans y+14..y+34, so a bar at y+36..y+40 does not overlap it. At font scale 1.5 or more, the rem-sized label grows into the bar. The spec claims an overlap that does not happen at 1x and does not say what happens at a large scale. → Replace the line with: 'The bar sits under the label (y+36..y+40). The label line box is clipped to end at y+36 (text stays rem; the clip is dp), so at a large font scale the bar is never covered.' Or put the alternative (shrink the label) in decisions.
- **Opacity 1 → 0.4 over 160 ms (MODE_MS, ease_out_quint)**: [Certain] No source gives Disabled a transition. MOTION 'Search pill' is silent, and MODE_MS/ease_out_quint is the mode-key slide (pill.rs:350). The spec presents an invented value as fact. → Move it to decisions_needed as 'Proposal: reuse MODE_MS 160 ms + ease_out_quint for the 1 ↔ 0.4 opacity change; reduce motion instant.' Keep the 0.4 value, which is sourced (polish.py dim()).
- **Label: the placeholder at the empty colour ca(t.bg(), 0xb8); Error 'pill label keeps the placeholder'**: [Certain] pill.rs:366 picks the colour from the caller's `empty` flag. The spec also allows typing during Loading, which makes the query non-empty. The spec does not say whether the typed query or the placeholder shows during Loading, or what Error shows if a query was typed before the failure. → Add: 'Loading: show the typed query in c(t.bg()) when non-empty, otherwise the placeholder at ca(t.bg(),0xb8). Error: keep any typed query visible (not editable); show the placeholder only when it is empty.' Also add that a query kept through Error is restored on a retry that succeeds.
- **ERROR_LINE = 24 dp; message wraps and row grows**: [Likely] The row holds rem(12) text, but ERROR_LINE is a fixed dp constant used to push results and the drawer slot down. Once the text wraps or the scale is above 1, results overlap the message. → Specify that the push-down equals the measured height of the message row (min ERROR_LINE 24 dp), or compute it as max(24, 8 + line_height(rem(12)) × lines). Do not use the constant alone.
- **If the query is empty, show the placeholder in t.text_dim()**: [Guessing] polish.py draws Read-only only with a query ('sig' in t.text) and never shows an empty Read-only case. text_dim on surface is an invented value with no contrast check. → Move it to decisions_needed: 'empty Read-only placeholder colour, proposed t.text_dim() on t.surface(); verify ≥ 4.5:1 contrast per wallpaper theme, else fall back to t.text().'

<details><summary>Sources</summary>

- design/tools/polish.py:308-342 spill() (Loading bar 24 dp inset, 4 dp, y+36, dim@0.5/accent 40%; Error ring 2 dp r28 at x12,y-4,60 tall, 12 dp dot, message 12 dp at x36; Read-only surface + 1 dp text stroke, no shadow/key; Disabled dim())
- design/tools/polish.py:285 CAPTIONS Search pill:Loading/Error/Disabled/Read-only + generic Disabled 40 %
- design/tools/polish.py:300-303 dim() op=0.4
- design/tools/polish.py:259-269 MOTION Search pill (springs, shake 192+768 ms, MODE 160 ms, reduce motion end states)
- design/tools/polish.py:8 ROLE map (accent2 -> accent2; no code equivalent)
- design/tools/build.py:1025 PILL_H 48, PILL_R 24, PILL_TEXT 16, PILL_INSET 16
- crates/ui/src/pill.rs:41-91 LIFT 4, PRESS 2, WIGGLE 16/768, SHAKE_DELAY 192, MODE_MS 160, RING 2, RING_GAP 2, FOCUS_SPRING, RESERVED_*, TEXT 16
- crates/ui/src/pill.rs:99-105 PillMotion; 335-420 animated_search_pill
- crates/ui/src/lib.rs:26,30 SHADOW 4, RADIUS_PILL 24
- crates/theme/src/lib.rs:170-175 role accessors (no accent2)
- crates/app/src/popup.rs:38 muted()
- crates/app/src/ui.rs:4746-4790 search pill call site; ui.rs:1098 cx.reduce_motion()

</details>


## 3 · Results

### (E) Results overflow: reason and tag drop order, query start-clip with visible caret, anchored scrolling card with top fade and thumb, rows clipped to the inner rounded rect

**Component:** crates/app/src/ui.rs (row, setting_row, results card #results / #result-rows); crates/ui/src/pill.rs (pill_label, pill body); crates/ui/src/lib.rs (card, tag, tokens)

[Certain] The design (build.py) already shows reason-drop, tag-drop, the query start-clip, the top fade, the scroll thumb and the inner-radius clip. The shipped Rust code has none of these. This spec describes the changes needed to bring the code in line with the design.

#### Card (shipped, keep)
- Built with tang_ui::card: radius RADIUS_CARD 20, border BORDER 2 in text, fill surface at CARD_ALPHA 0xf4, hard shadow 4/4 in accent.
- Margins: mx_3 (12) at the sides, mb_1 (4) above the pill.
- Anchoring: #results is flex_1 + min_h_0 + justify_end.
  - A short list hugs the pill.
  - A long list grows the card up to avail = vh - top - bottom - SEARCH_MB 16 - SEARCH_H 48 - SEARCH_MT 8. The card then stops growing and #result-rows scrolls inside it.
  - The card itself never moves.
- Order: best hit is last, so it sits next to the pill. scroll_to_bottom() runs again whenever (query, avail) changes.

#### Row (shipped metrics)
- Row: ROW_H 48, flex_none, px_3 (12), gap_3 (12), icon 32.
- Name: rem(16), Righteous H4, in text.
- Reason and Parent ›: rem(12), P, in text_dim.
- Tag: tang_ui::tag, rem(10) Details in accent, 1 dp border, radius 12.

#### Drop order (new)
When a row is too narrow, content drops in this order before any cut is made:
1. **Reason** (app rows). It drops whole when its width plus the 12 dp gap does not fit in the room left after the name. It is never ellipsized.
2. **Tags** (GrapheneOS, work, paused). Each drops whole when it does not fit. The rightmost tag drops first. A tag is never clipped. The design rule is "the tag drops before anything is cut" (build.py result_row).
3. **Parent ›** breadcrumb (setting rows). It drops whole after the tags.
4. **Name.** Only once nothing else is left is the name cut. It ends in an ellipsis and never wraps (min_w_0, overflow_hidden, whitespace_nowrap). Matched-letter highlights still apply to the visible part.

Room for the name and its companions = row width - 12 left pad - 32 icon - 12 gap - 16 right clearance. Keep at least 16 dp clear of the card's right edge so nothing reaches the rounded corner (build.py: room = x + w - 16 - rx).

Implementation:
- The name div needs min_w_0 + overflow_hidden + whitespace_nowrap + text_ellipsis. Today the app row's name div has none of these; setting_row has the first three.
- Companions are flex_none.
- Measure the companion widths with window.text_system (the same approach as pill text_width) and omit any that do not fit, rather than letting flex shrink them.
- An offline row keeps its 18 dp wifi-off glyph pinned 30 dp from the right. Count its width in the right clearance.

#### Query clip (pill)
- pill_label renders per-character divs plus the caret inside div().flex_1().pl(8).overflow_hidden(). This is left-anchored, so a long query is cut at its END and the caret disappears off the right edge. [Certain] (pill.rs ~252 and ~367)
- Change: when text_width(query) + 1 + caret (2) is wider than the clip, translate the text row left by (content width - clip width). The start of the query then clips and the caret sits at the clip's right edge.
- The design draws the same thing: x = min(0, avail - est) (build.py search_v2).
- No fade on the clipped start edge: the design draws none.
- Caret noodle and character pop animations are unchanged. The shift is applied every frame, with no extra animation.

#### Scroll affordances (new, only when content height > card height)
- **Top fade**: a stack of surface-coloured bands at the top of the clip area, over the rows, pointer-transparent. Copy the shipped menu bottom fade (ui.rs ~3238-3247) and invert its order: six 6 dp bands at alpha e8, c0, 90, 60, 30, 10, top to bottom.
- Show the fade only when the list is not scrolled to its top (scroll offset > 0). At the top of the list, hide it.
- **Scroll thumb**: 3 dp wide, text_dim at about 70 % opacity, radius 1.5.
  - Position: 8 dp in from the inner right edge, with its travel inset 18 dp top and bottom so it stays clear of the 18 dp inner corner curves.
  - Length: max(18, track * visible / total).
  - Reflects the scroll position.

#### Inner clip
- Rows clip to the card's inner rounded rect: radius 20 - 2 border = 18, inset 2 dp.
- The pressed row background (mx_1, radius 12, muted) and the thumb must never cross the corners.
- GPUI overflow_hidden clips to a rectangle, not the rounded shape. Either add a rounded content mask, or rely on the geometry: py_1 4 dp + mx_1 4 dp + radius 12 keep the pressed fill inside the 18 dp curve. Verify at the first and last row.

#### Motion
- Rows appear by rising 6 dp and fading in, with a 24 ms stagger (polish MOTION).
- Scrolling uses momentum. No motion added for drop or clip.
- With reduce_motion on: end states only.

#### Edge cases
- Zero hits: no card.
- avail < ROW_H: the card still shows one row and scrolls.
- Font scale 2×: rows stay 48 dp high, and the larger text simply drops companions sooner.
- RTL: the drop order mirrors.

**Decisions** (adopted proposals):

- Gap between the name and its companions: the design uses 8, the code uses gap_3 = 12. Proposed: keep 12 (code).
- Tag drop order among several tags (work, paused, GrapheneOS): proposed rightmost first.
- Should the parent breadcrumb drop before or after the tags? Proposed: after the tags (the parent explains where the setting lives).
- Top fade: use six 6 dp bands (shipped menu fade, 36 dp total) rather than four 5 dp bands (build.py, 20 dp)? Note 5 dp breaks the size rule. Proposed: six 6 dp bands.
- Scroll thumb: does it show always while scrollable, or only during scroll with a fade out after about 1 s? Proposed: always while the list overflows (that is what the design shows).
- Rounded content mask vs geometric containment for the inner 18 dp clip. Proposed: a rounded mask if GPUI supports it, otherwise the geometry with a test.
- Fade on the clipped query start? Proposed: none (the design has none).

**Review corrections** (win over the text above):

- **Parent › is a trailing companion that drops after the tags**: In build.py result_row the parent is drawn BEFORE the name (tx = x+56, then tx += parent width + 8), so it sits to the left of the name, not after it. Only the reason and the tag are measured against room. The spec's room formula and drop order assume a layout the design does not have. → Lay out setting rows as [icon][Parent ›][name][tag], as in the design. State how a leading parent drops: whole, after the tag and before the name is cut. Then compute the name's room as row width − 56 − parent width (if shown) − 8 − 16 − companions.
- **Reason drops whole when its width plus the 12 dp gap does not fit**: The design's rule is different: the reason shows only when room > 48. It is drawn as '· reason', the gap after the name is 8, and the 16 dp right clearance is already in room. The spec does not mention the '· ' prefix and does not cite the 48 threshold. → Measure the reason including its '· ' prefix. Either list the design's room > 48 threshold as an alternative in decisions_needed, or state that it is replaced by a measured fit.
- **Tag: rem(10), 1 dp border, radius 12 (tang_ui::tag)**: [Certain] The code uses RADIUS_ITEM with px_2. The design draws the tag 18 dp high with radius 9 and width chars*6+16. Radius 9 breaks the size rule (it is 8+1) and does not match the code. The spec does not flag this mismatch. → Cite tang_ui::tag (RADIUS_ITEM, px_2 = 8, rem(10)). Add a decision: fix the tag height at 18 dp with a pill radius, using RADIUS_ITEM, and treat the design's 9 as a draw approximation to update.
- **Thumb 3 dp wide, radius 1.5, at 8 dp from the inner right edge, travel inset 18 top and bottom, length max(18, track*visible/total)**: Radius 1.5 is not a valid size. The design's length uses (ch − 40), not a track inset 18+18 = 36. The spec gives no reduce-motion or animation rule for the thumb position. → Use full rounding (rounded_full) in place of 1.5. Define track = clip height − 36 and note the design's −40 as a drift. State that the thumb follows the offset directly, with no easing, so reduce motion needs nothing more.
- **Reverse the menu bands to e8, c0, 90, 60, 30, 10, top to bottom**: The design's fade is 0.95, 0.73, 0.51, 0.29 opacity in 5 dp bands. The spec also gives no appear/disappear motion for the fade toggle, and no reduce-motion rule for it. → Keep six 6 dp bands as the decision. State that the fade toggles instantly at offset 0 (no animation), so reduce motion is satisfied.
- **Translate the text by (content − clip), and character pop animations are unchanged**: The spec does not cover deleting characters (the shift must shrink back to 0) or a caret moved mid-query. It also does not say whether the shift is computed from the target text width or from the animating, popping glyph widths, which would make the text jitter. → Compute the shift from text_width(final query) + 1 + 2 caret: shift = max(0, content − clip), recomputed every render. It returns to 0 when the query fits again. Glyph pop scale must not change the layout width.

<details><summary>Sources</summary>

- design/tools/build.py:640-687 result_row / results_card (room = x+w-16-rx; tag drops whole; clip radii 18; fade bands; thumb w-4-8, 3 wide, top 18, min 18, dim 0.7)
- design/tools/build.py:690-698 search_v2 (query clip x = min(0, avail-est))
- design/tools/polish.py:209-212 DOCS Results; :276 CAPTIONS; :286 STATE_NOTES (Long: capped, scrolls with a top fade); :249 MOTION appear
- crates/app/src/ui.rs:30 ROW_H 48, :32-37 SEARCH_H/MB/MT, ICON 32
- crates/app/src/ui.rs:3906-3990 row (name div lacks min_w_0/overflow)
- crates/app/src/ui.rs:4027-4062 setting_row
- crates/app/src/ui.rs:~4549-4620 results card / result-rows
- crates/app/src/ui.rs:3238-3247 menu bottom fade bands
- crates/ui/src/lib.rs:24-34 tokens, :61-68 card, :136-145 tag
- crates/ui/src/pill.rs:147-252 pill_label, :355-368 pill body overflow_hidden

</details>

### (F) Match highlight colour readable on surface (WCAG AA 4.5:1) in light and dark

**Component:** crates/theme (Theme::highlight = palette.yellow); crates/palette (generate_report enforce); crates/app/src/ui.rs row / setting_row HighlightStyle

#### Role
- Matched letters use the highlight role: Theme::highlight(), which is palette.yellow converted to the output gamut.
- This applies in both the app row and the setting row: HighlightStyle { color: highlight }.
- The rest of the name is text. Results cards use surface (lighter_background) as their fill.

#### Enforcement (shipped) [Certain]
- crates/palette generate_report runs enforce!(text_bgs, TEXT_MIN; dark_foreground, accent, yellow) with text_bgs = [background, lighter_background].
- So yellow must reach 4.5 + AA_MARGIN 0.05 = 4.55:1 against both bg and surface, in both Light and Dark modes.
- The check runs on the rendered 8-bit sRGB. The 0.05 margin covers re-quantizing to Display-P3.
- How enforce() works:
  - It changes only OKLCH L, in 0.002 steps, up to 500 steps.
  - It tries the mode's direction first: lighter in dark mode, darker in light mode. If that fails, it tries the other direction.
  - Hue stays fixed at 95 (yellow). Chroma is clamped to the gamut edge at the new L.
  - Each move is recorded as an Adjustment and printed by tang-palette (bin tang-palette.rs ~71) and in the app's theme log line (ui.rs ~872: 'highlight=… (N contrast fixes)').

#### Fallback (shipped)
- If no L passes (only possible with extreme backgrounds), yellow becomes L = 1.0 with C = 0 in dark mode, or L = 0 in light mode: pure white or pure black.
- That always passes on the opposite end, but the letters lose their yellow tint.
- [Likely] In light mode a passing yellow is pushed to about L 0.55 or lower and reads as olive or ochre (see palettes/tests.rs ~328 note). That is accepted.

#### Gaps the implementer must cover
1. [Certain] The contrast check uses opaque surface, but the card is surface at CARD_ALPHA 0xf4 (about 96 %) over the wallpaper. The real backdrop can differ slightly. [Likely] The 0.05 margin absorbs a 4 % blend for most wallpapers, but that is not guaranteed. Proposed fix in decisions_needed.
2. A pressed row puts the letters on muted (popup.rs tint). muted is exempt from the checks, so contrast there is unchecked.
3. A paused app row sets opacity 0.5. That halves the effective contrast, so the highlight is decorative there.
4. Colour alone signals the match (WCAG 1.4.1 recommends a second cue). The text and highlight are the same weight.

#### States
- Default: highlight on surface.
- Pressed: highlight on muted (unchecked).
- Paused: 50 % opacity.
- Theme change: the highlight recolours with the wallpaper (it is derived from Monet). No motion.

#### Test to add
A palette test that, for every fixture wallpaper in both modes, asserts contrast(yellow, lighter_background) >= 4.5 after compositing surface at 0xf4 over both black and white.

**Decisions** (adopted proposals):

- Translucent card: either make the results card opaque surface (CARD_ALPHA 0xff), or raise AA_MARGIN for yellow to about 0.25. Proposed: an opaque card for results; keep 0xf4 elsewhere.
- Pressed rows: add muted to yellow's background set, or switch the pressed letters to text. Proposed: draw the matched letters in text while pressed (keeps the pressed tint exempt).
- Second, non-colour cue for matched letters: proposed a 1 dp underline in highlight, or no change. Proposed: underline only when the palette fell back to achromatic (no hue left).
- Paused rows: keep opacity 0.5 (highlight is decorative there) or exempt the name. Proposed: keep 0.5; it is a disabled state.

**Review corrections** (win over the text above):

- **Fallback is L = 1.0, C = 0 in dark mode or L = 0 in light mode**: [Guessing] This was not verified at lines ~481-495 (enforce). The spec states it as [Certain] context without a line cite. → Cite the exact lines of the extreme fallback in crates/palette/src/lib.rs enforce(), or move the claim to [Likely].
- **Assert contrast ≥ 4.5 after compositing surface at 0xf4 over black and white**: The background being tested is the wallpaper, not black and white. 4.5 also ignores the shipped AA_MARGIN target of 4.55. → Composite over black, white and each fixture wallpaper's average colour, and assert ≥ 4.5 + AA_MARGIN.

<details><summary>Sources</summary>

- crates/theme/src/lib.rs:170-175 (surface = lighter_background, highlight = palette.yellow)
- crates/palette/src/lib.rs:12-22 contrast rules doc; :209-211 TEXT_MIN 4.5 / GRAPHIC_MIN 3.0
- crates/palette/src/lib.rs:~430-440 enforce! text_bgs [background, lighter_background] for dark_foreground, accent, yellow
- crates/palette/src/lib.rs:~470-495 min_ratio, AA_MARGIN 0.05, enforce() L-only search and extreme fallback
- crates/theme/src/color.rs:229-260 WCAG 2.1 contrast
- crates/palette/src/bin/tang-palette.rs:71 adjustment report
- crates/app/src/ui.rs:3911-3915, 4032-4036 HighlightStyle color = t.highlight(); :872-887 theme log
- crates/ui/src/lib.rs:34 CARD_ALPHA 0xf4, :61-68 card
- design/tools/polish.py:211 roles 'hl (matched letters)'

</details>


## 4 · Type

### G — Bundle Righteous + DM Mono (Shrikhand already bundled) and apply the 7-style type ramp in code

**Component:** tang_ui::text (new ramp API + font registration), crates/app/src/ui.rs launch(), crates/ui/src/pill.rs, crates/ui/src/lib.rs, crates/app/src/popup.rs

> **Status (Phase 3.7 close):** all three faces are bundled: `crates/app/assets/fonts/` holds Shrikhand-Regular, Righteous-Regular and DMMono-Regular plus one OFL licence each, registered by `launch()` (and the preview) with `add_fonts`. The "What exists today" notes below describe the state before that work. Decisions taken at close:
> - **DM Mono weight: Regular (400) only.** That is the face that is bundled and that `Type::weight()` returns; Medium (500, per build.py) is not shipped. Revisit only if device renders read too light next to the mocks.
> - **Label +20% tracking: not drawn.** The gpui-mobile fork (5fd54f4) has no letter spacing in `TextStyle`; emulating it with one box per glyph would break wrapping, ellipsis and `measure()`. Label is caps at 9 dp until the fork gains letter spacing.
> - **Window default face is DM Mono** (set on the root element in `LauncherView::render`), so unstyled text is P family. Glyph-text (back arrows, badge arrow, folder and letter-face monograms, scrub bubble) pins `tang_ui::GLYPH_FAMILY` ("Roboto") to keep its metrics.
> - **No raw `font_family`/`text_size` left in crates/app** except glyph-text and the wordmark; off-ramp sizes snapped: 11 -> Details 10, 13/14 -> P 12, 15/17 -> H4 16, 20/28 -> H2 24.

#### What exists today
- [Certain] Only Shrikhand is bundled: `crates/app/assets/fonts/Shrikhand-Regular.ttf`, `include_bytes!` at crates/app/src/ui.rs:107, registered in `launch()` with `cx.text_system().add_fonts(vec![Cow::Borrowed(SHRIKHAND)])` (ui.rs:110). It is used only by the wordmark (`.font_family("Shrikhand")`, ui.rs:4363).
- [Certain] gpui-mobile on Android (`~/.cargo/git/checkouts/gpui-mobile-*/5fd54f4/src/android/platform.rs:278-320`) builds `CosmicTextSystem::new("Roboto")` and explicitly loads a fixed list of `/system/fonts/*` files (Roboto, RobotoMono, Noto Sans/CJK/Arabic/..., emoji flags). So every UI text today renders in Roboto; there is no asset-dir font scan. Bundled faces must go through `add_fonts` with in-memory bytes, exactly like Shrikhand.
- [Certain] Sizes already in rems via `tang_ui::rem(n)` (crates/ui/src/text.rs:37); `rem_size()` = 16 dp x font scale.

#### Files to add
`crates/app/assets/fonts/` (or move all three to `crates/ui/assets/fonts/` so tang-ui owns them; see decisions):
- `Righteous-Regular.ttf` (OFL, single weight)
- `DMMono-Medium.ttf` (OFL). Design uses DM Mono **Medium** (design/tools/build.py:12 `BODY = {fontFamily: DM Mono, fontStyle: Medium}`)
- keep `Shrikhand-Regular.ttf`
- `OFL.txt` per family next to them (licence requires shipping it).

#### Registration
Replace the single SHRIKHAND static with a `tang_ui::text::FONTS: [&[u8]; 3]` and a `pub fn register_fonts(cx: &mut App)` that calls `cx.text_system().add_fonts(FONTS.iter().map(|b| Cow::Borrowed(*b)).collect())`, logging (not panicking) on error so the app falls back to Roboto. Call it first thing in `launch()` (ui.rs:109) and in the desktop `preview` crate so screenshots match. Family names to pass to `.font_family()` are the fonts' internal family names: `"Shrikhand"`, `"Righteous"`, `"DM Mono"`; DM Mono Medium must be selected with `.font_weight(FontWeight::MEDIUM)` (500).

#### Ramp API (tang_ui::text)
```
pub enum Type { H1, H2, H3, H4, P, Details, Label }
impl Type { pub fn size(self)->f32 /*34,24,18,16,12,10,9*/; pub fn family(self)->&'static str; pub fn weight(self)->FontWeight }
pub trait TypeExt: Styled { fn ty(self, t: Type) -> Self } // sets font_family, font_weight, text_size(rem(size)), and for Label letter-spacing
```
Source of values: design/tools/lib.py:104-105 TYPE (H1 DISP 34, H2/H3/H4 SUBF 24/18/16, P/Details/Label BODY 12/10/9, Label tracking 20%). Label = uppercase the string in code (`to_uppercase()`) + letter spacing 0.2 em = rem(9)*0.2 (1.8 dp at scale 1). Also set the window default text style family to DM Mono Medium so any unstyled text is P-family, not Roboto.

#### Mapping of existing texts to ramp styles
- Pill/search text: `pill::TEXT = 16` (crates/ui/src/pill.rs:91, used at :360) -> **H4 Righteous 16**? No: input text is body copy -> see decisions; proposed **P is too small for input**, so keep 16 and use H4 Righteous.
- Result name rows (ui.rs:3969, 4058 rem 16) -> **H4** Righteous 16.
- Result reasons / keyword / parent label (ui.rs:3981, 4060 rem 12) -> **P** DM Mono 12, `text_dim`.
- Grid app labels `LABEL_TEXT = 12` (ui.rs:84, via `tang_ui::label_text`) -> **P** DM Mono 12 (ROADMAP 3.7 line 'App labels ... P (12)').
- Section headers in accent (ui.rs:1580 widget package, 2455 settings `header`, 3131 drawer letter header, bold) -> **Label** DM Mono 9 caps +20% (`accent`); drop the explicit BOLD at 3131.
- Popup / page titles rem 20 (ui.rs:1630 'Widgets', 2598 'Home settings') -> **H2 Righteous 24** (20 is not on the ramp).
- Dialog titles rem 18 (ui.rs:1934, 2811) -> **H3** Righteous 18; their bodies rem 12 (1935, 2812) -> **P**.
- Empty-state / hint lines rem 12 (1608, 2563, 3220) -> **P** `text_dim`; rem 10 hints/metadata (1595 'w x h dp', 2029, 2772, 2776, 3318, 4143 notification text) -> **Details** DM Mono 10.
- Popup rows (ui.rs:4128 rem 10 container, 4141 rem 12 notification title, 4230 rem 12) -> rows **P**, notification body **Details**; popup tab/section headers -> **Label**.
- Toast/chip rem 12 (3420, 3533) -> **P**.
- tang_ui lib.rs:142 rem 10 -> **Details**.
- Glyph-text (back arrow rem 24 at 1624/2592, badge arrow ui.rs:1271 `badge*0.6`, scrub bubble 3310 rem 24, wordmark 4364) are icons/assets, not ramp styles: keep sizes, family irrelevant (arrows may lack glyphs in Righteous -> keep them on the fallback chain).

#### States / motion / edge cases
- No motion. Font change alters measured widths: pill text_width (pill.rs:256) and all `fits` logic must run after registration (they do: registration is in launch()).
- If `add_fonts` fails, text falls back to Roboto (family not found -> GPUI fallback); log once.
- DM Mono and Righteous are Latin-only: CJK/Arabic labels fall back to Noto via the system list; mixed-script lines are acceptable.
- Font scale 2.0: rem already scales; verify with PREVIEW_FONT_SCALE=2 and on device per ROADMAP 3.7 exit.

**Decisions** (adopted proposals):

- Where fonts live: propose crates/ui/assets/fonts (tang-ui owns registration via tang_ui::register_fonts) and move Shrikhand there.
- Pill input text style: propose H4 Righteous 16 (current size 16 unchanged); alternative P DM Mono 12 would shrink the input.
- Page titles at 20 dp (Widgets, Home settings) are off-ramp: propose H2 24.
- Drawer letter headers (ui.rs:3131, 16 dp tall, bold 10): propose Label 9 caps +20% accent with no bold.
- DM Mono weight: propose Medium (500) only, per build.py; do not bundle Regular unless a lighter Details is wanted.
- Does GPUI on this fork support letter_spacing in TextStyle? If not, propose Label without tracking until supported, uppercase only.

**Review corrections** (win over the text above):

- **TypeExt::ty sets letter-spacing for Label (0.2 em)**: [Likely] The vendored gpui-mobile checkout has no letter_spacing anywhere (grep of 5fd54f4/src returns nothing), so the API as written can't be built. The draft also states it as fact while listing it as an open question in decisions_needed. → In the spec, define Label as uppercase plus no tracking for now. Keep +20% tracking only as a follow-up that depends on the GPUI fork adding letter spacing (or on drawing each glyph with its own spacing). Drop 'letter-spacing' from the ty() contract.
- **Pill text mapping: 'H4 Righteous 16? No: input text is body copy -> see decisions; proposed P is too small...'**: The mapping line argues with itself and never commits. An implementer can't tell what to build. → Replace it with one line: 'Pill input and hint text -> H4 Righteous 16 (pill::TEXT=16 unchanged; ROADMAP line 73 says text 16)', and keep the alternative only in decisions_needed.
- **Make pill.rs text_width call measure; set window default text style to DM Mono**: [Certain] pill.rs:256-264 measures with window.text_style(), the window default. If the default becomes DM Mono and the pill text is drawn in Righteous H4, the measured width (used for the caret and fits logic) won't match what is drawn. → Have text_width call measure(window, text, Type::H4), or whatever Type the pill text uses, instead of window.text_style(). Also say that every measure() call must pass the same Type that renders the text.
- **Set the window default text style family to DM Mono Medium so unstyled text is P**: The draft also says glyph-text (back arrow, badge arrow, scrub bubble) should stay on the fallback chain. With a DM Mono default, those glyphs get DM Mono or a per-glyph fallback, which can change their metrics and centring inside the fixed 48 dp targets. The draft doesn't cover this. → Add an edge case: glyph-text elements set .font_family("Roboto") explicitly (or the system fallback). Check the back arrow, badge arrow and scrub bubble at font scale 1 and 2 in the preview.
- **Drawer letter header (ui.rs:3131) is '16 dp tall, bold 10' and becomes Label 9**: Label 9 with caps sits inside a fixed 16 dp row. At font scale 2 the text is 18 dp tall and clips, unless the row scales with rem the way the grid label row does. → Specify that the header row height becomes max(16 dp, line height of rem(9)), or that the row is sized in rems. Add this to the edge cases and to the font-scale-2 check.

<details><summary>Sources</summary>

- crates/app/src/ui.rs:107-111 (Shrikhand include_bytes + add_fonts)
- crates/app/src/ui.rs:4363 (.font_family("Shrikhand"))
- ~/.cargo/git/checkouts/gpui-mobile-779348393defa194/5fd54f4/src/android/platform.rs:278-320 (CosmicTextSystem::new("Roboto"), explicit /system/fonts list)
- crates/ui/src/text.rs:1-50 (rem, rem_size, label_text)
- crates/ui/src/pill.rs:91,360 (TEXT=16)
- crates/app/src/ui.rs:84 (LABEL_TEXT=12)
- design/tools/lib.py:104-105 (TYPE ramp)
- design/tools/build.py:10-12 (Shrikhand Regular, Righteous Regular, DM Mono Medium)
- ROADMAP.md Phase 3.7 (lines ~80, 88 bundle fonts / type ramp)
- crates/app/src/ui.rs text_size call sites listed in mapping (1580,1595,1608,1630,1934,2029,2455,2598,2811,3131,3220,3420,3533,3969,3981,4058,4060,4128,4141,4143,4230)

</details>

### H — Grid and popup-shortcut labels fitted by measured width (full -> first word -> none, never an ellipsis)

**Component:** tang_ui::text (new measure fn, reuse pill.rs text_width logic), launcher_core::layout::grid_label (unchanged), crates/app/src/ui.rs (home/drawer/folder tile fits closures, popup shortcut rows), crates/android-bridge RawShortcut

#### Today
- [Certain] `launcher_core::layout::grid_label(name, cell_w, fits)` (crates/core/src/layout.rs:461): `cell_w < 40` -> None; `fits(name)` -> Full; else first whitespace word if different and fits -> FirstWord; else None. Keep as is (pure, tested).
- [Certain] Both call sites estimate width: `let fits = |s| s.chars().count() as f32 * 0.6 * LABEL_TEXT * tang_ui::font_scale() <= cell_w;` at crates/app/src/ui.rs:1110 (app tiles) and :1216 (shortcut tiles).
- [Certain] Popup shortcut rows: `max_chars = ((width - 2*popup::PAD - 24 - popup::SHORTCUT_ICON - 12) / 7.5) as usize` (ui.rs:4135) then `s.display_label(max_chars)` (ui.rs:4163, android-bridge raw.rs:83: long label if its char count <= max_chars else short label).
- [Certain] Measurement precedent: `pill.rs:256 text_width` shapes with `window.text_system().shape_line(text, size, &[run], None)` and reads `line.width`.

#### New helper (tang_ui::text)
```
pub fn measure(window: &Window, text: &str, ty: Type) -> f32
```
Build a `TextRun` from the ramp style (family/weight of `ty`, from item G; before G lands, from `window.text_style()`), size = `rem(ty.size()).to_pixels(window.rem_size())` (so font scale is included automatically; do NOT multiply by font_scale again), `shape_line(..).width`. Empty -> 0. Make pill.rs text_width call it.

#### Grid labels (home, drawer, folder card)
Replace both closures with `let fits = |s: &str| tang_ui::measure(window, s, Type::P) + 1.0 <= cell_w;` (the +1 covers the 1 dp shadow offset of `label_text`, crates/ui/src/text.rs:45-51). `cell_w` is the tile cell width already passed in. The render fns need `window: &mut Window`; they are inside render paths so it is available - thread it through. Never add `text_ellipsis`; keep `whitespace_nowrap`.
- Edge cases: single-word names that do not fit -> None (grid_label already returns None since first word == name). Leading whitespace: `split_whitespace` handles it. CJK names without spaces -> Full or None. Cells < 40 dp -> None regardless. Label row height stays as today (scales with font size).
- Cache: shaping every frame for ~30-60 tiles is cheap in GPUI (line layout cache keyed by text+run) [Likely]; no extra cache needed initially.

#### Popup shortcut labels
Replace `max_chars`/`display_label(max_chars)` with measured choice: `avail = width - 2*popup::PAD - 24 - popup::SHORTCUT_ICON - 12` (same arithmetic as ui.rs:4135, all dp). Pick `long_label` if non-empty and `measure(long, Type::P) <= avail`, else `label`. Add `RawShortcut::pick_label(&self, fits: impl Fn(&str)->bool) -> &str` in raw.rs and delete `display_label` (update its tests). If the short label also overflows, popup rows MAY ellipsize (ROADMAP 3.7: 'Popup rows and titles may ellipsize'): apply `overflow_hidden().text_ellipsis()` on the row text only, never on grid labels.

#### Motion / states
No motion. Re-evaluated every render, so font-scale changes (resume) and workspace/grid resize update labels immediately. Reduce motion irrelevant.

#### Verification
Unit test grid_label with a fake measuring closure (exists). Desktop preview at PREVIEW_FONT_SCALE 1 and 2: no clipped grid label (ROADMAP 3.7 exit).

**Decisions** (adopted proposals):

- Shadow allowance in fits: propose +1 dp (the shadow's x offset); alternative 0.
- Should grid labels require a small side inset inside the cell? Propose 0 dp (matches current estimate which compares to full cell_w); alternative 2 dp each side.
- Popup short-label overflow: propose single-line ellipsis (allowed by ROADMAP) rather than wrap.
- Whether to keep the long/short choice in android-bridge (pick_label with closure, proposed) or move it to app code.

**Review corrections** (win over the text above):

- **Make pill.rs text_width call measure; set window default text style to DM Mono**: [Certain] pill.rs:256-264 measures with window.text_style(), the window default. If the default becomes DM Mono and the pill text is drawn in Righteous H4, the measured width (used for the caret and fits logic) won't match what is drawn. → Have text_width call measure(window, text, Type::H4), or whatever Type the pill text uses, instead of window.text_style(). Also say that every measure() call must pass the same Type that renders the text.
- **fits uses measure(window, s, Type::P) against label_text**: [Certain] tang_ui::label_text (text.rs:40-51) sets only text_size(rem(size)) and no family or weight, so it renders in the inherited font (Roboto today). Measuring as DM Mono P would then disagree with what is drawn. → Require label_text to apply .ty(Type::P) (family DM Mono, weight 500) in the same change, or make H depend on G landing first. Until then, measure with the inherited text style rather than Type::P.

<details><summary>Sources</summary>

- crates/core/src/layout.rs:458-473 (grid_label rule, 40 dp cutoff)
- crates/app/src/ui.rs:1109-1112, 1215-1217 (0.6 em estimate closures)
- crates/app/src/ui.rs:84 (LABEL_TEXT = 12)
- crates/app/src/ui.rs:4135, 4163 (max_chars / 7.5 and display_label)
- crates/android-bridge/src/raw.rs:83-89 (display_label)
- crates/ui/src/pill.rs:256-265 (text_width via shape_line)
- crates/ui/src/text.rs:40-51 (label_text, 1 dp shadow)
- ROADMAP.md Phase 3.7 overflow line ~93 (grid never ellipsis; popup may ellipsize; replace display_label with measured width)
- design/tools/lib.py:104-105 (P = DM Mono 12)

</details>


## 5 · Launch, targets, accessibility, menu item

### I. App launch animation from the icon's bounds

**Component:** crates/android-bridge/src/actions.rs launch + android/java/dev/physics515/launcher/LauncherBridge.java launch; bounds computed in crates/app/src/ui.rs (launch path ~3745); press motion tang_ui::animated_icon_ex (crates/ui/src/icon.rs)

**Today [Certain]:** `ui.rs:3746-3747` sends the *row* as bounds: `[0, top, width*scale, top+ROW_H*scale]` centred on the tap y, for every launch path (results, home, dock, drawer). `LauncherBridge.launch` (java:689-699) calls `la.startMainActivity(component, user, new Rect(l,t,r,b), null)`: the Rect only becomes `Intent.sourceBounds`; the options Bundle is `null`, so no launch animation is requested and the system default plays.

**Change**
1. Bounds = the icon square, not the row. Source of the rect: the icon element's own laid-out bounds (record them in paint/prepaint keyed by app id, the same id `animated_icon_ex` uses), at the **pressed position**: origin + (LAUNCH, LAUNCH) = +2 dp x / +2 dp y (`icon.rs:40-42`, `LAUNCH = SHADOW = 2`), size = the tile's icon size (32 dp in results rows per ROADMAP 3.7 condensed results; home/dock/drawer size per the icon's Size variant). This is where the icon sits once the launch press lands on its shadow, so the window grows out of the sticker, not out of its shadow. Convert dp to physical px with the window scale, rounded to int (left/top floor, right/bottom ceil).
2. Options: `ActivityOptions.makeClipRevealAnimation(rootView, x, y, w, h)` (API 23+) with x,y relative to the launcher's root view (LauncherActivity content view; window is full-screen edge-to-edge, so screen px == view px; if not, subtract `getLocationOnScreen`). Pass `.toBundle()` as the 4th arg of `startMainActivity`. Clip-reveal over scale-up because scale-up draws a scaled thumbnail of the app's starting window that looks blurry from a 32 dp source; clip-reveal starts from the exact rectangle and reads as 'the sticker opens'.
3. Keep `sourceBounds` (same Rect) so apps that read it (e.g. splash positioning) get the icon square.
4. Timing: call `actions::launch` on finger-up immediately (t = 0), at the same instant `icon_moments.launch = Instant::now()` is set (ui.rs:3751). Do **not** wait for the press to settle: the LAUNCH_SPRING (300, 16, 1) is underdamped (zeta ~ 0.46) and takes ~400 ms to settle, which would add visible latency. Because the bounds are the pressed position (computed, not measured mid-animation), the reveal origin is already correct.
5. Reduce motion (`App::reduce_motion`, Android animator scale 0): pass `null` options (system respects scale 0 anyway); the icon renders end state only.
6. Fallbacks: no icon rect available (e.g. launch from a shortcut row or T9 enter with no visible tile) -> use the result row's icon square if the row is visible, else the row rect as today, else `null` options. Off-screen rect (partially clipped by scroll) -> intersect with the visible viewport; if empty use `null`.
7. Paused / quiet profile path (ui.rs:3739) never launches, so no options.

**JNI:** signature unchanged (`(JLjava/lang/String;Ljava/lang/String;IIII)Z`); only the meaning of the four ints changes (icon square in px) and Java builds the Bundle.

**Decisions** (adopted proposals):

- ClipReveal vs ScaleUp: proposed makeClipRevealAnimation; ScaleUp acceptable if device testing shows clip-reveal ignored on Android 16 for non-system launchers [Guessing: third-party launchers cannot use remote launch animations, so either option is the best available].
- Launch at finger-up (proposed) vs after the press settles (task wording); settling costs ~400 ms.
- Whether bounds include the 2 dp shadow offset (proposed: pressed position, shadow excluded).

**Device result 2026-11-25 (supersedes the ClipReveal choice in step 2):** the exit-3.7 recording (exit37/launch.mp4) shows the default Android 16 open (window grows from mid-screen with a scrim), not a reveal from the clock icon, although `launchOptions` built a clip-reveal Bundle and passed it as the 4th arg of `LauncherApps.startMainActivity` (one path for every profile; LauncherAppsService forwards `opts` to the activity start as the caller). Changed to `makeScaleUpAnimation(root, x, y, w, h)` with x,y relative to the root view (`getLocationOnScreen` subtracted), same bounds. [Likely] If scale-up is also ignored, the cause is the platform: on Android 13+ shell transitions the home-to-app open is owned by the system launch animation, and the only full-control path is `RemoteAnimationAdapter` / `RemoteTransition`, which needs `CONTROL_REMOTE_APP_TRANSITION_ANIMATIONS` (signature permission, Launcher3/Quickstep only). In that case keep scale-up (harmless, honoured on older or OEM builds), keep `sourceBounds`, and close this item as a platform limit; no further work.

**Device result 2 and decision 2026-11-25 (closes item I as a platform limit):** exit37b/anim_strip.png (scale-up build) still shows the stock Android 16 open: a scrimmed window rect appears mid-screen at about 75% size and grows to full screen, with the splash icon centred; nothing starts at the clock sticker (row 2, col 2).

- [Certain] The bounds are right for the API. `launchOptions` passes `src - root.getLocationOnScreen()`, and `ActivityOptions.makeScaleUpAnimation(View source, ...)` adds the source view's screen location back, so the start rect is `src` in screen px. The root is full-screen edge to edge, so the offset is (0, 0) anyway. A wrong offset would move the start rect; it would not produce a centred 75% rect.
- [Certain] The Bundle is built and passed as the 4th arg of `LauncherApps.startMainActivity` whenever animators are on and the rect is non-empty. This commit adds `Log.d("launcher", "launch anim scale-up src=... root@x,y opts=Bundle[...]")` (or `opts=null (system default)`) so the next run can show it in logcat.
- [Likely] AOSP `LauncherAppsService.startActivityAsUser` (frameworks/base/services/core/java/com/android/server/pm/LauncherAppsService.java) forwards `opts` to `ActivityTaskManagerInternal.startActivityAsUser`, so the options reach `ActivityStarter` and `ActivityRecord.applyOptionsAnimation` (services/core/java/com/android/server/wm/ActivityRecord.java). That method turns ANIM_SCALE_UP / ANIM_CLIP_REVEAL into a `TransitionInfo.AnimationOptions` override on the collecting transition.
- [Likely] The animation itself is picked in WM Shell, not by the caller. When a home activity is closing, the open is a home-to-app transition. On Pixel builds that transition is owned by the launcher remote transition (Quickstep registers it through `RemoteTransition` / `registerRemoteTransition`, frameworks/base/libs/WindowManager/Shell/src/com/android/wm/shell/transition/Transitions.java + RemoteTransitionHandler.java). If no remote handles it, `DefaultTransitionHandler` (same package) runs; it reads the override options only for some change/transition combinations. The strip matches the stock default open, not `createScaleUpAnimationLocked`.
- [Likely] Full control of the open needs a `RemoteTransition` / `RemoteAnimationAdapter`. Registering one needs `android.permission.CONTROL_REMOTE_APP_TRANSITION_ANIMATIONS`, a signature|privileged permission (frameworks/base/core/res/AndroidManifest.xml). Being the default home role holder does not grant it. Tang cannot hold it on a stock Pixel.
- [Guessing] Exactly which Android 16 `DefaultTransitionHandler` branch drops ANIM_SCALE_UP for this transition is not proven here. No WM Shell sources are on this machine. `adb shell dumpsys activity transitions` / `wm logging enable-text WM_DEBUG_WINDOW_TRANSITIONS` on the next run would show whether the override options arrived.

**Decision:** keep `makeScaleUpAnimation` (closest option, and it is honoured on older or OEM builds that run the legacy app-transition path), keep `sourceBounds`, keep the debug log, and close item I as a platform limit. Re-open only if a non-privileged API for home-to-app transitions appears.

**Review corrections** (win over the text above):

- **Launch press = LAUNCH 2 dp (icon.rs:40-42)**: The code (icon.rs: LAUNCH = SHADOW = 2) contradicts the icon.rs header table ('deeper 4 dp press') and ROADMAP:75 ('launch presses 4 dp'). The spec silently picks 2 dp. → Say that the 2 dp code constant wins and that the header table and the roadmap line are stale. Add a decisions_needed entry to confirm 2 dp vs 4 dp, because the pressed-position offset for the reveal rect depends on it.
- **home/dock/drawer size per the icon's Size variant**: No dp values are given for home, dock and drawer icons, so the reveal rect cannot be computed without asking. → Record the rect from the laid-out icon element bounds (prepaint) for every surface and drop the computed size. Or list the exact dp size per surface with its source constant.

<details><summary>Sources</summary>

- crates/app/src/ui.rs:3746-3751 (row bounds, launch moment)
- android/java/dev/physics515/launcher/LauncherBridge.java:689-699 (startMainActivity with null options)
- crates/android-bridge/src/actions.rs:88-115
- crates/ui/src/icon.rs:8-11,40-50 (LAUNCH=SHADOW=2 dp, LAUNCH_SPRING 300/16/1)
- ROADMAP.md:77 (32 dp result icons), :84 (icon motion)

</details>

### J. 48 dp touch targets (keyboard toggle, round action buttons)

**Component:** crates/app/src/ui.rs kb-toggle (~4764) inside tang_ui::animated_search_pill; crates/app/src/popup.rs BUTTON / round button (to move into tang-ui per ROADMAP 3.7)

**Keyboard toggle [Certain on current code]:** `.id("kb-toggle")`, `.px_3()` (12 dp each side), `.h(px(SEARCH_H))` (pill body 48 dp), glyph or the word "T9" centred. Hit height already 48 dp. Hit width = 12 + content + 12; the keyboard glyph is drawn at GLYPH 18 dp (popup.rs:23) so width = 42 dp (< 48). Spec:
- Visual: glyph 18 dp (Glyph::Keyboard) or label "T9" at P? no: keep current label style; visual right edge ends 20 dp from the pill's right edge (ROADMAP 3.7 line 74).
- Hit: min 48 x 48 dp: `min_w(px(48.))`, content centred, `h(48)`. Keep the visual position: grow the hit box leftwards (justify_end + padding-right so the glyph's right edge stays 20 dp in), i.e. hit box right edge = pill right edge - 20 + (48 - glyph)/2 is NOT used; simpler: hit box 48 wide whose centre is the glyph centre, which puts the glyph right edge at 20 dp when hit right edge is 20 - 15 = 5 dp... use the exact rule: hit box width 48, right padding so glyph right = 20 dp from pill edge. The hit box may extend into the pill padding but not beyond the pill body.
- "T9" word mode: text is wider than 18; hit width = max(48, 12 + text + 12).

**Round action buttons [Certain]:** `BUTTON = 36` (popup.rs:22), `.size(36).rounded(36)`, glyph 18 dp. Spec:
- Visual: 36 dp circle (keep), 18 dp glyph, fill/border unchanged.
- Hit: 48 x 48 dp, concentric (6 dp invisible slop each side). Implement as a 48 dp transparent wrapper with the id/handlers, the 36 dp circle centred inside; pressed state draws on the 36 dp circle only.
- Spacing: adjacent hit boxes must not overlap: centre-to-centre >= 48 dp. With current GAP 10 between 36 dp circles, centres are 46 dp apart -> change gap to 12 (36+12 = 48). [Certain on arithmetic]
- Height budget: popup height formula (popup.rs:35) uses `PAD/2 + BUTTON + PAD` = 4+36+8; the 48 dp hit box overhangs 6 dp top and bottom into that padding (4 dp above is less than 6, so 2 dp of slop overlaps the divider area; that is fine since the divider is non-interactive) and 6 dp into the 8 dp bottom pad + 2 dp border (stays inside the card). No layout change needed.
- Rows: 40 dp visual / 48 dp hit (already done, ROADMAP:78).

All sizes obey the size rule (12, 18, 36, 48).

**Decisions** (adopted proposals):

- Action button gap 10 -> 12 dp so 48 dp hit boxes do not overlap (proposed).
- Keyboard toggle hit box: grow to 48 dp wide leftwards keeping the 20 dp right inset (proposed).

**Review corrections** (win over the text above):

- **With current GAP 10 between 36 dp circles, centres are 46 dp apart -> change gap to 12**: popup.rs:26 GAP is documented as 'Gap between the pressed row and the card', not the spacing between round action buttons. The proposed GAP change would move the card away from its anchor and leave the button spacing unchanged. → Leave GAP alone. Find the spacing the button row actually uses (its gap_* or margin call in popup.rs) and cite it. Then add or change a dedicated constant, e.g. BUTTON_GAP = 12, so centre-to-centre is at least 48 dp.
- **Keyboard toggle hit-box paragraph ('P? no: keep current label style ... is NOT used; simpler: ... 20 - 15 = 5 dp... use the exact rule')**: This is unedited working-out with contradictory statements, so an implementer cannot build from it. → Replace it with: hit box min_w 48 dp, h 48 dp (SEARCH_H), content centred; place the hit box so its right edge is 5 dp inside the pill body's right edge (20 - (48-18)/2). The 18 dp glyph's right edge then lands 20 dp in, per ROADMAP:74. In 'T9' mode use width max(48, 12 + text width + 12), keep the text's right edge 20 dp in, and keep the current label text style.
- **48 dp hit overhangs 6 dp into the 4 dp PAD/2 above the buttons; fine since the divider is non-interactive**: 2 dp of slop above the buttons lands on the 1 dp divider and the PAD margin under the last row. The spec does not say which element wins a tap in that overlap with the last row's 48 dp hit area (40 dp visual + 4 dp slop). → Set the rule: the round-button hit boxes are clipped to the button row (top edge at the divider), or the row hit areas stop at the divider. Pick one and say so explicitly.

<details><summary>Sources</summary>

- crates/app/src/ui.rs:4761-4775 (kb-toggle px_3, h SEARCH_H)
- crates/app/src/popup.rs:22-26,35,56-58 (BUTTON 36, GLYPH 18, PAD 8, GAP 10)
- ROADMAP.md:74 (key ends 20 dp from right edge, 48 dp tall hit), :78, :107 (no target < 48 dp)

</details>

### K. contentDescription / accessibility bridge

**Component:** new crates/app/src/a11y.rs (Rust node list) + android-bridge a11y.rs + new android/java/.../A11yProvider.java (AccessibilityNodeProvider on LauncherActivity's surface view)

**Announcement strings** (English source strings; localise later). `%s` = app label.
- Keyboard toggle: names the action, matching the visible mode key. Typing letters: "Switch to number keypad"; typing T9: "Switch to letter keyboard". Role Button.
- Search pill body: EditText-like node, text = query or hint ("Search apps" / "Filter apps" in drawer), state "focused" when keyboard up.
- Popup round buttons: "App info for %s", "Hide %s", "Uninstall %s", "Pause %s", "Uninstall updates for %s" (item L). Role Button.
- Popup rows: "Open %s"; shortcuts = shortcut long label (fall back to short label).
- Popup itself: pane title "%s options"; Escape/back action "Close menu".
- Tabs (popup / settings): "<tab name>, tab, N of M", selected state via `setSelected`.
- Toggles: label text + checked state via `setCheckable(true)/setChecked` (TalkBack says "on/off"); do not put "on" in the string.
- Notch-less items (icon-only tiles on home/dock/drawer): app label; work profile suffix ", work"; private ", private"; paused profile ", paused. Double-tap to turn on work apps". Folder: "Folder, %s, N apps".
- Page dots: one node for the strip, role "page indicator" via className `android.widget.SeekBar`-style RangeInfo is overkill: use text "Page X of N" plus page kind for special pages ("Feed", "Recordings"); scroll forward/backward actions switch page.
- Workspace chips: "<workspace name>, workspace" + selected state.
- Search pill states: Loading "Searching"; Error "Search failed. Retry" (button); Disabled: node enabled=false; Read-only: not editable.
- Letter tiles: same as app icon (label), never the letter.

**Bridge design**
1. Rust builds, once per frame after layout, a `Vec<A11yNode { id: u32 (stable hash of GPUI element id), parent: u32, rect_px: [i32;4], role: u8, text: String, flags: u16 (clickable, long_clickable, checkable, checked, selected, enabled, focused, editable, scrollable), actions: u16 }>` from the same element ids already used for hit testing ("kb-toggle", "search", popup button ids, icon ids). Only re-send when the list changes (hash compare), through one JNI call `LauncherBridge.a11yUpdate(byte[])` (flat little-endian encoding, strings UTF-8 length-prefixed).
2. Java: `A11yProvider extends AccessibilityNodeProvider` attached via `getAccessibilityNodeProvider()` override on the surface view. `createAccessibilityNodeInfo(HOST_VIEW_ID)` lists top-level children; per virtual id it sets bounds in screen (`setBoundsInScreen`), parent, className (Button / EditText / ImageView / ViewGroup), text or contentDescription, flags, actions. On update call `sendAccessibilityEvent(TYPE_WINDOW_CONTENT_CHANGED)` on the host (debounced to 1 per 100 ms).
3. `performAction(virtualId, action, args)` -> JNI `a11y_action(id, action)` queued to the GPUI thread, which dispatches the same handler as a click/long-press (ACTION_CLICK, ACTION_LONG_CLICK, ACTION_SCROLL_FORWARD/BACKWARD, ACTION_SET_TEXT for the pill, ACTION_DISMISS for the popup). Accessibility focus ring is drawn by the system from bounds; no GPUI drawing needed.
4. Only active when `AccessibilityManager.isEnabled()` (listener toggles Rust-side node building) to keep the per-frame cost zero otherwise.
5. Hover/explore-by-touch: `dispatchHoverEvent` on the host maps the point to the topmost node rect (Rust supplies z-order = list order).

**Decisions** (adopted proposals):

- All announcement strings above are proposals; no source defines copy [Certain that sources are silent].
- Page dots as one node with 'Page X of N' (proposed) vs one node per dot.
- Node encoding (flat byte[] proposed) vs per-node JNI calls.
- Whether to ship the bridge in 3.7 or defer; the 3.7 exit criterion requires it.

**Review corrections** (win over the text above):

- **Page dots: 'role "page indicator" via className android.widget.SeekBar-style RangeInfo is overkill: use text ...'**: The sentence is garbled: it names a role and className and then rejects them. The final className is never stated. → State it: one node, className android.view.View, contentDescription "Page X of N" (plus ", Feed" or ", Recordings" on those pages), actions ACTION_SCROLL_FORWARD/BACKWARD, no RangeInfo.

- **Drawer A–Z rail** (exit-check fix): A11yProvider bridges only focus, click, long-click and dismiss (no ACTION_SCROLL_FORWARD/BACKWARD), so the rail is not one adjustable node. It publishes one Button per letter, key `rail/<L>`, text "Jump to <L>" (`#` for digits and symbols), in rail order. The rail is split into 27 equal cells, as `drawer::rail_letter` divides it. The rail owns a 48 dp column: the grid's right padding reserves it (no icon or label sits under it at any font scale) and the rail occludes touches, so a tap or scrub on it never reaches an icon. Each node spans its cell and the full 48 dp width. Decision (size rule exception, recorded): the rail stays a scrub strip with one node per letter, so each letter target is below 48 dp tall (about 28 dp at font 1.0, less at 2.0 on the 10a), as on Pixel's scrubbable index. Grouping letters was rejected because it hides the jump target. TalkBack users also get the search filter, which reaches any app without the rail. A double-tap synthesizes a tap at the node centre, which is that letter's cell, and runs the same jump as a finger tap. Letters with no apps stay enabled and jump to the next section, like a touch. A single adjustable node replaces this list once scroll actions are bridged.

<details><summary>Sources</summary>

- ROADMAP.md:107 (every icon-only control announced by TalkBack)
- ROADMAP.md:74 (mode key names the mode a tap switches to)
- crates/app/src/ui.rs:4764 (kb-toggle id)
- crates/app/src/popup.rs:143-151 (Glyph set)

</details>

### L. "Uninstall updates" menu item for updated system apps

**Component:** crates/core/src/menu.rs (MenuItem, MenuFacts, menu_items); crates/app/src/popup.rs (Glyph, action buttons); crates/android-bridge/src/actions.rs + LauncherBridge.java (canUninstall / uninstall)

**Today [Certain]:** `menu_items` pushes `Uninstall` only when `!f.system && f.can_uninstall`; Java `canUninstall` returns false for any FLAG_SYSTEM app. So updated system apps (e.g. Chrome, Maps) get no uninstall action.

**Facts:** add `MenuFacts.updated_system: bool` = `(ai.flags & FLAG_UPDATED_SYSTEM_APP) != 0` (also requires FLAG_SYSTEM). Java: extend with `canUninstallUpdates(serial, pkg)` = own profile && no DISALLOW_UNINSTALL_APPS / DISALLOW_APPS_CONTROL && FLAG_UPDATED_SYSTEM_APP set. Reuse `can_uninstall` restriction logic; do not loosen it for non-updated system apps.

**Placement:** in the footer round-button row (not the rows list), in the same slot Uninstall occupies, since the two are mutually exclusive: order = Info, [Uninstall | Uninstall updates], Hide, [Pause]. `menu_items`: `if !f.system && f.can_uninstall { Uninstall } else if f.updated_system && f.can_uninstall_updates { UninstallUpdates }`. `is_row()` stays false for it.

**Glyph:** new `Glyph::UninstallUpdates`: the existing Uninstall trash glyph (stroke icon, 18 dp on 24 grid) with a small counter-clockwise 'undo' arrow replacing the lid handle, i.e. trash + rewind. Same stroke width/colour role (`text` on the button fill) as other glyphs.

**Copy:** button label/tooltip and accessibility: "Uninstall updates" (TalkBack "Uninstall updates for %s"). No visible label under round buttons today, so the string is a11y only unless labels are added.

**Intent:** same as Uninstall: `Intent.ACTION_DELETE`, data `package:<pkg>`, FLAG_ACTIVITY_NEW_TASK (java:749-751). For an updated system app the system package installer shows its own confirm dialog ('Replace this app with the factory version? All data will be removed.') and removes updates only [Likely, standard PackageInstaller behaviour]. Other profile -> fall back to App info, as `uninstall` already does (java:744-746).

**Confirm:** no Tang-side confirmation; the system dialog is the confirm. Close the popup on tap (same as Uninstall). On return, the PACKAGE_CHANGED/replaced broadcast relists (existing live listing); icon/label may change to the factory version, no special handling.

**Edge cases:** device-owner / restricted -> hidden (not disabled). Not default home or shortcuts missing: irrelevant. Private-space/work apps: hidden (own-profile rule). Apps that are system but not updated: no item.

**Decisions** (adopted proposals):

- Glyph design (trash + undo arrow proposed) needs a FigCraft component; none exists.
- Footer slot shared with Uninstall (proposed) vs a rows-list entry.
- Whether Tang shows its own confirm (proposed: no, rely on system dialog).

<details><summary>Sources</summary>

- crates/core/src/menu.rs:32-66 (MenuFacts, menu_items)
- android/java/dev/physics515/launcher/LauncherBridge.java:743-753 (uninstall ACTION_DELETE), :830-839 (canUninstall excludes FLAG_SYSTEM)
- crates/android-bridge/src/actions.rs:210-252
- crates/app/src/popup.rs:143-151 (Glyph enum), :22-23
- ROADMAP.md:78 (round 36 dp action buttons Info/Hide/Uninstall)

</details>

## 6 · Condensed results (user decision, 2026-11-24)

### M. Result rows: icons match the name's text height, in rem

**Component:** `crates/app/src/ui.rs` `row` / `setting_row` / results card (and the Recordings search rows on the Phase 3 branch). Ready to implement. Supersedes the 48 dp / 32 dp row metrics in item E ("Row (shipped metrics)").

- **Icon:** `tang_ui::rem(24.0)`, i.e. 1.5 rem: the name's line box (H4 16 × line height 1.5). It grows with the system font size, like the text. Letter tiles, setting gears and real icons all use this size; the gear glyph is `rem(12.0)` centred on its tile.
- **Row height:** `max(40 dp, rem(40.0))` = 2.5 rem (40 dp at font scale 1). Rows are `flex_none` (already shipped) and the list scrolls.
- **Horizontal:** 12 dp left inset, icon, 12 dp gap, then the text. Text starts at 12 + 1.5 rem + 12.
- **Text:** name H4 Righteous `rem(16.0)`; reason / parent P DM Mono `rem(12.0)`; GrapheneOS tag Details `rem(10.0)` in a 1 dp `accent` outline, 16 dp tall, radius 8. Everything vertically centred in the row.
- **Pressed band:** `muted`, inset 4 dp left/right and 2 dp top/bottom, radius 12.
- **Offline glyph:** 16 dp, `text_dim`, 12 dp from the right.
- **Card:** unchanged (radius 20, 2 dp `text` border, `accent` 4 dp shadow, inner clip radius 18, top fade + thumb as in E).
- **Popup anchoring:** the pressed-row band and the menu's anchor use the new row height (`first_row_y`, `menu.y` centre).
- **Touch target:** rows sit edge to edge, so the target is the row height, 40 dp at 1×. The user accepted this below Android's 48 dp guideline for result rows; it reaches 48+ dp from font scale 1.2.
- **Touch target exception (J, user decision):** condensed 40 dp rows are a user-decided exception to J's 48 dp rule. Touch area = the row pitch, split exactly at the visual divider, so a tap always goes to the row under the finger (a 48 dp hit on every row overlapped neighbours by 8 dp and the later row won: a tap 1-3 px above a divider opened the next app). Only the first and last rows extend by the slop to 48 dp, into the list padding. The a11y node still reports 48 dp. The same rule applies to the long-press popup's action rows.
- **Design:** Components → Results; search screens on "Search & popup" (`build.py` `ROWH = 40`, `RICON = 24`, `result_row`, `results_v2`).

## 7 · Results motion (user decision, 2026-11-24)

### N. Results: card rise / sink, row pop-in, re-rank slide, best-hit settle

**Component:** new `tang_ui::results_motion` module: plain state + functions over `std::time::Instant`, using only gpui's `sampled_easing` / `SpringConfig` (no elements or windows), used by `crates/app/src/ui.rs` results card, `row`, `setting_row`. Ready to implement. Design: Components → Results (Motion section); storyboard on "Search & popup" → "Results motion" (`build.py` `rm_rise`, `rm_popin`, `rm_rerank`, `rm_settle`). Every moment reuses an existing spring so the screen moves with one personality.

**State the app keeps** (`ResultsMotion`), updated once per render from the current hit list (best hit last, as drawn):
- `rows: HashMap<RowKey, RowState>` where `RowKey` = app id or setting id (stable across queries) and `RowState { first_seen: Instant, index: usize, slide: Option<(f32 /*dy dp*/, Instant)>, settle: Option<Instant> }`.
- `card_target: bool`, `card_since: Instant`, `card_from: f32` (the card's drawn value when the target last changed), `last_edit: Instant`, `prev_best: Option<RowKey>`.
- `fn update(&mut self, keys: &[RowKey], row_h: f32, now: Instant, scale: f32)` computes everything below. `scale` is Android's animator duration scale (`actions::animator_scale()`, the app's `anim_scale`); `scale == 0` (or `App::reduce_motion`) means reduce motion. Every progress `k` below is `elapsed / (dur × scale)`; `fn row(&self, key) -> RowMotion { rise: f32 /*dp*/, opacity: f32, dy: f32 /*dp*/, settle_at: Option<Instant> }` and `fn card(&self) -> (offset_dp: f32, opacity: f32)` are read while drawing.

**1. Card rise / sink**
- Shown when the list goes empty → non-empty: card target 1; hidden when it goes non-empty → empty (query cleared, no match) or right after a launch: target 0.
- Curve: the pill's focus spring `(400, 28, 1)` (`tang_ui::pill::motion::FOCUS_SPRING`) as a timed curve, `(dur, ease) = sampled_easing(spring(FOCUS_SPRING), 0.001)`, the same way `tang_ui::icon` times its appear (not `launcher_core::motion::Spring`, whose stiffness and damping are fixed). `v = card_from + (target − card_from) × ease(k)` with `k = (now − card_since) / (dur × scale)`, target 1 shown / 0 hidden; on a target change set `card_from` = the current `v` and `card_since = now`. Offset = `8 dp × (1 − v)` downward (it rises out from behind the pill), opacity = `v` clamped 0…1. The card is drawn **under** the pill (z-order), so it appears to come from behind it.
- While sinking, keep drawing the last non-empty rows until opacity < 0.01, then drop them.
- After a launch, start the sink 120 ms after `launch_at` (once the icon's launch press has landed).

**2. Row pop-in** (only rows not present in the previous list)
- `first_seen` = now when a key first appears; stagger by its position counted from the best hit: `tang_ui::stagger(first_seen, i.min(STAGGER_CAP))` with `icon::motion::STAGGER_MS` = 24 ms and a new `STAGGER_CAP = 8`, where `i = 0` is the best hit (bottom row).
- Progress `k = (now − appear_at) / (dur × scale)`, where `(dur, ease) = sampled_easing(spring(icon::motion::HOLD_SPRING), 0.001)`: `(600, 22, 1)`, exactly as `tang_ui::icon` appear. `rise = 6 dp × (1 − ease(k))` downward offset, `opacity = clamp(ease(k))`. k ≤ 0 → invisible; k ≥ 1 → at rest.
- Rows that stay from one query to the next keep their `first_seen` and never replay. A key that leaves and comes back later replays (it is new again).
- When the card itself is rising (step 1), rows still pop in on top of it (both springs run together).

**3. Re-rank slide** (rows present before and after, at a different index)
- `dy = (old_index − new_index) × row_h` in dp (positive = it was lower). Start `slide = (dy, now)`; draw the row at `offset = dy × (1 − ease(k))` with a new `SLIDE_SPRING = (500, 28, 1)` via `sampled_easing(spring(SLIDE_SPRING), 0.001)` (ζ ≈ 0.63, ~250 ms, a little overshoot).
- **Skip** (jump straight to the new place, no slide) when `now − last_edit < 100 ms` (fast typing: never lag behind the keys) or `|old − new| > 6` rows (a far move would sweep through the list; it just appears).
- A slide already running when a new update arrives restarts from the row's **current drawn** offset (no snap).
- Rows that leave the list are removed at once (no exit animation); the rows that stay slide into the gap.
- Rows clip to the card's inner rounded rect (item E), so sliding rows never paint outside the card.

**4. Best-hit settle**
- When the bottom row's key differs from `prev_best` (and the list was not empty before), set its `settle = now`: pass it as the row icon's `settle_at` (`tang_ui::IconMotion`), a 2 dp bounce on `(500, 18, 1)` (`icon::motion::SETTLE_SPRING`). No settle on the very first list (the card rise already says "here").

**5. Press, long-press, launch**
- The row icon is an App icon sticker (`tang_ui::animated_icon_ex`, as home tiles): `pressed` while a finger is down on the row, `lifted` while its context menu is open, `launch_at` on launch. The row's pressed band (item M) stays.

**6. No match**
- The list empties → card sinks (step 1) and the pill plays its head shake (already shipped).

**Reduce motion** (`scale == 0` passed to `update`, or `App::reduce_motion`): no card offset or fade (shown/hidden at once), no pop-in, no slide, no settle; icon moments as `animated_icon_ex` already handles. Animator scale > 0 stretches every duration by that factor (as the popup), via the `dur × scale` above.

**Frames:** while any row or the card is mid-motion, request the next frame (as `icons_moving`); idle lists draw no extra frames.

**Tests (`tang_ui` unit tests):** `update` with scripted key lists and fake instants — pop-in delays per index; stay → no replay; swap → slide dy; fast typing (< 100 ms) → no slide; > 6 rows → no slide; best-hit change → settle; empty ↔ non-empty → card target (and a sink mid-rise starts from the current value); `scale = 0` → all at rest; `scale = 2` → twice as long.

## O. Round button motion (sticker, ripple, glyph moments)

Design: Components → Round button (Default / Pressed / Focused / Disabled, 2 dp shadow) and Search & popup → "Round button motion" storyboard.

**Where:** move the round button out of `crates/app/src/popup.rs` into `tang_ui::round_button` together with the context menu (item A). Glyph paths stay on the 24-unit grid and keep their current geometry at rest.

**Sticker.** 36 dp circle (`BUTTON`) over a static hard shadow in `Theme::text()`, offset (2, 2). Room for the shadow: pad right and bottom by 2 dp, as `animated_icon_ex` does.

**Press (held).** Spring on HOLD_SPRING (600, 22, 1), keyed by the button's element id: the body moves +2 dp onto its shadow, fill `muted` → `accent`, glyph `text` → `bg`. Release springs back (the overshoot is the spring's).

**Ripple (one-shot on release, ~360 ms).** The outline is a closed path of 72 segments:

    r(θ) = R · (1 + a · env(t) · sin(n·θ + φ(t)))
    n = 6, a = 0.06, φ(t) = 2π · 3 · t   (t in s)
    env(t) = exp(−t / 0.110) · max(0, 1 − t / 0.360)

Draw the shadow with the same path, offset (2, 2). At t ≥ 360 ms draw the plain circle again (env is 0 there anyway). Timed from a caller-kept `released_at: Instant`, not a counter (GPUI forgets element state when the menu closes). Request animation frames while it runs.

**Glyph moment (one-shot, 240 ms, starts with the ripple).** Progress p = HOLD_SPRING `sampled_easing` over 240 ms; the offset is `bump(p) = sin(π·p)` (out and back once). In grid units:

| Glyph | Moment |
|---|---|
| Info | dot moves up 3·bump |
| Hide | eye opening scales vertically to 1 − 0.9·bump; pupil hidden while opening < 0.5; the slash redraws from its start, drawn length = p × full length (complete at rest) |
| Uninstall | lid (line + handle) rotates −18°·bump about (4, 6) |
| Open | arrow (head + shaft) translates (+2, −2)·bump; box stays |
| Pause | left bar +2·bump, right bar −2·bump (vertical) |
| Widgets | each square scales toward the glyph centre by 1 − 0.4·bump |

**Menu open pop-in.** Footer buttons appear left to right, `stagger(open_at + 120 ms, i)` (24 ms apart, cap 8): rise 6 dp and fade in on HOLD_SPRING, as `animated_icon` appear.

**Focus.** 2 dp accent ring at radius 22 fades in on FOCUS/LIFT spring (400, 28, 1).

**Disabled tap.** `head_shake` at half travel (as the icon's drop-refused shake); no ripple, no glyph moment.

**Reduce motion.** State changes only: no ripple, glyph moment, pop-in or shake; press still swaps colours and offset without a spring.

**Tests (tang_ui):** `env(0) == 1`, `env(0.36) == 0`; wave radius stays within R·(1 ± 0.06); ripple and glyph `moving` flag false after their durations and under reduce motion.

**Review corrections (checked against the code, 2026-11-24). These supersede the text above where they differ.**
- **Location and API:** `tang_ui::menu::round_button` (inside item A's menu.rs, not a separate module). Signature mirrors `animated_icon_ex`: `round_button_ex(t, id, glyph, m: RoundButtonMotion, reduce) -> (AnyElement, bool /* moving */)`, with `RoundButtonMotion { pressed, focused, disabled: bool, released_at, appear_at, reject_at: Option<Instant> }`.
- **Glyph moment timing:** a fixed 240 ms, not a spring: `k = elapsed / 240 ms`, `p = clamp(k, 0, 1)`, `bump = sin(π·p)`. No counter-swing, and the Hide slash never draws past its full length.
- **Widgets glyph:** it doesn't exist yet. Add `Glyph::Widgets`: four stroked rounded squares, 7×7 units, radius 1.5, at (4,4), (13,4), (4,13), (13,13). Moment: each square's corners scale about (12,12) by `1 − 0.4·bump`.
- **Hide eye:** scale the two control points' y about y = 12: (12,3) → (12, 12 − 9s), (12,21) → (12, 12 + 9s), with s = 1 − 0.9·bump; the pupil is hidden while s < 0.5.
- **Pop-in:** the footer's start comes from item Q's index sequence (Q supersedes `open_at + 120 ms`). `stagger` has no cap; pass `i.min(8)` at the call site.
- **Focus ring:** radius 22 plus a 1 dp half-stroke = 23 dp, inside item A's 48 dp target (24 dp radius). Draw it in that target; nothing clips it.

## P. Toggle motion (sticker, stretch, ink, ripple, pending)

Design: Components → Toggle (adds Pressed and Pending states, 2 dp shadow) and Search & popup → "Toggle motion" (two boards, Chevron and Topo).

**Where:** one `tang_ui::toggle` replaces both `popup::switch` (36×20, knob 16, 2 dp inset) and the settings `toggle()` in `ui.rs`. The state is the caller's: `ToggleMotion { on: bool, pressed: bool, changed_at: Option<Instant>, pending_since: Option<Instant>, refused_at: Option<Instant>, drag_x: Option<f32> }`, timed from instants the caller keeps (as `IconMotion`).

**Sticker.** A static hard shadow, the track's rounded rect in `Theme::text()`, at (2, 2). Pad right and bottom by 2 dp.

**Press (held).** HOLD_SPRING (600, 22, 1): track and knob move +2 dp onto the shadow.

**Flip (one-shot from `changed_at`).**
- Knob position p (0 off … 1 on) eases on HOLD_SPRING `sampled_easing`, then lands with SETTLE_SPRING (500, 18, 1) overshoot (≈ 2 dp past the end at 3× in the frames, so ≈ 0.7 dp real).
- Stretch: knob width = 16 · (1 + 0.4 · sin(π · p_travel)) dp, centred on its position, so it is widest mid-travel and round at both ends; height stays 16.
- Knob fill switches `text_dim` → `surface` at p = 0.5.
- Ink: the accent fill is a rounded rect from the track's left edge to the knob's trailing edge + half a knob (min the track height), so it spreads as the knob goes on and drains as it goes off. The muted track sits under it. No crossfade.

**Ripple (on only).** When p reaches 1 on an off → on flip, the knob outline runs the round button's wave once: `r(θ) = 8 · (1 + 0.08 · env(t) · sin(5θ + φ))`, φ = 3 turns/s, env as item O but over 280 ms (`exp(−t/0.09) · max(0, 1 − t/0.28)`), 48 segments. Off → on only; on → off is quiet.

**Drag.** While `drag_x` is Some, p follows the finger (track travel 16 dp = 1.0), rubber-banding past either end: overshoot o → 4 · tanh(o / 4) dp. On release, flip to the nearer side (p ≥ 0.5 → on) with the flip motion from the current p.

**Pending.** For toggles whose change is asynchronous (a runtime permission dialog, weather opt-in, calendar access for the lowdown, returning from a permission's system page): when no answer arrives 150 ms after the tap, the knob holds at p = 0.7 (ink to match) and breathes: x offset `sin(2π · t / 1.2 s)` dp. Confirmed → the flip finishes from 0.7. Refused (`refused_at`) → flip back to 0, then `head_shake` at half travel. Synchronous prefs never enter Pending (they answer within a frame).

**Focus.** 2 dp accent ring with a 2 dp gap fades in on the focus spring (400, 28, 1).

**Disabled tap.** `head_shake` at half travel; nothing else moves.

**Reduce motion.** No stretch, ripple, breathing, rubber-band or shake; the knob and ink jump to their state; Pending shows the knob at 0.7 without breathing.

**Frames:** request animation frames only while a flip, ripple, shake or Pending runs.

**Tests (tang_ui):** stretch is 1.0 at p 0 and 1 and 1.4 at 0.5; ink width is monotonic in p; ripple env(0) = 1 and env(0.28) = 0; rubber-band never exceeds 4 dp; drag release at p 0.49 → off, at 0.51 → on; Pending only after 150 ms; reduce motion → no `moving`.

**Review corrections (checked against the code, 2026-11-24). These supersede the text above where they differ.**
- **Call sites:** there is no settings `toggle()` in ui.rs. The two switches are `popup::switch` (popup.rs:86, used at ui.rs:6233) and a private duplicate `rec_view::switch` (rec_view.rs:174, used at 1470 and 1693). `tang_ui::toggle` replaces both.
- **State:** `ToggleMotion { on, pressed, focused, disabled: bool, from_p: f32, changed_at, pending_since, refused_at, disabled_tap_at: Option<Instant>, drag_x: Option<f32> }`. `from_p` is the knob position when the current flip began: 0 or 1 normally, the drag position on release, or 0.7 from Pending.
- **Flip curve:** one curve, `sampled_easing(LIFT_SPRING 400/28/1)` from `from_p` to the target, over the duration it returns. ζ ≈ 0.7 overshoots about 5 % of the 16 dp travel (≈ 0.7 dp), which is the landing. No HOLD → SETTLE hand-off.
- **Stretch:** `p_travel = clamp((p − from_p) / (target − from_p), 0, 1)`, width = 16·(1 + 0.4·sin(π·p_travel)), and exactly 16 outside the travel.
- **Ink:** the accent rect spans from the track's left edge to the knob's centre + 8 dp (its trailing edge when on), with alpha `clamp(p / 0.15, 0, 1)`. At p = 0 there is no ink: the off state is today's plain muted track. At p = 1 it fills the track.
- **Rubber-band:** cap at 2 dp, `2·tanh(o / 2)`. The track has a 2 dp inset and no side padding. Update the test bound to 2.
- **Refused:** the flip back to 0 starts at `refused_at`. The head shake starts when that flip ends, using `shake_progress` over `SHAKE_DELAY_MS + WIGGLE_MS` (960 ms) at half travel. A disabled tap (`disabled_tap_at`) shakes the same way, with no flip.

## Q. Context menu motion (open, tabs, drag, overscroll, close)

Owner: Phase 5, on top of `tang_ui::menu` once item A lands with the Phase 3.7 merge. Design: Components → Context menu (Motion notes) and Search & popup → "Context menu motion" (open, inside, close; Chevron + Topo).

**Budget.** Every row, tab and button is hit-testable from the first frame; motion never delays input. Open settles by ~240 ms, close by 120 ms.

**Open (one-shot from `opened_at`).**
- Card scale 0.3 → 1 about the notch tip on LAUNCH_SPRING (300, 16, 1) via `sampled_easing` (its overshoot peaks ≈ 1.04). Replaces today's 180 ms decelerate. The notch tip stays pinned to the anchor; the anchor icon lifts (`IconMotion.lifted`) at the same instant.
- Shadow: the 4 dp accent hard shadow is offset 0 while the card is scaling and grows 0 → 4 dp linearly over the 80 ms after the scale first reaches 1.
- Pop-in: header, tab bar, then each list row rise 6 dp and fade in on HOLD_SPRING, `stagger(opened_at + 60 ms, i)` (24 ms apart, cap 8); the footer buttons follow (item O's pop-in).
- Scrim fades 0 → 40 % over the same open.

**Tab switch (one-shot from `tab_changed_at`).**
- The selected pill slides between tabs with the toggle knob's motion (item P): position on HOLD_SPRING, width × (1 + 0.4 · sin(π · p)), landing on SETTLE_SPRING.
- List: the outgoing list slides 16 dp away from the new tab and fades out; the incoming slides in from 16 dp on the other side and fades in; both over the HOLD_SPRING duration. Card height never changes (`tabbed_height`).
- Tab glyph moment (240 ms, `bump = sin(π · p)`): bolt translates (+1.5, −1.5)·bump grid units and back (a zap); shield rotates 8°·bump about its bottom point (a nod).

**Drag a shortcut (held).** The dragged row lifts 4 dp up-left onto an 8 dp text shadow (the icon's lift on LIFT_SPRING 400/28/1); neighbours slide to their new slots on SLIDE_SPRING (500, 28, 1); dropping settles the row with SETTLE_SPRING.

**Overscroll.** Past either end, the list content offsets by `8 · tanh(o / 8)` dp and springs back on SETTLE_SPRING on release. Permission switches use item P (including Pending on return from a system page).

**Close.**
- Tap a row: the row's pressed band (HOLD press), then the card scales 1 → 0.3 about the notch tip and fades over 120 ms (accelerate); the icon then plays its launch press (`IconMotion.launch_at` = close end) and the app opens.
- Dismiss (back, scrim tap): 100 ms scale 1 → 0.9 + fade (today's close, now with scale); the icon un-lifts on LIFT_SPRING.
- Disabled action (e.g. uninstall a system app): the card runs `head_shake` at half travel; it stays open.

**Reduce motion.** Appears and disappears at once; no stagger, pill stretch, list slide, glyph moment, overscroll or shake; drag still moves the row with the finger (it is direct manipulation), without the lift spring.

**Frames:** request animation frames only while any of the above runs.

**Tests (tang_ui):** open scale(0) = 0.3 and reaches 1 within the LAUNCH duration; shadow 0 until the scale first reaches 1, then 4 by +80 ms; row i's appear instant = opened_at + 60 ms + 24·min(i, 8) ms; overscroll never exceeds 8 dp; close ends at 120 ms; reduce motion → `moving` false throughout.

**Review corrections (checked against the code, 2026-11-24). These supersede the text above where they differ, including item A's Motion → Open and Tab switch.**
- **No subtree scaling:** the vendored gpui can't scale a div subtree (TransformationMatrix only reaches sprites and SVG). "Scale about the notch" therefore means: lay the content out at its final size inside a clipped card whose box animates from the notch tip. Height = H·(0.3 + 0.7p), anchored on the notch side. Width = W·(0.92 + 0.08p), as in item A. Opacity = clamp(p, 0, 1); A's slide 12(1 − p) still applies.
- **Open spring:** keep item A's LIFT_SPRING (400/28/1), started with the icon lift. ζ ≈ 0.7 gives the ≈ 4 % overshoot that the "1.04" frame shows (LAUNCH 300/16/1 would overshoot ≈ 14 %, so not that).
- **Budget:** visually complete by ~250 ms, fully settled by ~0.5 s. Every element is hit-testable from frame one, so the long tail never blocks input.
- **Shadow:** offset = 4·clamp((p − 0.9) / 0.1, 0, 1) dp, so it drops in over the last part of the open with no crossing search. Under reduce motion it is 4 dp at once.
- **Scrim:** item C stands: theme `bg` at 0.55 × clamp(p, 0, 1). Not the 0.40 black.
- **Close:** both closes run `from·(1 − t²)` starting from the current drawn p (A's mid-open rule): tap a row → `CLOSE_TAP` = 120 ms (new const next to `popup::CLOSE`), then the icon's `launch_at`; dismiss → `CLOSE` = 100 ms.
- **Pop-in order:** one index sequence: header 0, tab bar 1, list rows 2…, then footer buttons from 2 + rows. Appear at `stagger(opened_at + 60 ms, idx.min(STAGGER_CAP))`; O's footer offset is superseded. The test uses the same indices.
- **Tab pill:** one LIFT_SPRING curve, as A decided, plus item P's stretch (p_travel relative to the starting tab). No HOLD → SETTLE chain.
- **Shield nod:** pivot (12, 22), the shield's bottom point on the 24 grid. Rotate the points about the pivot before building the path (PathBuilder rotates about the origin).
- **Drag lift:** a static 4 dp `Theme::text()` hard shadow in the pressed-band shape (inset 4/2, radius 12, as item M). The row body lifts −4 dp up-left on LIFT_SPRING, so the shadow reads as 8 dp, the same as an icon lift.

**Decisions (implementation, 2026-11-25):**
- **Drag leaves the menu.** Shortcut order is the app's (Android has no per-launcher reorder), so a held shortcut is not reordered inside the menu: the long-press starts the launcher's `Item::Shortcut` drag (the icon under the finger, to drop on home or dock). In the menu only the lift and the drop settle apply; there is no in-menu slot, so neighbours don't slide and the row itself stays in place. "Drag still moves with the finger under reduce motion" is met by the drag overlay, which follows the finger at any animator scale.
- **Tab re-tap:** a switch that interrupts a running one starts the pill from its current drawn position, and skips the outgoing list layer (no flash of the old list at full opacity).
- **Overscroll release:** on `TouchPhase::Ended`; a 600 ms quiet spell is only a fallback for platforms that never send Ended, so a finger held still past the end keeps the band.

## R. Chip motion (filter slide, hint morph)

Owner: Phase 5 (with O/P/Q, on `tang_ui`). Filter chips ship with Phase 7 (Feed); hints exist today (drag hints, `ui.rs` drag/drop). Design: Components → Chip (Kind Filter / Hint; only the selected filter chip has a shadow) and Search & popup → "Chip motion" (filter slide on Chevron + Topo, hint morph).

**Size (already decided):** 2 rem tall (1 rem line + 0.5 rem top and bottom), 1 rem side padding, P label (DM Mono 12), both kinds; follows the system font scale.

### Filter chips — `tang_ui::chip_row`

- **Sticker on the selected chip only:** a static 2 dp `Theme::accent()` hard shadow under the selected chip, travelling with the selection fill. Unselected chips are flat (`surface` fill, 1 dp `text` outline).
- **Press (held):** HOLD_SPRING (600/22/1), the pressed chip moves +2 dp; an unselected chip's fill goes `surface` → `muted` while held.
- **Selection slide (one-shot from `selected_at`, `from` = old chip's box):** one row-level fill rect (`text` colour, radius h/2) whose left edge and width ease from the old chip's box to the new one on `sampled_easing(LIFT_SPRING 400/28/1)` (≈ 5 % overshoot, as item P's knob). Stretch: width × (1 + 0.4·sin(π·p_travel)), p_travel as in P's corrections, centred on the travelling box. The fill is drawn under the labels; each label is `bg` while its centre lies inside the fill's span, else `text`. The selected-chip shadow is drawn under the fill and moves with it.
- **Scroll into view:** if the tapped chip is clipped, the row's scroll offset eases on SLIDE_SPRING (500/28/1) to bring it fully into view with 16 dp margin. Overscroll: `8·tanh(o/8)` dp, back on SETTLE_SPRING.
- **Row pop-in:** each chip rises 6 dp and fades in on HOLD_SPRING at `stagger(appeared_at, i.min(STAGGER_CAP))`.
- **Add / remove (tags):** an added chip scales its box 0 → 1 (width clipped, label at final size, as Q's no-subtree-scaling rule) on SETTLE_SPRING (500/18/1, the overshoot reads as a pop); neighbours slide on SLIDE_SPRING. A removed chip's box shrinks 1 → 0 over 120 ms (accelerate) while neighbours close the gap.
- **Disabled tap:** `head_shake` at half travel.
- **Decisions (implementation, 2026-11-25):** each chip's hit target is a transparent box at least 48 × 48 dp centred on the 2 rem chip (the row reserves the vertical slop with negative margins, so the layout is unchanged). Press is driven from `pressed` on HOLD_SPRING (down and back up), not an instant `:active`. Overscroll accumulates like the menu's (release on Ended, 600 ms fallback). A user scroll on the row cancels a running scroll-into-view. A chip inserted or removed before the selection re-indexes it without a slide. `chip_row` takes a `disabled` slice; a disabled chip's tap shakes the row (`card_shake`, the menu's reject) instead of calling its handler.
- **State:** `ChipRowMotion { selected: usize, selected_at: Option<Instant>, from: Option<(f32 /*x*/, f32 /*w*/)>, pressed: Option<usize>, appeared_at: Option<Instant>, added: Option<(usize, Instant)>, removed: Option<(f32, f32, Instant)>, reject_at: Option<Instant> }`, timed from caller instants like `IconMotion`.

### Hints — `tang_ui::hint`

- **Appear:** rise 6 dp and fade in on LIFT_SPRING (no overshoot visible at ζ 0.7 over 6 dp, and that's intended: hints sit by the finger mid-drag).
- **Text change:** the capsule's width eases to the new text's width on LIFT_SPRING; the old label fades out and the new one fades in over 120 ms (cross-fade, both centred). Height never changes.
- **Accepted drop:** fade out over 100 ms.
- **Refused drop:** one `head_shake` at half travel (960 ms with `SHAKE_DELAY_MS`), then fade out 100 ms.
- **Toast (no drag in progress):** hold 2 s, then sink 6 dp and fade over 160 ms.
- **State:** `HintMotion { text: SharedString, shown_at, text_changed_at: Option<Instant>, prev_width: f32, dismissed_at: Option<Instant>, refused_at: Option<Instant> }`.

**Reduce motion:** chips and hints change state at once; no slide, stretch, pop, shake, cross-fade or scroll easing (scroll jumps).

**Frames:** request animation frames only while something above runs.

**Tests (tang_ui):** fill box at p = 0 equals the old chip and at p = 1 the new chip; stretch 1.0 at the ends; a label's colour flips exactly when its centre crosses the fill edge; stagger capped at 8; hint width at the end equals the new text width; refused → shake then fade, total 1060 ms; reduce motion → `moving` false.
