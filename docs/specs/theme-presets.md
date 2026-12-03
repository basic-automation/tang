# Theme presets: themes stamp a look, the user owns it

Status: spec, not implemented. Base: `tonight-integration` e86a7a8.

## Curated themes (2026-12-03)

A theme is a curated **wallpaper set + icon style + icon shape + colours**. Tang ships five, in picker order after Wallpaper (auto); imported Omarchy folders follow:

| Theme | Wallpapers | Icon style | Icon shape |
|---|---|---|---|
| Stone | 4 (`android/assets/bundles/stone/1..4.webp`) | Tinted | Bevel |
| Wood | 4 | Original | Rounded |
| Steel | 4 | Tinted | Notch |
| Craft | 4 | Original | Scoop |
| Tang | 4 | Original | Leaf |

Every theme has a **light and a dark palette** (`crates/theme/themes/‹id›-light.toml` / `‹id›-dark.toml`, hand-tuned in design/tools/lib.py; slots the design doesn't set come from `tang-palette`). Light/dark is the look's own setting (`Look::dark`, Settings → Look & theme → Dark mode): wallpapers only suggest it when a theme is applied (backgrounds 1–2 light, 3–4 dark), and cycling or adopting a wallpaper never flips it. Applying a theme copies both palettes into `ColorSrc::Fixed { palette, other }`, so switching light/dark never re-reads the bundle. Applying a theme also stamps the look (wallpaper, colours, icon style, light/dark) and copies the shape into the Icon shape setting (`HomePrefs::icon_shape`); a staged switch pre-renders icons with the new mask so style, shape and colours land in one frame. Imported folders may set `shape = "‹name›"` in `tang.toml`; without it the user's shape is left alone. Imported themes have one palette, used for both modes. Wallpaper (auto) has both too: the Dark mode switch sets its generator mode (`tang-palette --light/--dark` equivalent), and an untouched auto look follows Android's wallpaper dark/light hint.

Icon shapes use CSS Borders 4 `corner-shape` (`tang_theme::corner_shape`: per-corner radius box + superellipse(K), e = 2^K). All shape geometry lives in `tang_theme::bundle::IconShape::corners` (radius fraction, K per corner [TL, TR, BR, BL]): Circle 0.5/K 1; Squircle 0.5/K log₂ 3 (one |x|³ + |y|³ = 1 outline); Rounded 0.30/K 1; Square 0.06/K 1; Teardrop 0.5/K 1 with BR 0.12; Bevel 0.22/K 0; Notch 0.16/K −∞ (checked at 24 dp: reads as a notched square, no small-size easing); Scoop 0.24/K −1; Leaf TL and BR 0.5/K 1, TR and BL square. Theme defaults: Stone Bevel, Wood Rounded, Steel Notch, Craft Scoop, Tang Leaf. Shapes GPUI can't round (squircle) are filled from a cached rasterised outline (`tang_ui::icon_fill`); Android masks icons with the same math (`LauncherBridge.cornerShapePath`). Retro Stripe, Outrun and the bundled Omarchy themes are gone: a config or workspace naming one resolves to Wallpaper (auto), and a look already stamped from one keeps its copied values (the picker shows the id as "gone").

The examples below still use the old `retro-stripe` id.

## Problem

User report: "If I have a theme selected, changing the wallpaper doesn't change the wallpaper. Themes should just apply presets; the user should be able to edit them independently."

Root causes in today's code:

1. Under any fixed bundle, `refresh_wallpaper` returns early (`ui.rs:1551-1555`). The user's new image hangs, but the UI keeps the bundle's `colors.toml` palette, so picking a theme silently means "fixed colours".
2. `sync_system_wallpaper` re-hangs the bundle image whenever the dedupe key moves (workspace switch, `theme_next`, re-pick, re-import, size change, failed-set reset). Nothing records that the user replaced it, so the change looks reverted.
3. Wallpaper, colours, icons and background index are all keyed off the bundle id. No field can hold one of them independently.
4. A themed workspace followed by an auto workspace leaves the theme's image up, because `wallpaper_wanted` returns `None` for System. The user's own wallpaper is never remembered.

## Model

A **theme** (bundle) is a **preset**: a read-only recipe. A **look** is the live, editable state of one workspace. Applying a theme copies its values into the look once. After that, nothing reads the bundle to decide what to show. Every look field is edited on its own and is never reverted.

```
Bundle (read-only preset)          Look (per workspace, user-owned)
  backdrop + backgrounds[i]  ─copy→  wallpaper : WallpaperSrc
  theme_at(i) / colors.toml  ─copy→  colors    : ColorSrc
  icons                      ─copy→  icons     : IconStyle
  id, content fingerprint    ─copy→  preset    : PresetStamp (provenance only)
```

### Look fields

- `wallpaper: WallpaperSrc`
  - `System`: Tang does not set anything. The look keeps whatever the system wallpaper is. This is today's "Wallpaper (auto)".
  - `Bundle { id, bg }`: one of a bundle's images, or its generated ridges. It is resolved from the bundle directory at hang time, and the bytes are cached (see Edge cases).
  - `File { path }`: an image Tang owns, copied to `files/looks/<ws>/<hash>.<ext>`. It is used for adopted external wallpapers and future in-Tang picks.
- `colors: ColorSrc`
  - `Wallpaper { mode, vibrance, hue_shift }`: Monet/seed from the current system wallpaper. It absorbs today's `config.palette_mode` and `palette` so that they become per-look.
  - `Fixed { palette: Theme }`: a frozen copy of the palette, light/dark included. It is copied out of the bundle, not referenced.
- `icons: IconStyle`: Original, Tinted or Pack(pkg).
- `preset: Option<PresetStamp>`: `{ id, bg, fingerprint }` of the last applied theme. It is used only for the picker label and "re-apply". `None` means the look was never stamped, or the user cleared it.

**Modified** is derived and never stored. It is true when any field differs from what `stamp(preset)` would produce: `look != Look::from_preset(bundle, bg)`. If the bundle is missing, compare against the cached stamp values (see Edge cases).

### Per-workspace looks

- Every workspace has exactly one look. A new workspace clones the look of the workspace it was created from.
- Switching workspace slides between the two looks: the palette uses the existing `slide_from` / `step_slide_theme`, and the wallpaper is hung from the target look's `wallpaper`.
- An `inherit = true` look (migrated from `theme = "default"`) follows the **default look** in `state.toml`. Any edit on an inheriting workspace forks it, so it becomes its own look with `inherit = false`. The picker says this before the first edit (see UI).

## TOML schema

### `state.toml` (new)

```toml
[looks.default]                 # target of inherit = true
wallpaper = { kind = "bundle", id = "retro-stripe", bg = 2 }
colors    = { kind = "fixed", palette = { ... } }  # full Theme, inline
icons     = "tinted"
preset    = { id = "retro-stripe", bg = 2, fingerprint = "a1b2..." }

[looks."ws-<uuid>"]
inherit   = false
wallpaper = { kind = "file", path = "looks/ws-<uuid>/9f3e.jpg" }
colors    = { kind = "wallpaper", mode = "tonal", vibrance = 0.0, hue_shift = 0.0 }
icons     = "original"
preset    = { id = "retro-stripe", bg = 2, fingerprint = "a1b2..." }   # still shows "Retro Stripe, remixed"

[user_wallpaper]                # the user's own system wallpaper before Tang's first hang
path = "looks/_user/orig.jpg"
```

- Looks are keyed by workspace id, not name, so renames are safe. If workspaces do not have stable ids yet, add a `id` field to `layout.toml` `Workspace` with a uuid on load.
- The `Fixed` palette is stored inline, so a deleted bundle does not change anything.

### `layout.toml`

- `Workspace.theme` stays readable and is **no longer written** after migration. It is kept for one release so a downgrade still finds a theme, then removed.

### `config.toml`

- `theme`, `palette_mode` and `palette` stay readable, are used only by migration, and are no longer written. `[looks.default]` replaces them.

### Retired from `state.toml`

- `bundle_bg` and `bundle_icons` are read once by migration and then dropped. `theme_next` (long-press cycle) now edits the current look: `wallpaper.bg += 1`. When `colors` is `Fixed` and still equal to the stamp, it also moves the palette to `theme_at(bg)`, so the stamp follows. Otherwise only the wallpaper moves.

## Fresh install

With no `config.toml` (a fresh install), Tang writes the default config with `theme = "tang"` and applies the Tang preset (`bundle::FIRST_RUN`) to the home look as a picker tap would: background 1, light mode, Original icons, Leaf shape, and the system wallpaper set. An existing install never takes this path. If its config names a removed theme (Retro Stripe, Outrun, a built-in Omarchy theme), it falls back to Wallpaper (auto), and its colours keep following the wallpaper it already has.

## Migration (first run, one-shot, idempotent)

Gate: `state.toml` has no `[looks]` table. Output must render pixel-identical to the previous build.

For the default look, and then for each workspace:

1. Resolve the bundle as today: `Workspace.theme`, or `"default"` → `config.theme` → `bundle::resolve`. An unknown id falls back to auto.
2. `bg = bundle_bg[id]` (default 0). `icons = bundle_icons[id]`, otherwise `bundle.icons`. The existing `migrate_icon_style` runs first.
3. Build the look:
   - **Auto bundle**: wallpaper `System`, colors `Wallpaper{config.palette_mode, config.palette}`, icons as above, preset `{id: "wallpaper"}`.
   - **Fixed bundle**: wallpaper `Bundle{id, bg}`, colors `Fixed{theme_at(bg)}`, icons as above, preset `{id, bg, fingerprint}`.
4. A workspace whose `theme == "default"` gets `inherit = true`. Otherwise it gets its own look.
5. Keep `cache/system-wallpaper.key` as is. The new key (below) is computed from the look, and for a migrated `Bundle{id,bg}` it **must equal** the old `{id}#{bg}@{w}x{h}+fp` string, so the first run does not re-hang.
6. Write `state.toml` atomically, then stop writing the legacy fields. Back up `state.toml`, `config.toml` and `layout.toml` to `*.pre-looks` first.

Tests (`tang-core`): every legacy combination (auto, fixed, per-ws override, `"default"`, unknown id, Retro Stripe bg 3 with a Pack icon override) migrates to the expected look. Running the migration twice is a no-op. The migrated wallpaper key equals the legacy key.

## Runtime behaviour

### Colours

- `apply_look(look)` replaces `apply_bundle`.
  - `ColorSrc::Wallpaper` → `wallpaper_theme`, or `refresh_wallpaper`.
  - `ColorSrc::Fixed` → `set_generated(palette)`.
- `refresh_wallpaper` checks `look.colors` instead of `bundle_is_wallpaper()`. A `Fixed` look still records the new seed, so that switching that look to "from wallpaper" is instant.

### Wallpaper sync

- `wallpaper_wanted(look)`:
  - `System` → `None`, except right after leaving a Tang-set look. In that case it hangs `user_wallpaper` once, if known (this fixes root cause 4).
  - `Bundle` → image or ridges, as today.
  - `File` → that file.
- The key becomes `look_key = src_key@{w}x{h}+fp`. For `Bundle` this is the legacy key. For `File` it is `file:{hash}`.
- `WallSync` is unchanged otherwise. Re-hangs now happen only when the *look* changes, and the look only changes when the user edits it or adopts a wallpaper, so nothing gets reverted.

### External wallpaper changes (the reported bug)

Trigger: `onColorsChanged` → `nativeThemeChanged` (system flag), plus a check on Resumed and Recreated.

1. Ask the bridge for the current system wallpaper id (`WallpaperManager.getWallpaperId(FLAG_SYSTEM)`), a new bridge call. Compare it with the id recorded after Tang's last successful `setSystemWallpaper`, which is persisted next to `system-wallpaper.key`.
2. If the ids are equal, the change is Tang's own. Ignore it, apart from the colour refresh.
3. If they differ, the user changed the wallpaper outside Tang:
   - Copy the image into `files/looks/<ws>/` (`peekDrawable` or `getWallpaperFile`; this needs `READ_WALLPAPER_INTERNAL` or falls back to a downscaled `peekDrawable` render). Set `look.wallpaper = File{path}`. If the copy fails, set `System`.
   - If `look.colors` is `Fixed`, switch it to `Wallpaper{...}`, keeping the last `Wallpaper` tuning or the defaults. That is the user's explicit ask: a new wallpaper means new colours. Toast with an undo action that restores `Fixed`.
   - Persist `want = look_key` so `WallSync` treats the image as already hung.
   - The look is now Modified. The preset stays stamped.
   - This applies only to the **current** workspace. Other workspaces keep their own wallpapers and re-hang them on switch, which is the per-workspace contract.
4. Lock-only changes (`which == FLAG_LOCK`) are ignored. [Guessing] Whether the callback's `which` is reliable on the 10a is unverified; the id comparison in step 1 is the primary guard.
5. The first time Tang ever hangs a wallpaper, it copies the current system wallpaper to `user_wallpaper` first.

## Theme picker UI (`edit_view.rs`)

The section header shows the current workspace's look state.

| State | Header line | Theme card | Actions |
|---|---|---|---|
| Applied, unmodified | **Retro Stripe** | check badge on that card | none |
| Modified | **Retro Stripe, remixed** · "You changed the thang, it's your own gang" | dashed ring + small "remixed" chip on that card | **Re-apply**: "Snap back, Jack, put the preset back"; **Forget preset**: clears the stamp |
| No preset (cleared, or adopted with no stamp) | **Your own thang** | no card selected | none |
| Inheriting default | small line "Riding the default gang" | as for the default look | first edit shows a confirm: "Fork it? This workspace gets its own thang" |

Below the theme cards, a new **Look** group has three independent rows, each editable without touching the others:

- **Wallpaper**: preview thumb. Tapping opens a sheet with "Pick from the system" (today's `openWallpaper`; the result is adopted through the external-change path), the bundle images of the stamped preset, and "Leave it to the system" (`System`).
- **Colours**: segmented control "From the wallpaper (bang!)" / "Fixed (from the preset)". Under From the wallpaper, the existing palette mode, vibrance and hue sliders move here from config. Fixed offers the preset palette, or keeps the current one.
- **Icons**: the existing Original / Tinted / Pack row, moved here and now per look.

Tapping a theme card on a **modified** look applies the preset immediately (no dialog), and the toast offers undo: "Preset slapped on. Undo if you want your old thang". The previous look is kept for 6 s so undo can restore it. Copy is final-draft Tang voice; tweak in the copy pass, keep the rhymes.

The "Set lock screen too" row is unchanged.

## Motion (nothing pops; `check-pops.sh` allowlist stays empty)

| Change | Motion |
|---|---|
| Apply preset / re-apply / undo | palette lerp via `step_palette_lerp` (existing duration); icons cross-fade through `stage_bundle` pre-render; wallpaper hangs after the lerp starts |
| Colours source toggle | palette lerp old→new; slider block expands/collapses with height + fade (standard sheet curve) |
| Header text Applied ↔ remixed ↔ Your own thang | cross-fade + 4 dp vertical slide |
| Card badge check ↔ dashed ring ↔ none | scale 0.8→1 + fade in; reverse to exit |
| Re-apply / Forget preset buttons | fade + height expand on entering Modified, collapse on leaving |
| Wallpaper sheet | standard sheet enter/exit |
| Wallpaper thumb change | cross-fade |
| External wallpaper adopted | palette lerp to new seed colours; toast slides in/out |
| Toast with undo | existing toast enter/exit |
| Fork confirm | existing dialog enter/exit |
| Workspace switch | existing slide; look palette slides with it |

## Edge cases

- **Bundle removed.** The look is unaffected: `Fixed` palettes are inline, and the `Bundle{id,bg}` wallpaper uses the cached render `cache/looks/<id>-<bg>-<fp>.png`, written at every successful hang. If the cache is also missing, convert to `System` and toast "That theme went bang, wallpaper's back to the system gang". The preset stamp stays as a label with "(gone)", Re-apply is hidden, and Modified compares against the stamp's cached values.
- **Bundle updated** (fingerprint differs from the stamp). Nothing changes automatically. The card shows an "update" dot, and Re-apply pulls the new version. The wallpaper key includes the stamp fingerprint, not the live one, so an update never re-hangs on its own.
- **`bg` out of range** after an update: clamp to 0 when re-applying. An existing look keeps the cached image.
- **Auto "Wallpaper" theme as preset.** Apply sets wallpaper `System`, colours `Wallpaper{defaults}`, and icons from the bundle. On a workspace leaving a Tang-hung image, it restores `user_wallpaper`, if known.
- **Two workspaces, same preset, one remixed.** The stamps are independent, so only one shows "remixed".
- **Wallpaper changed while Tang is dead.** It is caught on Resumed/Recreated by the wallpaper-id comparison.
- **Wallpaper changed while a slide or stage is in flight.** Adoption is deferred until `sync_system_wallpaper` is idle.
- **Live wallpaper set externally.** There is no bitmap to copy. Set wallpaper `System` and colours `Wallpaper`, and Tang never hangs over it until the user picks again.
- **Set fails** (`setSystemWallpaper` error): unchanged `WallSync` retry. The look is not modified.
- **Downgrade.** Legacy fields are still readable for one release; looks are ignored by old builds.

## Code touch list

- `crates/core`: `Look`, `WallpaperSrc`, `ColorSrc`, `PresetStamp`, the migration and tests; workspace ids; `workspace_theme` → `workspace_look`. Keep the existing `workspace_theme` tests until removal.
- `crates/theme`: `Look::from_preset(&Bundle, bg)`, and `PartialEq` on `Theme`.
- `crates/app/src/bundle_view.rs`: `apply_look`, `wallpaper_wanted(look)`, `look_key` (keep the `wallpaper_key` / `WallSync` tests green and add the legacy-equality test), `theme_next` on the look, and the adopt-external path.
- `crates/app/src/ui.rs`: `refresh_wallpaper` gate, theme-changed handler → adopt.
- `LauncherBridge.java`: `getWallpaperId`, `copySystemWallpaper(path)`.
- `edit_view.rs`: picker states and the Look group.

## Verify

`cargo ndk -t arm64-v8a -P 31 check -p launcher`; `cargo test -p tang-core`; `cargo test -p tang-theme`; `./scripts/check-pops.sh .`. Device checks, added to ROADMAP Phase 8 when this lands: an external wallpaper change under Retro Stripe is adopted with colours re-derived and no revert after switching away and back; re-apply restores the exact preset; first run after upgrade shows no visual change and no re-hang.
