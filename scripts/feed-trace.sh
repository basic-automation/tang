#!/usr/bin/env bash
# Record a Perfetto trace while scrolling the −1 feed page (phone must show the Feed page),
# then summarise Tang's frames: count, janky frames, and per-thread CPU while scrolling.
#   scripts/feed-trace.sh [out.perfetto-trace]
set -euo pipefail
out=${1:-/tmp/feed-scroll.perfetto-trace}
here=$(cd "$(dirname "$0")" && pwd)
adb push "$here/perfetto/feed-scroll.pbtxt" /data/local/tmp/feed-scroll.pbtxt >/dev/null
adb shell 'perfetto --txt -c /data/local/tmp/feed-scroll.pbtxt -o /data/misc/perfetto-traces/feed-scroll.perfetto-trace' >/dev/null 2>&1 &
sleep 2
for i in 1 2 3 4 5 6 7 8; do adb shell input swipe 540 2000 540 500 300; sleep 0.5; done
for i in 1 2 3 4; do adb shell input swipe 540 500 540 2000 300; sleep 0.5; done
wait
adb pull /data/misc/perfetto-traces/feed-scroll.perfetto-trace "$out" >/dev/null
echo "trace: $out"
