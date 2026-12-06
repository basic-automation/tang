#!/usr/bin/env bash
# Phase 6 exit test on a phone in daily use (no idle day needed).
#
#   scripts/lowdown-battery.sh start   mark the start (stored on the phone)
#   scripts/lowdown-battery.sh report  summary since the mark
#
# Two sources:
#  1. Tang's own lowdown log (files/lowdown-log.csv: unix_ms,screen_on,event)
#     — every lowdown receiver, calendar change, weather job and fetch, with
#     the screen state at that moment.
#  2. Android's batterystats for Tang since the last full charge
#     (--charged): wakeup alarms, wake locks and jobs, with constraints.
# Pass: no lowdown/receiver events with the screen off, 0 Tang wakeup alarms,
# 0 Tang partial wake locks of its own, and weather jobs only while charging.
set -euo pipefail
PKG=dev.physics515.tang
adb_() { adb "$@"; }

case "${1:-}" in
  start)
    now=$(date +%s%3N)
    adb_ shell "run-as $PKG sh -c 'echo $now > files/lowdown-log.start'"
    echo "Marked start at $(date -d @"${now:0:10}"). Use the phone normally; run '$0 report' later."
    ;;
  report)
    start=$(adb_ shell "run-as $PKG cat files/lowdown-log.start" 2>/dev/null | tr -d '\r' || true)
    [[ -n $start ]] || { echo "no start mark; run '$0 start' first" >&2; exit 1; }
    log=$(adb_ shell "run-as $PKG cat files/lowdown-log.csv" 2>/dev/null | tr -d '\r' || true)
    hours=$(( ( $(date +%s%3N) - start ) / 3600000 ))
    echo "== Tang lowdown log since $(date -d @"${start:0:10}") (~${hours} h)"
    awk -F, -v s="$start" '$1 >= s { n++; if ($2 == 0) { off++; offe[$3]++ } else on[$3]++ }
      END {
        printf "events: %d total, %d with the screen off\n", n, off
        for (e in on) printf "  screen on : %-45s %d\n", e, on[e]
        for (e in offe) printf "  SCREEN OFF: %-45s %d\n", e, offe[e]
      }' <<<"$log"
    # Weather fetches with the screen off are allowed only from the job
    # (charging + unmetered). watch-on/off are only (un)registering, which can
    # land on either side of a screen toggle; receiver work (rx:, calendar-)
    # with the screen off is what fails.
    bad=$(awk -F, -v s="$start" '$1 >= s && $2 == 0 && $3 !~ /^(job-start|weather-fetch-|watch-o)/' <<<"$log" | wc -l)

    echo
    echo "== batterystats --charged for $PKG"
    # The package filter still prints system uids (DeviceIdleController etc.);
    # keep only Tang's own uid section (u0aNNN:).
    uid=$(adb_ shell pm list packages -U "$PKG" | grep -oE "uid:[0-9]+" | cut -d: -f2)
    bs=$(adb_ shell dumpsys batterystats --charged "$PKG" | awk -v T="  u0a$((uid - 10000)):" \
      'index($0, T) == 1 { f = 1; next } f && /^  [^ ]/ { f = 0 } f')
    grep -E "Wakeup alarm|Wake lock|Job |\*job\*|Background for" <<<"$bs" | sed 's/^ */  /' | head -40 || true
    # *job.deadline* is JobScheduler's alarm for a periodic job's deadline
    # (SmartJob, hourly, battery-not-low), not one Tang sets: reported, not failed.
    wake=$(grep -oE "Wakeup alarm \*walarm\*:[^:]*: [0-9]+" <<<"$bs" | { grep -v "job.deadline" || true; } | awk '{s+=$NF} END {print s+0}')
    jd=$( { grep -oE "Wakeup alarm \*walarm\*:\*job.deadline\*: [0-9]+" <<<"$bs" || true; } | awk '{s+=$NF} END {print s+0}')
    echo "JobScheduler deadline wakeups (periodic jobs): $jd"

    echo
    if (( bad == 0 && wake == 0 )); then
      echo "PASS: no lowdown work with the screen off, 0 Tang wakeup alarms"
    else
      echo "CHECK: $bad screen-off lowdown events, $wake Tang wakeup alarms (see above)"
    fi
    echo "Weather job runs must show charging + unmetered: dumpsys jobscheduler | grep -A20 WeatherJob"
    ;;
  *)
    echo "usage: $0 start|report" >&2; exit 2 ;;
esac
