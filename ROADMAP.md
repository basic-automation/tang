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

## Phase 3.7 — Retro design system (`tang-ui`) ✅
Every surface now shares one retro look derived from the wallpaper: all colours come from theme roles, every size follows the power-of-two rule, and type is in rems that follow the system font size. `tang-ui` holds the shared components: card, search pill (Live / Loading / Error / Disabled / Read-only), letter tile, tag, hard shadow, app icon (system shape or Home settings override), label text, menu row, round button, toggle, context menu, results list, recording row, `chip_row` and `hint`, plus the 7-style type ramp in the bundled Shrikhand, Righteous and DM Mono (DM Mono is the window default; Label tracking and DM Mono Medium are recorded as not possible on the gpui-mobile fork). The search pill is inverted, shared by search and the drawer filter, and animates focus, presses, typed characters, the noodle caret and a head shake on no match. The long-press menu is Pixel-style with Actions and Permissions tabs; folder, home and widget menus use the same rows. Results are condensed (M) and animated (N); round buttons, toggles, the menu (Q: notch grow, tab slide without overlap, shortcut lift that pins only when dragged out, 8 dp overscroll, disabled shake) and chips / drag hint (R) have motion, all end-state-only under reduce motion. Accessibility: 48 dp hits and nodes on result rows, menu rows, tabs, edit screens, Feed header and At a Glance; labels on page dots, folder tiles, workspace chips, menus, editors, Feed cards, chips, reader and the A–Z rail; spoken labels match visible Tang text. Grid labels follow full → first word → none at every font scale; menu rows and titles may ellipsize. The app launch passes a scale-up from the icon, but Android 16 plays its own launch transition for third-party homes (recorded as a platform limit). Workspace rename now replaces the prefilled name.

Device-verified on the 10a at font scale 1.0 and 2.0 in light and dark (main 8786111 and the p37-close close-out, merged): caret static at animator scale 0, live font changes, menu tabs and long-press, Recordings and Feed chips, drag hint, folder header, workspace switching (chips, `>ws`, HOME, relaunch), edit screens, Feed at 2.0, no crashes. Remaining gaps and their checks moved to Phase 8 → Accessibility.

