# Tonight: device checklist (tonight-integration)

Build: branch `tonight-integration` = main 8786111 + motion-rollout + system-wallpaper 3b51ec9 + radial folder 3R (66f4121, f8536c9). One install: `scripts/run.sh` on that branch.

**About 20 minutes.** Walk the screens in order. Each line names its spec rows (docs/specs/motion-entrances.md §4).

The rule for every line: **nothing appears or disappears in one frame.** Text fades with its layer: no full-opacity text over a fading card, and never two texts drawn on top of each other. Mark ✗ with the row ID and a word on what popped.

> The system-wallpaper branch removes Tang's own backdrop, so **C30 is not testable on this build.** The window is transparent over the system wallpaper, and the backdrop crossfade code was dropped in the merge.

## 0. Setup (2 min)

- [ ] Claim the phone (phone-sharing protocol). Back up `layout.toml`. Leave `stayon usb` on.
- [ ] `scripts/run.sh`, then unlock. Home fades in once (home presence). On a cold icon cache, icons fade in over their letter faces (C14).
- [ ] Change the theme or workspace. The system wallpaper follows, and the chrome colours blend over ~140 ms with no flash (C25, system-wallpaper).

## 1. Home grid and pager (4 min)

- [ ] Swipe between grid pages: neighbours slide 1:1 under the finger (C1, C2). The pill and Tang widgets fade by fraction toward a Feed/Recordings page. That page shows as a surface card until the commit, then fills in.
- [ ] Native Android widget on a grid page: it slides with the swipe and fades with the pill (C23). Tap it at rest: it works. Mid-swipe it takes no touches.
- [ ] Tap a far page dot, or HOME from a far page: the target slides in from ±96 dp with α. The pill blends instead of cutting, including when the target is Feed/Recordings (C3).
- [ ] Page dots: colour and size tween (C11). A page added in edit pops its dot in (A8).
- [ ] Install or unhide an app: its icon pops in on home (C15). Remove one: it shrinks out in its cell. Drag a pin to another cell: it lands where the finger left it, with no fly-back.
- [ ] A notification arrives or clears: the dot pops in and shrinks out (C16). Pick an icon pack: the uncovered dots pop and shrink.
- [ ] Pause or unpause the work profile: tiles dim and undim (C17).
- [ ] Drag an icon:
  - the source ghost dims (C32);
  - the drop ring springs between cells and fades in and out (B14);
  - the drop bar slides down and up (B13);
  - the hint capsule fades (B19).
- [ ] Toggle the wordmark off and on: its row grows and closes. Its text rolls on change (C20). Edit it: the ring fades (C10).
- [ ] Lowdown: values roll on change, the weather segment and line 2 come and go, and the first appearance rises (C18, C19).

## 2. Search (3 min)

- [ ] Type the first key. Home, dock and widgets exit (α, ty −8) while the results card rises, and the key is never delayed (C4, §5.2). Native widgets fade, and a tap on a result over a fading widget opens the result.
- [ ] Type 10 characters fast: rows FLIP and enter, and nothing restarts. Clear the query: home returns (α, ty +8).
- [ ] Keyboard up with an empty query: the Frequent card rises and its icons pop in staggered (C5).
- [ ] Scroll the results: the top fade and the thumb fade in and out (C13). Pill error state (cold list in airplane mode): the retry line rises (C6).
- [ ] T9 command palette: rows FLIP and close as you narrow (C26). With recording rows in the results, the card rises (C12).

## 3. Drawer (2 min)

- [ ] Open and close (§5.1). Filter: cells FLIP to their new slots, new cells fade in at most 2 deep, and dropped ones fade out (C8). With no match, the empty state crossfades (C7).
- [ ] Scrub the rail. The bubble grows out of the rail and back, while the letter follows the finger immediately. The match-count line rises and its number rolls (C7).
- [ ] Long-press an app:
  - the preview grows and fades (B15);
  - the menu opens and closes (B16);
  - a notification arriving while the menu is open grows its row;
  - the shortcut lift band fades.

## 4. Overlays (4 min). For each: open, then close by tap-outside, by Back and by HOME

