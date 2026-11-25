//! Phase 5 theme bundles in the app: which bundle is active (config default
//! or the current workspace's override), its colours (per background), and
//! the wallpaper Tang draws itself behind home (decoded once, cover-cropped
//! to the screen, cached). The system wallpaper is never touched here.

use std::sync::Arc;
use std::time::Instant;

use gpui::{canvas, div, img, prelude::*, px, AnyElement, Context, RenderImage};
use launcher_theme::bundle::{self, Backdrop, Bundle, Image};
use launcher_theme::{Gamut, Theme};

use super::LauncherView;

/// Cached decoded wallpaper: (bundle id, background index, physical w, h).
type BackdropKey = (String, usize, u32, u32);

#[derive(Default)]
pub(super) struct Bundles {
    pub list: Vec<Bundle>,
    backdrop: Option<(BackdropKey, Arc<RenderImage>)>,
    /// Workspace switch with a theme change: (old theme, new theme, old
    /// wallpaper image if any). Chrome cross-fades, wallpapers slide.
    pub slide_from: Option<(Theme, Theme, Option<Arc<RenderImage>>)>,
    /// Last theme generated from the system wallpaper: switching back to a
    /// Wallpaper (auto) workspace reuses it (no JNI + palette work on the
    /// slide's first frame); ThemeChanged / resume still refresh it.
    pub wallpaper_theme: Option<Theme>,
    /// Key that failed to load; don't retry every frame.
    failed: Option<BackdropKey>,
    /// Generated ridges rasterised once per (theme, physical size): painting
    /// them as paths every frame cost the slide into such a workspace 4–6
    /// dropped frames at 120 Hz. Small map so every workspace stays warm.
    ridges: Vec<((String, u32, u32), Arc<RenderImage>)>,
}

impl Bundles {
    pub fn load(themes_dir: &std::path::Path) -> Self {
        let (list, errs) = bundle::list(Some(themes_dir));
        for e in errs {
            log::error!("theme bundle skipped: {e}");
        }
        log::info!("theme bundles: {}", list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>().join(", "));
        Bundles { list, backdrop: None, failed: None, slide_from: None, wallpaper_theme: None, ridges: Vec::new() }
    }
}

/// RGBA8 pixels → gpui image (BGRA), P3-encoded if the surface is.
fn finish(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    if launcher_theme::output_gamut() == Gamut::DisplayP3 {
        launcher_theme::srgb8_to_p3_in_place(&mut rgba, true);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(rgba)]))
}

/// SVG rasterised straight at `w`×`h` with cover (xMidYMid slice) scaling.
fn svg_cover(data: &[u8], w: u32, h: u32) -> Result<image::RgbaImage, String> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let size = tree.size();
    let k = (w as f32 / size.width()).max(h as f32 / size.height());
    let (dx, dy) = ((w as f32 - size.width() * k) / 2.0, (h as f32 - size.height() * k) / 2.0);
    let mut pm = tiny_skia::Pixmap::new(w, h).ok_or("pixmap")?;
    resvg::render(&tree, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pm.as_mut());
    let mut out = image::RgbaImage::new(w, h);
    for (o, p) in out.pixels_mut().zip(pm.pixels()) {
        let c = p.demultiply();
        o.0 = [c.red(), c.green(), c.blue(), c.alpha()];
    }
    Ok(out)
}

