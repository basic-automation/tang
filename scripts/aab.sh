#!/usr/bin/env bash
# Accrescent wants a developer-signed APK set (.apks) made by bundletool from
# an app bundle, not a monolithic APK. Tang has no Gradle, so this turns the
# unsigned release APK into an .aab: aapt2 converts the binary manifest and
# resource table to proto format, and the files are laid out as the bundle's
# base module (manifest/, dex/, lib/, assets/, resources.pb).
#
#   scripts/aab.sh <unsigned.apk> <out.aab>
# Prints the bundletool jar path on the last line (release.sh uses it).
set -euo pipefail
apk=$(realpath "$1"); aab=$(realpath -m "$2")
: "${ANDROID_HOME:?set ANDROID_HOME}"
BT="$ANDROID_HOME/build-tools/36.0.0"

BUNDLETOOL_VER=1.18.3
BUNDLETOOL_SHA=a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29
JAR="$HOME/.cache/tang/bundletool/bundletool-$BUNDLETOOL_VER.jar"
if ! echo "$BUNDLETOOL_SHA  $JAR" | sha256sum -c --status 2>/dev/null; then
  mkdir -p "$(dirname "$JAR")"
  curl -fsSL -o "$JAR.part" "https://github.com/google/bundletool/releases/download/$BUNDLETOOL_VER/bundletool-all-$BUNDLETOOL_VER.jar"
  echo "$BUNDLETOOL_SHA  $JAR.part" | sha256sum -c --status || { echo "bundletool checksum mismatch" >&2; rm -f "$JAR.part"; exit 1; }
  mv "$JAR.part" "$JAR"
fi

w=$(mktemp -d); trap 'rm -rf "$w"' EXIT
"$BT/aapt2" convert --output-format proto -o "$w/proto.apk" "$apk"
mkdir -p "$w/x" "$w/base/manifest" "$w/base/dex"
(cd "$w/x" && unzip -q ../proto.apk)
mv "$w/x/AndroidManifest.xml" "$w/base/manifest/"
mv "$w/x"/classes*.dex "$w/base/dex/"
for d in lib assets res resources.pb; do [[ -e $w/x/$d ]] && mv "$w/x/$d" "$w/base/"; done
rm -rf "$w/x/META-INF"
left=$(ls -A "$w/x"); [[ -z $left ]] || { echo "aab.sh: unhandled APK entries: $left" >&2; exit 1; }
(cd "$w/base" && zip -q -r -X ../base.zip .)
rm -f "$aab"
java -jar "$JAR" build-bundle --modules="$w/base.zip" --output="$aab" 2>&1 | grep -v '^WARNING' || true
java -jar "$JAR" validate --bundle="$aab" >/dev/null 2>&1 || { echo "aab.sh: bundletool validate failed" >&2; exit 1; }
echo "$JAR"
