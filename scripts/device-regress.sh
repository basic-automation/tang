#!/usr/bin/env bash
# Automated part of the Phase 8 regression suite on a connected phone
# (ROADMAP "Regression suite"). Drives dev.physics515.tang with adb input and
# uiautomator, checks what adb can verify, prints PASS/FAIL per check and a
# summary. Checks that need a person (permission dialogs, pickers, the
# system wallpaper, test APKs) are not here; the report lists them as manual.
#
#   scripts/device-regress.sh [OUT_DIR]
#
# Follow the phone-sharing protocol first. Backs up Tang's files and puts
# them back at the end; never touches other packages.
set -uo pipefail
PKG=dev.physics515.tang
OUT="${1:-/tmp/tang-regress-$(date +%H%M%S)}"
mkdir -p "$OUT"
pass=0; fail=0; results=()
ok()   { pass=$((pass+1)); results+=("PASS  $1"); echo "PASS  $1"; }
bad()  { fail=$((fail+1)); results+=("FAIL  $1 — $2"); echo "FAIL  $1 — $2"; }
check(){ local name=$1; shift; if "$@"; then ok "$name"; else bad "$name" "${WHY:-}"; fi; WHY=; }
sh()   { adb shell "$@"; }
wait_s(){ sh sleep "$1"; }

