#!/usr/bin/env bash
# Frame check: drive scripted gestures on the phone and report Tang's janky-frame %,
# p50/p95/p99 frame time and missed vsyncs, one row per scenario.
#
#   scripts/frame-check.sh suite                   all scenarios below, then a table
#   scripts/frame-check.sh SCENARIO [SCENARIO...]  just those
#   scripts/frame-check.sh tap X Y                 tap a spot, then Back
#   scripts/frame-check.sh swipe X1 Y1 X2 Y2 [MS]  any custom swipe
#
# Scenarios: pages drawer folder welcome search feed sheet
#   pages    swipe home page 0 -> 1 -> 0
#   drawer   swipe up to open the drawer, Back
#   folder   tap a folder (needs FOLDER_X FOLDER_Y; skipped without them), Back
#   welcome  open Settings, press Home (welcome-back motion)
#   search   open the drawer (Search-first keyboard), type "tang", Back x2
#   feed     swipe right to the -1 feed page, fling-scroll it, swipe back
#   sheet    long-press empty home (SHEET_X SHEET_Y, default 80%,60%) -> sheet, Back
#
# Env: REPS (default 6), ANDROID_SERIAL, OUT (default /tmp/frame-check-<time>;
# raw dumps + results.tsv land there), FOLDER_X/FOLDER_Y, SHEET_X/SHEET_Y.
#
# Source of numbers, in order: `dumpsys gfxinfo <pkg> framestats` (HWUI; Tang
# renders with wgpu so this is usually empty), else SurfaceFlinger present
# timestamps of the launcher layer (`dumpsys SurfaceFlinger --latency`), where a
# frame is janky when its present gap exceeds 1.5 refresh periods. Gaps longer
# than 100 ms are idle (Tang requests no frames at rest) and are not counted.
# Debug / motion-stats builds also log `tag=motion` burst lines; their totals are
# shown in the app column.
#
# The phone is shared: claim it first (see docs/notes/motion-phone-runbook.md).
# Unlock it and leave Tang on home page 0 before running.
set -euo pipefail
pkg=dev.physics515.tang
reps=${REPS:-6}
OUT=${OUT:-/tmp/frame-check-$(date +%Y%m%d-%H%M%S)}
mkdir -p "$OUT"

size=$(adb shell wm size | awk -F': ' '/Physical/{print $2}' | tr -d '\r')
w=${size%x*}; h=${size#*x}
cx=$((w / 2)); cy=$((h / 2))
sx=${SHEET_X:-$((w * 80 / 100))}; sy=${SHEET_Y:-$((h * 60 / 100))}

back() { adb shell input keyevent KEYCODE_BACK; sleep "${1:-0.8}"; }
# HOME while already on home opens Search-first (keyboard up): Back closes it.
home_reset() { adb shell input keyevent KEYCODE_HOME; sleep 1.2; back 0.8; }

# One repetition of a scenario. Returns 3 to mean "skipped".
gesture() {
  case "$1" in
    pages)
      adb shell input swipe $((w * 8 / 10)) "$cy" $((w * 2 / 10)) "$cy" 180; sleep 0.7
      adb shell input swipe $((w * 2 / 10)) "$cy" $((w * 8 / 10)) "$cy" 180; sleep 0.7 ;;
    drawer)
      adb shell input swipe "$cx" $((h * 85 / 100)) "$cx" $((h * 30 / 100)) 200; sleep 0.9
      back ;;
    folder)
      [ -n "${FOLDER_X:-}" ] && [ -n "${FOLDER_Y:-}" ] || return 3
      adb shell input tap "$FOLDER_X" "$FOLDER_Y"; sleep 0.9
      back ;;
    welcome)
      adb shell am start -W -a android.settings.SETTINGS >/dev/null; sleep 1.0
      adb shell input keyevent KEYCODE_HOME; sleep 1.5 ;;
    search)
      adb shell input swipe "$cx" $((h * 85 / 100)) "$cx" $((h * 30 / 100)) 200; sleep 0.9
      # The filter isn't focused on open (2026-12-04): tap it, keyboard up.
      adb shell input tap "$cx" $((h * 10 / 100)); sleep 1.2
      for c in t a n g; do adb shell input text "$c"; sleep 0.15; done; sleep 0.6
      back 0.4; back 0.4; back ;;
    feed)
      adb shell input swipe $((w * 2 / 10)) "$cy" $((w * 8 / 10)) "$cy" 180; sleep 0.8
      adb shell input swipe "$cx" $((h * 75 / 100)) "$cx" $((h * 25 / 100)) 120; sleep 1.0
      adb shell input swipe "$cx" $((h * 25 / 100)) "$cx" $((h * 75 / 100)) 120; sleep 1.0
      adb shell input swipe $((w * 8 / 10)) "$cy" $((w * 2 / 10)) "$cy" 180; sleep 0.8 ;;
    sheet)
      adb shell input swipe "$sx" "$sy" "$sx" "$sy" 700; sleep 0.9
      back ;;
    tap)   adb shell input tap "$X" "$Y"; sleep 0.9; back ;;
    swipe) adb shell input swipe "$X1" "$Y1" "$X2" "$Y2" "$MS"; sleep 0.9 ;;
    *) echo "unknown scenario: $1" >&2; exit 2 ;;
  esac
}

# Tang presents into its SurfaceView's BLAST layer. Newer builds list layers as
# `RequestedLayerState{<name> parentId=... z=...}`: unwrap to the bare name.
layer_name() {
  adb shell dumpsys SurfaceFlinger --list | tr -d '\r' \
    | sed -E 's/^RequestedLayerState\{//; s/ (parentId|relativeParentId|z)=.*$//; s/\}$//' \
    | grep -F "SurfaceView[$pkg/" | grep -F '(BLAST)' | tail -n 1 || true
}

