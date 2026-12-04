#!/usr/bin/env bash
# Keystroke timing for the search-drawer stall: where does the frame after
# the first key lose its time? (ROADMAP Phase 8, 2026-12-04 morning run.)
#
#   scripts/keytrace.sh [REPS]
#
# Builds Tang with TANG_KEYTRACE=1 (native timers, crates/android-bridge/src/
# keytrace.rs) and turns on the Java timers with `log.tag.TangKT=DEBUG`, backs
# up Tang's files, installs, then per rep: opens the drawer, waits idle,
# types "tang" with `input text` (the frame-check search gesture), dumps
# SurfaceFlinger's present times for the keystrokes, Back x2. Afterwards it
# resets the log property, reinstalls the APK the phone had (pulled from the
# phone before anything is installed),
# restores the files and animator scale 1.0, and prints the report
# (scripts/keytrace-report.py).
#
# No root and no security settings: the kernel's tracing fs is not mounted on
# this build (2026-12-03), so the app times itself. Claim the phone from Design
# first (docs/notes/motion-phone-runbook.md); unlock it, Tang on home page 0.
set -euo pipefail
cd "$(dirname "$0")/.."
REPS=${1:-8}
pkg=dev.physics515.tang
OUT=${OUT:-/tmp/keytrace-$(date +%Y%m%d-%H%M%S)}
mkdir -p "$OUT"
adb get-state >/dev/null
# The build the phone runs now, put back at the end.
RESTORE_APK="$OUT/phone-before.apk"
adb pull "$(adb shell pm path $pkg | tr -d '\r' | sed -n 's/^package://p' | grep base.apk | head -1)" "$RESTORE_APK" >/dev/null
[ -s "$RESTORE_APK" ] || { echo "keytrace: could not pull the installed APK; nothing changed" >&2; exit 2; }
echo "keytrace: saved the installed APK to $RESTORE_APK"

export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
echo "keytrace: building with TANG_KEYTRACE=1"
TANG_KEYTRACE=1 CARGO_PROFILE_RELEASE_STRIP=false scripts/run.sh --no-install >"$OUT/build.log" 2>&1 || { tail -20 "$OUT/build.log"; exit 1; }
APK=$(grep -o 'APK: .*' "$OUT/build.log" | tail -1 | cut -d' ' -f2)

adb exec-out run-as $pkg tar c files >"$OUT/files-before.tar"
echo "keytrace: backup $OUT/files-before.tar ($(stat -c %s "$OUT/files-before.tar") bytes)"
restore() {
  adb shell setprop log.tag.TangKT "''" >/dev/null 2>&1 || true
  adb install -r "$RESTORE_APK" >/dev/null && echo "keytrace: reinstalled $RESTORE_APK"
  adb shell am force-stop $pkg
  adb exec-in run-as $pkg tar x <"$OUT/files-before.tar" && echo "keytrace: files restored"
  adb shell settings put global animator_duration_scale 1.0
  adb shell input keyevent HOME
}
trap restore EXIT

adb install -r "$APK" >/dev/null
adb shell setprop log.tag.TangKT DEBUG
adb shell am force-stop $pkg
adb shell am start -W -n $pkg/.LauncherActivity >/dev/null
sleep 2; adb shell input keyevent HOME; sleep 1

size=$(adb shell wm size | awk -F': ' '/Physical/{print $2}' | tr -d '\r')
w=${size%x*}; h=${size#*x}; cx=$((w / 2))
layer() {
  adb shell dumpsys SurfaceFlinger --list | tr -d '\r' \
    | sed -E 's/^RequestedLayerState\{//; s/ (parentId|relativeParentId|z)=.*$//; s/\}$//' \
    | grep -F "SurfaceView[$pkg/" | grep -F '(BLAST)' | tail -n 1 || true
}

adb logcat -c
# PERF=1: also sample Tang's CPU stacks (perfetto linux.perf) for the whole
# loop, so the slow frames' windows can be profiled (scripts/keytrace-perf.py).
if [ -n "${PERF:-}" ]; then
  adb shell rm -f /data/misc/perfetto-traces/kt.pftrace
  printf '%s\n' "duration_ms: $((REPS * 7000 + 4000))" 'buffers { size_kb: 131072 fill_policy: DISCARD }' \
    'data_sources { config { name: "linux.perf" perf_event_config { timebase { frequency: 2000 } ring_buffer_pages: 2048 callstack_sampling { scope { target_cmdline: "dev.physics515.tang" } } } } }' \
    | adb shell perfetto --txt -c - -o /data/misc/perfetto-traces/kt.pftrace --background-wait >/dev/null
fi
: >"$OUT/sf.raw"
for r in $(seq "$REPS"); do
  adb shell input keyevent HOME; sleep 0.8
  adb shell input swipe "$cx" $((h * 85 / 100)) "$cx" $((h * 30 / 100)) 200
  sleep 0.9
  # The drawer no longer focuses its filter on open (2026-12-04): tap it, let
  # the keyboard settle, then idle so the next frame is the first key's.
  adb shell input tap "$cx" $((h * 10 / 100)); sleep ${IDLE:-1.5}
  L=$(layer)
  [ -n "$L" ] && adb shell dumpsys SurfaceFlinger --latency-clear "\"$L\"" >/dev/null 2>&1 || true
  for c in t a n g; do adb shell input text "$c"; sleep 0.15; done
  sleep 0.3
  L=$(layer)
  { echo "# rep $r"; [ -n "$L" ] && adb shell dumpsys SurfaceFlinger --latency "\"$L\"" | tr -d '\r'; echo; } >>"$OUT/sf.raw"
  for k in 1 2 3; do adb shell input keyevent BACK; sleep 0.4; done; sleep 0.3
done
if [ -n "${PERF:-}" ]; then
  adb shell 'kill -INT $(pidof perfetto)' 2>/dev/null || true; sleep 3
  adb pull /data/misc/perfetto-traces/kt.pftrace "$OUT/kt.pftrace" >/dev/null && echo "keytrace: perf trace $OUT/kt.pftrace"
fi
adb logcat -d -v raw -s tang | grep -o 'KT [0-9].*' >"$OUT/kt.log" || true
echo "keytrace: $(wc -l <"$OUT/kt.log") timing lines, raw in $OUT"

python3 scripts/keytrace-report.py "$OUT/kt.log" "$OUT/sf.raw" | tee "$OUT/report.txt"