/// Raster (PNG / WebP / JPEG / AVIF) decoded by Android's ImageDecoder, then
/// cover-scaled and centre-cropped.
fn raster_cover(data: &[u8], w: u32, h: u32) -> Result<image::RgbaImage, String> {
    let (sw, sh, argb) = launcher_android_bridge::theme::decode_argb(data)?;
    let mut img = image::RgbaImage::new(sw, sh);
    for (o, &v) in img.pixels_mut().zip(argb.iter()) {
        let v = v as u32;
        o.0 = [(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8];
    }
    Ok(cover(image::DynamicImage::ImageRgba8(img), w, h))
}

/// Cover-crop `src` to `w`×`h` (centre), BGRA for gpui, P3-encoded if needed.
fn cover(src: image::DynamicImage, w: u32, h: u32) -> image::RgbaImage {
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let k = (w as f32 / sw).max(h as f32 / sh);
    let (cw, ch) = ((w as f32 / k).round() as u32, (h as f32 / k).round() as u32);
    let (cx, cy) = (((sw as u32).saturating_sub(cw)) / 2, ((sh as u32).saturating_sub(ch)) / 2);
    let cropped = src.crop_imm(cx, cy, cw.min(sw as u32), ch.min(sh as u32));
    image::imageops::resize(&cropped.to_rgba8(), w, h, image::imageops::FilterType::Triangle)
}

/// Background image at `w`×`h`, cover-scaled, RGBA8.
fn rasterise(image: &Image, w: u32, h: u32) -> Result<image::RgbaImage, String> {
    let bytes = read(image)?;
    if is_svg(image) { svg_cover(&bytes, w, h) } else { raster_cover(&bytes, w, h) }
}

fn is_svg(image: &Image) -> bool {
    let name = match image {
        Image::File(p) => p.to_string_lossy().into_owned(),
        Image::Asset(a) => a.clone(),
    };
    name.to_lowercase().ends_with(".svg")
}

fn read(image: &Image) -> Result<Vec<u8>, String> {
    match image {
        Image::File(p) => std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())),
        Image::Asset(a) => launcher_android_bridge::theme::asset_bytes(a),
    }
}

impl LauncherView {
    /// Workspace shown now (its theme override applies).
    pub(super) fn current_ws(&self) -> usize {
        if self.ws < self.layout.workspaces.len() { self.ws } else { self.layout.default_workspace() }
    }

    /// Bar chip / `>ws` / HOME: show workspace `i` (its theme applies).
    pub(super) fn switch_workspace(&mut self, i: usize) {
        if i >= self.layout.workspaces.len() || i == self.current_ws() {
            return;
        }
        let before = self.bundle_id();
        let dir = self.layout.slide_dir(self.current_ws(), i);
        self.ws_slide = Some((dir, Instant::now()));
        self.ws = i;
        self.layout.current_page = None;
        // The switch wins over a page settle (motion-polish item 1).
        self.page_snap();
        if self.bundle_id() != before {
            let old = self.themes.active().clone();
            let old_img = self.bundles.backdrop.as_ref().map(|(_, r)| r.clone()).filter(|_| !self.bundle_is_wallpaper_id(&before));
            self.apply_bundle();
            self.bundles.slide_from = Some((old, self.themes.active().clone(), old_img));
        }
        self.buzz(launcher_android_bridge::actions::Haptic::ClockTick);
        log::info!("workspace → {}", self.layout.workspaces[i].name);
    }

    /// Id of the bundle in effect: the current workspace's, else config's.
    pub(super) fn bundle_id(&self) -> String {
        self.layout.workspace_theme(self.current_ws(), &self.config.theme).to_string()
    }

    pub(super) fn active_bundle(&self) -> &Bundle {
        bundle::resolve(&self.bundles.list, &self.bundle_id(), &self.config.theme)
    }

    /// Icon style in effect for the active bundle: the user's override
    /// (state.bundle_icons), else the bundle's own.
    pub(super) fn bundle_icon_style(&self) -> launcher_theme::bundle::IconStyle {
        let b = self.active_bundle();
        self.state.bundle_icons.get(&b.id).and_then(|s| launcher_theme::bundle::IconStyle::parse(s)).unwrap_or_else(|| b.icons.clone())
    }

    /// Icon style string for the active bundle (Phase 6 rendering).
    pub(super) fn icon_style_str(&self) -> String {
        self.bundle_icon_style().as_config()
    }

    /// One-time: Phase 6 kept the choice in layout.icon_style before bundles
    /// existed; move it into the default bundle's override.
    pub(super) fn migrate_icon_style(&mut self) {
        if self.layout.icon_style.is_empty() {
            return;
        }
        let id = bundle::resolve(&self.bundles.list, &self.config.theme, &self.config.theme).id.clone();
        let style = std::mem::take(&mut self.layout.icon_style);
        log::info!("icon style {style:?} moved to bundle {id}");
        self.state.bundle_icons.entry(id).or_insert(style);
        self.state_dirty = true;
        self.layout_dirty = true;
    }

    /// Icons picker: set the active bundle's icon style.
    pub(super) fn set_bundle_icon_style(&mut self, style: &str) {
        let id = self.active_bundle().id.clone();
        self.state.bundle_icons.insert(id, style.to_string());
        self.state_dirty = true;
    }

    fn bundle_bg(&self, id: &str) -> usize {
        self.state.bundle_bg.get(id).copied().unwrap_or(0) as usize
    }

