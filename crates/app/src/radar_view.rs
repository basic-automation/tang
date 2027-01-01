//! Radar page (ROADMAP Phase 16): live rain and snow from several sources merged by
//! `tang-radar`, drawn in the shown look's colours over a themed map, animated with
//! motion-tracked in-between frames.
//!
//! Threading: the page never blocks. Listing frames, fetching tiles, merging,
//! morphing and painting all run on the background executor; the UI keeps the two
//! newest finished images and cross-fades between them while the loop plays.

use std::sync::Arc;
use std::time::Instant;

use gpui::{canvas, div, img, prelude::*, px, AnyElement, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, RenderImage, TouchPhase};
use tang_radar::{basemap, http::Http, sources, Radar, Ramp, Timeline, TILE};
use tang_theme::{Rgb, Theme};
use tang_ui::glyph::Glyph;
use tang_ui::{c, ca, Type, TypeExt};

use super::{text_input, FocusedField, LauncherView, TextFieldState};

/// Canvas the loop is painted into: 3×4 tiles. Shown with `Cover`, so it fills
/// the page at any aspect.
const COLS: usize = 3;
const ROWS: usize = 4;
const CW: usize = COLS * TILE;
const CH: usize = ROWS * TILE;
/// Loop speed (timeline slots per second) and in-between steps per slot.
const SLOTS_PER_S: f32 = 1.6;
const STEPS: f32 = 8.0;
/// Hold on the last frame before the loop restarts.
const HOLD_S: f32 = 1.2;
/// Side inset, and the height of the controls' glass (v2).
const SIDE: f32 = 16.0;
const PANEL_H: f32 = 96.0;
const ZOOM_MIN: u8 = 2; // the whole world fits the page
const ZOOM_MAX: u8 = 16; // house level (roads redraw from z14 vectors): radar is upsampled past ≈11, roads and names keep sharpening
const ZOOM_DEFAULT: u8 = 6;
/// Fade-in of the first frame. Later frames replace each other directly: each is a
/// motion-morphed in-between a small step from the last, and cross-fading two
/// translucent radar images made light rain pulse (flash) on every step.
const FADE_S: f32 = 0.25;
/// Frame lists are re-fetched this often while the page is on screen.
const REFRESH_S: u64 = 300;

#[derive(Default, Clone, PartialEq)]
pub(super) enum Status {
    #[default]
    Idle,
    Loading,
    Ready,
    NoPlace,
    Failed(String),
}

#[derive(Default)]
pub(super) struct RadarUi {
    /// Last time request counts went to state.toml (they're saved every 20 s while
    /// the page draws, so a killed app loses at most that much of the count).
    pub(super) usage_saved_at: Option<std::time::Instant>,
    pub(super) hosted: bool,
    /// A one-finger drag didn't change pages; the hint shows if it hasn't twice yet.
    pub(super) hint_due: bool,
    hint_at: Option<Instant>,
    pub(super) status: Status,
    engine: Option<Arc<Radar>>,
    tl: Option<Timeline>,
    loaded_at: Option<Instant>,
    /// Where the map is centred (the Lowdown's weather place).
    place: Option<(f64, f64, String)>,
    /// Integer zoom the frames are painted at (where `zf_to` settles).
    z: u8,
    /// Shown zoom (fractional while pinching or easing) and where it eases to.
    zf: f32,
    zf_to: f32,
    /// Map centre in world units (0..1, Web Mercator); None = the weather place.
    center: Option<(f64, f64)>,
    /// A drag or pinch on the map: last finger position, and whether two fingers are down.
    grab: Option<Grab>,
    /// Easing back to the place (Back to my place).
    homing: bool,
    pub(super) pinching: bool,
    /// A one-finger drag on the panning map is under way.
    dragging: bool,
    /// A finger is dragging along the timeline.
    scrubbing: bool,
    pos: f32,
    playing: bool,
    last_tick: Option<Instant>,
    hold: f32,
    /// Newest finished frame (with its slot position and the view it was painted
    /// for) and the one it fades over. Each image is placed by its own view, so a
    /// pan or zoom moves what's on screen at once and the repaint lands in place.
    cur: Option<(Arc<RenderImage>, f32, View)>,
    prev: Option<(Arc<RenderImage>, View)>,
    shown_at: Option<Instant>,
    busy: bool,
    /// A background job is merging upcoming slots ahead of playback.
    warm_busy: bool,
    gen: u64,
    theme_key: u64,
    /// Themed coastlines and borders for (zoom, theme key).
    base: Option<(View, u64, Arc<RenderImage>)>,
    base_busy: bool,
    /// Base maps drawn ahead one zoom in and out (and the last few shown), so the
    /// zoom buttons land on a sharp map instead of a stretched one.
    base_near: Vec<(View, u64, Arc<RenderImage>)>,
    /// The terrain as paper relief, per base map (v2): what the sheet is pushed up by.
    reliefs: Vec<(View, Arc<Vec<u8>>)>,
    /// The relief on show, the one it fades from, and since when.
    relief: Option<(View, Arc<Vec<u8>>)>,
    relief_was: Option<(View, Arc<Vec<u8>>)>,
    relief_at: Option<Instant>,
    /// OpenFreeMap roads (shared tile cache); whether the shown base has any.
    streets: Arc<tang_radar::streets::Streets>,
    terrain: Arc<tang_radar::terrain::Terrain>,
    has_streets: bool,
    /// "Radar sources" sheet: paid keys.
    keys_open: bool,
    keys: Option<[TextFieldState; 6]>,
    /// The sources sheet's rise (last frame's, this frame's).
    sheet_a: std::cell::Cell<(f32, f32)>,
    /// How far the header is off the screen, and the timeline and zoom (same pairs).
    out_a: std::cell::Cell<(f32, f32)>,
    idle_a: std::cell::Cell<(f32, f32)>,
    last_msg: std::cell::Cell<Option<(&'static str, &'static str)>>,
}

#[derive(Clone, Copy)]
pub(super) struct Grab { last: Option<(f32, f32)> }

