#!/usr/bin/env bash
# Writes DIR/lowdown.txt for regress-lowdown-leaveby.toml:
# now at 12:50, event at 13:00 with Room 3B location leave_buffer_min=10
# → LeaveBy rank.
set -euo pipefail
D=${1:?data dir}; mkdir -p "$D"
N=$(($(date +%s)*1000)); H=3600000; M=60000
BASE=$(( N / 86400000 * 86400000 + 12*H + 50*M ))
cat > "$D/lowdown.txt" <<LOWDOWNFILE
now	${BASE}	0
date	Mon, Dec 1
dshort	Mon 1
dlong	Monday, December 1st
cal	1
event	1	Lunch meeting	$((BASE + 10*M))	13:00 – 14:00	Room 3B	dev-1	0	$((BASE + 70*M))	1	255
LOWDOWNFILE