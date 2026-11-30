#!/usr/bin/env bash
# The real Tang UI in a phone-sized desktop window (docs/dev/desktop.md).
#
#   scripts/desktop.sh [options] [-- tang-desktop args]
#     --watch            rebuild + relaunch whenever crates/** (.rs/.toml) changes
#     --from-backup P    load a phone files/ copy (tang-backups/<dir>/files.tar or a
#                        files/ dir) into a scratch data dir first (never committed)
#     --data DIR         dev data dir (default ~/.local/share/tang-desktop)
#     --script F.toml    run scripted steps (taps, drags, typing, shots), then exit
#     --shots DIR        where --script / F12 screenshots go (target/desktop-shots)
#     --headless         (Hyprland) run on a temporary virtual output, so it renders
#                        with the monitors off / screen locked; removed on exit
#     --build-only       compile, don't launch
# Env: TANG_NIGHT=0|1, TANG_ANIMATOR_SCALE, TANG_FONT_SCALE, RUST_LOG.
set -euo pipefail
cd "$(dirname "$0")/.."
# Own target dir per checkout: a shared one hands back stale workspace crates
# from other checkouts (same crate name, no path in the hash).
export CARGO_TARGET_DIR="${TANG_DESKTOP_TARGET_DIR:-$HOME/Projects/tang-target/$(basename "$PWD")-host}"
ROOT=$PWD

# This box: the systemd rustc wrapper times out under load; keep jobs modest
# and the target dir private so phone builds don't fight over locks.
export RUSTC_WRAPPER=
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
if [[ -z ${CARGO_TARGET_DIR:-} ]]; then
  if [[ -d "$HOME/Projects/tang-target" ]]; then
    export CARGO_TARGET_DIR="$HOME/Projects/tang-target/desktop"
  else
    export CARGO_TARGET_DIR="$ROOT/target/desktop"
  fi
fi
BIN="$CARGO_TARGET_DIR/desktop/tang-desktop"

WATCH=0; BUILD_ONLY=0; HEADLESS=0; BACKUP=""; ARGS=()
while (($#)); do
  case $1 in
    --watch) WATCH=1 ;;
    --build-only) BUILD_ONLY=1 ;;
    --headless) HEADLESS=1 ;;
    --from-backup) BACKUP=$2; shift ;;
    --data) export TANG_DATA_DIR=$2; shift ;;
    --script|--shots|--density) ARGS+=("$1" "$2"); shift ;;
    --night|--day|--stay) ARGS+=("$1") ;;
    --) shift; ARGS+=("$@"); break ;;
    -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

if [[ -n $BACKUP ]]; then
  # Personal data: unpack outside the repo, read-only use.
  export TANG_DATA_DIR="${TANG_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/tang-desktop-backup}"
  mkdir -p "$TANG_DATA_DIR"
  rm -rf "$TANG_DATA_DIR/files.new"; mkdir -p "$TANG_DATA_DIR/files.new"
  if [[ -f $BACKUP ]]; then
    tar -xf "$BACKUP" -C "$TANG_DATA_DIR/files.new" --strip-components=1
  else
    cp -a "$BACKUP/." "$TANG_DATA_DIR/files.new/"
  fi
  rm -rf "$TANG_DATA_DIR/files"; mv "$TANG_DATA_DIR/files.new" "$TANG_DATA_DIR/files"
  echo "desktop: loaded $BACKUP → $TANG_DATA_DIR/files"
fi

build() {
  local t0=$EPOCHREALTIME rc
  set +e
  cargo build --profile desktop -p tang-desktop 2>&1 | grep -vE '^ +(Compiling|Downloaded|Downloading|Blocking|Locking|Adding|Updating)'
  rc=${PIPESTATUS[0]}
  set -e
  ((rc == 0)) || return 1
  echo "desktop: build $(awk "BEGIN{printf \"%.1f\", $EPOCHREALTIME - $t0}")s"
}

if ((BUILD_ONLY)); then build; exit; fi

if ((HEADLESS)); then
  [[ -n ${HYPRLAND_INSTANCE_SIGNATURE:-} ]] || { echo "--headless needs Hyprland" >&2; exit 2; }
  OUT="TANG-DEV-$$"
  hyprctl output create headless "$OUT" >/dev/null
  trap 'hyprctl output remove "$OUT" >/dev/null 2>&1 || true' EXIT
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    TANG_HYPR_WORKSPACE=$(hyprctl monitors -j | python3 -c "import json,sys;print(next((m['activeWorkspace']['id'] for m in json.load(sys.stdin) if m['name']=='$OUT'),''))")
    [[ -n $TANG_HYPR_WORKSPACE ]] && break; sleep 0.2
  done
  export TANG_HYPR_WORKSPACE
fi

if ((!WATCH)); then
  build
  "$BIN" "${ARGS[@]}"
  exit
fi

command -v inotifywait >/dev/null || { echo "--watch needs inotifywait (inotify-tools)" >&2; exit 2; }
PID=""
stop() { [[ -n $PID ]] && kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null || true; PID=""; }
trap 'stop; exit 0' INT TERM
while true; do
  if build; then
    "$BIN" "${ARGS[@]}" & PID=$!
    echo "desktop: running (pid $PID); watching crates/ for changes"
  else
    echo "desktop: build failed; fix and save to retry"
  fi
  inotifywait -qq -r -e close_write,moved_to,create --include '\.(rs|toml)$' crates vendor/gpui-pre-linux/src
  echo "desktop: change detected at $(date +%T.%N | cut -c1-12)"
  stop
done
