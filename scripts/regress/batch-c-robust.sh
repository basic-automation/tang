#!/usr/bin/env bash
# Regression batch C (ROADMAP Phase 8 → Robustness, persistence, system):
# rotation, kill / force-stop, Don't keep activities, reinstall over itself,
# relaunch keeps layout + look, system wallpaper untouched by a workspace
# switch, memory after a session. Every setting it flips is restored on exit.
# Never reboots, never touches the lock screen, never clears data.
#   scripts/regress/batch-c-robust.sh OUT_DIR   (TANG_APK=… for the reinstall)
set -uo pipefail
cd "$(dirname "$0")/../.."
PKG=dev.physics515.tang; OUT=${1:?OUT_DIR}; mkdir -p "$OUT"
APK="${TANG_APK:-$HOME/Projects/tang-target/phase-6-implementation-8eeae2/apk/tang.apk}"
source scripts/regress/lib.sh

# Restore whatever we change, even on Ctrl-C.
ROT_AUTO=$(sh settings get system accelerometer_rotation | tr -d '\r')
ROT_USER=$(sh settings get system user_rotation | tr -d '\r')
DKA=$(sh settings get global always_finish_activities | tr -d '\r')
restore() {
  sh settings put system accelerometer_rotation "${ROT_AUTO:-1}"
  [[ $ROT_USER == null ]] || sh settings put system user_rotation "${ROT_USER:-0}"
  sh settings put global always_finish_activities "${DKA/null/0}"
}
trap restore EXIT
adb logcat -c

labels() { dump; python3 - "$OUT/ui.xml" <<'EOF'
import sys,xml.etree.ElementTree as ET
print('\n'.join(sorted({n.get('content-desc') for n in ET.parse(sys.argv[1]).getroot().iter('node')
  if n.get('package')=='dev.physics515.tang' and n.get('content-desc') and not n.get('content-desc').startswith("Chargin'") and not n.get('content-desc').endswith('%')})))
EOF
}
same_home() { local now; now=$(labels); [[ "$now" == "$HOME0" ]] || { WHY="home labels changed: $(diff <(echo "$HOME0") <(echo "$now") | head -4 | tr '\n' ' ')"; return 1; }; }
wp_id() { sh dumpsys wallpaper | grep -m1 -oE "id=[0-9]+" ; }

home; wait_s 1.5; HOME0=$(labels); shot c00-home
echo "$HOME0" > "$OUT/home-labels.txt"

# Rotation: landscape and back, no crash, home intact.
sh settings put system accelerometer_rotation 0
sh settings put system user_rotation 1; wait_s 2.5; shot c01-landscape
check "landscape: no crash" no_crash
sh settings put system user_rotation 0; wait_s 2.5
check "back to portrait: home intact" same_home

# Kill in the background, then force-stop: HOME brings it back as it was.
sh am start -a android.settings.SETTINGS >/dev/null; wait_s 1.5
sh am kill "$PKG"; wait_s 1; home; wait_s 3
check "am kill + HOME: home intact" same_home
sh am force-stop "$PKG"; wait_s 1; home; wait_s 4; shot c02-after-force-stop
check "force-stop + HOME: home intact" same_home
check "kill/force-stop: no crash" no_crash

# Don't keep activities: leave to Settings and come back.
sh settings put global always_finish_activities 1
sh am start -a android.settings.SETTINGS >/dev/null; wait_s 1.5; home; wait_s 3
check "Don't keep activities: home intact" same_home
sh settings put global always_finish_activities "${DKA/null/0}"

# Reinstall over itself (data kept).
if [[ -f $APK ]]; then
  adb install -r "$APK" >/dev/null 2>&1 && ok "reinstall -r" || bad "reinstall -r" "install failed"
  home; wait_s 4
  check "reinstall: home intact" same_home
else
  bad "reinstall -r" "no APK at $APK"
fi

# Workspace switch never sets the system wallpaper.
W0=$(wp_id)
tap_label "Command bar"; wait_s 1; type_text ">ws "; wait_s 1.2; shot c03-ws-palette
home; wait_s 1.5
W1=$(wp_id)
check "system wallpaper id unchanged by HOME/workspace ($W0)" test "$W0" = "$W1"

# Memory after the session.
sh dumpsys meminfo "$PKG" | grep -E "TOTAL PSS|TOTAL RSS|Native Heap|Graphics" > "$OUT/meminfo.txt"
pss=$(grep -m1 -oE "TOTAL PSS: +[0-9]+" "$OUT/meminfo.txt" | grep -oE "[0-9]+$")
echo "PSS ${pss:-?} kB" ; check "meminfo readable" test -n "${pss:-}"

check "batch C: no crash overall" no_crash
summary
