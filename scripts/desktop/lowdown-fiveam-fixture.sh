#!/usr/bin/env bash
# Writes DIR/lowdown.txt for regress-lowdown-fiveam.toml:
# at 06:00, three events at 08:00, 09:00, 10:00 (all >60 min away, no "soon")
# → DayBrief "3 thangs today, first at 08:00".
set -euo pipefail
D=${1:?data dir}; mkdir -p "$D"
N=$(($(date +%s)*1000)); H=3600000
BASE=$(( N / 86400000 * 86400000 + 6*H )) # 06:00 today
cat > "$D/lowdown.txt" <<LOWDOWNFILE
now	${BASE}	0
date	Mon, Dec 1
dshort	Mon 1
dlong	Monday, December 1st
cal	1
event	1	Morning run	$((BASE + 2*H))	08:00 – 09:00		dev-1	0	$((BASE + 3*H))	1	3355443
event	2	Standup	$((BASE + 3*H))	09:00 – 09:30	Room 4	dev-1	0	$((BASE + 3*H + 1800000))	1	16711680
event	3	Design review	$((BASE + 4*H))	10:00 – 11:00	Room 2	dev-1	0	$((BASE + 5*H))	1	255
LOWDOWNFILE