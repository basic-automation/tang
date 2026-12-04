# Shared helpers for the device regression scripts (sourced). Needs PKG, OUT.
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

# Result rows: (y, label) of Tang nodes whose content-desc/text matches.
rows_y() { python3 - "$OUT/ui.xml" <<'EOF'
import re,sys,xml.etree.ElementTree as ET
for n in ET.parse(sys.argv[1]).getroot().iter('node'):
    if n.get('package')!='dev.physics515.tang' or n.get('clickable')!='true': continue
    d=n.get('content-desc') or n.get('text') or ''
    l,t,r,b=map(int,re.findall(r'\d+',n.get('bounds'))); print(t,b-t,d)
EOF
}
ime_shown() { adb shell dumpsys input_method | grep -q 'mInputShown=true'; }
ime_hidden() { ! ime_shown || { WHY="keyboard still up"; return 1; }; }
summary() { echo "== $pass passed, $fail failed (out: $OUT)"; printf '%s\n' "${results[@]}" > "$OUT/results.txt"; }