    fn bundle_is_wallpaper_id(&self, id: &str) -> bool {
        bundle::uses_palette_mode(bundle::resolve(&self.bundles.list, id, &self.config.theme))
    }

    /// Slide progress: (direction, eased 0→1), or None when not sliding.
    pub(super) fn slide_progress(&self) -> Option<(i32, f32)> {
        let (dir, at) = self.ws_slide?;
        // Reduce motion / scale 0 shortens to 120 ms (RM_IN_MS), never cuts.
        let s = if self.anim_scale > 0.0 { self.anim_scale } else { tang_motion::tokens::RM_IN_MS as f32 / 250.0 };
        let k = (at.elapsed().as_secs_f32() / (0.25 * s)).min(1.0);
        // motion: static (a value, not a mount)
        (k < 1.0).then(|| (dir, 1.0 - (1.0 - k).powi(3)))
    }

    /// Each frame of a themed switch: chrome colours blend old → new; at the
    /// end the new theme is set exactly.
    pub(super) fn step_slide_theme(&mut self) {
        let Some((old, new, _)) = &self.bundles.slide_from else { return };
        match self.slide_progress() {
            Some((_, e)) => {
                let mut t = new.clone();
                t.palette = old.palette.mix(&new.palette, e as f64);
                self.themes.set_generated(t);
            }
            None => {
                let new = new.clone();
                self.themes.set_generated(new);
                self.bundles.slide_from = None;
            }
        }
    }

    /// C25 (P10): any recolour outside a workspace slide (wallpaper change,
    /// theme picked, auto palette) lerps the cached palette once per frame
    /// over FADE x0.6 from what was on screen; every lookup reads the cache.
    pub(super) fn step_palette_lerp(&mut self) {
        let active = self.themes.active().palette.clone();
        if self.bundles.slide_from.is_some() {
            // The workspace slide lerps its own palette by fraction.
            self.pal_lerp = None;
            self.pal_shown = Some(active);
            return;
        }
        let Some(shown) = self.pal_shown.clone() else {
            self.pal_shown = Some(active);
            return;
        };
        // A new palette was set: start (or retarget) from what was shown. The
        // same target set again (a per-frame re-apply) keeps the lerp going.
        if active != shown && self.pal_lerp.as_ref().map_or(true, |(_, to, _)| *to != active) {
            self.pal_lerp = Some((shown.clone(), active.clone(), Instant::now()));
        }
        let Some((from, to, at)) = self.pal_lerp.clone() else { return };
        let k = self.motion_k_raw();
        let (e, moving) = if tang_ui::pill::reduce_motion() {
            let x = at.elapsed().as_secs_f32() / k / (tang_motion::tokens::RM_IN_MS as f32 / 1000.0);
            (x.min(1.0), x < 1.0)
        } else {
            tang_motion::sampled::since(tang_motion::tokens::FADE.faster(0.6), at.elapsed().as_secs_f32(), k)
        };
        let p = if moving { from.mix(&to, e.clamp(0.0, 1.0) as f64) } else { to };
        if !moving {
            self.pal_lerp = None;
        } else {
            self.icons_moving.set(true);
        }
        self.themes.show_palette(p.clone());
        self.pal_shown = Some(p);
    }

    /// Wallpaper (auto) is in effect: colours come from the system wallpaper.
    pub(super) fn bundle_is_wallpaper(&self) -> bool {
        bundle::uses_palette_mode(self.active_bundle())
    }

    /// Make the active bundle's colours current (one frame: the next render
    /// reads them). Wallpaper (auto) regenerates from the system palette.
    pub(super) fn apply_bundle(&mut self) {
        if self.bundle_is_wallpaper() {
            match self.bundles.wallpaper_theme.clone() {
                Some(t) => {
                    self.themes.set_generated(t);
                }
                None => {
                    self.wallpaper_key = None;
                    self.refresh_wallpaper();
                }
            }
            return;
        }
        let b = self.active_bundle();
        let i = self.bundle_bg(&b.id);
        let theme: Option<Theme> = b.theme_at(i).cloned().map(|mut t| {
            t.name = b.id.clone();
            t
        });
        match theme {
            Some(t) => {
                log::info!("theme bundle {} (background {i})", t.name);
                self.themes.set_generated(t);
            }
            None => log::error!("theme bundle {}: no colours", b.id),
        }
    }

