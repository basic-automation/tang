#!/usr/bin/env bash
# Phase 4 device checks on a connected phone (Tang must be the default home,
# screen unlocked). Drives touches with `adb shell input`, saves screenshots
# to $OUT and prints PASS/FAIL per check from logcat + screenshots.
# Usage: scripts/phase4-check.sh [outdir]
set -u
OUT=${1:-target/phase4-check}
mkdir -p "$OUT"
pass=0; fail=0
ok()  { echo "PASS  $1"; pass=$((pass+1)); }
bad() { echo "FAIL  $1"; fail=$((fail+1)); }
shot() { adb exec-out screencap -p > "$OUT/$1.png"; }
log_since() { adb logcat -d -T "$T0" 2>/dev/null | grep " launcher: " ; }
mark() { T0=$(adb shell 'date +"%m-%d %H:%M:%S.000"'); }
sz=$(adb shell wm size | awk '{print $3}' | tail -1); W=${sz%x*}; H=${sz#*x}
cx=$((W/2))

home() { adb shell input keyevent HOME; sleep 1.2; }
hold_drag() { # x1 y1 x2 y2: long-press then drag
  adb shell "input motionevent DOWN $1 $2; sleep 0.7; input motionevent MOVE $(( ($1+$3)/2 )) $(( ($2+$4)/2 )); sleep 0.1; input motionevent MOVE $3 $4; sleep 0.3; input motionevent UP $3 $4"
}

mark
adb shell input keyevent KEYCODE_WAKEUP
if adb shell dumpsys window | grep -q "isKeyguardShowing=true"; then
  echo "Phone is locked: unlock it and re-run."; exit 2
fi
home
mark

# 1. Home renders, no crash-loop fallback
shot 01-home
if log_since | grep -q "crash-loop guard fallback"; then bad "no crash-loop fallback"; else ok "no crash-loop fallback"; fi

# 2. Drawer opens on swipe up, closes on Back
adb shell input swipe $cx $((H*70/100)) $cx $((H*15/100)) 180; sleep 1
shot 02-drawer-open
adb shell input keyevent BACK; sleep 1
shot 03-drawer-closed
# 3. HOME closes drawer
adb shell input swipe $cx $((H*70/100)) $cx $((H*15/100)) 180; sleep 1
home; shot 04-home-after-HOME

# 4. Drag first home icon to an empty lower cell
mark
# Moves the icon under (49%,51%) to the first cell (run once more to swap back).
# Drag the first pinned home icon (read from layout.toml via the tile bounds is
# not possible over adb, so use the dock's first icon onto home and back).
DY=$((H*88/100))
hold_drag $((W*12/100)) $DY $((W*50/100)) $((H*40/100)); sleep 1
shot 05-after-drag
log_since | grep -q "drop .*Confirm" && ok "drag home icon -> Confirm" || bad "drag home icon -> Confirm (see $OUT/05-after-drag.png)"

# 5. Long-press empty home -> home menu
adb shell "input motionevent DOWN $((W*80/100)) $((H*60/100)); sleep 0.8; input motionevent UP $((W*80/100)) $((H*60/100))"; sleep 0.8
shot 06-home-menu
adb shell input keyevent BACK; sleep 0.5

# 6. Swipe down on home -> notification shade
adb shell input swipe $cx $((H*40/100)) $cx $((H*75/100)) 200; sleep 1
shot 07-shade
adb shell cmd statusbar collapse; sleep 0.5

# 7. Crash check over the whole run
if adb logcat -d -T "$T0" | grep -qE "launcher.*panic|FATAL EXCEPTION.*physics515"; then bad "no panic"; else ok "no panic"; fi

echo "---- $pass passed, $fail failed; screenshots in $OUT (review 02,03,04,06,07 by eye)"
