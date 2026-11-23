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
- [ ] Remove `android:debuggable` for release builds

**Exit:** daily-drivable as a plain search launcher: type → launch any app. ✅ (11/11 acceptance checks on Pixel 10a)

## Phase 3.5 — Wallpaper theme (OKLCH)
- [x] OKLCH color model everywhere (`oklch()` or hex in theme files), CSS Color 4 gamut mapping, `max_chroma` for vibrance, `Gamut::DisplayP3` seam
- [x] `tang-palette`: Monet tonal palettes → all 26 Omarchy fields, WCAG 2.1 AA enforced by adjusting L only
- [x] `tang-palette` CLI: image or `#seed` → colors.toml (desktop wallpaper → shared theme)
- [x] Read `system_accent1..3` / `system_neutral1..2` via the bridge; regenerate theme "wallpaper" on `WallpaperManager` color change / dark-mode toggle
- [x] Theme setting `theme = "wallpaper"` (default for new installs), `palette_mode = system|dark|light`
- [ ] Vibrance: named colors ignore the seed (neon on any wallpaper) and the accent is Monet-capped (pastel) — add `vibrance = "auto"|0..1`, seed-chroma-driven
- [ ] Display-P3 output: wide-color window mode + P3 wgpu surface, so OKLCH chroma beyond sRGB actually shows

## Phase 4 — Pixel shell
**Goal:** the familiar home screen.
- [ ] Home page with search bar + dock (configurable 4–5 apps)
- [ ] Swipe-up drawer with spring physics, alphabetical grid, inline search
- [ ] Long-press menu: app shortcuts (`LauncherApps.getShortcuts`), info, uninstall
- [ ] Drag apps to dock / home
- [ ] Haptics

**Exit:** use it as the only launcher for a week without reverting.

## Phase 5 — Omarchy layer
**Goal:** what makes it this launcher and not a Pixel clone.
- [ ] Workspaces: horizontal swipe between named app sets; edit mode
- [ ] Theme picker; ship several Omarchy-like themes; optional import of desktop theme files
- [ ] Search-first mode: keyboard up on home (toggle)
- [ ] Command palette in search: `>theme`, `>settings wifi`, `>ws 2`
- [ ] Minimal/tiling visual style; no chrome beyond what's needed

**Exit:** switching theme recolors everything live; workspaces persist across reboots.

## Phase 6 — At a Glance + icon theming
- [ ] Glance is a launcher-native component (not an Android AppWidget): removable via long-press → Remove, re-add from home edit menu, `glance = false` in config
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
- [ ] Accessibility (TalkBack labels, font scale)
- [ ] Config export/import
- [ ] Startup < 300 ms cold; memory budget measured
- [ ] Release signing, F-Droid / Accrescent-ready build, README

**Exit:** v1.0 tag.

## Later
- Widgets (`AppWidgetHost` via native views over the Rust surface)
- Notification dots
- Custom GrapheneOS build making this the system launcher (gestures/Recents)
