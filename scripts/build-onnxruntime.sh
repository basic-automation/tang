#!/usr/bin/env bash
# Build ONNX Runtime for Android arm64 from source (F-Droid can't take the
# prebuilt libonnxruntime.so that scripts/run.sh fetches by default).
#
#   scripts/build-onnxruntime.sh [OUT_DIR]      # default ~/.cache/tang/onnxruntime-src
#   TANG_ORT_SO=OUT_DIR/libonnxruntime.so scripts/run.sh --unsigned-apk
#
# Source: Debian's onnxruntime 1.23.2+dfsg source package (user decision
# 2026-11-30: github.com/microsoft/onnxruntime has returned 404 since
# ~2026-11-18). The orig tarball is pinned by the SHA-256 in Debian's signed
# .dsc. 1.23 serves the API version 22 that `ort` 2.0.0-rc.10 asks for.
#
# Needs: curl, tar (xz), cmake ≥ 3.28, python3, ANDROID_HOME, ANDROID_NDK_HOME.
# Minimal build: CPU execution provider only, telemetry off, shared lib.
set -euo pipefail
VER=1.23.2+dfsg
ORIG="onnxruntime_${VER}.orig.tar.xz"
ORIG_SHA=c601bdc18b542435e5a0149ca18dc353106e0ed87a38d96ed759f1a82a52ef43
POOL=https://deb.debian.org/debian/pool/main/o/onnxruntime
OUT="${1:-$HOME/.cache/tang/onnxruntime-src}"
: "${ANDROID_HOME:?set ANDROID_HOME}" "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
mkdir -p "$OUT"
cd "$OUT"
if ! echo "$ORIG_SHA  $ORIG" | sha256sum -c --status 2>/dev/null; then
  curl -fsSL -o "$ORIG.part" "$POOL/$ORIG"
  echo "$ORIG_SHA  $ORIG.part" | sha256sum -c --status || { echo "$ORIG: checksum mismatch" >&2; rm -f "$ORIG.part"; exit 1; }
  mv "$ORIG.part" "$ORIG"
fi
SRC="$OUT/onnxruntime-$VER"
if [[ ! -f $SRC/VERSION_NUMBER ]]; then
  rm -rf "$SRC" && mkdir -p "$SRC"
  tar -xJf "$ORIG" -C "$SRC" --strip-components=1
fi
cd "$SRC"
# Reproducible: no build paths (prefix maps below), fixed __DATE__/__TIME__.
export SOURCE_DATE_EPOCH=1764460800
gen=(--cmake_generator "Unix Makefiles"); command -v ninja >/dev/null && gen=(--cmake_generator Ninja)
python3 tools/ci_build/build.py \
  --build_dir "$OUT/build" --config Release --parallel --skip_tests --skip_submodule_sync \
  --android --android_sdk_path "$ANDROID_HOME" --android_ndk_path "$ANDROID_NDK_HOME" \
  --android_abi arm64-v8a --android_api 31 \
  --build_shared_lib --disable_ml_ops \
  "${gen[@]}" \
  --cmake_extra_defines onnxruntime_DISABLE_TELEMETRY=ON \
    "CMAKE_C_FLAGS=-ffile-prefix-map=$SRC=/ort -ffile-prefix-map=$OUT=/ortout" \
    "CMAKE_CXX_FLAGS=-ffile-prefix-map=$SRC=/ort -ffile-prefix-map=$OUT=/ortout" \
    "CMAKE_SHARED_LINKER_FLAGS=-Wl,--build-id=sha1"
cp "$OUT/build/Release/libonnxruntime.so" "$OUT/libonnxruntime.so"
"$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip --strip-unneeded "$OUT/libonnxruntime.so"
echo "Built: $OUT/libonnxruntime.so"
