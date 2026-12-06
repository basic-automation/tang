# Weather radar sources (Phase 16)

Researched and probed live 2026-12-05. Code: `crates/radar` (`tang-radar`).

## How it works
Every source's tiles are decoded back to reflectivity (dBZ, 0.5 dB steps) through that
source's published palette, so all sources share one scale. Then:

- **Merge:** for each timeline slot, each source offers its nearest frame. Layers are
  composited lowest priority first; each better source fades in over a 28 px feather
  from its edge (its coverage box, or holes in its data), so borders between sources are
  a soft gradient. Where nothing lies beneath, the edge fades to clear.
  US-only sources (IEM, HRRR) blank everything outside a US box so others fill it there.
- **Fallback:** a source whose frame list fails backs off (1 → 30 min) and keeps its last
  good list; a tile that fails just leaves its pixels for the next source. With every
  source down the map is empty, never an error.
- **Theme:** `Ramp::themed(soft, accent, hot, severe)` maps dBZ to the shown look's
  colours, so the radar recolours on every theme / wallpaper / workspace change.
- **Timeline:** observed every 10 min for the past 2 h, forecast every 10 min to +2 h,
  then every 30 min to the horizon (default +6 h, HRRR allows +18 h).
- **Animation:** `Radar::frame(timeline, pos)` takes a fractional slot position. Between
  slots it morphs along the echoes' motion (32 px block matching, ±12 px), so storms
  slide instead of cross-fading.
- **Hand-off at "now":** when a forecast slot is led by a model (HRRR), its first hour
  blends from the last radar frame extrapolated along its motion into the model
  (smoothstep over 60 min), so the loop doesn't jump at "now".
- **Zoom:** a source with a lower max zoom (RainViewer: 7) is upsampled from its parent
  tile; one parent fetch serves all its children.

## Sources (priority order)

| # | Source | Kind | Area | Key | Palette → dBZ | Verified live |
|---|---|---|---|---|---|---|
| 1 | IEM NEXRAD n0q mosaic | observed, 5 min, 2 h back | US | none | 256-entry palette, index i = i/2 − 32.5 dBZ; every tile pixel matched | yes |
| 2 | Rainbow Weather `precip-global` | past 2 h (earlier snapshots) + nowcast every 10 min to 4 h | global | user's | `color=dbz_u8`: dBZ = (R & 127) − 32, bit 7 = snow | URLs checked against Rainbow's OpenAPI spec (forecast offset is **seconds**, 0–14400 step 600); not called live (needs key) |
| 3 | WeatherAPI.com radar | observed 2 h + 1 h nowcast, 5 min | US + most of Europe | user's (Pro+ plan) | legend in mm/h shipped per response → Marshall–Palmer Z = 200 R^1.6 | no (needs key) |
| 4 | RainViewer public API | observed, 10 min, 2 h back | global | none | Universal Blue table (only scheme served since 2026-01-01); every pixel matched | yes |
| 5 | IEM HRRR REFD | model forecast, 15 min to 18 h | US | none | same ramp as n0q; every pixel matched | yes |

Forecasts: **RainViewer no longer has any** (nowcast removed 2026-01-01; live list is
empty). Keyless forecasts come from HRRR (US). Outside the US a forecast needs a
Rainbow or WeatherAPI key.

## Terms and limits
- **IEM** (Iowa State): free; commercial use unstated. Credit IEM / NOAA.
- **RainViewer**: free for personal, educational, small non-commercial use; max zoom 7;
  100 requests/IP/min; no SLA.
- **Rainbow**: free tier 10k calls/month, then paused; commercial use allowed; attribution
  required; not for safety-critical use. Key should not ship in the APK — user-supplied.
- **WeatherAPI**: radar needs Pro+; tiles "free within fair use", may 429 daily; must show
  the attribution string from `radar.json`. Signed tile URLs expire after 2 h.

## Known gaps
- Motion is tile-local: echoes entering from a neighbouring tile appear with the morph
  but are not tracked across the tile border.
- Extrapolation is linear; growth and decay come only from the model blend.
- Rainbow and WeatherAPI are not yet called live (need keys); their listings are unit-tested
  against canned responses shaped like their docs / spec.
- Snow is coloured only where the source flags it (RainViewer, Rainbow); IEM radar and
  HRRR REFD carry no precipitation type, so US snow from those draws as rain.
- No base map yet: CARTO's keyless basemaps now watermark every tile "API KEY REQUIRED",
  so the page shows radar over the theme background with a you-are-here dot. Plan: bundle
  Natural Earth coastlines / borders (public domain) and draw them in theme colours.

## The page
`crates/app/src/radar_view.rs`. Centred on the Lowdown's weather place; zoom 4–9 per
page (`state.radar_zoom`). Loop: 1.6 slots/s, 4 in-betweens per slot painted off the UI
thread into a 768×1024 canvas, cross-faded 140 ms; holds 1.2 s on the last frame; paused
under reduce motion. Keys: `state.radar_rainbow_key` / `state.radar_weatherapi_key`
(no settings UI yet).

`cargo run -p tang-radar --example radar_smoke -- <outdir>` (optionally with
`RAINBOW_KEY` / `WEATHERAPI_KEY`) fetches live, merges and writes themed PNGs.
`weather-radar-loop.gif`: 30 min of radar easing into 60 min of HRRR. `weather-radar-smoke.png`: observed, +1 h, +6 h (US, HRRR) and Europe (RainViewer).
