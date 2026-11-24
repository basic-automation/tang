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
**Goal:** real data in and real actions out.
- [x] JNI: enumerate apps via `LauncherApps` (all profiles), listen for install/remove/update
- [x] Load icons (adaptive → bitmap → GPU texture), memory + disk cache, refreshed on app update
- [x] Launch apps, open app info, uninstall request — long-press menu device-tested (b3b91c2)
- [x] Wallpaper drawn behind (transparent pre-multiplied surface); system bars transparent
- [x] Home press resets state (query cleared, keyboard hidden)
- [x] Rich search: 13 keyword sources batched per role/type, `[search]` config (weights, roles, aliases, tags, hidden)
- [ ] Prove the in-process relaunch fix ("Don't keep activities" / SystemUI relaunch) — host-driven render thread in vendor/gpui-mobile is untested on that path; stopgap 445a1d5 exits so Android restarts Home when the render thread dies or misses a surface handoff
- [x] Keyword matching: word/prefix only; labels by word-start/initials (+ tight fuzzy fallback); per-source min query length + generic-term damping (`[search.min_chars]`, `generic_fraction`) — checked on device
- [x] Results list bounded by status bar / search box / IME, scrollable — checked on device
- [x] Device-test: long-press menu, live package add/remove, rotation, 10-min run (PSS +14%, all Graphics, stepwise) — b3b91c2
- [ ] Device-test: work profile (no profile on test device); longer leak run to confirm the Graphics growth plateaus
- [ ] Startup surface panic `ERROR_NATIVE_WINDOW_IN_USE_KHR` when launched under the lock screen (seen twice) — stopgap in 445a1d5 (exit so Android restarts Home); root surface-lifecycle race unfixed
- [x] Remove `android:debuggable` for release builds (`scripts/run.sh --release-apk`, injected only for dev via `aapt2 --debug-mode`; see docs/release.md)

**Exit:** daily-drivable as a plain search launcher: type → launch any app. ✅ (11/11 acceptance checks on Pixel 10a)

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
- [ ] Settings search (in progress): catalog of 100 screens in `crates/core/data/settings_catalog.toml` (16 GrapheneOS-specific, ~85 resolve on device; catalog committed in 65aadd0 — the matcher in `settings.rs`, the `launchSetting` bridge and the result rows are uncommitted, desktop-tested only, not yet run on device)
  - Direct: system update, App Store, Auditor, GrapheneOS info, memory tagging, and most stock Android pages
  - Parent + highlighted row: exploit protection, auto reboot, USB-C port, Wi-Fi/BT/NFC auto-off, duress (Safety Center); PIN scrambling (Security); LTE-only (Mobile network); Contact/Storage Scopes (app list) — the GrapheneOS fragments are only reachable via non-exported `SubSettings`
  - Each entry verified by launching from Tang; `ActivityNotFound`/`SecurityException` → fallback to parent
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

**Exit (3.6):** every catalog entry launches from Tang on the 10a or falls back to its parent (logged list, 0 crashes); `offline` returns exactly the apps whose Network is off.

