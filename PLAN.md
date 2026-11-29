# Launcher — Plan

A GrapheneOS home-screen launcher in Rust. Omarchy's look, search-first flow and
workspaces; Pixel Launcher's dock, swipe-up drawer, search bar, The Lowdown and
icon theming. Test device: Pixel 10a.

## Hard constraints

- A launcher is an Android `Activity` handling `android.intent.action.MAIN` +
  `category.HOME`. App list, launching, shortcuts, wallpaper live in Java
  framework APIs (`LauncherApps`, `PackageManager`, `WallpaperManager`) —
  reached from Rust via JNI or a thin Kotlin/Java shell.
- Gesture-nav Recents/overview and app open/close animations belong to the
  system launcher (GrapheneOS Launcher3/QuickStep). Out of scope unless we ship
  a custom OS build.
- No Google services: The Lowdown is built from local sources only (clock,
  calendar provider, battery, optional open weather API).
- Widgets (`AppWidgetHost` / RemoteViews) are not drawable by a Rust renderer.
  Deferred past v1.

## Architecture

```
┌─────────────────────────── APK ───────────────────────────┐
│ AndroidManifest (HOME activity)                           │
│ Thin shell (Java/Kotlin, small) ── JNI ──┐                │
│   LauncherApps, launch intents, icons,   │                │
│   wallpaper colors, insets, calendar     │                │
│                                          ▼                │
│ Rust (libbaseline.so)                                     │
│   core/    app index, fuzzy search, workspaces, config    │
│   theme/   Omarchy-style TOML themes, icon theming        │
│   ui/      GPUI (via gpui-mobile) — fallback: Slint       │
│   android/ JNI bridge, lifecycle                          │
└───────────────────────────────────────────────────────────┘
```

Rule: `core` and `theme` have zero Android or UI deps, so they're unit-tested
on desktop and survive a UI-toolkit swap.

## UI toolkit risk

GPUI has no official Android backend. Community crate `gpui-mobile` (0.1)
targets arm64 / API 26+ / Vulkan. Expect to own: touch input, fling/scroll
physics, IME, insets, lifecycle (pause/resume surface loss).

**Go/no-go spike (milestone 1)** must prove, on the 10a:
1. Installs and is selectable as Home.
2. Renders a GPUI view at 120 Hz without jank.
3. Scrolls a list of ~200 items with fling.
4. Text input via soft keyboard into a search field.
5. Survives pause/resume and rotation.

Fail → switch `ui/` to Slint; `core`/`theme` unchanged.

## Milestones

1. **Toolchain + spike** — NDK, cargo-ndk, APK packaging, adb install; spike above.
2. **Search-first core** — enumerate apps, fuzzy search, launch; theme loaded
   from TOML; swap themes live.
3. **Pixel shell** — home page, dock, search bar, swipe-up drawer with
   spring animation, long-press app menu (app info, uninstall, shortcuts).
4. **Workspaces** — horizontal swipe between named app sets; edit mode.
5. **The Lowdown + icon theming** — date/next event/battery/weather;
   monochrome themed icons from adaptive icons.
6. **Polish** — haptics, accessibility, settings screen, backup/export config.
7. **Later** — widgets, notification dots.

## Toolchain (this machine)

- Rust target `aarch64-linux-android`, `cargo-ndk`
- `ANDROID_HOME=~/Android/Sdk`: cmdline-tools, platform-tools, NDK r30,
  platform android-36, build-tools
- Phone: Developer options → USB debugging (done by hand on device)

## Open questions

- Project name.
- Theme format: reuse Omarchy's theme files directly (colors.toml etc.) so the
  phone follows the desktop theme?
- Keyboard-first on phone: does search open on home with the keyboard up
  (type-to-launch), or only on swipe/tap?
