#!/usr/bin/env bash
# Build ONNX Runtime 1.22 for Android arm64 from source (F-Droid can't take
# the prebuilt libonnxruntime.so that scripts/run.sh fetches by default).
#
#   scripts/build-onnxruntime.sh [OUT_DIR]      # default ~/.cache/tang/onnxruntime-src
#   TANG_ORT_SO=OUT_DIR/libonnxruntime.so scripts/run.sh
#
# Needs: git, cmake ≥ 3.28, python3, ANDROID_HOME, ANDROID_NDK_HOME.
# Minimal build: CPU execution provider only, no telemetry, release, shared lib.
set -euo pipefail
# NOTE 2026-11-30: github.com/microsoft/onnxruntime returns 404 (repo gone,
# no redirect). Point ORT_REPO at a trusted source before using this.
ORT_REPO="${ORT_REPO:-https://github.com/microsoft/onnxruntime.git}"
ORT_TAG=v1.22.0
OUT="${1:-$HOME/.cache/tang/onnxruntime-src}"
: "${ANDROID_HOME:?set ANDROID_HOME}" "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
mkdir -p "$OUT"
SRC="$OUT/onnxruntime"
if [[ ! -d $SRC/.git ]]; then
  git clone --depth 1 --branch "$ORT_TAG" --recursive --shallow-submodules "$ORT_REPO" "$SRC"
fi
cd "$SRC"
gen=(--cmake_generator "Unix Makefiles"); command -v ninja >/dev/null && gen=(--cmake_generator Ninja)
python3 tools/ci_build/build.py \
  --build_dir "$OUT/build" --config Release --parallel --skip_tests \
  --android --android_sdk_path "$ANDROID_HOME" --android_ndk_path "$ANDROID_NDK_HOME" \
  --android_abi arm64-v8a --android_api 31 \
  --build_shared_lib --disable_ml_ops --disable_rtti=false \
  "${gen[@]}" \
  --cmake_extra_defines onnxruntime_DISABLE_TELEMETRY=ON
cp "$OUT/build/Release/libonnxruntime.so" "$OUT/libonnxruntime.so"
"$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip --strip-unneeded "$OUT/libonnxruntime.so"
echo "Built: $OUT/libonnxruntime.so"
