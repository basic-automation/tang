# F-Droid Fit Audit

**Date:** 2026-12-08
**Slice:** Phase 17 — Check F-Droid fit (docs only)
**Author:** unattended worker (parallel-worker)
**Status:** static audit — no container build or device run attempted.

## 1. Dependency inventory

The workspace resolves **826 packages** (13 workspace members + 813 external).
Full table in [`docs/fdroid-deps.txt`](fdroid-deps.txt).

### Workspace crates

| Crate | Type | License | Ships in APK? |
|---|---|---|---|
| `tang` (crates/app) | cdylib | MIT OR Apache-2.0 | Yes — the main .so |
| `tang-android-bridge` | lib | MIT OR Apache-2.0 | Yes |
| `tang-core` | lib | MIT OR Apache-2.0 | Yes |
| `tang-feed` | lib | MIT OR Apache-2.0 | Yes |
| `tang-motion` | lib | MIT OR Apache-2.0 | Yes |
| `tang-palette` | lib | MIT OR Apache-2.0 | Yes |
| `tang-radar` | lib | MIT OR Apache-2.0 | Yes |
| `tang-theme` | lib | MIT OR Apache-2.0 | Yes |
| `tang-ui` | lib | MIT OR Apache-2.0 | Yes |
| `tang-desktop` | bin | MIT OR Apache-2.0 | No — desktop runner only |
| `tang-mobile-shim` | lib | **NO LICENSE FIELD** | No — desktop shim only |
| `preview` | bin | MIT OR Apache-2.0 | No — desktop preview only |
| `spike` | cdylib | MIT OR Apache-2.0 | No — Phase 1 spike (obsolete) |

**Note:** `tang-mobile-shim` (crates/desktop/shim) has no license field in its Cargo.toml. It is a
desktop-only shim that never ships in the APK, but it should still have an explicit license for
correctness. This is a **minor finding**.

### Vendored crates (in `vendor/`, patched via `[patch]`)

| Crate | Version | License | Notes |
|---|---|---|---|
| `gpui-mobile` | 0.1.0 (git rev 5fd54f4) | GPL-3.0-or-later OR AGPL-3.0-or-later OR Apache-2.0 | Tri-licensed; F-Droid accepts Apache-2.0 as the chosen license. One Tang patch (host.rs, android/window.rs). |
| `gpui-pre-linux` | 0.3.6 | Apache-2.0 | One Tang patch (touch_emu.rs). Desktop-only; not in APK. |
| `gpui-pre-wgpu` | 0.3.6 | Apache-2.0 | One Tang patch (frame_capture.rs). Desktop-only; not in APK. |
| `wgpu-hal` | 29.0.4 | MIT OR Apache-2.0 | One Tang patch (command buffer allocation). Ships in APK. |

The `gpui-mobile` license triple (GPL-3.0-or-later OR AGPL-3.0-or-later OR Apache-2.0) is
F-Droid-acceptable: the user chooses Apache-2.0. The `wgpu-hal` vendored copy is MIT OR Apache-2.0,
both OSI-approved.

### Notable dependency licenses (non-standard or requiring note)

| Dependency | Version | License | F-Droid verdict |
|---|---|---|---|
| `gpui-mobile` | 0.1.0 | GPL-3.0-or-later OR AGPL-3.0-or-later OR Apache-2.0 | OK — Apache-2.0 chosen |
| `self_cell` | 1.3.0 | Apache-2.0 OR GPL-2.0-only | OK — Apache-2.0 chosen |
| `nucleo-matcher` | 0.3.1 | MPL-2.0 | OK — MPL-2.0 is OSI-approved |
| `smartstring` | 1.0.1 | MPL-2.0+ | OK — MPL-2.0 is OSI-approved |
| `option-ext` | 0.2.0 | MPL-2.0 | OK — MPL-2.0 is OSI-approved |
| `dwrote` | 0.11.5 | MPL-2.0 | OK — MPL-2.0 is OSI-approved |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 | OK — Apache-2.0 chosen |
| `webpki-root-certs` | 1.0.12 | CDLA-Permissive-2.0 | OK — Community Data License Agreement, permissive, accepted by F-Droid |
| `webpki-roots` | 1.0.12 | CDLA-Permissive-2.0 | OK — same |
| `libbz2-rs-sys` | 0.2.7 | bzip2-1.0.6 | OK — bzip2 license is FOSS |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | OK — dual FOSS |
| `unicode-normalization` | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | OK |
| `icu_*` (10 packages) | 2.4.0 | Unicode-3.0 | OK — Unicode License is FOSS |
| `encoding_rs` | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | OK |
| `r-efi` (v5/v6) | 5.3.0, 6.0.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | OK — MIT/Apache-2.0 chosen |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | OK |
| `libfuzzer-sys` | 0.4.13 | (MIT OR Apache-2.0) AND NCSA | OK — dev-dependency only |
| `tokenizers` | 0.21.4 | Apache-2.0 | OK — dev-dependency only |
| `libsqlite3-sys` | 0.30.1 | MIT | OK — builds from C source (bundled feature) |

