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
The launcher's brain lives in platform-free crates that test on the desktop (e189af6). `tang-core` holds the app model, fuzzy search ranked by match quality plus frecency (Helix's `nucleo-matcher`), T9 keypad search ("744" → Signal), and `config.toml` / `state.toml` persistence with atomic writes. `tang-theme` reads Omarchy's `colors.toml` format unchanged, bundles eight stock Omarchy palettes, picks up `~/.config/omarchy/themes` and live-reloads the active theme.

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
Every surface now shares one retro look derived from the wallpaper: all colours come from theme roles, every size follows the power-of-two rule, and type is in rems that follow the system font size. `tang-ui` holds the shared components: card, search pill (Live / Loading / Error / Disabled / Read-only), letter tile, tag, hard shadow, app icon (system shape or Home settings override), label text, menu row, round button, toggle, context menu, results list, recording row, `chip_row` and `hint`, plus the 7-style type ramp in the bundled Shrikhand, Righteous and DM Mono (DM Mono is the window default; Label tracking and DM Mono Medium are recorded as not possible on the gpui-mobile fork). The search pill is inverted, shared by search and the drawer filter, and animates focus, presses, typed characters, the noodle caret and a head shake on no match. The long-press menu is Pixel-style with Actions and Permissions tabs; folder, home and widget menus use the same rows. Results are condensed (M) and animated (N); round buttons, toggles, the menu (Q: notch grow, tab slide without overlap, shortcut lift that pins only when dragged out, 8 dp overscroll, disabled shake) and chips / drag hint (R) have motion, all end-state-only under reduce motion. Accessibility: 48 dp hits and nodes on result rows, menu rows, tabs, edit screens, Feed header and The Lowdown; labels on page dots, folder tiles, workspace chips, menus, editors, Feed cards, chips, reader and the A–Z rail; spoken labels match visible Tang text. Grid labels follow full → first word → none at every font scale; menu rows and titles may ellipsize. The app launch passes a scale-up from the icon, but Android 16 plays its own launch transition for third-party homes (recorded as a platform limit). Workspace rename now replaces the prefilled name.

Device-verified on the 10a at font scale 1.0 and 2.0 in light and dark (main 8786111 and the p37-close close-out, merged): caret static at animator scale 0, live font changes, menu tabs and long-press, Recordings and Feed chips, drag hint, folder header, workspace switching (chips, `>ws`, HOME, relaunch), edit screens, Feed at 2.0, no crashes. Remaining gaps and their checks moved to Phase 8 → Accessibility.

