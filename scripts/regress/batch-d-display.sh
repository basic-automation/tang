#!/usr/bin/env bash
# Regression batch D (ROADMAP Phase 8 → Font scale & a11y, Motion, today's
# desktop fixes on the device): font scale 1.3/2.0 live, system dark mode,
# reduce motion (animator 0), touch targets ≥ 48 dp, the sheet tap-through
# fix (4cb74c6), Back on Feed (86ddbb7), rail swipe-down (8c3cae5).
# Restores font scale, night mode and animator scale (1.0, never delete).
#   scripts/regress/batch-d-display.sh OUT_DIR
set -uo pipefail
cd "$(dirname "$0")/../.."
PKG=dev.physics515.tang; OUT=${1:?OUT_DIR}; mkdir -p "$OUT"
source scripts/regress/lib.sh

FONT=$(sh settings get system font_scale | tr -d '\r')
NIGHT=$(sh cmd uimode night | grep -oE "yes|no|auto" | head -1)
restore() {
  sh settings put system font_scale "${FONT/null/1.0}"
  sh cmd uimode night "${NIGHT:-auto}" >/dev/null
  sh settings put global animator_duration_scale 1.0
  sh settings put global transition_animation_scale 1.0
  sh settings put global window_animation_scale 1.0
}
trap restore EXIT
adb logcat -c
back() { sh input keyevent KEYCODE_BACK; wait_s 0.8; }

# Touch targets: every clickable Tang node ≥ 126 px (48 dp at 2.625) both ways,
# except the documented A–Z rail letters.
small_targets() { dump; python3 - "$OUT/ui.xml" <<'EOF'
import re,sys,xml.etree.ElementTree as ET
bad=[]
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    if n.get('package')!='dev.physics515.tang' or n.get('clickable')!='true': continue
    d=n.get('content-desc') or n.get('text') or '?'
    if d.startswith('Jump to'): continue
    l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds')))
    if r-l<126 or b-t<126: bad.append(f"{d} {r-l}x{b-t}")
print('\n'.join(bad))
EOF
}
targets_ok() { local s; s=$(small_targets); [[ -z $s ]] || { WHY="small: $(echo "$s" | head -3 | tr '\n' ';')"; echo "$s" > "$OUT/small-$1.txt"; return 1; }; }

home; wait_s 1.5; shot d00-home
check "touch targets ≥ 48 dp on home" targets_ok home
swipe_up; wait_s 1.5
check "touch targets ≥ 48 dp in drawer" targets_ok drawer
home

# Font scale, changed live (no relaunch).
for fs in 1.3 2.0; do
  sh settings put system font_scale $fs; wait_s 3; shot d01-font-$fs-home
  swipe_up; wait_s 1.5; shot d01-font-$fs-drawer; home
  check "font $fs: no crash" no_crash
done
sh settings put system font_scale "${FONT/null/1.0}"; wait_s 2

# System dark mode flips live.
sh cmd uimode night yes >/dev/null; wait_s 3; shot d02-night
sh cmd uimode night no  >/dev/null; wait_s 3; shot d02-day
check "night mode toggle: no crash" no_crash
sh cmd uimode night "${NIGHT:-auto}" >/dev/null

# Reduce motion: animator 0, open/close drawer and a popup, no crash.
sh settings put global animator_duration_scale 0; wait_s 1
swipe_up; wait_s 1; shot d03-rm-drawer; home
sh settings put global animator_duration_scale 1.0
check "reduce motion: no crash" no_crash

# Sheet tap-through (4cb74c6): a confirm sheet's button must not focus the
# command bar under it. Uses Remove folder… then Cancel (nothing removed).
home; wait_s 1
p=$(dump; find_node "Folder,"); if [[ -n $p ]]; then
  set -- $p; long_press_at "$1" "$2"; wait_s 1.2
  if tap_label "Remove folder"; then wait_s 1.2; shot d04-confirm
    tap_label "Cancel"; wait_s 1.2; shot d04-after-cancel
    check "sheet Cancel doesn't focus the command bar" bash -c "! adb shell dumpsys input_method | grep -q 'mInputShown=true'"
    check "folder still there after Cancel" on_screen "Folder,"
  else bad "Remove folder… sheet" "${WHY:-no menu row}"; fi
else bad "sheet tap-through" "no folder on home"; fi
home

# Back on the Feed page goes home (86ddbb7): swipe right to the Feed slot.
sh input swipe 100 1200 950 1200 250; wait_s 1.5; shot d05-feed
if on_screen "Feed"; then back; wait_s 1.2
  check "Back on Feed lands on home" on_screen "Command bar"
else echo "SKIP  no Feed page left of home"; fi
home

# A–Z rail: a fast swipe down from the rail closes the drawer (8c3cae5).
swipe_up; wait_s 1.5
sh input swipe 1050 700 1050 2000 200; wait_s 1.5; shot d06-rail-swipe
check "rail swipe-down closes the drawer" not_on_screen "Filter apps"
home

check "batch D: no crash overall" no_crash
summary