    /// `>theme ‹id›` / picker: make `id` the default bundle (config.toml).
    pub(super) fn set_default_bundle(&mut self, id: &str) {
        if self.config.theme == id || self.theme_stage.as_ref().is_some_and(|s| s.bundle == id) {
            return;
        }
        if self.stage_bundle(id) {
            return;
        }
        self.commit_default_bundle(id);
    }

    fn commit_default_bundle(&mut self, id: &str) {
        self.config.theme = id.to_string();
        if let Err(e) = self.config.save(&self.paths.config) {
            log::error!("config.toml: {e}");
        }
        self.config_mtime = crate::persist::mtime(&self.paths.config);
        self.apply_bundle();
        self.rebuild(false);
    }

    /// One-frame theme switch: when `id` changes the icon look, render its
    /// icons first (old set stays up), then switch everything in one frame
    /// (`commit_theme_stage`). False = nothing to wait for; apply now.
    fn stage_bundle(&mut self, id: &str) -> bool {
        if self.icon_px == 0 || self.icons.is_empty() || self.current_ws_has_own_theme() {
            return false;
        }
        let b = bundle::resolve(&self.bundles.list, id, id);
        if bundle::uses_palette_mode(b) {
            return false;
        }
        let style = self.state.bundle_icons.get(&b.id).and_then(|s| launcher_theme::bundle::IconStyle::parse(s)).unwrap_or_else(|| b.icons.clone()).as_config();
        let Some(t) = b.theme_at(self.bundle_bg(&b.id)) else { return false };
        let (acc, sur, bg) = if style != "original" { (0xff00_0000 | t.accent().0, 0xff00_0000 | t.surface().0, 0xff00_0000 | t.bg().0) } else { (0, 0, 0) };
        let want = (style.clone(), acc, sur, bg);
        if self.icon_style_applied.as_ref() == Some(&want) {
            return false;
        }
        let pack_changed = self.icon_style_applied.as_ref().map(|a| &a.0) != Some(&style);
        launcher_android_bridge::actions::set_icon_style(&want.0, want.1, want.2, want.3);
        if pack_changed {
            self.pack_covers = match launcher_core::icon_pack::pack_id(&style) {
                Some(p) => launcher_core::icon_pack::components(&launcher_android_bridge::actions::icon_pack_components(p)),
                None => Default::default(),
            };
        }
        self.icon_style_applied = Some(want);
        // Re-render exactly the icons on screen now; the rest load lazily.
        let ids: Vec<_> = self.icons.keys().cloned().collect();
        let keys: Vec<_> = ids.iter().filter_map(|id| self.by_id.get(id).map(|&i| launcher_android_bridge::icons::IconKey::new(&self.raw[i], self.icon_px))).collect();
        self.theme_stage = Some(super::ThemeStage { bundle: b.id.clone(), at: Instant::now(), wait: ids.into_iter().collect(), icons: Default::default() });
        self.worker.request(keys, true);
        log::info!("theme {} staged: waiting for icons", b.id);
        true
    }

    /// Commit a staged switch once its icons are in (or after 1 s, keeping
    /// old icons for any still missing). `poll`: called from render; returns
    /// whether a stage is still pending (keep frames coming).
    pub(super) fn commit_theme_stage(&mut self, poll: bool) -> bool {
        let Some(st) = self.theme_stage.as_ref() else { return false };
        let late = st.at.elapsed() > std::time::Duration::from_millis(1000);
        if !st.wait.is_empty() && !late {
            return poll;
        }
        let st = self.theme_stage.take().unwrap();
        log::info!("theme {} committed after {:?} ({} icons, {} late)", st.bundle, st.at.elapsed(), st.icons.len(), st.wait.len());
        let mut icons = st.icons;
        if !st.wait.is_empty() {
            for (id, v) in self.icons.drain() {
                icons.entry(id).or_insert(v);
            }
        }
        self.icons = icons;
        self.commit_default_bundle(&st.bundle);
        self.last_icon_query = None;
        self.drawer_icons_requested = false;
        false
    }

    /// The shown workspace overrides the default theme (switching the
    /// default changes nothing on screen).
    fn current_ws_has_own_theme(&self) -> bool {
        let ws = self.current_ws();
        self.layout.workspaces.get(ws).is_some_and(|w| !w.theme.is_empty() && w.theme != "default")
    }

