# Roadmap

Each phase ends with an exit gate. Don't start the next phase until the gate passes
on the Pixel 10a. See PLAN.md for architecture and constraints.

---

## Phase 0 — Toolchain
**Goal:** build and install a native Android app from this machine.
- [x] Accept SDK licenses; install platform-tools, NDK r30, platform android-36, build-tools
- [x] Enable USB debugging on the 10a; `adb devices` shows it
- [x] Hello-world `cdylib` packaged as APK (NativeActivity + aapt2/zipalign/apksigner in `scripts/run.sh`)
- [x] One command: `scripts/run.sh` builds → signs (debug) → installs → launches

**Exit:** `just run` (or equivalent) puts a Rust-drawn screen on the phone in < 1 min.

## Phase 1 — GPUI spike (go/no-go)
**Goal:** decide GPUI vs Slint with evidence, in ≤ 2 weeks.
- [x] Manifest declares HOME; selectable as default launcher
- [x] GPUI (gpui-mobile) renders full-screen with correct insets
- [x] 200-item list scrolls with fling (verified at 60 Hz; 120 Hz pending)
- [x] Soft keyboard types into a text field (IME works, via Java `GpuiInputActivity`)
- [x] Survives pause/resume, screen off/on, rotation (in-process relaunch bug open — ADR 0001)

**Result: GO — GPUI.** See `docs/adr/0001-ui-toolkit.md`.

**Exit:** all five pass → GPUI. Any blocker unfixable in ~3 days → Slint, record why in `docs/adr/0001-ui-toolkit.md`.

## Phase 2 — Core (desktop-testable)
**Goal:** the brain, independent of Android and UI.
- [x] Workspace layout: `core/`, `theme/`, `preview/` (+ `android/`, `ui/` when Phase 3 needs them)
- [x] App model + fuzzy search (ranked by match + launch frequency) — `nucleo-matcher`
- [x] T9 search: all-digit query matches keypad digits ("744" → Signal)
- [ ] Numeric-keypad toggle on the search field (UI, Phase 4)
- [x] Config + persistence (`config.toml` user-edited, `state.toml` usage; atomic writes)
- [x] Theme engine: Omarchy `colors.toml` as-is, 8 bundled themes, user themes dir, live reload (fonts: later)
- [x] Unit tests run on desktop with `cargo test`

**Exit:** `cargo test` green; a desktop GPUI preview shows search over a fake app list.

## Phase 3 — Android bridge ✅
**Goal:** real data in and real actions out.
- [x] JNI: enumerate apps via `LauncherApps` (all profiles), listen for install/remove/update
- [x] Load icons (adaptive → bitmap → GPU texture), memory + disk cache, refreshed on app update
- [x] Launch apps, open app info, uninstall request (menu not yet device-tested)
- [x] Wallpaper drawn behind (transparent pre-multiplied surface); system bars transparent
- [x] Home press resets state (query cleared, keyboard hidden)
- [x] Rich search: 13 keyword sources batched per role/type, `[search]` config (weights, roles, aliases, tags, hidden)
- [ ] Prove the in-process relaunch fix ("Don't keep activities" / SystemUI relaunch) — host-driven render thread in vendor/gpui-mobile is untested on that path
- [x] Keyword matching: word/prefix only; labels by word-start/initials (+ tight fuzzy fallback) — device noise cases are regression tests (UI not yet re-checked on device)
- [x] Results list bounded by status bar / search box / IME, scrollable (not yet re-checked on device)
- [ ] Device-test: long-press menu, live package add/remove, work profile, rotation, 10-min leak run
- [x] Remove `android:debuggable` for release builds (`scripts/run.sh --release-apk`, injected only for dev via `aapt2 --debug-mode`; see docs/release.md)

**Exit:** daily-drivable as a plain search launcher: type → launch any app. ✅ (11/11 acceptance checks on Pixel 10a)

