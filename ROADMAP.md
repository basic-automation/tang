# Roadmap

Each phase ends with an exit gate. Don't start the next phase until the gate passes
on the Pixel 10a. See PLAN.md for architecture and constraints.

---

## Phase 0 — Toolchain ✅
The Omarchy workstation can build and install a native Android app without Gradle. The Android SDK command-line tools, platform-tools, NDK r30, platform android-36 and build-tools 36 live in `~/Android/Sdk`, and the Rust side uses the `aarch64-linux-android` target with `cargo-ndk`. The Pixel 10a is connected over USB debugging.

`scripts/run.sh` is the one command: it cross-compiles the Rust `cdylib`, compiles the small Java shell to `classes.dex`, links the manifest with `aapt2`, zipaligns, signs with a debug key, installs over adb and launches. It builds into the project-local `target/` because the global cargo target directory has a space in its path. The first hello-world (8fc2d1c) drew straight to the window buffer and proved the loop in seconds.

## Phase 1 — GPUI spike (go/no-go) ✅
**Result: GO — GPUI** (`docs/adr/0001-ui-toolkit.md`). A spike crate (f2a41fc, e02b847) ran GPUI on the 10a through the community `gpui-mobile` platform layer, pinned by git rev because the crates.io release is only a placeholder. Vulkan on the Mali-G715 rendered crisp text full-screen, a 200-item list flung with momentum (measured at the display's 60 Hz cap; 120 Hz still to be measured), and the app survived Home/resume, lock/unlock and rotation. It was selectable as the default Home app.

Two costs were accepted with the decision: soft-keyboard input needs a vendored Java `NativeActivity` subclass (`GpuiInputActivity`), so the app is "Rust plus a thin Java shell" rather than pure Rust; and gpui-mobile panicked when Android re-created the activity inside the same process. That relaunch issue later led to vendoring and patching gpui-mobile in Phase 3 and remains tracked there.

## Phase 2 — Core (desktop-testable) ✅
The launcher's brain lives in platform-free crates that test on the desktop (e189af6). `launcher-core` holds the app model, fuzzy search ranked by match quality plus frecency (Helix's `nucleo-matcher`), T9 keypad search ("744" → Signal), and `config.toml` / `state.toml` persistence with atomic writes. `launcher-theme` reads Omarchy's `colors.toml` format unchanged, bundles eight stock Omarchy palettes, picks up `~/.config/omarchy/themes` and live-reloads the active theme.

A desktop GPUI preview (`cargo run -p preview`, configured by `preview.toml`) shows the bottom search box over a fake app list, so search and theming can be tuned without a phone. The numeric-keypad toggle listed here shipped later with the Phase 3.7 search pill (b3b91c2). Search has since grown sourced keywords, weights and damping in Phase 3, all still covered by the desktop test suite.

## Phase 3 — Android bridge ✅
Tang is a working Home app on the Pixel 10a: it lists every launchable app across the owner, work and private profiles through `LauncherApps`, keeps the list live on install, update and removal, renders adaptive icons from a memory and disk cache, launches with source bounds, opens App info and requests uninstall. The wallpaper shows through a pre-multiplied transparent surface under transparent system bars, Home resets the screen, and search draws on 13 metadata sources with per-source weights, minimum query lengths and generic-term damping, all configurable in `[search]` (a007320, 2fbe4ea, e49e1a7, b3b91c2). Release builds drop `debuggable` and sign from `TANG_*` keys (docs/release.md).

The hard part was lifecycle. gpui-mobile is vendored with a host-driven render thread that survives activity recreation; a surface-handoff race (one shared "released" flag) let the render thread build a Vulkan surface on a destroyed window, panicking with `ERROR_NATIVE_WINDOW_IN_USE_KHR` and leaving a blank Home. It was fixed with counted handoffs, retry-instead-of-panic and a clean surface disconnect (f9732a2); a restart-Home safety net stays as a backstop (445a1d5). Work and paused profiles were finished in 085ffcb/6a93cc1/bc74277: paused, stopped or locked profiles dim their rows and tiles, a tap asks Android to resume work apps instead of launching, and Tang relists when profile state changes. Device-verified on the 10a: 10/10 in-process recreations, a temporary managed profile (tag, launch, real quiet mode via Quick Settings, stopped state, removal), and a 45-minute run with a flat native heap and no restarts or panics. All of it is merged into main (9ff4ce2).

## Phase 3.5 — Wallpaper theme (OKLCH)
- [x] OKLCH color model everywhere (`oklch()` or hex in theme files), CSS Color 4 gamut mapping, `max_chroma` for vibrance, `Gamut::DisplayP3` seam
- [x] `tang-palette`: Monet tonal palettes → all 26 Omarchy fields, WCAG 2.1 AA enforced by adjusting L only
- [x] `tang-palette` CLI: image or `#seed` → colors.toml (desktop wallpaper → shared theme)
- [x] Read `system_accent1..3` / `system_neutral1..2` via the bridge; regenerate theme "wallpaper" on `WallpaperManager` color change / dark-mode toggle
- [x] Theme setting `theme = "wallpaper"` (default for new installs), `palette_mode = system|dark|light`
- [x] Vibrance: `[palette] vibrance = "auto"|0..1` from the real wallpaper seed (`WallpaperColors.getPrimaryColor`), accent keeps seed punch, optional `hue_shift`
- [ ] Generate the wallpaper palette in Display-P3 when P3 is active (currently sRGB-bounded)
- [ ] Tune auto vibrance on colourful wallpapers (only tested on a greyscale one)
- [x] Display-P3 output: wide-color window mode + buffers tagged `DISPLAY_P3` (dataspace, not a wgpu colour space), theme bytes and icons re-encoded P3, `display_gamut = "auto"|"srgb"|"p3"` with sRGB fallback (docs/adr/0002-display-p3.md). Wallpaper palette still generated inside sRGB

## Phase 3.6 — GrapheneOS integration
**Goal:** make GrapheneOS's own features faster to reach than through Settings — within what an unprivileged launcher may do.
- [x] Settings search: matcher, `launchSetting` bridge and result rows merged (60641ef); per-entry device check is the 3.6 exit. Catalog of 100 screens in `crates/core/data/settings_catalog.toml` (16 GrapheneOS-specific, ~85 resolve on device; catalog committed in 65aadd0 — the matcher in `settings.rs`, the `launchSetting` bridge and the result rows are uncommitted, desktop-tested only, not yet run on device)
  - Direct: system update, App Store, Auditor, GrapheneOS info, memory tagging, and most stock Android pages
  - Parent + highlighted row: exploit protection, auto reboot, USB-C port, Wi-Fi/BT/NFC auto-off, duress (Safety Center); PIN scrambling (Security); LTE-only (Mobile network); Contact/Storage Scopes (app list) — the GrapheneOS fragments are only reachable via non-exported `SubSettings`
  - Each entry verified by launching from Tang; `ActivityNotFound`/`SecurityException` → fallback to parent
