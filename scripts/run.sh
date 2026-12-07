#!/usr/bin/env bash
# Build → package → sign → (install → launch) the launcher APK.
# Usage: scripts/run.sh [--no-install] [--debug] [--release-apk]
#   default        dev APK: cargo release profile, debuggable (run-as works), debug keystore
#   --release-apk  shippable APK: no android:debuggable, signed with a release key
#                  from env (never installed by this script; see docs/release.md):
#                    TANG_KEYSTORE   path to keystore (required)
#                    TANG_KEY_ALIAS  key alias (required)
#                    TANG_KS_PASS    keystore password (required)
#                    TANG_KEY_PASS   key password (optional, defaults to TANG_KS_PASS)
set -euo pipefail
cd "$(dirname "$0")/.."

: "${ANDROID_HOME:?set ANDROID_HOME}"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
BT="$ANDROID_HOME/build-tools/36.0.0"
PLATFORM="$ANDROID_HOME/platforms/android-36/android.jar"
PKG=dev.physics515.tang
CRATE="${CRATE:-tang}"
if [[ $CRATE == tang ]]; then
  JAVA_DIR=android/java; MANIFEST=android/AndroidManifest.xml; COMPONENT="$PKG/.LauncherActivity"
else
  # Phase 1 spike: NativeActivity + vendored GpuiInputActivity.
  JAVA_DIR=android/java-spike; MANIFEST=android/AndroidManifest-spike.xml; COMPONENT="$PKG/dev.gpui.mobile.GpuiInputActivity"
fi
INSTALL=1; PROFILE=release; RELEASE_APK=0; UNSIGNED_APK=0
for a in "$@"; do
  case $a in
    --no-install) INSTALL=0 ;;
    --debug) PROFILE=debug ;;
    --release-apk) RELEASE_APK=1 ;;
    # Non-debuggable, unsigned, aligned (F-Droid signs it): target/.../apk/tang-unsigned.apk
    --unsigned-apk) UNSIGNED_APK=1; INSTALL=0 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done
