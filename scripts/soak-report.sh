#!/usr/bin/env bash
# Pull Tang's soak log from the phone and judge the daily-driver soak gates
# (ROADMAP "Daily-driver soak"). Read-only on the device.
# Usage: scripts/soak-report.sh [out.toml]
set -euo pipefail
OUT=${1:-target/soak.toml}
mkdir -p "$(dirname "$OUT")"
adb shell run-as dev.physics515.launcher cat files/soak.toml > "$OUT"
echo "pulled $OUT ($(wc -l < "$OUT") lines)"
cargo run -q -p launcher-core --example soak_report -- "$OUT"
echo
echo "Live events: adb logcat -d | grep 'tang soak:'"