## Phase 3.7 — Retro design system (`tang-ui`)
**Goal:** one look across every surface, derived from the wallpaper. Source of truth: `design/Tang.figcraft` (FigCraft; the "Retro Stripe" palette, home, drawer, popup, density and folder storyboards). Every colour comes from the active theme roles (`bg`, `surface`, `text`, `text_dim`, `accent`, `highlight`, `muted`), never hard-coded.
- [x] `crates/ui` (`tang-ui`): `card` (2 dp `text` outline, 4 dp blur-free `accent` shadow, radius 20), `search_pill` (no outline, `accent` shadow, radius 24), `letter_tile` (no outline, 2 dp `text` shadow, radius 12), `tag` (1.5 dp `accent` border, radius 14), `hard_shadow`
- [ ] Move the popup's row, round button, glyphs and notch from `crates/app/src/popup.rs` into `tang-ui` so the drawer, folders and settings reuse them
- [x] Search pill inverted (`text` fill, `bg` label); keyboard toggle with drawn keyboard glyph + "T9" / "ABC", no outline
- [x] Results list condensed: 44 dp rows, 30 dp icons, 15 sp names; pressed row = `muted` fill, no outline; letter tiles without outline
- [x] Long-press popup, Pixel-style: anchored card with notch, header, Open + up to 4 shortcuts, divider, round 36 dp action buttons (Info / Hide / Uninstall); only the rows list scrolls so actions never clip; width min(240, screen − 32) dp, 40 dp visual rows / 48 dp hit area
- [x] Device-verified on the 10a with the combined build (b3b91c2): menu, shortcuts, App info / Hide / Uninstall, T9 keypad
- [ ] Bundle the fonts (OFL): Shrikhand (wordmark), Righteous (labels), DM Mono (body) — GPUI font loading on Android
- [ ] Light/dark from the wallpaper's luminance (a near-black wallpaper currently yields a light theme; outlines vanish) — implemented on branch `wallpaper-derived` (eb6b4bc, 26b9029: `palette_mode = "wallpaper"`, per-role hues from WallpaperColors), installed on the 10a, not yet merged
- [ ] Match highlight colour readable on `surface` in both modes
- [ ] Popup icon tabs: bolt = Actions, shield = Permissions (Permissions content lands with 3.6); card height = the taller tab, so switching never moves it
- [ ] Overflow rules everywhere:
  - [ ] Grid labels (home, drawer, folder card): full name → first word → none, never an ellipsis. Popup rows and titles may ellipsize; shortcut labels are currently cut by a character-count estimate (`display_label`), replace with measured width
  - [ ] Popup: header / tabs / footer pinned, list scrolls with bottom fade + thumb; above the anchor, else below, else capped on the larger side
  - [ ] Results: reason drops before the name is cut; long query clips at its start so the caret stays visible
