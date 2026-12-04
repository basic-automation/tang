# Desktop runner

`scripts/desktop.sh` runs the **real** Tang UI in a phone-sized Linux window: the
same `crates/app/src` sources as the APK (LauncherView, pager, feed, reader,
sheets, text fields), over host shims instead of Android. Use it for most UI and
behaviour work, and take a change to the phone only after it looks right here.

![home, search, drawer](desktop-smoke.png)

## Quick start

```bash
scripts/desktop.sh                       # build (incremental) + open the window
```

```bash
scripts/desktop.sh --watch               # rebuild + relaunch on every save under crates/
```

```bash
scripts/desktop.sh --headless --script scripts/desktop/smoke.toml   # agents: scripted, screenshots
```

```bash
scripts/desktop.sh --from-backup tang-backups/<dir>/files.tar       # your phone's files/ copy
```

| Option | |
|---|---|
| `--watch` | rebuild and relaunch when any `.rs` / `.toml` under `crates/` (or the vendored gpui patches) changes |
| `--headless` | runs inside a private, invisible compositor (`cage` on the headless wlroots backend, resized to 1080×2424 with `wlr-randr`), so scripted runs never open windows, add monitors or move focus on your desktop. Needs `sudo pacman -S cage wlr-randr`. (Hyprland virtual outputs were dropped: adding one reshuffled workspaces and focus on the real monitors.) |
| `--script F.toml` | run scripted steps (below) and exit with 0 / 1 |
| `--shots DIR` | where screenshots go (default `target/desktop-shots`) |
| `--data DIR` | dev data dir (default `~/.local/share/tang-desktop`) |
| `--from-backup P` | unpack a phone `files/` copy (`files.tar` from `tang-backups/`, or a dir) into a scratch data dir outside the repo |
| `--night` / `--day` | system dark mode (default dark) |
| `--build-only` | compile only |

Env: `TANG_ANIMATOR_SCALE` (0 = animations off), `TANG_FONT_SCALE`, `RUST_LOG=debug`.
Builds use `RUSTC_WRAPPER=` and `CARGO_BUILD_JOBS=6`, and go to
`~/Projects/tang-target/desktop` (SSD) when that dir exists. The `desktop` cargo
profile leaves our crates unoptimised (fast rebuilds) and optimises dependencies.

### Interactive controls

The window is 1080×2424 at the 10a's density (2.625), i.e. 411×923 dp,
floated at that size on Hyprland.

- **Left mouse = one finger.** Press, drag and release go through GPUI's own gesture recogniser, the one the phone uses, so tap, long-press (400 ms), pan and fling all behave as on the device.
- **Keyboard = the soft keyboard**, while a field has it up. Showing it reports a 300 dp IME inset, as Gboard does. Editing keys work as on a hardware keyboard (see Text fields below).
- **Esc** = Back (hides the IME first), **Ctrl+H** / **Home** = Home.
- **Ctrl+V** pastes into the focused field. **F12** saves a screenshot.

## Scripted runs (agents)

A script is a list of TOML steps. Each step runs: action, then `wait`, then
`shot`, then its checks. The run exits 1 if any check fails or a screenshot
isn't written.

**Targets** are either `[x, y]` in **dp from the window's top-left** (physical
px from an `adb` screenshot ÷ 2.625), or an element's **accessibility label**:
a case-insensitive substring, topmost match. A label follows its element, so
`tap = "Command bar, Do that thang"` still hits the pill after it rides up on the IME.
`"label@0.2"` is 20 % in from the element's left edge (for picking a spot in
the text). A text field is labelled by its placeholder while empty, then by
its text. Use `dump = true` to print every node and its rect when writing a
script.