dump() { sh uiautomator dump /sdcard/ui.xml >/dev/null 2>&1; adb pull -q /sdcard/ui.xml "$OUT/ui.xml"; sh rm -f /sdcard/ui.xml; }
# Centre of the first node whose content-desc contains $1 (case-insensitive).
find_node() { python3 - "$OUT/ui.xml" "$1" <<'EOF'
import re,sys,xml.etree.ElementTree as ET
want=sys.argv[2].lower()
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    d=(n.get('content-desc') or n.get('text') or '').lower()
    if want in d and n.get('package')=='dev.physics515.tang':
        l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds'))); print((l+r)//2,(t+b)//2); break
EOF
}
on_screen() { dump; [[ -n $(find_node "$1") ]] || { WHY="\"$1\" not on screen"; return 1; }; }
not_on_screen() { dump; [[ -z $(find_node "$1") ]] || { WHY="\"$1\" still on screen"; return 1; }; }
tap_label() { dump; local p; p=$(find_node "$1"); [[ -n $p ]] || { WHY="no \"$1\" to tap"; return 1; }; sh input tap $p; }
home() { sh input keyevent KEYCODE_HOME; wait_s 1; }
# `input text` runs in the device shell: quote it there, spaces as %s.
type_text() { local t=${1// /%s}; adb shell "input text '$t'"; }
clear_field() { sh input keyevent --longpress KEYCODE_DEL >/dev/null 2>&1; for _ in $(seq 30); do sh input keyevent KEYCODE_DEL; done; }
swipe_up() { sh "input motionevent DOWN 540 1500; for y in 1440 1380 1320 1260 1200 1140 1080 1020 960 900 840 780 720 660 600; do input motionevent MOVE 540 \$y; done; input motionevent UP 540 600"; }
long_press_at() { sh input swipe "$1" "$2" "$1" "$2" 800; }
no_crash() { local n; n=$(adb logcat -d | grep -cE "FATAL EXCEPTION.*|Process: $PKG|tang.*panicked|crash-loop guard"); [[ $n == 0 ]] || { WHY="$n crash lines"; return 1; }; }
logs_have() { adb logcat -d | grep -q "$1" || { WHY="log lacks \"$1\""; return 1; }; }
shot() { adb exec-out screencap -p > "$OUT/$1.png"; }

# ---------- backup ----------
adb exec-out run-as $PKG tar cf - files > "$OUT/files-backup.tar" 2>/dev/null
[[ -s $OUT/files-backup.tar ]] || { echo "backup failed; stopping" >&2; exit 1; }
adb logcat -c
home

# ---------- setup & safety ----------
check "adb sees the phone as a device" bash -c '[[ $(adb get-state 2>/dev/null) == device ]]'
check "Tang holds the home role" bash -c "adb shell cmd role get-role-holders android.app.role.HOME | grep -q $PKG"
check "Home key lands on Tang" bash -c "adb shell dumpsys activity activities | grep -m1 'topResumedActivity' | grep -q $PKG"

# ---------- home / search ----------
home
check "command bar present" on_screen "Do that thang"
tap_label "Do that thang"; wait_s 1
type_text "sett"; wait_s 1.5
on_screen "Settings" || wait_s 1.5   # first query after a fresh install can land before the app index
shot search-sett
check "fuzzy search finds Settings" on_screen "Settings"
clear_field; type_text "zzqxv"; wait_s 1.2
check "no-match query shows no app rows" not_on_screen "Settings"
clear_field; home
check "Home clears the query" bash -c '! adb shell uiautomator dump /sdcard/u.xml >/dev/null 2>&1 || ! adb shell cat /sdcard/u.xml | grep -q "zzqxv"'

# T9: switch to keypad, type 7388 (sett)
tap_label "Do that thang"; wait_s 1
tap_label "Switch to number keypad"; wait_s 0.8
type_text "7388"; wait_s 1.5; shot search-t9
check "T9 7388 finds Settings" on_screen "Settings"
clear_field
tap_label "Switch to letter keyboard"; wait_s 0.5
home

# command palette
tap_label "Do that thang"; wait_s 1
type_text ">settings dock"; wait_s 1.2; shot palette
check ">settings dock offers the Tang section" on_screen "DOCK"
clear_field; type_text ">zzz"; wait_s 1
check ">zzz says No command" on_screen "No command"
clear_field; home

# ---------- double-tap on the caret handle selects a word (29bfd88) ----------
# The first tap puts the caret handle right under the text; the second tap of a
# double-tap lands on it and must select the word, not start a handle drag.
home; tap_label "Command bar"; wait_s 1; type_text "hello world"; wait_s 1
# Web suggestions land a moment after typing and redraw the tree: dump until the bar shows.
for _ in 1 2 3 4; do dump; grep -q -E 'Command bar, hello world|Switch to number keypad' "$OUT/ui.xml" && break; wait_s 0.8; done
bar=$(python3 - "$OUT/ui.xml" <<'PY'
import re,sys,xml.etree.ElementTree as ET
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    d=n.get('content-desc') or ''
    if n.get('package')!='dev.physics515.tang': continue
    l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds')))
    # The bar's own node can drop out while results redraw; the T9 switch sits
    # inside the bar on the same text line, so its centre gives the same y.
    if d.startswith('Command bar'): print(l+120,(t+b)//2-5); break
    if d=='Switch to number keypad': print(130,(t+b)//2); break
PY
)
if [[ -n $bar ]]; then
  read -r wx wy <<<"$bar"
  sh "input tap $wx $wy; input tap $((wx-2)) $((wy+37))"; wait_s 1.2; shot caret-double-tap
  check "double-tap on the caret handle opens the selection menu" on_screen "Select all"
  check "selection menu buttons are labelled (Copy)" on_screen "Copy"
else
  bad "double-tap on the caret handle" "no Command bar node"
fi
clear_field; home

# ---------- drawer ----------
swipe_up; wait_s 1.5
on_screen "Filter apps" || { home; wait_s 1; swipe_up; wait_s 1.5; }
shot drawer
check "swipe up opens the drawer (Filter apps)" on_screen "Filter apps"
check "drawer A–Z rail present" on_screen "Jump to"
sh input keyevent KEYCODE_BACK; wait_s 1
check "Back closes the drawer" not_on_screen "Filter apps"

# ---------- home menu & settings ----------
home; long_press_at 540 1500; wait_s 1.2; shot home-menu
check "long-press empty home opens the home menu" on_screen "Settings"
tap_label "Settings"; wait_s 1.2; shot settings
check "settings screen opens" on_screen "Search settings"
tap_label "Search settings"; wait_s 0.8; type_text "haptics"; wait_s 1
check "settings search finds Haptics" on_screen "Haptics"
sh input keyevent KEYCODE_BACK; wait_s 0.5; sh input keyevent KEYCODE_BACK; wait_s 1
check "Back leaves settings" not_on_screen "Search settings"

# ---------- app popup ----------
home; dump
first_icon=$(python3 - "$OUT/ui.xml" <<'EOF'
import re,sys,xml.etree.ElementTree as ET
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    d=n.get('content-desc') or ''
    if n.get('package')=='dev.physics515.tang' and n.get('long-clickable')=='true' and d and 'Find a' not in d and not d.startswith('Folder'):
        l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds')))
        # App tiles are square; the Lowdown lines are long-clickable but wide.
        if b-t > 60 and t > 300 and abs((r-l)-(b-t)) < 24: print((l+r)//2,(t+b)//2); break
EOF
)
if [[ -n $first_icon ]]; then
  long_press_at $first_icon; wait_s 1.2; shot popup
  check "icon long-press opens the popup (Actions tab)" on_screen "Actions, tab"
  tap_label "Permissions, tab"; wait_s 0.8
  check "Permissions tab switches" on_screen "Permissions, tab"
  sh input keyevent KEYCODE_BACK; wait_s 1
  check "Back closes the popup" not_on_screen "Actions, tab"
else
  bad "icon long-press opens the popup" "no app icon found on home"
fi

# ---------- Widgets labels (12a611c) ----------
home; long_press_at 540 1500; wait_s 1.2
if tap_label "Widgets"; then
  wait_s 1.5; dump; shot widget-gang
  check "Widgets: every clickable row and Back labelled" python3 - "$OUT/ui.xml" <<'PY'
import sys,xml.etree.ElementTree as ET
nodes=[n for n in ET.parse(sys.argv[1]).getroot().iter('node') if n.get('package')=='dev.physics515.tang']
bad=[n for n in nodes if n.get('clickable')=='true' and not (n.get('content-desc') or n.get('text'))]
sys.exit(1 if bad or not nodes else 0)
PY
  check "Widgets: no package ids as headers" python3 - "$OUT/ui.xml" <<'PY'
import re,sys,xml.etree.ElementTree as ET
d=[(n.get('content-desc') or '') for n in ET.parse(sys.argv[1]).getroot().iter('node')]
sys.exit(1 if any(re.fullmatch(r'[a-z]+(\.[a-z0-9_]+){2,}', x) for x in d) else 0)
PY
  sh input keyevent KEYCODE_BACK; wait_s 1
else
  bad "Widgets opens" "no Widgets row"
fi

# ---------- workspace rename sheet (2304257; RefCell panic 18df6f4) ----------
# Rename opens the Rename workspace sheet: scrim / Back cancels (old name kept),
# Rename / the ✓ key saves. The name is read back from layout.toml.
ws_name() { adb exec-out run-as $PKG cat files/layout.toml | python3 -c '
import sys,tomllib
print(next((w["name"] for w in tomllib.loads(sys.stdin.read()).get("workspace",[]) if w["id"]=="home"),""))'; }
ime_hidden() { sh dumpsys input_method | grep -q "mInputShown=false" || { WHY="keyboard still up"; return 1; }; }
name_is() { local n; n=$(ws_name); [[ $n == "$1" ]] || { WHY="name is \"$n\", want \"$1\""; return 1; }; }
open_rename() { tap_label "More options for $1" && wait_s 1 && tap_label "Rename" && wait_s 1.2 && on_screen "Rename workspace"; }
home; long_press_at 540 1500; wait_s 1.2
if tap_label "Edit workspaces"; then
  wait_s 1.5; shot workspaces
  WS0=$(ws_name)
  if open_rename "$WS0"; then
    shot rename-sheet
    # Cancel by scrim: type, tap above the sheet.
    clear_field; type_text "Zzcancel"; wait_s 0.5
    sh input tap 540 300; wait_s 1.5
    check "rename sheet: scrim closes it" not_on_screen "Rename workspace"
    check "rename sheet: scrim closes the keyboard" ime_hidden
    check "rename sheet: scrim keeps the old name ($WS0)" name_is "$WS0"
    check "rename sheet: scrim, no crash (RefCell)" no_crash
    # Cancel by Back.
    if open_rename "$WS0"; then
      clear_field; type_text "Zzback"; wait_s 0.5
      sh input keyevent KEYCODE_BACK; wait_s 0.6
      on_screen "Rename workspace" && { sh input keyevent KEYCODE_BACK; wait_s 1.2; }  # first Back may only drop the keyboard
      check "rename sheet: Back closes it" not_on_screen "Rename workspace"
      check "rename sheet: Back keeps the old name" name_is "$WS0"
    else bad "rename sheet reopens" "${WHY:-}"; fi
    # Save with the ✓ key.
    if open_rename "$WS0"; then
      clear_field; type_text "Tangtest"; wait_s 0.5
      sh input keyevent KEYCODE_ENTER; wait_s 1.5
      check "rename sheet: ✓ key saves" name_is "Tangtest"
      check "rename sheet: ✓ key closes it" not_on_screen "Rename workspace"
    else bad "rename sheet reopens for ✓" "${WHY:-}"; fi
    # Save with the Rename button, back to the original name.
    if open_rename "Tangtest"; then
      clear_field; type_text "$WS0"; wait_s 0.5
      tap_label "Rename"; wait_s 1.5
      check "rename sheet: Rename button saves ($WS0 again)" name_is "$WS0"
    else bad "rename sheet reopens for Rename" "${WHY:-}"; fi
    check "rename sheet: no crash overall" no_crash
  else
    bad "Rename workspace sheet opens" "${WHY:-no Rename control}"
  fi
  home
else
  bad "Edit workspaces opens" "no row"
fi

# ---------- widget edit: diagonal move, added page survives (2026-11-30 fixes) ----------
# Needs an app widget on the home page; the files restore at the end undoes both.
widget_xy=$(adb exec-out run-as $PKG cat files/layout.toml | python3 -c '
import sys,tomllib
d=tomllib.loads(sys.stdin.read())
ws=[w for w in d.get("widget",[]) if not str(w.get("provider","")).startswith("tang:") and w.get("at") and w.get("page","home")=="home"]
print(f"{ws[0][\"id\"]} {ws[0][\"at\"][\"row\"]} {ws[0][\"at\"][\"col\"]}" if ws else "")' 2>/dev/null)
if [[ -n $widget_xy ]]; then
  read -r wid wrow wcol <<<"$widget_xy"
  home; dump
  wpos=$(python3 - "$OUT/ui.xml" <<'PY'
import re,sys,xml.etree.ElementTree as ET
# The hosted widget is a non-Tang view (its package) under the SurfaceView: pick
# the biggest clickable non-Tang node below the status bar.
best=None
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    if n.get('package') in ('dev.physics515.tang','com.android.systemui'): continue
    l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds')))
    if t>200 and (r-l)*(b-t)>(best[0] if best else 0): best=((r-l)*(b-t),(l+r)//2,(t+b)//2)
print(f"{best[1]} {best[2]}" if best else "")
PY
)
  if [[ -n $wpos ]]; then
    read -r wx wy <<<"$wpos"
    long_press_at $wx $wy; wait_s 1.2
    check "widget long-press opens edit mode" on_screen "Done"
    sh "input motionevent DOWN $wx $wy; for i in 1 2 3 4 5 6 7 8 9 10; do input motionevent MOVE \$(($wx+i*15)) \$(($wy-i*25)); done; input motionevent UP \$(($wx+150)) \$(($wy-250))"; wait_s 2
    now=$(adb exec-out run-as $PKG cat files/layout.toml | python3 -c "import sys,tomllib; w=[w for w in tomllib.loads(sys.stdin.read())['widget'] if w['id']==$wid][0]; print(w['at']['row'], w['at']['col'])")
    check "diagonal drag moves the widget in both axes" bash -c "read r c <<<'$now'; [[ \$r != $wrow && \$c != $wcol ]]"
    tap_label "Done"; wait_s 1
    # Added page survives a later widget edit.
    before=$(adb exec-out run-as $PKG cat files/layout.toml | grep -c '^kind = "grid"')
    home; long_press_at 540 1500; wait_s 1.2
    if tap_label "Edit pages"; then
      wait_s 1.2; tap_label "Add page"; wait_s 1; tap_label "Icon grid"; wait_s 1.2
      sh input keyevent KEYCODE_BACK; wait_s 0.6; sh input keyevent KEYCODE_BACK; wait_s 1
      home; long_press_at $wx $wy; wait_s 1.2; tap_label "Done"; wait_s 1.5
      after=$(adb exec-out run-as $PKG cat files/layout.toml | grep -c '^kind = "grid"')
      check "a page added in Edit pages survives a widget edit" bash -c "[[ $after -gt $before ]]"
    else
      bad "Edit pages opens" "no row"
    fi
  else
    bad "widget found on screen" "no widget node"
  fi
else
  echo "SKIP  widget edit checks (no app widget on home)"
fi

# ---------- a11y tree sanity (home) ----------
home; dump
check "every clickable home node has a label" python3 - "$OUT/ui.xml" <<'EOF'
import sys,xml.etree.ElementTree as ET
bad=[n for n in ET.parse(sys.argv[1]).getroot().iter('node') if n.get('package')=='dev.physics515.tang' and n.get('clickable')=='true' and not (n.get('content-desc') or n.get('text'))]
sys.exit(1 if bad else 0)
EOF

# ---------- robustness ----------
sh am force-stop $PKG; wait_s 4
check "home relaunches after force-stop" bash -c "[[ -n \$(adb shell pidof $PKG) ]]"
check "layout survives restart (command bar back)" on_screen "Do that thang"
check "no crashes or panics during the run" no_crash

# ---------- restore ----------
sh am force-stop $PKG
adb exec-in run-as $PKG tar xf - < "$OUT/files-backup.tar" 2>/dev/null || adb shell "run-as $PKG tar xf -" < "$OUT/files-backup.tar"
sh am start -n $PKG/.LauncherActivity >/dev/null 2>&1
echo
echo "== $pass passed, $fail failed (screens and dumps in $OUT)"
printf '%s\n' "${results[@]}" > "$OUT/results.txt"
[[ $fail == 0 ]]
