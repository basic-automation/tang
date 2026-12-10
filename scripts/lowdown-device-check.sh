#!/usr/bin/env bash
# Phase 9 Lowdown device turn on the shared 10a (phone sharing protocol): back up, install the
# given APK, check the open Lowdown items, restore, reinstall the owner's build, fix the appop.
#   scripts/lowdown-device-check.sh MY_APK RESTORE_APK
# Checks: rank log lines on resume; no LowdownReminder alarm while reminders are off; Day sheet
# frame check (frame-check.sh tap on the brief). Everything else is restored byte for byte.
set -uo pipefail
cd "$(dirname "$0")/.."
MY=${1:?apk to test}; BACK=${2:?apk to reinstall after}
PKG=dev.physics515.tang; A="adb shell run-as $PKG"
B=$(mktemp -d /tmp/lowdown-check.XXXX); FC=$(mktemp -d /tmp/lowdown-fc.XXXX); echo "backup: $B"
for f in $($A ls files | tr -d '\r'); do case $f in *.toml|emboss) adb exec-out run-as $PKG cat files/$f > "$B/$f";; esac; done
adb install -r "$MY" | tail -1
adb shell input keyevent HOME; sleep 4
echo "== rank log"; $A grep rank: files/lowdown-log.csv | tail -3
echo "== reminder alarms while off (want 0)"; adb shell dumpsys alarm | grep -c LowdownReminder || true
echo "== Day sheet frames"; OUT=$FC REPS=6 scripts/frame-check.sh tap 400 375 | tail -3
$A rm -f files/lowdown-mutes.txt
adb install -r "$BACK" | tail -1
for f in "$B"/*.toml "$B"/emboss; do n=$(basename "$f"); adb exec-out run-as $PKG cat files/$n | cmp -s - "$f" && echo "$n same" || { echo "$n DIFF, restoring"; adb push "$f" /data/local/tmp/$n >/dev/null; $A cp /data/local/tmp/$n files/$n; adb shell rm /data/local/tmp/$n; }; done
# Design's rule: emboss is always "paper" after a turn, whatever the backup says.
printf paper | adb shell "run-as $PKG sh -c 'cat > files/emboss'"; echo "emboss: $($A cat files/emboss)"
adb shell appops set $PKG MANAGE_EXTERNAL_STORAGE allow
adb shell appops get $PKG MANAGE_EXTERNAL_STORAGE
