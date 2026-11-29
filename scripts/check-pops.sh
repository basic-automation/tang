#!/usr/bin/env bash
# "Nothing pops" lint (docs/specs/motion-entrances.md §6).
#
#   scripts/check-pops.sh            report every finding (exit 0)
#   scripts/check-pops.sh --enforce  exit 1 on any finding in an enforced rule
#
# Rules (rule id: what it flags):
#   when     `.when(` / `.when_some(` / `.then(` in crates/app view code that
#            mounts a child with no presence: not on a line or in the 3 lines
#            above that mention Fx/Presence/Swap/look/fx., and not annotated
#            `// motion: static <reason>` (same line or the line above).
#   take     `.take()` of overlay state (the overlay fields below) outside an
#            Fx gone path: clearing state is fine, but say how it exits with
#            `// motion: exits via <fx>` on the line or the one above.
#   raf      `request_animation_frame` inside a click / mouse listener (4fe1c51).
#   rmcut    `k <= 0.0` end-state returns in crates/ui (the reduce-motion cut).
#   gpuirm   `cx.reduce_motion()` in crates/{app,ui,core} (gpui's flag cuts;
#            read tang_ui::pill::reduce_motion()).
# a11y::mark / mark_slop lines are whitelisted (invisible semantic nodes).
# scripts/check-pops.allow lists known sites by `rule|file|text fragment|reason`:
# static content (no runtime toggle) and the deferred rollout sites. Allowed
# findings are reported but never fail; anything new fails --enforce.
set -u
cd "$(dirname "$0")/.."
ENFORCE=0
[ "${1:-}" = "--enforce" ] && ENFORCE=1
# Rules that fail under --enforce (step 8 turns them all on).
ENFORCED="${POPS_ENFORCED:-raf rmcut gpuirm take when}"

OVERLAYS='home_menu|lowdown_menu|weather_sheet|calendars|icon_picker|widget_menu|widget_picker|pin_request|widget_edit|folder_open|folder_menu|folder_confirm_remove|pending_cols|menu|preview|sheet_swipe|drag|wdrag|pending_widget'
declare -A COUNT
total_fail=0
ALLOW=scripts/check-pops.allow
declare -A ALLOWED
report() { # rule file:line text
    local rule=$1 loc=$2 text=$3 file=${2%%:*}
    if [ -f "$ALLOW" ]; then
        while IFS='|' read -r ar af at _; do
            case "$ar" in ''|'#'*) continue ;; esac
            if [ "$ar" = "$rule" ] && [ "$af" = "$file" ] && [[ "$text" == *"$at"* ]]; then
                ALLOWED[$rule]=$(( ${ALLOWED[$rule]:-0} + 1 ))
                [ "${QUIET_ALLOWED:-0}" = 1 ] || printf '%-7s %s  (allowed) %s\n' "$rule" "$loc" "$(echo "$text" | sed 's/^[[:space:]]*//' | cut -c1-90)"
                return
            fi
        done < "$ALLOW"
    fi
    COUNT[$rule]=$(( ${COUNT[$rule]:-0} + 1 ))
    printf '%-7s %s  %s\n' "$rule" "$loc" "$(echo "$text" | sed 's/^[[:space:]]*//' | cut -c1-110)"
}

