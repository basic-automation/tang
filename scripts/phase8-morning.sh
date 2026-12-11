#!/usr/bin/env bash
# Phase 8 close-out on the 10a: every automated device check in one run.
# Follow the phone-sharing protocol first (claim the phone from Design).
#
#   scripts/phase8-morning.sh [--no-install] [OUT_DIR]
#
# Order: back up → pull the Feed memory soaks → install → cold start (Tang-only,
# 10 runs) → memory (idle, Feed) → a11y dumps at font 1.0 / 1.3 / 2.0 →
# widget-id reconciliation → device-regress.sh → crash scan → restore font
# scale / night mode.
# Prints PASS/FAIL per check and writes OUT_DIR/report.txt.
set -uo pipefail
cd "$(dirname "$0")/.."
INSTALL=1
[[ ${1:-} == --no-install ]] && { INSTALL=0; shift; }
OUT="${1:-$HOME/tang-backups/phase8-$(date +%Y%m%d-%H%M)}"
mkdir -p "$OUT/a11y"
PKG=dev.physics515.tang
APK="${TANG_APK:-$HOME/Projects/tang-target/phase-6-implementation-8eeae2/apk/tang.apk}"
pass=0; fail=0
log() { echo "$*" | tee -a "$OUT/report.txt"; }
ok()  { pass=$((pass+1)); log "PASS  $*"; }
bad() { fail=$((fail+1)); log "FAIL  $*"; }

adb get-state 2>/dev/null | grep -q device || { echo "no phone on adb" >&2; exit 2; }
FONT0=$(adb shell settings get system font_scale | tr -d '\r')
NIGHT0=$(adb shell cmd uimode night | awk '{print $3}' | tr -d '\r')
restore() {
  adb shell settings put system font_scale "$FONT0" >/dev/null
  adb shell cmd uimode night "$NIGHT0" >/dev/null
}
trap restore EXIT
log "Phase 8 morning run $(date)  font=$FONT0 night=$NIGHT0  out=$OUT"

# ---------- backup ----------
adb exec-out run-as $PKG tar c files > "$OUT/files-before.tar" && log "backup: $OUT/files-before.tar"

# ---------- Feed memory soak (1 h on the Feed writes files/mem-soak/*.csv) ----------
adb exec-out run-as $PKG sh -c 'cat files/mem-soak/*.csv 2>/dev/null' > "$OUT/mem-soak.csv"
done_runs=$(grep -c "anon growth" "$OUT/mem-soak.csv" || true)
if [[ $done_runs -gt 0 ]]; then
  grep "anon growth" "$OUT/mem-soak.csv" | while read -r l; do log "soak: $l"; done
  worst=$(grep -o "growth 5..60 min: -\?[0-9]*" "$OUT/mem-soak.csv" | awk '{print $4}' | sort -n | tail -1)
  # Budget: < 5 MB of anon growth over the hour.
  if [[ ${worst:-0} -lt 5120 ]]; then ok "1 h Feed soak: worst anon growth ${worst} kB (< 5 MB)"; else bad "1 h Feed soak: anon growth ${worst} kB"; fi
else
  log "SKIP  1 h Feed soak: no completed run yet ($(grep -c stopped "$OUT/mem-soak.csv" || true) stopped early)"
fi

# ---------- install ----------
if [[ $INSTALL == 1 ]]; then
  adb install -r "$APK" >/dev/null && ok "install $(basename "$APK")" || bad "install"
  sleep 4
fi

# ---------- cold start, Tang-only (docs/perf.md) ----------
runs=()
for i in $(seq 10); do
  adb logcat -c; adb shell am force-stop $PKG; sleep 6
  L=$(adb logcat -d)
  c=$(echo "$L" | grep -o "class at uptime [0-9]*" | tail -1 | awk '{print $4}')
  f=$(echo "$L" | grep -o "first render at uptime [0-9]*" | tail -1 | awk '{print $5}')
  [[ -n $c && -n $f ]] && runs+=($((f - c)))