/// lon/lat → world units (0..1 each way, Web Mercator, y down).
fn world(lat: f64, lon: f64) -> (f64, f64) {
    let r = lat.to_radians();
    ((lon + 180.0) / 360.0, (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0)
}

/// Map view: zoom and the canvas's top-left in global pixels at that zoom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct View { z: u8, ox: f64, oy: f64 }

impl View {
    fn at(z: u8, (wx, wy): (f64, f64)) -> Self {
        let n = (1u64 << z) as f64 * TILE as f64;
        // Whole pixels: a repaint for the same spot is the same view.
        Self { z, ox: (wx * n - CW as f64 / 2.0).round(), oy: (wy * n - CH as f64 / 2.0).round() }
    }
    /// The canvas's top-left corner and size, in world units.
    fn world_rect(&self) -> (f64, f64, f64, f64) {
        let n = (1u64 << self.z) as f64 * TILE as f64;
        (self.ox / n, self.oy / n, CW as f64 / n, CH as f64 / n)
    }
    /// Tiles touching the canvas, with where each lands on it.
    fn tiles(&self) -> Vec<(u32, u32, i64, i64)> {
        let n = 1i64 << self.z;
        let (tx0, ty0) = ((self.ox / TILE as f64).floor() as i64, (self.oy / TILE as f64).floor() as i64);
        let mut v = vec![];
        for ty in ty0..=ty0 + ROWS as i64 {
            for tx in tx0..=tx0 + COLS as i64 {
                if ty < 0 || ty >= n { continue }
                let dx = (tx * TILE as i64) as f64 - self.ox;
                let dy = (ty * TILE as i64) as f64 - self.oy;
                v.push((tx.rem_euclid(n) as u32, ty as u32, dx.round() as i64, dy.round() as i64));
            }
        }
        v
    }
}

/// Provider credit, short enough for one line under the map.
fn short_credit(full: &'static str) -> &'static str {
    match full {
        s if s.contains("Iowa Environmental Mesonet") => "IEM / NOAA",
        s if s.contains("RainViewer") => "RainViewer",
        s if s.contains("Rainbow") => "Rainbow Weather",
        s if s.contains("WeatherAPI") => "WeatherAPI.com",
        s => s,
    }
}

fn rgb3(c: Rgb) -> [u8; 3] { [c.r(), c.g(), c.b()] }

fn ramp_for(t: &Theme) -> Ramp {
    let g = tang_theme::output_gamut();
    let p = &t.palette;
    // Standard radar code (green, yellow, red, purple; white snow) in this look's shades.
    let k = |o: &tang_theme::Oklch| rgb3(o.to_rgb_in(g));
    Ramp::themed(k(&p.green), k(&p.yellow), k(&p.red), k(&p.magenta), k(&p.cyan))
}

fn theme_key(t: &Theme) -> u64 { ((t.bg().0 as u64) << 32) ^ ((t.accent().0 as u64) << 8) ^ t.text().0 as u64 }

/// Paint one canvas: every tile at `pos`, blitted to its spot. Background thread.
fn paint(engine: &Radar, tl: &Timeline, pos: f32, view: View, ramp: &Ramp) -> Vec<u8> {
    let mut canvas = vec![0u8; CW * CH * 4];
    let tiles = view.tiles();
    let painted = tang_radar::par_map(&tiles, |&(x, y, _, _)| ramp.paint(&engine.frame(tl, pos, view.z, x, y)));
    for ((_, _, dx, dy), px) in tiles.iter().zip(painted) { blit(&mut canvas, &px, *dx, *dy) }
    canvas
}

fn blit(canvas: &mut [u8], tile: &[u8], dx: i64, dy: i64) {
    for j in 0..TILE as i64 {
        let cy = dy + j;
        if cy < 0 || cy >= CH as i64 { continue }
        for i in 0..TILE as i64 {
            let cxp = dx + i;
            if cxp < 0 || cxp >= CW as i64 { continue }
            let s = ((j as usize) * TILE + i as usize) * 4;
            let d = ((cy as usize) * CW + cxp as usize) * 4;
            canvas[d..d + 4].copy_from_slice(&tile[s..s + 4]);
        }
    }
}

fn to_image(mut rgba: Vec<u8>) -> Option<Arc<RenderImage>> {
    for p in rgba.chunks_exact_mut(4) { p.swap(0, 2) } // RGBA → BGRA for gpui
    let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(CW as u32, CH as u32, rgba)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

fn now_s() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

/// "Now", else the frame's local clock time, 12-hour like the status bar ("4:30 pm").
/// `utc_off`: seconds local time is ahead of UTC.
pub(super) fn when_label(slot_time: i64, anchor: i64, utc_off: i64) -> String {
    if (slot_time - anchor).abs() < 5 * 60 { return "Now".into() }
    let m = (slot_time + utc_off).div_euclid(60).rem_euclid(1440);
    let (h, mm) = (m / 60, m % 60);
    format!("{}:{mm:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "am" } else { "pm" })
}

/// Keys (0, 1) and their monthly request limits (2, 3).
/// Fields: 0–1 keys, 2–3 monthly limits, 4–5 reset days (Rainbow, WeatherAPI).
fn key_fields(v: [&str; 6]) -> [TextFieldState; 6] {
    [text_input::single(v[0], text_input::cap::KEY), text_input::single(v[1], text_input::cap::KEY), text_input::single(v[2], 9), text_input::single(v[3], 9), text_input::single(v[4], 2), text_input::single(v[5], 2)]
}

/// "1st", "2nd", "5th"…
fn ordinal(d: u8) -> String {
    let s = match (d % 10, d % 100) { (_, 11..=13) => "th", (1, _) => "st", (2, _) => "nd", (3, _) => "rd", _ => "th" };
    format!("{d}{s}")
}

/// Metered sources: (source id, its limit in state).
const METERED: [&str; 2] = ["rainbow", "weatherapi"];
/// Free-plan monthly limits, used while the user hasn't entered their own
/// (Rainbow free package: 10,000; WeatherAPI free: 100,000).
const FREE_LIMIT: [u32; 2] = [10_000, 100_000];
fn eff_limit(i: usize, set: u32) -> u32 { if set == 0 { FREE_LIMIT[i] } else { set } }

impl RadarUi {
    fn fields(&mut self) -> &mut [TextFieldState; 6] {
        self.keys.get_or_insert_with(|| key_fields(["", "", "", "", "", ""]))
    }
    pub(super) fn key_field(&self, k: u8) -> Option<&TextFieldState> { self.keys.as_ref().map(|f| &f[k.min(5) as usize]) }
    pub(super) fn key_field_mut(&mut self, k: u8) -> &mut TextFieldState { &mut self.fields()[k.min(5) as usize] }
}

impl LauncherView {
    /// A radar key field has the keyboard (the page stays up under the IME).
    pub(super) fn radar_sheet_open(&self) -> bool { self.radar.hosted && self.radar.keys_open }

    pub(super) fn radar_has_focus(&self) -> bool { matches!(self.focused, Some(FocusedField::RadarKey(_))) }

    /// A floating glass panel (v2) under this element. `a` < 1 grows it out of its centre.
    pub(super) fn radar_glass(&self, r: f32, a: f32) -> AnyElement {
        let out = self.home_glass.clone();
        let (dx, dy) = self.glass_lead.get();
        canvas(|_, _, _| {}, move |b, _, _, _| {
            let (x, y, w, h): (f32, f32, f32, f32) = (f32::from(b.origin.x) + dx, f32::from(b.origin.y) + dy, b.size.width.into(), b.size.height.into());
            let a = a.clamp(0.0, 1.0);
            let (gw, gh) = (w * a, h * a);
            // Negative radius: floating glass (the menus').
            if gw > 4.0 && gh > 4.0 { out.borrow_mut().push([x + (w - gw) / 2.0, y + (h - gh) / 2.0, gw, gh, -r * a, 0.0]) }
        }).absolute().inset_0().into_any_element()
    }

    /// The sources sheet's rise, 0..1, without overshoot (it travels the whole screen).
    /// The renderer shows glass a frame after the words on it, so the words use the
    /// last frame's rise and the glass is sent where it will be next (`radar_lead`).
    fn radar_sheet_a(&self) -> f32 { self.radar.sheet_a.get().0 }

    /// How far the page's own panels are off the screen: they clear it before the
    /// sheet rises, and return after it has sunk.
    pub(super) fn radar_out(&self) -> f32 { self.radar.out_a.get().0 }

    /// The timeline and zoom are also away while there is no radar to play.
    fn radar_idle(&self) -> f32 { self.radar.idle_a.get().0 }

    fn radar_sheet_step(&self) {
        const CLEAR: f32 = 0.35;
        let ms = |m: u64| if tang_ui::pill::reduce_motion() { 1 } else { m };
        let a = self.fade(705, 0, self.radar.keys_open, ms(420));
        let empty = self.fade(706, 0, self.radar.tl.is_none(), ms(260));
        let out = (a / CLEAR).min(1.0);
        for (cell, v) in [(&self.radar.sheet_a, ((a - CLEAR) / (1.0 - CLEAR)).max(0.0)), (&self.radar.out_a, out), (&self.radar.idle_a, out.max(empty))] {
            let was = cell.get().1;
            cell.set((was, v));
            if was != v { self.icons_moving.set(true) }
        }
    }

    /// Glass built after this sits `dx`, `dy` further for a full run of `of` (by this frame's step of it).
    fn radar_lead(&self, of: &std::cell::Cell<(f32, f32)>, dx: f32, dy: f32) {
        let (was, a) = of.get();
        self.glass_lead.set((dx * (a - was), dy * (a - was)));
    }

    /// Where the map is free of the header and the controls: (top line, bottom line).
    fn radar_free(&self, top: f32, bottom: f32, vh: f32) -> (f32, f32) {
        if self.glass_menus() { (top + 104.0, vh - bottom - PANEL_H - 24.0) } else { (top + 84.0, vh - bottom - 112.0) }
    }

    /// How far the zoom rail (right, above the controls) reaches, from the page's right and bottom.
    fn radar_rail(&self, bottom: f32) -> (f32, f32, f32) {
        // (left edge from the right, bottom edge, top edge): − + and, panned away, "back to my place".
        (SIDE + 48.0, bottom + PANEL_H + 20.0, bottom + PANEL_H + 20.0 + 96.0 + if self.radar.center.is_some() { 60.0 } else { 0.0 })
    }

    fn radar_page_id(&self) -> String { self.pager_state().1 }

    /// The page left the screen: stop playback and work, keep what's loaded.
    pub(super) fn radar_page_leave(&mut self) {
        self.radar.hosted = false;
        self.radar.dragging = false;
        self.radar.playing = false;
        self.radar.last_tick = None;
        self.radar.gen += 1;
        self.radar.warm_busy = false;
        self.radar.busy = false;
    }

    fn radar_enter(&mut self, cx: &mut Context<Self>) {
        self.radar.hosted = true;
        let w = &self.layout.weather;
        // motion: static (data, not an element)
        self.radar.place = w.has_place().then(|| (w.lat, w.lon, w.place.clone()));
        let z = self.state.radar_zoom.get(&self.radar_page_id()).copied().unwrap_or(ZOOM_DEFAULT).clamp(ZOOM_MIN, ZOOM_MAX);
        if z != self.radar.z || self.radar.zf == 0.0 { (self.radar.z, self.radar.zf, self.radar.zf_to) = (z, z as f32, z as f32) }
        if self.radar.place.is_none() {
            self.radar.status = Status::NoPlace;
            return;
        }
        let stale = self.radar.loaded_at.is_none_or(|t| t.elapsed().as_secs() >= REFRESH_S);
        if stale || self.radar.engine.is_none() { self.radar_load(cx) }
        self.radar.playing = !tang_ui::pill::reduce_motion();
        self.radar.hold = 0.0;
    }

    /// Build the engine (once) and list every source's frames. Background.
    fn radar_load(&mut self, cx: &mut Context<Self>) {
        let Some((lat, lon, _)) = self.radar.place.clone() else { return };
        if self.radar.tl.is_none() { self.radar.status = Status::Loading }
        let engine = self.radar.engine.clone().unwrap_or_else(|| {
            let (rk, wk) = (self.state.radar_rainbow_key.clone(), self.state.radar_weatherapi_key.clone());
            let r = Radar::new(sources::default_chain(Some(rk), Some(wk), lat, lon), Box::new(Http::default()));
            let resets = [self.state.radar_rainbow_reset, self.state.radar_weatherapi_reset];
            for (i, (id, limit)) in METERED.into_iter().zip([self.state.radar_rainbow_limit, self.state.radar_weatherapi_limit]).enumerate() {
                let limit = eff_limit(i, limit);
                let u = self.state.radar_usage.get(id).copied().unwrap_or_default();
                r.set_budget(id, limit, resets[i], tang_radar::budget::Usage { month: u.month, used: u.used, blocked_until: u.blocked_until });
            }
            r.set_disk_cache(tang_android_bridge::actions::cache_dir().join("radar-tiles"));
            Arc::new(r)
        });
        self.radar.engine = Some(engine.clone());
        self.radar.gen += 1;
        self.radar.warm_busy = false;
        let gen = self.radar.gen;
        let task = cx.background_executor().spawn(async move {
            let now = now_s();
            let ok = engine.refresh(now);
            log::info!("radar: tile requests this session: {}", engine.requests());
            // No clear: caches are keyed by each slot's inputs, so unchanged slots stay.
            (ok, engine.timeline(now), engine.health())
        });
        cx.spawn(async move |this, cx| {
            let (ok, tl, health) = task.await;
            let _ = this.update(cx, |v, cx| {
                v.radar_save_usage(cx);
                if v.radar.gen != gen { return }
                v.radar.loaded_at = Some(Instant::now());
                if tl.slots.is_empty() {
                    let why = health.iter().filter_map(|h| h.last_error.clone()).next().unwrap_or_else(|| "no frames".into());
                    log::warn!("radar: {ok} sources answered, no frames: {why}");
                    v.radar.status = Status::Failed(why);
                } else {
                    log::info!("radar: {ok} sources, {} slots ({} observed)", tl.slots.len(), tl.now_index);
                    v.radar.pos = tl.now_index.saturating_sub(1) as f32;
                    v.radar.tl = Some(tl);
                    v.radar.status = Status::Ready;
                    // Keep what's shown (no blank flash); -1 forces a repaint.
                    if let Some(c) = v.radar.cur.as_mut() { c.1 = -1.0 }
                    v.radar.busy = false;
                    v.radar.warm_busy = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn radar_view(&self) -> Option<View> {
        let (lat, lon, _) = self.radar.place.clone()?;
        Some(View::at(self.radar.z, self.radar.center.unwrap_or_else(|| world(lat, lon))))
    }

    /// Ask for the frame at the (quantised) current position if none is in flight.
    fn radar_request(&mut self, cx: &mut Context<Self>) {
        if self.radar.busy { return }
        let (Some(engine), Some(tl), Some(view)) = (self.radar.engine.clone(), self.radar.tl.clone(), self.radar_view()) else { return };
        // Paint one step ahead of the clock while playing, so the next in-between is
        // ready (and fading in) by the time the loop gets there.
        let last = tl.slots.len().saturating_sub(1) as f32;
        let q = if self.radar.playing && self.radar.pos < last { (((self.radar.pos * STEPS).floor() + 1.0) / STEPS).min(last) } else { (self.radar.pos * STEPS).round() / STEPS };
        if self.radar.cur.as_ref().is_some_and(|(_, p, v)| (*p - q).abs() < 1e-3 && *v == view) { return }
        self.radar.busy = true;
        let gen = self.radar.gen;
        let ramp = ramp_for(self.themes.active());
        let task = cx.background_executor().spawn(async move { to_image(paint(&engine, &tl, q, view, &ramp)) });
        cx.spawn(async move |this, cx| {
            let im = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.radar.gen != gen { return }
                v.radar.busy = false;
                if let Some(im) = im {
                    let first = v.radar.cur.is_none();
                    v.radar.prev = v.radar.cur.take().map(|(i, _, w)| (i, w));
                    v.radar.cur = Some((im, q, view));
                    if first { v.radar.shown_at = Some(Instant::now()) }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Merge the next not-yet-cached slots in the background so playback never waits
    /// on the network (first loop) and paints stay ~16 ms.
    fn radar_warm(&mut self, cx: &mut Context<Self>) {
        if self.radar.warm_busy { return }
        let (Some(engine), Some(tl), Some(view)) = (self.radar.engine.clone(), self.radar.tl.clone(), self.radar_view()) else { return };
        let n = tl.slots.len();
        if n == 0 { return }
        let tiles = view.tiles();
        let start = self.radar.pos.floor() as usize;
        let Some(i) = (0..n).map(|k| (start + k) % n).find(|i| tiles.iter().any(|(x, y, _, _)| !engine.has_slot(&tl, *i, view.z, *x, *y))) else { return };
        self.radar.warm_busy = true;
        let gen = self.radar.gen;
        let task = cx.background_executor().spawn(async move { tang_radar::par_map(&tiles, |&(x, y, _, _)| { engine.slot_tile(&tl, i, view.z, x, y); }); });
        cx.spawn(async move |this, cx| {
            task.await;
            let _ = this.update(cx, |v, cx| { if v.radar.gen == gen { v.radar.warm_busy = false; cx.notify() } });
        })
        .detach();
    }

    /// The terrain under the paper: follows the base map on show, one relief fading
    /// into the next. Sent to the renderer while painting, so it moves with the map.
    fn radar_relief(&mut self, place: impl Fn(&View) -> Option<(f32, f32, f32, f32)>, window: &mut gpui::Window) -> Option<AnyElement> {
        const RELIEF_S: f32 = 0.35;
        if !self.glass_menus() { return None }
        let want = self.radar.base.as_ref().and_then(|(v, _, _)| self.radar.reliefs.iter().find(|(r, _)| r == v)).cloned();
        if let Some(w) = want.filter(|w| self.radar.relief.as_ref().is_none_or(|r| !Arc::ptr_eq(&r.1, &w.1))) {
            self.radar.relief_was = self.radar.relief.replace(w);
            self.radar.relief_at = Some(Instant::now());
        }
        let x = self.radar.relief_at.map_or(1.0, |t| (t.elapsed().as_secs_f32() / RELIEF_S).min(1.0));
        if x < 1.0 { window.request_animation_frame() } else { self.radar.relief_was = None }
        let k = x * x * (3.0 - 2.0 * x);
        let one = |r: &Option<(View, Arc<Vec<u8>>)>, a: f32| r.as_ref().and_then(|(v, d)| place(v).map(|p| (d.clone(), p, a)));
        let both = [one(&self.radar.relief, k), one(&self.radar.relief_was, 1.0 - k)];
        Some(canvas(|_, _, _| {}, move |b, _, window, _| {
            let s = window.scale_factor();
            let (x0, y0): (f32, f32) = (b.origin.x.into(), b.origin.y.into());
            let clip = [x0 * s, (x0 + f32::from(b.size.width)) * s];
            gpui_wgpu::emboss::set_topo(both.clone().map(|r| r.map(|(data, (x, y, w, h), alpha)| gpui_wgpu::emboss::Topo {
                size: (CW as u32, CH as u32), data, rect: [(x0 + x) * s, (y0 + y) * s, w * s, h * s], alpha,
            })), clip);
        }).absolute().inset_0().into_any_element())
    }

    /// Theme changed under the page: repaint the radar in the new colours.
    fn radar_theme_check(&mut self) {
        let key = theme_key(self.themes.active());
        if self.radar.theme_key != key {
            self.radar.theme_key = key;
            if let Some(c) = self.radar.cur.as_mut() { c.1 = -1.0 }
        }
    }

    /// Coastlines and borders for the view, in the look's text colour. Background.
    fn radar_base(&mut self, cx: &mut Context<Self>) {
        const NEAR_CAP: usize = 6;
        let key = theme_key(self.themes.active());
        let Some(view) = self.radar_view() else { return };
        if self.radar.base_busy { return }
        let have = |v: &View, r: &RadarUi| r.base.as_ref().is_some_and(|(b, k, _)| b == v && *k == key) || r.base_near.iter().any(|(b, k, _)| b == v && *k == key);
        // Shown view first (from the drawn-ahead set if it's there), then z±1 about the same centre.
        if let Some(i) = self.radar.base_near.iter().position(|(b, k, _)| *b == view && *k == key) {
            let hit = self.radar.base_near.remove(i);
            if let Some(old) = self.radar.base.replace(hit) { self.radar.base_near.push(old) }
        }
        let c = self.radar.center.or_else(|| self.radar.place.as_ref().map(|(la, lo, _)| world(*la, *lo)));
        let next = std::iter::once(view)
            .chain([self.radar.z.checked_sub(1).filter(|z| *z >= ZOOM_MIN), Some(self.radar.z + 1).filter(|z| *z <= ZOOM_MAX)].into_iter().flatten().filter_map(|z| c.map(|c| View::at(z, c))))
            .find(|v| !have(v, &self.radar));
        let Some(target) = next else { return };
        let shown = target == view;
        self.radar.base_busy = true;
        let th = self.themes.active();
        let ink = rgb3(th.text());
        // cyan: every look keeps it at a water hue (≈200°); some looks' `blue` is a tan.
        let water = rgb3(th.palette.cyan.to_rgb_in(tang_theme::output_gamut()));
        let st = basemap::Style::themed(ink);
        let (streets, terrain) = (self.radar.streets.clone(), self.radar.terrain.clone());
        let v = target;
        let paper = self.glass_menus();
        let task = cx.background_executor().spawn(async move {
            let t0 = Instant::now();
            let http = Http::default();
            // Bottom up: hillshade, water, roads, then borders and coasts. Offline,
            // the online layers are simply missing and the rest still draws.
            // v2: the terrain is the paper's own relief instead of a printed shade.
            let relief = if paper { terrain.relief(&http, v.z, v.ox, v.oy, CW, CH) } else { None };
            let mut c = (!paper).then(|| terrain.render(&http, v.z, v.ox, v.oy, CW, CH, ink, 120)).flatten().unwrap_or_else(|| vec![0u8; CW * CH * 4]); // motion: static (pixels, not an element)
            let roads = streets.render(&http, v.z, v.ox, v.oy, CW, CH, &tang_radar::streets::Style { ink, water: Some([water[0], water[1], water[2], 140]) }, &mut c);
            basemap::over(&mut c, &basemap::render(v.z, v.ox, v.oy, CW, CH, &st));
            log::info!("radar: base map z{} in {} ms (roads {roads}{})", v.z, t0.elapsed().as_millis(), if shown { "" } else { ", ahead" });
            (to_image(c), roads, relief)
        });
        cx.spawn(async move |this, cx| {
            let (im, roads, relief) = task.await;
            let _ = this.update(cx, |me, cx| {
                me.radar.base_busy = false;
                me.radar.has_streets |= roads;
                if let Some(r) = relief {
                    me.radar.reliefs.retain(|(v, _)| *v != target);
                    me.radar.reliefs.push((target, Arc::new(r)));
                    if me.radar.reliefs.len() > NEAR_CAP + 1 { me.radar.reliefs.remove(0); }
                }
                if let Some(im) = im {
                    me.radar.base_near.push((target, key, im));
                    if me.radar.base_near.len() > NEAR_CAP { me.radar.base_near.remove(0); }
                }
                cx.notify(); // the next render promotes it (if shown) and draws the next one ahead
            });
        })
        .detach();
    }

    /// Keep the metered sources' request counts in state.toml (survive restarts).
    fn radar_save_usage(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.radar.engine.clone() else { return };
        let mut changed = false;
        for (id, _, u) in e.budgets(now_s()) {
            let u = tang_core::config::RadarUsage { month: u.month, used: u.used, blocked_until: u.blocked_until };
            if self.state.radar_usage.get(id) != Some(&u) { self.state.radar_usage.insert(id.to_string(), u); changed = true }
        }
        if changed { self.save_state(cx) }
    }

    fn radar_keys_open(&mut self, cx: &mut Context<Self>) {
        let (a, b) = (self.state.radar_rainbow_key.clone(), self.state.radar_weatherapi_key.clone());
        let (c, d) = (eff_limit(0, self.state.radar_rainbow_limit).to_string(), eff_limit(1, self.state.radar_weatherapi_limit).to_string());
        let day = |n: u8| if n == 0 { String::new() } else { n.to_string() };
        let (e, f) = (day(self.state.radar_rainbow_reset), day(self.state.radar_weatherapi_reset));
        self.radar.keys = Some(key_fields([&a, &b, &c, &d, &e, &f]));
        self.radar.keys_open = true;
        self.radar.playing = false;
        cx.notify();
    }

    pub(super) fn radar_keys_close(&mut self, cx: &mut Context<Self>) {
        if matches!(self.focused, Some(FocusedField::RadarKey(_))) { self.blur_field() }
        self.radar.keys_open = false;
        cx.notify();
    }

    /// Save: keys go to state.toml, the engine is rebuilt with the new chain.
    pub(super) fn radar_keys_save(&mut self, cx: &mut Context<Self>) {
        self.radar_save_usage(cx);
        if let Some([a, b, c, d, e, f]) = &self.radar.keys {
            // A limit is digits only ("1,000" and "1000 " both read 1000); blank = the free plan.
            let num = |f: &TextFieldState| f.text().chars().filter(char::is_ascii_digit).collect::<String>().parse::<u32>().unwrap_or(0);
            self.state.radar_rainbow_key = a.text().trim().to_string();
            self.state.radar_weatherapi_key = b.text().trim().to_string();
            self.state.radar_rainbow_limit = num(c);
            self.state.radar_weatherapi_limit = num(d);
            // Reset day 1–31; blank (or out of range) = the 1st.
            let day = |f: &TextFieldState| { let n = num(f); if (1..=31).contains(&n) { n as u8 } else { 0 } };
            self.state.radar_rainbow_reset = day(e);
            self.state.radar_weatherapi_reset = day(f);
            self.save_state(cx);
        }
        self.radar.engine = None;
        self.radar.tl = None;
        self.radar.cur = None;
        self.radar.prev = None;
        self.radar_keys_close(cx);
        self.radar_load(cx);
        self.radar.playing = !tang_ui::pill::reduce_motion();
    }

    fn radar_keys_sheet(&self, t: &Theme, top: f32, vh: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = if self.glass_menus() { self.radar_sheet_a() } else { self.tog(703, 0, self.radar.keys_open) };
        if a <= 0.0 || self.radar.keys.is_none() { return None }
        let glass = self.glass_menus();
        let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
        let health = self.radar.engine.as_ref().map(|e| e.sources().iter().map(|s| s.id()).zip(e.health()).collect::<Vec<_>>()).unwrap_or_default();
        let status = |id: &str, key: &str| -> String {
            if key.is_empty() { return "Not set".into() }
            match health.iter().find(|(i, _)| *i == id) {
                Some((_, h)) if h.frames > 0 => format!("Working · {} frames", h.frames),
                Some((_, h)) => h.last_error.clone().map_or("Not checked yet".into(), |e| format!("Not working: {e}")),
                None => "Saved".into(),
            }
        };
        // Requests this month, against the limit when one is set.
        let budgets = self.radar.engine.as_ref().map(|e| e.budgets(now_s())).unwrap_or_default();
        let used = |id: &str| -> String {
            let (limit, u) = budgets.iter().find(|b| b.0 == id).map(|b| (b.1, b.2))
                .or_else(|| self.state.radar_usage.get(id).map(|u| (eff_limit(METERED.iter().position(|m| *m == id).unwrap_or(0), [self.state.radar_rainbow_limit, self.state.radar_weatherapi_limit][METERED.iter().position(|m| *m == id).unwrap_or(0)]), tang_radar::budget::Usage { month: u.month, used: u.used, blocked_until: u.blocked_until })))
                .unwrap_or_default();
            let rd = if id == "rainbow" { self.state.radar_rainbow_reset } else { self.state.radar_weatherapi_reset };
            let used = if u.month == tang_radar::budget::period(now_s(), rd) { u.used } else { 0 };
            let mut s = if limit > 0 { format!("{used} of {limit} requests this month") } else { format!("{used} requests this month") };
            // A pause running past a day is a used-up plan waiting for its reset.
            if u.blocked_until > now_s() + 86_400 && rd > 0 { s.push_str(&format!(" · used up, back on the {}", ordinal(rd))) }
            else if u.blocked_until > now_s() { s.push_str(" · paused: the service said stop") }
            s
        };
        let inputs = [0u8, 1, 2, 3, 4, 5].map(|k| {
            let name = match k { 0 => "Rainbow Weather key", 1 => "WeatherAPI.com key", 2 => "Rainbow requests per month", 3 => "WeatherAPI requests per month", 4 => "Rainbow reset day", _ => "WeatherAPI reset day" };
            let hint = match k { 0 | 1 => "Paste key", 2 | 3 => "Free plan", _ => "1st" };
            let on = self.focused == Some(FocusedField::RadarKey(k));
            let ax = tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if on { tang_core::a11y::flag::FOCUSED } else { 0 };
            let base = div().id(("radar-key-box", k as usize)).relative().min_h(px(48.0)).px_3().flex().items_center();
            // v2: a well pressed into the sheet's glass.
            (if glass { self.glass_piece(base.px_4().rounded(px(24.0)), 24.0, -1.0) } else { base.rounded(px(12.0)).bg(c(crate::popup::muted(t))) })
                .children(self.a11y.mark(format!("radar-key-{k}"), tang_core::a11y::Role::EditText, name, ax))
                .child(div().flex_1().child(self.text_field_el(("radar-key", k as usize), FocusedField::RadarKey(k), &style, hint, cx)))
                .into_any_element()
        });
        let [in0, in1, in2, in3, in4, in5] = inputs;
        let small = |s: &'static str| div().ty(Type::Details).text_color(c(t.text_dim())).child(s);
        let field = |input: AnyElement, limit: AnyElement, reset: AnyElement, label: &'static str, help: &'static str, st: String, use_: String| {
            div().flex().flex_col().gap_1()
                .child(div().ty(Type::Label).font_weight(gpui::FontWeight::BOLD).child(label))
                .child(input)
                .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(format!("{help} · {st}")))
                .child(div().pt_1().flex().gap_2()
                    .child(div().flex_1().flex().flex_col().gap_1().child(small("Requests per month")).child(limit))
                    .child(div().w(px(96.0)).flex().flex_col().gap_1().child(small("Resets on day")).child(reset)))
                .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(use_))
        };
        Some(
            div().id("radar-keys").absolute().inset_0().occlude()
                .when(!glass, |d| d.opacity(a).bg(ca(Rgb(0), (crate::popup::SCRIM * 255.0 * a) as u8)))
                .on_click(cx.listener(|v, _, _w, cx| v.radar_keys_close(cx)))
                .children(self.a11y.mark("cover/radar-keys", tang_core::a11y::Role::Pane, "Radar sources", tang_core::a11y::flag::DISMISSABLE))
                .child(
                    div().id("radar-keys-card").absolute().left(px(12.0)).right(px(12.0))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        // v2: one sheet of glass that slides up from below the screen.
                        .map(|d| if glass { d.top(px(top + 12.0 + vh * (1.0 - a))).p(px(20.0)).rounded(px(24.0)).child(self.radar_glass(24.0, 1.0)) } else { d.top(px(top + 12.0 - 24.0 * (1.0 - a))).p_4().rounded(px(20.0)).bg(c(t.surface())) })
                        .flex().flex_col().gap_3()
                        .child(div().flex().items_center().justify_between()
                            .child(div().ty(Type::H3).font_weight(gpui::FontWeight::BOLD).child("Radar sources"))
                            .child(self.icon_btn("radar-keys-close", "", "Close", Glyph::Close, t.text(), 44.0).on_click(cx.listener(|v, _, _w, cx| v.radar_keys_close(cx)))))
                        .child(div().ty(Type::P).text_color(c(t.text_dim())).child("Free: US radar and the HRRR forecast (US), RainViewer worldwide. Add a key for forecasts everywhere."))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child("RainViewer's free tier is for personal, educational and small non-commercial use."))
                        .child(field(in0, in2, in4, "Rainbow Weather key", "Forecast to +2 h, worldwide", status("rainbow", &self.state.radar_rainbow_key), used("rainbow")))
                        .child(field(in1, in3, in5, "WeatherAPI.com key", "Forecast to +1 h, US & Europe", status("weatherapi", &self.state.radar_weatherapi_key), used("weatherapi")))
                        .child((if glass {
                            self.glass_piece(div().id("radar-keys-save").relative().h(px(48.0)).rounded(px(24.0)).flex().items_center().justify_center().active(|d| d.opacity(0.7)), 24.0, -2.0)
                                .children(self.a11y.mark("radar-keys-save", tang_core::a11y::Role::Button, "Save", tang_core::a11y::flag::CLICKABLE))
                                .child(div().ty(Type::H4).text_color(c(t.text())).child("Save"))
                        } else { self.btn(tang_ui::button::button("radar-keys-save", "Save"), false) }).on_click(cx.listener(|v, _, _w, cx| v.radar_keys_save(cx)))),
                )
                .into_any_element(),
        )
    }

    /// −/+ buttons: ease one level, about the map centre.
    fn radar_zoom(&mut self, d: i32, cx: &mut Context<Self>) {
        let to = (self.radar.zf_to.round() + d as f32).clamp(ZOOM_MIN as f32, ZOOM_MAX as f32);
        self.radar.zf_to = to;
        self.radar_commit_zoom(cx);
        cx.notify();
    }

    /// The painted zoom follows where the shown zoom is heading; remembered per page.
    fn radar_commit_zoom(&mut self, cx: &mut Context<Self>) {
        let z = self.radar.zf_to.round().clamp(ZOOM_MIN as f32, ZOOM_MAX as f32) as u8;
        if z == self.radar.z { return }
        self.radar.z = z;
        let id = self.radar_page_id();
        self.state.radar_zoom.insert(id, z);
        self.save_state(cx);
        // In-flight work is for the old zoom: drop it (the shown images stay, placed by
        // their own views, until the new ones land).
        self.radar.gen += 1;
        self.radar.warm_busy = false;
        self.radar.busy = false;
    }

    /// The map centre now (world units), panned or the place.
    fn radar_center(&self) -> Option<(f64, f64)> {
        let (lat, lon, _) = self.radar.place.clone()?;
        Some(self.radar.center.unwrap_or_else(|| world(lat, lon)))
    }

    /// Page px per world unit at the shown zoom (`Cover` scale of the canvas).
    fn radar_unit(&self, vw: f32, vh: f32) -> f64 {
        let s0 = (vw / CW as f32).max(vh / CH as f32) as f64;
        s0 * TILE as f64 * 2f64.powf(self.radar.zf as f64)
    }

    /// Drag the map by (dx, dy) page px.
    fn radar_pan_by(&mut self, dx: f32, dy: f32, vw: f32, vh: f32) {
        let Some((cx0, cy0)) = self.radar_center() else { return };
        let u = self.radar_unit(vw, vh);
        self.radar.center = Some(((cx0 - dx as f64 / u).clamp(0.0, 1.0), (cy0 - dy as f64 / u).clamp(0.02, 0.98)));
    }

    /// Pinch by factor `k` about page point (fx, fy): the spot under the fingers stays put.
    fn radar_pinch_by(&mut self, k: f32, fx: f32, fy: f32, vw: f32, vh: f32) {
        let Some((cx0, cy0)) = self.radar_center() else { return };
        let u0 = self.radar_unit(vw, vh);
        let (ox, oy) = ((fx - vw / 2.0) as f64, (fy - vh / 2.0) as f64);
        let (wx, wy) = (cx0 + ox / u0, cy0 + oy / u0);
        self.radar.zf = (self.radar.zf + k.max(0.05).log2()).clamp(ZOOM_MIN as f32 - 0.4, ZOOM_MAX as f32 + 0.4);
        self.radar.zf_to = self.radar.zf;
        let u1 = self.radar_unit(vw, vh);
        self.radar.center = Some((wx - ox / u1, (wy - oy / u1).clamp(0.02, 0.98)));
    }

    /// Back to the weather place.
    fn radar_recenter(&mut self, cx: &mut Context<Self>) {
        if self.radar.center.is_some() { self.radar.homing = true }
        cx.notify();
    }

    /// Ease the shown zoom toward its target; true while moving.
    fn radar_ease_zoom(&mut self, dt: f32) -> bool {
        if self.radar.homing {
            let home = self.radar.place.as_ref().map(|(lat, lon, _)| world(*lat, *lon));
            match (self.radar.center, home) {
                (Some((x, y)), Some((hx, hy))) if self.radar.grab.is_none() => {
                    let k = (dt as f64 * 10.0).min(1.0);
                    let (nx, ny) = (x + (hx - x) * k, y + (hy - y) * k);
                    // Done within a tenth of a canvas pixel at the painted zoom.
                    if ((nx - hx).abs() + (ny - hy).abs()) * TILE as f64 * 2f64.powi(self.radar.z as i32) < 0.1 {
                        self.radar.center = None;
                        self.radar.homing = false;
                    } else {
                        self.radar.center = Some((nx, ny));
                    }
                    return true;
                }
                _ => self.radar.homing = false,
            }
        }
        let d = self.radar.zf_to - self.radar.zf;
        if d.abs() < 1e-3 { self.radar.zf = self.radar.zf_to; return false }
        self.radar.zf += d * (dt * 14.0).min(1.0);
        true
    }

    /// Advance the loop clock; returns whether frames should keep coming.
    fn radar_tick(&mut self) -> bool {
        let now = Instant::now();
        let dt = self.radar.last_tick.map_or(0.0, |t| (now - t).as_secs_f32()).min(0.1);
        self.radar.last_tick = Some(now);
        let n = self.radar.tl.as_ref().map_or(0, |t| t.slots.len());
        if !self.radar.playing || n < 2 {
            return self.radar.shown_at.is_some_and(|t| t.elapsed().as_secs_f32() < FADE_S);
        }
        let last = (n - 1) as f32;
        if self.radar.pos >= last {
            self.radar.hold += dt;
            if self.radar.hold >= HOLD_S { self.radar.pos = 0.0; self.radar.hold = 0.0 }
        } else {
            // Never run past what's painted (paints run a step ahead): a slot that is still downloading holds
            // the loop on the last frame instead of the loop skipping to whatever lands.
            let Some(shown) = self.radar.cur.as_ref().map(|(_, q, _)| *q) else { return true };
            let next = (self.radar.pos + dt * SLOTS_PER_S).min(last).min(shown.max(0.0));
            self.radar.pos = self.radar.pos.max(next);
        }
        true
    }

    pub(super) fn radar_page(&mut self, top: f32, bottom: f32, window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.radar.hosted { self.radar_enter(cx) }
        let t = self.themes.active().clone();
        let vs = window.viewport_size();
        let (vw, vh): (f32, f32) = (vs.width.into(), vs.height.into());
        if self.radar.status == Status::Ready {
            if self.radar.loaded_at.is_some_and(|l| l.elapsed().as_secs() >= REFRESH_S) { self.radar_load(cx) }
            self.radar_theme_check();
            if self.radar.usage_saved_at.is_none_or(|t| t.elapsed().as_secs() >= 20) {
                self.radar.usage_saved_at = Some(std::time::Instant::now());
                self.radar_save_usage(cx);
            }
            // Hold the loop still while the pager moves: a new 768×1024 frame upload
            // mid-swipe costs a vsync (frame-check: 2.7% janky with it).
            let moving = self.page_x.pos.abs() > 1e-3 || self.hpan.start.is_some();
            let dt = self.radar.last_tick.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.1);
            let easing = self.radar_ease_zoom(dt);
            if moving {
                self.radar.last_tick = None;
                if self.radar.shown_at.is_some_and(|t| t.elapsed().as_secs_f32() < FADE_S) { window.request_animation_frame() }
            } else {
                if self.radar_tick() || easing { window.request_animation_frame() }
                // While a finger is on the map the shown images just move; repaint
                // once it lets go (a frame painted mid-drag is stale on arrival).
                if self.radar.grab.is_none() {
                    self.radar_base(cx);
                    self.radar_request(cx);
                    self.radar_warm(cx);
                }
            }
        }
        if std::mem::take(&mut self.radar.hint_due) && self.state.radar_hint_seen < 2 && self.radar.hint_at.is_none() {
            self.state.radar_hint_seen += 1;
            self.save_state(cx);
            self.radar.hint_at = Some(Instant::now());
        }
        let fade = self.radar.shown_at.map_or(1.0, |s| (s.elapsed().as_secs_f32() / FADE_S).clamp(0.0, 1.0));
        // Every image sits where its own view says, at the shown zoom and centre.
        let center = self.radar_center();
        let u = self.radar_unit(vw, vh);
        let place_at = |v: &View| -> Option<(f32, f32, f32, f32)> {
            let (cx0, cy0) = center?;
            let (x, y, w, h) = v.world_rect();
            Some((vw / 2.0 + ((x - cx0) * u) as f32, vh / 2.0 + ((y - cy0) * u) as f32, (w * u) as f32, (h * u) as f32))
        };
        let relief = self.radar_relief(place_at, window);
        let layer = |im: Arc<RenderImage>, v: &View, a: f32| place_at(v).map(|(x, y, w, h)| {
            div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).child(img(im).size_full()).opacity(a)
        });
        let dot = self.radar.place.as_ref().and_then(|(lat, lon, _)| {
            let (cx0, cy0) = center?;
            let (wx, wy) = world(*lat, *lon);
            Some((vw / 2.0 + ((wx - cx0) * u) as f32, vh / 2.0 + ((wy - cy0) * u) as f32))
        });
        let map = div()
            .absolute()
            .inset_0()
            // v2: the map is printed on the paper sheet itself.
            .when(!self.glass_menus(), |d| d.bg(c(t.bg())))
            .overflow_hidden()
            .children(relief)
            .children(self.radar.base.as_ref().and_then(|(v, _, im)| layer(im.clone(), v, 1.0)))
            .children(self.radar.cur.as_ref().and_then(|(im, _, v)| layer(im.clone(), v, fade)))
            .children(self.radar_labels(&t, vw, vh, top, bottom))
            .children(dot.map(|(x, y)| {
                // You are here.
                div().absolute().left(px(x - 7.0)).top(px(y - 7.0)).size(px(12.0)).rounded(px(6.0)).bg(c(t.accent())).border_2().border_color(c(t.bg()))
            }))
            .child(self.radar_gestures(top, bottom, vw, vh, cx));
        self.radar_sheet_step();
        self.radar_lead(&self.radar.out_a, 0.0, -(top + 120.0));
        let header = self.radar_header(&t, top, cx);
        self.radar_lead(&self.radar.idle_a, SIDE + 80.0, 0.0);
        let rail = self.radar_zoom_rail(&t, bottom, cx);
        self.radar_lead(&self.radar.idle_a, 0.0, bottom + PANEL_H + 40.0);
        let controls = self.radar_controls(&t, bottom, cx);
        self.glass_lead.set((0.0, 0.0));
        let (hint, message) = (self.radar_hint(&t, bottom, window), self.radar_message(&t));
        self.radar_lead(&self.radar.sheet_a, 0.0, -vh);
        let sheet = self.radar_keys_sheet(&t, top, vh, cx);
        self.glass_lead.set((0.0, 0.0));
        div()
            .id("radar-page")
            .size_full()
            .relative()
            .text_color(c(t.text()))
            .child(map)
            // v2: every panel over the map is glass, drawn here (over the map, under its words).
            .children(self.float_marker())
            .child(header)
            .children(rail)
            .child(controls)
            .children(hint)
            .children(message)
            .children(sheet)
            .into_any_element()
    }

    /// Place names over the map: biggest places first, more as you zoom in, never
    /// overlapping each other, the header or the controls.
    fn radar_labels(&self, t: &Theme, vw: f32, vh: f32, top: f32, bottom: f32) -> Vec<AnyElement> {
        let Some((cx0, cy0)) = self.radar_center() else { return vec![] };
        let u = self.radar_unit(vw, vh);
        let zf = self.radar.zf;
        let paper = self.glass_menus();
        let (y_min, y_max) = self.radar_free(top, bottom, vh);
        let mut boxes: Vec<(f32, f32, f32, f32)> = vec![];
        // The "you are here" dot keeps its space.
        if let Some((lat, lon, _)) = &self.radar.place {
            let (wx, wy) = world(*lat, *lon);
            let (x, y) = (vw / 2.0 + ((wx - cx0) * u) as f32, vh / 2.0 + ((wy - cy0) * u) as f32);
            boxes.push((x - 10.0, y - 10.0, x + 10.0, y + 10.0));
        }
        if self.glass_menus() {
            let (l, lo, hi) = self.radar_rail(bottom);
            boxes.push((vw - l - 4.0, vh - hi - 8.0, vw, vh - lo + 8.0));
        }
        let mut out = vec![];
        for p in basemap::places() {
            if p.min_zoom as f32 > zf + 0.25 { break }
            let (wx, wy) = world(p.lat as f64, p.lon as f64);
            let (x, y) = (vw / 2.0 + ((wx - cx0) * u) as f32, vh / 2.0 + ((wy - cy0) * u) as f32);
            if x < 0.0 || x > vw || y < y_min || y > y_max { continue }
            // Details type: ≈ 6.6 px per character, 16 px line; label sits right of its dot.
            let w = p.name.chars().count() as f32 * 6.6 + 10.0;
            let b = (x - 3.0, y - 9.0, x + 6.0 + w, y + 9.0);
            if b.2 > vw - 4.0 || boxes.iter().any(|o| b.0 < o.2 && b.2 > o.0 && b.1 < o.3 && b.3 > o.1) { continue }
            boxes.push(b);
            // Smaller places come in softly as the zoom passes their level.
            let a = ((zf + 0.25 - p.min_zoom as f32) / 0.5).clamp(0.0, 1.0);
            out.push(
                div().absolute().left(px(x - 2.5)).top(px(y - 8.0)).opacity(a).flex().items_center().gap(px(3.0))
                    .child(div().size(px(5.0)).rounded(px(2.0)).bg(ca(t.text(), 0xaa)))
                    .child(div().px(px(3.0)).rounded(px(4.0)).bg(ca(t.bg(), if paper { 0x66 } else { 0x99 })).ty(Type::Details).text_color(c(t.text())).whitespace_nowrap().child(p.name.clone()))
                    .into_any_element(),
            );
            if out.len() >= 48 { break }
        }
        out
    }

    /// One finger pans, two fingers zoom; pages swipe from below the controls; a mouse drags (desktop).
    fn radar_gestures(&self, top: f32, bottom: f32, vw: f32, vh: f32, cx: &mut Context<Self>) -> AnyElement {
        const EDGE: f32 = 24.0;
        let entity = cx.entity().downgrade();
        let (y0, y1) = self.radar_free(top, bottom, vh);
        let rail = self.glass_menus().then(|| self.radar_rail(bottom)); // motion: static (a hit area, not an element)
        let on_map = move |p: gpui::Point<gpui::Pixels>| {
            let (x, y): (f32, f32) = (p.x.into(), p.y.into());
            if rail.is_some_and(|(l, lo, hi)| x > vw - l && y > vh - hi && y < vh - lo) { return false }
            x > EDGE && x < vw - EDGE && y > y0 && y < y1
        };
        canvas(|_, _, _| {}, move |_, _, window, _| {
            // Touch: one finger pans the map, two fingers zoom about their midpoint;
            // a swipe below the controls (off the map) is the pager's.
            // Mouse drag (desktop).
            {
                let entity1 = entity.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _w, cx| {
                    if !phase.bubble() || e.button != MouseButton::Left || !on_map(e.position) { return }
                    let Some(ent) = entity1.upgrade() else { return };
                    if ent.read(cx).radar.keys_open { return }
                    ent.update(cx, |v, cx| v.radar_drag((e.position.x.into(), e.position.y.into()), false, vw, vh, cx));
                });
                let entity2 = entity.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _w, cx| {
                    if !phase.bubble() || e.pressed_button != Some(MouseButton::Left) { return }
                    let Some(ent) = entity2.upgrade() else { return };
                    if ent.read(cx).radar.grab.is_none() { return }
                    ent.update(cx, |v, cx| v.radar_drag((e.position.x.into(), e.position.y.into()), false, vw, vh, cx));
                });
                let entity3 = entity.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _w, cx| {
                    if !phase.bubble() { return }
                    let Some(ent) = entity3.upgrade() else { return };
                    if ent.read(cx).radar.grab.is_none() { return }
                    ent.update(cx, |v, cx| v.radar_drag((e.position.x.into(), e.position.y.into()), true, vw, vh, cx));
                });
            }
            // One finger pans (the drag is the map's, not a page swipe).
            {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &gpui::TouchDragEvent, phase, window, cx| {
                    if !phase.bubble() { return }
                    let Some(ent) = entity.upgrade() else { return };
                    let r = ent.read(cx);
                    if e.phase == TouchPhase::Started {
                        if r.radar.keys_open || !on_map(e.start_position) { return }
                        window.prevent_default();
                        ent.update(cx, |v, cx| {
                            v.radar.dragging = true;
                            v.radar.hint_due = true;
                            v.radar.grab = None;
                            v.radar_drag((e.start_position.x.into(), e.start_position.y.into()), false, vw, vh, cx);
                        });
                        return;
                    }
                    if !r.radar.dragging { return }
                    let ended = matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled);
                    ent.update(cx, |v, cx| {
                        if ended { v.radar.dragging = false }
                        if v.radar.pinching { return }
                        v.radar_drag((e.position.x.into(), e.position.y.into()), ended, vw, vh, cx);
                    });
                });
            }
            // Pinch (two fingers; touchpad on desktop).
            {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &gpui::PinchEvent, phase, _w, cx| {
                    if !phase.bubble() { return }
                    let Some(ent) = entity.upgrade() else { return };
                    ent.update(cx, |v, cx| {
                        let ended = matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled);
                        let p: (f32, f32) = (e.position.x.into(), e.position.y.into());
                        if e.phase == TouchPhase::Started {
                            // The first finger may have begun a page swipe: undo it.
                            v.page_cancel_pan();
                            v.radar.homing = false;
                            // Pan from the midpoint on, not from a one-finger drag's last spot.
                            v.radar.grab = None;
                        }
                        if ended {
                            v.radar.pinching = false;
                            v.radar.grab = None;
                            v.radar.zf_to = v.radar.zf.round().clamp(ZOOM_MIN as f32, ZOOM_MAX as f32);
                        } else {
                            v.radar.pinching = true;
                            // Zoom about the fingers' midpoint (panning is the Pan button's).
                            v.radar_pinch_by(1.0 + e.delta, p.0, p.1, vw, vh);
                            v.radar.grab = Some(Grab { last: Some(p) });
                        }
                        v.radar_commit_zoom(cx);
                        cx.notify();
                    });
                });
            }
        })
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Drag along the timeline to scrub (a drag starting on it is the timeline's,
    /// not a page swipe). Steps frame by frame, like the bar.
    fn radar_scrub_drag(&self, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity().downgrade();
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let (x0, w): (f32, f32) = (b.origin.x.into(), b.size.width.into());
            let slot = move |x: f32| (((x - x0) / w.max(1.0)) * n as f32).floor().clamp(0.0, n.saturating_sub(1) as f32);
            let set = move |ent: &gpui::Entity<LauncherView>, x: f32, cx: &mut gpui::App| ent.update(cx, |v, cx| {
                v.radar.pos = slot(x);
                v.radar.playing = false;
                cx.notify();
            });
            {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &gpui::TouchDragEvent, phase, window, cx| {
                    if !phase.bubble() { return }
                    let Some(ent) = entity.upgrade() else { return };
                    if e.phase == TouchPhase::Started {
                        if !b.contains(&e.start_position) { return }
                        window.prevent_default();
                        ent.update(cx, |v, _| v.radar.scrubbing = true);
                    } else if !ent.read(cx).radar.scrubbing { return }
                    let p = if e.phase == TouchPhase::Started { e.start_position } else { e.position };
                    set(&ent, p.x.into(), cx);
                    if matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled) { ent.update(cx, |v, _| v.radar.scrubbing = false) }
                });
            }
            {
                let entity = entity.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _w, cx| {
                    if !phase.bubble() || e.pressed_button != Some(MouseButton::Left) || !b.contains(&e.position) { return }
                    let Some(ent) = entity.upgrade() else { return };
                    set(&ent, e.position.x.into(), cx);
                });
            }
        })
        .absolute()
        .inset_0()
        .into_any_element()
    }

    fn radar_drag(&mut self, p: (f32, f32), ended: bool, vw: f32, vh: f32, cx: &mut Context<Self>) {
        let last = self.radar.grab.and_then(|g| g.last);
        if let (Some((lx, ly)), false) = (last, self.radar.pinching) { self.radar_pan_by(p.0 - lx, p.1 - ly, vw, vh) }
        self.radar.homing = false;
        self.radar.grab = if ended { None } else { Some(Grab { last: Some(p) }) };
        cx.notify();
    }

    /// "Swipe below the controls": rises in above the controls, holds, fades out.
    fn radar_hint(&mut self, t: &Theme, bottom: f32, window: &mut gpui::Window) -> Option<AnyElement> {
        const IN: f32 = 0.25;
        const HOLD: f32 = 3.2;
        let e = self.radar.hint_at?.elapsed().as_secs_f32();
        if e > HOLD + IN { self.radar.hint_at = None; return None }
        window.request_animation_frame();
        let a = (e / IN).min((HOLD + IN - e) / IN).clamp(0.0, 1.0);
        Some(
            div().absolute().left_0().right_0().bottom(px(bottom + if self.glass_menus() { PANEL_H + 20.0 } else { 96.0 } - 8.0 * (1.0 - a))).px_4().flex().justify_center().opacity(a).child(
                // Wraps (centred) instead of running off both edges at large font scales.
                div().max_w_full().px_4().py_2().rounded(px(18.0))
                    .map(|d| if self.glass_menus() { d.relative().child(self.radar_glass(18.0, a)).text_color(c(t.text())) } else { d.bg(c(t.text())).text_color(c(t.bg())) }).ty(Type::Details).text_center()
                    .child("Swipe below the controls to swang pages."),
            )
            .into_any_element(),
        )
    }

    fn radar_header(&self, t: &Theme, top: f32, cx: &mut Context<Self>) -> AnyElement {
        let (title, sub) = match (&self.radar.tl, &self.radar.place) {
            (Some(tl), Some(_)) if !tl.slots.is_empty() => {
                let i = (self.radar.pos.round() as usize).min(tl.slots.len() - 1);
                let anchor = tl.slots[tl.now_index.saturating_sub(1).min(tl.slots.len() - 1)].time;
                let fc = i >= tl.now_index;
                (when_label(tl.slots[i].time, anchor, super::rec_view::now_local() - now_s()), if fc { "Forecast" } else { "Radar" })
            }
            _ => ("Radar".to_string(), ""),
        };
        let place = self.radar.place.as_ref().map(|p| p.2.clone()).unwrap_or_default();
        let glass = self.glass_menus();
        // The sources sheet takes the panels' place: this one leaves over the top.
        let out = if glass { self.radar_out() } else { 0.0 };
        div()
            .absolute()
            .top(px(top + 8.0 - (top + 120.0) * out))
            .left(px(16.0))
            .right(px(16.0))
            .flex()
            .justify_between()
            .items_start()
            .child(
                // Shrinks with the row and ellipsizes the place line (it ran off the edge at 2.0×).
                div().flex_1().min_w_0().map(|d| if glass { d.relative().px(px(20.0)).py(px(12.0)).rounded(px(24.0)).child(self.radar_glass(24.0, 1.0)) } else { d.px_3().py_2().rounded(px(12.0)).bg(ca(t.surface(), 0xe6)) }).flex().flex_col()
                    .child(div().map(|d| if glass { d.ty(Type::H2) } else { d.ty(Type::H3).font_weight(gpui::FontWeight::BOLD) }).child(title))
                    .child(div().ty(Type::Details).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c(t.text_dim())).child(if sub.is_empty() { place.clone() } else { format!("{sub} · {place}") })),
            )
            .child(
                div().id("radar-more").flex_none()
                    .map(|d| if glass { d.relative().ml(px(12.0)).size(px(48.0)).rounded(px(24.0)).active(|d| d.opacity(0.7)).child(self.radar_glass(24.0, 1.0)) } else { d.size(px(40.0)).rounded(px(20.0)).bg(ca(t.surface(), 0xe6)).active(|d| d.bg(c(t.surface()))) })
                    .flex().items_center().justify_center()
                    .children(self.a11y.mark("radar-more", tang_core::a11y::Role::Button, "More options", tang_core::a11y::flag::CLICKABLE))
                    // Drawn dots: the UI font has no "⋮".
                    .child(div().flex().flex_col().gap(px(3.0)).children((0..3).map(|_| div().size(px(4.0)).rounded(px(2.0)).bg(c(t.text())))))
                    .on_click(cx.listener(|v, _, _w, cx| v.radar_keys_open(cx))),
            )
            .into_any_element()
    }

    /// v2: zoom on its own glass pill at the map's right, and "back to my place"
    /// growing in above it once the map is panned away.
    fn radar_zoom_rail(&self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.glass_menus() { return None }
        let out = self.radar_idle();
        let away = self.tog(704, 0, self.radar.center.is_some() && !self.radar.homing).clamp(0.0, 1.0);
        let (_, lo, _) = self.radar_rail(bottom);
        let fg = t.text();
        Some(
            div().absolute().right(px(SIDE - (SIDE + 80.0) * out)).bottom(px(lo)).w(px(48.0)).flex().flex_col().gap(px(12.0))
                // motion: static (mounted while `away` > 0; its glass and icon grow with it)
                .children((away > 0.0).then(|| div().id("radar-recenter-key").relative().size(px(48.0)).rounded(px(24.0)).child(self.radar_glass(24.0, away))
                    .child(div().opacity(away).child(self.icon_btn("radar-recenter", "", "Back to my place", Glyph::Crosshair, fg, 48.0).on_click(cx.listener(|v, _, _w, cx| v.radar_recenter(cx)))))))
                .child(div().relative().w(px(48.0)).h(px(96.0)).rounded(px(24.0)).flex().flex_col().child(self.radar_glass(24.0, 1.0))
                    .child(self.icon_btn("radar-zoom-in", "", "Zoom in", Glyph::Plus, fg, 48.0).on_click(cx.listener(|v, _, _w, cx| v.radar_zoom(1, cx))))
                    .child(div().id("radar-zoom-out").relative().size(px(48.0)).rounded(px(24.0)).flex().items_center().justify_center().active(|d| d.bg(ca(fg, 0x2e)))
                        .children(self.a11y.mark("radar-zoom-out", tang_core::a11y::Role::Button, "Zoom out", tang_core::a11y::flag::CLICKABLE))
                        // The Plus glyph's own bar.
                        .child(div().w(px(16.0)).h(px(2.4)).rounded(px(1.2)).bg(c(fg)))
                        .on_click(cx.listener(|v, _, _w, cx| v.radar_zoom(-1, cx)))))
                .into_any_element(),
        )
    }

    fn radar_controls(&self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let tl = self.radar.tl.clone();
        let n = tl.as_ref().map_or(0, |t| t.slots.len());
        let now_i = tl.as_ref().map_or(0, |t| t.now_index);
        let pos = self.radar.pos;
        let fg = t.text();
        let play = self.icon_btn("radar-play", "", if self.radar.playing { "Pause" } else { "Play" }, if self.radar.playing { Glyph::PauseBars } else { Glyph::Play }, fg, 44.0)
            .on_click(cx.listener(|v, _, _w, cx| {
                v.radar.playing = !v.radar.playing;
                v.radar.last_tick = None;
                cx.notify();
            }));
        // Scrub: one segment per frame the data has (10 min of radar or forecast, then
        // 30 min further out). It steps with the shown frame, never fills smoothly:
        // played frames are filled, the shown one is full strength, forecast frames sit
        // past a gap after "now".
        let shown = (pos.round() as usize).min(n.saturating_sub(1));
        let seg = |i: usize| {
            let fc = i >= now_i;
            let col = if i < shown { ca(t.accent(), 0x99) } else if i == shown { c(t.accent()) } else { ca(fg, if fc { 0x22 } else { 0x40 }) };
            div().id(("radar-slot", i)).flex_1().h_full().flex().items_center()
                .when(i == now_i && i > 0, |d| d.ml(px(5.0))) // motion: static (layout: the gap at "now")
                .child(div().w_full().h(px(if i == shown { 10.0 } else { 6.0 })).rounded(px(3.0)).bg(col))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.radar.pos = i as f32;
                    v.radar.playing = false;
                    cx.notify();
                }))
        };
        let scrub = div().flex_1().h(px(40.0)).relative().flex().items_center().gap(px(2.0)).children((0..n).map(seg))
            .child(self.radar_scrub_drag(n, cx))
            .children(self.a11y.mark("radar-scrub", tang_core::a11y::Role::Button, "Timeline", tang_core::a11y::flag::CLICKABLE));
        // Short credits (every provider asks for one).
        let credits = self.radar.engine.as_ref().map(|e| {
            let mut v: Vec<&str> = vec![basemap::ATTRIBUTION];
            if self.radar.has_streets { v.push("© OpenStreetMap contributors") }
            v.push("Terrain Tiles");
            for s in e.attribution().into_iter().map(short_credit) { if !v.contains(&s) { v.push(s) } }
            v.join(" · ")
        });
        if self.glass_menus() {
            // v2: one glass panel. The timeline is a well pressed into it; the
            // credits are its small print. It sinks away under the sources sheet.
            let out = self.radar_idle();
            return div().absolute().left(px(SIDE)).right(px(SIDE)).bottom(px(bottom + 8.0 - (bottom + PANEL_H + 40.0) * out)).min_h(px(PANEL_H)).rounded(px(24.0))
                .child(self.radar_glass(24.0, 1.0))
                .px(px(8.0)).pt(px(8.0)).pb(px(8.0)).flex().flex_col().gap(px(4.0))
                .child(div().flex().items_center().gap(px(4.0)).child(play)
                    .child(self.glass_piece(div().relative().flex_1().min_w_0().h(px(32.0)).mr(px(8.0)).rounded(px(16.0)).px(px(12.0)).flex().items_center(), 16.0, -1.0).child(scrub)))
                .child(div().relative().px(px(12.0)).ty(Type::Details).text_center().text_color(c(t.text_dim())).line_clamp(2).child(credits.unwrap_or_default()))
                .into_any_element();
        }
        // Shown only once the map is panned away; fades (its space is kept).
        let away = self.tog(704, 0, self.radar.center.is_some() && !self.radar.homing);
        let recenter = self.icon_btn("radar-recenter", "", "Back to my place", Glyph::Crosshair, fg, 44.0).opacity(away)
            .on_click(cx.listener(|v, _, _w, cx| v.radar_recenter(cx)));
        let zoom_out = div().id("radar-zoom-out").size(px(40.0)).rounded(px(20.0)).flex().items_center().justify_center().active(|d| d.bg(ca(fg, 0x2e)))
            .children(self.a11y.mark("radar-zoom-out", tang_core::a11y::Role::Button, "Zoom out", tang_core::a11y::flag::CLICKABLE))
            .child(div().ty(Type::H3).child("−"))
            .on_click(cx.listener(|v, _, _w, cx| v.radar_zoom(-1, cx)));
        let zoom_in = self.icon_btn("radar-zoom-in", "", "Zoom in", Glyph::Plus, fg, 44.0).on_click(cx.listener(|v, _, _w, cx| v.radar_zoom(1, cx)));
        // One line, above the controls.
        div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(bottom + 4.0))
            .flex()
            .flex_col()
            .gap_1()
            .children(credits.map(|s| div().flex().child(div().max_w_full().px_2().rounded(px(8.0)).bg(ca(t.bg(), 0xb3)).overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::Details).text_color(c(t.text_dim())).child(s))))
            .child(div().px_2().py_1().rounded(px(20.0)).bg(ca(t.surface(), 0xe6)).flex().items_center().gap_1().child(play).child(scrub).child(recenter).child(zoom_out).child(zoom_in))
            .into_any_element()
    }

    fn radar_message(&self, t: &Theme) -> Option<AnyElement> {
        let text = |st: &Status| -> Option<(&'static str, &'static str)> {
            Some(match st {
                Status::Ready | Status::Idle => return None,
                Status::Loading => ("Fetching the radar…", "Clouds incoming, hang tight."),
                Status::NoPlace => ("Where you at?", "Set a place in Weather (Settings › The Lowdown) and the radar will hang right there."),
                Status::Failed(_) => ("No radar right now", "Every source let us down. It'll try again in a few minutes, no need to bang."),
            })
        };
        // Fades in and out (nothing pops); keeps the last words while fading out.
        let now = text(&self.radar.status);
        if let Some(m) = now { self.radar.last_msg.set(Some(m)) }
        let a = self.tog(702, 0, now.is_some());
        let (head, body) = self.radar.last_msg.get().filter(|_| a > 0.0)?;
        Some(
            div().absolute().inset_0().flex().items_center().justify_center().px_6().opacity(a).child(
                // Wraps inside the page (it ran off both sides).
                div().max_w_full().min_w_0().px_5().py_4().map(|d| if self.glass_menus() { d.relative().rounded(px(24.0)).child(self.radar_glass(24.0, a)) } else { d.rounded(px(18.0)).bg(ca(t.surface(), 0xf0)) }).flex().flex_col().gap_1()
                    .child(div().ty(Type::H3).font_weight(gpui::FontWeight::BOLD).child(head))
                    .child(div().ty(Type::P).text_color(c(t.text_dim())).child(body)),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(when_label(1000, 1000, 0), "Now");
        let noon = 20_000 * 86_400 + 12 * 3600;
        assert_eq!(when_label(noon - 2400, noon, 0), "11:20 am");
        assert_eq!(when_label(noon + 4800, noon, 0), "1:20 pm");
        assert_eq!(when_label(noon + 7200, noon, -3600), "1:00 pm");
        assert_eq!(when_label(noon - 12 * 3600 + 300, noon, 0), "12:05 am");
    }

    #[test]
    fn view_centres_and_covers_canvas() {
        let v = View::at(6, world(41.6, -93.6));
        let tiles = v.tiles();
        assert!(tiles.len() >= COLS * ROWS);
        // Every canvas pixel is covered by some tile.
        let covered = |px: i64, py: i64| tiles.iter().any(|(_, _, dx, dy)| px >= *dx && px < dx + TILE as i64 && py >= *dy && py < dy + TILE as i64);
        assert!(covered(0, 0) && covered(CW as i64 - 1, CH as i64 - 1) && covered(CW as i64 / 2, CH as i64 / 2));
    }
}
