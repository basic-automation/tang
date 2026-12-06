//! Radar page (ROADMAP Phase 16): live rain and snow from several sources merged by
//! `tang-radar`, drawn in the shown look's colours over a themed map, animated with
//! motion-tracked in-between frames.
//!
//! Threading: the page never blocks. Listing frames, fetching tiles, merging,
//! morphing and painting all run on the background executor; the UI keeps the two
//! newest finished images and cross-fades between them while the loop plays.

use std::sync::Arc;
use std::time::Instant;

use gpui::{div, img, prelude::*, px, AnyElement, Context, RenderImage};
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
const STEPS: f32 = 4.0;
/// Hold on the last frame before the loop restarts.
const HOLD_S: f32 = 1.2;
const ZOOM_MIN: u8 = 4;
const ZOOM_MAX: u8 = 9;
const ZOOM_DEFAULT: u8 = 6;
/// Cross-fade between consecutive finished frames.
const FADE_S: f32 = 0.14;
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
    hosted: bool,
    pub(super) status: Status,
    engine: Option<Arc<Radar>>,
    tl: Option<Timeline>,
    loaded_at: Option<Instant>,
    /// Where the map is centred (the Lowdown's weather place).
    place: Option<(f64, f64, String)>,
    z: u8,
    pos: f32,
    playing: bool,
    last_tick: Option<Instant>,
    hold: f32,
    /// Newest finished frame and the one it fades over.
    cur: Option<(Arc<RenderImage>, f32)>,
    prev: Option<Arc<RenderImage>>,
    shown_at: Option<Instant>,
    busy: bool,
    gen: u64,
    theme_key: u64,
    /// Themed coastlines and borders for (zoom, theme key).
    base: Option<(u8, u64, Arc<RenderImage>)>,
    base_busy: bool,
    /// "Radar sources" sheet: paid keys.
    keys_open: bool,
    keys: Option<[TextFieldState; 2]>,
    last_msg: std::cell::Cell<Option<(&'static str, &'static str)>>,
}

/// Map view: zoom and the canvas's top-left in global pixels at that zoom.
#[derive(Clone, Copy)]
struct View { z: u8, ox: f64, oy: f64 }

