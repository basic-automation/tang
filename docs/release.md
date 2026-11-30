# Release builds

`scripts/run.sh` builds two kinds of APK from the same `android/AndroidManifest.xml`.
That file has **no** `android:debuggable` attribute.

| | Dev (default) | Release (`--release-apk`) |
|---|---|---|
| Cargo profile | release (`--debug` for debug) | release (`--debug` refused) |
| debuggable | injected by `aapt2 link --debug-mode` (so `adb shell run-as` works) | absent |
| Signing key | `~/.android/debug.keystore` (auto-created) | keystore named in env |
| Installed | yes (unless `--no-install`) | never; output only |
| Output | `target/apk/tang.apk` | `target/apk/tang-release.apk` |

## Building a release APK

```sh
export ANDROID_HOME=~/Android/Sdk ANDROID_NDK_HOME=~/Android/Sdk/ndk/30.0.16248370
export TANG_KEYSTORE=/secure/path/tang-release.jks
export TANG_KEY_ALIAS=tang
export TANG_KS_PASS=...        # read by apksigner via --ks-pass env:TANG_KS_PASS
export TANG_KEY_PASS=...       # optional; defaults to TANG_KS_PASS
scripts/run.sh --release-apk
```

If any of `TANG_KEYSTORE`, `TANG_KEY_ALIAS`, `TANG_KS_PASS` is unset, or the keystore file
does not exist, or someone re-adds `android:debuggable=` to the manifest, the script refuses
and exits non-zero. Passwords never appear on the command line (apksigner reads them via `env:`).

After signing, the script runs `apksigner verify` and fails if `aapt2 dump xmltree` of the
APK's manifest mentions `debuggable`. To check by hand:

```sh
$ANDROID_HOME/build-tools/36.0.0/aapt2 dump badging target/apk/tang-release.apk | grep debuggable   # no output
$ANDROID_HOME/build-tools/36.0.0/aapt2 dump xmltree --file AndroidManifest.xml target/apk/tang-release.apk | grep debuggable  # no output
```

## Keys

Never commit a keystore or password. Keep the keystore outside the repo and back it up:
losing it means users can't update without uninstalling.

A release-signed APK has a different signature from the dev build, so it cannot be
`adb install -r`'d over a dev install. Installing it means uninstalling the dev build first,
which wipes `files/` (config.toml, state.toml). Back those up with `run-as` first.


## F-Droid build

F-Droid signs APKs itself and builds everything from source:

```sh
scripts/build-onnxruntime.sh "$PWD/build/ort"          # ONNX Runtime 1.23.2 (Debian source pkg), arm64
TANG_ORT_SO="$PWD/build/ort/libonnxruntime.so" scripts/run.sh --unsigned-apk
```

`--unsigned-apk` builds the release profile without `debuggable`, aligns,
and writes `apk/tang-unsigned.apk` (no keys, no install). `TANG_ORT_SO`
replaces the default checksum-pinned upstream `libonnxruntime.so`. The draft
fdroiddata metadata is `fdroid/dev.physics515.tang.yml`.