- [ ] Home long-press menu (B1). **Dismiss it, then tap an app immediately: it launches** (no eaten tap).
- [ ] Widget menu and its ring (B2, C22). Lowdown menu and its ring (B3).
- [ ] Weather details (B6), then the weather sheet: hourly values roll (B7, C28).
- [ ] Icon picker: coverage bars fade in (B8). Widget picker: previews fade in (A12, C29). Pin sheet via an external "Add to home" (B9).
- [ ] Folder (radial, spec 3R):
  - it opens as rings at the press point with a per-ring stagger and closes home (fade + shrink) (B4);
  - the centre puck grows and its 2×2 fades in;
  - with a full folder, swipe pages: slots slide in and the pager dot colour tweens;
  - the tether shows when the centre had to slide;
  - rename: the field and label crossfade on the name pill (C10);
  - the folder menu (B4) and the remove-folder confirm (B5).
- [ ] Widget resize: the overlay fades in, the candidate rect springs, and on exit the ring fades in place (B10).
- [ ] Spam HOME and Back during entrances: no stuck half-α overlays.

## 5. Settings and edit (3 min)

- [ ] Settings slides in from the right and out (A1).
  - The slider readout rolls while the thumb stays 1:1 (C33).
  - The dock-rows segment crossfades (A3).
  - The hidden-apps list FLIPs and closes on Unhide (A2).
  - The shape picker and column confirm rise (A4, A5).
  - Recordings from settings is a nested push (A13).
- [ ] Edit pages / workspaces:
  - the sheet rises (A6), and the bar drops in on Pages;
  - Workspaces ↔ Pages pushes ±32 (A7);
  - moving, adding and removing cards FLIPs, inserts and closes, while buttons, tags and the rename ring fade (A11);
  - the add-page sheet, theme picker rings and confirm sheet (A8–A10).

## 6. Feed and Recordings pages (3 min)

- [ ] Feed:
  - pull to refresh: the line grows and rolls, cards FLIP, and new ones grow in (D1, D2);
  - the reader pushes in, and Back slides the list in (A16);
  - the sheets rise (A17);
  - checkboxes, chips, inline fields and status lines animate (D5);
  - the unread dot and age label animate (D4);
  - thumbnails fade in and the hero slot opens (D3);
  - the item ⋯ menu (B12).
- [ ] Recordings:
  - the back chevron pops in on hosted and sub-pages (A15), and sub-pages push (A14);
  - loading crossfades to the list (D7);
  - playing a row opens the player out of it (D9);
  - long-press: the search pill folds away, the header swaps, and the action bar rises (D8);
  - the note line, Review button and reveal glide (D11);
  - the notice banner (D6) and the overflow menu (B11);
  - filtering and search: rows FLIP and enter (D10).

## 7. Safe mode and reduce motion (2 min)

- [ ] Safe mode, if reachable: it fades in, and "Give Tang another go" fades it out over home (C31).
- [ ] Animator scale **0**: redo three overlays, one push and the search swap. Each is a ~120 ms fade, never a cut. Animator scale **0.5**: full motion, faster. **Restore with `settings put global animator_duration_scale 1.0`** (never delete the setting).

## 8. Frame checks (5 min; a debug build prints `tag=motion` lines)

Run with Tang on home. Target: janky ≈ 0 at whatever rate the panel picks, `tag=motion` p95 < 7 ms, p99 < 8.3 ms.

```bash
scripts/frame-check.sh pages
```
```bash
scripts/frame-check.sh drawer
```
```bash
scripts/frame-check.sh tap X Y
```
X Y is a folder centre.

```bash
REPS=10 scripts/frame-check.sh swipe X Y X Y 600
```
This is a long-press on empty home, so it opens the home menu (B1).

By hand, watch logcat `tag=motion` during:
- typing 10 characters (results and drawer FLIP);
- a feed refresh with 100+ items (D1);
- a two-page swipe with a native widget on the grid (C23);
- a 9-item stagger: the frequent card or the drawer opening.

Afterwards: release the phone. Leave `stayon usb` on.
