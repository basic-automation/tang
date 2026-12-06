//! The five radar sources. Each lists its frames and serves tiles already decoded to
//! dBZ codes. Endpoints and palettes were checked live on 2026-12-05 except where a
//! comment says otherwise (the keyed sources could not be called without a key).

use crate::decode::{self, Palette};
use crate::http::Fetch;
use crate::time::{compact, parse_utc};
use crate::{BBox, Tile, CONUS};
use serde_json::Value;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind { Observed, Forecast }

#[derive(Clone, Debug, PartialEq)]
pub struct Frame { pub time: i64, pub kind: Kind, /// URL template with {z} {x} {y}
    pub url: String }

pub trait Source: Send + Sync {
    fn id(&self) -> &'static str;
    /// Shown under the map; every provider asks for credit.
    fn attribution(&self) -> &'static str;
    fn max_zoom(&self) -> u8;
    /// `Some` when transparent pixels only mean "dry" inside this box.
    fn coverage(&self) -> Option<BBox> { None }
    /// Least seconds between frame-list refreshes (metered keys: every new list
    /// means every frame's tiles are fetched again).
    fn min_refresh_s(&self) -> i64 { 0 }
    /// A numerical weather model, not radar or a radar nowcast (eases in after "now").
    fn is_model(&self) -> bool { false }
    fn frames(&self, f: &dyn Fetch, now: i64) -> Result<Vec<Frame>, String>;
    /// z ≤ max_zoom. Pixels outside `coverage` come back as NO_DATA.
    fn tile(&self, f: &dyn Fetch, frame: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String>;
}

fn json(f: &dyn Fetch, url: &str, h: &[(&str, &str)]) -> Result<Value, String> {
    serde_json::from_slice(&f.get(url, h)?).map_err(|e| format!("json: {e}"))
}
fn fill(t: &str, z: u8, x: u32, y: u32) -> String { t.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string()) }

const IEM: &str = "https://mesonet.agron.iastate.edu";

/// Iowa Environmental Mesonet NEXRAD base-reflectivity mosaic (n0q), US.
pub struct IemNexrad { pal: Palette, pub past_minutes: i64 }
impl Default for IemNexrad { fn default() -> Self { Self { pal: decode::iem_n0q(), past_minutes: 120 } } }