awk_when='
{
  line[NR]=$0
}
END {
  for (i = 1; i <= NR; i++) {
    l = line[i]
    if (l !~ /\.(when|when_some|then)\(/) continue
    if (l ~ /^[[:space:]]*\/\//) continue
    if (l ~ /a11y\.mark/) continue
    # Mounts a child? On this line, or in the next 3 lines when the closure
    # body starts on the next line (the rustfmt multi-line .when shape).
    mounts = (l ~ /child|children/ || l ~ /\.then\(\|\|/)
    if (!mounts && (l ~ /\{[[:space:]]*$/ || l ~ /\|[a-z_, ]+\|[[:space:]]*(d|r)?[[:space:]]*$/)) {
      for (j = i + 1; j <= i + 6 && j <= NR; j++) if (line[j] ~ /\.child\(|\.children\(|d\.child|r\.child/) mounts = 1
    }
    if (!mounts) continue
    # Animated: a presence / level / look / roll in this line or the 3 above
    # (anchored tokens: `lv` and `fx.` only as whole identifiers).
    ok = 0
    for (j = i - 3; j <= i; j++) {
      if (j < 1) continue
      t = line[j]
      if (t ~ /motion: static/ || t ~ /(^|[^a-z_])fx\./ || t ~ /Fx::|Presence::|Swap::|enter::(fade|wrap)|\.look\(|child_look|tog\(|appear(_from)?\(/ || t ~ /(^|[^a-z0-9_])([a-z0-9]+_)?lv(_[a-z0-9]+)?([^a-z0-9_]|$)/ || t ~ /(^|[^a-z_])roll(ed)?\(/) ok = 1
    }
    if (!ok) printf "%s:%d\t%s\n", FILENAME, i, l
  }
}'
while IFS=$'\t' read -r loc text; do report when "$loc" "$text"; done < <(
    for f in ${POPS_APP_DIR:-crates/app/src}/*.rs; do awk "$awk_when" "$f"; done)

# Fields synced into an Fx in fx_view.rs exit through it by construction.
FXFIELDS=$(grep -oE 'sync(_flag)?\(a, self\.[a-z_.]+' crates/app/src/fx_view.rs | sed -E 's/.*self\.//; s/\.as_ref$//' | sort -u | tr '\n' ' ')
while IFS=: read -r f n text; do
    fld=$(echo "$text" | grep -oE '[a-z_]+(\.[a-z_]+)?\.take\(\)' | head -1 | sed -E 's/\.take\(\)$//; s/^(v|self)\.//')
    for x in $FXFIELDS; do [ "$fld" = "$x" ] && continue 2; done
    prev=$(sed -n "$((n-1))p" "$f")
    case "$text$prev" in *"motion: exits via"*|*"motion: static"*) continue ;; esac
    report take "$f:$n" "$text"
done < <(grep -nE "\b($OVERLAYS|feed\.menu|edit\.drag|widget_edit|pin_request|pending_cols|folder_confirm_remove|icon_picker|weather_sheet|widget_picker)\.take\(\)" crates/app/src/*.rs)

awk_raf='
/on_click|on_mouse_down|on_mouse_up|on_any_mouse_down|listener\(/ { depth_at = NR }
/request_animation_frame/ { if ($0 ~ /canvas\(/) next; if (depth_at && NR - depth_at <= 6) printf "%s:%d\t%s\n", FILENAME, NR, $0 }'
while IFS=$'\t' read -r loc text; do report raf "$loc" "$text"; done < <(
    for f in crates/app/src/*.rs crates/ui/src/*.rs; do awk "$awk_raf" "$f"; done)

while IFS=: read -r f n text; do
    case "$text" in *"ease(k)"*|*"else if k <= 0.0 {"*) continue ;; esac  # normalised-x guards, not RM cuts
    report rmcut "$f:$n" "$text"
done < <(grep -nE "k <= 0\.0" crates/ui/src/*.rs | grep -v "^crates/ui/src/menu.rs:.*fn shorten")

while IFS=: read -r f n text; do report gpuirm "$f:$n" "$text"; done < <(
    grep -nE "cx\.reduce_motion\(\)" crates/app/src/*.rs crates/ui/src/*.rs crates/core/src/*.rs | grep -v '^\S*:[0-9]*:\s*//')

echo
echo "summary:"
for r in when take raf rmcut gpuirm; do
    n=${COUNT[$r]:-0}
    mark=""
    if [ $ENFORCE = 1 ] && [[ " $ENFORCED " == *" $r "* ]] && [ "$n" -gt 0 ]; then mark=" (FAIL)"; total_fail=1; fi
    printf '  %-7s %4d new, %4d allowed%s\n' "$r" "$n" "${ALLOWED[$r]:-0}" "$mark"
done
exit $total_fail
