# Themes and looks

A **theme** is a preset: a set of backgrounds, colours, an icon style and an
icon shape. Applying one copies those values into your workspace. After that,
each part can be changed on its own, and the preset is never edited behind
your back.

## Presets

| Theme | Icons | Shape |
|---|---|---|
| Wallpaper (auto) | follows your wallpaper | — |
| Stone | Tinted | Bevel |
| Wood | Original | Rounded |
| Steel | Tinted | Notch |
| Craft | Original | Scoop |
| Tang | Original | Leaf |

- Each preset has four backgrounds. Backgrounds 1–2 lean light and 3–4 lean
  dark. `>theme next` cycles through them.
- A fresh install starts on Tang, background 1, light.
- Themes you import come after the presets, in A–Z order.

## Looks are per workspace

In **Look & theme**, each workspace sets two things:

- **Wallpaper**:
  - "Pick from the system"
  - "The preset's own"
  - "Leave it to the system"
- **Colours**: "From the wallpaper" or "Fixed".

Changing a theme or wallpaper sets the real Android system wallpaper. Tang
never paints its own backdrop over it.

Picking a new wallpaper never flips dark mode.

Preset actions:
- **Restore preset**
- **Forget preset**
- **Undo: restore previous look**
- **Next background**

A workspace you've never customised follows **Default**.

## Wallpaper palettes

Tang builds palettes in OKLCH from the current wallpaper, and they're
Display-P3 aware. Every text colour is checked against WCAG AA. Tune them in
`config.toml`:

```toml
palette_mode = "wallpaper"   # wallpaper (default) | system | dark | light

[palette]
vibrance = "auto"            # or a fixed number
hue_shift = 8                # degrees named colours lean toward the wallpaper's hue, 0–20
```

## Icons

- **Style**: Original, Tinted, or an icon pack. Packs are found by package
  (ADW and Nova formats).
- **Shape**: System, Circle, Squircle, Rounded, Square, Teardrop, Bevel,
  Notch, Scoop or Leaf.

## Importing your own theme

**Look & theme › Import…** opens Android's folder picker. Choose a folder laid
out like this (zip files aren't supported):

```
my-theme/
├── colors.toml          # required: the palette (background, foreground, accent and friends)
├── tang.toml            # optional
└── backgrounds/
    ├── 1-dunes.webp     # svg, png, jpg, webp or avif
    └── 1-dunes.toml     # optional: colours just for this background
```

```toml
# tang.toml
name = "Dunes"
icons = "tinted"      # original | tinted
shape = "squircle"
```

What happens on import:
- **Contrast is fixed for you**: text is pushed to a 4.5:1 contrast ratio,
  and accent and dim text to 3:1. Only lightness changes, so hues survive.
- **Icons**: imported themes default to tinted icons.
- **Same id as a built-in**: your theme replaces the built-in one.
- **Backups**: your imported themes' `colors.toml` files go into the
  settings export (see [Settings, backup and safe mode](settings-and-backup.md)).
