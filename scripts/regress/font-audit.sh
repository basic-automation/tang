#!/usr/bin/env bash
# Font-scale audit (ROADMAP Phase 8 exit: "font-scale 2.0 audit has zero clipped
# labels"). At each scale it visits every top-level screen and sheet and takes a
# screenshot; a person (or Claude) reviews the shots for clipped labels.
# Labels may ellipsize by design (grid labels: full → first word → none; menu
# rows and titles may ellipsize); clipping is text cut by a box edge.
# Restores the font scale on exit. Needs no data changes (opens and backs out).
#   scripts/regress/font-audit.sh OUT_DIR [SCALES…]   (default: 2.0)
set -uo pipefail
cd "$(dirname "$0")/../.."
PKG=dev.physics515.tang; OUT=${1:?OUT_DIR}; shift; mkdir -p "$OUT"
SCALES=("${@:-2.0}")
source scripts/regress/lib.sh

FONT=$(sh settings get system font_scale | tr -d '\r')
restore() { sh settings put system font_scale "${FONT/null/1.0}"; }
trap restore EXIT
adb logcat -c
back() { sh input keyevent KEYCODE_BACK; wait_s 0.9; }

for fs in "${SCALES[@]}"; do
  p="$fs"
  sh settings put system font_scale "$fs"; wait_s 3
  home; wait_s 1.5; shot "$p-01-home"
  # Command bar + results (palette and app results)
  tap_label "Command bar"; wait_s 0.8; type_text "set"; wait_s 1.2; shot "$p-02-results"
  clear_field; type_text ">theme "; wait_s 1.2; shot "$p-03-palette"
  clear_field; home
  # Drawer
  swipe_up; wait_s 1.5; shot "$p-04-drawer"; back; home
  # Home menu → settings (top and scrolled) → settings search
  long_press_at 540 1500; wait_s 1.2; shot "$p-05-home-menu"
  if tap_label "Settings"; then
    wait_s 1.5; shot "$p-06-settings"
    sh input swipe 540 1800 540 600 300; wait_s 1; shot "$p-07-settings-scrolled"
    sh input swipe 540 1800 540 600 300; wait_s 1; shot "$p-08-settings-scrolled2"
    back
  fi
  home
  # Edit workspaces + rename sheet
  long_press_at 540 1500; wait_s 1.2
  if tap_label "Edit workspaces"; then
    wait_s 1.5; shot "$p-09-workspaces"
    dump; ws=$(grep -o 'content-desc="More options for [^"]*"' "$OUT/ui.xml" | head -1 | sed 's/.*More options for \(.*\)"/\1/')
    if [[ -n $ws ]] && tap_label "More options for $ws"; then
      wait_s 1; shot "$p-10-ws-menu"
      tap_label "Rename" && { wait_s 1.2; shot "$p-11-rename-sheet"; back; back; }
    fi
    back
  fi
  home
  # App popup (first square app tile) and a folder
  dump
  xy=$(python3 - "$OUT/ui.xml" <<'EOF'
import re,sys,xml.etree.ElementTree as ET
app=fold=None
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    d=n.get('content-desc') or ''
    if n.get('package')!='dev.physics515.tang' or n.get('long-clickable')!='true' or not d: continue
    l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds')))
    if abs((r-l)-(b-t))>24 or b-t<60: continue
    c=f"{(l+r)//2} {(t+b)//2}"
    if d.startswith('Folder'): fold=fold or c
    else: app=app or c
print(app or '-', fold or '-')
EOF
)
  read -r ax ay fx fy <<<"${xy//-/- -}"
  if [[ $ax != - ]]; then
    long_press_at "$ax" "$ay"; wait_s 1.2; shot "$p-12-popup"
    tap_label "Permissions, tab" && { wait_s 0.8; shot "$p-13-popup-perms"; }
    back
  fi
  if [[ $fx != - ]]; then
    sh input tap "$fx" "$fy"; wait_s 1.3; shot "$p-14-folder"; back
  fi
  home
  # Widgets sheet
  long_press_at 540 1500; wait_s 1.2
  tap_label "Widgets" && { wait_s 1.5; shot "$p-15-widgets"; back; }
  home
  # Every page of the workspace (Feed, grid pages, recordings / radar if present)
  for i in 1 2 3 4 5; do
    sh input swipe 100 1200 950 1200 250; wait_s 1.2
  done
  shot "$p-16-page-first"
  if on_screen "Feed settings" || on_screen "Feed"; then
    # Feed: open the first article, its settings sheet
    dump
    art=$(python3 - "$OUT/ui.xml" <<'EOF'
import re,sys,xml.etree.ElementTree as ET
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    if n.get('package')=='dev.physics515.tang' and n.get('clickable')=='true':
        l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds')))
        if b-t>250 and t>500: print((l+r)//2,(t+b)//2); break
EOF
)
    [[ -n $art ]] && { sh input tap $art; wait_s 2.5; shot "$p-17-reader"; back; }
  fi
  for i in 1 2 3 4 5 6; do
    sh input swipe 950 1200 100 1200 250; wait_s 1.4; shot "$p-18-page-$i"
  done
  home
  check "font $fs: no crash" no_crash
done
restore; wait_s 2
summary
