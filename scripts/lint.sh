#!/usr/bin/env bash
# Lint baseline — count warnings per crate under default and pedantic+nursery.
# Usage: bash scripts/lint.sh
# Exits 0 even when warnings are found (measurement, not gate).
# Fails only on toolchain errors.
set -uo pipefail
cd "$(dirname "$0")/.."

JOBS=4

# ---- Build crate directory→name mapping from Cargo.toml files ----
declare -A DIR2NAME
for toml in crates/*/Cargo.toml crates/*/*/Cargo.toml; do
  [ -f "$toml" ] || continue
  dir="${toml#crates/}"
  dir="${dir%/Cargo.toml}"
  name=$(grep '^name = ' "$toml" | head -1 | sed 's/^name = "\(.*\)"/\1/')
  [ -n "$name" ] && DIR2NAME["$dir"]="$name"
done

# Sorted crate names for consistent output ordering
CRATES_SORTED=()
while IFS= read -r dir; do
  CRATES_SORTED+=("${DIR2NAME[$dir]}")
done < <(printf '%s\n' "${!DIR2NAME[@]}" | sort)

# ---- Parse clippy stderr, count warnings per crate ----
# Counts only lines preceded by "warning:" (not "error:").
parse_warnings() {
  local f="$1"
  local prev=""
  while IFS= read -r line; do
    if [[ "$line" =~ ^warning: ]]; then
      prev="warning"
    elif [[ "$line" =~ ^error: ]]; then
      prev="error"
    else
      # Check if line has arrow pointing into crates/
      if [[ "$line" == *"--> crates/"* ]] && [ "$prev" = "warning" ]; then
        # Extract file path from "  --> crates/core/src/lib.rs:12:5"
        local fpath="${line##*--> }"
        fpath="${fpath%%:*}"
        # Map to crate by longest matching directory prefix
        local best="" bestlen=0 dir
        for dir in "${!DIR2NAME[@]}"; do
          if [[ "$fpath" == "crates/$dir/"* ]]; then
            local len="${#dir}"
            [ "$len" -gt "$bestlen" ] && { best="$dir"; bestlen="$len"; }
          fi
        done
        [ -n "$best" ] && echo "${DIR2NAME[$best]}"
        prev=""
      fi
    fi
  done < "$f" | sort | uniq -c | sort -rn | \
    while read -r count name; do
      [ -z "$count" ] && continue
      echo "CRATE $name $count"
    done
}

# ---- Run clippy twice and capture stderr ----
echo "--- Default clippy ---" >&2
default_stderr=$(mktemp /tmp/lint-default-XXXXXX)
cargo clippy --workspace --all-targets -j "$JOBS" 2>"$default_stderr" || true

echo "--- Pedantic + nursery ---" >&2
pedantic_stderr=$(mktemp /tmp/lint-pedantic-XXXXXX)
cargo clippy --workspace --all-targets -j "$JOBS" -- -W clippy::pedantic -W clippy::nursery 2>"$pedantic_stderr" || true

# ---- Parse results ----
declare -A DEFAULT_COUNTS PEDANTIC_COUNTS
while read -r _ name count; do
  [ -z "$name" ] && continue
  DEFAULT_COUNTS["$name"]=$count
done < <(parse_warnings "$default_stderr")

while read -r _ name count; do
  [ -z "$name" ] && continue
  PEDANTIC_COUNTS["$name"]=$count
done < <(parse_warnings "$pedantic_stderr")

# ---- Print combined table ----
TOOLCHAIN=$(cargo -V 2>/dev/null || echo "unknown")
DATE=$(date +%Y-%m-%d)
echo "Lint baseline — $DATE"
echo "Toolchain: $TOOLCHAIN"
echo ""
printf "  %-30s %8s %8s\n" "Crate" "Default" "Ped+Nur"
printf "  %-30s %8s %8s\n" "------------------------------" "--------" "--------"
total_default=0
total_pedantic=0
for name in "${CRATES_SORTED[@]}"; do
  d=${DEFAULT_COUNTS[$name]:-0}
  p=${PEDANTIC_COUNTS[$name]:-0}
  printf "  %-30s %8d %8d\n" "$name" "$d" "$p"
  total_default=$((total_default + d))
  total_pedantic=$((total_pedantic + p))
done
printf "  %-30s %8s %8s\n" "------------------------------" "--------" "--------"
printf "  %-30s %8s %8d\n" "TOTAL" "$total_default" "$total_pedantic"

# ---- Machine-readable tail ----
echo ""
echo "# Machine-readable:"
for name in "${CRATES_SORTED[@]}"; do
  d=${DEFAULT_COUNTS[$name]:-0}
  p=${PEDANTIC_COUNTS[$name]:-0}
  echo "CRATE $name $d $p"
done
echo "CRATE TOTAL $total_default $total_pedantic"

# ---- Cleanup ----
rm -f "$default_stderr" "$pedantic_stderr"
