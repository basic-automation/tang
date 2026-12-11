#!/usr/bin/env bash
# Writes DIR/lowdown.txt for regress-lowdown-eve.toml:
# at 20:30 with no today events, a tomorrow event at 09:00
# → Tomorrow rank: "Day's done — no more thangs", "Tomorrow: Morning standup at 09:00".
set -euo pipefail
D=${1:?data dir}; mkdir -p "$D"
N=$(($(date +%s)*1000)); H=3600000; D86=86400000
# 20:30 today
BASE=$(( N / D86 * D86 + 20*H + 30*60*1000 ))
TOMORROW_START=$(( (BASE + D86) / D86 * D86 + 9*H ))
cat > "$D/lowdown.txt" <<LOWDOWNFILE
now	${BASE}	0
date	Mon, Dec 1
dshort	Mon 1
dlong	Monday, December 1st
cal	1
event	1	Morning standup	${TOMORROW_START}	09:00 – 09:30		dev-1	0	$((TOMORROW_START + 1800000))	1	255
LOWDOWNFILE