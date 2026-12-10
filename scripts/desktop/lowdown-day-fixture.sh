#!/usr/bin/env bash
# Writes DIR/lowdown.txt for regress-lowdown-day.toml: Standup in 25 min, lunch at +2 h,
# a declined sync at +1 h, an all-day event, and an alarm. Offset -6 h (CST).
set -euo pipefail
D=${1:?data dir}; mkdir -p "$D"
N=$(($(date +%s)*1000)); M=60000; H=3600000
printf 'now\t%s\t-21600\ndate\tThu, Dec 10\ndshort\tThu 10\ndlong\tThursday, December 10th\ncal\t1\nalarm\t%s\t07:00\nevent\t1\tStandup\t%s\t10:00 – 10:15\tRoom 4\tdev-1\t0\t%s\t1\t3355443\nevent\t2\tLunch with Sam\t%s\t12:00 – 13:00\tCafe\tdev-2\t0\t%s\t1\t16711680\nevent\t3\tSkipped sync\t%s\t11:00 – 11:30\t\tdev-1\t0\t%s\t2\t0\nevent\t4\tWater tree\t%s\tAll day\t\tdev-3\t1\t%s\t0\t65280\n' \
  $N $((N+20*H)) $((N+25*M)) $((N+40*M)) $((N+120*M)) $((N+180*M)) $((N+60*M)) $((N+90*M)) $((N-H)) $((N+20*H)) > "$D/lowdown.txt"
printf 'note\t1\tGrab the deck\n' >> "$D/lowdown.txt"
