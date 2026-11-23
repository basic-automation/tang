# ADR 0002: Display-P3 output via the window dataspace

Status: accepted (2026-11-23)

## Context

Theme colours are OKLCH and can carry chroma beyond sRGB. Before this
change every role colour was gamut-mapped to sRGB, the swapchain was
sRGB and SurfaceFlinger composited our layer as `V0_SRGB`. So no colour
outside sRGB could ever reach the Pixel 10a panel, even though it is
wide gamut (`Display.isWideColorGamut() == true`, and SurfaceFlinger lists
`ColorMode::DISPLAY_P3`).

## Options looked at

1. **Ask wgpu for a P3 swapchain colour space.** wgpu 29 has no API for it.
   `wgpu-hal-29.0.4/src/vulkan/swapchain/native.rs` hard-codes
   `VK_COLOR_SPACE_SRGB_NONLINEAR_KHR` and only uses `EXTENDED_SRGB_LINEAR_EXT`
   for `Rgba16Float`. Patching wgpu-hal to pass
   `DISPLAY_P3_NONLINEAR_EXT` would mean vendoring a second crate.
2. **`Rgba16Float` with extended linear sRGB.** wgpu can select this today,
   but GPUI blends and stores colours as encoded 8-bit values. Moving to
   linear floats would change blending and text gamma everywhere and
   double the bandwidth. Rejected.
3. **Retag the buffers with `ANativeWindow_setBuffersDataSpace(ADATASPACE_DISPLAY_P3)`.**
   This is the option we chose. The swapchain stays `Bgra8Unorm`, which
   gpui-wgpu prefers because it is a non-sRGB format, so the 8-bit values
   we write go straight to the buffer.

## Decision

- **Activity.** `LauncherActivity.onCreate` reads `Display.isWideColorGamut()`.
  If it is true, it calls `Window.setColorMode(COLOR_MODE_WIDE_COLOR_GAMUT)`,
  logs `display isWideColorGamut=… colorMode=…`, and exposes the result as
  `LauncherBridge.wideColorGamut()`. We set this in code, not in the manifest.
- **Surface** (`vendor/gpui-mobile/src/android/window.rs`).
  - Android's Vulkan loader turns the swapchain's `SRGB_NONLINEAR` into
    `ADATASPACE_SRGB` when it creates the swapchain.
  - The dataspace is per-`Surface` state that is read at `queueBuffer`.
    `AndroidWindow::draw` therefore retags the window as `DISPLAY_P3` before
    every frame, which also covers swapchain recreation.
  - The function is looked up with `dlopen("libandroid.so")` + `dlsym`.
    `dlsym(RTLD_DEFAULT, …)` returned null in our namespace on the device,
    and the first attempt fell back to sRGB because of it.
  - Success is checked with `ANativeWindow_getBuffersDataSpace`. If the
    lookup or the call fails, the window is set back to `ADATASPACE_SRGB`
    and the state is reported as failed.
  - The API is `gpui_mobile::request_display_p3(bool)` /
    `display_p3_state() -> Option<bool>`.
- **Colours.**
  - `launcher_theme::set_output_gamut(Gamut)` picks the encoding for the
    `Theme` roles (`bg`, `surface`, `text`, …) and for
    `Oklch::to_rgb_in(gamut)`.
  - Hex theme colours look the same in both modes, because they are only
    re-encoded. OKLCH colours beyond sRGB now show.
- **Icons.** Icons are sRGB bitmaps. In P3 mode `to_render_image` re-encodes
  their pixels with `launcher_theme::srgb8_to_p3_in_place`, using LUT decode,
  a 3x3 matrix in linear light and a 4096-entry encode LUT. The on-disk
  icon cache stays sRGB.
- **Config.** `display_gamut = "auto" | "srgb" | "p3"` in config.toml defaults
  to `auto`, which means P3 only when the display reports wide gamut. It is
  read at startup only. The app sets the P3 encoding optimistically on the
  first frame. If tagging fails, `render` switches back to sRGB, drops the
  decoded icons so they are decoded again, and redraws.

## Evidence (Pixel 10a, 2026-11-23)

- Logcat:
  - `display isWideColorGamut=true colorMode=1`
  - `display gamut: config=Auto display_wide=true -> display-p3`
  - `window dataspace = DISPLAY_P3 (0x88a0000)`
- `dumpsys SurfaceFlinger`:
  - Our full-screen SurfaceView layer reports `dataspace=DISPLAY_P3 (143261696)`.
  - The display switches to `colorMode=DISPLAY_P3 (9)`.
  - With `display_gamut = "srgb"` it stays at `colorMode=SRGB (7)` / `V0_SRGB`.
- Test theme with background `oklch(0.55 0.22 145)`, sampled from P3-tagged
  screencaps:

  | Mode | Background P3 bytes | Linear sRGB | In sRGB? |
  |------|---------------------|-------------|----------|
  | p3   | (60,159,42)         | (-0.023, 0.359, -0.003) | No, red and blue are below zero |
  | srgb | (72,157,45)         | (0.004, 0.349, 0.001)   | Yes |

- Icons: the same result list in both modes differs by at most 0.8/255 mean
  per icon in the composited output. Icons look the same and are not
  over-saturated.

## Consequences and limits

- The wallpaper (Monet) palette is still generated inside sRGB
  (`tang-palette` `GAMUT = Srgb`). Only hand-written OKLCH themes go beyond
  sRGB today. Generating it in P3 would be a separate change, because the
  contrast checks would need to run per output gamut.
- Icon edge pixels are premultiplied, and they are converted as stored.
  This is exact for opaque and grey pixels and approximate for coloured
  anti-aliased edges.
- The retag runs before each frame and is read back with
  `getBuffersDataSpace` before the frame is queued. If a future Android
  re-asserted the swapchain dataspace inside `queueBuffer` itself, that
  read-back could still pass while frames went out as sRGB. Re-check
  `dumpsys SurfaceFlinger` after OS updates.
- A wide-colour window mode can make the panel switch colour modes, which
  may cost a little power. Use `display_gamut = "srgb"` to opt out of the P3
  dataspace. The window colour mode is still requested whenever the display
  is wide gamut.
