#!/usr/bin/env bash
# Calendar file import on the shared 10a (phone sharing protocol), in two halves
# around the interactive part (picker taps are driven by hand from screenshots):
#   scripts/ics-import-device-check.sh setup MY_APK      back up, install, seed a test .ics
#   scripts/ics-import-device-check.sh view               "Open with Tang" via a VIEW intent
#   scripts/ics-import-device-check.sh restore BACK_APK   undo everything, reinstall, fix appop
set -uo pipefail
PKG=dev.physics515.tang; A="adb shell run-as $PKG"; B=${B:-/tmp/ics-import-backup}
ICS=/sdcard/Download/tang-test-season.ics
case "${1:-}" in
setup)
  rm -rf "$B"; mkdir -p "$B"
  for f in $($A ls files | tr -d '\r'); do case $f in *.toml|emboss) adb exec-out run-as $PKG cat files/$f > "$B/$f";; esac; done
  $A ls files/calendars 2>/dev/null | tr -d '\r' > "$B/calendars.ls"
  echo "backup: $B ($(ls "$B" | wc -l) files)"
  adb install -r "${2:?apk}" | tail -1
  printf 'BEGIN:VCALENDAR\r\nX-WR-CALNAME:Tang test season\r\nBEGIN:VEVENT\r\nUID:tang-test-1\r\nSUMMARY:Test game\r\nDTSTART:%sT230000Z\r\nDURATION:PT1H\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n' "$(date -u +%Y%m%d)" > /tmp/tang-test-season.ics
  adb push /tmp/tang-test-season.ics $ICS >/dev/null && echo "seeded $ICS"
  adb shell input keyevent HOME ;;
view)
  q() { adb shell "content query --uri content://media/external/file --projection _id --where \"_display_name='tang-test-season.ics'\"" | grep -o '_id=[0-9]*' | cut -d= -f2 | head -1; }
  U=$(q); [ -n "$U" ] || { adb shell am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://$ICS >/dev/null; sleep 2; U=$(q); }
  [ -n "$U" ] || { echo "test file not in the media store"; exit 1; }
  echo "content://media/external/file/$U"
  adb shell am start -a android.intent.action.VIEW -t text/calendar -d "content://media/external/file/$U" -n $PKG/.CalendarImportActivity --grant-read-uri-permission ;;
restore)
  $A sh -c "'ls files/calendars'" | tr -d '\r' | grep -E '^file-[0-9]+\.ics$|^inbox' | while read -r f; do grep -qx "$f" "$B/calendars.ls" || $A rm -f "files/calendars/$f"; done
  adb shell rm -f $ICS
  adb install -r "${2:?apk to reinstall}" | tail -1
  for f in "$B"/*.toml "$B"/emboss; do n=$(basename "$f"); adb exec-out run-as $PKG cat files/$n | cmp -s - "$f" && echo "$n same" || { adb push "$f" /data/local/tmp/$n >/dev/null; $A cp /data/local/tmp/$n files/$n; adb shell rm /data/local/tmp/$n; adb exec-out run-as $PKG cat files/$n | cmp -s - "$f" && echo "$n restored" || echo "$n STILL DIFFERS"; }; done
  # Design's rule: emboss is always "paper" after a turn, whatever the backup says.
  printf paper | adb shell "run-as $PKG sh -c 'cat > files/emboss'"; echo "emboss: $($A cat files/emboss)"
  adb shell appops set $PKG MANAGE_EXTERNAL_STORAGE allow
  adb shell appops get $PKG MANAGE_EXTERNAL_STORAGE ;;
*) sed -n 2,7p "$0"; exit 2 ;;
esac