- [ ] Sandboxed Google Play awareness: detect apps needing Play (FCM `c2dm.RECEIVE` permission, `com.google.android.gms.version` metadata, Play Store installer); searchable ("play", "google", "gms", "push"); marker in results/menu; flag "needs Play (not installed in this profile)"
- [ ] **Call recordings** (design: "GrapheneOS call recordings" row). The GrapheneOS Phone app records to MediaStore audio under `Recordings/CallRecordings/` as `CallRecord_yyyyMMdd-HHmmss_‹number›.m4a|.amr` and has no recordings browser or API, so Tang reads the files:
  - [ ] Access: folder grant via `ACTION_OPEN_DOCUMENT_TREE` (recommended) or `READ_MEDIA_AUDIO`; skip rows still `IS_PENDING`; check how GrapheneOS Storage Scopes interacts on device
  - [ ] First-run access screen: "Grant this folder only" (recommended) vs "Allow all audio" cards, optional "Show contact names" / "Show call direction" toggles requesting their permission on enable, legal note, "Choose folder…"
  - [ ] Metadata: time + number parsed from the file name, duration/size from MediaStore; optional contact names (`PhoneLookup`, `READ_CONTACTS`); optional direction by matching `CallLog` (`READ_CALL_LOG`), hidden when not granted
  - [ ] Screen: grouped by day, filters (All · Contacts · Unknown · Long), search by name / number / note; inline player (waveform scrub, 1× / 1.5× / 2×, Share, Open in…, Note, Delete)
  - [ ] List header "N recordings · size · folder" with ⋮ (Storage & cleanup, access); rows: play, name or number ("not in contacts"), direction glyph, time, duration and size; `.wav` accepted alongside `.m4a`/`.amr`
  - [ ] Delete / cleanup only through `MediaStore.createTrashRequest` / `createDeleteRequest` (Android's own confirmation, trash recoverable for 30 days); storage breakdown and review sets (older than 90 days, short unknown calls); never deletes silently or on a schedule
  - [ ] Multi-select: ✕ + "N selected" + size, checkboxes, bottom bar Share · Move to trash (one trash request). Storage & cleanup: stacked bar Contacts / Unknown / Older than 90 days, review sets incl. "Duplicates (same call, two formats)", optional review reminder shown only while Tang is open (no alarm), link to the Phone app's recording settings
  - [ ] Results in main search ("call recording · 4:12 · today") and a "Call recordings" entry; link to the Phone app's recording settings if an exported entry point exists (unverified)
  - [ ] One-line legal reminder (laws differ; GrapheneOS leaves informing the other party to the user)
- [ ] Profiles & Private Space:
  - [x] profile filter in search (`work`, `private` match the Profile keyword source; no chip)
  - [ ] lock / unlock Private Space from search (`UserManager.requestQuietModeEnabled` — allowed for the default launcher [Likely])
  - [ ] "End session" shortcut for secondary users — [Guessing] may need privileges; fall back to opening the system user switcher
- [ ] Network / Sensors permission state (design: `design/Tang.figcraft` → "Long-press tabs v2"):
  - [ ] Bridge: per-app `checkPermission(INTERNET)` and GrapheneOS `OTHER_SENSORS`, plus Camera / Microphone / Location grant state (Location: allowed vs while-in-use)
  - [ ] Results row: wifi-off marker at the right edge for apps without Network (space reserved before the reason is drawn)
  - [ ] Long-press popup **Permissions tab** (shield icon): one 40 dp row (48 dp hit area) per permission with a state switch; tapping a switch opens the app's permission page (`ACTION_APPLICATION_DETAILS_SETTINGS` — no public per-permission deep link), footer "Tap a switch → its system page." Tang never flips the toggle itself
  - [ ] Searchable: `offline` lists apps without Network, `no sensors` apps without Sensors
  - [ ] Permissions tab rows: optional one-line `text_dim` sublabel ("GrapheneOS", "while in use", "Contact Scopes: N selected"); list also covers Nearby devices, Notifications and Contacts and scrolls under the 3.7 overflow rules

**Exit (3.6):** every catalog entry launches from Tang on the 10a or falls back to its parent (logged list, 0 crashes); `offline` returns exactly the apps whose Network is off.

## Phase 3.7 — Retro design system (`tang-ui`)
**Goal:** one look across every surface, derived from the wallpaper. Source of truth: `design/Tang.figcraft` (FigCraft; the "Retro Stripe" palette, home, drawer, popup, density and folder storyboards). Every colour comes from the active theme roles (`bg`, `surface`, `text`, `text_dim`, `accent`, `highlight`, `muted`), never hard-coded.
- [x] `crates/ui` (`tang-ui`): `card` (2 dp `text` outline, 4 dp blur-free `accent` shadow, radius 20), `search_pill` (no outline, `accent` shadow, radius 24), `letter_tile` (no outline, 2 dp `text` shadow, radius 12), `tag` (1 dp `accent` border, radius 14), `hard_shadow`
- [ ] Move the popup's row, round button, glyphs and notch from `crates/app/src/popup.rs` into `tang-ui` so the drawer, folders and settings reuse them
- [x] Search pill inverted (`text` fill, `bg` label; hint at 72 %); 48 dp body, radius 24, text 16 starting 16 dp in; keyboard toggle with no outline
- [x] Mode key names the mode a tap switches to: keyboard glyph only while typing in T9, the word "T9" only while typing letters; the key ends 20 dp from the right edge with a 48 dp tall hit area
- [x] Search pill motion (`tang_ui::animated_search_pill`, tuned in `cargo run -p preview`, `PREVIEW_DEMO=1` loops it): focus lifts the body 4 dp up-left so the shadow doubles to 8 dp, and a 2 dp accent ring wraps body + shadow (2 dp gap at the top-left, flush with the shadow at the bottom-right; it follows the lift, presses and head shake, and fades on blur), plus a caret before the hint; each key presses 2 dp into the shadow on a bouncy spring; no match waits a 192 ms beat, then shakes its head (±16 dp peak, 1.5 swings over 768 ms, eased in and decaying); launch presses 4 dp; mode key slides up 4 dp and fades in over 160 ms. Typing: each new character pops up 6 dp and fades in on the press spring (timed from the caller's per-character `typed_at`, so earlier characters never replay); the caret is a noodle of ten 2 dp slices that slides to its new x bottom-first with the top trailing 64 ms behind, then straightens (slices bridge to each other, so long moves stay one line; the first character starts from the empty-state caret in the padding, and backspacing to empty slides it back); it stays solid while typing and blinks after ~0.5 s idle. Typed text and placeholder share one left edge (`pill_label`; the empty-state caret sits in the padding). One-shots run under 400 ms except the head shake; all respect reduce motion (`PREVIEW_REDUCE_MOTION=1`: only end states render, checked by capture). Desktop-verified (frame capture); used by `crates/app` (Android build checked, not yet run on the phone). The app's margins give back the pill's reserved room (`pill::RESERVED_*`), so the body keeps its 16 dp side margins and SEARCH_MT / SEARCH_H / SEARCH_MB geometry. One pill for search and the drawer filter: it is drawn above the drawer at min(rest, the sheet's pill slot), so the rising sheet catches it and carries it to the top; the hint becomes "Filter apps…"; the query carries over both ways (one `query`; closing the drawer keeps it); swipe up on the pill opens the drawer (desktop-verified in the preview with Ctrl+D / the demo; app compiles, not yet run on the phone). Dock: 16 dp above (`DOCK_PAD_TOP`) and 16 dp from the dock icons to the pill body (`DOCK_PAD_BOTTOM` 8 + SEARCH_MT 8) — built by the design session (9f137e9 … 223f28d), shared by home and drawer on main (e21d0b9)
- [ ] Search pill states from the design (Components → Search pill): Loading (progress bar inside the pill), Error (accent2 ring + icon + retry text), Disabled, Read-only
- [x] Results list condensed: 48 dp rows, 32 dp icons, H4 (16) names; pressed row = `muted` fill, no outline; letter tiles without outline
- [x] Long-press popup, Pixel-style: anchored card with notch, header, Open + up to 4 shortcuts, divider, round 36 dp action buttons (Info / Hide / Uninstall); only the rows list scrolls so actions never clip; width min(256, screen − 32) dp, 40 dp visual rows / 48 dp hit area
- [x] Device-verified on the 10a with the combined build (b3b91c2): menu, shortcuts, App info / Hide / Uninstall, T9 keypad
- [ ] Bundle the fonts (OFL): Shrikhand (wordmark), Righteous (labels), DM Mono (body) — GPUI font loading on Android. Shrikhand bundled and loaded (ac4239a); Righteous and DM Mono not yet
- [x] Size rule: every size (type, spacing, radius, stroke, icon, row) is a power of two or the sum of two (2, 4, 6, 8, 10, 12, 16, 18, 20, 24, 32, 36, 40, 48, 64…). Applied on main (b368a10) and to the Phase 4 UI (01096af)
- [x] Rem sizing: 1 rem = 16 dp × the system font size (`Configuration.fontScale`, read on start and resume via `LauncherBridge.fontScale`; `window.set_rem_size(tang_ui::rem_size())` every frame). Every font size is a rem (`tang_ui::rem(n)` = n / 16), glyph text included (badge arrow and scrub bubble letter grow with their circles; stepper ± and back arrow inside fixed 48 dp targets); the wordmark follows the font scale too, capped so "Tang" still fits the screen width, and its region (`wordmark_h`, `Geo.wordmark_h`) grows with it. Desktop-verified at 1× and 2× (`PREVIEW_FONT_SCALE`); app compiles, not yet run on the phone
- [x] App labels as the GrapheneOS launcher: plain text, no chip, P (12) in rems, with a soft `bg` copy 1 dp below-right for legibility (`tang_ui::label_text`); the label row height and the label fit test (full name → first word → none) scale with the font size
- [ ] Type ramp (7 styles): H1 Shrikhand 34 · H2 Righteous 24 · H3 Righteous 18 · H4 Righteous 16 · P DM Mono 12 · Details DM Mono 10 · Label DM Mono 9 (caps, +20 %); the wordmark is a widget asset (80), not a text style
- [x] Light/dark from the wallpaper's luminance (a near-black wallpaper currently yields a light theme; outlines vanish) — implemented on branch `wallpaper-derived` (eb6b4bc, 26b9029: `palette_mode = "wallpaper"`, per-role hues from WallpaperColors), merged into main (9ff4ce2)
- [ ] Match highlight colour readable on `surface` in both modes
- [ ] Popup icon tabs: bolt = Actions, shield = Permissions (Permissions content lands with 3.6); card height = the taller tab, so switching never moves it
- [ ] Overflow rules everywhere:
  - [ ] Grid labels (home, drawer, folder card): full name → first word → none, never an ellipsis. Popup rows and titles may ellipsize; shortcut labels are currently cut by a character-count estimate (`display_label`), replace with measured width
  - [ ] Popup: header / tabs / footer pinned, list scrolls with bottom fade + thumb; above the anchor, else below, else capped on the larger side
  - [ ] Popup scrim: `bg` at ~55 % over the whole screen except the anchor (pressed result row band, or the pressed home/dock icon redrawn above the scrim next to the notch); tapping the scrim closes the popup
  - [ ] Popup placed below the anchor: notch moves to the top edge pointing up; a capped popup is never shorter than one list row plus the footer
  - [ ] Results: reason drops before the name is cut; long query clips at its start so the caret stays visible
  - [ ] Results card overflow: card stays anchored to the pill, scrolls, and shows a top fade when more rows sit above
- [ ] Touch targets ≥ 48 dp even where the visual row is 40 dp — known short: keyboard toggle, 36 dp round action buttons
- [ ] Every icon-only control has a `contentDescription` (the action buttons' labels already exist in code, unused)
- [ ] Uninstall / Hide polish:
  - [x] Uninstall hidden for system apps (`menu::menu_items`, `MenuFacts.system`), confirmed by the system `ACTION_DELETE` dialog
  - [x] Hide = hide from Tang search (`search.hidden`)
  - [ ] "Uninstall updates" for updated system apps
  - [x] Unhide from Home settings → Hidden apps (Phase 4, a809b1c)

**Exit (3.7):** screenshots of results, popup (both tabs) and pill at font scale 1.0 and 2.0 in light and dark: no clipped grid label, no target < 48 dp in the layout inspector, every icon-only control announced by TalkBack.

## Phase 4 — Pixel shell
**Goal:** the familiar home screen, in the Tang style. Design: `design/Tang.figcraft` → "Phase 4 — Pixel shell (after review)", "Icon density", "Desktop density".

**Status (2026-11-24, branch `claude/phase-4-implementation-24d110`):** built and on the 10a (bde221f, combined with Phase 3). Device-checked by `scripts/phase4-check.sh` + screenshots: home/dock seeding, wordmark, drawer open (top, suggestions row) / Back / HOME close, long-press drag → Confirm, home menu, swipe-down shade, no panic; Phase 3 session confirmed paused-profile dimming on tiles and the tile-anchored popup; first tap after lock/wake opens the keyboard (1 trial). Device bugs found and fixed: render-thread panic from `request_animation_frame` in event handlers (crash-loop guard caught it), drawer fling scrolling the grid, popup anchored to the left edge on tiles, home rows shrinking under the IME. Also device-checked by hand over adb (10:22–10:25): rail scrub (bubble + jump to section), drop bar (Remove · App info · Uninstall, hover highlight), full-dock swap outline, icon shape picker (Teardrop applied, System restored), Home settings Grid columns stepper to 12 (Fit) with reflow, dense preview bubble sliding Kraken → Robinhood and cancel without launch; drawer now always opens at the top. Exit gate (7 days as default home) starts with this build.
- Built: `layout.toml` schema 1 + migration + read-only future schema + one-time seeding from usage (fcd278f, ac4239a); home grid, dock, label chips, Shrikhand wordmark (ffca762, ac4239a, fa0948b); HOME contract with per-step tests in `launcher_core::shell` (fcd278f); long-press → drag on home, dock, results and drawer with drop rules, target outline and CONFIRM / REJECT (fa0948b, 52a16d8; dock gap opens while hovering, 186cb18); drawer sheet, spring, filter pill (name + T9), A–Z grid, rail + gesture exclusion, bottom fade, empty state with web search (bf2c872, 106c772); long-press home menu and Home settings incl. columns confirm sheet, dock density, toggles, ROLE_HOME, Hidden apps / Unhide (a809b1c); crash-loop guard (58f0ce9); dense-grid preview bubble on home and in the drawer (ba8f7c2, ba6d027); reduce motion (9c484f0); GPUI's recogniser uses ViewConfiguration's long-press timeout, touch slop and fling velocity via a vendored gpui-mobile patch (9025d4e); results card scrolls inside itself (3d99f43); shortcuts pin by long-press + drag out of the popup, `cells` gain `shortcut = {app, id, label}` (a646b92)
- Not done: popup icon tabs (on the Phase 3 branch with the Permissions tab). HOME-contract tests live in `launcher_core::shell` (the app crate is Android-only)

**Home**
- [x] One page (no dots). Top region = a stack of [wordmark] → [glance, Phase 6] → [workspace bar, Phase 5]; each part optional, the stack collapses upward when one is removed; until the Phase 6 widget host exists the wordmark is a static region (fallback font until 3.7 bundles Shrikhand) — the grid now runs from the status bar to the dock and the Tang wordmark is a widget in its top rows: long-press → Edit text (typed in place, Shrikhand in the theme's text / surface / accent layers, shrinks to fit) · Size 1·2·3 rows · Remove; "Add Tang wordmark" heads the home menu while it's removed (no widget host yet; Phase 6 generalises it)
- [x] Grid rows = floor((dock top − top-region bottom) / cell height), recomputed when the top region changes; a removed widget never moves pinned apps (cells that would no longer fit go through the reflow confirm); "home full" = all those cells used — pins that stop fitting take free cells, else the confirm sheet (db74b7f); the wordmark and app widgets take the top rows (648cf67, d4af36e)
- [x] Home grid fills upward from the dock (Pixel-style): the last used row sits directly above the top dock row and partly filled pages leave the wallpaper empty under the top region (db74b7f)
- [x] Home grid labels on a small `surface` chip so they read on any wallpaper; label rule from 3.7
- [x] Home search unchanged: typing in the home pill shows today's ranked results card (reasons, shortcuts, web, T9, usage); the dock slides away while typing so results grow straight up from the pill
- [x] Decide on contact results in home search (mock shows "‹name› · contact" rows): add a `READ_CONTACTS`-gated contacts source with its own min query length, or drop the row from the design — decided: dropped from Phase 4; contacts come with "Search beyond apps" in Phase 4.6
- [x] Long-press empty home opens the **home menu** (owned here, items appended by later phases): Phase 4 → Home settings · Wallpaper & theme; Phase 5 → Edit workspaces; Phase 6 → Add At a Glance · Add Tang wordmark (listed first). Final order: Add At a Glance · Add Tang wordmark · Wallpaper & theme · Edit workspaces · Home settings. Home settings lists Hidden apps (unhide = remove from `search.hidden`). Phase 8 only merges these pages into one searchable screen — shipped as Wallpaper & style · Icon shape · Home settings (48b2c29)

**Dock**
- [x] No background, no labels: icons sit on the wallpaper with their `hard_shadow`; a thin divider above the top dock row marks the dock — built without shadow or divider at the user's request (fa0948b)
- [x] Small `text` chevron (~55 % opacity) centred just above the top dock row hints that swiping up opens the drawer; hidden when "Swipe up opens drawer" is off (db74b7f)
- [x] Dock rows stack upward from the search pill (the dock sits directly above it); each row holds **icons per row** apps; the home grid ends above the top dock row
- [x] Own density, independent of the grid: **icons per row** 3 … Fit (default 5) and **rows** 1–3 (default 1); icon = clamp(slot − 8, 24, 56) dp — clamp now 24–48 dp under the size rule (01096af)
- [x] Lowering dock icons/rows moves the rightmost dock apps (last row first) to the first free home cells in reading order; if home is full the change is refused with a message. Raising adds empty slots to drop into

**Grid density**
- [x] **Grid columns** 4 … Fit for home and drawer; Fit = floor((width − 24) / (24 dp min icon + 6 dp gap)) (≈ 12 on 412 dp); icon = cell width − gap (gap 10 dp up to 6 columns, 6 dp above), clamped 24–48 dp — 10 dp gap up to 6 columns, 6 dp above (db74b7f)
- [x] Labels decided per app while **cell width** ≥ 40 dp (full → first word → none); all hidden below that
- [x] Dense grids: whole cell is the hit target; press-and-hold shows a preview bubble (icon + full name) above the finger, sliding moves between apps (`CLOCK_TICK`), lift opens
  - [x] Preview visuals: 2 dp `accent` ring on the pressed cell, soft `bg` dim (home only), `text`-filled bubble with pointer kept 12 dp inside the screen edges; holding still past the long-press timeout opens the popup instead of launching on lift (cdd9eb0)
- [x] Changing columns reflows pinned apps in reading order; nothing is dropped. If some no longer fit, a confirm sheet lists them ("Unpin N apps? They stay in the drawer"); Cancel restores the previous column count

**Drawer**
- [x] Swipe-up sheet that starts only above the system gesture insets (`WindowInsets` mandatory/system gestures); tracks 1:1, then a spring (stiffness ≈ 400, damping ≈ 0.8) seeded with the release velocity; open on fling (ViewConfiguration scaled fling velocity) or > 40 %
- [x] Closes on swipe down, Back, or a new HOME intent (also closes any popup)
- [x] Sheet chrome: radius-28 `surface` sheet with 2 dp `text` outline, 36×4 dp `text_dim` drag handle, `bg` scrim over home deepening as it opens (~30 % mid-swipe → 40 % open); the spring may overshoot the open position by ≤ ~24 dp before settling (checked with a slowed animator scale) — radius 24, not 28 (size rule)
- [x] Grid follows **Grid columns**. Same pill component as home, but **filter-only**: filters the grid by app name (T9 too), Enter opens the first match; empty state "No apps match" + "Search the web"
- [x] While a drawer filter is active: one-line `text_dim` footer "Filtering N apps by name · Enter opens the first", section letters hidden; empty state adds "Check T9 mode, or search the web for it." above a "Search the web ↗" button
- [x] Alphabetical grid with a section letter at the first app of each letter; A–Z rail in its own 32 dp gutter with a gesture-exclusion rect; scrub bubble; smooth bottom fade
- [x] No folders in the drawer

**HOME press contract** (extended by Phase 5)
- [x] On a new HOME intent, in order: (1) close popup, folder card, drawer, feed; (2) clear the query; (3) switch to the default workspace (Phase 5, animated); (4) keyboard hidden — unless Search-first is on, then shown with the Frequent row. HOME while already in that state is a no-op. One test per step in `crates/app` — tests live in `launcher_core::shell` (the app crate is Android-only)

**Long-press → drag**
- [x] One state machine on home, dock and drawer icons: after `ViewConfiguration.getLongPressTimeout()` the popup opens (`LONG_PRESS`); moving past the scaled touch slop closes it and lifts the icon
- [x] Drag from the drawer: once the icon lifts, the drawer sheet slides down so home and dock become drop targets; the nearest free home cell shows an accent ring under the finger; drop → `CONFIRM`
- [ ] Same `tang-ui` popup (icon tabs, overflow rules from 3.7) on home, dock and drawer icons; above the anchor, else below — built except icon tabs (wait on 3.7)
- [x] Shortcuts via `LauncherApps.getShortcuts` only when `hasShortcutHostPermission()` (Tang is default home); otherwise only Open. Drag a shortcut to pin it to home
- [x] Shortcut rows show a 6-dot drag handle at the right edge (label ellipsizes before it); dragging from it pins the shortcut
- [x] Drop rules: dock with room → a gap opens, `CONFIRM`; full dock → the slot under the finger highlights and swaps, the displaced app goes to the drag source (or nearest free home cell); home → nearest free cell; home full or outside → `REJECT`, spring back
- [x] Drag visuals: lifted icon 64 dp with `accent` hard shadow and soft ground shadow; source cell keeps a `text_dim` outline (accent when a swap lands there); dock gap = accent-outlined empty slot; swap target = accent ring; a small `text` hint pill above the dock states the outcome ("Drop to add ‹app› to the dock", "Dock full · swap with ‹app›", "‹app› lands here", "Home is full")

**Haptics**
- [x] `performHapticFeedback` on the GPUI view: `CLOCK_TICK` (rail letter, drawer snap, dense preview), `LONG_PRESS` (popup / lift), `CONFIRM` / `REJECT` on API 30+ (fallback `VIRTUAL_KEY` / `LONG_PRESS`); follows the system touch-feedback setting

**Settings & default home**
- [x] Home settings: grid columns, dock icons per row, dock rows, haptics, swipe-up drawer, A–Z rail, "Set Tang as default home" (`RoleManager.ROLE_HOME`, API 29+)
  - [x] Controls: Grid columns and Dock icons per row are stepped sliders (tick per value, value in `accent`, end labels min and "Fit (N)", one-line hint); Dock rows is a 1·2·3 segmented control; a live mini-home PREVIEW (grid + dock rows) updates while dragging — device-checked after fixing hover routing and post-release momentum (d008324)
- [x] Persist layout in `layout.toml` (machine-written, atomic, `schema = 1`): `[[workspace]] id, name, order, default, theme = "‹bundle›"|"default"`, `cells = [{row, col, app|folder}]`; `[dock] icons_per_row, rows, slots = [app|folder]`; `[[folder]] id, name, apps` referenced by id — dock folders are global, home folders belong to their workspace. Migration test: no file → one workspace "Home" with today's pins; an unknown future `schema` loads read-only
- [x] Crash-loop guard falls back to a plain app list
- [x] Reduce motion: animator duration scale 0 → springs and slides jump to their end state

**Exit:** 7 consecutive days as default home on the 10a with zero reverts and zero crash-loop-guard fallbacks (logcat `tang`); every item above device-checked and noted with its commit.

## Phase 4.6 — Pixel Launcher parity
**Goal:** Tang works feature-for-feature like Pixel Launcher wherever a third-party launcher can. Built on the Phase 4 branch: drop bar while dragging (Remove · App info · Uninstall), icon shape (System · Circle · Squircle · Rounded · Square · Teardrop) from long-press home and Home settings, "Wallpaper & style", swipe down on home for the notification shade, "Add new apps to Home screen", suggested-apps row atop the drawer.

Still to build:
- [ ] Accept `LauncherApps.PinItemRequest` (apps / Chrome "Add to Home screen" asking to pin a shortcut) — confirm sheet, then place like a drop
- [ ] Notification dots (NotificationListenerService, user grants access) on home, dock and drawer icons; long-press shows the notification in the popup
- [ ] Work profile: Personal / Work tabs in the drawer, "Pause work apps" toggle (`UserManager.requestQuietModeEnabled`); private space section (Android 15) with lock
- [ ] "Pause app" in the long-press popup (Digital Wellbeing intent where available)
- [x] Android app widgets: Tang hosts any AppWidget (AppWidgetHost; bind dialog + configure activity), stacked under the wordmark in the top rows, full grid width, 1–4 rows; picker from long-press home → Widgets; long-press a widget → Size · Remove. Decided: Tang hosts Android widgets as well as its own. Device-checked on the 10a: bind dialog, Digital clock placed and live, long-press menu, resize (min height from the provider), remove frees the id, survives a restart
- [ ] Free placement of app widgets anywhere in the grid with column spans and drag-to-resize handles (today: full-width stack in the top region); popup "Widgets" entry on apps that provide widgets; widget previews in the picker
- [ ] Suggestions in the dock / home (Pixel "Suggestions on Home screen"), from Tang's usage model only
- [ ] Allow Home screen rotation toggle
- [ ] Search beyond apps: contacts, device settings, web suggestions (fold into Phase 8)
- [ ] Themed (monochrome) icons → Phase 6 icon theming; At a Glance → Phase 6; Discover feed → Phase 7; folders → Phase 4.5

Not possible for a third-party launcher (documented, not planned): recents / overview and the gesture-nav home animation (QuickStep is the system launcher's), and Pixel's multi-page home with dots (Tang keeps one page by design; Phase 5 workspaces replace pages).

## Phase 4.5 — Folders
**Design:** `design/Tang.figcraft` → "Folders".
- [ ] On home and dock only; the drawer stays a flat alphabetical list (searchable, filterable). Create by holding a dragged app over another ~300 ms (accent ring, `CLOCK_TICK`); dropping on a folder adds to it
- [ ] While dragging over an app: source cell keeps a dim outline placeholder and a hint pill "Hold over ‹app› to make a folder" shows until the ring appears
- [ ] Tile: outlined `surface` tile; ≥ 40 dp shows a 2×2 preview, smaller shows the initial + app-count badge; label rule applies
- [ ] Open: centred card over a scrim; one-line title with rename pencil; columns follow the grid (max 6); 4 rows visible, then scroll with fade + thumb
- [ ] Rename in place: pencil (or popup Rename) turns the title into a `muted` field with 2 dp `accent` border and caret, IME opens; Enter / tap outside saves, empty reverts. Folders over 4 rows show "‹N› apps · scroll for more" under the card
- [ ] Drag apps out of the card onto home/dock; card closes when the finger leaves it
- [ ] Inside the card: same icon rules and label rule as home, but labels are drawn plain (the card is already a `surface`, no chip); folder tiles take the icon size of their grid or dock
- [ ] Long-press: Open, Rename, Ungroup (apps return to free home cells), Remove folder… (confirms; apps go to the drawer only)
  - [ ] Popup header "FOLDER · ‹name› · ‹N› APPS"; each row has its glyph (open, pencil, 2×2 ungroup, trash); Remove folder… drawn in `accent`; folder tile stays above the scrim; `LONG_PRESS` haptic
- [ ] A folder left with one app dissolves into it
- [ ] Home search finds apps inside folders with reason "in ‹folder›"; drawer filter ignores folders
- [ ] Default name from the apps' shared category, else "Folder"

**Exit:** ≥ 3 folders used daily for 7 days; a scripted test changes columns 4→12→4 and dock 5→3→5 and asserts the set of pinned apps (including folder contents) is unchanged.

## Phase 5 — Omarchy layer
**Goal:** what makes it this launcher and not a Pixel clone. Design: `design/Tang.figcraft` → "Phase 5 — Omarchy layer".

**Workspaces**
- [ ] Named home grids (Work / Home / Play…), switched only through the **workspace bar** (name chips under the wordmark) — no sideways swipe between workspaces; horizontal swipes stay free for the −1 feed (Phase 7, reachable from any workspace)
- [ ] Tapping a chip plays a slide animation (outgoing page slides out, incoming slides in from the chip's side, ~250 ms, honours reduce-motion); `CLOCK_TICK` on switch; HOME returns to the default workspace; `>ws` switches with the same animation
- [ ] Workspace bar look: name chips on one centred `surface` capsule (~90 % opacity) under the wordmark; current chip inverted (`text` fill, `bg` label), others plain `text`; chips follow the 3.7 label rule
- [ ] Dock, wordmark and search shared; home cells and folders per workspace (schema from Phase 4); an app may be pinned in several workspaces
- [ ] Drag across workspaces: hold a dragged icon over a workspace chip ~400 ms to switch to it (chip highlights, `CLOCK_TICK`), then drop on that page
- [ ] Edit mode (long-press empty home → Edit workspaces): add, rename, reorder by drag, set default, delete (its apps return to the drawer, after confirm)
- [ ] Edit-mode cards: mini preview of the workspace's home icons, name + 'default' tag, 'Theme ▾' pill with bg/accent/accent2 swatches and 'Icons: tinted/original' under it; the default workspace has no trash until another is default; '+ New workspace' at the end

**Theme bundles** (Omarchy-style: a theme sets colours, wallpaper and icons) — design: "Theme bundles" row
- [ ] Bundle = theme dir: `colors.toml` + `backgrounds/` (one or more images) + icon style (`original` · `tinted` · `pack:‹id›`); bundled: Retro Stripe set, Outrun, Omarchy themes (Tokyo Night, Catppuccin, Gruvbox, Everforest, Nord, Rosé Pine Dawn); user bundles in the themes dir
- [ ] "Wallpaper (auto)" stays the default: no image, colours derived from the system wallpaper (3.5)
- [ ] Retro Stripe bundle from `design/Tang.figcraft`: six backgrounds (Memphis, Chevron, Topo, Waves, Ribbon, Band) rendered at screen size and cycled with `>theme next`; one `colors.toml` per background built from the nine-colour palette (cream, paper, navy, steel, teal, peach, orange, red, crimson), dark only for Topo, each passing the WCAG AA check
- [ ] Config: `theme = "‹bundle id›"` names the default bundle (`"wallpaper"` = Wallpaper (auto)); per-workspace overrides live in `layout.toml`. `palette_mode` and luminance-based light/dark apply only to Wallpaper (auto); a fixed bundle uses its `colors.toml` mode. Old configs keep working (test)
- [ ] Tang draws the bundle's wallpaper itself behind its surface (decode once, cached at screen size); the system wallpaper is untouched, so switching is instant and other apps' Material You colours don't churn
- [ ] Bundles without `backgrounds/` (stock Omarchy palettes) get a generated wallpaper from their palette (layered ridges in surface/muted/accent2/accent + `highlight` sun), so every bundle has a thumbnail
- [ ] Optional "Also set as system wallpaper" for the default workspace's background (`WallpaperManager`, home and/or lock, on demand) — never on workspace switches
- [ ] Cycle a bundle's backgrounds (`>theme next`, or long-press that bundle's card in the picker; only bundles with more than one background), like Omarchy's background cycling
- [ ] Picker: bottom sheet of live preview cards (wallpaper thumbnail, swatches, icon-style chip) in order Wallpaper (auto, default) · Retro Stripe · Outrun · Omarchy themes · user themes · Import…; selection applies instantly
- [ ] Picker card = thumbnail, 4 swatches (accent, accent2, muted, highlight), icon-style chip, name and one-line subtitle (wallpaper kind · icon style); current bundle outlined in `accent`; sheet subtitle "Colours, wallpaper and icons together"
- [ ] Import an Omarchy theme folder via SAF: `colors.toml` validated and WCAG-adjusted, backgrounds copied, icon style defaults to tinted

**Per-workspace themes**
- [ ] Each workspace picks a bundle or "Same as default" (edit mode shows thumbnail + "Theme ▾")
- [ ] Switching: during the slide animation each page's wallpaper moves with its page; shared chrome (chips, dock, search) cross-fades between the two themes; popups/drawer use the current workspace's theme
- [ ] Shared chrome (workspace bar, dock icons, search pill) renders in the current workspace's bundle including its icon style (a `tinted` Work workspace shows tinted dock icons)

**Search-first mode**
- [ ] Toggle: on HOME / resume the keyboard opens, the dock hides and a Frequent row sits above the pill; HOME does not dismiss it while the toggle is on; Back hides it for the rest of the visit
- [ ] Frequent row = one `tang-ui` card with the top 5 apps by frecency (icons only, 'FREQUENT' caption), tap launches; the Search-first toggle lives in Home settings

**Command palette**
- [ ] `>` (ABC) or a leading `#` (T9 pad) in the **home** pill switches to commands; the drawer pill never runs commands
- [ ] Commands: `>theme ‹name›`, `>settings ‹page›` (reuses the Phase 3.6 Settings catalog), `>ws ‹n | name›`, `>dock ‹n›`, `>cols ‹n›`; rows show command, description and theme swatches
- [ ] Palette rows: '>' alone lists all commands with descriptions; arguments filter live candidates (`>theme to` → matching bundles with swatches); first row highlighted (`muted` fill) and Enter runs it
- [ ] Unknown command → "No command" row + "Search for it instead"

**Exit:** switch theme with home, drawer, popup and a folder card open → colours, wallpaper and icons change in one frame (no mixed frame in a Perfetto capture), no restart; a themed workspace switch drops ≤ 2 frames at 120 Hz (`dumpsys gfxinfo`); workspaces (names, order, cells, folders, themes) survive `adb reboot`.

## Phase 6 — At a Glance + icon theming
**Design:** `design/Tang.figcraft` → "Phase 6 — At a Glance + icon theming".
- [ ] Launcher-native widget host (alongside Android AppWidgets, which Tang already hosts — Phase 4.6): place / remove / re-add from the home edit menu (long-press empty home: Add At a Glance · Add Tang wordmark · Wallpaper & theme · Edit workspaces · Home settings); recoloured by the theme; replaces the Phase 4 static wordmark region
  - [ ] Home menu 'Add: …' rows (+ glyph) appear only for widgets currently removed; with both placed the menu starts at Wallpaper & theme
- [ ] **Tang wordmark widget** (Shrikhand, stacked shadow layers = `accent` / second accent / `muted` / `text`); results card slides over it
- [ ] **Glance**, modelled on Google's At a Glance: plain text on the wallpaper (no chips, no card), left-aligned under the wordmark
  - [ ] Line 1 (headline, H2 · 24): the date, or an upcoming event within 1 h ("Standup in 25 min"); weather inline after a divider ("☁ 14°")
  - [ ] Line 2 (P · 12, quiet): event time/place, next alarm within 12 h, battery only when low or charging ("Charging · 64 % · full by 15:10")
  - [ ] Each line one line with ellipsis; nothing wraps; with nothing to say, just the date (+ weather)
  - [ ] Just text and a few icons — no background, card or gradient; a thin `bg` text shadow is the only legibility aid
- [ ] Taps: date → calendar app; event → that event (`CalendarContract` URI); battery → battery settings; alarm → clock app; weather → details sheet
- [ ] Long-press glance → Glance settings · Weather… · Remove glance; `glance = false` in config hides it
  - [ ] Long-press feedback: `LONG_PRESS` haptic, home under a scrim, `accent` ring on the glance, menu anchored below it (caret, 'AT A GLANCE' header, glyph per row, Remove glance in `accent` with trash glyph)
- [ ] Updates only while home is visible: `ACTION_TIME_TICK`; CalendarProvider `ContentObserver` (`READ_CALENDAR`, requested on first enable); `AlarmManager.getNextAlarmClock()` + `NEXT_ALARM_CLOCK_CHANGED`; battery from sticky `ACTION_BATTERY_CHANGED` on resume + broadcast while visible; nothing when the screen is off
- [ ] Weather (opt-in sheet, off by default): typed city (no GPS), Open-Meteo (keyless, only lat/lon/units sent), WorkManager every 2 h on charging/unmetered, cached; stale values show their age
  - [ ] Opt-in sheet rows: Location (typed city, resolved to lat/lon once; only coordinates sent), Provider (Open-Meteo ▾), Refresh (default 2 h, charging/unmetered), Units (°C / °F); buttons Not now · Turn on; nothing fetched before Turn on
- [ ] Icon styles used by bundles (Phase 5): `original`; `tinted` = adaptive icon's monochrome layer (API 33) on a `surface` tile in `accent`, letter-glyph fallback
- [ ] Icon packs (`pack:‹id›`): installed ADW/Nova appfilter packs listed with coverage (e.g. 41 / 48 apps); uncovered apps fall back to `tinted`, marked with a dot
- [ ] Icons picker (bottom sheet): rows Original · Tinted · each installed pack, each with a 3-icon live preview and one-line description; packs show a coverage bar (41 / 48), Tinted shows the share of apps with a monochrome layer; selected row in `accent`; applies instantly to the current bundle

**Exit:** over 24 h with the glance and weather on, `dumpsys batterystats` shows 0 Tang wakeup alarms and 0 wake locks while the screen is off, and WorkManager runs only while charging + unmetered (`dumpsys jobscheduler`).

## Phase 7 — Feed: RSS reader on the −1 screen
**Goal:** a right swipe from any workspace (where Pixel shows Google Discover) opens your own RSS/Atom feed. Workspaces themselves never swipe; the −1 page is the only horizontal target. No Google, no accounts, no tracking.
**Design:** `design/Tang.figcraft` → "Phase 7 — Feed (−1 page)" (13 frames: Discover-style page, swipe-in, long-press, reader, add menu, add by URL, curated lists, list detail, add list from Git, manage, states, spec). Reuse `tang-ui` cards, rows and popup glyphs, no new primitives

**Core (`feed` crate, desktop-testable)**
- [ ] Subscriptions, parse RSS/Atom/JSON Feed with `feed-rs`; dedupe by GUID, then link, then title+date hash
- [ ] Store: SQLite (`rusqlite`, bundled) for items + read/unread state; subscriptions/tags mirrored in TOML so config export (Phase 8) carries them; retention cap (default 500 items/feed or 30 days, read items pruned first)
- [ ] OPML import/export (OPML outline groups ↔ tags); round-trip test: import → export is byte-equivalent outline structure
- [ ] Unit tests on a fixture set of ≥ 20 real-world feeds (malformed dates, relative links, missing GUIDs, HTML in titles)

**Network & battery** (same rules as the glance)
- [ ] HTTPS only (`ureq` + rustls, system CA store); HTTP feeds refused with a visible reason; fixed generic User-Agent, no cookies, no referrer, no analytics, no third-party proxies or favicon services
- [ ] Conditional GET (ETag/Last-Modified); per-feed exponential backoff (honour `Retry-After`/`ttl`, cap 24 h); 5 MB response cap; per-fetch timeout 15 s
- [ ] Refresh on −1 open (only feeds older than 15 min) + periodic WorkManager job (via Java shell) constrained to charging AND unmetered, ≥ 2 h interval; no alarms, no wake locks, no foreground service; never wakes the device otherwise
- [ ] Images: thumbnails fetched only on unmetered (or when the −1 page is open), cached on disk with a size cap (default 50 MB, LRU)

**−1 page UI** (Tang design system)
- [ ] Global page (one feed, outside workspaces), opened by a right swipe on empty home or the top region (wordmark, glance, workspace bar) — swipes that start on an icon belong to the drag / dense-preview state machine; left swipe / Back returns to the workspace you came from, HOME follows the HOME contract; respects reduce-motion
- [ ] Pinned header (wordmark-style title in Shrikhand, tag filter, refresh glyph, last-updated age in DM Mono) over a scrolling list
- [ ] Layout modelled on Pixel's Discover page: one large hero card (image on top, source · age, title) followed by compact cards (title left, thumbnail right, ⋮ menu); titles up to 3 lines in cards
- [ ] Item = `tang-ui` card: theme `surface` fill, 2 dp `text` outline, blur-free `accent` offset shadow; title in Righteous up to 3 lines in cards (ellipsis on the 3rd), one line elsewhere, source · age in DM Mono `text_dim`, optional thumbnail (fixed aspect, cropped); unread marked by an `accent` dot and `text` titles, read items in `text_dim`
- [ ] Colours follow the active workspace's theme bundle (`bg/surface/text/text_dim/accent/muted`); no hard-coded colours
- [ ] Pull-to-refresh; mark read on scroll past (toggleable) and on open; long-press item → popup (Mark unread · Open in browser · Share · Mute feed) using the existing popup overflow rules
- [ ] Empty / offline / error states as cards (no toasts): "No feeds — add one", "Offline · showing cached", per-feed error with last success age
- [ ] State cards have one action each: empty → "Add feeds", per-feed error → "Open feed settings" ("retrying with backoff"), offline → "Last refreshed N ago. Pull to retry"

**Ranking** — design: "Feed ranking: algorithms, tags, bring your own" row
- [ ] Algorithm picker in the feed header: **Latest** · **Unread first** · **Balanced** (max 3 in a row per feed) · **For you** · **Digest** (top 5 per tag, twice a day, shown as a card) · user rules files; choice stored per device, applies live
- [ ] Picker sheet "Sort your feed": row per algorithm with description, selected highlighted, "Edit" on For you and user rules/scripts, "+ New rules file · Import…" at the bottom, subtitle that scoring stays on the phone; feed header shows the entry point
- [ ] Signals, stored only in the local SQLite store: read ratio = visible reader time ÷ (words / 230 wpm), capped at 1; opened vs scrolled past; scroll depth; share; mute; "Show less like this"
- [ ] Personal reading speed: start from 230 wpm (a common average, not measured for you) and learn your own from articles you clearly finish (scrolled to the end, read ratio 0.6–1.5 at the current estimate); a running median, clamped 120–500 wpm, shown and resettable in feed settings; read ratio then uses your speed
- [ ] Tags: yours (weights −3 … +3, managed in "Your tags"), from the feed (`<category>`), and suggested by keyword extraction (YAKE / TF-IDF over your own library, no server); suggestions become yours only when you keep them (✓ / ✕ on the article's tag sheet)
- [ ] Article tag sheet: Yours (filled `accent`), From the feed (outlined), Suggested (✓ / ✕), "+ add a tag…" field and read progress ("read 3:40 of ~4:10 · read ratio 0.88"); "Your tags" screen: row per tag with article count and − / + stepper (−3…+3, positive `accent`, negative `accent2`, 0 dim)
- [ ] **For you**: score = w_r·recency + w_t·Σ tag weights + w_f·feed read ratio + w_p·feed priority, then diversity and an exploration slice (default 10 % random unread)
- [ ] Bring your own, level 1 — **weights**: sliders for every term with a live preview of the top items
- [ ] Weights sliders: Recency, Read ratio, Tag affinity, Feed priority, Diversity, Exploration (default 10 %), each with end labels; "PREVIEW · top of your feed" shows top 3 live
- [ ] Bring your own, level 2 — **rules**: a TOML file (`base = "for_you"` + `[[rule]] if = {tag | source | age_lt | read_ratio_feed_gt} → add | mul | hide`), validated on save, "Test on feed" reports how many items change; import / share as a file
- [ ] Rules editor: line-numbered TOML applied top to bottom; status "✓ valid · N rules" or the parse error; "Test on feed" → "Changes X of Y items: n hidden, n boosted, n halved"; Save
- [ ] **Why you're seeing this** on every item: per-term score bars, total score and rank; "Show less like this" lowers the matching tags; "Edit tags"
- [ ] Each Why-this term shows a plain-language reason (matched tags + weights, your finish rate for the feed, age, diversity penalty, exploration) and a signed value; penalties in `accent2`
- [ ] Tests: deterministic ranking fixtures per algorithm; rules parser round-trip; read-ratio maths (pauses, backgrounding, very short articles)

**Reading**
- [ ] Open article: in-app reader view (readability extraction, themed with Tang fonts/roles, no remote JS, images lazy and optional) or hand off to Vanadium (per-feed default, Custom Tabs not used)
- [ ] Links inside reader open in Vanadium; nothing is prefetched
- [ ] Reader chrome: back chevron + source name, "Open in Vanadium" button top-right, hero image, title, and "source · age · N min read" under it

**Manage feeds**
- [ ] "+" in the header opens **Add to your feed**: Add a feed by URL · Browse curated lists · Add a list from Git · Import OPML
- [ ] Add by URL with auto-discovery (`<link rel="alternate">` + common paths) from a site URL; lists the feeds found, previews their first items, pick a tag, Subscribe; HTTP-only feeds refused with a reason
- [ ] **Curated lists**: built-in sources are GitHub repos of OPML files (e.g. `plenaryapp/awesome-rss-feeds` by category, `kilimchoi/engineering-blogs`) — verify each repo and file path before shipping; browse categories → select feeds (already-subscribed shown checked + disabled) → "Add N feeds · tag X"; fetched from `raw.githubusercontent.com` only while the Browse sheet is open
- [ ] List detail: "Select all" row with live "N selected", feed rows (name + host, checkbox), already-subscribed rows labelled "subscribed"; button "Add N feeds · tag X"
- [ ] **Your own lists from Git**: any HTTPS Git host (GitHub / GitLab / Codeberg…) or a direct OPML URL; Tang lists the repo's `.opml` files to pick from; optional "Keep in sync" re-reads the list only when Browse lists is opened (never in the background) and offers new feeds, never auto-adds them
- [ ] Browse lists sheet: one card per list (built-ins, then your Git lists outlined in `accent`) with category chips and feed counts ("Tech · 34"), "+ Add a list from Git…" at the bottom; Add-from-Git lists each `.opml` found ("2 groups · 15 feeds") as checkboxes, "Keep in sync" toggle, "Add list" button
- [ ] Manage feeds: feeds grouped by tag with status (age · muted · error + last success); lists with their source and sync state
- [ ] Manage screen: header "N feeds · M lists"; per-feed ⋮ (remove, rename, re-tag); muted feeds in `text_dim`, errored feeds in `accent2`; list rows "N feeds from this list" / "in sync · N feeds"
- [ ] Remove, rename, re-tag; per-feed: mute, refresh interval floor, open-in default
- [ ] Removable like the glance: `feed = false` disables the −1 page entirely (no swipe target, no scheduled work, store untouched); also from long-press home edit menu

**Exit:**
- [ ] A week of reading news from the −1 page instead of another app (≥ 20 feeds subscribed)
- [ ] Battery stats over 24 h show zero Tang wake-ups/alarms and background work only while charging + unmetered
- [ ] −1 page opens in < 150 ms [proposed] from cached store with 500 items; scrolling holds 60 fps on the 10a [proposed]
- [ ] Network capture during the week shows requests only to subscribed feed/article hosts, plus list hosts (`raw.githubusercontent.com` / your Git host) only at moments the Browse lists sheet was open
- [ ] OPML import of a 100-feed file completes and all valid feeds fetch without crash

## Phase 7.5 — Smarter feed (optional)
**Design:** "Feed ranking" row → script editor, smart topics.
- [ ] Bring your own, level 3 — **scripts**: Rhai `fn score(a, me)` with a read-only API (`a.title / words / tags / feed / age`, `me.recency / read_ratio / weight`, `hour()`); no network, files or other clock access; 50 k-operation limit per article; on error or timeout the feed falls back to For you and shows why; editor with "Test on" an article (score, time, ops) and "Run on feed"
- [ ] Script editor: line-numbered Rhai, test card (score, time, ops vs 50,000 limit, whole-feed time), buttons "Run on feed" / "Use script"; a chosen script appears in the algorithm picker
- [ ] **Smart topics**: opt-in download of a small sentence-embedding model (all-MiniLM-L6-v2 class, ~25 MB quantized) via ONNX Runtime or a Rust inference crate — pick after measuring APK size and speed on the 10a; embeddings computed only while charging, stored in the local store; enables "more like this" and topic grouping in the tag sheet
- [ ] Smart topics opt-in sheet: rows Model · Download (once, from the project's release page only) · Runs (only while charging) · Privacy (vectors stay on the phone); "Topics found in your library" chips; "Not now" / "Download N MB"
- [ ] Measure before committing: model size on disk and in the APK/download, embedding speed for 500 articles and battery cost per pass on the 10a, for each candidate runtime; the ~25 MB and < 1 s figures below are estimates until this is done, and the numbers go in `docs/perf.md`
- [ ] No generative model and no system AI (AICore isn't available on GrapheneOS)

**Exit:** a script and the embedding pass each rank a 500-item feed in < 1 s [proposed] on the 10a; turning smart topics off deletes the model and vectors.

## Phase 8 — Polish & release
**Goal:** one coherent, accessible, privacy-clean v1.0. No new features; settings owned by Phases 4–7 stay defined there — Phase 8 only unifies their presentation.

**Unified settings**
- [ ] One searchable settings screen gathering the existing Phase 4–7 settings (home, dock, theme bundles, workspaces, glance, feed); pinned header with search field, scrolling sectioned list of `tang-ui` rows (titles one line with ellipsis)
- [ ] Settings search reuses the Phase 3.6 catalog matcher; `>settings ‹page›` (Phase 5) jumps to the same pages
- [ ] Reached from long-press empty home (Phase 4 entry) and from each feature's own long-press menu (deep-links to its section)

**Accessibility**
- [ ] TalkBack labels for every icon-only tab/button (popup tabs, dock, feed header glyphs, glance segments)
- [ ] 48 dp minimum hit areas everywhere (audit list checked in)
- [ ] Label rule (grid: full → first word → none; titles: one line + ellipsis) and popup overflow re-checked at system font scale 1.0, 1.3 and 2.0, with every built-in theme bundle
- [ ] Contrast: `text` on `bg`/`surface` ≥ 4.5:1 and `text_dim` ≥ 3:1 for every built-in theme bundle and Monet-derived theme (automated test)
- [ ] Reduce-motion: animator duration scale 0 disables swipe/page/popup animations (state changes instant)

**Config & data**
- [ ] Config export/import (single file: config TOML + feed subscriptions/OPML + per-workspace theme bundles; no item cache); import validates and shows a diff before applying

**Performance**
- [ ] Cold start to first interactive frame < 300 ms on the 10a (`am start -W` TotalTime, 10-run median, documented in `docs/perf.md`)
- [ ] Memory budget measured and documented: idle home PSS < 120 MB, feed open < 160 MB [proposed: set from the Phase 3 baseline + 20 %]; no growth over 1 h of workspace/−1 switching

**Release**
- [ ] Release signing (env-keystore signing done: `docs/release.md`); reproducible build check
- [ ] F-Droid / Accrescent-ready build: no proprietary deps, no Google Play Services, no trackers (Exodus scan clean), minimal permissions listed and justified in README
- [ ] README: features, screenshots per theme bundle, GrapheneOS notes (default home via `ROLE_HOME`, what an unprivileged launcher can't do), privacy statement (only network: user-subscribed feeds + opt-in Open-Meteo)
- [ ] Rename "launcher" → Tang across package/crate names done before tag

**Exit:**
- [ ] All boxes above checked; accessibility audit at font scale 2.0 has zero clipped/overlapping labels
- [ ] 7-day daily-driver run on GrapheneOS with no crash or render-thread restart
- [ ] v1.0 tag, signed APK published to F-Droid/Accrescent submission

## Later
- Android AppWidgets (`AppWidgetHost` via native views over the Rust surface); Tang's own widgets are Phase 6
- Notification dots
- Custom GrapheneOS build making this the system launcher (gestures/Recents)
