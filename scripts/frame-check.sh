#!/usr/bin/env bash
# Frame check: run a scripted gesture on the phone and print Tang's janky-frame %.
#
#   scripts/frame-check.sh [pages|drawer]          swipe home pages / open+close the drawer
#   scripts/frame-check.sh tap X Y                 tap a spot (e.g. a folder), then Back
#   scripts/frame-check.sh swipe X1 Y1 X2 Y2 [MS]  any custom swipe
#   REPS=10 scripts/frame-check.sh ...             repeat count (default 6)
#
# Steps: reset `dumpsys gfxinfo` for the package, run the gesture, then read
# `dumpsys gfxinfo dev.physics515.launcher framestats` and print total frames,
# janky frames and janky %. Those HWUI frames are only the Java views (native
# widgets, sheets); Tang draws through wgpu/Vulkan, so the script always reads
# SurfaceFlinger's present timestamps for Tang's SurfaceView BLAST layer
# frame counts as janky when its present gap exceeds 1.5 refresh periods. It also
# prints the app's own per-burst lines (debug builds: `tag=motion frames= dropped=
# p95= p99=`) from logcat.
#
# Needs one device on adb (set ANDROID_SERIAL to pick one). Unlock the phone and
# leave Tang on its home screen first. The phone is shared: claim it before use.
set -euo pipefail
pkg=dev.physics515.launcher
gesture=${1:-pages}
reps=${REPS:-6}

size=$(adb shell wm size | awk -F': ' '/Physical/{print $2}' | tr -d '\r')
w=${size%x*}; h=${size#*x}
cx=$((w / 2)); cy=$((h / 2))

run_gesture() {
  case "$gesture" in
    pages)
      adb shell input swipe $((w * 8 / 10)) "$cy" $((w * 2 / 10)) "$cy" 180
      sleep 0.6
      adb shell input swipe $((w * 2 / 10)) "$cy" $((w * 8 / 10)) "$cy" 180
      sleep 0.6 ;;
    drawer)
      adb shell input swipe "$cx" $((h * 85 / 100)) "$cx" $((h * 30 / 100)) 200
      sleep 0.8
      adb shell input keyevent KEYCODE_BACK
      sleep 0.8 ;;
    tap)
      adb shell input tap "${X:?}" "${Y:?}"
      sleep 0.8
      adb shell input keyevent KEYCODE_BACK
      sleep 0.8 ;;
    swipe)
      adb shell input swipe "${X1:?}" "${Y1:?}" "${X2:?}" "${Y2:?}" "${MS:-200}"
      sleep 0.8 ;;
    *) echo "unknown gesture: $gesture" >&2; exit 2 ;;
  esac
}
# Positional coordinates for tap / swipe.
if [ "$gesture" = tap ]; then X=${2:?x}; Y=${3:?y}; fi
if [ "$gesture" = swipe ]; then X1=${2:?}; Y1=${3:?}; X2=${4:?}; Y2=${5:?}; MS=${6:-200}; fi

adb logcat -c
adb shell dumpsys gfxinfo "$pkg" reset >/dev/null
# Tang presents into its SurfaceView's BLAST layer. Newer builds list layers as
# `RequestedLayerState{<name> parentId=... z=...}`: unwrap to the bare name.
layer=$(adb shell dumpsys SurfaceFlinger --list | tr -d '\r' \
  | sed -E 's/^RequestedLayerState\{//; s/ (parentId|relativeParentId|z)=.*$//; s/\}$//' \
  | grep -F "SurfaceView[$pkg/" | grep -F '(BLAST)' | tail -n 1 || true)
[ -n "$layer" ] && adb shell dumpsys SurfaceFlinger --latency-clear "\"$layer\"" >/dev/null 2>&1 || true

for _ in $(seq "$reps"); do run_gesture; done
sleep 0.5

gfx=$(adb shell dumpsys gfxinfo "$pkg" framestats | tr -d '\r')
total=$(awk -F': ' '/^Total frames rendered/{print $2; exit}' <<<"$gfx")
janky=$(awk '/^Janky frames:/{print $3; exit}' <<<"$gfx")
echo "gesture: $gesture x$reps"
if [ -n "${total:-}" ] && [ "${total:-0}" -gt 0 ]; then
  pct=$(awk -v j="${janky:-0}" -v t="$total" 'BEGIN{printf "%.1f", 100*j/t}')
  echo "gfxinfo: frames=$total janky=${janky:-0} janky%=$pct"
  grep -m4 -E '^(50th|90th|95th|99th) percentile' <<<"$gfx" | sed 's/^/gfxinfo: /'
  echo "gfxinfo: HWUI frames are the Java views (native widgets, sheets), not Tang's wgpu surface"
else
  echo "gfxinfo: no HWUI frames (Tang renders with wgpu)"
fi
# Tang's own frames: SurfaceFlinger presents on its BLAST layer, always.
if [ -z "$layer" ]; then
    echo "surfaceflinger: launcher layer not found" >&2
  else
    adb shell dumpsys SurfaceFlinger --latency "\"$layer\"" | tr -d '\r' | awk '
      NR == 1 { period = $1; next }
      NF == 3 && $2 > 0 && $2 < 9e18 {
        if (prev > 0) {
          gap = $2 - prev; n++
          if (gap > 1.5 * period) { j++; missed += int(gap / period + 0.5) - 1 }
        }
        prev = $2
      }
      END {
        if (n == 0) { print "surfaceflinger: no presented frames"; exit }
        printf "surfaceflinger: layer refresh=%.0f Hz frames=%d janky=%d janky%%=%.1f missed_vsyncs=%d\n",
          1e9 / period, n, j, 100 * j / n, missed
      }'
fi
adb logcat -d | grep -F 'tag=motion' | sed 's/^.*tag=motion/app: tag=motion/' || echo "app: no tag=motion lines (release build without motion-stats?)"