done
if [[ ${#runs[@]} -ge 5 ]]; then
  med=$(printf "%s\n" "${runs[@]}" | sort -n | awk '{a[NR]=$1} END{print (NR%2)?a[(NR+1)/2]:(a[NR/2]+a[NR/2+1])/2}')
  log "cold start runs: ${runs[*]}"
  if (( ${med%.*} < 300 )); then ok "cold start median ${med} ms (< 300)"; else bad "cold start median ${med} ms"; fi
else
  bad "cold start: markers missing (${#runs[@]} runs)"
fi

# ---------- memory, Tang-only (TOTAL PSS − System − EGL mtrack − framework mmaps) ----------
mem() {
  adb shell dumpsys meminfo $PKG | awk '/TOTAL PSS/{t=$3} /System:/{s=$2} /EGL mtrack/{e=$3} /\.art mmap/{a=$3} /\.jar mmap/{j=$3} /\.oat mmap/{o=$3} END{print int((t-s-e-a-j-o)/1024)}'
}
adb shell input keyevent KEYCODE_HOME; sleep 20
idle=$(mem); log "memory idle home: ${idle} MB"
(( idle < 120 )) && ok "idle memory ${idle} MB (< 120)" || bad "idle memory ${idle} MB (target 120)"
adb shell input swipe 200 1200 950 1200 250; sleep 6
feed=$(mem); log "memory on Feed: ${feed} MB"
(( feed < 160 )) && ok "Feed memory ${feed} MB (< 160)" || bad "Feed memory ${feed} MB (target 160)"
adb shell input keyevent KEYCODE_HOME; sleep 1

# ---------- a11y dumps (scripts/a11y-dump-check.py) ----------
DPI=$(adb shell wm density | awk '{print $3}' | tr -d '\r')
dump() {
  adb shell uiautomator dump /sdcard/u.xml >/dev/null 2>&1; adb pull -q /sdcard/u.xml "$OUT/a11y/$1.xml"
  # Rail letters (drag strip, 48 dp wide) and rows cut by the screen edge are documented exceptions.
  local issues
  issues=$(python3 scripts/a11y-dump-check.py "$OUT/a11y/$1.xml" "$DPI" "$1" | tail -n +2 | grep -v "Jump to" \
    | awk -v H="$(adb shell wm size | grep -o '[0-9]*$' | tr -d '\r')" '{ if ($0 ~ /^  small/) { split($0,p,"@"); split(p[2],q,","); split($2,s,"x"); if (q[2]+s[2]+0 >= H-2) next } print }')
  if [[ -z $issues ]]; then ok "a11y $1"; else bad "a11y $1:"; echo "$issues" | tee -a "$OUT/report.txt"; fi
}
for fs in 1.0 1.3 2.0; do
  adb shell settings put system font_scale $fs; sleep 4
  adb shell input keyevent KEYCODE_HOME; sleep 2; dump "home-$fs"
  adb shell input swipe 540 1800 540 600 200; sleep 2; dump "drawer-$fs"
  adb shell input keyevent KEYCODE_BACK; sleep 1
  adb shell input swipe 200 1200 950 1200 250; sleep 3; dump "feed-$fs"
  adb shell input keyevent KEYCODE_HOME; sleep 1
  adb shell input swipe 540 1500 540 1500 900; sleep 2; dump "home-menu-$fs"
  adb shell input keyevent KEYCODE_BACK; sleep 1
done
adb shell settings put system font_scale "$FONT0"

# ---------- widget-id reconciliation (Phase 11 leaked-id regression) ----------
# Tang's AppWidget host must not hold more bound ids than layout.toml has real
# widget cells: start-up reconciliation frees the leaks (58dbd84 + e4ceafe).
# Negative ids are Tang-drawn widgets and never bind, so they don't count.
# Both return "" when their source is unreadable (no device, dumpsys format
# drift, missing layout.toml) so the SKIP branch below is actually reachable;
# a number means the source was parsed.
tang_bound_ids() {
  adb shell dumpsys appwidget 2>/dev/null | awk -v pkg="$PKG" '
    /[Hh]ost[Ii]d=/ { inhost = (index($0, "packageName=" pkg "]") > 0); if (inhost) seen=1 }
    inhost && /widgets\.size=/ { split($0, a, "widgets.size="); split(a[2], b, " "); n += b[1] }
    END { if (seen) print n+0; else print "" }'
}
layout_real_ids() {
  local t
  t=$(adb exec-out run-as $PKG sh -c 'cat files/layout.toml' 2>/dev/null) || { echo ""; return; }
  [[ -n $t ]] || { echo ""; return; }
  printf '%s\n' "$t" |
    awk '/^\[\[widget\]\]$/{w=1; next} w && /^id[ ]*=/{v=$3+0; if (v >= 0) print v; w=0}' | wc -l
}
b1=$(tang_bound_ids); l1=$(layout_real_ids)
if [[ -z $b1 || -z $l1 ]]; then  # also covers b2/l2 after the restart below
  log "SKIP  widget-id reconciliation: dumpsys/layout unreadable"
else
  freed=$(adb logcat -d 2>/dev/null | grep -c "freeing leaked widget id" || true)
  adb shell am force-stop $PKG; adb shell input keyevent KEYCODE_HOME; sleep 8
  b2=$(tang_bound_ids); l2=$(layout_real_ids)
  log "widget ids: bound $b1→$b2, layout $l1→$l2 (freed-at-start lines seen: ${freed:-0})"
  if [[ $b1 == "$l1" && $b2 == "$l2" ]]; then
    ok "widget-id reconciliation: bound == layout across a restart"
  else
    bad "widget-id reconciliation: bound($b1/$b2) != layout($l1/$l2); finish any pending bind dialog, then re-run"
  fi
fi

# ---------- regression suite ----------
scripts/device-regress.sh "$OUT/regress" | tee "$OUT/regress.txt" | grep -E "^(PASS|FAIL)" | sed 's/^/  /'
r_fail=$(grep -c "^FAIL" "$OUT/regress.txt" || true); r_pass=$(grep -c "^PASS" "$OUT/regress.txt" || true)
(( r_fail == 0 )) && ok "device-regress: $r_pass passed" || bad "device-regress: $r_fail failed, $r_pass passed"

# ---------- crash scan ----------
crashes=$(adb logcat -d -b crash 2>/dev/null | grep -c "$PKG" || true)
panics=$(adb logcat -d | grep -E "tang.*(panicked|FATAL)|AndroidRuntime.*$PKG" | wc -l)
(( crashes == 0 && panics == 0 )) && ok "no crashes or panics in logcat" || bad "logcat: $crashes crash-buffer entries, $panics panics"

log ""
log "SUMMARY: $pass passed, $fail failed   (report: $OUT/report.txt)"
log "Manual left: walkthrough batches 3 (feeds, read-aloud) and 4 (themes, wallpaper, import); daily-driver soak; v1.0 tag + F-Droid/Accrescent (ask first)."
