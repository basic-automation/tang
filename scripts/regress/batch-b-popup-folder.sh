#!/usr/bin/env bash
# Regression batch B (ROADMAP Phase 8 → Popup menu, Folders): what adb and
# uiautomator can verify, screenshots in $OUT for the visual ones. Read-only
# on the layout (no Ungroup/Remove/rename commits); the caller restores files.
#   scripts/regress/batch-b-popup-folder.sh OUT_DIR
set -uo pipefail
cd "$(dirname "$0")/../.."
PKG=dev.physics515.tang; OUT=${1:?OUT_DIR}; mkdir -p "$OUT"
source scripts/regress/lib.sh
adb logcat -c
xy() { dump; find_node "$1"; }
lp_label() { local p; p=$(xy "$1"); [[ -n $p ]] || { WHY="no \"$1\""; return 1; }; set -- $p; long_press_at "$1" "$2"; }
back() { sh input keyevent KEYCODE_BACK; wait_s 0.8; }

# 144 popup near the bottom (dock folder app) and near the top (drawer first row)
home; lp_label "Mullvad VPN"; wait_s 1.2; shot b144-bottom
check "popup opens on a home icon (Actions tab)" on_screen "Actions"
check "popup has Permissions tab" on_screen "Permissions"
# 145 tabs switch without a panic
tap_label "Permissions"; wait_s 0.8; shot b145-perm
tap_label "Actions"; wait_s 1.2
check "tab switches: no panic" no_crash
# 146 rows: App info present; user app shows Uninstall
check "user app popup offers App info" on_screen "App info"
check "user app popup offers Uninstall" on_screen "Uninstall"
back
home; wait_s 1.5; swipe_up; wait_s 1.5; tap_label "Filter apps"; wait_s 1; type_text clock; wait_s 1.5
# The filter field also reads "clock": press the tile node (Clock, below the pill).
p=$(dump; python3 - "$OUT/ui.xml" <<'P'
import re,sys,xml.etree.ElementTree as ET
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    if (n.get('content-desc') or '')=='Clock' and n.get('package')=='dev.physics515.tang':
        l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds'))); print((l+r)//2,(t+b)//2); break
P
); set -- $p; long_press_at "$1" "$2"; wait_s 2; shot b146-system
check "system app (Clock) has no plain Uninstall" bash -c "cd '$PWD'; PKG=$PKG OUT='$OUT'; source scripts/regress/lib.sh; dump; python3 - '$OUT/ui.xml' <<'P'
import sys,xml.etree.ElementTree as ET
d=[(n.get('content-desc') or n.get('text') or '') for n in ET.parse(sys.argv[1]).getroot().iter('node')]
sys.exit(1 if any(x.lower().startswith('uninstall') and 'updates' not in x.lower() for x in d) else 0)
P"
tap_label "App info"; wait_s 2
check "App info opens the system page" bash -c "adb shell dumpsys activity activities | grep -m1 topResumedActivity | grep -qi settings"
home; wait_s 1
# 147 long-press then move past slop → popup closes, icon lifts
p=$(xy "Mullvad VPN"); set -- $p
sh "input motionevent DOWN $1 $2; sleep 0.9; input motionevent MOVE $(( $1 + 40 )) $(( $2 - 60 )); input motionevent MOVE $(( $1 + 80 )) $(( $2 - 160 )); sleep 0.4"
shot b147-lift
check "drag past slop closes the popup" not_on_screen "Permissions"
sh input motionevent UP $1 $2; wait_s 1
check "icon dropped back (Mullvad still on home)" on_screen "Mullvad VPN"
# 110 folder menu
home; lp_label "Folder, Communication"; wait_s 1.2; shot b110-folder-menu
check "folder menu header shows count (5 in the gang)" on_screen "5 in the gang"
check "folder menu offers Ungroup" on_screen "Ungroup"
check "folder menu offers Remove folder" on_screen "Remove folder"
back
# 106/107 open a folder; pencil rename opens a field (then Back cancels)
home; tap_label "Folder, Communication"; wait_s 1.2; shot b106-open
check "open folder shows its apps (Discord)" on_screen "Discord"
if tap_label "Rename"; then wait_s 1; shot b107-rename; check "rename field brings the keyboard" ime_shown; back; fi
back; home
# 111 search an app inside a folder → "in <folder>"
tap_label "Do that thang"; wait_s 1; type_text discord; wait_s 1.5; shot b111-in-folder
check "search row speaks the folder hint (in Communication)" on_screen "in Communication"
home
# 112 cold start: folder previews drawn
sh am force-stop $PKG; sh input keyevent KEYCODE_HOME; wait_s 4; shot b112-cold
check "home relaunches with folders" on_screen "Folder, Communication"
check "no crashes or panics" no_crash
summary