### Packages NOT shipped in the APK (desktop-only or dev-only)

The following workspace crates and their transitive dependencies are never linked into
the Android cdylib:

- `preview` — desktop-only preview binary
- `spike` — Phase 1 spike (obsolete, kept for reference)
- `tang-desktop` — desktop runner binary
- `tang-mobile-shim` — desktop shim for gpui-mobile API

Transitive deps pulled in only by these include:
- `gpui-pre-platform` (and its wayland/x11/macos/windows platform backends)
- `gpui-pre-linux`, `gpui-pre-macos`, `gpui-pre-windows`, `gpui-pre-web`
- `x11`, `x11rb`, `wayland-*`, `xcb`, `dwrote`, `fontconfig-parser`, `yeslogic-fontconfig-sys`, `freetype-sys`
- `screencapturekit`, `mac-notification-sys`, `notify-rust`, `tauri-winrt-notification`
- Various platform-specific packages

These are irrelevant to the F-Droid build and are ignored for licensing purposes.

## 2. License check against F-Droid inclusion policy

**Verdict: ALL shipped dependencies are FOSS with an acceptable license.**

Every dependency that ships in the Android APK is licensed under an OSI-approved or
F-Droid-acceptable license (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, Zlib, ISC,
MPL-2.0, CC0-1.0, Unlicense, CDLA-Permissive-2.0, Unicode-3.0, BSL-1.0, bzip2-1.0.6).
No proprietary, non-free, or "unknown" licenses found among shipped dependencies.

The `gpui-mobile` vendored crate is tri-licensed GPL-3.0-or-later OR AGPL-3.0-or-later
OR Apache-2.0. Tang chooses Apache-2.0 as the effective license, which is OSI-approved.
This is standard practice and acceptable for F-Droid.

**No dependency must change for licensing reasons.**

### Edge case: CDLA-Permissive-2.0

`webpki-root-certs` and `webpki-roots` use the Community Data License Agreement —
Permissive 2.0. This license is not OSI-approved but is accepted by F-Droid as a
data license for certificate bundles. It is used only for CA certificate data, not
executable code. No issue.

## 3. Source-buildability

### build.rs scripts

Two build scripts exist:

1. **`vendor/wgpu-hal/build.rs`** — Sets cfg_aliases for GPU backends (vulkan, metal, dx12, gles).
   No network access, no binary downloads. Builds from source. Safe.

2. **`crates/ui/build.rs`** — Gzips bundled font files (Literata, Inter, AtkinsonHyperlegible,
   OpenDyslexic TTF files from `crates/ui/assets/fonts/`). Reads local files, compresses with
   `flate2`. No network access, no binary downloads. Safe.

**No build.rs downloads anything.** The grep for `reqwest|curl|download|wget|fetch|http` in
all `**/build.rs` files returned zero matches. All vendored build scripts are safe.

### .cargo/config source replacement

No `.cargo/config.toml` or `.cargo/config` exists at the workspace root.
The `vendor/` directory is wired via `[patch]` in `Cargo.toml`, not via source
replacement. This is transparent to cargo and works the same in F-Droid's build.

### gpui-mobile's .cargo/config.toml

`vendor/gpui-mobile/.cargo/config.toml` sets `RUST_FONTCONFIG_DLOPEN=on` to avoid
linking fontconfig on Android (cross-compilation). It does not replace sources or
download binaries. The linker stanzas are commented out; cargo-ndk sets them.

### ONNX Runtime (optional `ort` feature)

The ONNX Runtime dependency is the most notable source-buildability concern:

- **`ort` crate (v2.0.0-rc.10):** Optional, behind the `ort` feature in `tang-feed`.
- **Android target:** `features = ["load-dynamic", "std", "xnnpack"]` — loads
  `libonnxruntime.so` at runtime via `dlopen`. Does NOT download binaries at build time.
- **Desktop (non-Android):** `features = ["download-binaries", "std"]` — downloads
  prebuilt binaries at build time. **This is desktop-only** and never runs in F-Droid.
- **The `.so` file** is bundled into the APK by `scripts/run.sh`. For F-Droid builds,
  `scripts/build-onnxruntime.sh` builds it from the Debian `onnxruntime_1.23.2+dfsg`
  source package, pinned by SHA-256 (`c601bdc18b542435e5a0149ca18dc353106e0ed87a38d96ed759f1a82a52ef43`).
- The APK carries `libonnxruntime.so` as a static asset. No code is downloaded at runtime.

**F-Droid conclusion for ONNX Runtime:** F-Droid runs `scripts/build-onnxruntime.sh`
as part of the build. It downloads the Debian source package (`curl`) from
`deb.debian.org`, verifies the SHA-256 against the signed `.dsc`, and compiles
from source using the NDK. This is a source build, not a prebuilt binary download.
The `load-dynamic` feature ensures `ort` does not attempt its own download.
**Safe for F-Droid, but requires the build environment to have cmake, python3,
and network access to deb.debian.org** (which F-Droid build servers provide).