# Measure one scenario; append a TSV row to $OUT/results.tsv.
measure() {
  local sc=$1 layer gfx total janky src frames jpct p50 p95 p99 missed hz app
  home_reset
  adb logcat -c
  adb shell dumpsys gfxinfo "$pkg" reset >/dev/null
  layer=$(layer_name)
  [ -n "$layer" ] && adb shell dumpsys SurfaceFlinger --latency-clear "\"$layer\"" >/dev/null 2>&1 || true

  # SurfaceFlinger keeps only ~1 s of presents per layer: clear before and dump
  # after every repetition, then concatenate (a blank line restarts the gaps).
  : >"$OUT/$sc.sf.raw"
  for _ in $(seq "$reps"); do
    layer=$(layer_name)
    [ -n "$layer" ] && adb shell dumpsys SurfaceFlinger --latency-clear "\"$layer\"" >/dev/null 2>&1 || true
    if ! gesture "$sc"; then
      printf '%s\tskipped\t-\t-\t-\t-\t-\t-\t-\t-\n' "$sc" >>"$OUT/results.tsv"; return 0
    fi
    layer=$(layer_name)
    [ -n "$layer" ] && { adb shell dumpsys SurfaceFlinger --latency "\"$layer\"" | tr -d '\r'; echo; } >>"$OUT/$sc.sf.raw"
  done
  layer=$(layer_name)
  gfx=$(adb shell dumpsys gfxinfo "$pkg" framestats | tr -d '\r'); echo "$gfx" >"$OUT/$sc.gfxinfo.txt"
  total=$(awk -F': ' '/^Total frames rendered/{print $2; exit}' <<<"$gfx")
  if [ -z "$layer" ] && [ -n "${total:-}" ] && [ "${total:-0}" -gt 0 ]; then
    src=gfxinfo
    janky=$(awk '/^Janky frames:/{print $3; exit}' <<<"$gfx")
    pct() { awk -v p="$1" -F': ' '$0 ~ "^"p"th percentile"{gsub("ms","",$2); print $2; exit}' <<<"$gfx"; }
    frames=$total; jpct=$(awk -v j="${janky:-0}" -v t="$total" 'BEGIN{printf "%.1f", 100*j/t}')
    p50=$(pct 50); p95=$(pct 95); p99=$(pct 99); missed=-; hz=-
  elif [ -n "$layer" ]; then  # Tang's own frames (gfxinfo is only Java views)
    src=sf
    cp "$OUT/$sc.sf.raw" "$OUT/$sc.sf.txt"
    read -r frames jpct p50 p95 p99 missed hz < <(awk '
      NF == 1 { if (!period) period = $1; t[++m] = -1; next }
      NF == 0 { t[++m] = -1; next }
      NF == 3 && $2 > 0 && $2 < 9e18 { t[++m] = $2 }
      END {
        n = 0; j = 0; missed = 0
        for (i = 2; i <= m; i++) {
          if (t[i] < 0 || t[i-1] < 0) continue
          gap = t[i] - t[i-1]
          if (gap > 100e6) continue            # idle between bursts
          g[++n] = gap / 1e6
          if (gap > 1.5 * period) { j++; missed += int(gap / period + 0.5) - 1 }
        }
        if (n == 0) { print "0 - - - - - -"; exit }
        asort(g)
        printf "%d %.1f %.2f %.2f %.2f %d %.0f\n", n, 100*j/n, q(0.50), q(0.95), q(0.99), missed, 1e9/period
      }
      function q(p,  k) { k = int(n * p) + 1; if (k > n) k = n; return g[k] }' "$OUT/$sc.sf.txt")
  else
    src=none; frames=0; jpct=-; p50=-; p95=-; p99=-; missed=-; hz=-
  fi
  adb logcat -d | grep -F 'tag=motion' >"$OUT/$sc.motion.log" || true
  app=$(awk '{for(i=1;i<=NF;i++){if($i~/^frames=/){split($i,a,"=");f+=a[2]} if($i~/^dropped=/){split($i,a,"=");d+=a[2]}}}
             END{if(f) printf "%d/%d", d, f; else printf "-"}' "$OUT/$sc.motion.log")
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$sc" "$src" "$frames" "$jpct" "$p50" "$p95" "$p99" "$missed" "$hz" "$app" >>"$OUT/results.tsv"
}

case "${1:-suite}" in
  suite) scenarios=(pages drawer folder welcome search feed sheet) ;;
  tap)   X=${2:?x}; Y=${3:?y}; scenarios=(tap) ;;
  swipe) X1=${2:?}; Y1=${3:?}; X2=${4:?}; Y2=${5:?}; MS=${6:-200}; scenarios=(swipe) ;;
  *)     scenarios=("$@") ;;
esac

: >"$OUT/results.tsv"
for sc in "${scenarios[@]}"; do echo "running $sc x$reps ..." >&2; measure "$sc"; done
home_reset

echo
echo "frame-check  $(date '+%F %T')  device ${size}  reps=$reps  raw: $OUT"
{ printf 'scenario\tsrc\tframes\tjanky%%\tp50ms\tp95ms\tp99ms\tmissed\tHz\tapp drop/frames\n'; cat "$OUT/results.tsv"; } | column -t -s $'\t'
# Pass line (spec §8): janky% < 1 and p99 <= 1.5 refresh periods in every scenario.
awk -F'\t' '$2 != "skipped" && $2 != "none" && $4 != "-" {
  lim = ($9 != "-" ? 1500 / $9 : 12.5)
  if ($4 + 0 >= 1.0 || $7 + 0 > lim) { bad = bad " " $1 }
} END { print (bad ? "RESULT: FAIL —" bad : "RESULT: PASS") }' "$OUT/results.tsv"