```toml
[[step]]
tap = "Command bar, Do that thang"             # or [205, 880]; long_press = …; double_tap = …
[[step]]
type = "tang gang"               # into the focused field, through the IME mirror
[[step]]
long_press = "tang gang@0.06"    # ms = hold (default 700)
[[step]]
drag = [348, 626, 120, 420]      # finger path; ms = 300 default (80 = fling)
hold = 700                       # still first: a long-press drag (icons, widgets)
ms = 600
[[step]]
key = "select_all"               # back | home | enter | backspace | delete | left | right |
                                 # shift_left | shift_right | home_caret | end |
                                 # select_all | copy | cut | paste | hide_ime | back_system
[[step]]
wait = 800                       # settle before the shot (default 400 ms)
shot = "search"                  # → <shots>/NN-search.png
expect_text = "tang gang tang gang"           # a node's label contains it
expect_no_text = "Page 3 of"                  # … or must not
expect_log = "launch app.vanadium.browser"    # Tang asked "Android" for this
expect_file = ["layout.toml", "row = 12\ncol = 3"]   # files/<path> contains it
dump = true
```

- `expect_log` matches the host log. That log records everything Tang asks "Android" to do: `launch pkg/cls`, `toast …`, `open url …`, `setting …`, `widget add …`, `set system wallpaper …`.
- `key = "back"` behaves like the phone's Back: with a field's IME up the IME takes it (DONE/BACK), otherwise Tang gets Back. `back_system` always sends Back to Tang.
- Screenshots are a GPU readback of the presented frame. That's a patch in `vendor/gpui-pre-wgpu`, so it needs no compositor access, and with `--headless` it also works while the screen is off.
- `scripts/desktop/sheet.py SHOTS_DIR [out.png]` makes a labelled contact sheet.
- The a11y tree is captured only for `--script` runs (`TANG_A11Y=1`). Surfaces that add no nodes can't be targeted by label: today that's the Aa sheet, the read-aloud player and the Widget Gang picker. Use coordinates there.

Ready-made scripts in `scripts/desktop/`:

| Script | Data | Checks |
|---|---|---|
| `smoke.toml` | fresh | home, search "vana", Enter launches, drawer |
| `text-fields.toml` | fresh | placeholder, typing, long-press / double-tap select, select all + copy + paste, backspace at caret |
| `feed-reader.toml` | backup | feed, HN photo cards, reader, Aa sheet, OpenDyslexic, read-aloud player |
| `widgets.toml` | backup | place a Tang widget from Widget Gang, edit right after placing, edit bar on screen |
| `folder-page.toml` | backup | a folder survives adding + removing a page |
| `dense-drag.toml` | backup | long-press-drag an app in the 12-column grid, persisted |
| `feed-fling-home.toml` | backup | a feed fling's momentum doesn't open the drawer after HOME; a quick fling on home still does |

`scripts/desktop/fuzz.py --seeds 1-50` runs randomised step scripts (taps on random on-screen elements via `"?any:N"`, swipes, edge pulls, long-presses, typing, keys), each on a fresh copy of the backup, and flags panics, a stuck surface after Back ×4 + Home, and a broken `layout.toml`. `--every` screenshots every step to replay a failing seed.

"backup" means `--from-backup tang-backups/2026-11-29-merge/final-pre.tar`.
Use a throwaway `TANG_DATA_DIR` per run if a script edits the layout.

Agent loop: edit → `scripts/desktop.sh --headless --script …` → read the PNGs
and the exit code → repeat. Go to the phone only for what the limits below list.

### Text fields (IME)

Morning's editor (`crates/app/src/text_input.rs`) talks to a Java mirror
through `ime::sync` / `ime::drain`. On the desktop, `ime::host` (in
`android-bridge/src/ime.rs`) is that mirror:

- it applies Rust's syncs and acks each one (kind 9);
- typed text replaces the selection (kind 1);
- Backspace / Delete delete (kind 2); arrows, Home and End move the caret, Shift extends (kind 5);
- Enter submits (kind 7); Esc / Back is DONE/BACK (kind 4);
- Ctrl+A/C/X/V are the context-menu items (kind 8).

Older fields still on `set_text_input_callback` get plain text through the shim.

## Measured loop (2026-11-30, this box under load)

| | edit → visible |
|---|---|
| Desktop, edit `crates/app/src/ui.rs` → rebuilt → first screenshot | **≈ 9 s** (rebuild ≈ 6 s) |
| Desktop, edit `crates/ui/src/pill.rs` → screenshot | ≈ 8 s |
| Desktop, cold first build | ≈ 15–30 min (dependencies, once per target dir) |
| Phone: release APK build + package + install + adb drive (`scripts/run.sh`) | minutes when the box is idle; hours while several agents build and the shared phone is queued |

