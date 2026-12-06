# Weather radar sources (Phase 16)

Researched and probed live 2026-12-05. Code: `crates/radar` (`tang-radar`).

## How it works
Every source's tiles are decoded back to reflectivity (dBZ, 0.5 dB steps) through that
source's published palette, so all sources share one scale. Then:

- **Merge:** for each timeline slot, each source offers its nearest frame. The tile is
  painted best source first; later sources fill only pixels still without coverage.
  US-only sources (IEM, HRRR) blank everything outside a US box so others fill it there.
- **Fallback:** a source whose frame list fails backs off (1 → 30 min) and keeps its last
  good list; a tile that fails just leaves its pixels for the next source. With every
  source down the map is empty, never an error.
- **Theme:** `Ramp::themed(soft, accent, hot, severe)` maps dBZ to the shown look's
  colours, so the radar recolours on every theme / wallpaper / workspace change.
- **Timeline:** observed every 10 min for the past 2 h, forecast every 10 min to +2 h,
  then every 30 min to the horizon (default +6 h, HRRR allows +18 h).
- **Zoom:** a source with a lower max zoom (RainViewer: 7) is upsampled from its parent
  tile; one parent fetch serves all its children.

## Sources (priority order)

| # | Source | Kind | Area | Key | Palette → dBZ | Verified live |
|---|---|---|---|---|---|---|
| 1 | IEM NEXRAD n0q mosaic | observed, 5 min, 2 h back | US | none | 256-entry palette, index i = i/2 − 32.5 dBZ; every tile pixel matched | yes |
| 2 | Rainbow Weather `precip-global` | latest + nowcast every 10 min to 4 h | global | user's | `color=dbz_u8`: dBZ = (R & 127) − 32, bit 7 = snow | no (needs key); forecast offset = minutes is inferred |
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
- Seams: where a high-priority source ends (US border), the next source's resolution and
  calibration differ; no feathering yet.
- Observed → forecast hand-off: HRRR is a model, so the first forecast frame can jump
  away from the last observed frame. A nowcast (Rainbow / WeatherAPI) avoids that.
- Snow flags from RainViewer / Rainbow are decoded but dropped (no snow colour yet).
- Rainbow and WeatherAPI paths are written from their docs and not yet called live.

`cargo run -p tang-radar --example radar_smoke -- <outdir>` (optionally with
`RAINBOW_KEY` / `WEATHERAPI_KEY`) fetches live, merges and writes themed PNGs.
`weather-radar-smoke.png`: observed, +1 h, +6 h (US, HRRR) and Europe (RainViewer).
