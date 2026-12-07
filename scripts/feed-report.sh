#!/usr/bin/env bash
# Phase 7 exit tests on a phone in daily use.
#
#   scripts/feed-report.sh start    mark the start (stored on the phone)
#   scripts/feed-report.sh report   evaluate every exit test since the mark
#
# Source: Tang's feed log (files/feed-log.csv: unix_ms,src,event,a,b,c,…; see
# crates/feed/src/flog.rs) plus feeds.toml and Android's batterystats.
#   1. Week of reading   ≥ 7 distinct days with an article read, ≥ 20 feeds subscribed
#   2. Battery           every job ran with charging=1 unmetered=1; 0 Tang wakeup alarms
#   3. Speed             −1 page open p95 < 150 ms (opens with ≥ 500 items); scroll ≥ 60 fps median
#   4. Network           feed requests only to subscribed hosts (or user-typed discovery);
#                        list-host requests only while the Browse lists sheet was open
#   5. OPML              an import of ≥ 100 feeds logged, then a refresh, with no crash-loop fallback
set -euo pipefail
PKG=dev.physics515.tang
pull() { adb shell "run-as $PKG cat files/$1" 2>/dev/null | tr -d '\r' || true; }

case "${1:-}" in
  start)
    now=$(date +%s%3N)
    adb shell "run-as $PKG sh -c 'echo $now > files/feed-log.start'"
    echo "Marked start at $(date -d @"${now:0:10}"). Read from the −1 page for a week; run '$0 report' any time."
    ;;
  report)
    start=$(pull feed-log.start)
    [[ -n $start ]] || { echo "no start mark; run '$0 start' first" >&2; exit 1; }
    log=$(pull feed-log.csv | awk -F, -v s="$start" '$1 >= s')
    subs=$(pull feed/feeds.toml | sed -n 's/^url = "\(.*\)"/\1/p' | awk -F/ '{print tolower($3)}' | sort -u)
    nsubs=$(grep -c . <<<"$subs" || true)
    days=$(( ( $(date +%s%3N) - start ) / 86400000 ))
    echo "== Tang feed log since $(date -d @"${start:0:10}") (~${days} d), $(grep -c . <<<"$log" || true) events, $nsubs feeds"
    fails=0
    verdict() { if [[ $1 == ok ]]; then echo "  PASS  $2"; else echo "  ----  $2"; fails=$((fails + 1)); fi; }

    echo; echo "1. Week of reading"
    readdays=$(awk -F, '$3 == "read" { print strftime("%F", int($1 / 1000)) }' <<<"$log" | sort -u | wc -l)
    reads=$(awk -F, '$3 == "read"' <<<"$log" | wc -l)
    maxfeeds=$(awk -F, '$3 == "open" && $6 > m { m = $6 } END { print m + 0 }' <<<"$log")
    echo "  $reads articles read on $readdays distinct days; up to $maxfeeds feeds subscribed"
    [[ $readdays -ge 7 && $maxfeeds -ge 20 ]] && verdict ok "7 reading days, ≥ 20 feeds" || verdict no "need ≥ 7 reading days and ≥ 20 feeds"

    echo; echo "2. Battery"
    jobs=$(awk -F, '$3 == "job" && $4 == "start"' <<<"$log")
    njobs=$(grep -c . <<<"$jobs" || true)
    badjobs=$(awk -F, '$6 != "1" || $7 != "1"' <<<"$jobs" | grep -c . || true)
    screenjobs=$(awk -F, '$5 == "1"' <<<"$jobs" | grep -c . || true)
    echo "  $njobs job runs, $badjobs not on charging + unmetered, $screenjobs with the screen on"
    # The package filter still prints system uids; keep Tang's own section. A
    # *job.deadline* wakeup is JobScheduler's (periodic SmartJob), not Tang's.
    uid=$(adb shell pm list packages -U "$PKG" | grep -oE "uid:[0-9]+" | cut -d: -f2)
    bs=$(adb shell dumpsys batterystats --charged "$PKG" 2>/dev/null | awk -v T="  u0a$((uid - 10000)):" \
      'index($0, T) == 1 { f = 1; next } f && /^  [^ ]/ { f = 0 } f' || true)
    wake=$( { grep -oE "Wakeup alarm \*walarm\*:[^:]*: [0-9]+" <<<"$bs" | grep -v "job.deadline" || true; } | awk '{s+=$NF} END {print s+0}')
    echo "  batterystats --charged: $wake Tang wakeup alarms"
    grep -E "FeedJob|Wake lock" <<<"$bs" | sed 's/^ */    /' | head -8 || true
    [[ $badjobs -eq 0 && $wake -eq 0 ]] && verdict ok "background work only on charging + unmetered, 0 wakeup alarms" || verdict no "see above"

    echo; echo "3. Speed"
    awk -F, '$3 == "open" { print $4, $5 }' <<<"$log" | sort -n > /tmp/feed-opens.$$ || true
    nopen=$(wc -l < /tmp/feed-opens.$$)
    big=$(awk '$2 >= 500 { print $1 }' /tmp/feed-opens.$$ | sort -n)
    nbig=$(grep -c . <<<"$big" || true)
    pct() { awk -v p="$1" '{ a[NR] = $1 } END { if (NR) print a[int((NR - 1) * p) + 1]; else print "-" }'; }
    echo "  $nopen opens: p50 $(cut -d' ' -f1 /tmp/feed-opens.$$ | pct 0.5) ms, p95 $(cut -d' ' -f1 /tmp/feed-opens.$$ | pct 0.95) ms, max items $(awk '$2 > m { m = $2 } END { print m + 0 }' /tmp/feed-opens.$$)"
    rm -f /tmp/feed-opens.$$
    p95big=$( [[ $nbig -gt 0 ]] && pct 0.95 <<<"$big" || echo -)
    echo "  opens with ≥ 500 items: $nbig, p95 $p95big ms"
    fps=$(awk -F, '$3 == "frames" { print $6 }' <<<"$log" | sort -n)
    nfps=$(grep -c . <<<"$fps" || true)
    medfps=$( [[ $nfps -gt 0 ]] && pct 0.5 <<<"$fps" || echo -)
    echo "  $nfps scroll gestures: median $medfps fps, p10 $( [[ $nfps -gt 0 ]] && pct 0.1 <<<"$fps" || echo -) fps"
    [[ $nbig -gt 0 && $p95big -lt 150 && $nfps -gt 0 && $medfps -ge 60 ]] && verdict ok "opens < 150 ms with 500 items, scrolling ≥ 60 fps" || verdict no "need opens with ≥ 500 items under 150 ms and ≥ 60 fps scrolling"

    echo; echo "4. Network"
    echo "  hosts by request kind:"
    awk -F, '$3 == "net" { k[$5 " " $4]++ } END { for (x in k) printf "    %-10s %-40s %d\n", substr(x, 1, index(x, " ") - 1), substr(x, index(x, " ") + 1), k[x] }' <<<"$log" | sort
    strayfeed=$(awk -F, '$3 == "net" && $5 == "feed" { print $4 }' <<<"$log" | sort -u | grep -vxF -f <(printf '%s\n' "$subs" "") || true)
    straylist=$(awk -F, '$3 == "browse" { open = ($4 == "open") } $3 == "net" && $5 == "list" && !(open && $2 == "ui") { print $4 }' <<<"$log" | sort -u)
    [[ -n $strayfeed ]] && echo "  feed requests to unsubscribed hosts: $strayfeed"
    [[ -n $straylist ]] && echo "  list requests outside Browse lists: $straylist"
    [[ -z $strayfeed && -z $straylist ]] && verdict ok "only subscribed feed hosts, article/thumbnail hosts on open, list hosts while browsing" || verdict no "stray requests above"

    echo; echo "5. OPML"
    awk -F, '$3 ~ /^import/ { printf "  %s %s %s %s ms\n", strftime("%F %T", int($1 / 1000)), $3, $4 " feeds, " $5 " added,", $6 }' <<<"$log"
    imp=$(awk -F, '$3 == "import" && $4 >= 100' <<<"$log" | grep -c . || true)
    impt=$(awk -F, '$3 == "import" && $4 >= 100 { t = $1 } END { print t + 0 }' <<<"$log")
    after=$(awk -F, -v t="$impt" '$1 > t && $3 == "refresh"' <<<"$log" | grep -c . || true)
    crash=$(adb logcat -d 2>/dev/null | grep -c "crash-loop guard fallback" || true)
    echo "  imports of ≥ 100 feeds: $imp, refreshes after: $after, crash-loop fallbacks in logcat: $crash"
    [[ $imp -gt 0 && $after -gt 0 && $crash -eq 0 ]] && verdict ok "100-feed OPML imported and fetched" || verdict no "import a ≥ 100-feed OPML (Add → Import OPML), then refresh"

    echo; [[ $fails -eq 0 ]] && echo "ALL PHASE 7 EXIT TESTS PASS" || echo "$fails of 5 not yet passing"
    ;;
  *)
    echo "usage: $0 start|report" >&2; exit 2 ;;
esac