    /// `>theme next` / long-press a picker card: next background of the
    /// active bundle (only bundles with more than one).
    pub(super) fn theme_next(&mut self) -> bool {
        let b = self.active_bundle();
        if !b.can_cycle() {
            return false;
        }
        let (id, next) = (b.id.clone(), b.next_background(self.bundle_bg(&b.id)));
        self.state.bundle_bg.insert(id, next as u32);
        self.state_dirty = true;
        self.apply_bundle();
        true
    }

    /// Finish an "Import…" copied by ThemeImport.java: validate, WCAG-fix,
    /// move into the themes dir, reload the list, select it.
    pub(super) fn finish_theme_imports(&mut self) {
        let dir = self.paths.cache.join("theme-import");
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if !p.join(".ready").is_file() {
                continue;
            }
            match bundle::import(&p, &self.paths.themes) {
                Ok(b) => {
                    log::info!("theme imported: {} ({})", b.id, b.subtitle());
                    let id = b.id.clone();
                    self.bundles = Bundles::load(&self.paths.themes);
                    self.set_default_bundle(&id);
                }
                Err(e) => log::error!("theme import {}: {e}", p.display()),
            }
            let _ = std::fs::remove_dir_all(&p);
        }
    }

    /// "Also set as system wallpaper" (on demand, never on workspace
    /// switches): the default bundle's current background, home and/or lock.
    pub(super) fn set_system_wallpaper(&mut self, which: i32, w: u32, h: u32) -> bool {
        let b = bundle::resolve(&self.bundles.list, &self.config.theme, &self.config.theme).clone();
        let Some(bg) = b.background(self.bundle_bg(&b.id)) else {
            log::info!("system wallpaper: {} has no image background", b.id);
            return false;
        };
        let img = match rasterise(&bg.image, w, h) {
            Ok(i) => i,
            Err(e) => {
                log::error!("system wallpaper: {e}");
                return false;
            }
        };
        let argb: Vec<i32> = img.pixels().map(|p| (u32::from(p.0[3]) << 24 | u32::from(p.0[0]) << 16 | u32::from(p.0[1]) << 8 | u32::from(p.0[2])) as i32).collect();
        let ok = launcher_android_bridge::theme::set_system_wallpaper(&argb, w, h, which).unwrap_or_else(|e| {
            log::error!("system wallpaper: {e}");
            false
        });
        log::info!("system wallpaper from {} → {ok}", b.id);
        ok
    }

    /// The bundle's wallpaper behind everything (Wallpaper (auto) = none: the
    /// window is transparent over the system wallpaper).
    /// C30 (P6 crossfade): the backdrop as drawn, with the previous one kept
    /// under the new one until it is opaque; a backdrop going away (system
    /// wallpaper, a failed load) fades out over what is behind it.
    pub(super) fn backdrop_view(&mut self, vw: f32, vh: f32, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (now_img, el) = self.backdrop_image(vw, vh, scale, cx);
        let same = match (&now_img, &self.bd_last) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            let old = self.bd_last.take();
            self.bd_fade = old.map(|o| (o, Instant::now())).or(self.bd_fade.take().filter(|_| now_img.is_none()));
            if now_img.is_some() && self.bd_fade.is_none() {
                // First image over the system wallpaper: fade it in from nothing.
                self.bd_fade_in = Some(Instant::now());
            }
            self.bd_last = now_img.clone();
        }
        let k = self.motion_k_raw();
        let e = |at: Instant| tang_motion::sampled::since(tang_motion::tokens::FADE.faster(0.6), at.elapsed().as_secs_f32(), k);
        let fade_in = self.bd_fade_in.map(e);
        if fade_in.is_some_and(|(_, mv)| !mv) {
            self.bd_fade_in = None;
        }
        let Some((old, at)) = self.bd_fade.clone() else {
            return match (el, fade_in) {
                (Some(el), Some((a, true))) => {
                    self.icons_moving.set(true);
                    Some(div().absolute().inset_0().opacity(a.clamp(0.0, 1.0)).child(el).into_any_element())
                }
                (el, _) => el,
            };
        };
        let (a, moving) = e(at);
        if !moving {
            self.bd_fade = None;
            return el;
        }
        self.icons_moving.set(true);
        let under = self.sliding_backdrop(img(old).size_full().into_any_element(), vw);
        let a = a.clamp(0.0, 1.0);
        Some(
            div().absolute().inset_0()
                .child(div().absolute().inset_0().opacity(if el.is_some() { 1.0 } else { 1.0 - a }).child(under))
                .children(el.map(|el| div().absolute().inset_0().opacity(a).child(el)))
                .into_any_element(),
        )
    }

    /// The current backdrop element and the image it draws (None: system wallpaper or a vector view).
    fn backdrop_image(&mut self, vw: f32, vh: f32, scale: f32, _cx: &mut Context<Self>) -> (Option<Arc<RenderImage>>, Option<AnyElement>) {
        let out = self.backdrop_view_inner(vw, vh, scale);
        out
    }

    fn backdrop_view_inner(&mut self, vw: f32, vh: f32, scale: f32) -> (Option<Arc<RenderImage>>, Option<AnyElement>) {
        // Borrow, don't clone the bundle (it runs every frame of a slide).
        let (kind, id) = {
            let b = self.active_bundle();
            (match &b.backdrop { Backdrop::System => 0, Backdrop::Generated => 1, Backdrop::Images(_) => 2 }, b.id.clone())
        };
        match kind {
            0 => (None, None),
            1 => {
                // Ridges use the destination colours (not the blended chrome).
                let t = self.bundles.slide_from.as_ref().map(|(_, n, _)| n.clone()).unwrap_or_else(|| self.themes.active().clone());
                let (w, h) = ((vw * scale).round() as u32, (vh * scale).round() as u32);
                let im = self.ridges_image(&t, w, h);
                let el = match im.clone() {
                    Some(r) => img(r).size_full().into_any_element(),
                    None => ridges_view(t).size_full().into_any_element(),
                };
                (im, Some(self.sliding_backdrop(el, vw)))
            }
            _ => {
                let i = self.bundle_bg(&id);
                let (w, h) = ((vw * scale).round() as u32, (vh * scale).round() as u32);
                let key = (id.clone(), i, w, h);
                if self.bundles.backdrop.as_ref().map(|(k, _)| k) != Some(&key) && self.bundles.failed.as_ref() != Some(&key) {
                    let t0 = Instant::now();
                    let Some(bg) = self.active_bundle().background(i) else { return (None, None) };
                    let image = bg.image.clone();
                    let img = rasterise(&image, w, h).map(finish);
                    match img.map_err(|e| log::error!("backdrop {id} #{i}: {e}")).ok() {
                        Some(r) => {
                            log::info!("backdrop {id} #{i} decoded at {w}x{h} in {:?}", t0.elapsed());
                            self.bundles.backdrop = Some((key, r));
                        }
                        None => {
                            log::error!("backdrop {id} #{i}: could not load");
                            self.bundles.failed = Some(key);
                            return (None, Some(ridges_view(self.themes.active().clone()).absolute().inset_0().into_any_element()));
                        }
                    }
                }
                let Some((_, r)) = self.bundles.backdrop.as_ref() else { return (None, None) };
                let r = r.clone();
                (Some(r.clone()), Some(self.sliding_backdrop(img(r).size_full().into_any_element(), vw)))
            }
        }
    }
}

