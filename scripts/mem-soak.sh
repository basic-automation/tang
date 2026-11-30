#!/usr/bin/env bash
# Phase 8 memory gate: "no growth over 1 h of workspace / −1 switching".
# Swipes between home pages (and onto the −1 page when there is one) on a
# loop, and samples Tang's PSS / native / graphics once a minute into a CSV.
#
#   scripts/mem-soak.sh [MINUTES=60] [OUT=/tmp/tang-mem-soak.csv]
#
# Ties up the phone for the whole run: follow the phone-sharing protocol and
# ask the owner first. Touches nothing but swipes and dumpsys.
set -uo pipefail
PKG=dev.physics515.tang
MIN="${1:-60}"
OUT="${2:-/tmp/tang-mem-soak.csv}"
swipe() { adb shell "input motionevent DOWN $1 1300; for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do input motionevent MOVE \$(($1 + ($2 - $1) * i / 15)) 1300; done; input motionevent UP $2 1300"; }
sample() {
  local m; m=$(adb shell dumpsys meminfo $PKG)
  local pss unk gl egl
  pss=$(awk '/TOTAL PSS:/{print $3; exit}' <<<"$m")
  unk=$(awk '/^ +Unknown /{print $2; exit}' <<<"$m")
  gl=$(awk '/GL mtrack/{print $3; exit}' <<<"$m")
  egl=$(awk '/EGL mtrack/{print $3; exit}' <<<"$m")
  echo "$(date +%s),$pss,$unk,$gl,$egl" | tee -a "$OUT"
}
echo "epoch,pss_kb,unknown_kb,gl_kb,egl_kb" > "$OUT"
adb shell input keyevent KEYCODE_HOME; adb shell sleep 2
sample
end=$(( $(date +%s) + MIN * 60 ))
while (( $(date +%s) < end )); do
  next=$(( $(date +%s) + 60 ))
  while (( $(date +%s) < next )); do
    swipe 300 900; adb shell sleep 1   # toward the left page (−1 / feed when present)
    swipe 900 300; adb shell sleep 1   # back
    swipe 900 300; adb shell sleep 1   # toward the right page
    swipe 300 900; adb shell sleep 1   # back
  done
  sample
done
adb shell input keyevent KEYCODE_HOME
python3 - "$OUT" <<'EOF'
import csv,sys
rows=list(csv.DictReader(open(sys.argv[1])))
first,last=int(rows[1]["pss_kb"]),int(rows[-1]["pss_kb"])  # skip the pre-swipe sample
peak=max(int(r["pss_kb"]) for r in rows)
print(f"PSS first {first/1024:.1f} MB, last {last/1024:.1f} MB, peak {peak/1024:.1f} MB, growth {(last-first)/1024:+.1f} MB over {len(rows)-1} min")
EOF
