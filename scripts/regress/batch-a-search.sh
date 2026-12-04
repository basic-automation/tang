#!/usr/bin/env bash
# Regression batch A (ROADMAP Phase 8 → Search and drawer): the checks adb
# and uiautomator can verify; screenshots in $OUT for the visual ones.
#   scripts/regress/batch-a-search.sh OUT_DIR
# Back up Tang's files first (the caller restores them).
set -uo pipefail
cd "$(dirname "$0")/../.."
PKG=dev.physics515.tang; OUT=${1:?OUT_DIR}; mkdir -p "$OUT"
source scripts/regress/lib.sh
adb logcat -c
# Row nearest the pill (the top-ranked result) whose label is not the bar itself.
top_row() { dump; rows_y | grep -v -e 'Command bar' -e 'keypad' -e 'Search the web' | sort -n | tail -1 | cut -d' ' -f3-; }
top_is() { local t; t=$(top_row); [[ ${t,,} == *"${1,,}"* ]] || { WHY="top row is \"$t\""; return 1; }; }
open_bar() { home; tap_label "Do that thang"; wait_s 1; }

# 122 (rule since P3: fuzzy = one gap at most from a word start)
open_bar; type_text gthub; wait_s 1.5; shot a122-gthub
check "fuzzy gthub → GitHub on top" top_is GitHub
# 123 T9 (GitHub = 448482)
clear_field; type_text 4484; wait_s 1.5; shot a123-t9
check "T9 4484 → GitHub on top" top_is GitHub
# 125 exact title, any case, text and T9
clear_field; type_text GMAIL; wait_s 1.5; shot a125-exact
check "GMAIL → Gmail ranks first" top_is Gmail
clear_field; type_text 46245; wait_s 1.5
check "T9 46245 → Gmail ranks first" top_is Gmail
# 124 single letter / initials / accents
clear_field; type_text g; wait_s 1.5; shot a124-single
check "single letter g: no flooding (≤ 8 rows)" bash -c "[[ \$(cd '$PWD'; PKG=$PKG OUT='$OUT'; source scripts/regress/lib.sh; dump; rows_y | grep -vc -e 'Command bar' -e keypad) -le 8 ]]"
clear_field; type_text fk; wait_s 1.5; shot a124-initials
check "initials fk → FUTO Keyboard" top_is FUTO
# Accents: adb `input text` cannot type é; folding is covered by core::search tests.
# 130 IME up, Back hides it
check "keyboard up while typing" ime_shown
sh input keyevent KEYCODE_BACK; wait_s 1
check "Back dismisses the keyboard" ime_hidden
# 128 Home clears query and keyboard
open_bar; type_text gmail; wait_s 1; home; wait_s 0.5
check "Home hides the keyboard" ime_hidden
check "Home clears the query" on_screen "Do that thang"
# 131 query then swipe up on the pill → drawer with the query kept
open_bar; wait_s 0.5; type_text cal; wait_s 2; shot a131-before
p=$(dump; find_node "Command bar"); set -- $p
sh input swipe "$1" "$2" "$1" 500 250; wait_s 1.5; shot a131-drawer
check "swipe up on the pill opens the drawer (A–Z rail)" on_screen "Jump to A"
check "drawer keeps the query (Calculator/Calendar shown)" on_screen "Calendar"
sh input keyevent KEYCODE_BACK; wait_s 0.6; sh input keyevent KEYCODE_BACK; wait_s 0.8; shot a131-closed
# 133 drawer filter: name, T9, no match, Enter opens first
home; wait_s 1.5; swipe_up; wait_s 1.5; shot a136-drawer-top
tap_label "Filter apps"; wait_s 1.2
type_text zzqxv; wait_s 1.2; shot a133-nomatch
check "no match → Not a damn thang" on_screen "Not a damn thang"
check "no match → Search the web" on_screen "Search the web"
clear_field; type_text 225; wait_s 1.2; shot a133-t9
check "drawer T9 225 (cal) → Calculator/Calendar" on_screen "Calculat"
clear_field; type_text clock; wait_s 1.2
sh input keyevent KEYCODE_ENTER; wait_s 2
check "Enter opens the first match (Clock)" bash -c "adb shell dumpsys activity activities | grep -m1 topResumedActivity | grep -qi deskclock"
home; wait_s 1
# 129 HOME from the drawer lands home with everything closed
home; swipe_up; wait_s 1; home; wait_s 1
check "HOME from the drawer → home (command bar)" on_screen "Do that thang"
check "no crashes or panics" no_crash
summary