impl LauncherView {
    /// Cached raster of `t`'s ridges at `w`×`h` physical px.
    fn ridges_image(&mut self, t: &Theme, w: u32, h: u32) -> Option<Arc<RenderImage>> {
        let key = (t.name.clone(), w, h);
        if let Some((_, r)) = self.bundles.ridges.iter().find(|(k, _)| *k == key) {
            return Some(r.clone());
        }
        let t0 = Instant::now();
        let r = finish(ridges_raster(t, w, h)?);
        log::info!("ridges {} rasterised at {w}x{h} in {:?}", t.name, t0.elapsed());
        if self.bundles.ridges.len() >= 6 {
            self.bundles.ridges.remove(0);
        }
        self.bundles.ridges.push((key, r.clone()));
        Some(r)
    }

    /// Idle: rasterise every workspace's generated ridges ahead of a switch
    /// (one per call), so the slide's first frame only draws an image.
    pub(super) fn warm_ridges(&mut self, vw: f32, vh: f32, scale: f32) {
        if self.ws_slide.is_some() {
            return;
        }
        let (w, h) = ((vw * scale).round() as u32, (vh * scale).round() as u32);
        for ws in 0..self.layout.workspaces.len() {
            let id = self.layout.workspace_theme(ws, &self.config.theme).to_string();
            let b = bundle::resolve(&self.bundles.list, &id, &self.config.theme);
            if !matches!(b.backdrop, Backdrop::Generated) {
                continue;
            }
            let Some(mut t) = b.theme_at(self.bundle_bg(&b.id)).cloned() else { continue };
            t.name = b.id.clone();
            if !self.bundles.ridges.iter().any(|(k, _)| k.0 == t.name && k.1 == w && k.2 == h) {
                self.ridges_image(&t, w, h);
                return;
            }
        }
    }