## Phase 3.5 — Wallpaper theme (OKLCH)
- [x] OKLCH color model everywhere (`oklch()` or hex in theme files), CSS Color 4 gamut mapping, `max_chroma` for vibrance, `Gamut::DisplayP3` seam
- [x] `tang-palette`: Monet tonal palettes → all 26 Omarchy fields, WCAG 2.1 AA enforced by adjusting L only
- [x] `tang-palette` CLI: image or `#seed` → colors.toml (desktop wallpaper → shared theme)
- [x] Read `system_accent1..3` / `system_neutral1..2` via the bridge; regenerate theme "wallpaper" on `WallpaperManager` color change / dark-mode toggle
- [x] Theme setting `theme = "wallpaper"` (default for new installs), `palette_mode = system|dark|light`
- [ ] Vibrance: named colors ignore the seed (neon on any wallpaper) and the accent is Monet-capped (pastel) — add `vibrance = "auto"|0..1`, seed-chroma-driven
- [x] Display-P3 output: wide-color window mode + buffers tagged `DISPLAY_P3` (dataspace, not a wgpu colour space), theme bytes and icons re-encoded P3, `display_gamut = "auto"|"srgb"|"p3"` with sRGB fallback (docs/adr/0002-display-p3.md). Wallpaper palette still generated inside sRGB

## Phase 3.6 — GrapheneOS integration
**Goal:** make GrapheneOS's own features faster to reach than through Settings — within what an unprivileged launcher may do.
- [ ] Settings search: verified catalog of openable Settings screens incl. GrapheneOS-only (auto reboot, USB-C port, exploit protection, duress, sensors/network, scopes, sandboxed Play…); results open the page directly or the closest parent (research in progress)
- [ ] Sandboxed Google Play awareness: detect apps needing Play (FCM `c2dm.RECEIVE` permission, `com.google.android.gms.version` metadata, Play Store installer); searchable ("play", "google", "gms", "push"); marker in results/menu; flag "needs Play (not installed in this profile)"
- [ ] Profiles & Private Space:
  - [ ] profile filter in search (`work`, `private`, or a profile chip)
  - [ ] lock / unlock Private Space from search (`UserManager.requestQuietModeEnabled` — allowed for the default launcher [Likely])
  - [ ] "End session" shortcut for secondary users — [Guessing] may need privileges; fall back to opening the system user switcher
- [ ] Network / Sensors permission state (design: `design/Tang.figcraft` → "Long-press tabs v2"):
  - [ ] Bridge: per-app `checkPermission(INTERNET)` and GrapheneOS `OTHER_SENSORS`, plus Camera / Microphone / Location grant state (Location: allowed vs while-in-use)
  - [ ] Results row: wifi-off marker at the right edge for apps without Network (space reserved before the reason is drawn)
  - [ ] Long-press popup **Permissions tab** (shield icon): one 36 dp row per permission with a state switch; tapping a switch opens the app's permission page (`ACTION_APPLICATION_DETAILS_SETTINGS` — no public per-permission deep link), footer "Tap a switch → its system page." Tang never flips the toggle itself
  - [ ] Searchable: `offline` lists apps without Network, `no sensors` apps without Sensors

## Phase 3.7 — Retro design system (`tang-ui`)
**Goal:** one look across every surface, derived from the wallpaper. Source of truth: `design/Tang.figcraft` (FigCraft; the "Retro Stripe" palette, home, drawer, popup, density and folder storyboards). Every colour comes from the active theme roles (`bg`, `surface`, `text`, `text_dim`, `accent`, `highlight`, `muted`), never hard-coded.
- [x] `crates/ui` (`tang-ui`): `card`, `search_pill`, `letter_tile`, `menu_item`, `tag`, `hard_shadow` — 2 dp `text` outline, blur-free `accent` offset shadow
- [x] Search pill inverted (`text` fill, `bg` label); keyboard toggle with drawn keyboard glyph + "T9" / "ABC", no outline
- [x] Results list condensed: 44 dp rows, 30 dp icons, 15 sp names; pressed row = `muted` fill, no outline; letter tiles without outline
- [x] Long-press popup, Pixel-style: anchored card with notch, header, Open + up to 4 shortcuts, divider, round 36 dp action buttons (Info / Hide / Uninstall); only the rows list scrolls so actions never clip; 240 dp max width, 40 dp rows
- [ ] Device-verify all of the above on the 10a (built and `cargo ndk check` clean, not yet run on device)
- [ ] Bundle the fonts (OFL): Shrikhand (wordmark), Righteous (labels), DM Mono (body) — GPUI font loading on Android
- [ ] Light/dark from the wallpaper's luminance (a near-black wallpaper currently yields a light theme; outlines vanish)
- [ ] Match highlight colour readable on `surface` in both modes
- [ ] Popup icon tabs: bolt = Actions, shield = Permissions (Permissions content lands with 3.6); card height = the taller tab, so switching never moves it
- [ ] Overflow rules everywhere:
  - [ ] App labels: full name → first word → none (never an ellipsis); titles may ellipsize
  - [ ] Popup: header / tabs / footer pinned, list scrolls with bottom fade + thumb; above the anchor, else below, else capped on the larger side
  - [ ] Results: reason drops before the name is cut; long query clips at its start so the caret stays visible
