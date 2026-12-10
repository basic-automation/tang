# Tang v2 look — renders

Rendered from the `v2.0-design` build on desktop (`TANG_EMBOSS=1 scripts/desktop.sh --headless`, background = Theme colour (`paper`)).

**Current** (match the implementation; re-render when the shader changes):
- `shader-glass-dock-desktop.png`: home. Paper with grain, raised Lowdown card and icon cups, light glass dock and command bar tinted with the theme background, wordmark shadow cast by the tilt light.
- `shader-folder-palette-desktop.png`: an open dock folder. The same glass shader as the dock (blur and warp of the frame behind), floating over everything, with a glass name pill.

What the renders can't show: tilt-driven glare (the light follows the gravity sensor; roll is eased all the way round), and the wallpaper peeking through the paper. That is about 5% on flat paper, rising to 30% under the glare, and a quarter of that inside cups.

**History** (superseded steps, kept for reference): `shader-paper`, `shader-keycap`, `shader-light-over-ui`, `shader-grain-over-wallpaper`, `shader-wallpaper-phone`, `neo-*`.