**Note:** The ORT source build takes ~30 minutes on a single core. The F-Droid build
recipe in `fdroid/dev.physics515.tang.yml` should handle this via the existing
`scripts/build-onnxruntime.sh` call. Currently the recipe does not include
`build-onnxruntime.sh` explicitly; it relies on `scripts/run.sh --unsigned-apk`
which calls it when `TANG_ORT_SO` is unset (see `scripts/run.sh` lines 79–83).

## 4. Reproducibility (static analysis)

### Pinned toolchain (from scripts/release.sh and fdroid/dev.physics515.tang.yml)

| Tool | Version | How pinned |
|---|---|---|
| Rust | 1.99.0 | `RUSTUP_TOOLCHAIN` / rustup-init.sh |
| cargo-ndk | 4.1.2 | `cargo install --locked` |
| JDK | 21 | openjdk-21-jdk-headless (Debian trixie) |
| NDK | r30 (30.0.16248370) | Set in `release.sh`; mounted from host in container |
| Build container | Debian trixie | `scripts/repro/Dockerfile` |
| ONNX Runtime | 1.23.2+dfsg | Debian source package, SHA-256 pinned |

### Path remapping

`scripts/run.sh` line 69 sets:
```
RUSTFLAGS="--remap-path-prefix=$PWD=/tang --remap-path-prefix=$CH=/cargo
  --remap-path-prefix=$RH=/rustup --remap-path-prefix=$CARGO_TARGET_DIR=/target"
```

This is applied when `SHIP=1` (i.e., `--release-apk` or `--unsigned-apk`).

### SOURCE_DATE_EPOCH

Set to `git log -1 --format=%ct` for reproducible zip timestamps. TZ=UTC is
exported before zip commands.

### AllowedAPKSigningKeys

Set in `fdroid/dev.physics515.tang.yml` to the release certificate's SHA-256:
`5a4aec24f55e0f5b5bae2dc3da5002261c3459721f42cd3cefcd568dd916b0c9`.
This means F-Droid ships the signed APK from the GitHub release, not a
re-signed version.

### What is verified statically vs. needs a container build

**Verified statically (this audit):**

- Toolchain versions and pinning match between `release.sh`, the Dockerfile,
  and `fdroid/dev.physics515.tang.yml`.
- Path remapping is active for shippable builds.
- SOURCE_DATE_EPOCH and TZ=UTC are set.
- No prebuilt binary downloads at build time for shipped dependencies.
- ORT build is source-based (Debian package).

**Needs a container/release build to verify (NOT attempted — user/device legs):**

- [ ] Actual byte-identical APK between the container build and F-Droid's build.
      This requires running `scripts/release.sh --unsigned` inside the Docker
      container on the same commit, then comparing `sha256sum`.
- [ ] F-Droid CI pipeline passing (requires fdroid fork with CI enabled).
- [ ] APK installs and runs on a device (Pixel 10a).
- [ ] `apksigner verify` passes on the unsigned-then-signed APK.
- [ ] AllowedAPKSigningKeys matches the actual release APK signature.

## 5. Verdict + remaining work

### Verdict: CONDITIONAL PASS

Tang is **structurally F-Droid-fit** from a static analysis perspective:

- ✅ All shipped dependencies are FOSS with acceptable licenses.
- ✅ No build.rs downloads binaries.
- ✅ ONNX Runtime builds from Debian source (no prebuilts).
- ✅ Toolchain is pinned, paths are remapped, timestamps are fixed.
- ✅ F-Droid recipe (`fdroid/dev.physics515.tang.yml`) exists and matches
     `scripts/release.sh` in toolchain and approach.
- ✅ `AllowedAPKSigningKeys` is set for reproducible APK distribution.

### What must be resolved before the ROADMAP box can be ticked

1. **Container build verification** — Run `scripts/release.sh --unsigned` inside
   the Docker container and verify the output APK hash. This is the only way to
   confirm reproducibility. Currently untested (container not runnable on this host).
2. **F-Droid CI pipeline** — The MR to fdroiddata needs CI to pass. Currently
   blocked by GitLab account verification (see `fdroid/MR-DRAFT.md`).
3. **Inclusion policy quality point 6** — Three months of public development
   (first public commit 2026-11-23; eligible ~2027-02-23). Not yet met.
4. **Minor: tang-mobile-shim license** — Add a `license = "MIT OR Apache-2.0"`
   field to `crates/desktop/shim/Cargo.toml` for correctness (desktop-only,
   not a blocker).

### Needs human

- Run the container build (`scripts/release.sh --unsigned`).
- Verify the APK on a Pixel 10a (install, sign-in flow, basic operations).
- Submit the fdroiddata MR and trigger CI.
- Tick the ROADMAP box once container build matches and CI is green.