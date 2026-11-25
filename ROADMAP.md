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

## Phase 3.5 — Wallpaper theme (OKLCH) ✅
Every colour is OKLCH: theme files take `oklch()` or hex, conversion uses CSS Color 4 gamut mapping (chroma only), and `tang-palette` turns Android's Monet tonal palettes plus the wallpaper's own primary/secondary/tertiary colours into all 26 Omarchy theme fields. Each role takes its own hue (background from the dominant colour, surfaces from the secondary, text from the tertiary, accent from the most colourful), `palette_mode = "wallpaper"` picks dark or light from the wallpaper, and WCAG AA is enforced by moving lightness only: text 4.5:1, accents 3:1, the Delete fill and its label too. Auto vibrance follows the wallpaper (grey 0.35, pastel about 0.5, saturated 1.0, never neon on grey), tested on synthetic wallpapers and 110 Omarchy backgrounds (ccda16b, 26b9029, 606ddc1, 42297e7).

On the 10a the window and buffers are tagged Display-P3 and the palette is generated inside the P3 gamut with contrast measured on the displayed bytes; `display_gamut = auto|srgb|p3` switches it and regenerates the theme (docs/adr/0002-display-p3.md). The `tang-palette` CLI produces the same theme from a desktop image (`--gamut`, `--vibrance`, `--oklch`). Device-verified: P3 dataspace active, palette regeneration on gamut and wallpaper change.

## Phase 3.6 — GrapheneOS integration ✅
GrapheneOS's own features are reachable from Tang's search. Settings search covers a 100-entry catalog (16 GrapheneOS-specific); every entry opens its page or a known-good parent, and targets that Android blocks for third-party launchers (Bluetooth, permission manager, system update, certificates, the GrapheneOS fragments behind `SubSettings`) are skipped straight to their fallback, so nothing fails or crashes Settings. Exact titles rank first. Sandboxed Google Play awareness tags apps that need Play (push / Play services) only where Play is missing from their profile. Network, Sensors and the other runtime permissions show as an "offline" / "no sensors" search, a wifi-off row marker and a Permissions tab in the long-press popup that opens each app's system page (Tang never flips a toggle). Private Space locks and unlocks from search; "End session" falls back to the user switcher because no unprivileged logout API exists (606ddc1, c6408b0, 36ddfbc).

Call recordings: Tang reads the GrapheneOS Phone app's `Recordings/CallRecordings` files (plus Samsung, OnePlus/Oppo and Xiaomi folders [Likely/Guessing, desktop-tested]; Google's Phone app stores privately and is unsupported) and shows them grouped by day with filters, search, notes, an in-place player with waveform scrub and speed, multi-select share, Move to trash only through Android's own consent dialog, Storage & cleanup review sets, and recordings in main search. On GrapheneOS, "Allow all audio" is the access path because the system picker refuses that folder. The page is available automatically on GrapheneOS and elsewhere only once recordings are found; it is hosted by the Phase 5 pager as a page type (`recordings_page`). Exit verified on the 10a: every catalog entry opens or falls back with 0 crashes, `offline` returns exactly the apps without Network, and the recordings flow passed with synthetic files while real recordings stayed untouched. Merged into main at 3814d87.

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
- [x] App icon shape is driven by the system: real icons use the system adaptive-icon mask, and letter tiles follow it (`LauncherBridge.systemIconCorner` → `tang_ui::icon_shape`); Home settings → Icon shape overrides both (Squircle, Rounded, Square, Teardrop). Design: one App icon component (Style Letter / Tinted × Size, Label, Shape). Compiles; not yet run on the phone
- [x] App icon motion (`tang_ui::animated_icon_ex`): home, dock and drawer tiles are stickers with a hard shadow in the system shape; press lands on it, launch / refused drop / accepted drop play from their times, the long-press menu or a drag lifts the icon, drawer icons pop in staggered. Device-checked on the 10a (shape, shadow, long-press lift, drawer pop-in); preview `PREVIEW_ICON_DEMO=1`. Result rows keep their own press highlight
- [ ] Context menu as a `tang-ui` component (design: Components → Context menu), moved out of `crates/app/src/popup.rs` after the phase-3.5-3.6 branch (Permissions tab) merges; open on the anchor icon's lift spring so card and icon move as one
- [ ] App launch: tune the window animation from the icon's bounds (ActivityOptions) to start where the icon's launch press ends
- [x] App labels as the GrapheneOS launcher: plain text, no chip, P (12) in rems, with a soft `bg` copy 1 dp below-right for legibility (`tang_ui::label_text`); the label row height and the label fit test (full name → first word → none) scale with the font size
- [x] Home settings → "Name tags on the home gang" (`HomePrefs.labels`, off by default; old layout.toml files load with it off): hides names under home-grid icons, folders and shortcuts, and the rows tighten to icon height. A separate "Name tags in the drawer & folder gang" (`HomePrefs.drawer_labels`, on by default, as Pixel) covers the drawer and open folders; the dock never labels. Compiles and core-tested; not yet run on the phone
- [ ] Type ramp (7 styles): H1 Shrikhand 34 · H2 Righteous 24 · H3 Righteous 18 · H4 Righteous 16 · P DM Mono 12 · Details DM Mono 10 · Label DM Mono 9 (caps, +20 %); the wordmark is a widget asset (80), not a text style
- [x] Light/dark from the wallpaper's luminance (a near-black wallpaper currently yields a light theme; outlines vanish) — implemented on branch `wallpaper-derived` (eb6b4bc, 26b9029: `palette_mode = "wallpaper"`, per-role hues from WallpaperColors), merged into main (9ff4ce2)
- [ ] Match highlight colour readable on `surface` in both modes
- [x] Popup icon tabs: bolt = Actions, shield = Permissions (Permissions content lands with 3.6); card height = the taller tab, so switching never moves it — done on `phase-3.5-3.6` (606ddc1, d0a9f11: segmented pill, 18 dp glyphs, 48 dp targets), not yet on main — landed with phase-3.5-3.6 (seen on the 10a 2026-11-24)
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

