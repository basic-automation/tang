# Motion framework — phone test runbook

Runbook for the first on-device run of `motion-framework`. Host work is done
(see "Host results"). The phone steps below go in order and assume one 10a on
adb, unlocked, with Tang as the default home.

## 0. Before touching the phone: decide the build

The Phase 8 soak rule says that while the soak runs, **only builds based on
main** may be installed. `motion-framework` is not main. Pick one before
installing (this is the user's call, not a session's):

- **A. Pause the soak gate for tonight.** Install `motion-framework` as it is,
  then reinstall the main / `p5-ui-wip` build afterwards (step 7). The soak's
  day count may need resetting.
- **B. Merge first.** Merge `motion-framework` into `p5-ui-wip` (or main), then
  install that superset. This needs a review of the merge, which has not
  happened yet.

## 1. Claim the phone and back up

```bash
# message the other Tang sessions: "phone: taking"
B=~/tang-backup-$(date +%F-%H%M); mkdir -p $B
for f in layout config state guard soak; do adb shell run-as dev.physics515.launcher cat files/$f.toml > $B/$f.toml; done
adb shell run-as dev.physics515.launcher cat files/lowdown-log.csv > $B/lowdown-log.csv
adb shell settings get global animator_duration_scale   # note it; expect 1.0
```

Never run `pm clear` and never uninstall. The user's layout lives in the app's files directory.

## 2. Host checks (≈2 min)

```bash
cargo test --workspace
cargo run --release -p tang-motion --example bench      # must print "bench: PASS"
ANDROID_HOME=$HOME/Android/Sdk ANDROID_NDK_HOME=$HOME/Android/Sdk/ndk/30.0.16248370 \
  cargo ndk -t arm64-v8a -P 31 check -p launcher --tests
```

## 3. Install and smoke-check

```bash
scripts/run.sh            # release profile, installs (use the build chosen in step 0)
adb logcat -d | grep "crash-loop guard fallback" && echo "STOP: guard tripped"
```

Look for these by eye. Each is a regression the framework could cause:
- The home pages, drawer and folders still animate. Nothing pops.
- No pinned refresh rate: `adb shell dumpsys display | grep -i "mActiveRenderFrameRate\|mRefreshRate"`
  should read 120 while you swipe and drop when idle. Tang no longer requests a rate.
- Idle costs nothing: leave Tang on home for 10 s. Then
  `adb shell dumpsys SurfaceFlinger --latency "<layer>" | wc -l` should not grow.
  `frame-check.sh` prints the layer name.

## 4. Find the coordinates the suite needs

```bash
adb exec-out screencap -p > /tmp/home.png    # read off a folder's centre
export FOLDER_X=… FOLDER_Y=…                  # folder scenario is skipped without these
# SHEET_X/SHEET_Y default to 80%,60% of the screen; that must be EMPTY home space
```

## 5. Run the suite (≈4 min with REPS=6)

```bash
REPS=6 scripts/frame-check.sh suite
```

It runs these scenarios: pages, drawer, folder, welcome (Settings, then Home), search
(drawer, then type "tang"), feed (−1 page and scrolling), and sheet (long-press on empty
home). It prints one row per scenario (src, frames, janky%, p50/p95/p99 ms, missed vsyncs,
Hz, app drop/frames) and writes the raw dumps and `results.tsv` to `$OUT`, which defaults
to `/tmp/frame-check-<time>`.

**Pass line:** in every scenario janky% is under 1 and p99 is at most 1.5 refresh
periods (12.5 ms at 120 Hz). The script prints `RESULT: PASS` or `FAIL — <names>`.

To get comparable numbers, run it twice and compare (warm caches). Then rerun it under
reduce motion. Everything should still animate, only faster or fade-only, and nothing
should cut:

```bash
adb shell settings put global animator_duration_scale 0.5 && REPS=4 scripts/frame-check.sh suite
adb shell settings put global animator_duration_scale 1.0      # RESTORE with put, never delete
```

Optional, if the debug app numbers are wanted (the app column with `tag=motion` burst
lines and p95/p99 from the vsync stamps): `scripts/run.sh --debug` and rerun. Debug
frame times are not representative. Use them only for the dropped counts.

## 6. If something fails

- The fallback source is `sf` (SurfaceFlinger). If it shows Hz=60, the panel is
  not at 120 Hz. Check the display mode and power saver before blaming code.
- For a trace, use `scripts/perfetto` (configs in that folder). With motion-stats
  or debug builds, the framework's ATrace section is `tang:anim_tick`
  and its counter is `tang:active_anims`.
- Record the table and `$OUT` in the shared notes before changing anything.

## 7. Restore and release

```bash
adb shell settings put global animator_duration_scale 1.0
adb shell settings put global window_animation_scale 1.0
adb shell settings put global transition_animation_scale 1.0
# if option A: reinstall the main / p5-ui-wip build now
# if a test changed the layout: adb push $B/layout.toml … (via run-as cp)
adb logcat -d | grep "crash-loop guard fallback" || true
# message the other sessions: "phone: released"
```

Leave `stayon usb` on.

## Host results (2026-11-25, `cargo run --release -p tang-motion --example bench`)

2000 frames at 120 Hz per scenario. The pass line is p99 < 2% of the 8.33 ms budget
with 0 heap allocations inside the frame loop.

| scenario | mean | p99 | p99 / budget | allocs |
|---|---|---|---|---|
| 500 springs f32 (11 tokens, retarget /30f) | 2.4 µs | 3.1 µs | 0.04% | 0 |
| 500 springs Rect (4 lanes) | 1.6 µs | 2.1 µs | 0.03% | 0 |
| PresenceList 200 rows, sync + look | 12 µs | 19 µs | 0.22% | 0 |
| 500 Presence enter/exit + look | 2.9 µs | 4.6 µs | 0.06% | 0 |
| 500 settled springs (idle) | 0.26 µs | 0.27 µs | 0.00% | 0 |

The bench found one problem, now fixed: the propagator cache had 8 entries but there are 11
tokens, so a mix of all tokens recomputed exp/sin every frame (15.4 µs). Raising the cache
to 16 brought it to 2.4 µs. `AnimatedList::look` is a linear scan per key, so a list is
O(n²) per frame. That is fine at 200 rows (19 µs). Index it if a list ever exceeds ~1000.
Phone cores are roughly 2–4× slower than the host, so the expected on-device cost is under 1%
of a frame.