## Data

The data dir mirrors the app's private dirs:

- `files/`: config.toml, layout.toml, state.toml, `feed/feed.db`, themes and so on.
- `cache/`: the app's cache dir.
- `wallpaper.png`: the fake **system wallpaper**. It's drawn behind Tang's transparent window, and the wallpaper theme is generated from it with the same Monet path (`tang_palette::desktop`). A default gradient is written on first run. When Tang sets the system wallpaper (themes / bundles), this file is replaced and redrawn.
- `apps.txt` (optional): one app per line, `label<TAB>package[<TAB>class[<TAB>flags]]`. Without it there's a ~30-app GrapheneOS-ish fixture with a work profile. Apps pinned in a loaded `layout.toml` / `state.toml` are added automatically.
- `icons/<package>.png` (optional): real icons. Otherwise each app gets a hashed coloured squircle.
- `widgets.txt` (optional): provider rows for the widget picker (WidgetHost.providers format).
- `lowdown.txt` (optional): extra Lowdown fact lines (battery, weather, …).

**Personal data:** `--from-backup` unpacks into `~/.local/share/tang-desktop-backup`, never the repo. Screenshots of it contain your feeds and apps, so keep them in `--shots` under `target/` or `/tmp` and never commit them.

## How it works

- `crates/desktop` compiles `crates/app/src/{ui,persist,popup,a11y}.rs` via `#[path]`. It adds the root view (wallpaper behind the transparent LauncherView), keyboard → IME, and the script runner. `crates/app` itself stays `#![cfg(target_os = "android")]`; the only change there is a `#[cfg(not(android))] root_view()` in `ui.rs`.
- `crates/android-bridge/src/host/*` are the desktop versions of the JNI modules, with the same API: `actions`, `apps`, `theme`, `widgets`, `recordings`, `a11y`. `calendar`, `lowdown` and `feed` gained `#[cfg(not(android))]` blocks; `events` and `icons` are shared. `src/host.rs` holds the data dir, the host log and the density.
- `crates/desktop/shim` stands in for `gpui_mobile`: IME callback, keyboard show/hide (with the IME inset), insets, scale, and the ViewConfiguration statics. `crates/desktop` depends on it **as** `gpui_mobile`, so the app sources compile unchanged.
- `vendor/gpui-pre-linux` (`src/linux/touch_emu.rs`): `GPUI_MOUSE_AS_TOUCH=1` turns the left button into `PlatformInput::Touch`. The phone never links this crate.
- `vendor/gpui-pre-wgpu` (`src/frame_capture.rs`): `GPUI_FRAME_CAPTURE=1` frame readback. It's compiled out on Android and iOS.

## What still needs the phone

- **Real app widgets.** There's no AppWidgetHost: placed widgets show Tang's frame, and previews are empty.
- **JobScheduler / background jobs** (feed refresh job, smart pass job, calendar job). The jobs are no-ops here; feed refresh runs on demand.
- **Real icons, the icon shape / monochrome pipeline, shortcuts** (a few fake shortcuts only), notification dots, Private Space and work-profile pause, pinning from other apps, call recordings, device calendars, TTS / read-aloud audio.
- **GrapheneOS specifics:** Vanadium intents, permissions UI, Settings deep links. These are only logged here.
- **120 Hz timing and frame drops.** There's no Choreographer: the UI uses a monotonic clock, and the desktop compositor sets the rate. `scripts/frame-check.sh` and the Perfetto traces stay phone-only, and so does `docs/perf.md`.
- **Real IME behaviour** (Gboard insets and animation, T9 keyboard, autocorrect) and system gesture navigation and its insets.
- **Display P3 / wide colour.** The desktop is sRGB.
- **Touch latency and feel.** A mouse isn't a finger; check feel on the device.

## Known desktop quirks

- A tap during a fling only stops the fling, as on the phone. In scripts, `wait` ≥ 2.5 s after a horizontal page swipe before tapping.
- On Hyprland ≥ 0.55 (Lua config) the runner floats and sizes its own window with `hl.dsp.window.*` dispatchers, falling back to the classic syntax. Other compositors may tile the window: resize it to 411×923.
- `grim` screencopy can hang on a permission prompt. The runner doesn't use it.
