#!/usr/bin/env bash
# Reproducible release: build the unsigned APK in the pinned Debian container
# (same toolchain as F-Droid's recipe), then sign it on the host. Signing only
# adds the signature block, so F-Droid's own build of this commit must equal
# our APK minus the signature, and F-Droid ships our signed APK.
#
#   TANG_KEYSTORE=… TANG_KEY_ALIAS=… TANG_KS_PASS=… scripts/release.sh
#   scripts/release.sh --unsigned      # build only (verify reproducibility)
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?set ANDROID_HOME}"
NDK_VER=30.0.16248370
BT="$ANDROID_HOME/build-tools/36.0.0"
OUT="${TANG_RELEASE_OUT:-$HOME/Projects/tang-target/release}"
mkdir -p "$OUT"
docker build -q -t tang-repro scripts/repro >/dev/null
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
git archive HEAD | tar -x -C "$src"
docker run --rm -v "$src:/home/vagrant/build/tang" -v "$ANDROID_HOME:/opt/sdk:ro" -v "$OUT:/out" \
  -v tang-repro-cache:/home/vagrant/.cache \
  -e ANDROID_HOME=/opt/sdk -e ANDROID_NDK_HOME=/opt/sdk/ndk/$NDK_VER \
  -e SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" -e TANG_TARGET_DIR=/home/vagrant/tgt \
  -w /home/vagrant/build/tang tang-repro \
  bash -c 'scripts/run.sh --unsigned-apk && cp /home/vagrant/tgt/apk/tang-unsigned.apk /out/'
echo "Unsigned: $OUT/tang-unsigned.apk  sha256 $(sha256sum "$OUT/tang-unsigned.apk" | cut -c1-64)"
[[ ${1:-} == --unsigned ]] && exit 0
: "${TANG_KEYSTORE:?set TANG_KEYSTORE}" "${TANG_KEY_ALIAS:?set TANG_KEY_ALIAS}" "${TANG_KS_PASS:?set TANG_KS_PASS}"
kp=TANG_KS_PASS; [[ -n ${TANG_KEY_PASS:-} ]] && kp=TANG_KEY_PASS
v=$(sed -n 's/.*versionName="\([^"]*\)".*/\1/p' android/AndroidManifest.xml)
"$BT/apksigner" sign --ks "$TANG_KEYSTORE" --ks-key-alias "$TANG_KEY_ALIAS" \
  --ks-pass env:TANG_KS_PASS --key-pass "env:$kp" --out "$OUT/tang-$v.apk" "$OUT/tang-unsigned.apk"
"$BT/apksigner" verify "$OUT/tang-$v.apk"
rm -f "$OUT/tang-$v.apk.idsig"
echo "Signed: $OUT/tang-$v.apk  sha256 $(sha256sum "$OUT/tang-$v.apk" | cut -c1-64)"
