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
- [ ] Workspace layout: `core/`, `theme/`, `android/`, `ui/`, `app/`
- [ ] App model + fuzzy search (ranked by match + launch frequency)
- [ ] Config + persistence (TOML on device)
- [ ] Theme engine: Omarchy-style palette/fonts; live reload
- [ ] Unit tests run on desktop with `cargo test`

**Exit:** `cargo test` green; a desktop GPUI preview shows search over a fake app list.

## Phase 3 — Android bridge
**Goal:** real data in and real actions out.
- [ ] JNI: enumerate apps via `LauncherApps`, listen for install/remove/update
- [ ] Load icons (adaptive → bitmap → GPU texture), cached
- [ ] Launch apps, open app info, uninstall request
- [ ] Wallpaper drawn behind; system bars transparent
- [ ] Back/home intents behave like a launcher (home press resets state)

**Exit:** daily-drivable as a plain search launcher: type → launch any app.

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
- [ ] Glance row: date, next calendar event (CalendarProvider), battery, alarm
- [ ] Optional weather (open API, opt-in, no tracking) — GrapheneOS-friendly
- [ ] Themed monochrome icons from adaptive icon layers, tinted by theme
- [ ] Icon pack support (optional)

**Exit:** glance updates without the launcher waking the device unnecessarily (check battery stats).

## Phase 7 — Polish & release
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
