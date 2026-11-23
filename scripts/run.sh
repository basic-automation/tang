#!/usr/bin/env bash
# Build → package → sign → (install → launch) the launcher APK.
# Usage: scripts/run.sh [--no-install] [--debug]
set -euo pipefail
cd "$(dirname "$0")/.."

: "${ANDROID_HOME:?set ANDROID_HOME}"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
BT="$ANDROID_HOME/build-tools/36.0.0"
PLATFORM="$ANDROID_HOME/platforms/android-36/android.jar"
PKG=dev.physics515.launcher
CRATE="${CRATE:-launcher}"
if [[ $CRATE == launcher ]]; then
  JAVA_DIR=android/java; MANIFEST=android/AndroidManifest.xml; COMPONENT="$PKG/.LauncherActivity"
else
  # Phase 1 spike: NativeActivity + vendored GpuiInputActivity.
  JAVA_DIR=android/java-spike; MANIFEST=android/AndroidManifest-spike.xml; COMPONENT="$PKG/dev.gpui.mobile.GpuiInputActivity"
fi
INSTALL=1; PROFILE=release
for a in "$@"; do
  case $a in --no-install) INSTALL=0 ;; --debug) PROFILE=debug ;; esac
done

# Project-local target dir: the global one has a space in its path.
export CARGO_TARGET_DIR="$PWD/target"
OUT="$CARGO_TARGET_DIR/apk"
rm -rf "$OUT" && mkdir -p "$OUT/lib/arm64-v8a"

flag=(); [[ $PROFILE == release ]] && flag=(--release)
cargo ndk -t arm64-v8a -P 31 build "${flag[@]}" -p "$CRATE"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/$PROFILE/lib$CRATE.so" "$OUT/lib/arm64-v8a/liblauncher.so"

"$BT/aapt2" link -o "$OUT/unaligned.apk" --manifest "$MANIFEST" -I "$PLATFORM"
# Java shell (IME bridge etc.) -> classes.dex
mkdir -p "$OUT/classes" "$OUT/dex"
javac --release 11 -nowarn -cp "$PLATFORM" -d "$OUT/classes" $(find "$JAVA_DIR" -name '*.java')
"$BT/d8" --min-api 31 --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
cp "$OUT/dex/classes.dex" "$OUT/"
(cd "$OUT" && zip -q -0 unaligned.apk lib/arm64-v8a/liblauncher.so && zip -q unaligned.apk classes.dex)
"$BT/zipalign" -f -P 16 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"

KS="$HOME/.android/debug.keystore"
if [[ ! -f $KS ]]; then
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair -keystore "$KS" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" >/dev/null
fi
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --out "$OUT/launcher.apk" "$OUT/aligned.apk"
echo "APK: $OUT/launcher.apk"

if [[ $INSTALL == 1 ]]; then
  adb install -r "$OUT/launcher.apk"
  if [[ $CRATE != launcher ]]; then
    # The NativeActivity spike cannot survive a second android_main in one process.
    sleep 1; adb shell am force-stop "$PKG"
  fi
  # The launcher's GPUI thread is process-lived (gpui-mobile host.rs), so an
  # in-process Activity recreation after install is fine: no force-stop.
  adb shell am start -n "$COMPONENT"
  echo "Logs: adb logcat -s launcher"
fi
