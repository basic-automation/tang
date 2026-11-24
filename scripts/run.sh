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
PKG=dev.physics515.launcher
CRATE="${CRATE:-launcher}"
if [[ $CRATE == launcher ]]; then
  JAVA_DIR=android/java; MANIFEST=android/AndroidManifest.xml; COMPONENT="$PKG/.LauncherActivity"
else
  # Phase 1 spike: NativeActivity + vendored GpuiInputActivity.
  JAVA_DIR=android/java-spike; MANIFEST=android/AndroidManifest-spike.xml; COMPONENT="$PKG/dev.gpui.mobile.GpuiInputActivity"
fi
INSTALL=1; PROFILE=release; RELEASE_APK=0
for a in "$@"; do
  case $a in
    --no-install) INSTALL=0 ;;
    --debug) PROFILE=debug ;;
    --release-apk) RELEASE_APK=1 ;;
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

# Project-local target dir: the global one has a space in its path.
export CARGO_TARGET_DIR="$PWD/target"
OUT="$CARGO_TARGET_DIR/apk"
rm -rf "$OUT" && mkdir -p "$OUT/lib/arm64-v8a"

flag=(); [[ $PROFILE == release ]] && flag=(--release)
cargo ndk -t arm64-v8a -P 31 build "${flag[@]}" -p "$CRATE"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/$PROFILE/lib$CRATE.so" "$OUT/lib/arm64-v8a/liblauncher.so"

# Dev builds get android:debuggable="true" injected by aapt2 (run-as keeps
# working); the manifest file itself never carries it.
dbg=(--debug-mode); [[ $RELEASE_APK == 1 ]] && dbg=()
# Bundled assets (theme bundle wallpapers…) → AssetManager.open("bundles/…").
assets=(); [ -d android/assets ] && assets=(-A android/assets)
# Android resources (home-screen widget layouts + provider info) → R.java.
res=(); gen=()
if [ -d android/res ] && [[ $JAVA_DIR == android/java ]]; then
  rm -rf "$OUT/res-flat" "$OUT/gen"; mkdir -p "$OUT/res-flat" "$OUT/gen"
  "$BT/aapt2" compile --dir android/res -o "$OUT/res-flat/res.zip"
  res=("$OUT/res-flat/res.zip"); gen=(--java "$OUT/gen")
fi
"$BT/aapt2" link "${dbg[@]}" "${assets[@]}" "${gen[@]}" -o "$OUT/unaligned.apk" --manifest "$MANIFEST" -I "$PLATFORM" "${res[@]}"
# Java shell (IME bridge etc.) -> classes.dex
rm -rf "$OUT/classes"; mkdir -p "$OUT/classes" "$OUT/dex"
javac --release 11 -nowarn -cp "$PLATFORM" -d "$OUT/classes" $(find "$JAVA_DIR" "$OUT/gen" -name '*.java' 2>/dev/null)
"$BT/d8" --min-api 31 --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
cp "$OUT/dex/classes.dex" "$OUT/"
(cd "$OUT" && zip -q -0 unaligned.apk lib/arm64-v8a/liblauncher.so && zip -q unaligned.apk classes.dex)
"$BT/zipalign" -f -P 16 4 "$OUT/unaligned.apk" "$OUT/aligned.apk"

if [[ $RELEASE_APK == 1 ]]; then
  kp=TANG_KS_PASS; [[ -n ${TANG_KEY_PASS:-} ]] && kp=TANG_KEY_PASS
  "$BT/apksigner" sign --ks "$TANG_KEYSTORE" --ks-key-alias "$TANG_KEY_ALIAS" \
    --ks-pass env:TANG_KS_PASS --key-pass "env:$kp" \
    --out "$OUT/launcher-release.unverified.apk" "$OUT/aligned.apk"
  # Only a verified, non-debuggable APK ever lands at launcher-release.apk.
  rm -f "$OUT/launcher-release.apk"
  trap 'rm -f "$OUT/launcher-release.unverified.apk"' EXIT
  "$BT/apksigner" verify "$OUT/launcher-release.unverified.apk"
  tree=$("$BT/aapt2" dump xmltree --file AndroidManifest.xml "$OUT/launcher-release.unverified.apk")
  if grep -q debuggable <<<"$tree"; then
    echo "error: release APK manifest contains debuggable" >&2; exit 1
  fi
  mv "$OUT/launcher-release.unverified.apk" "$OUT/launcher-release.apk"
  echo "Release APK: $OUT/launcher-release.apk (not installed)"
  exit 0
fi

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