impl Source for IemNexrad {
    fn id(&self) -> &'static str { "iem-nexrad" }
    fn attribution(&self) -> &'static str { "NEXRAD mosaic: Iowa Environmental Mesonet" }
    fn max_zoom(&self) -> u8 { 8 } // n0q is a ≈0.5 km grid: deeper zooms upsample smoothly here
    fn min_refresh_s(&self) -> i64 { 300 } // a new mosaic every 5 min
    fn coverage(&self) -> Option<BBox> { Some(CONUS) }
    fn frames(&self, f: &dyn Fetch, _now: i64) -> Result<Vec<Frame>, String> {
        let v = json(f, &format!("{IEM}/data/gis/images/4326/USCOMP/n0q_0.json"), &[])?;
        let latest = v["meta"]["valid"].as_str().and_then(parse_utc).ok_or("n0q_0.json: no valid time")?;
        Ok((0..=self.past_minutes / 5).rev().map(|k| latest - k * 300).map(|t| Frame {
            time: t, kind: Kind::Observed,
            url: format!("{IEM}/cache/tile.py/1.0.0/nexrad-n0q-900913::USCOMP-N0Q-{}/{{z}}/{{x}}/{{y}}.png", compact(t)),
        }).collect())
    }
    fn tile(&self, f: &dyn Fetch, fr: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String> {
        let mut t = self.pal.decode(&decode::rgba(&f.get(&fill(&fr.url, z, x, y), &[])?)?, z, x, y);
        t.clip(&CONUS);
        Ok(t)
    }
}

/// IEM's tiles of the NCEP HRRR model's simulated reflectivity (REFD, 1 km AGL):
/// forecast every 15 min out to 18 h, US. Same colour ramp as n0q.
pub struct IemHrrr { pal: Palette }
impl Default for IemHrrr { fn default() -> Self { Self { pal: decode::iem_n0q() } } }

impl Source for IemHrrr {
    fn id(&self) -> &'static str { "iem-hrrr" }
    fn attribution(&self) -> &'static str { "HRRR forecast: NOAA/NCEP via Iowa Environmental Mesonet" }
    fn is_model(&self) -> bool { true }
    fn max_zoom(&self) -> u8 { 7 } // HRRR is a 3 km grid
    fn min_refresh_s(&self) -> i64 { 1800 } // hourly runs
    fn coverage(&self) -> Option<BBox> { Some(CONUS) }
    fn frames(&self, f: &dyn Fetch, now: i64) -> Result<Vec<Frame>, String> {
        // The 18 h file appears once a run is fully processed, so every minute below exists.
        let v = json(f, &format!("{IEM}/data/gis/images/4326/hrrr/refd_1080.json"), &[])?;
        let init = v["model_init_utc"].as_str().and_then(parse_utc).ok_or("refd_1080.json: no init time")?;
        Ok((1..=72).map(|k| k * 15).filter(|m| init + m * 60 > now - 450).map(|m| Frame {
            time: init + m * 60, kind: Kind::Forecast,
            url: format!("{IEM}/cache/tile.py/1.0.0/hrrr::REFD-F{m:04}-{}/{{z}}/{{x}}/{{y}}.png", compact(init)),
        }).collect())
    }
    fn tile(&self, f: &dyn Fetch, fr: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String> {
        let mut t = self.pal.decode(&decode::rgba(&f.get(&fill(&fr.url, z, x, y), &[])?)?, z, x, y);
        t.clip(&CONUS);
        Ok(t)
    }
}

/// RainViewer public API: global past 2 h every 10 min. Since 2026-01-01 the free API
/// serves only Universal Blue, max zoom 7, no nowcast, personal/non-commercial use.
pub struct RainViewer { pal: Palette }
impl Default for RainViewer { fn default() -> Self { Self { pal: decode::rainviewer_universal_blue() } } }

impl Source for RainViewer {
    fn id(&self) -> &'static str { "rainviewer" }
    fn attribution(&self) -> &'static str { "Radar: RainViewer" }
    fn max_zoom(&self) -> u8 { 7 }
    fn min_refresh_s(&self) -> i64 { 600 } // new frames every 10 min
    fn frames(&self, f: &dyn Fetch, _now: i64) -> Result<Vec<Frame>, String> {
        let v = json(f, "https://api.rainviewer.com/public/weather-maps.json", &[])?;
        let host = v["host"].as_str().ok_or("weather-maps.json: no host")?;
        let mut out = vec![];
        for (key, kind) in [("past", Kind::Observed), ("nowcast", Kind::Forecast)] {
            for fr in v["radar"][key].as_array().into_iter().flatten() {
                let (Some(t), Some(p)) = (fr["time"].as_i64(), fr["path"].as_str()) else { continue };
                out.push(Frame { time: t, kind, url: format!("{host}{p}/256/{{z}}/{{x}}/{{y}}/2/0_0.png") });
            }
        }
        Ok(out)
    }
    fn tile(&self, f: &dyn Fetch, fr: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String> {
        Ok(self.pal.decode(&decode::rgba(&f.get(&fill(&fr.url, z, x, y), &[])?)?, z, x, y))
    }
}

/// Rainbow Weather tiles API with the user's key: raw dBZ tiles (`color=dbz_u8`),
/// past 2 h and a nowcast to +4 h, every 10 min. Checked against Rainbow's OpenAPI
/// spec (doc.rainbow.ai/api-ref/api.fixed.json): the forecast offset is in seconds
/// (0..14400, step 600); past frames are earlier snapshots (snapshot − 600·k, ≤ 2 h).
pub struct Rainbow { pub key: String, pub horizon_min: i64 }

impl Rainbow {
    pub fn url(snapshot: i64, offset_s: i64) -> String {
        format!("https://api.rainbow.ai/tiles/v1/precip-global/{snapshot}/{offset_s}/{{z}}/{{x}}/{{y}}?color=dbz_u8&coverage=1")
    }
}

impl Source for Rainbow {
    fn id(&self) -> &'static str { "rainbow" }
    fn attribution(&self) -> &'static str { "Weather © Rainbow Weather" }
    // Metered free plan: tiles stop at 8 (deeper zooms upsample, like IEM) and the
    // frame list is re-read at most every 30 min.
    fn max_zoom(&self) -> u8 { 8 }
    fn min_refresh_s(&self) -> i64 { 1800 }
    fn frames(&self, f: &dyn Fetch, _now: i64) -> Result<Vec<Frame>, String> {
        let v = json(f, "https://api.rainbow.ai/tiles/v1/snapshot?layer=precip-global", &[("Ocp-Apim-Subscription-Key", &self.key)])?;
        let s = v["snapshot"].as_i64().ok_or("snapshot: missing")?;
        let past = (1..=12).rev().map(|k| Frame { time: s - k * 600, kind: Kind::Observed, url: Self::url(s - k * 600, 0) });
        let now_fc = (0..=self.horizon_min.min(240) / 10).map(|k| k * 600).map(|off| Frame {
            time: s + off,
            kind: if off == 0 { Kind::Observed } else { Kind::Forecast },
            url: Self::url(s, off),
        });
        Ok(past.chain(now_fc).collect())
    }
    fn tile(&self, f: &dyn Fetch, fr: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String> {
        let b = f.get(&fill(&fr.url, z, x, y), &[("Ocp-Apim-Subscription-Key", &self.key)])?;
        Ok(decode::rainbow_dbz_u8(&decode::rgba(&b)?, z, x, y))
    }
}

/// WeatherAPI.com radar (Pro+ plan key): past 2 h + 1 h nowcast every 5 min, US and
/// most of Europe. Tile URLs are signed per account and expire after 2 h, so frames
/// are refreshed at least that often. Not called live yet (needs a key).
pub struct WeatherApi { pub key: String, pub lat: f64, pub lon: f64, pal: Mutex<Option<Palette>> }
impl WeatherApi { pub fn new(key: String, lat: f64, lon: f64) -> Self { Self { key, lat, lon, pal: Mutex::new(None) } } }

impl Source for WeatherApi {
    fn id(&self) -> &'static str { "weatherapi" }
    fn attribution(&self) -> &'static str { "Radar: WeatherAPI.com (NOAA/NSSL MRMS, DWD, KNMI, EUMETNET OPERA)" }
    // Metered key: tiles stop at 8 (deeper upsampled) and the frame list is re-read
    // at most every 30 min (its signed tile URLs last 2 h).
    fn max_zoom(&self) -> u8 { 8 }
    fn min_refresh_s(&self) -> i64 { 1800 }
    fn frames(&self, f: &dyn Fetch, _now: i64) -> Result<Vec<Frame>, String> {
        let v = json(f, &format!("https://api.weatherapi.com/v1/radar.json?key={}&q={:.3},{:.3}", self.key, self.lat, self.lon), &[])?;
        let r = if v["radar"].is_object() { &v["radar"] } else { &v };
        let tpl = r["tile_url"].as_str().or(v["tile_url"].as_str()).ok_or("radar.json: no tile_url")?;
        let legend: Vec<(f32, [u8; 3])> = r["legend"].as_array().into_iter().flatten()
            .filter_map(|l| Some((l["from_mm_h"].as_f64()? as f32, decode::hex_rgb(l["color"].as_str()?)?))).collect();
        if legend.is_empty() { return Err("radar.json: no legend".into()) }
        *self.pal.lock().unwrap() = Some(decode::weatherapi_legend(&legend));
        Ok(r["frames"].as_array().into_iter().flatten().filter_map(|fr| Some(Frame {
            time: fr["time_epoch"].as_i64()?,
            kind: if fr["type"].as_str() == Some("nowcast") { Kind::Forecast } else { Kind::Observed },
            url: tpl.replace("{time}", fr["time"].as_str()?),
        })).collect())
    }
    fn tile(&self, f: &dyn Fetch, fr: &Frame, z: u8, x: u32, y: u32) -> Result<Tile, String> {
        let rgba = decode::rgba(&f.get(&fill(&fr.url, z, x, y), &[])?)?;
        let g = self.pal.lock().unwrap();
        Ok(g.as_ref().ok_or("no legend yet")?.decode(&rgba, z, x, y))
    }
}

/// The default chain, best first. Keyed sources join only when the user gave a key.
pub fn default_chain(rainbow_key: Option<String>, weatherapi_key: Option<String>, lat: f64, lon: f64) -> Vec<Box<dyn Source>> {
    let mut v: Vec<Box<dyn Source>> = vec![Box::new(IemNexrad::default())];
    if let Some(k) = rainbow_key.filter(|k| !k.is_empty()) { v.push(Box::new(Rainbow { key: k, horizon_min: 120 })) }
    if let Some(k) = weatherapi_key.filter(|k| !k.is_empty()) { v.push(Box::new(WeatherApi::new(k, lat, lon))) }
    v.push(Box::new(RainViewer::default()));
    v.push(Box::new(IemHrrr::default()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serves canned bodies by URL prefix; records every request.
    struct Canned(Vec<(&'static str, &'static str)>, Mutex<Vec<(String, Vec<String>)>>);
    impl Fetch for Canned {
        fn get(&self, url: &str, h: &[(&str, &str)]) -> Result<Vec<u8>, String> {
            self.1.lock().unwrap().push((url.into(), h.iter().map(|(k, v)| format!("{k}={v}")).collect()));
            self.0.iter().find(|(p, _)| url.starts_with(p)).map(|(_, b)| b.as_bytes().to_vec()).ok_or_else(|| format!("404 {url}"))
        }
    }

    #[test]
    fn rainbow_offsets_are_seconds_and_past_is_earlier_snapshots() {
        let f = Canned(vec![("https://api.rainbow.ai/tiles/v1/snapshot", r#"{"snapshot": 1754991000}"#)], Mutex::default());
        let fr = Rainbow { key: "k".into(), horizon_min: 240 }.frames(&f, 0).unwrap();
        assert_eq!(fr.len(), 12 + 25);
        assert!(f.1.lock().unwrap()[0].1.contains(&"Ocp-Apim-Subscription-Key=k".to_string()), "key in the header, not the URL");
        let first = &fr[0];
        assert_eq!((first.time, first.kind), (1754991000 - 7200, Kind::Observed));
        assert!(first.url.contains("/precip-global/1754983800/0/"));
        let last = fr.last().unwrap();
        assert_eq!((last.time, last.kind), (1754991000 + 14400, Kind::Forecast));
        assert!(last.url.contains("/precip-global/1754991000/14400/"), "{}", last.url);
        assert!(fr.iter().all(|f| f.url.contains("color=dbz_u8")));
    }

    #[test]
    fn weatherapi_frames_legend_and_signed_urls() {
        let body = r##"{"radar":{"tile_url":"https://api.weatherapi.com/v1/radar/tile/{z}/{x}/{y}.png?t={time}&e=1&k=2&p=3&s=4",
          "frames":[{"time":"202612060200","time_epoch":1796522400,"type":"observed"},{"time":"202612060215","time_epoch":1796523300,"type":"nowcast"}],
          "legend":[{"from_mm_h":0.1,"color":"#9be7a1"},{"from_mm_h":32.0,"color":"#c026d3"}]}}"##;
        let f = Canned(vec![("https://api.weatherapi.com/v1/radar.json", body)], Mutex::default());
        let s = WeatherApi::new("k".into(), 41.6, -93.6);
        let fr = s.frames(&f, 0).unwrap();
        assert_eq!(fr.len(), 2);
        assert_eq!(fr[1].kind, Kind::Forecast);
        assert_eq!(fill(&fr[0].url, 5, 7, 11), "https://api.weatherapi.com/v1/radar/tile/5/7/11.png?t=202612060200&e=1&k=2&p=3&s=4");
        let pal = s.pal.lock().unwrap();
        let d = crate::dbz(pal.as_ref().unwrap().code([0xc0, 0x26, 0xd3, 255])).unwrap();
        assert!((d - 47.0).abs() < 0.6, "32 mm/h ≈ 47 dBZ, got {d}");
    }

    #[test]
    fn rainviewer_and_iem_listings() {
        let f = Canned(vec![
            ("https://api.rainviewer.com", r#"{"host":"https://tilecache.rainviewer.com","radar":{"past":[{"time":1796517000,"path":"/v2/radar/abc"}],"nowcast":[]}}"#),
            ("https://mesonet.agron.iastate.edu/data/gis/images/4326/USCOMP", r#"{"meta":{"valid":"2026-12-06T02:35:00Z"}}"#),
            ("https://mesonet.agron.iastate.edu/data/gis/images/4326/hrrr", r#"{"model_init_utc":"2026-12-06T00:00:00Z"}"#),
        ], Mutex::default());
        let rv = RainViewer::default().frames(&f, 0).unwrap();
        assert_eq!(fill(&rv[0].url, 5, 7, 11), "https://tilecache.rainviewer.com/v2/radar/abc/256/5/7/11/2/0_0.png");
        let iem = IemNexrad::default().frames(&f, 0).unwrap();
        assert_eq!(iem.len(), 25);
        assert!(iem.last().unwrap().url.contains("USCOMP-N0Q-202612060235"));
        let now = crate::time::parse_utc("202612060300").unwrap();
        let h = IemHrrr::default().frames(&f, now).unwrap();
        assert!(h[0].time >= now - 450, "no stale forecast frames");
        assert!(h[0].url.contains("hrrr::REFD-F0180-202612060000"), "{}", h[0].url);
        assert_eq!(h.last().unwrap().url.contains("F1080"), true);
    }
}