- [ ] Touch targets ≥ 48 dp even where the visual row is 36–44 dp; every icon-only control has a `contentDescription`

## Phase 4 — Pixel shell
**Goal:** the familiar home screen, in the Tang style. Design: `design/Tang.figcraft` → "Phase 4 — Pixel shell (after review)", "Icon density", "Desktop density".

**Home**
- [ ] One page (no paging, no page dots): wordmark area at top, app grid growing up from the dock, dock, search pill at the very bottom (above the gesture-nav inset)
- [ ] Home grid labels on a small `surface` chip so they read on any wallpaper; label rule from 3.7
- [ ] Home search unchanged: typing in the home pill shows today's ranked results card (reasons, shortcuts, web, T9, usage); the dock slides away while typing so results grow straight up from the pill
- [ ] Settings entry: long-press on empty home space

**Dock**
- [ ] No background; thin divider above the top dock row; no labels
- [ ] Own density, independent of the grid: **icons per row** 3 … Fit (default 5) and **rows** 1–3 (default 1); icon = clamp(slot − 8, 24, 56) dp
- [ ] Lowering icons/rows moves the displaced dock apps to the first free home cells — never deletes

**Grid density**
- [ ] **Grid columns** 4 … Fit for home and drawer; Fit = floor((width − 24) / 30) (≈ 12 on a 412 dp phone, more in landscape/tablet); icon = cell − gap, clamped 24–60 dp
- [ ] Labels decided per app while cells ≥ 40 dp; all hidden below that
- [ ] Dense grids: whole cell is the hit target; press-and-hold shows a preview bubble (icon + full name) above the finger, sliding moves between apps (`CLOCK_TICK`), lift opens
- [ ] Changing columns reflows pinned apps in reading order; nothing is dropped silently

**Drawer**
- [ ] Swipe-up sheet that starts only above the system gesture insets (`WindowInsets` mandatory/system gestures); tracks 1:1, then a spring (stiffness ≈ 400, damping ≈ 0.8) seeded with the release velocity; open on fling (ViewConfiguration scaled fling velocity) or > 40 %
- [ ] Closes on swipe down, Back, or a new HOME intent (also closes any popup)
- [ ] Same pill component as home, but **filter-only**: filters the grid by app name (T9 too), Enter opens the first match; empty state "No apps match" + "Search the web"
- [ ] Alphabetical grid with a section letter at the first app of each letter; A–Z rail in its own 28 dp gutter with a gesture-exclusion rect; scrub bubble; smooth bottom fade
- [ ] No folders in the drawer

**Long-press → drag**
- [ ] One state machine on home, dock and drawer icons: after `ViewConfiguration.getLongPressTimeout()` the popup opens (`LONG_PRESS`); moving past the scaled touch slop closes it and lifts the icon
- [ ] Shortcuts via `LauncherApps.getShortcuts` only when `hasShortcutHostPermission()` (Tang is default home); otherwise only Open. Drag a shortcut to pin it to home
- [ ] Drop rules: dock with room → a gap opens, `CONFIRM`; full dock → the slot under the finger highlights and swaps, the displaced app goes to the drag source (or nearest free home cell); home → nearest free cell; home full or outside → `REJECT`, spring back

**Haptics**
- [ ] `performHapticFeedback` on the GPUI view: `CLOCK_TICK` (rail letter, drawer snap, dense preview), `LONG_PRESS` (popup / lift), `CONFIRM` / `REJECT` on API 30+ (fallback `VIRTUAL_KEY` / `LONG_PRESS`); follows the system touch-feedback setting

**Settings & default home**
- [ ] Home settings: grid columns, dock icons per row, dock rows, haptics, swipe-up drawer, A–Z rail, "Set Tang as default home" (`RoleManager.ROLE_HOME`, API 29+)
- [ ] Persist layout (home cells, dock slots, folders) in `state.toml`; crash-loop guard falls back to a plain app list

