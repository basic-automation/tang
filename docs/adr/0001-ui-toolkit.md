# ADR 0001 — UI toolkit: GPUI via gpui-mobile

**Status:** Accepted · 2026-11-23
**Decision:** Build the launcher UI on GPUI (`gpui-pre` 0.3.6) using the
`gpui-mobile` Android platform layer, pinned by git rev. Slint remains the
fallback; `core/` and `theme/` stay UI-agnostic so a swap is contained.

## Spike results (Pixel 10a, GrapheneOS)

| Check | Result |
|---|---|
| Selectable as Home | ✅ set as default Home app; Home button lands on it |
| Full-screen render | ✅ Vulkan on Mali-G715; crisp text; system fonts load |
| 200-item list + fling | ✅ momentum continues ~30 rows past release; frame ≈16.6 ms = display cap (Smooth Display off → 60 Hz). 120 Hz not yet measured |
| Soft-keyboard text | ✅ after adding `GpuiInputActivity` (Java); live filtering works; list resizes above IME |
| Pause/resume, lock/unlock, rotation | ✅ surface torn down / rebuilt cleanly, same process |

## Consequences / known issues

1. **Not pure Rust.** IME needs a Java `NativeActivity` subclass
   (`android/java/dev/gpui/mobile/GpuiInputActivity.java`, vendored,
   Apache-2.0). The APK carries `classes.dex`. This is the "thin shell" from
   PLAN.md; LauncherApps/icons will live here too.
2. **In-process relaunch panic.** If Android re-creates the activity in the
   same process (e.g. SystemUI relaunch after an app update), `android_main`
   runs again and gpui-mobile's one-shot globals make GPUI panic
   (`must construct App on main thread`). For a Home app this must be fixed
   before daily use: patch upstream to reset platform state, or detect the
   second entry and restart the process. Tracked for Phase 3.
3. **Young dependency.** crates.io `gpui-mobile` 0.1.0 is a placeholder; real
   code is git-only. Pin revs; expect to carry patches (fork if needed).
4. **Insets.** Fullscreen theme reports 0 insets; when we move to
   edge-to-edge with visible status bar, re-verify inset handling.
5. **Missing optional Java helpers** (`GpuiPlatformView`) log errors on touch
   but are harmless; silence or vendor later.
6. Emoji: system font is COLR v1; gpui-mobile wants a bundled CBDT font asset
   for emoji. Only matters if app names contain emoji.

## Re-open if

- 120 Hz testing shows dropped frames under fling, or
- the relaunch bug can't be fixed without forking most of gpui-mobile.