    /// Each page's wallpaper moves with its page: the new one enters from the
    /// chip's side, the old (if it was an image) leaves the other way.
    fn sliding_backdrop(&self, el: AnyElement, vw: f32) -> AnyElement {
        let Some((dir, e)) = self.slide_progress().filter(|_| self.bundles.slide_from.is_some()) else {
            return div().absolute().inset_0().child(el).into_any_element();
        };
        let off = dir as f32 * vw * (1.0 - e);
        let old = self.bundles.slide_from.as_ref().and_then(|(o, _, im)| match im {
            Some(r) => Some(img(r.clone()).size_full().into_any_element()),
            None => Some(div().size_full().bg(tang_ui::c(o.bg())).into_any_element()),
        });
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .children(old.map(|o| div().absolute().top_0().bottom_0().w(px(vw)).left(px(off - dir as f32 * vw)).child(o)))
            .child(div().absolute().top_0().bottom_0().w(px(vw)).left(px(off)).child(el))
            .into_any_element()
    }
}

/// The ridges rasterised with tiny-skia at physical size (same geometry as
/// [`ridges_view`], scaled from dp).
fn ridges_raster(t: &Theme, w: u32, h: u32) -> Option<image::RgbaImage> {
    use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
    let r = launcher_theme::ridges::ridges(t, w as f32, h as f32);
    let mut pm = Pixmap::new(w, h)?;
    let paint = |c: launcher_theme::Rgb, a: f32| {
        let mut p = Paint::default();
        p.set_color_rgba8(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8);
        p.anti_alias = true;
        p
    };
    pm.fill(resvg::tiny_skia::Color::from_rgba8(r.bg.r(), r.bg.g(), r.bg.b(), 255));
    for l in &r.layers {
        let mut pb = PathBuilder::new();
        for (k, &(x, y)) in l.points.iter().enumerate() {
            if k == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            pm.fill_path(&path, &paint(l.color, l.opacity), FillRule::Winding, Transform::identity(), None);
        }
    }
    let ((cx, cy), rad, col, op) = r.sun;
    if let Some(c) = PathBuilder::from_circle(cx, cy, rad) {
        pm.fill_path(&c, &paint(col, op), FillRule::Winding, Transform::identity(), None);
    }
    let mut out = image::RgbaImage::new(w, h);
    for (o, p) in out.pixels_mut().zip(pm.pixels()) {
        let c = p.demultiply();
        o.0 = [c.red(), c.green(), c.blue(), c.alpha()];
    }
    Some(out)
}

/// Generated ridges wallpaper (`launcher_theme::ridges`) painted as paths.
fn ridges_view(t: Theme) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (w, h): (f32, f32) = (b.size.width.into(), b.size.height.into());
            let r = launcher_theme::ridges::ridges(&t, w, h);
            let o = b.origin;
            window.paint_quad(gpui::fill(b, tang_ui::c(r.bg)));
            for l in &r.layers {
                let mut pb = gpui::PathBuilder::fill();
                for (k, &(x, y)) in l.points.iter().enumerate() {
                    let p = gpui::point(o.x + px(x), o.y + px(y));
                    if k == 0 { pb.move_to(p) } else { pb.line_to(p) }
                }
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, tang_ui::ca(l.color, (l.opacity * 255.0) as u8));
                }
            }
            let ((cx, cy), rad, col, op) = r.sun;
            let mut sun = gpui::PathBuilder::fill();
            let c0 = gpui::point(o.x + px(cx), o.y + px(cy - rad));
            let c1 = gpui::point(o.x + px(cx), o.y + px(cy + rad));
            sun.move_to(c0);
            sun.arc_to(gpui::point(px(rad), px(rad)), px(0.), false, true, c1);
            sun.arc_to(gpui::point(px(rad), px(rad)), px(0.), false, true, c0);
            sun.close();
            if let Ok(path) = sun.build() {
                window.paint_path(path, tang_ui::ca(col, (op * 255.0) as u8));
            }
        },
    )
}