## Phase 4 — Pixel shell ✅
Tang is a full home screen in the Tang style (fcd278f … 42f5b8a, device-checked on the 10a). The grid runs from the status bar to the dock; rows are absolute from the top like Launcher3 (items stay where you put them, no gravity toward the dock; older layouts were converted once, `top_anchored`); its top rows hold widgets: the Tang wordmark (editable Shrikhand text in the theme's colours, 1–3 rows, removable and re-addable from the home menu) and any Android app widget, hosted through `AppWidgetHost` as real Views laid over the GPUI surface (bind dialog, configure activity, size options, long-press → Size · Remove). Pinned apps and the dock come from `layout.toml` (schema 1, atomic, migrated from the old pins, seeded from usage once, read-only for future schemas). Grid columns run 4 … Fit with labels full → first word → none; dense grids get a press-and-hold preview bubble. The dock has its own density. A grid size change never unpins: what no longer fits overflows to the page on its right in the same workspace, or a new page inserted there (pixel-parity). Swipe up opens a spring-driven drawer that shares the search pill: name/T9 filter, suggested apps, A–Z grid with a scrubbable rail and gesture exclusion. One long-press state machine on home, dock, drawer and results opens the popup or lifts the icon into a drag, with Launcher3's Remove / Uninstall targets (App info stays in the popup), target rings and an outcome hint. Home and dock are both grids that use the widget reorder solver (pixel-parity): resting over an occupied cell for 650 ms slides the neighbours aside, a drop pushes them, a full page can be rearranged, and the dock keeps every app in its slot (a removal leaves a gap; a full dock rejects instead of swapping). Shortcuts pin by dragging them out of the popup. Long-press on empty home gives Widgets, Wallpaper & style, Icon shape and Home settings (sliders with a live mini-home, toggles, Hidden apps, default home). HOME follows a tested four-step contract; haptics, reduce motion and ViewConfiguration timings follow the system (the last via a vendored gpui-mobile patch); a crash-loop guard falls back to a plain app list.

Running it on the phone found and fixed a render-thread panic from `request_animation_frame` in event handlers (the crash-loop guard caught it), drawer flings scrolling the grid, popups anchored to the left edge on tiles, rows shrinking under the keyboard, slider pans lost to hover routing and post-release momentum, and app widget Views never placed or laid out at 4×1 px. Two items moved on: the popup's icon tabs ship with Phase 3.7 ("Popup icon tabs", built on `phase-3.5-3.6`), and the 7-day daily-driver run is now part of the Phase 8 daily-driver soak.

## Phase 4.6 — Pixel Launcher parity ✅
Tang matches Pixel Launcher wherever a third-party launcher can (device-checked on the 10a, 2026-11-24). Apps and Chrome can pin shortcuts and widgets via `PinItemRequest` (Tang's own confirm sheet). Notification dots show on home, dock and drawer, with the newest notification in the popup. The drawer has Personal / Work / Private tabs with Pause / Turn on work apps and a private-space lock (the Private tab is untested: there is no private space on the 10a). "Pause app" appears where an app-usage handler exists. Tang hosts any Android widget, placed freely with column spans and an edit mode for moving and resizing (the handles stay clear of the Back-gesture edge). The popup has a Widgets entry with previews. Home rotation is a toggle. (Dock suggestions were later removed by user decision: the dock behaves exactly like the home grid; empty slots stay empty.) User decision: pages are built after all (layout schema 2, page dots, edge-flip drag between pages; Phase 5 owns the pager).

Elsewhere: themed icons and The Lowdown → Phase 6; Discover feed → Phase 7; search beyond apps → Phase 8. Not possible for a third-party launcher: recents / overview and the gesture-nav home animation. The 7-day exit gate moved to Phase 8 (daily-driver soak).

## Phase 4.5 — Folders ✅
Folders live on home and the dock; the drawer stays flat (device-checked on the 10a, 2026-11-24). To make a folder, release a dragged app near another app's icon centre (within 0.55 × the icon size, no wait, like Launcher3; a hint pill and an accent ring show); farther out the drag reorders instead. The tile shows a 2×2 preview, or the initial plus a count badge when small. It opens as a centred card that scrolls past 4 rows, with in-place rename. Apps drag out onto home or the dock. Long-press gives Open / Rename / Ungroup / Remove folder… (with a confirm). A folder left with one app dissolves. Home search shows "in ‹folder›", and default names come from the apps' shared category. The core is tested, including the 4→12→4 column and 5→3→5 dock invariant. Simplifications: the folder menu is its own card. Since pixel-parity the ring stays open while you drag inside it (apps reorder on a 250 ms rest), closes 400 ms after the drag leaves, and opens when a dragged app rests on its icon for 800 ms (Launcher3 timings). The "used daily for 7 days" gate moved to Phase 8 (daily-driver soak).

## Phase 5 — Omarchy layer ✅
Tang has workspaces, theme bundles and a command palette (p5-ui-wip → main 7598cd4 … 79ae2f4, device-checked on the 10a, 2026-11-24). A workspace is a Pixel-style page set: any number of grid pages plus Feed and Recordings pages in any slot, page dots, one swipe = one page. New workspaces start as Feed | Grid. Layout schema 2 keeps pages, cells, widgets and per-workspace themes, and survives `adb reboot`. Workspaces switch only by chip: the Workspaces widget, the home long-press menu, `>ws`, or holding a dragged icon over a chip. Each page's wallpaper slides with it while the shared chrome cross-fades. Home edit mode edits workspaces and pages: mini previews, theme pill, add / remove / set home / set default / delete with confirm, and drag-reorder. A theme bundle is colours + wallpaper + icon style. Built in: Wallpaper (auto) (the default, derived from the system wallpaper), Retro Stripe with six cycling backgrounds, Outrun, and the Omarchy themes, which get generated ridge wallpapers. (Superseded 2026-12-03: a theme is now a curated wallpaper set + icon style + icon shape + colours, and the five curated themes Stone, Wood, Steel, Craft and Tang replace Retro Stripe, Outrun and the bundled Omarchy themes; Wallpaper (auto) and Omarchy import stay.) Omarchy theme folders import via SAF, WCAG-adjusted, with tinted icons. The picker can also hang a bundle's wallpaper on the system home screen, lock screen or both. Search-first mode opens the keyboard with a Frequent row on HOME. `>` (ABC) or `#` (T9) turns the home pill into a command palette: theme, settings, ws, dock, cols. The wordmark, the Workspaces switcher and The Lowdown became Tang-drawn widgets (user decision).

Exit gate: **PASS**. Reboot keeps everything. Themed workspace switches drop ≤ 2 frames at 120 Hz (10 runs: 0 0 1 2 0 0 0 0 0 0, worst 14.7 ms) after two fixes: a fixed 120 Hz refresh vote while a slide runs (Perfetto blamed SurfaceFlinger mode switches) and generated ridges rasterised once and pre-warmed instead of drawn as paths every frame. A default-theme switch changes colours, wallpaper and icons in one frame, verified frame by frame in a screen recording. The new icon style renders while the old set stays up, then everything commits together (1 s cap). Running it on the phone also found and fixed: IME Back never reaching Tang, a double page flip from fling momentum, the shade pulled after closing sheets, edit-mode card drags that never moved (the long press must be claimed with `prevent_default`), and a pink, drifting menu close. Moved on: spec Q/R motion → Phase 3 (`q-motion`).

## Phase 6 — The Lowdown + icon theming ✅
Home has a Google-style The Lowdown and themed icons (67621a1 … 49d2e2c, device-checked on the 10a). The lowdown is a Tang-drawn widget (`tang:lowdown`, Phase 5's widget host, added from Widgets → TANG): plain text on the wallpaper, a headline that is the date or an event within the hour ("Standup in 24 min") with weather after a divider, and at 2 rows a quiet line with the event's time and place, the next alarm within 12 h, and battery only when low or charging. Sizes trim it (no weather under 4 cells, short date at 2). Its data comes only while home is visible: time tick, a calendar `ContentObserver` (`READ_CALENDAR` asked once), next-alarm and battery broadcasts, all unregistered on pause. Taps open the calendar, the event, battery settings, the clock or the weather sheet; long-press gives the widget menu (Size · Lowdown settings · Weather… · Remove) with caret, glyphs and the lowdown bright above a scrim. Weather is opt-in: typed city resolved once via Open-Meteo geocoding, then only coordinates + units are sent; a JobScheduler job (instead of WorkManager: no AndroidX here) refreshes every 2/4/6 h only while charging + unmetered; a details sheet shows current, feels/high/low, a 6-hour strip and the update age. Icons: Original, Tinted (API 33 monochrome layer in `accent` on a `surface` tile, letter fallback) and ADW/Nova icon packs with coverage, drawn on whichever of `surface`/`bg` contrasts with the pack's ink, uncovered apps falling back to Tinted with a dot; an Icons picker sheet applies a style instantly to the current bundle. Righteous and DM Mono are bundled (OFL).

Running it on the phone found and fixed a weather fetch race (Turn on's fetch and the first job wrote one temp file and corrupted the cache), sheets whose swipe-down fell through to the notification shade (with Phase 5), Arcticons' white lines vanishing on a light surface tile, Back not closing the sheets, glyphs drawn at a fixed 18 dp in larger boxes, and blank picker previews after schema 2. Two items moved on: the battery exit test is now a Phase 8 daily-driver gate (the 10a is a daily driver, so it is measured during normal use, not 24 h idle), and the battery → settings and alarm → clock taps are checked there too.

## Phase 7 — Feed: RSS reader on the −1 screen ✅
A right swipe from home opens Tang's own RSS/Atom/JSON feed on the −1 page (`tang-feed` crate + `crates/app/src/feed_view.rs`, device-checked on the 10a in four passes, 2026-11-24). No Google, accounts or tracking. The store is SQLite, with subscriptions mirrored in TOML. It dedupes, prunes at 500 items/feed or 30 days, and round-trips OPML. Fetching is HTTPS only (rustls with the system CA store), and HTTP feeds are refused with a reason. It uses conditional GETs, per-feed backoff, a 5 MB cap, 15 s timeouts and 6 parallel workers. Feeds refresh when the page opens, and in a `FeedJob` (JobScheduler, charging + unmetered, 2 h). Thumbnails are kept in a 50 MB LRU. The page is Discover-style: one hero card, then compact `tang-ui` cards, unread dots, theme colours on a solid `bg`, pull-to-refresh and mark-read on scroll. State cards have one action each. The reader view has links that open Vanadium. You can add by URL with discovery, from curated GitHub OPML lists, from your own Git lists (synced only when Browse opens), or by OPML import. Manage covers rename / re-tag / mute / remove, and `feed = false` turns the page off. Ranking options are Latest, Unread first, Balanced, For you and Digest. For you scores recency, tag weights (−3…+3, plus feed and suggested tags), feed read ratio (learned reading speed 120–500 wpm) and priority, with diversity and a 10 % exploration slice. It adds weight sliders with a live preview, a TOML rules editor with "Test on feed", and per-item "Why you're seeing this" bars. There are 31 tests, including 21 real-world fixture feeds.

Exit passed: the page opens in 118–132 ms with ~660 items. Scrolling was accepted at ~57 fps; the remaining drops are gpui-mobile frame pacing, since Tang's own frame CPU is ~6 ms. A 420-feed OPML imported 349 feeds and refused 71 HTTP-only ones; the full refresh crashed nothing. Instrumentation is `files/feed-log.csv` + `scripts/feed-report.sh`. The week-long reading, battery and network gates moved to Phase 8 (daily-driver soak), and the device checks are in the regression suite (Phase 21) under "Feed".

## Phase 7.5 — Smarter feed ✅
**Scripts:** you can rank the feed with a Rhai `fn score(a, me)` (`crates/feed/src/script.rs`). The engine has no modules, clock, eval or IO, and a 50 000-op limit per article. Any error or overrun makes the feed fall back to For you, with a card that says why ("Fix that thang"). The editor has line numbers, "Test on top article" / "Run on feed" / "Use script", and `.rhai` share/import. **Smart topics** (opt-in): all-MiniLM-L6-v2 int8 via ort (`load-dynamic`, so the APK carries no ORT) behind one `embed()` boundary, with Tang's own WordPiece tokenizer. The model downloads from the release page with pinned SHA-256s, and vectors stay in the local store. Topic chips use spherical k-means, and there's "More like this thang". Passes run after a refresh while plugged in, or hourly via `SmartJob` when the battery isn't low (≤ 2000 articles / 3 min). Turning it off deletes the model and vectors. There's no generative model and no system AI.

Exit passed on the 10a: scripts rank 500 items in 17–35 ms (2026-11-30), and embedding 500 articles takes 4.55 s (target relaxed from 1 s to 10 s, user decision 2026-11-30). A pass embedding 253 articles cost ~2.2 mAh off USB (≈ 4.4 mAh per 500; `scripts/smart-battery.sh`, `docs/perf.md`). The runtime comparison (ort 5 s vs candle 132 s vs mummu ~160 s, tract out) is in `docs/perf.md`. Still unchecked: the real model download, because the release isn't published yet (your call). Later: switch to **mummu** once, on the 10a, it embeds 500 articles in ≤ 10 s, matches ort fp32 at cosine ≥ 0.999, and is smaller than ort's 18.2 MB lib. That needs NEON/int8 matmul, a thread-contention fix and batching in the mummu repo, plus a `rusqlite` bump in Tang; check with `scripts/embed-bench`.

## Phase 8 — Polish & release ✅
One coherent, accessible, privacy-clean v1.0. **Search** reaches contacts (opt-in, asks READ_CONTACTS, 2+ chars) and DuckDuckGo web suggestions (off by default, behind a sheet that names what is sent). **One searchable settings screen** gathers the Phase 4–7 settings and reuses the 3.6 catalog matcher; custom pages (Feed, Recordings) keep per-page settings keyed by page id. **Accessibility:** every icon-only control has a TalkBack label, hit areas are 48 dp (search rows raised from 40 dp), text contrast is ≥ 4.5:1 / dim ≥ 3:1 for every bundle and Monet theme (`enforce_contrast` on load), wallpaper text picks its fill by measured contrast, and reduce-motion turns animations into state flips; uiautomator dumps (`scripts/a11y-dump-check.py`) and `scripts/regress/font-audit.sh` came back clean on the 10a at font scale 1.0, 1.3 and 2.0 (2026-12-03 and 2026-12-07). **Config** exports and imports as one `tang-config.toml` with a diff before applying. **Performance** (`docs/perf.md`): cold start 258 ms median (Tang-only), idle 100–106 MB and Feed 143 MB, no growth over a 1 h soak. The **daily-driver soak** passed: 7/7 days as the only home with 0 crash-loop fallbacks (`scripts/soak-report.sh`), Lowdown and Feed battery/network gates clean (`lowdown-battery.sh`, `feed-report.sh`), folders and a week of reading closed by the user on 2026-12-07.

**Release:** renamed to Tang (`dev.physics515.tang`), MIT OR Apache-2.0, no Play Services or trackers (all dex classes are Tang's own), permissions justified in the README. v1.0.0 and v1.0.1 are tagged and the signed APKs are on GitHub (release key cert `5a4aec24…16b0c9`); users install and update through Obtainium. Builds are reproducible: Rust 1.99.0, cargo-ndk 4.1.2, remapped paths, fixed zip times and ONNX Runtime 1.23.2 built from Debian source, inside a pinned Debian trixie container (`scripts/release.sh` builds there and signs on the host; `libtang.so` and `libonnxruntime.so` matched byte for byte across machines). `release.sh` also writes the Accrescent split set (`scripts/aab.sh` → app bundle → bundletool `.apks`), installed and run on the 10a. Store submissions moved to Phase 18. The device checks from this and earlier phases are in the regression suite in Phase 21.

## Phase 9 — The Lowdown: your day, ranked
**Goal:** when home opens, the Lowdown shows the one thang you need: the next event and when to leave, the day's shape in the morning, what's left mid-day, tomorrow at night, and reads related to your next meeting. A Rhai scoring script pulls in every source (calendar, weather, notifications, feed, alarm, battery) and ranks what matters this hour; an opt-in on-device LLM turns the ranked list into one short summary, with Tang-voice templates as the fallback; the Phase 7.5 embedder (opt-in) adds matching. All on the phone; nothing wakes the phone unless you turn on screen-off reminders.
**Design:** `design/Tang.figcraft` → "The Lowdown — day" row: one artboard per state (morning brief, next up, leave-by, now, between, evening/tomorrow, all-day chip, empty day, 4×2 expanded, Day sheet, permission missing, smart off/downloading), captioned and recoloured per wallpaper.

**Status (2026-12-09): host-side work landed (core rank, Rhai script, smart step, wider calendar query, weather turn); UI, settings sheet, logging fields, Summary model and every 10a check open.** Builds on Phase 6 (`crates/core/src/lowdown.rs`, `crates/android-bridge/src/lowdown.rs`, `LauncherBridge.lowdownFacts`) and Phase 7.5 smart topics (`crates/feed/src/smart.rs`, `smart_ort.rs`, `smart_run` in `crates/android-bridge/src/feed.rs`, `SmartJob`).

**Ground rules (decide before work starts)**
- [x] Wording: **templates over typed slots** (count, title, time, place, gap, temperature) always work; the opt-in LLM (below) may replace them with a summary, but anything it says must come from the ranked list. Reverses Phase 7.5's "No generative model" for the Lowdown (decision 1) — 2026-12-09: template path (`compose_with`) is the only and full output; the LLM waits on Phase 17 (DECISIONS.md)
- [ ] Reminders live **on the Lowdown** by default: no POST_NOTIFICATIONS, no AlarmManager, no wake locks, and the lowdown battery gate (Phase 8 soak) applies. An optional, off-by-default **screen-off reminders** setting adds POST_NOTIFICATIONS + one exact alarm for the next leave-by/start; the 0-wakeup gate holds only while it's off (decision 2) — 2026-12-09 open: nothing new wakes the phone, but the screen-off reminders setting isn't built · 2026-12-10: Screen-off reminders built (Settings › The Lowdown, off by default): one alarm (`LowdownReminder`, exact when allowed, else while-idle) for the next leave-by / 10 min before start, rescheduled only on change, cancelled when off; POST_NOTIFICATIONS asked only on turning it on; `next_reminder` test. Open: 10a check that nothing is scheduled while off (0-wakeup gate) · 2026-12-10 10a: with the setting off, `dumpsys alarm` has no LowdownReminder
- [x] Before work starts: device-check the real `smart-topics-v1` release download on the 10a (decision 6) — 2026-12-08 host-side prep: the release is published and all four assets (tokenizer.json, model_qint8_arm64.onnx, model_quint8_avx2.onnx, libonnxruntime.so) match their pinned SHA-256s; only the device download leg remains (see DECISIONS.md). 2026-12-09 10a (main d971416): Smart topics → Download 23 MB fetched both files over Wi-Fi in <6 s; on-device sha256 matches the pins (4278337f… onnx, be50c362… tokenizer); feed-log `smart,installed` then `smart,pass,refresh,4,0,62` (4 articles embedded in 62 ms). See docs/device-legs-2026-12-09.md
- [x] Home resume does **no embedding**, only reads ranked/cached values; embedding runs only inside existing `smart_run` passes — 2026-12-09: resume writes the snapshot and reads `lowdown-smart.json` only (`lowdown_smart_resume` in `crates/app/src/ui.rs`)
- [ ] Calendar denied, `feed = false`, smart topics missing or weather off → plain Phase 6 behaviour, no error or empty state — 2026-12-09 open: host test `no_cache_is_exactly_template_only` covers smart off / feed off / model missing; calendar denied and weather off still need the 10a check

**Moments**
| Moment | Detected by (no timers) | Headline | Line 2 |
|---|---|---|---|
| Morning | first home resume after 05:00 (or after the alarm fired) | "3 thangs today, first at 9" | biggest gap · weather turn · alarm |
| Before | next timed event ≤ 60 min (`EVENT_WINDOW_MIN`) | "Standup in 24 min" | time · place · "Leave by 8:40" · "2 reads for it" (smart) |
| Now | event in progress | "Standup's on, go bang" | "then Design review at 11" |
| Between | gap ≥ 45 min to next event | "Free till 2 — catch that hang" | next event · one Digest read (smart-ranked) |
| Evening | after the evening hour (default 19:00), nothing left today | "Day's done — no more thangs" | "Tomorrow: 8:30 kickoff" · next alarm |
| All-day | all-day events today/tomorrow | — | chip "All day: Mom's birthday" |
| Empty | no events, no alarm | date (Phase 6) | weather · battery |

**Core (pure, desktop-testable; `lowdown.rs` → `lowdown/` module)**
- [x] `Facts.event: Option<Event>` → `Facts.day: Vec<Event>` (today + tomorrow, timed and all-day, sorted). `Event` gains `end`, `all_day`, `calendar_id`, `self_status` (declined/cancelled dropped in core); `Facts::next()` keeps single-event callers working
- [x] `Candidate { kind, score, headline, line2, tap }`; kinds NextUp, Now, LeaveBy, DayBrief, Between, Tomorrow, AllDay, Clash, Related, Alarm, Battery, WeatherTurn, Date
- [x] `rank(&Facts, &Signals) -> Vec<Candidate>`; `compose()` takes the top for the headline and the next for line 2, then the existing `fit` width rules. Replaces the fixed `if` order in `compose()`; still no clock, no I/O
- [x] Score [proposed]: `base(kind) × urgency(t_until) × moment(time of day) − seen_penalty + sim_bonus`, constants in one tested table
  - [x] Urgency ramps inside 90 min, peaks at leave-by/start, 0 by 10 min in; alarm ≤ 12 h (`ALARM_WINDOW_MIN`); battery only charging or ≤ 20 %
  - [x] `seen_penalty`: shown 3+ opens unchanged without a tap → −50 % for 2 h
  - [x] `sim_bonus` ≤ 20 % and 0 when smart is off, so it never beats timing
- [x] Derived reminders, never stored: LeaveBy = start − buffer, only for events with a location (buffer setting off / 10 / 15 / 30 min; no maps API); Clash = overlapping accepted events; AllDay shown the evening before and on the day
- [x] Copy: "The Lowdown — day" section in `docs/copy/tang-copy.md`, -ang voice, fallbacks for 2×1 / 4×1 / 4×2
- [x] Tests `crates/core/tests/lowdown_day.rs`: ≥ 12 fixture days (empty, all-day only, back-to-back, overlapping, declined, spans midnight, DST, timezone change, 30 events, late night → tomorrow, alarm vs event, low battery mid-meeting); golden strings per size; no slot filled from outside `Facts`

**Data (`LauncherBridge.lowdownFacts`, parser in `crates/android-bridge/src/lowdown.rs`)**
- [x] Widen the `Instances` query to now → end of tomorrow, all-day included, ≤ 30 rows; add `END`, `ALL_DAY`, `CALENDAR_ID`, `EVENT_ID`, `SELF_ATTENDEE_STATUS`; parser takes repeated `event` lines. Still READ_CALENDAR asked once, read only while home is visible (existing `ContentObserver` + `TIME_TICK`) — 2026-12-10 checked on the 10a: snapshot held 7 events from 5 calendars, all-day and tomorrow included; hourly SmartJob logged `smart,lowdown,hourly,7,24`
- [x] Per-calendar include toggles (holidays and shared calendars are noise): Calendars sheet, `docs/design/calendars.md` (device + ICS links incl. Proton; title/time dedup in `tang_core::calendar::merge`)
- [x] `WeatherJob` adds an hourly precipitation/max summary to `weather.json` ("Rain at 5"); same charging + unmetered schedule — 2026-12-09: derived in Rust from the hourly codes the job already stores (`Forecast.turn`, no new fetch or schedule) → WeatherTurn candidate "Rain at 5"
- [x] On resume, write a small snapshot of today's events (title + location + key) to app-private storage; `smart_run` embeds from it, so background passes make **no calendar query** — 2026-12-09: `files/lowdown-snapshot.json` (calendar id, event id, begin, end, title, location; ≤ 50), only while smart topics is installed and the feed is on
- [ ] Opt-in, in memory only, never stored or logged (decision 3): event `DESCRIPTION` ("Grab the deck") and notification text ("3 from Sam before standup"); each has its own setting, and the notification listener's label says it feeds the Lowdown — 2026-12-09 open: not started; the query deliberately reads no DESCRIPTION · 2026-12-10: "Event notes" (DESCRIPTION read only while on → `note` lines → `Signals.notes`, line 2 "· Grab the deck"; desktop `regress-lowdown-notes.toml`) and "Notification text" (dots listener summaries → `notif_line` "3 from Sam before standup", core test); both off by default, in memory only; listener label is now "Notification dots and the Lowdown". Open: notification line seen on the 10a
- [x] Leave-by stays a fixed buffer for good: no routing API, no location (decision 5). Still out of scope: attendees, app usage — 2026-12-09: no routing or location code exists; buffer setting itself is with the settings sheet

**Scoring script (Rhai, decision 7)**
- [ ] One `fn score(item, hour)` script ranks every Lowdown candidate for the current hour. Items are typed maps from every source: calendar events (with `DESCRIPTION` when allowed), weather (now + hourly), notifications (when allowed), feed items (For you / Digest / related), alarm, battery — 2026-12-09 open: `tang_core::lowdown_script` scores every candidate `rank()` builds (calendar, alarm, battery, weather turn, date); notifications, feed items and descriptions aren't candidates yet · 2026-12-10: the app now ranks through `rank_with` (a user script in `files/lowdown-script.rhai`, else the built-in table). Notifications and feed items still reach the Lowdown as line-2 text / Related & Between candidates, not as scored items of their own
- [ ] Ships a default script that reproduces the built-in score table above, so the golden tests pin it; you can edit it like feed scripts (same engine as `crates/feed/src/script.rs`: no modules, clock, eval or IO, op limit per item) — 2026-12-09 open: `DEFAULT_SCRIPT` is the table in Rhai and `lowdown_day.rs` asserts it on every fixture; no editor UI, and the app ranks with the built-in table · 2026-12-10: editor built — Settings › The Lowdown › Ranking script opens the Feed page's script sheet (code view, status line, Test on today → top 5 kinds + scores, Reset, Use script; the default saves as no file). Open: driving it on a Feed page (desktop fixture has none) / 10a
- [x] Any script error or overrun → built-in table for that pass, logged as a count only (no item text) — 2026-12-09 open: fallback done and tested (`ScriptRun.fallback`); the count-only log comes with the editor · 2026-12-10: count-only log done — each fallback adds a `rank:script-fallback:0.0:<count>:0:fallback` line to lowdown-log.csv
- [x] Output is the ranked list `rank()` returns; `compose()` and the LLM both read only that — 2026-12-09: `rank_with` returns the re-scored `Vec<Candidate>`; `compose_with` reads only the ranked list

**Summary model (opt-in LLM, decision 1)**
- [ ] Input: the top ranked items (≤ 8) as typed slots plus the hour; output: 1–2 sentences, capped at 140 characters, Tang voice — 2026-12-09 open: blocked on the Phase 17 runtime (DECISIONS.md)
- [ ] Check every number, time and name in the output against the slots; any miss, overrun or error → the template line. Never show unchecked text — 2026-12-09 open: blocked on the Phase 17 runtime (DECISIONS.md)
- [ ] Model: small on-device LLM, same release flow as smart topics (pinned SHA-256, Wi-Fi download, Remove), runs on the Phase 17 runtime. Pick it by size/speed/battery in `docs/perf.md` first — 2026-12-09 open: blocked on the Phase 17 runtime (DECISIONS.md)
- [ ] When: once per hour and on a big change (new top item), off the UI thread, cached; resume only reads the cache. No run while battery ≤ 20 % and not charging — 2026-12-09 open: blocked on the Phase 17 runtime (DECISIONS.md)
- [ ] Settings row: "Summarize with on-device AI" (literal), off by default; shows size and download state — 2026-12-09 open: blocked on the Phase 17 runtime (DECISIONS.md)

**Reuse the Phase 7.5 smart stack (only when smart topics is installed and on)**
- [x] First, before the Phase 17 ort → mummu switch (decision 4): move the model-agnostic parts of `crates/feed/src/smart.rs` into a new `crates/smart`: WordPiece tokenizer, `batch`/`pool`, `trait Embedder` (`embed(&mut self, …) -> Result<Vec<Vec<f32>>, String>`), `dot` + a generic `similar` over `(DocKey, &[f32])`, model `dir`/`installed`/`download`/`remove`, and `OrtEmbedder` (`smart_ort.rs`, feature `ort`). `tang-feed` re-exports and keeps `text_of(Entry)`, its `vectors` table and `embed_pending`; feed smart tests (`crates/feed/tests/smart.rs`) pass unchanged  <!-- 2026-12-09 smart-extraction branch: landed -->
- [x] `DocKey = Feed(feed_url, item) | Event(calendar_id, event_id, begin)`
- [x] One model, one download: stays in `files/feed/model` from the `smart-topics-v1` release; the Smart topics sheet still owns Download/Remove
- [x] Event vectors in `event_vectors(key, text_hash, v BLOB)` in `files/lowdown.db`; re-embed only on hash change; prune 24 h after the event ends. `smart::remove` and a revoked READ_CALENDAR (checked on resume) delete `lowdown.db` — 2026-12-09: the earlier tick was ahead of the code; `smart::remove` now calls `lowdown_smart::forget` and a `cal 0` resume deletes `lowdown.db`, snapshot and cache
- [x] `smart_run(files, why)` gains a Lowdown step before the feed step: ≤ 50 snapshot events, same `try_lock`, cached session and 180 s cap. No new job, JNI entry or alarm — 2026-12-09: `lowdown_smart::run` before `embed_pending` in `crates/android-bridge/src/feed.rs`, shared embedder slot and cap; logs `smart,lowdown,<why>,<cal_embedded>,<cal_ms>`
- [ ] Features (ranking/matching only): — 2026-12-09 open: matching done in `crates/feed/src/lowdown_smart.rs`; related chip and Between pick aren't shown yet · 2026-12-10: both now reach the UI (see below); open until seen with the real model on the 10a
  - [ ] **Related reads:** `similar(event_vec, feed_vecs, 2, min 0.5 [proposed])` for events in the next 4 h → line-2 chip "2 reads for your 3pm"; tap opens the topic filter card (`crates/app/src/feed_smart.rs`) — 2026-12-09 open: `related()` + 4 h window in the cache; line-2 chip and tap → filter card are UI work · 2026-12-10: `Related` candidate "2 reads for your 1pm" (`Signals.related`, core test) and a reads chip on the Day sheet row; tap → Feed page with the topic card filtered to those reads (`feed_show_reads`). Open: 10a check (desktop has no model)
  - [x] **Between pick:** Digest items ranked by cosine to today's events + For you score — 2026-12-09 open: `between_pick()` in the cache (Digest stand-in, DECISIONS.md); not shown on the Between line yet · 2026-12-10: Between candidate's line 2 becomes "A read for the gap" → the same filter card. Open: 10a check · 2026-12-10 10a: "A read for the gap" shown from the real smart cache
  - [x] **Dedupe:** cosine ≥ 0.92 and start within ±5 min → one event across two calendars; feeds Clash — 2026-12-09: `dupes()` + `drop_dupes` on resume, so Clash counts the event once
  - [x] **Topic weighting:** events near a `topics()` centroid get `sim_bonus` — 2026-12-09: topic centroids → `sim` in the cache → `Signals.similarity`, capped at 20 %
- [x] Tests: stub `Embedder` for smart off / feed off / model missing → exactly template-only output; real-model test (`TANG_MODEL_DIR`) ranks a finance item above sports for "Q3 budget review" — 2026-12-10: stub tests in `crates/feed/tests/lowdown_smart.rs`; `real_model_ranks_finance_above_sports` passes against the smart-topics-v1 release files (avx2 model)

**UI (`crates/app/src/tang_widgets.rs`, lowdown render in `crates/app/src/ui.rs`)**
- [ ] Nothing pops: candidate change cross-fades with a vertical slide, chips slide in from the trailing edge; end state only under reduce motion. Changes land on resume; while visible only NextUp → Now changes — 2026-12-09 open: not started · 2026-12-10: Day sheet animates in/out (Sheet pattern); values already roll (C19). Open: chips slide from the trailing edge, reduce-motion pass; line-2 chips now slide 16 dp in from the trailing edge with their roll (end state under reduce motion, via the roll). Open: holding changes to resume (only NextUp → Now while visible), 10a check
- [x] 4×2: winner + runner-up + a strip of today's timeline blocks in theme roles; 2×1: headline only — 2026-12-09 open: not started · 2026-12-10: 4×2+ draws a 07:00–22:00 strip of today's remaining timed events (accent blocks, text tick at now) under the headline and runner-up; desktop `regress-lowdown-4x2.toml`; 2×1 headline-only was already `fit`'s job
- [x] Tap brief → **Day sheet** (animated bottom sheet): rest of today, alarm, hourly weather, each tappable. Event → `open(1, id)`, related → filter card, leave-by → event — 2026-12-09 open: not started · 2026-12-10: Day sheet built (animated sheet, rest of today with all-day first and declined left out, alarm, hourly weather → weather details; event → `open(1, id)`); desktop `regress-lowdown-day.toml` passes. Open: related → filter card (chip not shown yet), 10a check · reads chip added to event rows (→ filter card); open only for the 10a check · 2026-12-10 10a: opens from the brief with today's all-day + timed events in calendar colours, alarm and hourly weather; `frame-check.sh tap` ×6 at 120 Hz, 0.8 % janky, PASS
- [x] Long-press menu (Size · Lowdown settings · Weather… · Remove) adds "Not this thang": mutes the candidate for that event/today, feeds `seen_penalty` — 2026-12-09 open: not started · 2026-12-10: "Not this thang" in both the Lowdown menu and the placed widget's ⋮ menu mutes the headline's event (all its candidates) or kind for the rest of today (`Signals.muted`, `files/lowdown-mutes.txt`, date never muted); core + app tests and desktop `regress-lowdown-mute.toml` pass. Open: feeding `seen_penalty`, Forget mutes row, 10a check · 2026-12-10: a mute is a hard hide for today, so it does not also feed `seen_penalty` (DECISIONS.md 2026-12-10); Forget mutes is in settings
- [ ] 120 Hz, ~0 drops: rank + compose off the UI thread; text laid out per facts change, never per frame — 2026-12-09 open: not started

**Settings (Lowdown settings → "Lowdown smarts" sheet, Phase 7.5 sheet style)**
- [x] Your day in the lowdown · Calendars to show · Mornin' brief · Evenin' look-ahead (hour) · Leave-by buffer · Smart picks (needs smart topics; jumps to that sheet when off) · Forget mutes — 2026-12-09 open: not started · 2026-12-10: all rows built in Settings › The Lowdown (`layout.toml [lowdown]`, `LowdownPrefs.apply`), each re-ranks at once; Smart picks jumps to the smart-topics sheet when off; desktop `regress-lowdown-settings.toml` (a11y audit ok)
- [x] Privacy row: "Your day stays on this phone — no cloud thang" — 2026-12-09 open: not started · 2026-12-10: built as "Your day stays on this phone" — settings copy stays literal (rule + `rows_have_literal_copy`), DECISIONS.md 2026-12-10

**Privacy & battery**
- [x] No new network hosts (the summary model comes from the same release host), POST_NOTIFICATIONS asked only when screen-off reminders are turned on, no event or notification text in any log — 2026-12-09 open: no new hosts and no event text in logs so far; POST_NOTIFICATIONS part waits on screen-off reminders · 2026-12-10: POST_NOTIFICATIONS is asked only when Screen-off reminders go on; reminder text and opt-in text are never logged
- [x] `lowdown-log.csv` (LowdownLog.java) gains `kind, score, rank, compose_us, outcome (shown/tapped/muted)`; `feed-log.csv` (`tang_feed::flog`) gains `cal_embedded, cal_ms` per pass — 2026-12-09 open: feed-log side done as its own `smart,lowdown` row; LowdownLog.java fields not started · 2026-12-10: `rank:<kind>:<score>:<rank>:<compose_us>:<outcome>` lines via `LauncherBridge.lowdownLog` (shown once per headline change, tapped, muted; no text); APK builds. Open: see the lines on the 10a · 2026-12-10 10a: `rank:DayBrief:50.0:1:55:shown`, `…:muted`, `rank:Alarm:45.0:1:121:shown` seen
- [ ] Budgets [proposed]: `rank()` + `compose()` < 1 ms for 30 events on the 10a; calendar query < 15 ms on resume, off the UI thread; event embedding ≤ 0.5 s per pass — 2026-12-09 open: needs the 10a — 2026-12-10 10a: event embedding 7 events in 24 ms (met); rank/compose and calendar-query timings not instrumented yet · 2026-12-10 10a: rank + compose 38–121 µs on a real day (7 events; < 1 ms)

**Exit measurement:** `files/lowdown-log.csv` + `files/feed-log.csv` + `dumpsys batterystats --charged`, reported by an extended `scripts/lowdown-battery.sh`.

**Exit:**
- [x] Golden tests pass on desktop; feed smart tests unchanged after the `crates/smart` move — 2026-12-09: `cargo test -p tang-core -p tang-feed -p tang-smart` green, feed smart tests unchanged
- [ ] 10a with a seeded test calendar: every moment at 2×1, 4×1 and 4×2, transitions animated, ~0 dropped frames in `gfxinfo` — 2026-12-10 partial (real calendar, not seeded): 4×2 with strip, brief and Day sheet at 120 Hz; fixed there: a Day brief / Between headline was replaced by the long date, "biggest gap 1440 min", and tomorrow's all-day events counted in today's brief
- [ ] Budgets above met on the 10a [proposed]
- [ ] Smart on → related reads for a matching event; smart off → gone and `lowdown.db` deleted — 2026-12-10 10a: `lowdown.db` built by the hourly job (no related reads today: no match ≥ 0.5); READ_CALENDAR revoke deleted `lowdown.db`, snapshot and cache, re-grant rebuilt them; smart-off toggle needs the UI
- [x] Default Rhai script matches the built-in table on every fixture day; a broken script falls back with no visible error — 2026-12-09: `rank_checked` on every `lowdown_day.rs` fixture; `broken_script_falls_back_silently` covers errors, wrong types, op overrun and a missing `score`
- [ ] Summary on: every fixture day's summary passes the slot check or falls back to the template; size, speed and battery recorded in `docs/perf.md`
- [ ] Calendar denied, feed off, model missing → each gives Phase 6 output
- [ ] 24 h off USB: 0 new Tang wakeups and wake locks; the week-long gate moves to the Phase 8 soak
- [ ] On collapse, add `#### The Lowdown` to the regression suite (Phase 21) (next to The Lowdown & icons): 3 events after 05:00 → right brief count; event in 30 min with a place → "Leave by"; same event in two calendars → counted once; declined event → leaves animated; 20:30 with nothing left → tomorrow's first thang; "Not this thang" → stays gone; smart off → no chip, `lowdown.db` gone; READ_CALENDAR revoked → Allow state, vectors gone; reduce motion → end states only (P9)

**Decisions (2026-12-08)**
1. Generative model: yes, an opt-in on-device LLM summarizes the ranked list (Summary model above)
2. Screen-off reminders: an optional setting, off by default
3. Event descriptions and notification text: yes, opt-in and in memory only
4. `crates/smart` move lands before the ort → mummu switch
5. Leave-by: fixed buffer for good
6. Device-check the `smart-topics-v1` release download before Phase 9 starts
7. Rhai scores Lowdown candidates now, across every source

## Phase 10 — Read this thang (on-device read-aloud)
**Design:** reader header "Read this thang" button → mini player; voice settings in Feed settings. Spec: `docs/design/read-aloud.md` (being written on branch `read-aloud`, 2026-11-29).
- [x] **Voice choice (user, 2026-11-30):** Tang's own neural voices with several speakers (Kokoro voice pack: male/female, accents) to pick from in Read this thang, each with a Hear it sample. Needs the licence question settled first (espeak-ng is GPL-3.0; Tang is MIT OR Apache-2.0): a non-GPL phonemizer or a separate download. Until then Phase 8 lists every installed offline system voice, grouped by language.

**Ask (user, 2026-11-29):** read the open article aloud with an on-device AI voice. Text-to-speech only: no cloud, no account, nothing leaves the phone.

**Status (2026-12-09):** host side done and tested (`crates/feed/tests/read_aloud.rs`); Android playback code is written (`ReadAloud.java`: MediaSession, notification, focus, becoming-noisy, foreground service, `onRangeStart`) but **nothing device-checked yet**, so those boxes stay open. Engine in the code is Kokoro-82M int8 + misaki lexicon/g2p_en (no espeak-ng, no GPL); Piper was not measured — see DECISIONS 2026-12-09.

**Engine**
- [x] Two tiers behind one `speak()` boundary (same pattern as smart topics' `embed()`): **System voice** (Android `TextToSpeech`, works with no download, instant fallback) and **Tang voice** (neural, opt-in download)
- [ ] *(open: Kokoro measured on the 10a 2026-12-10, best RTF 1.08 and first sentence 9.7 s, misses both targets; Piper not measured and needs espeak-ng (GPL); see DECISIONS 2026-12-10 and docs/perf.md)* Tang voice runs on the ONNX Runtime that smart topics already downloads (`libonnxruntime.so`, `load-dynamic`), so the APK gains no native TTS lib; candidates Piper (VITS, ~20–60 MB per voice, MIT code / per-voice licences) and Kokoro (82 M params, Apache-2.0, ~80 MB int8), driven directly or via sherpa-onnx; pick by the measurement below, record licences per voice
- [x] Download like smart topics: unmetered only, from the project's release page, pinned SHA-256, `.part` + rename, progress + cancel, "Delete voice" frees the space; turning Tang voice off falls back to System voice — `smart::fetch_files_with` over a `Transport` (fake in tests: resume after failure, bad checksum never lands, cancel removes `.part`), `speak::effective_voice` fallback; release checked live 2026-12-09 (NOTICE.txt hash matches, kokoro.onnx = pinned size)
- [ ] *(open: RTF + first-audio done (fails); RAM, battery off USB and Piper not measured)* Measure before committing (numbers to `docs/perf.md`): real-time factor on the 10a for each candidate (target ≥ 3× faster than speech so playback never starves), first-audio latency (target < 700 ms from tap), RAM while speaking, battery per 10 min of audio off USB, download size
- [ ] *(open: GrapheneOS dynamic `.so` load + audio output passed 2026-12-10; synthesis doesn't stay a sentence ahead at RTF > 1)* Synthesis on a worker thread, a sentence or two ahead of playback, never on the UI thread; GrapheneOS: check the dynamic `.so` load and audio output with default exploit protection

**Text**
- [x] Speak what the reader shows: title, byline (when known, see author attribution), then body from the extracted article; skip code blocks, image captions, nav/link lists and footnote markers; read numbers, units and abbreviations sensibly
- [x] Sentence chunking that survives "e.g.", "Dr.", decimals and URLs; each chunk maps to a text range in the reader for highlighting
- [ ] *(open: logic + tests done — `reader::html_lang`, `speak::pick_voice`; not yet wired into the reader, which doesn't keep the page `lang`)* Language: use the article's `lang` when the voice supports it; otherwise System voice for that language, or say why it can't (in -ang voice)

**Playback**
- [ ] *(open: session, focus, FGS and session-dispatched pause/play passed on the 10a; foreground `input keyevent` media keys don't reach the session; call / unplug / BT not tested)* MediaSession + media notification (play/pause, skip sentence, stop), lock-screen controls, Bluetooth/headset buttons; audio focus (duck for navigation, pause for calls); pause on headphones unplugged (`ACTION_AUDIO_BECOMING_NOISY`)
- [ ] *(open: 3 min screen-off to the end of the article passed; 10 min and the mini player not checked)* Keeps playing with the screen off and when leaving the reader; a mini player stays on the feed page while playing
- [x] Resume position per article (stored with the item; cleared when the item is cleared); "Clear the gang" / "Start over" also clear positions — `Store::clear_articles` now drops `speak_resume` (tested)

**UI**
- [ ] *(open: built, not device-checked for nothing-pops)* Reader header button "Read this thang"; mini player: play/pause, back/forward a sentence (long-press ±15 s), speed 0.75–2.0×, voice picker; everything animates in and out (nothing pops)
- [ ] *(open: needs eased word highlight + 120 Hz check on device)* **Highlight as it speaks** (user, 2026-11-29): the word being spoken is highlighted in the reading theme's accent, moving word by word in step with the audio, over a softer band on the current sentence; the highlight eases between words (no hard jumps, nothing pops) and holds the device rate with no dropped frames, also at 2×
- [ ] *(open: mapping + fallback done and tested — `speak::word_times`, `highlight_at`, `system_range`; Kokoro durations not yet read from the model output, drift not measured)* Word timing: System voice from `UtteranceProgressListener.onRangeStart` (API 26+); Tang voice from the model's per-phoneme durations mapped back to word ranges; if timings are missing for a chunk, fall back to sentence-only highlight for that chunk; drift between highlight and audio stays under ~80 ms
- [ ] *(open: follow-scroll exists in `feed_speak.rs`; chip and device check pending)* Auto-scroll keeps the highlighted line in view (gently, not every word), pauses while the user scrolls, "Back to the voice" chip to return
- [x] Feed settings → "Read this thang": voice (System / Tang voice + which), speed default, download/delete, storage used — one home for these settings (see `docs/audits/settings-menus.md`)
- [ ] *(open: needs TalkBack on the 10a)* TalkBack: player controls labelled; don't fight TalkBack's own speech (pause one when the other starts)

**Tests**
- [x] Host: chunking/sentence boundaries, phoneme-duration → word-range mapping, text prep on real article HTML fixtures, resume model, download state machine (fake transport) — `tests/read_aloud.rs`; the article fixture caught a lead paragraph dropped for ending in a footnote marker (fixed)
- [ ] *(open: Tang voice + screen-off partly run 2026-12-10, see docs/perf.md; the rest blocked by the lock screen / unplugging / calls)* Device: system voice end-to-end; Tang voice after side-loading the model; screen-off playback 10 min; call interrupts and resumes; headphones unplug pauses; word highlight stays within ~80 ms of the audio at 1× and 2× with no dropped frames

**Exit:** tap "Read this thang" on a 10-minute article on the 10a: audio starts in < 700 ms, plays through with the screen off, the highlight follows each spoken word, and battery cost per 10 min is recorded.

## Phase 11 — App widgets, finished
**Goal:** any Android app widget behaves like part of Tang: it sits under every sheet and scrim, moves and fades with its page, and is as reachable for TalkBack as Tang's own widgets.

**Status (2026-11-30): the base shipped in Phases 4 / 4.6** (`AppWidgetHost` hosting real Views over the GPUI surface: picker with previews, bind dialog, configure activity, column spans, edit mode, `PinItemRequest`; `android/java/dev/physics515/tang/WidgetHost.java`, `crates/android-bridge/src/widgets.rs`, `crates/app/src/widget_drag.rs`). This phase is what the morning phone round (2026-11-30) found left over.

**Layering**
- [x] Native widget Views draw above the GPUI surface, so every overlay must hide them by hand (`sync_widgets` list; Wrangle pages, weather, calendars, icon picker and the Lowdown menu were missing until 3899610). Replace the list with one rule: any sheet, scrim or menu that covers home hides widgets, enforced by a test that walks every overlay flag
- [ ] Under a scrim, show a snapshot instead of nothing: capture each widget View to a bitmap when an overlay opens and draw it in GPUI under the dim, so the widget dims with home rather than vanishing
- [ ] Page swipes and the home ↔ search swap: widgets already ride the page offset and fade (C23); check they never lag a frame behind GPUI at 120 Hz (Perfetto trace)

**Picker and setup**
- [x] Widget previews load lazily and show blank for a moment the first time; cache rendered previews per provider + version
- [ ] A configure activity that won't finish (AccuWeather "Create Widget" with no location) leaves the user stuck there; Back must cancel cleanly (it does) and Tang should say what happened in the -ang voice
- [ ] TalkBack: hide home's nodes from the accessibility tree while the full-screen picker is open (home was still reachable behind it, 2026-11-30)
- [ ] Android 12+ sizing: honour `targetCellWidth/Height`, `maxResizeWidth/Height` and `reconfigurable`; offer "Reconfigure" in the widget menu where supported

**Robustness**
- [x] Leaked AppWidget ids are freed on start (58dbd84 + e4ceafe); add the regression check to the Phase 8 suite
- [ ] Provider updates, app uninstall and app updates: a widget whose provider disappears fades out with the Undo snackbar, never a blank frame
- [ ] Widgets in folders' and workspaces' edge cases: moving a widget across pages and workspaces keeps its id bound (no reconfigure)

**Tests**
- [x] Host: overlay → widgets-hidden rule covers every overlay flag; leaked-id reconciliation; layout round-trip with widgets on every page type
- [ ] Device: open each sheet over a placed clock widget → nothing draws above the sheet; swipe pages ×20 with widgets at columns 0, 5 and the right edge → no drift; uninstall a widget's app → it leaves cleanly

**Exit:** a week of daily use on the 10a with three third-party widgets (clock, calendar, weather) placed off column 0: no widget ever draws over a sheet, drifts, goes blank or needs reconfiguring.

## Phase 12 — Notifications on home
**Goal:** notification dots grow into a quiet, glanceable notification surface on home: what's new, from whom, without opening the shade, and nothing leaves the phone.

**Status (2026-11-30): dots shipped in Phase 4.6** (`NotifListener.java`, dots on home, dock and drawer, newest notification in the long-press popup, events in `crates/android-bridge/src/events.rs`). Not started beyond that.

**Dots**
- [ ] Dot colour from the app icon's dominant colour (Pixel-style), contrast-checked against the wallpaper theme
- [x] Optional count ("3") for apps with several notifications; a folder shows a dot when any app inside has one — 2026-12-11: count chips on app tiles, plain dot on folders with any notified child (PR #63); dominant-colour dots remain open.
- [ ] Respect the per-app "Allow notification dot" system setting and conversation priority; silent notifications never dot

**Popup and actions**
- [ ] Long-press popup lists every notification for the app (not only the newest), swipe to dismiss, tap to open
- [ ] Notification actions (reply, mark read, archive) run from the popup through the notification's own `PendingIntent`s; inline reply uses Tang's text field
- [ ] Animations: dots and rows enter and leave (nothing pops); dismiss slides out

**Privacy and settings**
- [x] Notification text is read only in memory, never stored or logged; only counts and package names persist — 2026-12-09 host: crates/core/src/notif_model.rs does not retain title/text in PkgState (ignored via `..` in handle), NotifListener.java sends both over the bridge but writes nothing to disk/logs, crates/android-bridge/src/events.rs stores title/text in memory only for the GPUI renderer (ui.rs:10331–10339), and no notification content reaches the host record log or any log::* call; the only format! touching notification fields is display-only GPUI rendering (ui.rs:10337, title + count); the Debug derives remain a future code-review risk noted in DECISIONS.md
- [ ] One home for these settings (Home Shebang → Notifications), per `docs/audits/settings-menus.md`
- [ ] Phase 9 decision 3: the Lowdown may read notification text, opt-in and in memory only; share that reader here

**Tests**
- [x] Host: dot / count model from a stream of post / remove events, folder aggregation, silent and conversation rules — 2026-12-08 host: crates/core/src/notif_model.rs
- [ ] Device: post, update and remove notifications from a test app → dots, counts and popup rows track within one frame; reply from the popup reaches the app; revoke notification access → dots fade out and the popup says how to turn them back on

**Exit:** with notification access granted, the 10a shows correct dots and counts for a day of real use, and replying to a message from the home popup works without opening the app.

## Phase 13 — Tang as the GrapheneOS system launcher
**Goal:** a custom GrapheneOS build where Tang is the system launcher, so it gets what a third-party home app can't: Recents / overview, the gesture-nav home and back animations, and its own launch and close transitions.

**Status (2026-11-30): not started.** Today Tang is a regular app holding `ROLE_HOME`; the limits are recorded in Phases 4 / 4.6 (Recents, the gesture-nav home animation, Android 16's own launch transition for third-party homes) and in the README notes.

**Build**
- [ ] Reproducible GrapheneOS build for the 10a with Tang as a prebuilt privileged app (`privapp-permissions` allowlist), signed with the build's platform key; the stock launcher stays available as a fallback
- [ ] Keep the regular APK working: the system build only adds capabilities behind feature checks, so the Play-free sideload path never breaks
- [ ] Updates: Tang updates ship with the OS build (or as a signed APK update the system accepts); document the flow in `docs/release.md`

**Recents and gestures**
- [ ] Recents provider (the Quickstep role): task list and thumbnails from the system, swipe-up-and-hold to overview, swipe between tasks on the gesture bar, clear all
- [ ] Gesture-nav home animation: the app window shrinks into its icon (or the widget it came from), driven by the RecentsAnimation / remote-transition APIs
- [ ] Launch and close transitions from the icon, replacing Android's default for third-party homes
- [ ] Back to home predictive animation

**Safety**
- [ ] Crash-loop guard as today: three crashes fall back to the stock launcher, not a boot loop
- [ ] Privileged permissions are only the ones Recents and transitions need; everything else stays as unprivileged as the APK
- [ ] GrapheneOS hardening stays on (hardened malloc, exploit protection) and nothing weakens the verified-boot chain

**Tests**
- [ ] Device: flash the build on a spare device first, then the 10a; Recents, home gesture, launch/close and back animations at 120 Hz with no dropped frames; crash-loop fallback; OTA update keeps the layout

**Exit:** the 10a runs the custom build for a week with Tang as system launcher: Recents and every gesture animation work, nothing falls back to the stock launcher, and the regular APK still installs and runs on stock GrapheneOS.

## Phase 14 — Call recordings, more
**Goal:** more tools in the Recordings player, added after v1.0 (Phase 8 takes no new features).

**Status (2026-12-03): not started.**

- [ ] Trim silence (user, 2026-12-03): playback skips the long silent stretches in a recording (hold music, pauses), shown as a toggle next to the speed chip in the playing row. Recording files are never changed (Tang only reads them).
- [ ] Device: a synthetic recording with known silent gaps plays through without them while the toggle is on, and the scrub handle and remaining time stay correct; the toggle is labelled for TalkBack; nothing is written to the Recordings folder

## Phase 15 — Themed keyboards
**Goal:** the keyboard follows the shown workspace's look (user, 2026-12-04). Its colours match Tang's: wallpaper colours or the theme preset's. They update on every theme, wallpaper or workspace change, as the system wallpaper already does.

**Status (2026-12-04): not started.** No keyboard has a shared theming API, so each needs its own route, and some may not allow it at all. Find out what each one actually allows before building anything.

**Research (do first)**
- [x] For each keyboard, record whether another app can set its theme, and how (intent, content provider, theme file, add-on APK, settings import), plus which versions. Write it in `docs/keyboards.md`. — 2026-12-08 docs: docs/keyboards.md
- [x] Keyboards to cover — all 8 in docs/keyboards.md, 2026-12-08:
  - Gboard
  - SwiftKey
  - Samsung Keyboard
  - FlorisBoard
  - HeliBoard
  - AnySoftKeyboard
  - FUTO Keyboard
  - the AOSP / GrapheneOS keyboard
- [x] Rank them by install base and by how open each one is. Open-source keyboards are the likely first targets. — 2026-12-08 docs: docs/keyboards.md
- [x] Gboard and SwiftKey have no public theming API. If they can't be themed silently, offer a guided "use these colours" sheet instead (literal labels, deep link into the keyboard's theme screen). Never automate another app's UI. — 2026-12-08 docs: docs/keyboards.md

**Build**
- [x] One palette export from the shown look: bg, surface, text, accent, key colours and contrast-checked pairs. Every keyboard driver uses it. — 2026-12-08 desktop: `KeyboardPalette` (background, key_cap, key_label, key_cap_accent, key_label_accent) derived from `Palette` via `from_palette()` with accent-label repair fallback chain (foreground→bright_foreground→dark_foreground→black→white); `key_pairs()` returns the two labelled pairs for drivers and WCAG tests. All 25 lib tests + 2 cli + 2 corpus green, clippy zero new warnings.
- [ ] One driver per supported keyboard, behind a trait:
  - detect it installed and the default IME;
  - push the palette;
  - report success or why it isn't supported.
- [ ] Re-theme on look change and workspace switch, deduped like `sync_system_wallpaper`, never mid-slide.
- [ ] Settings › Theme: a "Theme my keyboard" switch with its own row per detected keyboard, showing supported, guided or not supported. Off by default until the user opts in, and asked once, since it writes to another app.

**Tests**
- [x] Unit: the palette export keeps every key-label pair at WCAG AA contrast in each preset, light and dark. — 2026-12-08 desktop: `keyboard_palette_key_pairs_reach_wcag_aa_for_all_presets` asserts >= 4.5 for both (regular, accent) pairs across 12 hues × 3 chromas × 2 modes = 72 combinations; repair fallback ensures no pair fails.
- [ ] Device: for each supported keyboard on the 10a:
  - switching workspaces re-themes the keyboard within a second;
  - the default IME is never changed;
  - turning the switch off restores the keyboard's own theme.

**Exit:** on the 10a, the keyboards the research found themeable follow every theme and workspace change. The others get the guided sheet, and nothing breaks when the keyboard is unsupported or uninstalled.

## Phase 16 — Weather radar page
**Goal:** a live weather radar page type, hosted by the pager like Feed and Recordings (user, 2026-12-05). It can go in any slot of any workspace, has its own per-page settings, and follows the shown look.

**Status (2026-12-05): page built, desktop-checked.** `crates/radar` merges five sources (see `docs/weather-radar.md`); the Radar page plays the themed loop with a themed base map (coastlines, borders, hillshade, roads, place labels). Not yet on the phone; keyed sources untested live.

**Research (do first)**
- [x] Radar tile sources researched and probed live: IEM NEXRAD, IEM HRRR, RainViewer, Rainbow, WeatherAPI (`docs/weather-radar.md`)
- [x] Data layer (`tang-radar`): every source decoded to dBZ, priority merge, per-source backoff fallback, low-zoom upsampling, themed `Ramp`; 16 unit tests + live smoke example
- [x] Rainbow forecast offset confirmed from its OpenAPI spec (seconds); past frames = earlier snapshots
- [ ] Call Rainbow and WeatherAPI live with a key
- [x] Soft seams: better sources fade in over a 28 px feather; edges with nothing below fade to clear
- [x] Animation: motion-tracked morph between frames; the first forecast hour eases from extrapolated radar into HRRR (no jump at "now")
- [x] Snow drawn in its own themed colours where the source flags it
- [x] Motion tracking across tile borders — 2026-12-08 desktop: `Neighbourhood` stitched pixel access in `flow_stitched` + `flow_with_neighbours` in merge.rs; 39 crate tests pass (1 expected-failure proving isolated `flow` gives different vectors for the same physical motion straddling a border; `flow_stitched` recovers the correct vector)
- [x] Base map: bundled Natural Earth coastlines / borders in theme colours (CARTO now needs a key)
- [x] Settings (⋮ on the page): Rainbow / WeatherAPI keys with a submit button; licence note for RainViewer (non-commercial) — 2026-12-09: the ⋮ "Radar sources" sheet already carried both key fields and Save (38c0a51, budgets/reset days from d0dce1d); this adds the missing RainViewer non-commercial licence note to the sheet
- [x] Map base layer under the radar, drawn in the theme colours and readable in light and dark. — 2026-12-09: verified host-side against basemap.rs, streets.rs, terrain.rs, radar_view.rs; coastlines/borders/hillshade/roads derive their ink from the theme's text colour (rgb3(th.text()), radar_view.rs:415) via Style::themed(ink), water from the theme's cyan palette entry (radar_view.rs:417); no hard-coded light/dark constants; full stack drawn (lined coasts/borders, hillshade, water, rivers, roads, place labels) composited under the radar data. Remaining: on-device eyeball check (10a).

**Build**
- [x] `radar` page type: add it from home edit; zoom per page id
- [x] Animated loop with play/pause, tap-to-scrub timeline with a now marker, zoom buttons
- [x] Pinch to zoom and pan without stealing the pager swipe; drag-scrub
- [x] Centred on the Lowdown's weather place; no background location
- [x] No-place and all-sources-down states; tiles cached; refresh (5 min) and work only while the page is on screen

**Tests**
- [ ] Device: the loop animates at 120 Hz with ~0 drops; paging in and out animates (nothing pops); horizontal map pans don't change page; refresh stops when the page is off screen; TalkBack reads the time and the play control.

**Exit:** on the 10a, a Radar page in any workspace shows the live loop for the chosen place, follows the theme, and costs nothing while off screen.

## Phase 17 — One on-device AI layer (consider Rig or Mummu)

**Goal:** decide whether every on-device AI feature (smart topics embeddings, Tang voice, and anything later such as summaries or ranking for the Lowdown) should go through one layer instead of each feature driving ONNX Runtime by hand. Candidates: [Rig](https://github.com/0xPlaygrounds/rig), the Rust LLM/agent framework; and [Mummu](https://github.com/physics515/Mummu), the pure-Rust Burn model runner (import open models, quantize to fit, run across the device's hardware), which could drop `libonnxruntime.so` and its from-source C++ build entirely.

- [ ] Spike Mummu: run all-MiniLM-L6-v2 (smart topics) and Kokoro (Tang voice) through it on the 10a, CPU and GPU; same outputs as today's ONNX path
- [x] Spike Rig: what it gives an on-device, offline app (embedding and completion traits, local model providers, vector store) and what it pulls in; nothing may call a network service — answered 2026-12-09 host-side by docs/rig-on-device.md (PR #37): rig-core 0.47.2 (MIT), no tokio/reqwest/sqlite with default features off; offline via rig-candle (MIT, Candle CPU inference, Llama 3 / SmolLM2 / Qwen3 profiles) or a thin custom `Wire`+`Transport` over Tang's existing ort path (~300–600 lines); all transitive deps FOSS and build-from-source → F-Droid OK. Nothing in the integration paths it describes calls a network service
- [ ] Measure each against today's direct `ort` path: APK size, cold-load time, RAM and battery for smart topics on the 10a
- [ ] Check F-Droid fit: every dependency builds from source and the build stays reproducible
- [x] Decide and record it here: Mummu, Rig (possibly Rig on top of Mummu), new features only, or stay on `ort` — 2026-12-24: **Mummu** (user decision). The Lowdown summary is built on it first; the ort → Mummu switch for smart topics and Tang voice keeps its own exit bars above.

## Phase 18 — Store listings

**Goal:** Tang in the stores GrapheneOS users use, all serving the same reproducible APK signed with the release key, so users can move between them without reinstalling. Until then, GitHub releases + Obtainium.

- [ ] F-Droid: submit the merge request saved in `fdroid/MR-DRAFT.md` (fork branch `tangq`) once Inclusion Policy Quality point 6 is met (three months of public history, ~2027-02-23). Bump the recipe to the newest release first, comment that fork CI is blocked by account verification, then tick the pipeline boxes when CI is green. Closes when F-Droid publishes our signed APK (reproducible match).
- [ ] Accrescent: registration is invite-only and not taking allowlist requests (2026-12-07); watch `#accrescent-announcements:matrix.org`. When it opens, upload `tang-<version>.apks` from `scripts/release.sh` plus the 512 px icon.
- [ ] Optional: IzzyOnDroid (needs a size exception: ~58 MB vs their 30 MB guideline; dropped once F-Droid lists Tang), or a self-hosted F-Droid repo on basicautomation.io

## Phase 19 — Ask Tang: on-device chat over everything Tang knows
**Goal:** a Chat page type (any slot, any workspace, like Feed and Recordings) that answers questions from Tang's own data using local-only models (user, 2026-12-07). Nothing leaves the phone. Storage is Turso plus WeftDB, and Rig handles retrieval and orchestration (user, 2026-12-07), on top of whatever AI layer Phase 17 picks. SurrealDB was dropped because of its BSL licence.

**Status (2026-12-07): not started.**

**What it indexes**
- Feed articles: the full reader text, not just headlines, with source, author and date.
- Call recordings: on-device transcripts with who called and when (needs speech-to-text first).
- Memories: what the user asks Tang to remember, plus anything they pin from a chat.
- Weather: current conditions and forecast for the Lowdown's place.
- Other: calendar events, reminders, the Lowdown's items and notifications (if Phase 12 lands), each behind its own switch.

**Research (do first)**
- [x] Storage: Turso (`turso`, MIT; the Rust SQLite rewrite with vector search) for documents, memories and the vector index, plus WeftDB (`weftdb`, MIT OR Apache-2.0, basic-automation) for time series such as weather readings and call history. Check Turso's pre-1.0 Android build and stability (0.9 pre-release), APK size and RAM on the 10a, and how the two stores are queried together for one answer. — 2026-12-08 docs: docs/turso-weftdb.md. 2026-12-09 10a: +15.8 MB libtang for Turso 0.9-pre, +35.8 MB with WeftDB 0.4.3 (two Turso copies; re-measure on WeftDB 1.0.0-beta.3); 5,000-vector top-5 in ~6 ms. See docs/device-legs-2026-12-09.md
- [x] Orchestration. Rig (`rig-core`, MIT) for embeddings, retrieval and the chat loop. Check it can drive an in-process model; it may only speak to HTTP providers, which would need a thin local provider ([Guessing]). — 2026-12-08 docs: docs/rig-on-device.md
- [ ] Models (local only, licences F-Droid accepts):
  - embeddings: reuse the smart-topics ONNX model if its vectors are good enough for retrieval;
  - chat: a small instruct model (1–4 B, quantised) through llama.cpp (MIT) or ONNX Runtime; measure tokens per second and RAM on the 10a;
  - recordings: an on-device speech-to-text model (for example Whisper or Moonshine) for transcripts.
  - 2026-12-09 10a: chat Qwen2.5-1.5B Q4_K_M 20.4 tok/s at 4 threads, peak RSS 1.99 GB; STT Moonshine Tiny fp32 13× real time, 7.1 % WER on LibriSpeech. Still open: embedding recall@5, the other chat/STT candidates, 30-turn RAM, battery, real-call WER. See docs/device-legs-2026-12-09.md
- [ ] Battery and heat: index only while charging or idle, in small batches, nice'd like the read-aloud synth.

**Build**
- [ ] One local index with an incremental indexer per source (new or changed items only), each source behind its own switch in the page's ⋮ settings.
- [ ] Chat page: question box (with a visible Send button; ✓ on the keyboard sends), streamed answers, and every answer cites its sources as tappable chips that open the article, recording, event or weather card.
- [ ] Memories: "Remember that…" saves a memory; a list in ⋮ to view, edit and delete them.
- [ ] Model download like the Tang voice: pinned SHA-256, Wi-Fi only, sizes shown, delete to free space.
- [ ] Privacy: no network calls from the chat page or the indexer except the model download. A per-source "forget everything" button clears that source's index.

**Tests**
- [ ] Unit: retrieval returns the right article / recording / event for known questions over a fixture index.
- [ ] Device:
  - the first answer token appears within a few seconds on the 10a;
  - indexing a full feed and a week of recordings doesn't drop frames while Tang is in use;
  - airplane mode doesn't change any answer;
  - TalkBack reads the answers and the source chips.

**Exit:** on the 10a, asking "what did the THORChain post say about fees?" or "when did Sam call last week, and what about?" gives a correct answer with sources, all on the phone.

## Phase 19.5 — Call transcripts and follow-ups
**Goal:** call recordings become searchable transcripts, and the promises made on a call turn into Lowdown follow-ups and calendar suggestions. All on the phone.

**Status (2026-12-08): not started.** Needs Phase 17's runtime and Phase 9's LLM; comes after Ask Tang (Phase 19), before the onboarding wizard.

- [ ] On-device speech-to-text turns each call recording into a transcript; nothing leaves the phone. Model: open (Whisper or Moonshine class, MIT), picked by size/speed/battery in `docs/perf.md`; same release flow as smart topics (pinned SHA-256, Wi-Fi download, Remove), run on the Phase 17 runtime
- [ ] Opt-in: "Transcribe recordings" (literal) in Recordings settings, off by default, shows model size and download state
- [ ] Runs in the background on battery too: at most 1 recording per hour on battery [proposed], no limit while charging; newest first so today's calls are ready soonest; skips when battery ≤ 20 % and not charging (same rule as the Phase 9 summary); no work while a recording is playing
- [ ] Transcripts live in app-private storage keyed by file path + size + mtime; deleting a recording or turning transcription off deletes its transcripts; recording files are never changed
- [ ] Player: a transcript pane under the playing row that follows playback (the current line highlighted, tap a line to seek), and search across transcripts from the Recordings search and the command bar
- [ ] Speaker turns marked "You" / caller where the recording is two-channel; otherwise one speaker
- [ ] Follow-ups (user, 2026-12-08): the Phase 9 LLM reads each new transcript and pulls out commitments with a time ("I'll send it Friday", "call you back at 3"). Each must quote its transcript line and pass the same slot check (every time and name appears in the transcript), else it's dropped
  - [ ] They become a Lowdown source, so the Rhai script can rank them and the summary can mention them ("Call Sam back by 3")
  - [ ] Each also posts a notification "Add to calendar?" with literal **Add to calendar** and **Dismiss** actions; Add opens the calendar app's new-event screen prefilled (`ACTION_INSERT`, no WRITE_CALENDAR), the person confirms there. Uses the POST_NOTIFICATIONS ask from Phase 9 screen-off reminders; off by default under its own setting "Suggest events from calls"
  - [ ] Transcript text never goes into logs; only counts
- [ ] Feeds Ask Tang (Phase 19)
- [ ] Device: a known recording transcribes on the 10a with ≤ 10 % word error rate [proposed]; tap-to-seek lands within 0.5 s; transcripts go when the recording or the setting goes; on battery ≤ 1 transcription per hour in `batterystats`; a call saying "I'll call you back at 3" → a Lowdown follow-up and an "Add to calendar?" notification that opens a prefilled event

## Phase 20 — Onboarding wizard

**Goal:** a full first-run wizard that takes a new user from install to a Tang set up their way: default launcher, permissions, look, layout, pages and on-device features. It can be re-run any time from settings, and after an update it shows only what's new (user, 2026-12-07).

**Status (2026-12-07): designing.** Design starts in the design file (page "Onboarding"); code waits for the design.

**Rules**
- Every step can be skipped and Back always works. Skipping leaves the default listed for that step. Closing the wizard halfway keeps what was chosen, and it resumes at that step next time.
- Permissions are asked only on the step that needs them, after one plain sentence on why. A refusal never blocks the rest; the step shows how to grant it later.
- Nothing pops: steps slide sideways (Back slides the other way), cards and previews animate in and out, at 120 Hz with no dropped frames.
- Colours come from the wallpaper picked so far (Tang Light and Dark until one is picked).
- Text uses the Tang voice (loud -ang rhymes); buttons, menus and settings rows stay literal (Next, Back, Skip, Done, Allow). Icon buttons for close and back, with literal accessibility labels.
- Every form has a visible submit button, and ✓ on the keyboard submits.
- On-device rule: nothing uses the network except downloads the user picks (Tang voice, models, feed sources), each with its size shown and Wi-Fi only by default.
- Works with TalkBack, large fonts (up to 200 %), landscape and tablets, and gesture or 3-button navigation.

**Frame (every step)**
- Top: progress dots (current step filled) and a close (✕) icon button that asks "Finish later?" with Finish later / Keep going.
- Middle: a title (Tang voice), one short line, and the step's content; long content scrolls under a fixed footer.
- Footer: Back (text button, left), Skip (text button), Next or the step's action (filled button, right). The last step's button is Finish.

**Steps**
1. **Welcome**
   - The Tang wordmark animates in over the current system wallpaper; title "Welcome to Tang, let's get this thang hangin'." and one line on what Tang is (a private, on-device home screen).
   - Buttons: Get started; Restore from backup (opens step 2 in restore mode).
   - Detects fresh install, update, or restored data. After an update, it lists only the new steps since the version last set up ("What's new" mode) and starts there.
2. **Bring your stuff** (default: clean grid with the apps Android suggests for the dock)
   - Options as cards: Start fresh; Copy my current home (where the old launcher's layout can be read: Pixel Launcher and Launcher3 backups, otherwise a best guess from most-used apps); Restore a Tang backup (file picker for a Tang `.tar` or `layout.toml`).
   - A preview of the grid that will result, before anything is applied.
3. **Look** (default: Tang theme, auto light/dark)
   - Theme preset cards (wallpaper set, icon style, icon shape, colours); then a wallpaper from that set; then Light, Dark or Auto.
   - A live, scaled home preview updates as they pick; applying copies the preset's values so each part can be changed later on its own.
   - Sets the system wallpaper on Next (there's no Tang backdrop).
4. **Home and grid** (default: 5×5, dock on, labels on)
   - Grid size stepper (columns × rows) with the live preview; dock on every page (a grid row, no suggestions); icon labels on or off; icon size.
   - Command bar: on or off and its position; placeholder "Do that thang…".
5. **Workspaces and pages** (default: one workspace, Home + Feed)
   - Workspace list (name, wallpaper) with Add workspace; for each, a row of page slots filled from page-type cards: Home, Feed, Recordings, Radar, Lowdown, later Chat. Drag to reorder, tap ✕ to remove.
   - Shows what each page type does in one line; page types that need a later step (Radar needs a place) are marked.
6. **Feed** (default: off until sources are picked)
   - Topic chips for starter sources (curated list in the repo, no tracking), Add a site (URL field, Add button), Import OPML.
   - Smart topics: on-device on or off, with its download size if the model isn't present.
   - Refresh: Wi-Fi only on or off, how often.
7. **Read aloud** (default: the phone's voice)
   - Voice list: Tang voices (with Hear it) and the phone's offline voices; the Tang voice download card (size, Wi-Fi only, progress, Cancel), including the fast voice.
   - Reading speed slider with Hear it at that speed.
8. **Lowdown and weather** (default: no place, so no weather)
   - Place: Use my location (asks location permission, coarse only) or type a place (search field, ✓ submits).
   - Units (°C/°F, km/mi, 24 h/12 h, prefilled from the phone's locale); which cards show (calendar, reminders, weather) and the permissions each needs, asked when switched on.
9. **Calls and recordings** (default: off)
   - Plain explanation of call recording, the law reminder, and what's stored on the phone only.
   - Switch on → asks the needed permissions; pick where recordings go and how long they're kept.
10. **Notifications and gestures** (default: badges off)
    - Notification access for badges and the Lowdown (opens the system screen; the step detects the result on return).
    - Gestures: swipe down for notifications or search, double-tap to lock (needs Accessibility, explained before opening).
11. **Make Tang your home**
    - Requests the Home role (`RoleManager.ROLE_HOME`); on refusal, shows how to set it from Android settings later, and Tang keeps working as an app until then.
    - On GrapheneOS and phones without Google services, the same flow with no Play-only APIs.
12. **Done**
    - A summary list of what was set, each row with an Edit link back to its step; Finish lands on home with an animated reveal (the preview grows into the real home).

**Build**
- [ ] Wizard component from the shared components: frame, progress dots, footer, slide transitions. Steps are data (`Step { id, title, needs, default, view }`), so a new feature adds a step without new wizard code, and "What's new" mode is the steps added since a version.
- [ ] Wizard state in its own file, saved after every step; choices are applied at the end of each step, so closing early keeps them. Restored data skips straight to the summary.
- [ ] Settings → "Set up Tang again" re-runs it with current choices as defaults; "Show what's new" re-runs only new steps.
- [ ] Permission helper shared by all steps: rationale, request, result, how to grant later; never asks twice in a row after a refusal.
- [ ] Home preview component (scaled live home) shared by Look, Home and grid, and Done.
- [ ] Copy: every title and line in one table in the repo, checked against the voice rules.

**Design (FigCraft, page "Onboarding")**
- [ ] Artboard per step in Tang Light and Tang Dark, every state captioned (default, filled, permission asked, refused, downloading, error, landscape, large font).
- [ ] Wizard frame, progress dots, footer and option cards as library components on the Components page.
- [ ] Motion notes: step slide, preview updates, final reveal.

**Tests**
- [ ] Unit: step ordering, "What's new" selection by version, state save and resume, defaults applied on Skip.
- [ ] Desktop (`scripts/desktop.sh` scripts, screenshots per step): a full run; skip everything; close at step 6 and resume; Back from every step; restore from a backup.
- [ ] Device (10a, data backed up first and restored after): fresh state through to home; each permission refused, then granted later; Home role refused, then set from Android settings; re-running keeps the layout and settings; update mode shows only new steps; TalkBack reads every step and control; 200 % font and landscape fit; 120 Hz with no drops on step changes.

**Exit:** on the 10a, a fresh install reaches a fully set-up home through the wizard in a few minutes; every step can be skipped, revisited and re-run; refusing any permission never breaks setup.

## Phase 21 — Refactor: clean code, strict lints, a general back end, then Tang 2.0

**Goal:** zero errors and warnings with `clippy::all`, `clippy::pedantic` and `clippy::nursery` set to deny; tidy, reusable front-end components; and a back end redesigned as a whole around shared, general pieces, using a Tokio multi-threaded runtime, Rayon, SIMD and inline assembly where measurements show they help. It ends with the Tang 2.0 release (user, 2026-12-07).

**Status (2026-12-07): not started.** Runs after the feature phases; no refactoring before then.

**Rules for the whole phase**
- No behaviour or look changes unless a step says so. Every step is checked with desktop screenshots before and after (`scripts/desktop.sh --shots`), then the regression suite (Phase 21) on the 10a.
- Small commits, one subsystem at a time; main stays releasable throughout.
- Every performance change (Tokio, Rayon, SIMD, assembly) lands with a benchmark showing the before and after numbers; a change that doesn't win is dropped.
- The F-Droid reproducible build (`scripts/release.sh`) must still produce identical APKs.

**1. Baseline (do first)**
- [ ] Record today's numbers on the 10a: cold start, frame drops at 120 Hz on each page, RAM, APK size, battery over an hour of feed reading and read aloud, Tang voice compute per second of audio, feed refresh time, smart-topics indexing time.
- [ ] Count warnings per crate under the new lint set, so progress is measurable.

**2. Lints and warnings**
- [ ] Workspace `[workspace.lints]`: rust `warnings = "deny"`; clippy `all`, `pedantic` and `nursery` at `deny`. Every crate inherits them (`lints.workspace = true`).
- [ ] Any `#[allow]` is on the smallest item, with a comment saying why (for example a GPUI builder chain that `too_many_lines` can't judge fairly). No crate-wide allows.
- [ ] Clear every warning for the desktop and Android targets, examples and tests included (`--all-targets`).
- [ ] Java: `-Xlint:all -Werror` in the Android build; clear deprecations (for example the old `TextToSpeech` and `AudioTrack` calls).
- [ ] `scripts/run.sh`, `scripts/desktop.sh` and the release build fail on any warning; a `scripts/lint.sh` runs everything.

**3. Front-end components**
- [ ] Inventory the GPUI views and list every repeated pattern: sheets, dialogs, list rows, settings rows, chips, icon buttons, text buttons, sliders, toggles, overflow (⋮) menus, page headers, empty states, progress, toasts.
- [ ] One `ui::components` module: each component has a typed builder, theme colours from the wallpaper palette, the motion rules (nothing pops), a literal a11y label, and a keyboard or ✓ submit where it's a form.
- [ ] One artboard per component in the design file with every state captioned; code and design use the same names.
- [ ] Split the big view files (`feed_view.rs`, `feed_speak.rs`, home, drawer, settings, radar, recordings) into per-component files under a size limit; views compose components instead of styling inline.
- [ ] Shared page chrome: every page type (Feed, Recordings, Radar, Chat, Lowdown) gets its header, ⋮ settings and scroll behaviour from one place.

**4. Back end, redesigned as a whole**
- [ ] Map every subsystem and what it does by hand: feed (fetch, extract, rank, store), read aloud (script, voices, synth, playback), smart topics (embeddings), weather and radar (fetch, decode, cache), recordings, the Lowdown, settings and layout, the Android bridge (JNI calls, threads, callbacks), logging.
- [ ] Design shared layers, written up here before any code moves:
  - **Net:** one HTTP client and cache (ETags, size limits, Wi-Fi-only rules, offline behaviour, the on-device rule), used by feed, weather, radar and model downloads.
  - **Jobs:** one scheduler for background work (refresh, indexing, downloads) with priorities, cancellation, charging and idle conditions, and progress the UI can show.
  - **Models:** one runtime for every on-device model (Kokoro, smart topics, later speech-to-text and chat), following Phase 17's decision; pinned downloads with SHA-256 in one place.
  - **Storage:** one database layer and migrations, following Phase 19's Turso and WeftDB choice; one place for files and backups.
  - **Bridge:** typed JNI calls generated or wrapped once, with one rule for which thread calls what.
  - **Log:** one structured log (today's `flog` CSVs) with levels and size limits.
- [ ] Generalize where several features do the same thing: page types share a trait for state, settings and lifecycle; downloads share one installer; caches share one eviction policy.
- [ ] Remove dead code, duplicate helpers and unused features found on the way.

**5. Concurrency and speed**
- [ ] Tokio multi-threaded runtime, started once and owned by the app: all network, file and timer work goes through it, replacing ad-hoc `std::thread` spawns and blocking calls. The GPUI thread never waits on it; results come back through channels.
- [ ] Rayon for CPU-bound batches: article extraction on refresh, embeddings, index builds, radar frame decoding, image thumbnails. Its pool runs below UI priority and is sized for the 10a's cores so it never steals the frame budget.
- [ ] SIMD (`std::simd` when stable on the pinned toolchain, else `wide`) for hot numeric loops: audio resampling, gain and mixing, float-to-PCM conversion, vector similarity for search, radar and image decoding.
- [ ] Inline assembly (`core::arch::asm!`) only where a profiled hot spot still beats safe SIMD on the 10a's ARMv8 cores. Each use sits behind `cfg(target_arch = "aarch64")`, has a portable Rust fallback, has a test that both give the same results, and keeps the build reproducible.
- [ ] Re-check the read-aloud pipeline on the new runtime: synth workers, read-ahead and playback with no underruns at 4×.

**6. Tests**
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` is clean for the desktop and Android targets; the Java build is clean with `-Werror`.
- [ ] All unit tests pass; new tests cover the shared layers (net cache, jobs, model installer, storage migrations).
- [ ] Benchmarks (`cargo bench`) for every Tokio, Rayon, SIMD and assembly change, kept in the repo.
- [ ] Device: the regression suite (Phase 21) passes; against the baseline, no new frame drops at 120 Hz, cold start no slower, RAM and battery no worse, APK no bigger without a reason written here.

**7. Tang 2.0 look** (prototyped on `v2.0-design`: printed-paper wallpaper, grain, tilt sheen, raised icons)
- [ ] Background can be a specific solid colour instead of a photo (e.g. Tang Light `#F5F2E8`), with the same paper grain and sheen over it (user, 2026-12-09).

**Open device checks (moved from the regression suite, 2026-12-07)**
Checks from finished phases that have not yet passed on the 10a (many passed only on desktop, noted on the line). Run them in guided batches with the user, following the regression-suite rules below; when one passes, tick it and move it into its regression-suite section.

*Wallpaper parallax*
- [ ] Workspace switch with the chip slide → no snap or fight; the new workspace's position lands as the slide ends — 2026-12-04 desktop: offset sent at slide start, one jump; whether it reads as a snap needs the phone
- [ ] Lock screen keeps a centred crop; existing installs re-hang the home wallpaper once (key `+pan`) and then never again on restart
- [ ] Page swipes hold 120 Hz with ~0 dropped frames while offsets stream (Perfetto)

*Home/grid/dock/folders*
- [ ] Remove a top widget, then add it back → pins never move; pins that no longer fit take free cells or bring up the reflow sheet (P4) — 2026-12-04 desktop: logic covered by unit tests; on-screen pass on the phone
- [x] Long-press the wordmark and use Edit, Size 1/2/3 and Remove, then re-add it from the home menu → edits in place in Shrikhand, shrinks to fit; Size changes the rows (P4) — 2026-12-08 desktop: regress-home-wordmark (Edit text persists as a widget, Size tiles migrate the band to rows=3, Remove + undo expiry, re-add from the home menu picker; a11y audit clean)
- [x] Drop onto an empty dock slot, an occupied dock slot, a full dock, a free home cell, an occupied home cell, and a full home or outside → lands in that exact slot / pushes the others aside / REJECT and spring back ("Dock's full, no room to hang") / lands there / pushes aside / REJECT; nothing ever moves from the dock to home (P4, pixel-parity) — 2026-12-08 desktop: regress-home-drop-matrix passes all six cases from the drop-resolution log (`-> Dock(4): Confirm`, `-> Dock(2): Confirm` push, `-> Dock(4): Reject` on a full dock with a home item, `-> Home(Pos { row: 4, col: 3 }): Confirm` land, `-> Home(Pos { row: 3, col: 2 }): Confirm` push, `-> Outside: Reject`); centre-release folder-join vs off-centre reorder documented in the script header; phone leg split out below
- [ ] Drop matrix on the phone: haptics (Confirm/Reject buzz), spring-back animation and the "Dock's full" pill read right on glass — 2026-12-08 desktop logic pass above; device leg for Claude
- [x] Rest a dragged icon over another icon away from its centre for ~650 ms → the neighbours slide aside (animated); move away → they slide back; on a full page drag the top-left icon to the bottom-right → the others shift and it lands there (pixel-parity Stage 2) — 2026-12-04 desktop: unit tests only; animation on the phone. 2026-12-08 desktop: the landing assertion is covered by regress-home-drop-matrix case 5 — an off-centre release on an occupied cell logs "-> Home(Pos { row, col }): Confirm" through the same reorder path that shifts every cell in between; the slide-aside / slide-back motion itself has no desktop analogue and joins the phone leg below
- [ ] Phone: aside-slide animation while a drag rests over another icon (~650 ms), slide-back when the drag moves away, and a full-page top-left → bottom-right reorder with the page shifting around it (604's animated half) — device testing belongs to Claude
- [x] On a last page holding only a widget, drag an icon past the right edge → a new page opens (pixel-parity M10) — 2026-12-04 desktop: regress-home-edge: edge drag opens a new page; the widget-only last page not set up yet. 2026-12-08 desktop: regress-home-edge-lastpage + edge-lastpage fixture (one icon on the first page, wordmark widget alone on the last): spring-load turn lands on the widget-only page, the next turn inserts one empty page (Page 3 of 3 mid-drag), the dropped icon lands there and the page stays
- [ ] Drop an icon, a folder and a configured widget on Remove, and remove a widget from its menu and its edit chrome → each fades out and "Gone with a bang" shows with an Undo icon button; Undo restores, ~4 s commits — 2026-12-07 desktop: drop-targets + regress-home-folders2 (icon Remove, Undo, ~4 s auto-commit) + regress-home-remove-folder (folder drag-to-Remove: gone from home, dock control untouched, Undo restores the cell in layout.toml, re-remove commits after ~4 s) pass; the widget cases stay on the phone (desktop draws no app widgets)
- [ ] Swipe down on home → the shade opens, and closing a sheet never pulls the shade down (4.6)
- [ ] Add the Digital clock, then move, resize, remove and restart → bind and configure flow runs, minimum size respected, handles stay off the Back edge, removed id freed, widgets survive (4.6)
- [ ] Long-press an app that provides widgets → a Widgets entry with previews (4.6)
- [ ] Chrome "Add to Home screen" and an app widget pin request → the confirm sheet appears, then the item is placed like a drop (4.6)
- [ ] Grant notification access and post a notification → a dot on the home, dock and drawer icons, and the popup shows the newest notification; revoke afterwards (4.6)
- [ ] Toggle "Allow Home screen rotation" → portrait by default; home rotates only while the toggle is on (4.6)
- [x] Release a dragged app right on another app's icon (no wait) → hint pill, ring, then a folder with a category name; release near the cell edge instead → the two reorder, no folder; dropping on a folder icon adds the app (4.5, pixel-parity Stage 3) — 2026-12-08 desktop: regress-drop-merge (release right on another icon → "The Gang" 2-app folder replaces the target cell, source cell gone, layout.toml keeps both apps) + regress-home-folderdrop (32 px off-centre release reorders with no folder — resolution log asserted; drop onto a folder icon adds it — Play badge 4→5 apps, source cell gone) pass; hint pill/ring motion stays on the phone
- [ ] Open a folder with more than 16 apps → centred card, at most 6 columns, scrolls after 4 rows with fade and thumb, "N apps · scroll for more" (4.5) — 2026-12-04 desktop: unit tests only
- [ ] Tap the pencil to rename → field with accent border above the IME; Enter or tap outside saves, empty reverts, long titles ellipsize (4.5) — 2026-12-04 desktop: folder-open + regress-home-folders2: save and empty-revert pass; ellipsis and IME position on the phone
- [ ] Drag an app inside an open folder and rest on another slot → the apps slide to make room (250 ms); drop inside → the new order stays. Drag out of the ring → the folder closes ~400 ms later and the drag carries on over home; a folder left with one app dissolves (4.5, pixel-parity Stage 8, H11) — 2026-12-04 desktop: regress-home-drag: drop inside adds it; slide-to-make-room by unit test only
- [ ] Long-press a folder → "FOLDER · name · N IN THE GANG" header, rows Open / Rename / Ungroup / Remove folder…; Ungroup returns apps to free cells; "Remove folder…" confirms and sends apps to the drawer (4.5) — 2026-12-04 desktop: regress-home-menus/folders2: header, Ungroup, Remove folder… confirm pass (tap-through fixed 4cb74c6). 2026-12-08 desktop: regress-home-folder-drawer — Remove folder… from a dock folder confirms and the folder leaves home; its apps stay launchable in the drawer (the drawer lists every installed app regardless of placement, so "back in the drawer" is availability-after-removal). Also 2026-12-08 desktop: regress-home-folders2 opens the drawer after Remove folder… and asserts F-Droid + Element (two of the removed Play apps) are launchable there — apps-to-drawer verified
- [ ] Place an app widget off column 0, swipe to the next page and back ×5 (including a slow drag and a cancelled half swipe) → it never moves; `layout.toml` keeps its column — 2026-12-04 desktop: desktop draws no app widgets: phone
- [ ] Place an app widget and long-press it before any swipe → edit mode opens — 2026-12-04 desktop: wordmark edit mode opens on desktop; app widgets on the phone
- [ ] Open each sheet over a placed app widget (Wrangle pages, Brang in a page, weather, calendars, icon picker, Lowdown menu) → the widget never draws over the sheet or scrim, and it fades out and back in, never cuts (3899610)
- [ ] Restore launcher files from a backup taken before a widget was added → on launch `dumpsys appwidget` lists no Tang widget id that the layout doesn't use (58dbd84)

*Drawer & search*
- [ ] Open search and the drawer → every launchable app is listed with its real icon, and no placeholders remain once the cache warms (P3)
- [ ] Install, update and uninstall a test APK while Tang is open → it appears, its icon refreshes, then it disappears, with no relaunch; remove the APK when done (P3)
- [ ] Show many results with the IME up, in portrait and landscape → the list stays between the status bar and the pill/IME, scrolls fully and re-anchors (P3)
- [x] Open popup, folder, drawer and Feed, type a query, switch workspace, then press HOME → all close and you land on the default workspace; a second HOME is a no-op; Search-first shows the Frequent row (P4) — 2026-12-04 desktop: regress-fields-drawer2: popup, drawer, query, home menu close; second HOME no-op. 2026-12-07 desktop: regress-home-contract covers folder close on HOME, `>ws` workspace switch landing HOME back on the default workspace, and Search-first's Frequent row (shot review — the row has no a11y label). 2026-12-08 desktop: Feed→HOME asserted in regress-home-contract after the momentum-stamp freeze fix (0ea3386)
- [ ] Open the drawer slowly and with a fling, then close it with swipe down, Back and HOME → it follows the finger 1:1, opens past 40% or on a fling, and the grid doesn't scroll (P4) — 2026-12-04 desktop: thresholds pass (regress-fields-drawer2); 1:1 tracking on the phone
- [ ] Scrub the A–Z rail at the edge, then tap M → bubble and CLOCK_TICK per letter, no back gesture, and the target row isn't hidden under the pill (P4/3.7) — 2026-12-08 desktop: regress-fields-rail-scrub asserts the scrub bubble names each letter (TalkBack-following a11y node), CLOCK_TICK on crossing, drawer stays open; back gesture and pill overlap remain phone-only
- [ ] Open the drawer → the suggested-apps row is at the top (4.6)
- [ ] Use the pill: focus, type, backspace to empty, no-match query, launch → 4 dp lift and ring, chars pop in without replay, noodle caret, shake about 192 ms after no match, 48 dp mode key (3.7)
- [ ] Trigger the Loading, Error, Disabled and Read-only pill states → sweep bar, accent2 error ring with retry, readable placeholder (3.7)
- [ ] Fling the full app list → momentum carries about 30 rows, no stutter, frames near the display cap at 60 and 120 Hz (P1)
- [ ] Add a widget, back out of its configure activity, return to Tang → search stays closed, no keyboard (0e47658)

*Long-press menu & shortcuts*
- [x] Long-press icons near the top and bottom edges → the popup sits above or below with the notch flipped; header, tabs and footer stay pinned; the scrim closes it; the header grows at 2.0 (3.7) — 2026-12-04 desktop: regress-home-menus: placement and notch flip pass; 2026-12-08 desktop: regress-popup-scrim passes (scrim tap closes the menu; label-tap aims at the full-screen band's centre under the card, so the script taps bare scrim by coordinate); TANG_FONT_SCALE=2.0 run grows the header (card 518→527 px tall, row text truncates first)
- [ ] Run App info, Hide and Uninstall (cancel dialogs) → system pages open; Uninstall hidden for system apps and "Uninstall updates" shown for updated ones; Hide is undone in Hidden apps (P3/3.7)
- [x] Long-press a home, dock or drawer icon and move past the slop → the popup closes and the icon lifts; a drag from the drawer drops the sheet (P4) — 2026-12-08 desktop: regress-home-drag covers the home case; regress-drawer-drag covers dock + drawer (popup opens on hold, closes past the slop as the icon lifts, an off-grid drop springs back; a drawer drag drops the sheet and pins the app to a free home cell in layout.toml)
- [ ] With Tang as default home, drag a shortcut out by its handle → it pins to home; when Tang is not default, only Open shows (P4)
- [ ] Long-press a menu shortcut and release inside the card → it lifts and settles; dragged out, it pins (3.7) — 2026-12-04 desktop: regress-home-shortcuts: settle and pin-out pass; not-default-home half on the phone
- [ ] Overscroll the menu, then tap a disabled action → stops at 8 dp and the card shakes (3.7) — 2026-12-04 desktop: card nudges and stays open; 8 dp stop and shake unmeasured
- [ ] Long-press a folder, empty home and a widget → same menu rows and spoken labels as the visible Tang copy (3.7) — 2026-12-04 desktop: labels fixed 33d9bcb; widget menu left
- [x] Long-press empty home and open Widgets, Wallpaper & style (view only), Icon shape and Home settings → live mini-home sliders, unhide works, the default-home role dialog opens (cancel it) (P4) — 2026-12-04 desktop: mini-home fixed 8c3cae5 (regress-home-settings); Wallpaper & style, Icon shape, unhide, role dialog left. 2026-12-08 desktop: regress-home-sheets covers the rest — widget picker from the home menu, Wallpaper records the system-picker request (view only), Icon shape picker applies Square and persists icon_shape = 4 to layout.toml, Hidden apps lists seeded search.hidden rows and Unhide rewrites config.toml in place keeping the other entry; Default home & backup row shows host state (role dialog itself stays phone-only — desktop request_default_home() is a no-op)
- [ ] Check an app popup on GrapheneOS → no "Pause app" entry (4.6) — 2026-12-04 desktop: desktop popup lists "Pause Vanadium" — check on the 10a
- [ ] Turn system touch feedback off, then on → CLOCK_TICK, LONG_PRESS, CONFIRM and REJECT haptics stop and resume with the system setting (P4)

*Settings search & GrapheneOS*
- [ ] Search play, google, gms and push → apps that need Play appear, the "needs Play" tag shows only where Play is missing, and results aren't flooded (3.6)
- [ ] Search `offline` and `no sensors`, then toggle one test app's Network → exact match against Settings; restore Network (3.6)
- [ ] Look at a row for an app without Network → wifi-off marker at the right edge with no layout shift (3.6)
- [ ] Open the popup's Permissions tab → one 48 dp row per permission with sublabels, a switch opens App info, Tang never flips a toggle, and no lag on resume (3.6)
- [ ] Search `work` and `private` → only that profile's apps; a locked Private Space is hidden in search and the drawer (3.6)
- [ ] Lock and unlock Private Space from search (skip if the device has none) → the state changes and the label matches; restore the original state (3.6)
- [ ] Run End session from a secondary user → the system user switcher opens with no crash (3.6)

*Call recordings*
- [ ] Use only synthetic `CallRecord_*.m4a`/`.wav` files in Recordings/CallRecordings, never real recordings, and delete them afterwards (3.6)
- [ ] Fresh install or access revoked → access screen with Grant folder / Allow all audio; Allow all audio works on GrapheneOS; toggles request permissions; revoke afterwards (3.6)
- [ ] Add synthetic files → header "N recordings · size · folder", day groups, direction glyph only with call-log access, .wav/.m4a/.amr listed, live MediaStore updates (3.6)
- [ ] Tap a row → plays in place, scrubbing works on repeat drags, speed/Share/Note/Delete work, pauses in background, Back leaves select mode first (3.6)
- [ ] Use the All, Contacts, Unknown and Long filters and search name, number and note → correct results; also in main search; Enter opens the page (3.6)
- [ ] Multi-select synthetic files and Move to trash → one consent dialog, recoverable trash, Storage & cleanup bar and review sets shown (3.6)
- [ ] On GrapheneOS → the Recordings page is available as a pager page type, with 48 dp targets at the largest font scale (3.6)

*Theme/palette/P3*
- [ ] Toggle system dark mode → regenerates live, AA contrast in both modes; restore the setting (3.5)
- [ ] Set display_gamut to srgb, then p3 → dataspace SRGB, then forced P3; restore to auto (3.5)
- [ ] With P3 active → palette generated in P3 and all text pairs pass AA on the displayed bytes, match highlight included (3.5)
- [ ] Look at the wordmark and date on the current wallpaper → contrast ≥ 3:1 (cream wallpaper is an open item) (3.7) — 2026-12-04 desktop: readable by eye on light Wallpaper (auto); ratio not measured
- [ ] Look at the screen edges and pull the shade → wallpaper behind Tang with no fringe, transparent system bars (P3)
- [ ] Edit a theme file → the UI recolours without a restart (P2) — 2026-12-04 desktop: reload only on resume; needs a runner resume step or the phone

*Workspaces & pages*
- [ ] Swipe through a workspace's pages → one swipe is one page, dots track position, any page type renders in any slot, and swipes never switch workspace (P5) — 2026-12-04 desktop: one swipe one page, dots, Feed slot pass; chips unchecked
- [ ] Tap a chip → about 250 ms slide with CLOCK_TICK, wallpapers slide with their pages, chrome cross-fades, no slide with reduce motion (P5) — 2026-12-04 desktop: regress-ws-chips: CLOCK_TICK + switch; slide timing and reduce motion on the phone
- [ ] Switch via chip, home menu, `>ws`, dragging over a chip, HOME and relaunch → same animation and the correct workspace and theme each time (P5/3.7) — 2026-12-04 desktop: regress-ws-chips: chip, >ws, HOME, drag-over-chip pass; relaunch left
- [ ] Look at the Workspaces widget → centred capsule, edge fade, inverted current chip, labels follow the label rule (P5) — 2026-12-04 desktop: capsule + inverted current chip pass; edge fade needs 3+ chips
- [ ] In edit mode, add, rename, reorder, set default and delete workspaces → cards with preview and theme pill; rename replaces the prefilled name; deleted apps return to the drawer (P5/3.7) — 2026-12-04 desktop: rename-replaces-prefill passes; no theme pill on cards — design call
- [ ] Back up, then `adb reboot` → layout.toml byte-identical and workspaces intact (P5)
- [ ] Apply each curated theme → system wallpaper is its first background, colours match the design file's Theme variables, icon style and shape switch with the colours in one frame; then change the wallpaper, icon style and shape one at a time → none reverts (curated themes) — 2026-12-04 desktop: applies; one-frame switch needs a phone recording
- [x] Upgrade with a saved layout on Retro Stripe / Outrun / an Omarchy built-in → home keeps its look, picker shows the old id as gone, `>theme` lists only current themes (curated themes) — 2026-12-04 desktop: regress-ws-legacy-theme: colours kept, >theme lists current only; 2026-12-08 desktop: regress-theme-gone asserts the picker header names the retired id "(gone)" (a11y heading node), Forget preset offered; the full phone upgrade path stays on the phone
- [ ] Screen-record a theme switch with drawer, popup and folder open → colours, wallpaper and icons change in one frame (P5)
- [ ] Switch bundles and check `dumpsys wallpaper` → the system wallpaper is unchanged (P5)
- [ ] Import… an Omarchy theme via SAF → copied, WCAG-adjusted and applied; remove the test theme afterwards (P5)
- [ ] "Hang it on": ONLY with explicit user approval → the chosen target is set, never by a workspace switch; restore the original wallpaper (P5)
- [ ] Run 10 themed switches at 120 Hz → at most 2 dropped frames and a worst frame of about 17 ms or less; restore Smooth Display (P5)
- [ ] After closing sheets → IME Back reaches Tang, no double page flip, no shade pull, edit-card drags move (P5)

*The Lowdown & icons*
- [ ] Add The Lowdown from Widgets › TANG, then move, resize, remove and restart → behaves like any widget, `tang:lowdown` entry survives (P6)
- [ ] Add the wordmark widget and switch bundle → its shadow layers recolour with the cross-fade (P6)
- [ ] Resize the lowdown to 4×1, 2–3×1 and 4×2 → weather, short date and line 2 rules hold; plain text with a halo only (P6)
- [ ] Create an event under 1 h away, at max font → "X in N min" on one line with an ellipsis; delete the event afterwards (P6)
- [ ] Set an alarm, plug in the charger and add an event (2 rows) → time/place, alarm and "Charging · NN %" lines; undo afterwards (P6)
- [ ] Tap date, event and weather → calendar, event, weather sheet (P6). Battery and alarm taps are still open Phase 8 items; add them here once they pass
- [ ] Long-press the lowdown → scrim, ring, "THE LOWDOWN" menu with Size, settings, Weather and Remove; Back closes it (P6)
- [ ] Change an event while hidden, then return → updates only while visible, and READ_CALENDAR is asked only once (P6)
- [ ] Open Weather… → nothing fetched before Turn on, only coordinates sent, no stray `.tmp` byte (P6)
- [ ] Tap the weather → details sheet with its age; swiping it down or Back closes it without pulling the shade (P6)
- [ ] Choose Tinted, then Original icons → monochrome layer in accent or a letter fallback, work badge kept (P6)
- [ ] Choose the Arcticons pack → coverage shown, contrast-aware tile, uncovered apps fall back to Tinted with a dot (P6)
- [ ] Open the Icons picker → previews, coverage bars, instant apply, Back or swipe closes it (P6)
- [ ] Cycle Icon shape and revert → follows the system mask with hard shadow, applies to letter tiles too (3.7)
- [ ] Toggle the home and drawer label settings → separate control, home rows tighten, the dock never shows labels (3.7)
- [ ] (open item, not yet passed) Run the day-long `lowdown-battery.sh` soak → no screen-off work, 0 wakeups and wake locks, weather only on charger + unmetered (P6)

*Feed*
- [ ] Back up feed.db and run `feed-report.sh start` before Feed checks (P7)
- [ ] Swipe right on empty home or the top region → Feed opens; Back returns to the workspace you came from; no animation with reduce motion (P7) — 2026-12-04 desktop: Back fixed 86ddbb7 (regress-feed-main); reduce motion left
- [ ] Open the page with 500+ items → under 150 ms; a fling over 600+ items: target 60 fps, accepted median ~57 fps (engine pacing); flag anything below 57 (P7)
- [ ] Check the empty, offline (airplane mode) and broken-feed states → correct cards; turn airplane mode off (P7)
- [ ] Open an article → reader header, link opens in Vanadium, Back closes (P7) — 2026-12-04 desktop: header and Back pass; Vanadium hand-off on the phone
- [ ] Switch sort modes and edit weights and rules → live reorder, previews, parse errors, Why-this bars (P7) — 2026-12-04 desktop: reorder, weights peek, Why-this pass (regress-feed-sort); parse errors left
- [ ] Add by URL, browse lists and add from Git → discovery, HTTP refusal, lists load, sync only when Browse is opened (P7)
- [ ] Manage feeds: rename, re-tag, mute and remove → applied; errored feeds shown in accent2 (P7) — 2026-12-04 desktop: mute + accent errors pass; rename, re-tag, remove left
- [ ] Set feed = false → no page and no FeedJob, feed.db untouched; restore (P7) — 2026-12-04 desktop: regress-feed-off: no page, files untouched; FeedJob on the phone
- [ ] Run the FeedJob → only on charger + Wi-Fi, no wake locks; no thumbnail requests on metered while closed (P7)
- [x] Check Feed error cards, ⋮ and reader buttons → every clickable is labelled (3.7) — 2026-12-04 desktop: labels added a8ed4ef, de46bc2; 2026-12-08: suggested-tag keep/drop discs and the rules/script code mirrors labelled (8fae42b); regress-feed-taglabels probe green over the whole flow
- [ ] Check each state card's single action: empty → "Add feeds", per-feed error → "Open feed settings" ("retrying with backoff"), offline → "Last refreshed N ago. Pull to retry" (P7)
- [ ] Open an article with small inline images and emoji → images stay at their natural size (not stretched), no tofu boxes, no stray "." in the reader header — 2026-12-04 desktop: no tofu, no stray "."; image size needs a reachable image host
- [ ] Read aloud an article containing `?.` and `!".` runs → no crash (1d4554e)
- [ ] Read aloud → the title, headings, paragraphs and links (inverted fill) each highlight as they are read (0eab284)
- [ ] Pause, then press Back / Next → the player stays up, the view glides to the sentence, Play starts there (a1d567d, cbe70d0)
- [ ] Read aloud a long article → 20+ sentences in, the sentence being read is still on screen (no overshoot, 1a9fa11)

*Smart feed (scripts, smart topics)*
- [ ] Smart topics: opt in → download (or side-load into files/feed/model) → a forced SmartJob embeds; topic chips → filter card; "More like this thang" is on topic; Turn off (twice) deletes the model dir and vectors (P7.5)
- [ ] Battery: `scripts/smart-battery.sh start`, unplug → a full pass costs ≈ 4.4 mAh per 500 articles or less (P7.5)

*Motion & reduce motion*
- [ ] Set animator scale to 0 and open search (empty, typed, idle) → static caret, end states only; restore 1.0 (3.7) — 2026-12-04 desktop: caret steady under reduce motion fixed a8ed4ef; confirm on the phone
- [ ] At scale 0, open the drawer and popups and drag → motion shortens (never cuts, per nothing-pops); touch feedback off disables haptics; restore 1.0 (P4) — 2026-12-04 desktop: motion shortens, never cuts; haptics on the phone
- [ ] At scale 0, search and return Home → no pale wash; restore 1.0 (3.7)
- [ ] Tap Recordings and Feed chips, then make a refused drop → fill slides, chips scroll into view, the hint shakes and fades (3.7)
- [ ] Launch from a row or icon → no crash and the launch options are logged (on Android 16 the system transition is expected) (P3/3.7) — 2026-12-04 desktop: regress-fields-launch: launches logged (pkg/cls); launch options on the phone

*Font scale & accessibility*
- [ ] Check the results, popup tabs and pill at 1.0/2.0 in light and dark → no clipping, all targets ≥ 48 dp (≥ 126 px), TalkBack announces every icon-only control (3.7)
- [ ] Change the font scale live between 1.0, 1.3 and 2.0 → relayout on the next frame, the wordmark fits, no crash (3.7)
- [ ] Search a long name at 2.0 → ellipsized inside the card, the tag drops first, the caret stays visible, top fade shown (3.7) — 2026-12-04 desktop: ellipsized, caret visible; tag drop and top fade left
- [ ] Run a uiautomator dump of results at 1.0 → rows ≥ 126 px, or the 40 dp exception is documented (3.7)
- [ ] Use TalkBack or uiautomator dumps → labelled 48 dp nodes, no overlapping clickables, nothing behind an open overlay reachable, rail announces "Jump to L" (3.7)
- [ ] Open Feed at 2.0 in light and dark → no clipping or overlap (3.7)
- [ ] Open Home, the drawer and a sheet at 1.0 and 1.3 → nothing under the status bar, nav bar or cutout (P1)
- [ ] Widget Gang with TalkBack / `uiautomator dump` → every row and the back button have labels; section headers are app names, never package ids

*Robustness (surface race, crash guard, profiles)*
- [ ] Switch away and back, lock and unlock, rotate (also with the menu open) → clean rebuild, query kept, no blank screen (P1/P3)
- [ ] Lock, sleep, wake, and launch under the lock screen, repeated → Home always draws, no NATIVE_WINDOW_IN_USE or handoff timeout, the restart-Home safety net never fires (P3)
- [ ] Change settings, force-stop and reboot → config and state tomls persist and are never half-written (P2)
- [ ] Run a 45-minute leak loop sampling `meminfo` → native heap flat, Graphics plateaus, same PID, no FATAL (P3)
- [ ] Do a cold start and the full pass while watching logcat → no render-thread panic and no fallback to the plain list (P4)
- [ ] With a temporary work profile: pause, `am stop-user`, then remove it → work tag, tabs and launch work; paused apps dim and ask to unpause; apps vanish on removal; leave no profile behind (P3/4.6)
- [ ] Private space (skip on the 10a, which has none) → apps listed under the private profile, hidden or dimmed when locked (P3)

*Text fields (docs/design/text-fields.md §9.2)*
- [ ] Tap mid-word in the calendar URL → the caret lands at the tapped glyph and Gboard's suggestions reflect that word
- [ ] Gboard spacebar swipe → the caret moves both ways; Backspace then deletes at the caret
- [ ] Autocorrect a mid-string typo → only that word changes
- [ ] Long-press a word → word selected, haptic, handles and toolbar animate in; toolbar shows "Cut / Copy / Select all", plus "Paste" when the clipboard has text — 2026-12-04 desktop: regress-fields-text: selection + toolbar pass; haptic and animation on the phone
- [ ] Drag both handles so they cross → the selection stays valid and the toolbar returns on release
- [ ] Snag, then paste in Messages; copy in Chrome, then "Hang it" in the command bar → both directions work (no doubled "Copied" toast on Android 13+)
- [ ] Rules editor → multi-line caret up/down; long-press on line 30 auto-scrolls while dragging a handle; paste 50 lines → cap enforced with the clang toast
- [ ] Perf: `dumpsys gfxinfo` / Perfetto trace_processor during blink, handle drag and typing in the 8000-char editor → ~0 janky frames at the device rate
- [ ] Nothing pops: record at 120 fps and step through focus, blur, toolbar and handles
- [ ] Hardware keyboard (if available) → shift+arrows select, ctrl-c / ctrl-v work — 2026-12-04 desktop: desktop pass (shift+arrows, copy/paste); real keyboard optional

**Regression suite (run before every release)**
Device checks gathered from finished phases (each tagged with its phase) that have passed on the 10a; rerun before each release and after changes to the areas they cover.

**Automated device run (`scripts/device-regress.sh`, 10a, main @ this commit, 2026-11-30): 27/27 pass** — home role and Home key, search pill, fuzzy and T9 search, no-match, Home clears the query, `>settings dock`, `>zzz` → No command, drawer open/rail/Back, home menu, unified settings + search + Back, app popup + Permissions tab + Back, labelled home nodes, Widget Gang labels and no package-id headers, workspace rename + tap outside (no RefCell panic), relaunch after force-stop, layout survives restart, no crashes. Found and fixed on the way: the settings screen's search field, rows, sliders, back arrow and dock-rows segments had no TalkBack labels, home stayed reachable behind settings, and palette rows were unlabelled. **Guided manual run with the user (2026-11-30).** Batch 1 (contacts toggle + permission, contacts in search, notification access page, default home, web-suggestions sheet): pass; `web_suggestions` ended up on, user to confirm it was chosen. Batch 2 (widgets): three bugs found and fixed: a page added in Wrangle pages vanished after a widget edit (fresh pages now survive the after-drag cleanup), the wordmark / Lowdown didn't slide with page swipes (now ride `page_x`, neighbours slide in), widgets couldn't be dragged diagonally (edit mode claims a free 2-D touch drag; verified on the 10a: diagonal move and bottom-handle resize). User confirmed the slide and page fixes. `scripts/device-regress.sh` now also covers diagonal widget moves and the page-survives check. Batches 3 (feeds, read aloud) and 4 (themes, wallpaper, import) pending. Checks that have not yet passed on the 10a are under "Open device checks" above; each moves here once it passes.

Run the full suite before each release. After any change, run the areas that change touches. Device runs follow the phone-sharing protocol: claim the 10a first and release it when done. Back up config.toml, layout.toml, state.toml, feeds.toml, feed.db and weather.json first, then restore them afterwards. Never change the wallpaper. Use the palette setting or a theme switch to see light and dark. Restore the animator, window and transition scales to 1.0 and the font scale to 1.0. Revoke every permission a test granted. Remove temporary profiles and test APKs. Leave `stayon usb` on. Unless a check says otherwise, run it at font scale 1.0 and 2.0, in light and dark.

#### Wallpaper parallax
- [x] Apply Stone on a 2+ page workspace → the home wallpaper glides across as you swipe pages, both directions, through drag, fling and settle; no jumps at rest — 2026-12-04 desktop: regress-ws-workspaces (offsets stream 0→1→0, eased settle)
- [x] Apply Tang (plate 1440×2160) → it glides too (~536 px of travel on the 10a); one-page workspace → wallpaper centred, still — 2026-12-04 desktop: one-page workspace sends x=0.500 step=0
- [x] Feed page slot → the wallpaper keeps moving into it (Tang has no −1 overlay; the Feed paints a solid background) — 2026-12-04 desktop: offsets keep streaming into the Feed slot; Feed paints solid

#### Setup & safety rules
- [x] Run `scripts/run.sh` from a clean tree → it builds, signs, installs and launches Tang on the 10a in under 1 min with no Gradle (P0) — 2026-12-03: clean tree at 150ccd7, install + launch 6 s after the build
- [x] Run `adb devices` → the 10a shows as `device`, not `unauthorized` (P0) — 2026-12-03 device-regress
- [x] Run `cargo test` for the workspace, then `cargo run -p preview` → tests are green and the preview shows the search and theme working (P2) — 2026-12-04: 839 tests green; preview on a temporary Hyprland output: stone-light theme, home grid + dock, "fir" → Firefox
- [x] Build with `run.sh --release-apk` and the TANG_* keys set, then run `aapt2 dump` on the manifest → no `android:debuggable`; the build refuses to run without keys; dev builds are still debuggable (P3)
- [x] After the whole pass, filter logcat for Tang, AndroidRuntime and panic → no crashes or panics, and the crash-loop guard never trips (3.7, P4) — 2026-12-03 phase8-morning: 0 crash-buffer entries, 0 panics

#### Home/grid/dock/folders
- [x] Settings › Default apps › Home app → Tang is listed and selectable, and pressing Home lands on Tang (P1) — 2026-12-03 device-regress: Tang holds the home role, Home lands on Tang
- [x] Pin apps → each lands in the cell it was dropped on, counted from the top (no fill toward the dock), and the wordmark area stays empty (P4, pixel-parity) — 2026-12-04 desktop: tang-core layout tests
- [x] Upgrade a phone whose layout was saved by the fill-upward build → every icon and widget is drawn exactly where it was before, and a second launch changes nothing (pixel-parity Stage 1) — 2026-12-04 desktop: tang-core migration tests
- [x] Set columns from 4 up to Fit → labels follow the full / ellipsis / none rule (5 full, 9 "Calen…", 12 none); below a 40 dp cell no labels show (P4) — 2026-12-04 desktop: regress-home-settings; unit test labels_full_then_ellipsis_then_none
- [x] At 12 columns, long-press an icon → its popup with a LONG_PRESS haptic; hold then slide → the app lifts and moves (slide preview removed in 1209ab7) (pixel-parity) — 2026-12-04 desktop: regress-home-fit (slide preview removed on purpose in 1209ab7)
- [x] Round-trip columns 4→12→4 and dock 5→3→5 → no confirm sheet and nothing unpinned: icons that no longer fit slide to the page on the right (or a new page inserted right after), and the pinned set (folders included) is unchanged (P4/4.5, pixel-parity Stage 5) — 2026-12-04 desktop: tang-core regrid tests
- [x] Change the dock's icons per row and its rows → icons stay between 24 and 48 dp; lowering moves apps to home or is refused when home is full (P4) — 2026-12-04 desktop: tang-core dock tests
- [x] Toggle "Swipe up opens drawer" → the chevron above the dock shows or hides to match (P4) — 2026-12-04 desktop: regress-home-settings (swipe_drawer = false hides the chevron)
- [x] Type in the command bar → the dock slides away and ranked results grow up from the pill (P4) — 2026-12-04 desktop: regress-home-menus
- [x] Dock [A,B,C,D,E]: drag C to home → the dock reads A B _ D E, and dropping on the gap puts the app back in slot 3 (pixel-parity Stage 4) — 2026-12-04 desktop: tang-core dock-gap test
- [x] Drop a shortcut outside the grid → it springs back and stays pinned (pixel-parity L1) — 2026-12-04 desktop: regress-home-shortcuts
- [x] Move both icons off page 3 onto page 2 → page 3 and its dot go away when the drag ends; the first grid page is never removed even when empty, and a page holding only a widget stays (pixel-parity Stage 7, H8) — 2026-12-04 desktop: tang-core page-prune tests
- [x] Lift a placed widget → the drop bar shows Remove; dropping it there removes it behind the Undo snackbar (pixel-parity H12) — 2026-12-04 desktop: regress-home-widget
- [x] While dragging, use Remove and Uninstall on the drop bar (cancel the dialog) → the targets ring and each action works; there is no App info target (4.6, pixel-parity L7) — 2026-12-04 desktop: regress-home-drag
- [x] Open the widget picker → each widget shows its size in cells ("2 × 2"), not dp (pixel-parity M7) — 2026-12-04 desktop: regress-home-folders2 (Tang widgets; system widgets need the phone)
- [x] Leave dock slots empty → they stay empty (no suggestions; dock behaves like the home grid) — 2026-12-04 desktop: tang-core dock tests
- [x] Restart Tang → layout.toml restores pins, dock, folders and widgets unchanged (P4) — 2026-12-04 desktop: tang-core layout round-trip tests
- [x] Look at folder tiles at large and small icon sizes → 2×2 preview at 40 dp or more, otherwise initial plus count badge (4.5) — 2026-12-04 desktop: regress-home-settings (2×2 at 5 cols; initial + badge at 9/12)
- [x] Rest a dragged app on a folder icon for ~800 ms → the folder opens and the app can be dropped inside (pixel-parity M5) — 2026-12-04 desktop: regress-home-drag
- [x] Search for an app inside a folder → home shows "in <folder>", and the drawer ignores folders (4.5) — 10a 2026-12-04, `scripts/regress/batch-b-popup-folder.sh (row now speaks "in <folder>")
- [x] Cold start → folder member icons are drawn, not blank (4.5) — 10a 2026-12-04, `scripts/regress/batch-b-popup-folder.sh
- [x] A folder no page or dock cell holds → on launch it lands in the first free home cell with its apps (543bf60) — 2026-12-04 desktop: tang-core test
- [x] Hold a dragged icon at the screen edge → the first page turn after ~500 ms, then one every ~750 ms (pixel-parity M4) — 2026-12-07 desktop: regress-edge-repeat holds through three turns (pages 2→3→4, `expect_page_min` floors; new script.rs expectation); fixed the repeat stall — Launcher3's addExtraEmptyScreenOnDrag reads the drag SOURCE page's remaining cells, not the shown one, and the shown page goes empty as soon as the first turn opens it (crates/app/src/ui.rs flip path)

#### Drawer & search
- [x] Type a fuzzy name such as `sgnl` → Signal ranks top, and frequently used apps outrank rare ones (P2) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh (rule since P3: one gap at most, so `sgnl` no longer matches by design; tested as `gthub` → GitHub)
- [x] On the T9 keypad, type `744` → Signal appears (P2) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh (Signal not installed: T9 4484 → GitHub, 46245 → Gmail)
- [x] Try single letters, word starts, initials, keywords, an exact alias and accented terms → word-start matching only, the alias ranks first, accents fold, no flooding, and reason tags are correct (P3) — 2026-12-04 desktop: regress-fields-search, regress-fields-config (alias "cal" → Camera first)
- [x] Type an exact title with any capitalisation, as text and through T9 → the exact match ranks first, also when results are apps only (3.6) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh (GMAIL / 46245 → Gmail first)
- [x] Change one `[search]` weight, alias or hidden entry, then reload → ranking or visibility follows; restore the backup (P3) — 2026-12-04 desktop: regress-fields-config (alias + hidden)
- [x] Type a query, open an app, press Home, and also press Home while on Tang → the query is cleared, the keyboard hidden and Home shown (P3) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh
- [x] Tap the pill, type letters and keypad digits → IME appears, results filter live, the list sits above the IME, and Back dismisses the keyboard (P1) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh
- [x] Type a query, then swipe up on the pill → the drawer opens, the pill moves to the top with "Filter apps…", and the query is kept after closing (3.7) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh after a8442fb (the swipe stalled a hair open and blanked results)
- [x] In the drawer, filter by name, by T9 and with no match → "Filtering N apps"; Enter opens the first match; no match shows "No apps match" with "Search the web" (P4) — 10a 2026-12-04, `scripts/regress/batch-a-search.sh (no-match copy is now "Nothang matches. Not a damn app."; Search the web got its a11y label, f8520f7)
- [x] Swipe down starting on the rail → the drawer closes, the rail blocks icon taps, and no icon column runs under it (3.7) — 2026-12-04 desktop: regress-fields-rail (fixed 8c3cae5)
- [x] Fling the feed, then press Home → Home shows with the drawer closed; a plain swipe up still opens the drawer (1b92ca1) — 10a 2026-12-04: fling + HOME → home, drawer closed; swipe up opens it

#### Long-press menu & shortcuts
- [x] Switch between the Actions and Permissions tabs → the card grows from the notch, the two lists never draw at once, the height is stable, and no render panic (3.7) — 10a 2026-12-04, `scripts/regress/batch-b-popup-folder.sh

#### Settings search & GrapheneOS
- [x] Search and tap all 100 `settings_catalog.toml` entries → each opens its page or a known parent, with 0 ActivityNotFound or SecurityException (3.6) — 10a 2026-12-04 scripts/regress/settings-catalog.py: 100/100 open, 2 via fallback, 0 ActivityNotFound/SecurityException
- [x] Open System update, App Store, Auditor, GrapheneOS info and Memory tagging → each opens directly; System update falls back to About (3.6) — 10a 2026-12-04 settings-catalog.py (all entries fired)
- [x] Open Exploit protection, Auto reboot, USB-C, auto-off and Duress → Safety Center; PIN scrambling → Security; LTE-only → Mobile network; Scopes → app list (3.6) — 10a 2026-12-04 settings-catalog.py (all entries fired)
- [x] Search bluetooth, permission manager, certificates, face and system update → each goes to its fallback with no error toast or crash (3.6) — 10a 2026-12-04 settings-catalog.py (fallbacks resolve, no errors)

#### Theme/palette/P3
- [x] Set palette_mode to dark, light and wallpaper → forced dark/light, wallpaper follows its hints, AA holds; restore (3.5) — 2026-12-04 desktop: tang-palette tests (dark_light_structure, auto_vibrance_mapping)
- [x] Look at home, drawer and pill → roles take separate hues from the wallpaper, grey seeds stay neutral, light surfaces stay at L ≤ 0.95 (3.5) — 2026-12-04 desktop: tang-palette tests (roles_take_hues…, gray_accent_stays_gray, neutrals_follow_wallpaper_hue)
- [x] Set vibrance to auto, 0 and 1 → auto is muted on a grey wallpaper, 1 is full punch, 0 near neutral, text stays AA; restore (3.5) — 2026-12-04 desktop: tang-palette tests (auto/fixed vibrance, auto_grey_dominant_caps_vibrance)
- [x] With display_gamut = auto, run `dumpsys SurfaceFlinger` → DISPLAY_P3, no sRGB fallback, colours look the same; repeat after each OS update (3.5) — 10a 2026-12-04: window dataspace = DISPLAY_P3 (0x88a0000) logged on every surface attach
- [x] Search for a partial match in light and dark → highlighted letters ≥ 4.5:1 on the surface (3.7) — 2026-12-04 desktop: tang-palette test highlight_on_results_card_reaches_aa_with_margin
- [x] Use a stock Omarchy bundle with no backgrounds/ → a generated ridge wallpaper with the highlight sun appears, and every bundle in the picker has a thumbnail (P5) — 2026-12-04 desktop: regress-ws-import (thumbnail fixed 8e7cbfb)
- [x] Run with theme = wallpaper (the default) → colours come from the current wallpaper; palette generated in under 1 ms with no panic (3.5) — 2026-12-07 desktop: measured via `cargo run --release -p tang-palette --example bench` (new): sustained p99 252 µs, worst 424 µs over 11 seeds × both modes, 48-generation hue-wheel sweep no panic — under 1 ms on host, which is the floor (phone cores ~2–4× slower still fit once-per-wallpaper-change, off the frame path); palette tests pass

#### Workspaces & pages
- [x] Create a new workspace → starts as Feed | Grid on the grid page, unavailable pages are skipped, and HOME goes to the default workspace (P5) — 2026-12-04 desktop: regress-ws-workspaces
- [x] Hold a dragged app over another workspace's chip for about 400 ms → switches, and the app is moved, not duplicated (P5) — 2026-12-04 desktop: regress-ws-chips (moved, not duplicated)
- [x] Open the theme picker → cards in order, current one outlined, a tap applies instantly (P5) — 2026-12-04 desktop: regress-ws-picker-pages
- [x] Open the theme picker → Wallpaper (auto), Stone, Wood, Steel, Craft, Tang, then imported themes (curated themes, 2026-12-03) — 2026-12-04 desktop: regress-ws-picker-pages
- [x] Use a curated theme with `>theme next` → its four backgrounds cycle and light/dark never flips; Settings → Look & theme → Dark mode on Stone 1 → dark palette over the light wallpaper, kept across relaunch (curated themes) — 2026-12-04 desktop: regress-ws-next-searchfirst + regress-ws-relaunch-look (save on exit 9471978)
- [x] Import an Omarchy theme folder with no backgrounds → generated ridge wallpaper and thumbnail (P5) — 2026-12-04 desktop: regress-ws-import
- [x] Set per-workspace bundles → each workspace renders its own, and chrome uses the current icon style (P5) — 2026-12-04 desktop: regress-ws-perws-theme (fixed 3990eaa)
- [x] Turn Search-first on → keyboard and FREQUENT row on HOME, Back hides it; turn it off afterwards (P5) — 2026-12-04 desktop: regress-ws-next-searchfirst
- [x] Launch with an old config and a schema-1 layout → migrates to schema 2 with no data loss; restore current files (P5) — 2026-12-04 desktop: tang-core migration tests
- [x] Type `>` (ABC) or `#` (T9), run theme/settings/ws/dock/cols commands, and try `>zzz` → the palette acts on each, "No command" plus search for unknowns, the drawer never runs commands; restore values (P5) — 2026-12-04 desktop: ws, theme, cols, >zzz pass; 2026-12-07 desktop headless closes it: `scripts/desktop/regress-fields-palette.toml` — `>dock 3` runs and persists (`icons_per_row = 3`), `>settings dock` deep-links into the Tang Dock section, the drawer's filter never shows commands, T9 `#1` → "No command", `#3625 4` matches dock by digits and runs it, `#3625 5` restores the default
- [x] In edit mode, add, remove, set home and reorder pages, then relaunch → all of it persists (P5) — 2026-12-07 desktop: regress-ws-page-edit.toml (+ -relaunch.toml) covers the full loop from a fresh data dir: add a Feed page, ⋮ → Set as home page (layout.toml home_page = 1), drag-reorder it into slot 1 (⌂ follows its page → home_page = 0), remove the grid page via its ⋮ → Remove + "Ditch this page?" confirm; relaunch opens on the surviving Feed page ("Page 1 of 1, Feed") — home, order and removal all persisted

#### Feed
- [x] Import an OPML with 100+ feeds and refresh → HTTP-only feeds refused with a reason, error cards, no crash (P7) — 10a 2026-12-06: 111-feed OPML in 8 ms (`feed-report.sh` OPML PASS); 106-feed OPML with 3 http:// + 3 broken → "Imported 103 feeds · 3 HTTP-only refused", error cards for HTTP 404, DNS failure and "no root element", refresh 103 feeds / 3 failed, no crash
- [x] Look at the cards → photo cards for items with thumbnails (size is a setting), compact cards otherwise, unread dot vs dim read titles, colours follow the theme (P7) — 2026-12-04 desktop: regress-feed-tags/main
- [x] Pull to refresh, scroll and long-press an item → age shown, items marked read, popup menu (P7) — 2026-12-04 desktop: regress-feed-main
- [x] Open the tag sheet → sections, read progress, ±3 stepper (P7) — 2026-12-04 desktop: regress-feed-tags
- [x] Fill the thumbnail cache past its cap (default 50 MB) → oldest thumbnails are evicted (LRU) and the cache stays at or under the cap; thumbnails are fetched only on unmetered or while the Feed page is open (P7) — 2026-12-04 desktop: unit tests thumb_cache_caps, metered_gate
- [x] Add a feed URL with a non-ASCII character where `https://` ends (e.g. `httpé://…`) → refused with a reason, no crash (0721c2d) — 2026-12-04 desktop: regress-feed-sheets
- [x] Open a Quanta article → no Home / Share / Copied! / Comments / Read Later lines and no repeated title above the body; a quote or a heading that only starts with "Comments" stays (1f2e689) — 2026-12-04 desktop: unit tests share_bar_and_repeated_title_are_dropped, a_title_repeated_after_the_body_starts_stays

#### Smart feed (scripts, smart topics)
- [x] New script from the template → Test on top article shows score · ms · ops; Use script reorders the feed; an infinite loop / error → the For you fallback card with "Fix that thang" (P7.5) — 2026-12-04 desktop: regress-feed-sheets (score · ms · ops; Use script)

#### Font scale & accessibility
- [x] Look at home, drawer and folder labels at 1.0, 1.3 and 2.0 → full name, then ellipsis, then none, never clipped (3.7) — 2026-12-04 desktop: regress-fields-scale (drawer at 1.0/1.3/2.0)

#### Robustness (surface race, crash guard, profiles)
- [x] Kill Tang with `am kill` or force-stop, then press Home → relaunches with config, layout and usage intact (P1) — 10a 2026-12-04 batch C: am kill / force-stop + HOME → home labels identical, no crash
- [x] With Don't keep activities on, recreate 10 times plus a reinstall over a running Tang → 10/10 redraws, no main-thread panic; turn the option off (P1/P3) — 10a 2026-12-04: 10/10 redraws + reinstall -r over running Tang, 0 panics, setting restored to 0

#### Text fields (docs/design/text-fields.md §9.2)
- [x] Double-tap a word → it is selected — 2026-12-04 desktop: regress-fields-text
- [x] Emoji family plus a flag → Backspace removes whole clusters; the caret never lands inside one — 2026-12-04 desktop: regress-fields-text; unit tests grapheme_emoji_zwj, flag_regional_indicators
- [x] Tap a word, then double-tap it at once so the second tap lands on the caret handle → the word is selected and the selection menu opens (Cut / Copy / Paste / Select all: buttons are literal) (29bfd88, 2026-11-30) — 10a 2026-12-07: device-regress check, 3/3; the menu's buttons now carry TalkBack labels
- [x] Rename a workspace in the Rename workspace sheet (2304257): type a new name, then tap the scrim or press Back → the sheet animates out, the keyboard closes, the old name stays; open it again, type a name and tap Rename or the ✓ key → the new name sticks. No crash either way (`RefCell already borrowed`, 18df6f4) — 10a 2026-12-07: device-regress 10/10 (name read back from layout.toml)

**7. Release**
- [ ] Tang 2.0: version code and name, changelog, store listing and screenshots, built with `scripts/release.sh` and published like 1.0.1 (user, 2026-12-07).

**Exit:** Tang 2.0 is released. The workspace builds with no warnings under deny-level all, pedantic and nursery lints. Front-end components and back-end layers are shared, not copied. Every Tokio, Rayon, SIMD or assembly change has a benchmark showing it helped.