## Phase 4 — Pixel shell ✅
Tang is a full home screen in the Tang style (fcd278f … 42f5b8a, device-checked on the 10a). The grid runs from the status bar to the dock and fills upward from it; its top rows hold widgets: the Tang wordmark (editable Shrikhand text in the theme's colours, 1–3 rows, removable and re-addable from the home menu) and any Android app widget, hosted through `AppWidgetHost` as real Views laid over the GPUI surface (bind dialog, configure activity, size options, long-press → Size · Remove). Pinned apps and the dock come from `layout.toml` (schema 1, atomic, migrated from the old pins, seeded from usage once, read-only for future schemas). Grid columns run 4 … Fit with labels full → first word → none; dense grids get a press-and-hold preview bubble. The dock has its own density, and changes that no longer fit move pins into free cells or ask first. Swipe up opens a spring-driven drawer that shares the search pill: name/T9 filter, suggested apps, A–Z grid with a scrubbable rail and gesture exclusion. One long-press state machine on home, dock, drawer and results opens the popup or lifts the icon into a drag, with Pixel-style Remove / App info / Uninstall targets, target rings, a dock gap and an outcome hint. Shortcuts pin by dragging them out of the popup. Long-press on empty home gives Widgets, Wallpaper & style, Icon shape and Home settings (sliders with a live mini-home, toggles, Hidden apps, default home). HOME follows a tested four-step contract; haptics, reduce motion and ViewConfiguration timings follow the system (the last via a vendored gpui-mobile patch); a crash-loop guard falls back to a plain app list.

Running it on the phone found and fixed a render-thread panic from `request_animation_frame` in event handlers (the crash-loop guard caught it), drawer flings scrolling the grid, popups anchored to the left edge on tiles, rows shrinking under the keyboard, slider pans lost to hover routing and post-release momentum, and app widget Views never placed or laid out at 4×1 px. Two items moved on: the popup's icon tabs ship with Phase 3.7 ("Popup icon tabs", built on `phase-3.5-3.6`), and the 7-day daily-driver run is now part of the Phase 8 daily-driver soak.

## Phase 4.6 — Pixel Launcher parity ✅
Tang matches Pixel Launcher wherever a third-party launcher can (device-checked on the 10a, 2026-11-24). Apps and Chrome can pin shortcuts and widgets via `PinItemRequest` (Tang's own confirm sheet). Notification dots show on home, dock and drawer, with the newest notification in the popup. The drawer has Personal / Work / Private tabs with Pause / Turn on work apps and a private-space lock (the Private tab is untested: there is no private space on the 10a). "Pause app" appears where an app-usage handler exists. Tang hosts any Android widget, placed freely with column spans and an edit mode for moving and resizing (the handles stay clear of the Back-gesture edge). The popup has a Widgets entry with previews. Empty dock slots offer suggestions, and Home rotation is a toggle. User decision: pages are built after all (layout schema 2, page dots, edge-flip drag between pages; Phase 5 owns the pager).

Elsewhere: themed icons and At a Glance → Phase 6; Discover feed → Phase 7; search beyond apps → Phase 8. Not possible for a third-party launcher: recents / overview and the gesture-nav home animation. The 7-day exit gate moved to Phase 8 (daily-driver soak).

## Phase 4.5 — Folders ✅
Folders live on home and the dock; the drawer stays flat (device-checked on the 10a, 2026-11-24). To make a folder, hold a dragged app over another for about 300 ms (a hint pill and an accent ring show). The tile shows a 2×2 preview, or the initial plus a count badge when small. It opens as a centred card that scrolls past 4 rows, with in-place rename. Apps drag out onto home or the dock. Long-press gives Open / Rename / Ungroup / Remove folder… (with a confirm). A folder left with one app dissolves. Home search shows "in ‹folder›", and default names come from the apps' shared category. The core is tested, including the 4→12→4 column and 5→3→5 dock invariant. Simplifications: the folder menu is its own card, and the card closes on lift rather than when the finger leaves it. The "used daily for 7 days" gate moved to Phase 8 (daily-driver soak).

## Phase 5 — Omarchy layer ✅
Tang has workspaces, theme bundles and a command palette (p5-ui-wip → main 7598cd4 … 79ae2f4, device-checked on the 10a, 2026-11-24). A workspace is a Pixel-style page set: any number of grid pages plus Feed and Recordings pages in any slot, page dots, one swipe = one page. New workspaces start as Feed | Grid. Layout schema 2 keeps pages, cells, widgets and per-workspace themes, and survives `adb reboot`. Workspaces switch only by chip: the Workspaces widget, the home long-press menu, `>ws`, or holding a dragged icon over a chip. Each page's wallpaper slides with it while the shared chrome cross-fades. Home edit mode edits workspaces and pages: mini previews, theme pill, add / remove / set home / set default / delete with confirm, and drag-reorder. A theme bundle is colours + wallpaper + icon style. Built in: Wallpaper (auto) (the default, derived from the system wallpaper), Retro Stripe with six cycling backgrounds, Outrun, and the Omarchy themes, which get generated ridge wallpapers. Omarchy theme folders import via SAF, WCAG-adjusted, with tinted icons. The picker can also hang a bundle's wallpaper on the system home screen, lock screen or both. Search-first mode opens the keyboard with a Frequent row on HOME. `>` (ABC) or `#` (T9) turns the home pill into a command palette: theme, settings, ws, dock, cols. The wordmark, the Workspaces switcher and At a Glance became Tang-drawn widgets (user decision).

Exit gate: **PASS**. Reboot keeps everything. Themed workspace switches drop ≤ 2 frames at 120 Hz (10 runs: 0 0 1 2 0 0 0 0 0 0, worst 14.7 ms) after two fixes: a fixed 120 Hz refresh vote while a slide runs (Perfetto blamed SurfaceFlinger mode switches) and generated ridges rasterised once and pre-warmed instead of drawn as paths every frame. A default-theme switch changes colours, wallpaper and icons in one frame, verified frame by frame in a screen recording. The new icon style renders while the old set stays up, then everything commits together (1 s cap). Running it on the phone also found and fixed: IME Back never reaching Tang, a double page flip from fling momentum, the shade pulled after closing sheets, edit-mode card drags that never moved (the long press must be claimed with `prevent_default`), and a pink, drifting menu close. Moved on: spec Q/R motion → Phase 3 (`q-motion`).

## Phase 6 — At a Glance + icon theming ✅
Home has a Google-style At a Glance and themed icons (67621a1 … 49d2e2c, device-checked on the 10a). The glance is a Tang-drawn widget (`tang:glance`, Phase 5's widget host, added from Widgets → TANG): plain text on the wallpaper, a headline that is the date or an event within the hour ("Standup in 24 min") with weather after a divider, and at 2 rows a quiet line with the event's time and place, the next alarm within 12 h, and battery only when low or charging. Sizes trim it (no weather under 4 cells, short date at 2). Its data comes only while home is visible: time tick, a calendar `ContentObserver` (`READ_CALENDAR` asked once), next-alarm and battery broadcasts, all unregistered on pause. Taps open the calendar, the event, battery settings, the clock or the weather sheet; long-press gives the widget menu (Size · Glance settings · Weather… · Remove) with caret, glyphs and the glance bright above a scrim. Weather is opt-in: typed city resolved once via Open-Meteo geocoding, then only coordinates + units are sent; a JobScheduler job (instead of WorkManager: no AndroidX here) refreshes every 2/4/6 h only while charging + unmetered; a details sheet shows current, feels/high/low, a 6-hour strip and the update age. Icons: Original, Tinted (API 33 monochrome layer in `accent` on a `surface` tile, letter fallback) and ADW/Nova icon packs with coverage, drawn on whichever of `surface`/`bg` contrasts with the pack's ink, uncovered apps falling back to Tinted with a dot; an Icons picker sheet applies a style instantly to the current bundle. Righteous and DM Mono are bundled (OFL).

Running it on the phone found and fixed a weather fetch race (Turn on's fetch and the first job wrote one temp file and corrupted the cache), sheets whose swipe-down fell through to the notification shade (with Phase 5), Arcticons' white lines vanishing on a light surface tile, Back not closing the sheets, glyphs drawn at a fixed 18 dp in larger boxes, and blank picker previews after schema 2. Two items moved on: the battery exit test is now a Phase 8 daily-driver gate (the 10a is a daily driver, so it is measured during normal use, not 24 h idle), and the battery → settings and alarm → clock taps are checked there too.

## Phase 7 — Feed: RSS reader on the −1 screen
**Goal:** a right swipe from any workspace (where Pixel shows Google Discover) opens your own RSS/Atom feed. Workspaces themselves never swipe; the −1 page is the only horizontal target. No Google, no accounts, no tracking.
**Design:** `design/Tang.figcraft` → "Phase 7 — Feed (−1 page)" (13 frames: Discover-style page, swipe-in, long-press, reader, add menu, add by URL, curated lists, list detail, add list from Git, manage, states, spec). Reuse `tang-ui` cards, rows and popup glyphs, no new primitives

**Status (2026-11-24): COMPLETE.** Exit passed (60 fps accepted at ~57, engine-bound); week-long feed gates live in Phase 8.  built on `claude/phase-7-implementation-334e35`, **partly device-checked 2026-11-24** on the 10a (p5-ui-wip + Phase 7): Feed page added via Edit pages and moved to the −1 slot, swipe in, empty-state card, Add sheet, Add by URL (typing, discovery + preview, subscribe), hero/compact cards with unread dots and ages, reader view, Back, long-press menu, Why-this sheet, curated lists (both built-ins load: 582 / 420 feeds with category chips) and list detail (checkboxes, HTTP-only rows refused), FeedJob ran on charging + Wi-Fi; second pass (new theme): reader inline links open Vanadium, Manage (rename, typed re-tag → header tag chip), Sort sheet, For-you weights with live preview, pull-to-refresh, mark read on scroll past, colours follow the theme. Fixed after the checks: solid `bg` page (user decision; text over the wallpaper was unreadable), text-only hero without image, feed titles from the feed, drawn checkboxes, read ratio counts only from 3 opened articles. Third pass (feed-log build): OPML import through the system picker (420-feed file → 349 added, 71 HTTP-only refused, 6 ms) then a full refresh of 349 feeds on the phone (635 new, 88 per-feed errors shown as error cards, no crash), tags sheet (feed tags, suggestions ✓/✕, read progress), rules editor (validation, Test on feed), Add a list from Git (GitHub repo → its .opml, keep in sync, outlined in Browse). `tang-feed` crate: parse/dedupe/store/OPML/fetch policy/discovery/thumbnail LRU/ranking/rules/reader/lists, 31 tests incl. 21 real-world fixture feeds; open + rank 500 items in 3 ms on desktop; live smoke (`cargo run -p tang-feed --example smoke -- <opml>`): a 420-feed OPML (349 HTTPS, 71 HTTP-only refused) imports and fetches with no crash, second pass 181 × 304; with parallel fetching (6 workers, page + job) the 349-feed first pass takes 38 s vs 250 s sequential, second pass 0 new (no churn). Thumbnail decode (PNG/JPEG/WebP, ≤ 640 px, BGRA) is desktop-tested. Fourth pass (feed log, 350 feeds, 662 items, 60 Hz): page-open refresh of 348 feeds in ~47 s (was ~4 min); −1 page open 118–132 ms with 662 items after building only cards near the viewport and refreshing after the stored list loads (was 188 ms; scroll was 8 fps with all 665 cards built); scroll now 45–60 fps, median ~50 — **below the 60 fps exit target**; the cost isn't the card count any more (12 vs 24 cards built made no difference), so it needs a frame profile of the root view. Redrawing only when the card window / read marks / pull state change lifted it slightly (46–60, median 53). Thumbnails render on the device (hero/compact images from a feed with media). Android: `FeedJob` (JobScheduler, charging + unmetered, 2 h, Rust refresh), TLS roots from the system CA store, links open in Vanadium. UI in `crates/app/src/feed_view.rs`. Simplifications: errors/penalties use `danger()` (the theme's design-`accent2` role); thumbnails also load on metered while the page is open (the page-open rule).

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
- [x] Scrolling holds 60 fps on the 10a [proposed] — accepted at ~57 fps by the user (2026-11-24); remaining drops are engine pacing. Detail: — 2026-11-24 trace: SurfaceFlinger composited ~57 fps, all on time (632/670 intervals at one vsync, 36 one late); paint-counted 52–61 fps per swipe, median ~57. Tang's own per-frame CPU is small: root render p50 1.0 ms, render→list paint p50 5–6 ms / p90 ≤ 7.4 ms (budget 16.7 ms). So the remaining drops are in gpui-mobile's frame pacing / present, not feed code — an engine issue for the user to decide on (accept ~57 for Phase 7, or open engine work). Perfetto app sections don't reach the trace on GrapheneOS; timings come from feed-log `frames` events.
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
- [ ] Carried from 3.7 (found on the 10a at p37-close feb79e8):
  - [ ] Wordmark and date drawn on the wallpaper reach ~1.25:1 on a cream wallpaper (the halo is cream too); pick text/halo by measured contrast against the wallpaper region — design decision needed. Check: contrast ≥ 3:1 on the retro-stripe and a dark wallpaper, light and dark palettes
  - [ ] Drawer A–Z rail: a swipe down starting on the rail must close the drawer; at font 2.0 the right icon column must not run under the rail; in dark at 2.0 a rail jump must not hide the target row under the filter pill. Check: swipe from the rail, tap M at 1.0/2.0 light/dark
  - [ ] Search result rows are 40 dp at font 1.0 (condensed rows, user decision M) — re-decide against the 48 dp rule. Check: uiautomator row nodes ≥ 126 px or the exception documented
  - [ ] A11y tree: popup action/permission row nodes overlap neighbours by ~24 px and the tab strip by 5 px; Feed cards stay reachable behind the ⋮ menu; the home folder node and page node stay reachable behind the drawer; a partly scrolled Feed card overlaps the chip row by 7 px. Check: uiautomator dumps with no overlapping clickables and nothing reachable behind an open menu/drawer
  - [ ] Unlabelled controls: Feed error cards and their ⋮, reader "Tap to load image" buttons and links. Check: every clickable has a label
  - [ ] Feed scrolling marks items read during testing — device checks need a feed.db backup/restore step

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