- [ ] Touch targets ≥ 48 dp even where the visual row is 40–44 dp — known short: keyboard toggle, 36 dp round action buttons
- [ ] Every icon-only control has a `contentDescription` (the action buttons' labels already exist in code, unused)
- [ ] Uninstall / Hide polish:
  - [x] Uninstall hidden for system apps (`menu::menu_items`, `MenuFacts.system`), confirmed by the system `ACTION_DELETE` dialog
  - [x] Hide = hide from Tang search (`search.hidden`)
  - [ ] "Uninstall updates" for updated system apps
  - [x] Unhide from Home settings → Hidden apps (Phase 4, a809b1c)

**Exit (3.7):** screenshots of results, popup (both tabs) and pill at font scale 1.0 and 2.0 in light and dark: no clipped grid label, no target < 48 dp in the layout inspector, every icon-only control announced by TalkBack.

## Phase 4 — Pixel shell
**Goal:** the familiar home screen, in the Tang style. Design: `design/Tang.figcraft` → "Phase 4 — Pixel shell (after review)", "Icon density", "Desktop density".

**Status (2026-11-24, branch `claude/phase-4-implementation-24d110`):** built, not yet device-checked except home/dock seeding and the wordmark (ac4239a).
- Built: `layout.toml` schema 1 + migration + read-only future schema + one-time seeding from usage (fcd278f, ac4239a); home grid, dock, label chips, Shrikhand wordmark (ffca762, ac4239a, fa0948b); HOME contract with per-step tests in `launcher_core::shell` (fcd278f); long-press → drag on home, dock, results and drawer with drop rules, target outline and CONFIRM / REJECT (fa0948b, 52a16d8; dock gap opens while hovering, 186cb18); drawer sheet, spring, filter pill (name + T9), A–Z grid, rail + gesture exclusion, bottom fade, empty state with web search (bf2c872, 106c772); long-press home menu and Home settings incl. columns confirm sheet, dock density, toggles, ROLE_HOME, Hidden apps / Unhide (a809b1c); crash-loop guard (58f0ce9); dense-grid preview bubble on home and in the drawer (ba8f7c2, ba6d027); reduce motion (9c484f0); GPUI's recogniser uses ViewConfiguration's long-press timeout, touch slop and fling velocity via a vendored gpui-mobile patch (9025d4e); results card scrolls inside itself (3d99f43); shortcuts pin by long-press + drag out of the popup, `cells` gain `shortcut = {app, id, label}` (a646b92)
- Not done: HOME-contract tests live in `launcher-core`, not `crates/app` (the app crate is Android-only)

**Home**
- [ ] One page (no dots). Top region = a stack of [wordmark] → [glance, Phase 6] → [workspace bar, Phase 5]; each part optional, the stack collapses upward when one is removed; until the Phase 6 widget host exists the wordmark is a static region (fallback font until 3.7 bundles Shrikhand)
- [ ] Grid rows = floor((dock top − top-region bottom) / cell height), recomputed when the top region changes; a removed widget never moves pinned apps (cells that would no longer fit go through the reflow confirm); "home full" = all those cells used
- [ ] Home grid labels on a small `surface` chip so they read on any wallpaper; label rule from 3.7
- [ ] Home search unchanged: typing in the home pill shows today's ranked results card (reasons, shortcuts, web, T9, usage); the dock slides away while typing so results grow straight up from the pill
- [ ] Long-press empty home opens the **home menu** (owned here, items appended by later phases): Phase 4 → Home settings · Wallpaper & theme; Phase 5 → Edit workspaces; Phase 6 → Add At a Glance · Add Tang wordmark. Home settings lists Hidden apps (unhide = remove from `search.hidden`). Phase 8 only merges these pages into one searchable screen

**Dock**
- [ ] No background, no labels: icons sit on the wallpaper with their `hard_shadow`; a thin divider above the top dock row marks the dock
- [ ] Dock rows stack upward from the search pill (the dock sits directly above it); each row holds **icons per row** apps; the home grid ends above the top dock row
- [ ] Own density, independent of the grid: **icons per row** 3 … Fit (default 5) and **rows** 1–3 (default 1); icon = clamp(slot − 8, 24, 56) dp
- [ ] Lowering dock icons/rows moves the rightmost dock apps (last row first) to the first free home cells in reading order; if home is full the change is refused with a message. Raising adds empty slots to drop into

**Grid density**
- [ ] **Grid columns** 4 … Fit for home and drawer; Fit = floor((width − 24) / (24 dp min icon + 6 dp gap)) (≈ 12 on 412 dp); icon = cell width − gap, clamped 24–60 dp
- [ ] Labels decided per app while **cell width** ≥ 40 dp (full → first word → none); all hidden below that
- [ ] Dense grids: whole cell is the hit target; press-and-hold shows a preview bubble (icon + full name) above the finger, sliding moves between apps (`CLOCK_TICK`), lift opens
- [ ] Changing columns reflows pinned apps in reading order; nothing is dropped. If some no longer fit, a confirm sheet lists them ("Unpin N apps? They stay in the drawer"); Cancel restores the previous column count

**Drawer**
- [ ] Swipe-up sheet that starts only above the system gesture insets (`WindowInsets` mandatory/system gestures); tracks 1:1, then a spring (stiffness ≈ 400, damping ≈ 0.8) seeded with the release velocity; open on fling (ViewConfiguration scaled fling velocity) or > 40 %
- [ ] Closes on swipe down, Back, or a new HOME intent (also closes any popup)
- [ ] Grid follows **Grid columns**. Same pill component as home, but **filter-only**: filters the grid by app name (T9 too), Enter opens the first match; empty state "No apps match" + "Search the web"
- [ ] Alphabetical grid with a section letter at the first app of each letter; A–Z rail in its own 28 dp gutter with a gesture-exclusion rect; scrub bubble; smooth bottom fade
- [ ] No folders in the drawer

**HOME press contract** (extended by Phase 5)
- [ ] On a new HOME intent, in order: (1) close popup, folder card, drawer, feed; (2) clear the query; (3) switch to the default workspace (Phase 5, animated); (4) keyboard hidden — unless Search-first is on, then shown with the Frequent row. HOME while already in that state is a no-op. One test per step in `crates/app`

**Long-press → drag**
- [ ] One state machine on home, dock and drawer icons: after `ViewConfiguration.getLongPressTimeout()` the popup opens (`LONG_PRESS`); moving past the scaled touch slop closes it and lifts the icon
- [ ] Same `tang-ui` popup (icon tabs, overflow rules from 3.7) on home, dock and drawer icons; above the anchor, else below
- [ ] Shortcuts via `LauncherApps.getShortcuts` only when `hasShortcutHostPermission()` (Tang is default home); otherwise only Open. Drag a shortcut to pin it to home
- [ ] Drop rules: dock with room → a gap opens, `CONFIRM`; full dock → the slot under the finger highlights and swaps, the displaced app goes to the drag source (or nearest free home cell); home → nearest free cell; home full or outside → `REJECT`, spring back

**Haptics**
- [ ] `performHapticFeedback` on the GPUI view: `CLOCK_TICK` (rail letter, drawer snap, dense preview), `LONG_PRESS` (popup / lift), `CONFIRM` / `REJECT` on API 30+ (fallback `VIRTUAL_KEY` / `LONG_PRESS`); follows the system touch-feedback setting

**Settings & default home**
- [ ] Home settings: grid columns, dock icons per row, dock rows, haptics, swipe-up drawer, A–Z rail, "Set Tang as default home" (`RoleManager.ROLE_HOME`, API 29+)
- [ ] Persist layout in `layout.toml` (machine-written, atomic, `schema = 1`): `[[workspace]] id, name, order, default, theme = "‹bundle›"|"default"`, `cells = [{row, col, app|folder}]`; `[dock] icons_per_row, rows, slots = [app|folder]`; `[[folder]] id, name, apps` referenced by id — dock folders are global, home folders belong to their workspace. Migration test: no file → one workspace "Home" with today's pins; an unknown future `schema` loads read-only
- [ ] Crash-loop guard falls back to a plain app list
- [ ] Reduce motion: animator duration scale 0 → springs and slides jump to their end state

**Exit:** 7 consecutive days as default home on the 10a with zero reverts and zero crash-loop-guard fallbacks (logcat `tang`); every item above device-checked and noted with its commit.

## Phase 4.6 — Pixel Launcher parity
**Goal:** Tang works feature-for-feature like Pixel Launcher wherever a third-party launcher can. Built on the Phase 4 branch: drop bar while dragging (Remove · App info · Uninstall), icon shape (System · Circle · Squircle · Rounded · Square · Teardrop) from long-press home and Home settings, "Wallpaper & style", swipe down on home for the notification shade, "Add new apps to Home screen", suggested-apps row atop the drawer.

Still to build:
- [ ] Accept `LauncherApps.PinItemRequest` (apps / Chrome "Add to Home screen" asking to pin a shortcut) — confirm sheet, then place like a drop
- [ ] Notification dots (NotificationListenerService, user grants access) on home, dock and drawer icons; long-press shows the notification in the popup
- [ ] Work profile: Personal / Work tabs in the drawer, "Pause work apps" toggle (`UserManager.requestQuietModeEnabled`); private space section (Android 15) with lock
- [ ] "Pause app" in the long-press popup (Digital Wellbeing intent where available)
- [ ] Popup "Widgets" entry for apps that provide widgets, and a widget picker from long-press home — decide here whether Tang hosts Android AppWidgets as well as its own widgets (Phase 6 currently says launcher-native only)
- [ ] Suggestions in the dock / home (Pixel "Suggestions on Home screen"), from Tang's usage model only
- [ ] Allow Home screen rotation toggle
- [ ] Search beyond apps: contacts, device settings, web suggestions (fold into Phase 8)
- [ ] Themed (monochrome) icons → Phase 6 icon theming; At a Glance → Phase 6; Discover feed → Phase 7; folders → Phase 4.5

Not possible for a third-party launcher (documented, not planned): recents / overview and the gesture-nav home animation (QuickStep is the system launcher's), and Pixel's multi-page home with dots (Tang keeps one page by design; Phase 5 workspaces replace pages).

## Phase 4.5 — Folders
**Design:** `design/Tang.figcraft` → "Folders".
- [ ] On home and dock only; the drawer stays a flat alphabetical list (searchable, filterable). Create by holding a dragged app over another ~300 ms (accent ring, `CLOCK_TICK`); dropping on a folder adds to it
- [ ] Tile: outlined `surface` tile; ≥ 40 dp shows a 2×2 preview, smaller shows the initial + app-count badge; label rule applies
- [ ] Open: centred card over a scrim; one-line title with rename pencil; columns follow the grid (max 6); 4 rows visible, then scroll with fade + thumb
- [ ] Drag apps out of the card onto home/dock; card closes when the finger leaves it
- [ ] Inside the card: same icon and label rules as home; folder tiles take the icon size of their grid or dock
- [ ] Long-press: Open, Rename, Ungroup (apps return to free home cells), Remove folder… (confirms; apps go to the drawer only)
- [ ] A folder left with one app dissolves into it
- [ ] Home search finds apps inside folders with reason "in ‹folder›"; drawer filter ignores folders
- [ ] Default name from the apps' shared category, else "Folder"

**Exit:** ≥ 3 folders used daily for 7 days; a scripted test changes columns 4→12→4 and dock 5→3→5 and asserts the set of pinned apps (including folder contents) is unchanged.

## Phase 5 — Omarchy layer
**Goal:** what makes it this launcher and not a Pixel clone. Design: `design/Tang.figcraft` → "Phase 5 — Omarchy layer".

**Workspaces**
- [ ] Named home grids (Work / Home / Play…), switched only through the **workspace bar** (name chips under the wordmark) — no sideways swipe between workspaces; horizontal swipes stay free for the −1 feed (Phase 7, reachable from any workspace)
- [ ] Tapping a chip plays a slide animation (outgoing page slides out, incoming slides in from the chip's side, ~250 ms, honours reduce-motion); `CLOCK_TICK` on switch; HOME returns to the default workspace; `>ws` switches with the same animation
- [ ] Dock, wordmark and search shared; home cells and folders per workspace (schema from Phase 4); an app may be pinned in several workspaces
- [ ] Drag across workspaces: hold a dragged icon over a workspace chip ~400 ms to switch to it (chip highlights, `CLOCK_TICK`), then drop on that page
- [ ] Edit mode (long-press empty home → Edit workspaces): add, rename, reorder by drag, set default, delete (its apps return to the drawer, after confirm)

**Theme bundles** (Omarchy-style: a theme sets colours, wallpaper and icons) — design: "Theme bundles" row
- [ ] Bundle = theme dir: `colors.toml` + `backgrounds/` (one or more images) + icon style (`original` · `tinted` · `pack:‹id›`); bundled: Retro Stripe set, Outrun, Omarchy themes (Tokyo Night, Catppuccin, Gruvbox, Everforest, Nord, Rosé Pine Dawn); user bundles in the themes dir
- [ ] "Wallpaper (auto)" stays the default: no image, colours derived from the system wallpaper (3.5)
- [ ] Config: `theme = "‹bundle id›"` names the default bundle (`"wallpaper"` = Wallpaper (auto)); per-workspace overrides live in `layout.toml`. `palette_mode` and luminance-based light/dark apply only to Wallpaper (auto); a fixed bundle uses its `colors.toml` mode. Old configs keep working (test)
- [ ] Tang draws the bundle's wallpaper itself behind its surface (decode once, cached at screen size); the system wallpaper is untouched, so switching is instant and other apps' Material You colours don't churn
- [ ] Optional "Also set as system wallpaper" for the default workspace's background (`WallpaperManager`, home and/or lock, on demand) — never on workspace switches
- [ ] Cycle a bundle's backgrounds (`>theme next`, long-press the wallpaper card), like Omarchy's background cycling
- [ ] Picker: bottom sheet of live preview cards (wallpaper thumbnail, swatches, icon-style chip) in order Wallpaper (auto, default) · Retro Stripe · Outrun · Omarchy themes · user themes · Import…; selection applies instantly
- [ ] Import an Omarchy theme folder via SAF: `colors.toml` validated and WCAG-adjusted, backgrounds copied, icon style defaults to tinted

**Per-workspace themes**
- [ ] Each workspace picks a bundle or "Same as default" (edit mode shows thumbnail + "Theme ▾")
- [ ] Switching: during the slide animation each page's wallpaper moves with its page; shared chrome (chips, dock, search) cross-fades between the two themes; popups/drawer use the current workspace's theme

**Search-first mode**
- [ ] Toggle: on HOME / resume the keyboard opens, the dock hides and a Frequent row sits above the pill; HOME does not dismiss it while the toggle is on; Back hides it for the rest of the visit

**Command palette**
- [ ] `>` (ABC) or a leading `#` (T9 pad) in the **home** pill switches to commands; the drawer pill never runs commands
- [ ] Commands: `>theme ‹name›`, `>settings ‹page›` (reuses the Phase 3.6 Settings catalog), `>ws ‹n | name›`, `>dock ‹n›`, `>cols ‹n›`; rows show command, description and theme swatches
- [ ] Unknown command → "No command" row + "Search for it instead"

**Exit:** switch theme with home, drawer, popup and a folder card open → colours, wallpaper and icons change in one frame (no mixed frame in a Perfetto capture), no restart; a themed workspace switch drops ≤ 2 frames at 120 Hz (`dumpsys gfxinfo`); workspaces (names, order, cells, folders, themes) survive `adb reboot`.

## Phase 6 — At a Glance + icon theming
**Design:** `design/Tang.figcraft` → "Phase 6 — At a Glance + icon theming".
- [ ] Launcher-native widget host (not Android AppWidgets): place / remove / re-add from the home edit menu (long-press empty home: Add At a Glance · Add Tang wordmark · Wallpaper & theme · Edit workspaces · Home settings); recoloured by the theme; replaces the Phase 4 static wordmark region
- [ ] **Tang wordmark widget** (Shrikhand, stacked shadow layers = `accent` / second accent / `muted` / `text`); results card slides over it
- [ ] **Glance**, modelled on Google's At a Glance: plain text on the wallpaper (no chips, no card), left-aligned under the wordmark
  - [ ] Line 1 (headline, ~22 sp): the date, or an upcoming event within 1 h ("Standup in 25 min"); weather inline after a divider ("☁ 14°")
  - [ ] Line 2 (~13.5 sp, quiet): event time/place, next alarm within 12 h, battery only when low or charging ("Charging · 64 % · full by 15:10")
  - [ ] Each line one line with ellipsis; nothing wraps; with nothing to say, just the date (+ weather)
  - [ ] Just text and a few icons — no background, card or gradient; a thin `bg` text shadow is the only legibility aid
- [ ] Taps: date → calendar app; event → that event (`CalendarContract` URI); battery → battery settings; alarm → clock app; weather → details sheet
- [ ] Long-press glance → Glance settings · Weather… · Remove glance; `glance = false` in config hides it
- [ ] Updates only while home is visible: `ACTION_TIME_TICK`; CalendarProvider `ContentObserver` (`READ_CALENDAR`, requested on first enable); `AlarmManager.getNextAlarmClock()` + `NEXT_ALARM_CLOCK_CHANGED`; battery from sticky `ACTION_BATTERY_CHANGED` on resume + broadcast while visible; nothing when the screen is off
- [ ] Weather (opt-in sheet, off by default): typed city (no GPS), Open-Meteo (keyless, only lat/lon/units sent), WorkManager every 2 h on charging/unmetered, cached; stale values show their age
- [ ] Icon styles used by bundles (Phase 5): `original`; `tinted` = adaptive icon's monochrome layer (API 33) on a `surface` tile in `accent`, letter-glyph fallback
- [ ] Icon packs (`pack:‹id›`): installed ADW/Nova appfilter packs listed with coverage (e.g. 41 / 48 apps); uncovered apps fall back to `tinted`, marked with a dot

**Exit:** over 24 h with the glance and weather on, `dumpsys batterystats` shows 0 Tang wakeup alarms and 0 wake locks while the screen is off, and WorkManager runs only while charging + unmetered (`dumpsys jobscheduler`).

## Phase 7 — Feed: RSS reader on the −1 screen
**Goal:** a right swipe from any workspace (where Pixel shows Google Discover) opens your own RSS/Atom feed. Workspaces themselves never swipe; the −1 page is the only horizontal target. No Google, no accounts, no tracking.
**Design:** `design/Tang.figcraft` → "Phase 7 — Feed" (to be drawn before UI work; reuse `tang-ui` cards, rows and popup glyphs, no new primitives)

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
- [ ] Global page (one feed, outside workspaces), opened by a right swipe on empty home or the top region — swipes that start on an icon belong to the drag / dense-preview state machine; left swipe / Back returns to the workspace you came from, HOME follows the HOME contract; respects reduce-motion
- [ ] Pinned header (wordmark-style title in Shrikhand, tag filter, refresh glyph, last-updated age in DM Mono) over a scrolling list
- [ ] Item = `tang-ui` card: theme `surface` fill, 2 dp `text` outline, blur-free `accent` offset shadow; title in Righteous one line with ellipsis, source · age in DM Mono `text_dim`, optional thumbnail (fixed aspect, cropped); unread marked by `accent`, read dimmed to `muted`
- [ ] Colours follow the active workspace's theme bundle (`bg/surface/text/text_dim/accent/muted`); no hard-coded colours
- [ ] Pull-to-refresh; mark read on scroll past (toggleable) and on open; long-press item → popup (Mark unread · Open in browser · Share · Mute feed) using the existing popup overflow rules
- [ ] Empty / offline / error states as cards (no toasts): "No feeds — add one", "Offline · showing cached", per-feed error with last success age

**Reading**
- [ ] Open article: in-app reader view (readability extraction, themed with Tang fonts/roles, no remote JS, images lazy and optional) or hand off to Vanadium (per-feed default, Custom Tabs not used)
- [ ] Links inside reader open in Vanadium; nothing is prefetched

**Manage feeds**
- [ ] Add by URL with auto-discovery (`<link rel="alternate">` + common paths) from a site URL; preview first items before subscribing
- [ ] Remove, rename, re-tag; per-feed: mute, refresh interval floor, open-in default
- [ ] Removable like the glance: `feed = false` disables the −1 page entirely (no swipe target, no scheduled work, store untouched); also from long-press home edit menu

**Exit:**
- [ ] A week of reading news from the −1 page instead of another app (≥ 20 feeds subscribed)
- [ ] Battery stats over 24 h show zero Tang wake-ups/alarms and background work only while charging + unmetered
- [ ] −1 page opens in < 150 ms [proposed] from cached store with 500 items; scrolling holds 60 fps on the 10a [proposed]
- [ ] Network capture during the week shows requests only to subscribed feed/article hosts
- [ ] OPML import of a 100-feed file completes and all valid feeds fetch without crash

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