impl View {
    fn centred(z: u8, lat: f64, lon: f64) -> Self {
        let n = (1u64 << z) as f64 * TILE as f64;
        let gx = (lon + 180.0) / 360.0 * n;
        let r = lat.to_radians();
        let gy = (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
        Self { z, ox: gx - CW as f64 / 2.0, oy: gy - CH as f64 / 2.0 }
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
    for (x, y, dx, dy) in view.tiles() {
        let t = engine.frame(tl, pos, view.z, x, y);
        blit(&mut canvas, &ramp.paint(&t), dx, dy);
    }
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

/// "Now", "40 min ago", "in 1 h 20 min".
pub(super) fn when_label(slot_time: i64, anchor: i64) -> String {
    let m = ((slot_time - anchor) as f64 / 60.0).round() as i64;
    let span = |m: i64| if m >= 60 { if m % 60 == 0 { format!("{} h", m / 60) } else { format!("{} h {} min", m / 60, m % 60) } } else { format!("{m} min") };
    match m {
        -4..=4 => "Now".into(),
        m if m < 0 => format!("{} ago", span(-m)),
        m => format!("In {}", span(m)),
    }
}

impl RadarUi {
    fn fields(&mut self) -> &mut [TextFieldState; 2] {
        self.keys.get_or_insert_with(|| [text_input::single("", text_input::cap::KEY), text_input::single("", text_input::cap::KEY)])
    }
    pub(super) fn key_field(&self, k: u8) -> Option<&TextFieldState> { self.keys.as_ref().map(|f| &f[k.min(1) as usize]) }
    pub(super) fn key_field_mut(&mut self, k: u8) -> &mut TextFieldState { &mut self.fields()[k.min(1) as usize] }
}

impl LauncherView {
    /// A radar key field has the keyboard (the page stays up under the IME).
    pub(super) fn radar_has_focus(&self) -> bool { matches!(self.focused, Some(FocusedField::RadarKey(_))) }

    fn radar_page_id(&self) -> String { self.pager_state().1 }

    /// The page left the screen: stop playback and work, keep what's loaded.
    pub(super) fn radar_page_leave(&mut self) {
        self.radar.hosted = false;
        self.radar.playing = false;
        self.radar.last_tick = None;
        self.radar.gen += 1;
        self.radar.busy = false;
    }

    fn radar_enter(&mut self, cx: &mut Context<Self>) {
        self.radar.hosted = true;
        let w = &self.layout.weather;
        // motion: static (data, not an element)
        self.radar.place = w.has_place().then(|| (w.lat, w.lon, w.place.clone()));
        self.radar.z = self.state.radar_zoom.get(&self.radar_page_id()).copied().unwrap_or(ZOOM_DEFAULT).clamp(ZOOM_MIN, ZOOM_MAX);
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
            Arc::new(Radar::new(sources::default_chain(Some(rk), Some(wk), lat, lon), Box::new(Http::default())))
        });
        self.radar.engine = Some(engine.clone());
        self.radar.gen += 1;
        let gen = self.radar.gen;
        let task = cx.background_executor().spawn(async move {
            let now = now_s();
            let ok = engine.refresh(now);
            engine.clear_cache();
            (ok, engine.timeline(now), engine.health())
        });
        cx.spawn(async move |this, cx| {
            let (ok, tl, health) = task.await;
            let _ = this.update(cx, |v, cx| {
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
                    v.radar.cur = None;
                    v.radar.prev = None;
                    v.radar.busy = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn radar_view(&self) -> Option<View> {
        let (lat, lon, _) = self.radar.place.clone()?;
        Some(View::centred(self.radar.z, lat, lon))
    }

    /// Ask for the frame at the (quantised) current position if none is in flight.
    fn radar_request(&mut self, cx: &mut Context<Self>) {
        if self.radar.busy { return }
        let (Some(engine), Some(tl), Some(view)) = (self.radar.engine.clone(), self.radar.tl.clone(), self.radar_view()) else { return };
        let q = (self.radar.pos * STEPS).round() / STEPS;
        if self.radar.cur.as_ref().is_some_and(|(_, p)| (*p - q).abs() < 1e-3) { return }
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
                    v.radar.prev = v.radar.cur.take().map(|(i, _)| i);
                    v.radar.cur = Some((im, q));
                    v.radar.shown_at = Some(Instant::now());
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Theme changed under the page: repaint the radar in the new colours.
    fn radar_theme_check(&mut self) {
        let key = theme_key(self.themes.active());
        if self.radar.theme_key != key {
            self.radar.theme_key = key;
            self.radar.cur = None;
            self.radar.prev = None;
        }
    }

    /// Coastlines and borders for the view, in the look's text colour. Background.
    fn radar_base(&mut self, cx: &mut Context<Self>) {
        let key = theme_key(self.themes.active());
        if self.radar.base_busy || self.radar.base.as_ref().is_some_and(|(z, k, _)| *z == self.radar.z && *k == key) { return }
        let Some(view) = self.radar_view() else { return };
        self.radar.base_busy = true;
        let st = basemap::Style::themed(rgb3(self.themes.active().text()));
        let task = cx.background_executor().spawn(async move {
            let t0 = Instant::now();
            let im = to_image(basemap::render(view.z, view.ox, view.oy, CW, CH, &st));
            log::info!("radar: base map z{} in {} ms", view.z, t0.elapsed().as_millis());
            im
        });
        cx.spawn(async move |this, cx| {
            let im = task.await;
            let _ = this.update(cx, |v, cx| {
                v.radar.base_busy = false;
                if let Some(im) = im { v.radar.base = Some((view.z, key, im)) }
                cx.notify();
            });
        })
        .detach();
    }

    fn radar_keys_open(&mut self, cx: &mut Context<Self>) {
        let (a, b) = (self.state.radar_rainbow_key.clone(), self.state.radar_weatherapi_key.clone());
        self.radar.keys = Some([text_input::single(&a, text_input::cap::KEY), text_input::single(&b, text_input::cap::KEY)]);
        self.radar.keys_open = true;
        self.radar.playing = false;
        cx.notify();
    }

    fn radar_keys_close(&mut self, cx: &mut Context<Self>) {
        if matches!(self.focused, Some(FocusedField::RadarKey(_))) { self.blur_field() }
        self.radar.keys_open = false;
        cx.notify();
    }

    /// Save: keys go to state.toml, the engine is rebuilt with the new chain.
    pub(super) fn radar_keys_save(&mut self, cx: &mut Context<Self>) {
        if let Some([a, b]) = &self.radar.keys {
            self.state.radar_rainbow_key = a.text().trim().to_string();
            self.state.radar_weatherapi_key = b.text().trim().to_string();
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

    fn radar_keys_sheet(&self, t: &Theme, top: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = self.tog(703, 0, self.radar.keys_open);
        if a <= 0.0 || self.radar.keys.is_none() { return None }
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
        let inputs = [0u8, 1].map(|k| {
            let name = if k == 0 { "Rainbow Weather key" } else { "WeatherAPI.com key" };
            let on = self.focused == Some(FocusedField::RadarKey(k));
            let ax = tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if on { tang_core::a11y::flag::FOCUSED } else { 0 };
            div().id(("radar-key-box", k as usize)).relative().min_h(px(48.0)).px_3().flex().items_center().rounded(px(12.0)).bg(c(crate::popup::muted(t)))
                .children(self.a11y.mark(format!("radar-key-{k}"), tang_core::a11y::Role::EditText, name, ax))
                .child(div().flex_1().child(self.text_field_el(("radar-key", k as usize), FocusedField::RadarKey(k), &style, "Paste key", cx)))
                .into_any_element()
        });
        let [in0, in1] = inputs;
        let field = |input: AnyElement, label: &'static str, help: &'static str, st: String| {
            div().flex().flex_col().gap_1()
                .child(div().ty(Type::Label).font_weight(gpui::FontWeight::BOLD).child(label))
                .child(input)
                .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(format!("{help} · {st}")))
        };
        Some(
            div().id("radar-keys").absolute().inset_0().occlude().opacity(a)
                .bg(ca(Rgb(0), (crate::popup::SCRIM * 255.0 * a) as u8))
                .on_click(cx.listener(|v, _, _w, cx| v.radar_keys_close(cx)))
                .children(self.a11y.mark("cover/radar-keys", tang_core::a11y::Role::Pane, "Radar sources", tang_core::a11y::flag::DISMISSABLE))
                .child(
                    div().id("radar-keys-card").absolute().top(px(top + 12.0 - 24.0 * (1.0 - a))).left(px(12.0)).right(px(12.0))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .p_4().rounded(px(20.0)).bg(c(t.surface())).flex().flex_col().gap_3()
                        .child(div().flex().items_center().justify_between()
                            .child(div().ty(Type::H3).font_weight(gpui::FontWeight::BOLD).child("Radar sources"))
                            .child(self.icon_btn("radar-keys-close", "", "Close", Glyph::Close, t.text(), 44.0).on_click(cx.listener(|v, _, _w, cx| v.radar_keys_close(cx)))))
                        .child(div().ty(Type::P).text_color(c(t.text_dim())).child("Free: US radar and the HRRR forecast (US), RainViewer worldwide. Add a key for forecasts everywhere."))
                        .child(field(in0, "Rainbow Weather key", "Forecast to +4 h, worldwide · free tier", status("rainbow", &self.state.radar_rainbow_key)))
                        .child(field(in1, "WeatherAPI.com key", "Forecast to +1 h, US & Europe · Pro+ plan", status("weatherapi", &self.state.radar_weatherapi_key)))
                        .child(self.btn(tang_ui::button::button("radar-keys-save", "Save"), false).on_click(cx.listener(|v, _, _w, cx| v.radar_keys_save(cx)))),
                )
                .into_any_element(),
        )
    }

    fn radar_zoom(&mut self, d: i32, cx: &mut Context<Self>) {
        let z = (self.radar.z as i32 + d).clamp(ZOOM_MIN as i32, ZOOM_MAX as i32) as u8;
        if z == self.radar.z { return }
        self.radar.z = z;
        let id = self.radar_page_id();
        self.state.radar_zoom.insert(id, z);
        self.save_state(cx);
        self.radar.gen += 1;
        self.radar.busy = false;
        self.radar.cur = None;
        self.radar.prev = None;
        cx.notify();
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
            self.radar.pos = (self.radar.pos + dt * SLOTS_PER_S).min(last);
        }
        true
    }

    pub(super) fn radar_page(&mut self, top: f32, bottom: f32, window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.radar.hosted { self.radar_enter(cx) }
        let t = self.themes.active().clone();
        if self.radar.status == Status::Ready {
            if self.radar.loaded_at.is_some_and(|l| l.elapsed().as_secs() >= REFRESH_S) { self.radar_load(cx) }
            self.radar_theme_check();
            self.radar_base(cx);
            // Hold the loop still while the pager moves: a new 768×1024 frame upload
            // mid-swipe costs a vsync (frame-check: 2.7% janky with it).
            let moving = self.page_x.pos.abs() > 1e-3 || self.hpan.start.is_some();
            if moving {
                self.radar.last_tick = None;
                if self.radar.shown_at.is_some_and(|t| t.elapsed().as_secs_f32() < FADE_S) { window.request_animation_frame() }
            } else {
                if self.radar_tick() { window.request_animation_frame() }
                self.radar_request(cx);
            }
        }
        let fade = self.radar.shown_at.map_or(1.0, |s| (s.elapsed().as_secs_f32() / FADE_S).clamp(0.0, 1.0));
        let layer = |im: Arc<RenderImage>, a: f32| div().absolute().inset_0().child(img(im).size_full().object_fit(gpui::ObjectFit::Cover)).opacity(a);
        let map = div()
            .absolute()
            .inset_0()
            .bg(c(t.bg()))
            .overflow_hidden()
            .children(self.radar.base.as_ref().map(|(_, _, im)| layer(im.clone(), 1.0)))
            .children(self.radar.prev.clone().filter(|_| fade < 1.0).map(|im| layer(im, 1.0)))
            .children(self.radar.cur.as_ref().map(|(im, _)| layer(im.clone(), fade)))
            .children(self.radar.place.as_ref().map(|_| {
                // You are here: the canvas centre is the page centre under `Cover`.
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div().size(px(14.0)).rounded(px(7.0)).bg(c(t.accent())).border_2().border_color(c(t.bg())),
                )
            }));
        div()
            .id("radar-page")
            .size_full()
            .relative()
            .text_color(c(t.text()))
            .child(map)
            .child(self.radar_header(&t, top, cx))
            .child(self.radar_controls(&t, bottom, cx))
            .children(self.radar_message(&t))
            .children(self.radar_keys_sheet(&t, top, cx))
            .into_any_element()
    }

    fn radar_header(&self, t: &Theme, top: f32, cx: &mut Context<Self>) -> AnyElement {
        let (title, sub) = match (&self.radar.tl, &self.radar.place) {
            (Some(tl), Some(_)) if !tl.slots.is_empty() => {
                let i = (self.radar.pos.round() as usize).min(tl.slots.len() - 1);
                let anchor = tl.slots[tl.now_index.saturating_sub(1).min(tl.slots.len() - 1)].time;
                let fc = i >= tl.now_index;
                (when_label(tl.slots[i].time, anchor), if fc { "Forecast" } else { "Radar" })
            }
            _ => ("Radar".to_string(), ""),
        };
        let place = self.radar.place.as_ref().map(|p| p.2.clone()).unwrap_or_default();
        div()
            .absolute()
            .top(px(top + 8.0))
            .left(px(16.0))
            .right(px(16.0))
            .flex()
            .justify_between()
            .items_start()
            .child(
                div().px_3().py_2().rounded(px(14.0)).bg(ca(t.surface(), 0xe6)).flex().flex_col()
                    .child(div().ty(Type::H3).font_weight(gpui::FontWeight::BOLD).child(title))
                    .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(if sub.is_empty() { place.clone() } else { format!("{sub} · {place}") })),
            )
            .child(
                div().id("radar-more").size(px(44.0)).rounded(px(22.0)).bg(ca(t.surface(), 0xe6)).flex().items_center().justify_center()
                    .active(|d| d.bg(c(t.surface())))
                    .children(self.a11y.mark("radar-more", tang_core::a11y::Role::Button, "More options", tang_core::a11y::flag::CLICKABLE))
                    // Drawn dots: the UI font has no "⋮".
                    .child(div().flex().flex_col().gap(px(3.0)).children((0..3).map(|_| div().size(px(4.0)).rounded(px(2.0)).bg(c(t.text())))))
                    .on_click(cx.listener(|v, _, _w, cx| v.radar_keys_open(cx))),
            )
            .into_any_element()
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
        // Scrub: one tap target per slot; the fill shows the position, a tick marks now.
        let scrub = div().flex_1().h(px(44.0)).relative().flex().items_center().child(
            div().relative().w_full().h(px(6.0)).rounded(px(3.0)).bg(ca(fg, 0x33))
                .child(div().absolute().left_0().top_0().bottom_0().rounded(px(3.0)).bg(c(t.accent())).w(gpui::relative(if n > 1 { pos / (n - 1) as f32 } else { 0.0 })))
                .child({
                    // The "now" tick fades in with the timeline.
                    let a = self.tog(701, 0, n > 1 && now_i > 0);
                    let at = if n > 1 { now_i.saturating_sub(1) as f32 / (n - 1) as f32 } else { 0.0 };
                    div().absolute().top(px(-5.0)).h(px(16.0)).w(px(2.0)).bg(c(fg)).left(gpui::relative(at)).opacity(a)
                }),
        )
        .child(div().absolute().inset_0().flex().children((0..n).map(|i| {
            div().id(("radar-slot", i)).flex_1().h_full().on_click(cx.listener(move |v, _, _w, cx| {
                v.radar.pos = i as f32;
                v.radar.playing = false;
                cx.notify();
            }))
        })))
        .children(self.a11y.mark("radar-scrub", tang_core::a11y::Role::Button, "Timeline", tang_core::a11y::flag::CLICKABLE));
        let zoom_out = div().id("radar-zoom-out").size(px(44.0)).rounded(px(22.0)).flex().items_center().justify_center().active(|d| d.bg(ca(fg, 0x2e)))
            .children(self.a11y.mark("radar-zoom-out", tang_core::a11y::Role::Button, "Zoom out", tang_core::a11y::flag::CLICKABLE))
            .child(div().ty(Type::H3).child("−"))
            .on_click(cx.listener(|v, _, _w, cx| v.radar_zoom(-1, cx)));
        let zoom_in = self.icon_btn("radar-zoom-in", "", "Zoom in", Glyph::Plus, fg, 44.0).on_click(cx.listener(|v, _, _w, cx| v.radar_zoom(1, cx)));
        // Short credits (every provider asks for one); one line, above the controls.
        let credits = self.radar.engine.as_ref().map(|e| {
            let mut v: Vec<&str> = vec![basemap::ATTRIBUTION];
            for s in e.attribution().into_iter().map(short_credit) { if !v.contains(&s) { v.push(s) } }
            v.join(" · ")
        });
        div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(bottom + 4.0))
            .flex()
            .flex_col()
            .gap_1()
            .children(credits.map(|s| div().flex().child(div().max_w_full().px_2().rounded(px(8.0)).bg(ca(t.bg(), 0xb3)).overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::Details).text_color(c(t.text_dim())).child(s))))
            .child(div().px_2().py_1().rounded(px(22.0)).bg(ca(t.surface(), 0xe6)).flex().items_center().gap_1().child(play).child(scrub).child(zoom_out).child(zoom_in))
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
                div().px_5().py_4().rounded(px(18.0)).bg(ca(t.surface(), 0xf0)).flex().flex_col().gap_1()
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
        assert_eq!(when_label(1000, 1000), "Now");
        assert_eq!(when_label(1000 - 2400, 1000), "40 min ago");
        assert_eq!(when_label(1000 + 4800, 1000), "In 1 h 20 min");
        assert_eq!(when_label(1000 + 7200, 1000), "In 2 h");
    }

    #[test]
    fn view_centres_and_covers_canvas() {
        let v = View::centred(6, 41.6, -93.6);
        let tiles = v.tiles();
        assert!(tiles.len() >= COLS * ROWS);
        // Every canvas pixel is covered by some tile.
        let covered = |px: i64, py: i64| tiles.iter().any(|(_, _, dx, dy)| px >= *dx && px < dx + TILE as i64 && py >= *dy && py < dy + TILE as i64);
        assert!(covered(0, 0) && covered(CW as i64 - 1, CH as i64 - 1) && covered(CW as i64 / 2, CH as i64 / 2));
    }
}