**Exit:** use it as the only launcher for a week without reverting.

## Phase 4.5 — Folders
**Design:** `design/Tang.figcraft` → "Folders".
- [ ] On home and dock only. Create by holding a dragged app over another ~300 ms (accent ring, `CLOCK_TICK`); dropping on a folder adds to it
- [ ] Tile: outlined `surface` tile; ≥ 40 dp shows a 2×2 preview, smaller shows the initial + app-count badge; label rule applies
- [ ] Open: centred card over a scrim; one-line title with rename pencil; columns follow the grid (max 6); 4 rows visible, then scroll with fade + thumb
- [ ] Drag apps out of the card onto home/dock; card closes when the finger leaves it
- [ ] Long-press: Open, Rename, Ungroup (apps return to free home cells), Remove folder… (confirms; apps go to the drawer only)
- [ ] A folder left with one app dissolves into it
- [ ] Home search finds apps inside folders with reason "in ‹folder›"; drawer filter ignores folders
- [ ] Default name from the apps' shared category, else "Folder"

**Exit:** a week with ≥ 3 folders in daily use, no lost apps after reflow / dock-size changes.

## Phase 5 — Omarchy layer
**Goal:** what makes it this launcher and not a Pixel clone.
- [ ] Workspaces: horizontal swipe between named app sets (adds paging to the one-page home from Phase 4); edit mode
- [ ] Theme picker; ship several Omarchy-like themes; optional import of desktop theme files
- [ ] Search-first mode: keyboard up on home (toggle)
- [ ] Command palette in search: `>theme`, `>settings wifi`, `>ws 2`
- [ ] Minimal/tiling visual style; no chrome beyond what's needed (a style option alongside Retro Stripe)

**Exit:** switching theme recolors everything live; workspaces persist across reboots.

## Phase 6 — At a Glance + icon theming
- [ ] Launcher-native widget host (not Android AppWidgets): place / remove / re-add from home edit; recoloured by the theme
- [ ] **Tang wordmark widget** (Shrikhand, stacked shadow layers = `accent` / second accent / `muted` / `text`); results card slides over it
- [ ] Glance is a launcher-native component: removable via long-press → Remove, re-add from home edit menu, `glance = false` in config
- [ ] Glance row: date, next calendar event (CalendarProvider), battery, alarm
- [ ] Optional weather (open API, opt-in, no tracking) — GrapheneOS-friendly
- [ ] Themed monochrome icons from adaptive icon layers, tinted by theme
- [ ] Icon pack support (optional)

**Exit:** glance updates without the launcher waking the device unnecessarily (check battery stats).

## Phase 7 — Feed: RSS reader on the −1 screen
**Goal:** swipe right from home (left-most page, where Pixel shows Google Discover) opens your own RSS/Atom feed. No Google, no tracking.
- [ ] `feed` crate (desktop-testable): subscriptions, parse with `feed-rs`, OPML import/export, dedupe, read/unread state, SQLite or TOML store
- [ ] Fetch over HTTPS (`ureq`/`reqwest` + rustls); conditional GET (ETag/Last-Modified); per-feed backoff
- [ ] Refresh on open + periodic when charging/unmetered (JobScheduler via Java shell); never wakes device otherwise
- [ ] −1 page UI: card list (title, source, age, thumbnail), pull-to-refresh, mark read on scroll
- [ ] Open article: in-app reader view (readability extraction) or hand off to Vanadium
- [ ] Manage feeds: add by URL (auto-discover feed from a site URL), remove, folders
- [ ] Removable like the glance: `feed = false` disables the −1 page

**Exit:** a week of reading news from the −1 page instead of another app; battery stats show no meaningful drain.

## Phase 8 — Polish & release
- [ ] Settings screen
- [ ] Accessibility: TalkBack labels for icon-only tabs/buttons, 48 dp hit areas, label rule and popup overflow re-checked at large font scale, reduce-motion (animator duration scale 0)
- [ ] Config export/import
- [ ] Startup < 300 ms cold; memory budget measured
- [ ] Release signing (env-keystore signing done: docs/release.md), F-Droid / Accrescent-ready build, README

**Exit:** v1.0 tag.

## Later
- Widgets (`AppWidgetHost` via native views over the Rust surface)
- Notification dots
- Custom GrapheneOS build making this the system launcher (gestures/Recents)