## Phase 4 — Pixel shell ✅
Tang is a full home screen in the Tang style (fcd278f … 42f5b8a, device-checked on the 10a). The grid runs from the status bar to the dock and fills upward from it; its top rows hold widgets: the Tang wordmark (editable Shrikhand text in the theme's colours, 1–3 rows, removable and re-addable from the home menu) and any Android app widget, hosted through `AppWidgetHost` as real Views laid over the GPUI surface (bind dialog, configure activity, size options, long-press → Size · Remove). Pinned apps and the dock come from `layout.toml` (schema 1, atomic, migrated from the old pins, seeded from usage once, read-only for future schemas). Grid columns run 4 … Fit with labels full → first word → none; dense grids get a press-and-hold preview bubble. The dock has its own density, and changes that no longer fit move pins into free cells or ask first. Swipe up opens a spring-driven drawer that shares the search pill: name/T9 filter, suggested apps, A–Z grid with a scrubbable rail and gesture exclusion. One long-press state machine on home, dock, drawer and results opens the popup or lifts the icon into a drag, with Pixel-style Remove / App info / Uninstall targets, target rings, a dock gap and an outcome hint. Shortcuts pin by dragging them out of the popup. Long-press on empty home gives Widgets, Wallpaper & style, Icon shape and Home settings (sliders with a live mini-home, toggles, Hidden apps, default home). HOME follows a tested four-step contract; haptics, reduce motion and ViewConfiguration timings follow the system (the last via a vendored gpui-mobile patch); a crash-loop guard falls back to a plain app list.

Running it on the phone found and fixed a render-thread panic from `request_animation_frame` in event handlers (the crash-loop guard caught it), drawer flings scrolling the grid, popups anchored to the left edge on tiles, rows shrinking under the keyboard, slider pans lost to hover routing and post-release momentum, and app widget Views never placed or laid out at 4×1 px. Two items moved on: the popup's icon tabs ship with Phase 3.7 ("Popup icon tabs", built on `phase-3.5-3.6`), and the 7-day daily-driver run is now part of the Phase 8 daily-driver soak.

## Phase 4.6 — Pixel Launcher parity ✅
Tang matches Pixel Launcher wherever a third-party launcher can (device-checked on the 10a, 2026-11-24). Apps and Chrome can pin shortcuts and widgets via `PinItemRequest` (Tang's own confirm sheet). Notification dots show on home, dock and drawer, with the newest notification in the popup. The drawer has Personal / Work / Private tabs with Pause / Turn on work apps and a private-space lock (the Private tab is untested: there is no private space on the 10a). "Pause app" appears where an app-usage handler exists. Tang hosts any Android widget, placed freely with column spans and an edit mode for moving and resizing (the handles stay clear of the Back-gesture edge). The popup has a Widgets entry with previews. Empty dock slots offer suggestions, and Home rotation is a toggle. User decision: pages are built after all (layout schema 2, page dots, edge-flip drag between pages; Phase 5 owns the pager).

Elsewhere: themed icons and At a Glance → Phase 6; Discover feed → Phase 7; search beyond apps → Phase 8. Not possible for a third-party launcher: recents / overview and the gesture-nav home animation. The 7-day exit gate moved to Phase 8 (daily-driver soak).

## Phase 4.5 — Folders ✅
Folders live on home and the dock; the drawer stays flat (device-checked on the 10a, 2026-11-24). To make a folder, hold a dragged app over another for about 300 ms (a hint pill and an accent ring show). The tile shows a 2×2 preview, or the initial plus a count badge when small. It opens as a centred card that scrolls past 4 rows, with in-place rename. Apps drag out onto home or the dock. Long-press gives Open / Rename / Ungroup / Remove folder… (with a confirm). A folder left with one app dissolves. Home search shows "in ‹folder›", and default names come from the apps' shared category. The core is tested, including the 4→12→4 column and 5→3→5 dock invariant. Simplifications: the folder menu is its own card, and the card closes on lift rather than when the finger leaves it. The "used daily for 7 days" gate moved to Phase 8 (daily-driver soak).

## Phase 5 — Omarchy layer
**Goal:** what makes it this launcher and not a Pixel clone. Design: `design/Tang.figcraft` → "Phase 5 — Omarchy layer".

**Workspaces**
- [x] Named workspaces (Work / Home / Play…), each a **page set**: an ordered, Pixel-style horizontally swipeable list of pages with page dots above the dock. Page kinds: icon grid (any number, own cells), Feed (−1 RSS, Phase 7) and Recordings (Phase 3) as special pre-made pages that go in any slot, any number of times, in any workspace. Workspaces switch only through the **workspace bar** (name chips under the wordmark); swipes move between pages of the current workspace — device-checked (pages, swipes, Recordings page, one swipe = one page, 9959f2c)
- [x] A new workspace starts as Feed | Grid (lands on the grid); migrated layouts keep one grid page. HOME goes to the default workspace's home page. Unavailable special pages (Recordings off outside GrapheneOS until recordings are found; Feed before Phase 7) are skipped, not removed — device-checked
- [x] Page sets are edited in home edit mode only (no Settings editor): add page (grid / Feed / Recordings), remove, reorder, set home page. Design: needs frames — device-checked (add / ✕ / ⌂ / drag-reorder; drag fixed in 44ff66d)
- [ ] `layout.toml` schema 2: `[[workspace.page]]` (id, kind, order), cells and placed widgets carry `page`, `home_page` per workspace; migration 1→2 tested (Phase 4 session owns the grid side)
- [x] Tapping a chip plays a slide animation (outgoing page slides out, incoming slides in from the chip's side, ~250 ms, honours reduce-motion); `CLOCK_TICK` on switch; HOME returns to the default workspace; `>ws` switches with the same animation — device-checked (slide + cross-fade, HOME → default)
- [x] Workspace bar → **"Workspaces" Tang widget** (user decision): placed anywhere like any widget; name chips on one centred `surface` capsule (~90 % opacity), scroll with edge fade; current chip inverted (`text` fill, `bg` label), others plain `text`; chips follow the 3.7 label rule
- [ ] Dock, wordmark and search shared; home cells and folders per workspace (schema from Phase 4); an app may be pinned in several workspaces
- [x] Drag across workspaces: hold a dragged icon over a workspace chip ~400 ms to switch to it (chip highlights, `CLOCK_TICK`), then drop on that page — device-checked (hold over the Workspaces widget's chip; moved, not duplicated)
- [ ] Edit mode (long-press empty home → Edit workspaces): add, rename, reorder by drag, set default, delete (its apps return to the drawer, after confirm)
- [x] Edit-mode cards: mini preview of the workspace's home icons, name + 'default' tag, 'Theme ▾' pill with bg/accent/accent2 swatches and 'Icons: tinted/original' under it; the default workspace has no trash until another is default; '+ New workspace' at the end — device-checked (mini home preview, theme pill, default/trash rules)

**Theme bundles** (Omarchy-style: a theme sets colours, wallpaper and icons) — design: "Theme bundles" row
- [x] Bundle = theme dir: `colors.toml` + `backgrounds/` (one or more images) + icon style (`original` · `tinted` · `pack:‹id›`); bundled: Retro Stripe set, Outrun, Omarchy themes (Tokyo Night, Catppuccin, Gruvbox, Everforest, Nord, Rosé Pine Dawn); user bundles in the themes dir — device-checked (Retro Stripe SVG, Outrun ridges)
- [x] "Wallpaper (auto)" stays the default: no image, colours derived from the system wallpaper (3.5) — device-checked
- [x] Retro Stripe bundle from `design/Tang.figcraft`: six backgrounds (Memphis, Chevron, Topo, Waves, Ribbon, Band) rendered at screen size and cycled with `>theme next`; one `colors.toml` per background built from the nine-colour palette (cream, paper, navy, steel, teal, peach, orange, red, crimson), dark only for Topo, each passing the WCAG AA check — device-checked (Memphis, Chevron; `>theme next`)
- [ ] Config: `theme = "‹bundle id›"` names the default bundle (`"wallpaper"` = Wallpaper (auto)); per-workspace overrides live in `layout.toml`. `palette_mode` and luminance-based light/dark apply only to Wallpaper (auto); a fixed bundle uses its `colors.toml` mode. Old configs keep working (test)
- [x] Tang draws the bundle's wallpaper itself behind its surface (decode once, cached at screen size); the system wallpaper is untouched, so switching is instant and other apps' Material You colours don't churn — device-checked (SVG decode 70–110 ms, cached)
- [x] Bundles without `backgrounds/` (stock Omarchy palettes) get a generated wallpaper from their palette (layered ridges in surface/muted/accent2/accent + `highlight` sun), so every bundle has a thumbnail — device-checked
- [ ] Optional "Also set as system wallpaper" for the default workspace's background (`WallpaperManager`, home and/or lock, on demand) — never on workspace switches
- [ ] Cycle a bundle's backgrounds (`>theme next`, or long-press that bundle's card in the picker; only bundles with more than one background), like Omarchy's background cycling
- [x] Picker: bottom sheet of live preview cards (wallpaper thumbnail, swatches, icon-style chip) in order Wallpaper (auto, default) · Retro Stripe · Outrun · Omarchy themes · user themes · Import…; selection applies instantly — device-checked
- [ ] Picker card = thumbnail, 4 swatches (accent, accent2, muted, highlight), icon-style chip, name and one-line subtitle (wallpaper kind · icon style); current bundle outlined in `accent`; sheet subtitle "Colours, wallpaper and icons together"
- [ ] Import an Omarchy theme folder via SAF: `colors.toml` validated and WCAG-adjusted, backgrounds copied, icon style defaults to tinted

**Per-workspace themes**
- [x] Each workspace picks a bundle or "Same as default" (edit mode shows thumbnail + "Theme ▾") — device-checked
- [x] Switching: during the slide animation each page's wallpaper moves with its page; shared chrome (chips, dock, search) cross-fades between the two themes; popups/drawer use the current workspace's theme — device-checked (dock icons stay real mid-fade)
- [ ] Shared chrome (workspace bar, dock icons, search pill) renders in the current workspace's bundle including its icon style (a `tinted` Work workspace shows tinted dock icons)

**Search-first mode**
- [x] Toggle: on HOME / resume the keyboard opens, the dock hides and a Frequent row sits above the pill; HOME does not dismiss it while the toggle is on; Back hides it for the rest of the visit — device-checked (incl. IME-consumed Back)
- [x] Frequent row = one `tang-ui` card with the top 5 apps by frecency (icons only, 'FREQUENT' caption), tap launches; the Search-first toggle lives in Home settings — device-checked

**Command palette**
- [x] `>` (ABC) or a leading `#` (T9 pad) in the **home** pill switches to commands; the drawer pill never runs commands — device-checked (ABC)
- [x] Commands: `>theme ‹name›`, `>settings ‹page›` (reuses the Phase 3.6 Settings catalog), `>ws ‹n | name›`, `>dock ‹n›`, `>cols ‹n›`; rows show command, description and theme swatches — device-checked (`>theme`, `>ws`, `>dock`, `>cols`, `>settings`)
- [x] Palette rows: '>' alone lists all commands with descriptions; arguments filter live candidates (`>theme to` → matching bundles with swatches); first row highlighted (`muted` fill) and Enter runs it — device-checked
- [ ] Unknown command → "No command" row + "Search for it instead"

**Tang-drawn widgets (user decision, 2026-11-24):** the Tang wordmark, the Workspaces switcher and At a Glance are widgets like any other (Widgets picker "Tang" group, placed / moved / resized / removed, any page of any workspace) but drawn by Tang (negative ids, `tang:` providers in `layout.toml`), so they keep the exact look and the theme cross-fade. The built-in wordmark row, the bar under it and the fixed glance slot migrate into widgets once. Device-checked on the 10a.

**Status (2026-11-24, branch `p5-ui-wip`):** built and almost all device-checked on the 10a. All device-checked: Import… via SAF (an Omarchy folder → copied into files/themes, applied with its backgrounds and tinted icons), "Hang it on" home / lock / both (lock-only verified in `dumpsys wallpaper`), edit-mode drag-reorder, `#` on the T9 pad.

**Exit gate so far:** workspaces (names, order, pages, cells, themes, Tang widgets) survive `adb reboot`: PASS (layout.toml byte-identical, 7b9ffa1). Themed workspace switch frames: GPUI draws on its own Vulkan surface, so `dumpsys gfxinfo` can't see it; Tang logs "ws switch frames" itself. The 10a ran at 60 Hz (peak refresh 60, Smooth Display off): steady 16.7 ms frames, worst 24 ms, ≈0 dropped. At 120 Hz (Smooth Display on for the test, then restored): 10 themed switches, 26–29 frames each, dropped 0 / 1 / 2 / 3 (median 1, worst frame 17.7 ms). 9 of 10 meet ≤ 2; one dropped 3, so the 120 Hz gate is a near-miss (c428cb0). Profiled with simpleperf (security.perf_harden off for the run, restored): main thread ≈ layout 21 %, GPU submit 31 %, Tang render 16 % (dock suggestions 13 %, now cached), ridges 6 %; allocation ≈ ⅓ of it. Re-measured after the fixes (6ef4566): Home → Work stays at 0–4 dropped, but Work → Home (onto the Wallpaper (auto) workspace with the full icon grid + Tang widgets) is consistently slow on slide frames 2–4 (21–41 ms) and the panel drops to 90 Hz for it. Perfetto (GrapheneOS blocks ftrace sched/freq; SurfaceFlinger frametimeline works): over 3 Work → Home slides, 16 of 106 compositor frames janked, all attributed to SurfaceFlinger itself (Scheduling 6, Stuffing 4, CPU Deadline Missed 3, Display HAL 3); no GPU composition. Together with the panel dropping to 90 Hz for exactly these slides, the likely cause is the refresh-rate switch mid-animation, not Tang's draw cost. Fixed: the window votes a fixed 120 Hz while a slide runs (Work → Home then measured 0 dropped ×5), and generated ridges are rasterised once per theme and size and pre-warmed at idle instead of painted as paths every frame (3c455e8; Home → Work had still dropped 4–6). Re-measured on 0f4c999, 10 switches at 120 Hz: 0 0 1 2 0 0 0 0 0 0 dropped, worst frame 14.7 ms. **120 Hz gate: PASS.** One-frame theme switch: **FAIL** on device (screen recording, Miasma → Retro Stripe on home): colours and wallpaper switch in one frame, but icons lag 2 frames (frame 1 new colours + old tinted icons, frame 2 letter placeholders, frame 3 correct) because a changed icon style re-rasterises. Fix: keep the old icon set until the new one is ready and swap it in the same frame as the colours (or pre-rasterise the target bundle's style).

**Exit:** switch theme with home, drawer, popup and a folder card open → colours, wallpaper and icons change in one frame (no mixed frame in a Perfetto capture), no restart; a themed workspace switch drops ≤ 2 frames at 120 Hz (`dumpsys gfxinfo`); workspaces (names, order, cells, folders, themes) survive `adb reboot`.

## Phase 6 — At a Glance + icon theming ✅
Home has a Google-style At a Glance and themed icons (67621a1 … 49d2e2c, device-checked on the 10a). The glance is a Tang-drawn widget (`tang:glance`, Phase 5's widget host, added from Widgets → TANG): plain text on the wallpaper, a headline that is the date or an event within the hour ("Standup in 24 min") with weather after a divider, and at 2 rows a quiet line with the event's time and place, the next alarm within 12 h, and battery only when low or charging. Sizes trim it (no weather under 4 cells, short date at 2). Its data comes only while home is visible: time tick, a calendar `ContentObserver` (`READ_CALENDAR` asked once), next-alarm and battery broadcasts, all unregistered on pause. Taps open the calendar, the event, battery settings, the clock or the weather sheet; long-press gives the widget menu (Size · Glance settings · Weather… · Remove) with caret, glyphs and the glance bright above a scrim. Weather is opt-in: typed city resolved once via Open-Meteo geocoding, then only coordinates + units are sent; a JobScheduler job (instead of WorkManager: no AndroidX here) refreshes every 2/4/6 h only while charging + unmetered; a details sheet shows current, feels/high/low, a 6-hour strip and the update age. Icons: Original, Tinted (API 33 monochrome layer in `accent` on a `surface` tile, letter fallback) and ADW/Nova icon packs with coverage, drawn on whichever of `surface`/`bg` contrasts with the pack's ink, uncovered apps falling back to Tinted with a dot; an Icons picker sheet applies a style instantly to the current bundle. Righteous and DM Mono are bundled (OFL).

Running it on the phone found and fixed a weather fetch race (Turn on's fetch and the first job wrote one temp file and corrupted the cache), sheets whose swipe-down fell through to the notification shade (with Phase 5), Arcticons' white lines vanishing on a light surface tile, Back not closing the sheets, glyphs drawn at a fixed 18 dp in larger boxes, and blank picker previews after schema 2. Two items moved on: the battery exit test is now a Phase 8 daily-driver gate (the 10a is a daily driver, so it is measured during normal use, not 24 h idle), and the battery → settings and alarm → clock taps are checked there too.

## Phase 7 — Feed: RSS reader on the −1 screen
**Goal:** a right swipe from any workspace (where Pixel shows Google Discover) opens your own RSS/Atom feed. Workspaces themselves never swipe; the −1 page is the only horizontal target. No Google, no accounts, no tracking.
**Design:** `design/Tang.figcraft` → "Phase 7 — Feed (−1 page)" (13 frames: Discover-style page, swipe-in, long-press, reader, add menu, add by URL, curated lists, list detail, add list from Git, manage, states, spec). Reuse `tang-ui` cards, rows and popup glyphs, no new primitives

**Status (2026-11-24):** built on `claude/phase-7-implementation-334e35`, **partly device-checked 2026-11-24** on the 10a (p5-ui-wip + Phase 7): Feed page added via Edit pages and moved to the −1 slot, swipe in, empty-state card, Add sheet, Add by URL (typing, discovery + preview, subscribe), hero/compact cards with unread dots and ages, reader view, Back, long-press menu, Why-this sheet, curated lists (both built-ins load: 582 / 420 feeds with category chips) and list detail (checkboxes, HTTP-only rows refused), FeedJob ran on charging + Wi-Fi; second pass (new theme): reader inline links open Vanadium, Manage (rename, typed re-tag → header tag chip), Sort sheet, For-you weights with live preview, pull-to-refresh, mark read on scroll past, colours follow the theme. Fixed after the checks: solid `bg` page (user decision; text over the wallpaper was unreadable), text-only hero without image, feed titles from the feed, drawn checkboxes, read ratio counts only from 3 opened articles. Third pass (feed-log build): OPML import through the system picker (420-feed file → 349 added, 71 HTTP-only refused, 6 ms) then a full refresh of 349 feeds on the phone (635 new, 88 per-feed errors shown as error cards, no crash), tags sheet (feed tags, suggestions ✓/✕, read progress), rules editor (validation, Test on feed), Add a list from Git (GitHub repo → its .opml, keep in sync, outlined in Browse). `tang-feed` crate: parse/dedupe/store/OPML/fetch policy/discovery/thumbnail LRU/ranking/rules/reader/lists, 31 tests incl. 21 real-world fixture feeds; open + rank 500 items in 3 ms on desktop; live smoke (`cargo run -p tang-feed --example smoke -- <opml>`): a 420-feed OPML (349 HTTPS, 71 HTTP-only refused) imports and fetches with no crash, second pass 181 × 304; with parallel fetching (6 workers, page + job) the 349-feed first pass takes 38 s vs 250 s sequential, second pass 0 new (no churn). Thumbnail decode (PNG/JPEG/WebP, ≤ 640 px, BGRA) is desktop-tested. Fourth pass (feed log, 350 feeds, 662 items, 60 Hz): page-open refresh of 348 feeds in ~47 s (was ~4 min); −1 page open 118–132 ms with 662 items after building only cards near the viewport and refreshing after the stored list loads (was 188 ms; scroll was 8 fps with all 665 cards built); scroll now 45–60 fps, median ~50 — **below the 60 fps exit target**; the cost isn't the card count any more (12 vs 24 cards built made no difference), so it needs a frame profile of the root view. Redrawing only when the card window / read marks / pull state change lifted it slightly (46–60, median 53). Thumbnails render on the device (hero/compact images from a feed with media). Android: `FeedJob` (JobScheduler, charging + unmetered, 2 h, Rust refresh), TLS roots from the system CA store, links open in Vanadium. UI in `crates/app/src/feed_view.rs`. Simplifications: errors/penalties use `danger()` (the theme's design-`accent2` role); thumbnails also load on metered while the page is open (the page-open rule).

**Core (`feed` crate, desktop-testable)**
- [x] Subscriptions, parse RSS/Atom/JSON Feed with `feed-rs`; dedupe by GUID, then link, then title+date hash
- [x] Store: SQLite (`rusqlite`, bundled) for items + read/unread state; subscriptions/tags mirrored in TOML so config export (Phase 8) carries them; retention cap (default 500 items/feed or 30 days, read items pruned first)
- [x] OPML import/export (OPML outline groups ↔ tags); round-trip test: import → export is byte-equivalent outline structure
- [x] Unit tests on a fixture set of ≥ 20 real-world feeds (malformed dates, relative links, missing GUIDs, HTML in titles)

**Network & battery** (same rules as the glance)
- [x] HTTPS only (`ureq` + rustls, system CA store); HTTP feeds refused with a visible reason; fixed generic User-Agent, no cookies, no referrer, no analytics, no third-party proxies or favicon services
- [x] Conditional GET (ETag/Last-Modified); per-feed exponential backoff (honour `Retry-After`/`ttl`, cap 24 h); 5 MB response cap; per-fetch timeout 15 s
- [x] Refresh on −1 open (only feeds older than 15 min) + periodic WorkManager job (via Java shell) constrained to charging AND unmetered, ≥ 2 h interval; no alarms, no wake locks, no foreground service; never wakes the device otherwise
- [x] Images: thumbnails fetched only on unmetered (or when the −1 page is open), cached on disk with a size cap (default 50 MB, LRU)

**−1 page UI** (Tang design system)
- [x] Global page (one feed, outside workspaces), opened by a right swipe on empty home or the top region (wordmark, glance, workspace bar) — swipes that start on an icon belong to the drag / dense-preview state machine; left swipe / Back returns to the workspace you came from, HOME follows the HOME contract; respects reduce-motion
- [x] Pinned header (wordmark-style title in Shrikhand, tag filter, refresh glyph, last-updated age in DM Mono) over a scrolling list
- [x] Layout modelled on Pixel's Discover page: one large hero card (image on top, source · age, title) followed by compact cards (title left, thumbnail right, ⋮ menu); titles up to 3 lines in cards
- [x] Item = `tang-ui` card: theme `surface` fill, 2 dp `text` outline, blur-free `accent` offset shadow; title in Righteous up to 3 lines in cards (ellipsis on the 3rd), one line elsewhere, source · age in DM Mono `text_dim`, optional thumbnail (fixed aspect, cropped); unread marked by an `accent` dot and `text` titles, read items in `text_dim`
- [x] Colours follow the active workspace's theme bundle (`bg/surface/text/text_dim/accent/muted`); no hard-coded colours
- [x] Pull-to-refresh; mark read on scroll past (toggleable) and on open; long-press item → popup (Mark unread · Open in browser · Share · Mute feed) using the existing popup overflow rules
- [x] Empty / offline / error states as cards (no toasts): "No feeds — add one", "Offline · showing cached", per-feed error with last success age
- [x] State cards have one action each: empty → "Add feeds", per-feed error → feed settings from its ⋮ overflow or long-press, no button on the card (user decision 2026-11-24; "retrying with backoff"), offline → "Last refreshed N ago. Pull to retry"

**Ranking** — design: "Feed ranking: algorithms, tags, bring your own" row
- [x] Algorithm picker in the feed header: **Latest** · **Unread first** · **Balanced** (max 3 in a row per feed) · **For you** · **Digest** (top 5 per tag, twice a day, shown as a card) · user rules files; choice stored per device, applies live
- [x] Picker sheet "Sort your feed": row per algorithm with description, selected highlighted, "Edit" on For you and user rules/scripts, "+ New rules file · Import…" at the bottom, subtitle that scoring stays on the phone; feed header shows the entry point
- [x] Signals, stored only in the local SQLite store: read ratio = visible reader time ÷ (words / 230 wpm), capped at 1; opened vs scrolled past; scroll depth; share; mute; "Show less like this"
- [x] Personal reading speed: start from 230 wpm (a common average, not measured for you) and learn your own from articles you clearly finish (scrolled to the end, read ratio 0.6–1.5 at the current estimate); a running median, clamped 120–500 wpm, shown and resettable in feed settings; read ratio then uses your speed
- [x] Tags: yours (weights −3 … +3, managed in "Your tags"), from the feed (`<category>`), and suggested by keyword extraction (YAKE / TF-IDF over your own library, no server); suggestions become yours only when you keep them (✓ / ✕ on the article's tag sheet)
- [x] Article tag sheet: Yours (filled `accent`), From the feed (outlined), Suggested (✓ / ✕), "+ add a tag…" field and read progress ("read 3:40 of ~4:10 · read ratio 0.88"); "Your tags" screen: row per tag with article count and − / + stepper (−3…+3, positive `accent`, negative `accent2`, 0 dim)
- [x] **For you**: score = w_r·recency + w_t·Σ tag weights + w_f·feed read ratio + w_p·feed priority, then diversity and an exploration slice (default 10 % random unread)
- [x] Bring your own, level 1 — **weights**: sliders for every term with a live preview of the top items
- [x] Weights sliders: Recency, Read ratio, Tag affinity, Feed priority, Diversity, Exploration (default 10 %), each with end labels; "PREVIEW · top of your feed" shows top 3 live
- [x] Bring your own, level 2 — **rules**: a TOML file (`base = "for_you"` + `[[rule]] if = {tag | source | age_lt | read_ratio_feed_gt} → add | mul | hide`), validated on save, "Test on feed" reports how many items change; import / share as a file
- [x] Rules editor: line-numbered TOML applied top to bottom; status "✓ valid · N rules" or the parse error; "Test on feed" → "Changes X of Y items: n hidden, n boosted, n halved"; Save
- [x] **Why you're seeing this** on every item: per-term score bars, total score and rank; "Show less like this" lowers the matching tags; "Edit tags"
- [x] Each Why-this term shows a plain-language reason (matched tags + weights, your finish rate for the feed, age, diversity penalty, exploration) and a signed value; penalties in `accent2`
- [x] Tests: deterministic ranking fixtures per algorithm; rules parser round-trip; read-ratio maths (pauses, backgrounding, very short articles)

**Reading**
- [x] Open article: in-app reader view (readability extraction, themed with Tang fonts/roles, no remote JS, images lazy and optional) or hand off to Vanadium (per-feed default, Custom Tabs not used)
- [x] Links inside reader open in Vanadium; nothing is prefetched
- [x] Reader chrome: back chevron + source name, "Open in Vanadium" button top-right, hero image, title, and "source · age · N min read" under it

**Manage feeds**
- [x] "+" in the header opens **Add to your feed**: Add a feed by URL · Browse curated lists · Add a list from Git · Import OPML
- [x] Add by URL with auto-discovery (`<link rel="alternate">` + common paths) from a site URL; lists the feeds found, previews their first items, pick a tag, Subscribe; HTTP-only feeds refused with a reason
- [x] **Curated lists**: built-in sources are GitHub repos of OPML files (e.g. `plenaryapp/awesome-rss-feeds` by category, `kilimchoi/engineering-blogs`) — verify each repo and file path before shipping; browse categories → select feeds (already-subscribed shown checked + disabled) → "Add N feeds · tag X"; fetched from `raw.githubusercontent.com` only while the Browse sheet is open
- [x] List detail: "Select all" row with live "N selected", feed rows (name + host, checkbox), already-subscribed rows labelled "subscribed"; button "Add N feeds · tag X"
- [x] **Your own lists from Git**: any HTTPS Git host (GitHub / GitLab / Codeberg…) or a direct OPML URL; Tang lists the repo's `.opml` files to pick from; optional "Keep in sync" re-reads the list only when Browse lists is opened (never in the background) and offers new feeds, never auto-adds them
- [x] Browse lists sheet: one card per list (built-ins, then your Git lists outlined in `accent`) with category chips and feed counts ("Tech · 34"), "+ Add a list from Git…" at the bottom; Add-from-Git lists each `.opml` found ("2 groups · 15 feeds") as checkboxes, "Keep in sync" toggle, "Add list" button
- [x] Manage feeds: feeds grouped by tag with status (age · muted · error + last success); lists with their source and sync state
- [x] Manage screen: header "N feeds · M lists"; per-feed ⋮ (remove, rename, re-tag); muted feeds in `text_dim`, errored feeds in `accent2`; list rows "N feeds from this list" / "in sync · N feeds"
- [x] Remove, rename, re-tag; per-feed: mute, refresh interval floor, open-in default
- [x] Removable like the glance: `feed = false` disables the −1 page entirely (no swipe target, no scheduled work, store untouched); toggle in Home settings and Feed settings
  - [x] Long-press home menu shows "Add: Feed page" while it is off (same pattern as the glance / wordmark Add rows)

**Exit measurement:** `files/feed-log.csv` on the phone (`crates/feed/src/flog.rs`: every HTTP request with host + kind + ui/job, page-open latency with item/feed counts, scroll fps per gesture, reads, OPML imports, Browse-lists window, job runs with screen/charging/unmetered at start). `scripts/feed-report.sh start` marks the start; `scripts/feed-report.sh report` evaluates the Phase 7 exit tests and the Phase 8 feed gates (also reading `feeds.toml`, `dumpsys batterystats --charged` and logcat crash-loop fallbacks) and prints PASS / ---- per test.

**Exit:**
- [x] −1 page opens in < 150 ms [proposed] from cached store with 500 items (2026-11-24, 10a: 118–132 ms with 631–662 items)
- [ ] Scrolling holds 60 fps on the 10a [proposed] — paint-counted median ~54 fps at 60 Hz (49–60 per gesture). Ruled out: card count (12 vs 24 built), per-frame SQLite / subscription clones, per-event notify. Next: Perfetto trace of a feed scroll
- [x] OPML import of a 100-feed file completes and all valid feeds fetch without crash (2026-11-24 on the 10a: 420-feed file, 349 added, 71 HTTP-only refused, full refresh, no crash-loop fallback)
- Week-long feed gates (reading, battery, network) moved to Phase 8 → Daily-driver soak (user decision 2026-11-24)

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

**Search (moved from Phase 4.6; the one feature exception here)**
- [ ] Search beyond apps: contacts (`READ_CONTACTS`-gated source, its own min query length), web suggestions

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
- [ ] Daily-driver soak passed (both gates below)
- [ ] v1.0 tag, signed APK published to F-Droid/Accrescent submission

### Daily-driver soak (moved from Phases 4.5 / 4.6)
Goal: prove Tang can be the only home screen. These are time-based gates, so they run on the user's phone while other phases continue; started early (2026-11-24) so it is done by release.

Evidence is recorded automatically: Tang writes `files/soak.toml`, one record per local day, and logs each event to logcat as `tang soak: …`. Each record holds:
- process starts and crash-loop-guard fallbacks;
- default-home checks (one per resume) and how many found Tang was not the default;
- the distinct folders used (opened, or an app launched from one);
- the number of app launches.

To judge the gates, run `scripts/soak-report.sh`. It pulls the file over adb (read-only) and judges it with `launcher_core::soak`, the same code the app records with. It prints a per-day table, the best streak for each gate and recent breaks. A day with no record breaks a streak.

- [x] Soak logger (`crates/core/src/soak.rs`, tested) and report (`scripts/soak-report.sh`)
- [ ] **Daily driver:** 7 consecutive days on the 10a. On each day Tang is the default home at every check, with zero crash-loop-guard fallbacks. Counting since 2026-11-24, the first build with the logger (installed build 69c20b7 = main + Phases 5–6 + soak).
- [ ] **Folders:** ≥ 3 distinct folders used on each of 7 consecutive days.
- [ ] **Glance battery (moved from Phase 6):** over a day of normal use with the glance on, Tang's glance log (`files/glance-log.csv`, screen state per event) shows no glance work with the screen off, `dumpsys batterystats --charged` shows 0 Tang wakeup alarms and 0 Tang wake locks, and the weather job runs only while charging + unmetered. Judge with `scripts/glance-battery.sh report` (logging started 2026-11-24 15:28 with `start`).
- [ ] **Glance taps (moved from Phase 6):** on the device, the battery line opens battery settings and the alarm line opens the clock app (date, event and weather taps are already checked).
- [ ] **Feed (moved from Phase 7):** evidence is `files/feed-log.csv`, judged by `scripts/feed-report.sh report` (start the clock with `scripts/feed-report.sh start`).
  - [ ] A week of reading news from the −1 page instead of another app (≥ 20 feeds subscribed; ≥ 7 distinct days with an article read)
  - [ ] Battery stats over 24 h show zero Tang wake-ups/alarms and background work only while charging (plugged in) + unmetered
  - [ ] Network capture during the week shows requests only to subscribed feed/article hosts, plus list hosts (`raw.githubusercontent.com` / your Git host) only at moments the Browse lists sheet was open

## Later
- Android AppWidgets (`AppWidgetHost` via native views over the Rust surface); Tang's own widgets are Phase 6
- Notification dots
- Custom GrapheneOS build making this the system launcher (gestures/Recents)
