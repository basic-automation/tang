#!/bin/sh
# Measure battery cost of a smart-topics embedding pass on the phone, off USB.
#
# Host:   scripts/smart-battery.sh start [rounds]   push + launch on the phone (detached)
#         scripts/smart-battery.sh pull             fetch results after re-plugging
# Phone:  sh /data/local/tmp/smart-battery.sh run [rounds]   (what `start` launches)
#
# What it does on the phone, once it sees the phone is unplugged:
#   each round: 30 s idle baseline, then force SmartJob (7003) and sample until the
#   pass ends. Energy = integral of (voltage x current) at 5 Hz from sysfs; the
#   pass cost is that window minus the baseline power over the same length.
#   The launcher's CPU ticks and the pass's "N embedded" log line are recorded too.
#
# A pass only costs something if articles lack vectors. For a full-size pass
# (up to 2000 articles): after unplugging, Feed settings -> Smart topics ->
# Turn off (twice) -> Download 42 MB. On battery the download does not trigger
# a pass, so round 1 embeds the whole library. Later rounds measure ~empty passes.
# Lock the screen while it runs. The script waits up to 10 min for the unplug.
set -u
PKG=dev.physics515.launcher
DIR=/data/local/tmp/smart-battery
PS=/sys/class/power_supply/battery

host() {
    case "${1:-}" in
    start)
        adb push "$0" /data/local/tmp/smart-battery.sh >/dev/null
        adb shell "rm -rf $DIR; mkdir -p $DIR; setsid nohup sh /data/local/tmp/smart-battery.sh run ${2:-3} >$DIR/out.txt 2>&1 </dev/null &"
        echo "Started. Unplug now, (optionally) toggle smart topics off/on, lock the screen."
        echo "Plug back in when done and run: $0 pull" ;;
    pull)
        adb shell cat $DIR/out.txt ;;
    *) sed -n '2,20p' "$0"; exit 1 ;;
    esac
}

unplugged() { dumpsys battery | grep -qE 'powered: true' && return 1 || return 0; }
pid() { pidof $PKG; }
ticks() { p=$(pid); [ -n "$p" ] && cut -d' ' -f14,15 /proc/$p/stat | awk '{print $1+$2}' || echo 0; }

# sample for $1 seconds (or until $2 file appears and CPU goes quiet); prints "seconds joules"
sample() {
    max=$1 stop=${2:-}
    t0=$(cut -d. -f1 /proc/uptime) quiet=0 last=$(ticks) n=0
    : > $DIR/s.txt
    while :; do
        echo "$(cut -d" " -f1 /proc/uptime) $(cat $PS/voltage_now) $(cat $PS/current_now)" >> $DIR/s.txt
        sleep 0.2
        n=$((n + 1))
        el=$(( $(cut -d. -f1 /proc/uptime) - t0 ))
        [ "$el" -ge "$max" ] && break
        if [ -n "$stop" ] && [ $((n % 5)) -eq 0 ]; then
            cur=$(ticks)
            if [ "$cur" -le $((last + 5)) ]; then quiet=$((quiet + 1)); else quiet=0; fi
            last=$cur
            # pass logged (or no work) and CPU quiet for 3 s, after at least 5 s
            [ "$el" -ge 5 ] && [ "$quiet" -ge 3 ] && break
        fi
    done
    # current_now is uA, negative while discharging; voltage_now is uV
    awk 'NR>1 { dt=$1-pt; e += -pv*pc/1e12*dt; s += dt } { pt=$1; pv=$2; pc=$3 } END { printf "%.2f %.3f\n", s, e }' $DIR/s.txt
}

run() {
    rounds=${1:-3}
    echo "smart-battery: $(date) rounds=$rounds"
    [ -n "${SKIP_UNPLUG:-}" ] || i=0; [ -n "${SKIP_UNPLUG:-}" ] || while ! unplugged; do i=$((i + 1)); [ $i -gt 600 ] && { echo "never unplugged, giving up"; exit 1; }; sleep 1; done
    echo "unplugged at $(date); waiting 60 s to settle (and for any download)"
    [ -n "${SKIP_UNPLUG:-}" ] || sleep 60
    # wait for model files if a re-download is in progress
    i=0; while run-as $PKG ls files/feed/model 2>/dev/null | grep -q part; do i=$((i+1)); [ $i -gt 300 ] && break; sleep 1; done
    run-as $PKG ls files/feed/model >/dev/null 2>&1 || echo "WARNING: model not installed; passes will do nothing"
    echo "round seconds pass_J baseline_W net_J net_mAh cpu_s embedded"
    r=1
    while [ $r -le $rounds ]; do
        set -- $(sample 30); bs=$1 bj=$2
        bw=$(awk -v j="$bj" -v s="$bs" 'BEGIN{printf "%.4f", j/s}')
        if ! dumpsys jobscheduler | grep -q "JOB #.*$PKG/.SmartJob"; then
            echo "SmartJob not scheduled (app was updated/force-stopped?). Open the Feed page once, then rerun."; exit 1
        fi
        logcat -c
        c0=$(ticks)
        cmd jobscheduler run -f $PKG 7003 >/dev/null
        set -- $(sample 240 yes); ps=$1 pj=$2
        c1=$(ticks)
        emb=$(logcat -d | grep -o 'smart pass (hourly): [0-9]* embedded' | grep -o '[0-9]* embedded' | head -1)
        awk -v r=$r -v ps="$ps" -v pj="$pj" -v bw="$bw" -v c="$((c1 - c0))" -v e="${emb:-0 embedded}" -v v="$(cat $PS/voltage_now)" \
            'BEGIN { net = pj - bw*ps; printf "%d %.1f %.2f %.3f %.2f %.3f %.1f %s\n", r, ps, pj, bw, net, net/(v/1e6)/3.6, c/100, e }'
        r=$((r + 1)); sleep 20
    done
    echo "done at $(date); battery $(cat $PS/capacity)%"
}

if [ "${1:-}" = run ]; then mkdir -p $DIR; run "${2:-3}"; else host "$@"; fi