if [[ $RELEASE_APK == 1 ]]; then
  [[ $PROFILE == release ]] || { echo "--release-apk cannot be combined with --debug" >&2; exit 2; }
  missing=()
  for v in TANG_KEYSTORE TANG_KEY_ALIAS TANG_KS_PASS; do [[ -n ${!v:-} ]] || missing+=("$v"); done
  if (( ${#missing[@]} )); then
    echo "refusing to build a release APK: missing env ${missing[*]}" >&2
    echo "set TANG_KEYSTORE, TANG_KEY_ALIAS, TANG_KS_PASS (and optionally TANG_KEY_PASS); see docs/release.md" >&2
    exit 1
  fi
  [[ -f $TANG_KEYSTORE ]] || { echo "refusing: TANG_KEYSTORE=$TANG_KEYSTORE does not exist" >&2; exit 1; }
  if grep -q 'android:debuggable=' "$MANIFEST"; then
    echo "refusing: $MANIFEST hard-codes android:debuggable" >&2; exit 1
  fi
  INSTALL=0
fi

# Target dir on the SSD (the checkout sits on the /mnt/deepmem RAID), one per
# checkout so worktrees don't clobber each other. No spaces: the global
# ~/Projects/Cargo Target has one, which this build can't take.
export CARGO_TARGET_DIR="${TANG_TARGET_DIR:-$HOME/Projects/tang-target/$(basename "$PWD")}"
OUT="$CARGO_TARGET_DIR/apk"
rm -rf "$OUT" && mkdir -p "$OUT/lib/arm64-v8a"

flag=(); [[ $PROFILE == release ]] && flag=(--release)
# Shippable builds (--release-apk, --unsigned-apk) are reproducible: F-Droid
# rebuilds from source and ships our signed APK only if its bytes match. So:
# a pinned Rust, no build paths in the binary, and fixed zip timestamps below.
SHIP=0; [[ $RELEASE_APK == 1 || $UNSIGNED_APK == 1 ]] && SHIP=1
if [[ $SHIP == 1 ]]; then
  export RUSTUP_TOOLCHAIN="${TANG_RUST:-1.99.0}"
  export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}"
  CH="${CARGO_HOME:-$HOME/.cargo}"; RH="${RUSTUP_HOME:-$HOME/.rustup}"
  export RUSTFLAGS="--remap-path-prefix=$PWD=/tang --remap-path-prefix=$CH=/cargo --remap-path-prefix=$RH=/rustup --remap-path-prefix=$CARGO_TARGET_DIR=/target"
fi
cargo ndk -t arm64-v8a -P 31 build "${flag[@]}" -p "$CRATE"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/$PROFILE/lib$CRATE.so" "$OUT/lib/arm64-v8a/libtang.so"

# ONNX Runtime for smart topics ships inside the APK (no executable code is
# ever downloaded at runtime). Pinned: ONNX Runtime 1.22 arm64 from
# Microsoft's onnxruntime-android AAR, same bytes the app used to fetch.
ORT_SHA=999ecfdb5b5a13e4097487773b6d71ce8a075408a237daab072e8f5e817bd78e
ORT_SO="${TANG_ORT_SO:-$HOME/.cache/tang/onnxruntime-1.22-arm64/libonnxruntime.so}"
if [[ $SHIP == 1 && -z ${TANG_ORT_SO:-} ]]; then
  # Shippable builds always use ONNX Runtime built from source (the same
  # recipe F-Droid runs), never the prebuilt download.
  scripts/build-onnxruntime.sh "$HOME/.cache/tang/onnxruntime-src"
  ORT_SO="$HOME/.cache/tang/onnxruntime-src/libonnxruntime.so"
elif [[ -n ${TANG_ORT_SO:-} ]]; then
  # A from-source build (scripts/build-onnxruntime.sh, F-Droid): use as is.
  [[ -f $ORT_SO ]] || { echo "TANG_ORT_SO=$ORT_SO does not exist" >&2; exit 1; }
elif ! echo "$ORT_SHA  $ORT_SO" | sha256sum -c --status 2>/dev/null; then
  mkdir -p "$(dirname "$ORT_SO")"
  curl -fsSL -o "$ORT_SO.part" "https://github.com/physics515/tang-models/releases/download/smart-topics-v1/libonnxruntime.so"
  echo "$ORT_SHA  $ORT_SO.part" | sha256sum -c --status || { echo "libonnxruntime.so checksum mismatch" >&2; rm -f "$ORT_SO.part"; exit 1; }
  mv "$ORT_SO.part" "$ORT_SO"
fi
cp "$ORT_SO" "$OUT/lib/arm64-v8a/libonnxruntime.so"

# Dev builds get android:debuggable="true" injected by aapt2 (run-as keeps
# working); the manifest file itself never carries it.
dbg=(--debug-mode); [[ $RELEASE_APK == 1 || $UNSIGNED_APK == 1 ]] && dbg=()
# Bundled assets (theme bundle wallpapers…) → AssetManager.open("bundles/…").
assets=(); [ -d android/assets ] && assets=(-A android/assets)
"$BT/aapt2" link "${dbg[@]}" "${assets[@]}" -o "$OUT/unaligned.apk" --manifest "$MANIFEST" -I "$PLATFORM"
# Java shell (IME bridge etc.) -> classes.dex
mkdir -p "$OUT/classes" "$OUT/dex"
javac --release 11 -nowarn -cp "$PLATFORM" -d "$OUT/classes" $(find "$JAVA_DIR" -name '*.java')
"$BT/d8" --min-api 31 --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
cp "$OUT/dex/classes.dex" "$OUT/"
if [[ $SHIP == 1 ]]; then
  # Same bytes on every machine: fixed mtimes, no extra attributes (-X).
  touch -d "@$SOURCE_DATE_EPOCH" "$OUT/lib/arm64-v8a/"*.so "$OUT/classes.dex"
  export TZ=UTC
fi
(cd "$OUT" && zip -q -X -0 unaligned.apk lib/arm64-v8a/libtang.so lib/arm64-v8a/libonnxruntime.so && zip -q -X unaligned.apk classes.dex)
"$BT/zipalign" -f -P 16 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"

if [[ $UNSIGNED_APK == 1 ]]; then
  [[ $PROFILE == release ]] || { echo "--unsigned-apk cannot be combined with --debug" >&2; exit 2; }
  if "$BT/aapt2" dump xmltree --file AndroidManifest.xml "$OUT/aligned.apk" | grep -q debuggable; then
    echo "error: unsigned APK manifest contains debuggable" >&2; exit 1
  fi
  mv "$OUT/aligned.apk" "$OUT/tang-unsigned.apk"
  echo "Unsigned APK: $OUT/tang-unsigned.apk"
  exit 0
fi

if [[ $RELEASE_APK == 1 ]]; then
  kp=TANG_KS_PASS; [[ -n ${TANG_KEY_PASS:-} ]] && kp=TANG_KEY_PASS
  "$BT/apksigner" sign --ks "$TANG_KEYSTORE" --ks-key-alias "$TANG_KEY_ALIAS" \
    --ks-pass env:TANG_KS_PASS --key-pass "env:$kp" \
    --out "$OUT/tang-release.unverified.apk" "$OUT/aligned.apk"
  # Only a verified, non-debuggable APK ever lands at tang-release.apk.
  rm -f "$OUT/tang-release.apk"
  trap 'rm -f "$OUT/tang-release.unverified.apk"' EXIT
  "$BT/apksigner" verify "$OUT/tang-release.unverified.apk"
  tree=$("$BT/aapt2" dump xmltree --file AndroidManifest.xml "$OUT/tang-release.unverified.apk")
  if grep -q debuggable <<<"$tree"; then
    echo "error: release APK manifest contains debuggable" >&2; exit 1
  fi
  mv "$OUT/tang-release.unverified.apk" "$OUT/tang-release.apk"
  echo "Release APK: $OUT/tang-release.apk (not installed)"
  exit 0
fi

KS="$HOME/.android/debug.keystore"
if [[ ! -f $KS ]]; then
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair -keystore "$KS" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" >/dev/null
fi
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --out "$OUT/tang.apk" "$OUT/aligned.apk"
echo "APK: $OUT/tang.apk"

if [[ $INSTALL == 1 ]]; then
  adb install -r "$OUT/tang.apk"
  if [[ $CRATE != tang ]]; then
    # The NativeActivity spike cannot survive a second android_main in one process.
    sleep 1; adb shell am force-stop "$PKG"
  fi
  # The launcher's GPUI thread is process-lived (gpui-mobile host.rs), so an
  # in-process Activity recreation after install is fine: no force-stop.
  adb shell am start -n "$COMPONENT"
  echo "Logs: adb logcat -s tang"
fi
