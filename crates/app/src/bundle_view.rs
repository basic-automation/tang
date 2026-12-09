//! Phase 5 theme bundles in the app: which bundle is active (config default
//! or the current workspace's override), its colours (per background), and
//! the system wallpaper kept in step with it. Tang draws no backdrop of its
//! own: the window is always transparent over the system wallpaper, which is
//! set (off the UI thread, deduped) when the bundle in effect changes it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::Context;
use tang_core::look::{self, Look};
use tang_theme::bundle::{self, Backdrop, Bundle, Image};
use tang_theme::Theme;

use super::LauncherView;

#[derive(Default)]
pub(super) struct Bundles {
    pub list: Vec<Bundle>,
    /// Workspace switch with a theme change: (old theme, new theme). Chrome
    /// cross-fades; the system wallpaper follows once the slide settles.
    pub slide_from: Option<(Theme, Theme)>,
    /// Last theme generated from the system wallpaper: switching back to a
    /// Wallpaper (auto) workspace reuses it (no JNI + palette work on the
    /// slide's first frame); ThemeChanged / resume still refresh it.
    pub wallpaper_theme: Option<Theme>,
    /// System wallpaper dedupe / latest-wins.
    pub wall: WallSync,
    /// Tuning `wallpaper_theme` was generated with (`{:?}` of the tuple).
    pub wallpaper_tuning: Option<String>,
}

impl Bundles {
    pub fn load(themes_dir: &std::path::Path, cache: &std::path::Path) -> Self {
        let (list, errs) = bundle::list(Some(themes_dir));
        for e in errs {
            log::error!("theme bundle skipped: {e}");
        }
        log::info!("theme bundles: {}", list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>().join(", "));
        Bundles { list, slide_from: None, wallpaper_theme: None, wall: WallSync::load(cache), wallpaper_tuning: None }
    }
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
    let (sw, sh, argb) = tang_android_bridge::theme::decode_argb(data)?;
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

/// Background image scaled to `h` tall, its full width kept (at least `w`,
/// cover-cropped only if it is narrower than the screen's aspect): what the
/// home screen pans across.
fn rasterise_full(image: &Image, w: u32, h: u32) -> Result<image::RgbaImage, String> {
    let bytes = read(image)?;
    if is_svg(image) {
        return svg_cover(&bytes, w, h);
    }
    let (sw, sh, argb) = tang_android_bridge::theme::decode_argb(&bytes)?;
    let mut img = image::RgbaImage::new(sw, sh);
    for (o, &v) in img.pixels_mut().zip(argb.iter()) {
        let v = v as u32;
        o.0 = [(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8];
    }
    Ok(cover(image::DynamicImage::ImageRgba8(img), full_width(sw, sh, w, h), h))
}

/// Width of an `iw`×`ih` image scaled to `h` tall, never under `w`.
pub(super) fn full_width(iw: u32, ih: u32, w: u32, h: u32) -> u32 {
    if ih == 0 {
        return w;
    }
    ((u64::from(iw) * u64::from(h) / u64::from(ih)) as u32).max(w)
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
        Image::Asset(a) => tang_android_bridge::theme::asset_bytes(a),
    }
}

/// Hand freed heap back to the OS after the full-width wallpaper raster:
/// otherwise the allocator keeps those pages and they count against Tang's
/// PSS (Phase 8 idle / Feed memory). bionic `mallopt(M_PURGE_ALL)`, falling
/// back to `M_PURGE` before Android 12; a no-op off Android.
fn purge_heap() {
    #[cfg(target_os = "android")]
    {
        extern "C" {
            fn mallopt(param: libc::c_int, value: libc::c_int) -> libc::c_int;
        }
        const M_PURGE_ALL: libc::c_int = -104;
        const M_PURGE: libc::c_int = -101;
        // SAFETY: mallopt only adjusts allocator state; unknown options return 0.
        unsafe {
            if mallopt(M_PURGE_ALL, 0) == 0 {
                mallopt(M_PURGE, 0);
            }
        }
    }
}

/// Theme picker thumbnail size (dp × 2 for density headroom).
pub(super) const THUMB: (u32, u32) = (88, 144);

impl LauncherView {
    /// The picker card thumbnail for background `bg` of `b`: the decoded,
    /// cover-cropped image once ready; starts the decode on first ask.
    pub(super) fn pick_thumb(&self, b: &Bundle, bg: usize, cx: &mut Context<Self>) -> Option<Arc<gpui::RenderImage>> {
        let key = (b.id.clone(), bg);
        if let Some(t) = self.pick_thumbs.borrow().get(&key) {
            return t.clone();
        }
        // Image backgrounds decode; a theme without any (an imported folder)
        // draws its generated ridges, as its wallpaper does.
        let src = match b.background(bg) {
            Some(x) => Ok(x.image.clone()),
            None => Err(b.theme_at(bg)?.clone()),
        };
        self.pick_thumbs.borrow_mut().insert(key.clone(), None);
        let task = cx.background_executor().spawn(async move {
            let mut img = match src {
                Ok(image) => rasterise(&image, THUMB.0, THUMB.1).map_err(|e| log::error!("thumb: {e}")).ok()?,
                Err(t) => ridges_raster(&t, THUMB.0, THUMB.1)?,
            };
            for p in img.pixels_mut() {
                p.0.swap(0, 2); // RGBA → BGRA for gpui
            }
            Some(Arc::new(gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(img)])))
        });
        let thumbs = self.pick_thumbs.clone();
        cx.spawn(async move |this, cx| {
            let im = task.await;
            thumbs.borrow_mut().insert(key, im);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        None
    }

    /// A small cover-cropped picture of look `l`'s wallpaper (the workspace
    /// card mockups), decoded once in the background; None until ready or
    /// when the look has no image Tang can read (generated ridges, an
    /// unsaved system wallpaper) — callers fall back to the theme bg.
    pub(super) fn look_thumb(&self, l: &Look, cx: &mut Context<Self>) -> Option<Arc<gpui::RenderImage>> {
        let image = match &l.wallpaper {
            look::WallpaperSrc::Bundle { id, bg } => self.bundles.list.iter().find(|b| &b.id == id)?.background(*bg as usize)?.image.clone(),
            look::WallpaperSrc::File { path } => Image::File(self.looks_dir().join(path)),
            look::WallpaperSrc::System => match (&self.state.user_wallpaper, &self.state.system_shows) {
                (Some(u), _) => Image::File(self.looks_dir().join(&u.path)),
                // Unreadable: the phone shows what Tang last set there.
                (None, Some(shown)) => return self.look_thumb(&Look { wallpaper: shown.clone(), ..Default::default() }, cx),
                (None, None) => return None,
            },
        };
        let key = (format!("look:{image:?}"), usize::MAX);
        if let Some(t) = self.pick_thumbs.borrow().get(&key) {
            return t.clone();
        }
        self.pick_thumbs.borrow_mut().insert(key.clone(), None);
        let task = cx.background_executor().spawn(async move {
            let mut img = rasterise(&image, THUMB.0 * 2, THUMB.1 * 2).map_err(|e| log::error!("look thumb: {e}")).ok()?;
            for p in img.pixels_mut() {
                p.0.swap(0, 2);
            }
            Some(Arc::new(gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(img)])))
        });
        let thumbs = self.pick_thumbs.clone();
        cx.spawn(async move |this, cx| {
            let im = task.await;
            thumbs.borrow_mut().insert(key, im);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        None
    }

    /// Workspace shown now (its theme override applies).
    pub(super) fn current_ws(&self) -> usize {
        if self.ws < self.layout.workspaces.len() { self.ws } else { self.layout.default_workspace() }
    }

    /// Bar chip / `>ws` / HOME: show workspace `i` (its look applies).
    pub(super) fn switch_workspace(&mut self, i: usize) {
        if i >= self.layout.workspaces.len() || i == self.current_ws() {
            return;
        }
        let before = self.current_look();
        let dir = self.layout.slide_dir(self.current_ws(), i);
        self.ws_slide = Some((dir, Instant::now()));
        self.ws = i;
        self.layout.current_page = None;
        // The switch wins over a page settle (motion-polish item 1).
        self.page_snap();
        self.sync_look_shape();
        if self.current_look().colors != before.colors {
            let old = self.themes.active().clone();
            self.apply_bundle();
            self.bundles.slide_from = Some((old, self.themes.active().clone()));
        }
        self.buzz(tang_android_bridge::actions::Haptic::ClockTick);
        log::info!("workspace → {}", self.layout.workspaces[i].name);
    }

    /// `state.looks` key for a Themes-sheet target: Some(ws) = that
    /// workspace's look (opened from its editor); None = the look that owns
    /// the shown workspace (home menu), so the sheet reads and writes what
    /// is on screen. An inheriting workspace resolves to the default look.
    pub(super) fn look_key_for(&self, target: Option<&str>) -> String {
        target.map_or_else(|| self.owner_key(self.current_ws()), look::ws_key)
    }

    /// Key of the look that owns what workspace `i` shows (an inheriting
    /// workspace is owned by the default look).
    fn owner_key(&self, i: usize) -> String {
        let Some(w) = self.layout.workspaces.get(i) else { return look::DEFAULT_LOOK.into() };
        let k = look::ws_key(&w.id);
        match self.state.looks.get(&k) {
            Some(l) if !l.inherit => k,
            _ => look::DEFAULT_LOOK.into(),
        }
    }

    /// Show the shown look's icon shape (workspace switch, start).
    pub(super) fn sync_look_shape(&mut self) {
        if let Some(s) = self.current_look().shape {
            self.set_icon_shape_value(s, false);
        }
    }

    /// Look stored under `key`, inherit resolved; a fresh install with no
    /// looks yet shows Wallpaper (auto).
    pub(super) fn look_at(&self, key: &str) -> Look {
        look::resolve(&self.state.looks, key).cloned().unwrap_or_else(|| Look::from_preset(&Bundle::wallpaper(), 0, Some((self.config.palette_mode, self.config.palette))))
    }

    /// Look of the shown workspace.
    pub(super) fn current_look(&self) -> Look {
        match self.layout.workspaces.get(self.current_ws()) {
            Some(w) => self.look_at(&look::ws_key(&w.id)),
            None => self.look_at(look::DEFAULT_LOOK),
        }
    }

    /// Whether workspace `ws_id`'s look follows the default.
    pub(super) fn look_inherits(&self, ws_id: &str) -> bool {
        self.state.looks.get(&look::ws_key(ws_id)).is_none_or(|l| l.inherit)
    }

    /// Edit the look under `key`, forking an inheriting workspace first
    /// (it becomes its own look). Re-applies colours when what is shown
    /// changed. Nothing here reads the preset back.
    pub(super) fn edit_look(&mut self, key: &str, f: impl FnOnce(&mut Look)) {
        let before = self.current_look();
        let mut l = self.look_at(key);
        l.inherit = false;
        f(&mut l);
        self.state.looks.insert(key.to_string(), l);
        self.state_dirty = true;
        let after = self.current_look();
        if after.colors != before.colors {
            self.apply_bundle();
        }
        if after != before {
            self.rebuild(false);
        }
    }

    /// Icon style of the shown look.
    pub(super) fn bundle_icon_style(&self) -> tang_theme::bundle::IconStyle {
        self.current_look().icon_style()
    }

    /// Icon style string for the active bundle (Phase 6 rendering).
    pub(super) fn icon_style_str(&self) -> String {
        self.bundle_icon_style().as_config()
    }

    /// One-time: Phase 6 kept the choice in layout.icon_style before bundles
    /// existed; move it into the default bundle's override (read by the
    /// looks migration that runs right after).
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

    /// One-shot: themes as presets (docs/specs/theme-presets.md). Backs up
    /// the three tomls to `*.pre-looks`, then seeds every look from today's
    /// settings so nothing on screen changes.
    pub(super) fn migrate_looks(&mut self) {
        if self.state.looks.is_empty() {
            for p in [&self.paths.state, &self.paths.config, &self.paths.layout] {
                let mut name = p.file_name().map(|s| s.to_os_string()).unwrap_or_default();
                name.push(".pre-looks");
                let bak = p.with_file_name(name);
                if p.exists() && !bak.exists() {
                    if let Err(e) = std::fs::copy(p, &bak) {
                        log::error!("{}: {e}", bak.display());
                    }
                }
            }
            if look::migrate(&mut self.state, &self.config, &self.layout, &self.bundles.list) {
                log::info!("looks migrated: {}", self.state.looks.keys().cloned().collect::<Vec<_>>().join(", "));
                self.state_dirty = true;
            }
        }
        if look::ensure(&mut self.state, &self.layout) {
            self.state_dirty = true;
        }
        // Icon shape moved from one global setting onto each look.
        let global = self.layout.home.icon_shape;
        for l in self.state.looks.values_mut() {
            if l.shape.is_none() {
                l.shape = Some(global);
                self.state_dirty = true;
            }
        }
        // Repair looks whose colours lag their theme background.
        for l in self.state.looks.values_mut() {
            if l.follow_theme_bg(&self.bundles.list) {
                self.state_dirty = true;
            }
        }
    }

    /// Fresh install only (no config.toml yet): start on Tang, background 1,
    /// light — applied like a picker tap, so the shape is copied and the
    /// system wallpaper is set. Existing installs never get here.
    pub(super) fn first_run_look(&mut self) {
        let key = self.owner_key(self.current_ws());
        log::info!("fresh install: Tang light on look {key}");
        self.commit_preset(&key, bundle::FIRST_RUN, false);
        self.set_look_dark(None, false);
    }

    /// Icons picker: set the shown look's icon style (nothing else moves).
    pub(super) fn set_bundle_icon_style(&mut self, style: &str) {
        let key = self.owner_key(self.current_ws());
        let style = style.to_string();
        self.edit_look(&key, |l| l.icons = style);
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
        let Some((old, new)) = &self.bundles.slide_from else { return };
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

    /// The shown look takes its colours from the system wallpaper.
    pub(super) fn bundle_is_wallpaper(&self) -> bool {
        self.current_look().colors.is_wallpaper()
    }

    /// Palette-mode / `[palette]` tuning of the shown look (config's when
    /// its colours are fixed).
    pub(super) fn look_tuning(&self) -> (tang_core::PaletteMode, tang_core::PaletteConfig) {
        self.current_look().colors.tuning().unwrap_or((self.config.palette_mode, self.config.palette))
    }

    /// Make the shown look's colours current (one frame: the next render
    /// reads them). From-the-wallpaper regenerates from the system palette.
    pub(super) fn apply_bundle(&mut self) {
        let l = self.current_look();
        match &l.colors {
            look::ColorSrc::Wallpaper { .. } => {
                let tuning = format!("{:?}", self.look_tuning());
                match self.bundles.wallpaper_theme.clone().filter(|_| self.bundles.wallpaper_tuning.as_deref() == Some(tuning.as_str())) {
                    Some(t) => {
                        self.themes.set_generated(t);
                    }
                    None => {
                        self.wallpaper_key = None;
                        self.refresh_wallpaper();
                    }
                }
            }
            look::ColorSrc::Fixed { .. } => {
                let name = l.preset.as_ref().map_or_else(|| "look".to_string(), |p| p.id.clone());
                let palette = l.fixed_palette().expect("fixed colours").clone();
                log::info!("look colours fixed ({name}, {:?})", palette.mode);
                self.themes.set_generated(Theme { name, palette });
            }
        }
    }

    /// `>theme ‹id›` / picker / import: apply preset `id` to the default look.
    pub(super) fn set_default_bundle(&mut self, id: &str) {
        self.apply_preset_to(look::DEFAULT_LOOK, id);
    }

    /// Stamp preset `id` on the sheet's look (see `look_key_for`). Always
    /// (re-)applies, so a tap restores the exact preset; same preset keeps
    /// its bg.
    pub(super) fn apply_preset(&mut self, target: Option<&str>, id: &str) {
        let key = self.look_key_for(target);
        self.apply_preset_to(&key, id);
    }

    fn apply_preset_to(&mut self, key: &str, id: &str) {
        let key = key.to_string();
        if self.theme_stage.as_ref().is_some_and(|s| s.bundle == id && s.target == key) {
            return;
        }
        if self.stage_bundle(&key, id) {
            return;
        }
        self.commit_preset(&key, id, false);
    }

    /// `staged`: icons were pre-rendered in the theme's style and shape.
    fn commit_preset(&mut self, key: &str, id: &str, staged: bool) {
        let Some(b) = self.bundles.list.iter().find(|b| b.id == id).cloned() else {
            log::error!("preset {id}: no such theme");
            return;
        };
        let bg = self.look_at(key).preset.filter(|p| p.id == id).map_or(0, |p| p.bg);
        log::info!("preset {id} (background {bg}) → look {key}");
        let shape = b.shape.map(|s| s.index());
        self.edit_look(key, |l| {
            l.apply_preset(&b, bg);
            if shape.is_some() {
                l.shape = shape;
            }
        });
        // Themes are presets: the shape is copied into the look once, then
        // edited on its own like everything else. Shown now only when this
        // look owns the shown workspace.
        if let Some(shape) = shape {
            if key == self.owner_key(self.current_ws()) {
                self.set_icon_shape_value(shape, staged);
            }
        }
        self.apply_bundle();
    }

    /// Picker "Forget preset": keep the look, drop the stamp ("Your own thang").
    pub(super) fn forget_preset(&mut self, target: Option<&str>) {
        let key = self.look_key_for(target);
        self.edit_look(&key, |l| l.preset = None);
    }

    /// Picker Colours row: from the wallpaper, or fixed from the preset (the
    /// stamped bundle's palette at its bg; else whatever is on screen now).
    pub(super) fn set_look_colours(&mut self, target: Option<&str>, from_wallpaper: bool) {
        let key = self.look_key_for(target);
        let l = self.look_at(&key);
        if l.colors.is_wallpaper() == from_wallpaper {
            return;
        }
        let colors = if from_wallpaper {
            let (mode, pc) = (self.config.palette_mode, self.config.palette);
            look::ColorSrc::Wallpaper { mode, vibrance: pc.vibrance, hue_shift: pc.hue_shift }
        } else {
            let dark = l.is_dark(self.themes.active().palette.mode == tang_theme::Mode::Dark);
            l.preset
                .as_ref()
                .and_then(|p| self.bundles.list.iter().find(|b| b.id == p.id).and_then(|b| look::ColorSrc::fixed_from(b, p.bg as usize, dark)))
                .unwrap_or_else(|| look::ColorSrc::Fixed { palette: self.themes.active().palette.clone(), other: None })
        };
        self.edit_look(&key, |l| l.colors = colors);
    }

    /// Light/Dark control: the look's own setting, never flipped by a
    /// wallpaper change.
    pub(super) fn set_look_dark(&mut self, target: Option<&str>, dark: bool) {
        let key = self.look_key_for(target);
        if self.look_at(&key).dark == Some(dark) {
            return;
        }
        log::info!("look {key}: {}", if dark { "dark" } else { "light" });
        self.edit_look(&key, |l| l.set_dark(dark));
        self.apply_bundle();
    }

    /// Whether the shown look is dark (the Light/Dark control's value).
    pub(super) fn look_is_dark(&self, target: Option<&str>) -> bool {
        let key = self.look_key_for(target);
        self.look_at(&key).is_dark(self.themes.active().palette.mode == tang_theme::Mode::Dark)
    }

    /// Picker Wallpaper row: hand the wallpaper back to the system (Tang
    /// stops setting it for this look).
    pub(super) fn set_look_wallpaper(&mut self, target: Option<&str>, src: look::WallpaperSrc) {
        let key = self.look_key_for(target);
        let bundles = self.bundles.list.clone();
        self.edit_look(&key, move |l| {
            l.wallpaper = src;
            l.follow_theme_bg(&bundles);
        });
    }

    /// Picker "Same as default": the workspace follows the default look again.
    pub(super) fn inherit_default_look(&mut self, ws_id: &str) {
        let before = self.current_look();
        let k = look::ws_key(ws_id);
        let mut l = self.state.looks.get(&k).cloned().unwrap_or_default();
        l.inherit = true;
        self.state.looks.insert(k, l);
        self.state_dirty = true;
        if self.current_look().colors != before.colors {
            self.apply_bundle();
        }
        self.rebuild(false);
    }

    /// One-frame theme switch: when the preset changes the icon look, render
    /// its icons first (old set stays up), then switch everything in one
    /// frame (`commit_theme_stage`). False = nothing to wait for; apply now.
    fn stage_bundle(&mut self, key: &str, id: &str) -> bool {
        if self.icon_px == 0 || self.icons.is_empty() || key != self.owner_key(self.current_ws()) {
            return false;
        }
        let Some(b) = self.bundles.list.iter().find(|b| b.id == id) else { return false };
        if bundle::uses_palette_mode(b) {
            return false;
        }
        let style = b.icons.as_config();
        let Some(t) = b.theme_at(0) else { return false };
        let (acc, sur, bg) = if style != "original" { (0xff00_0000 | t.accent().0, 0xff00_0000 | t.surface().0, 0xff00_0000 | t.bg().0) } else { (0, 0, 0) };
        let want = (style.clone(), acc, sur, bg);
        let shape = b.shape.map(|s| s.index()).filter(|&s| s != self.layout.home.icon_shape);
        if self.icon_style_applied.as_ref() == Some(&want) && shape.is_none() {
            return false;
        }
        // Render the staged icons with the theme's mask too (the setting
        // itself changes at commit).
        if let Some(s) = shape {
            tang_android_bridge::actions::set_icon_shape(s);
        }
        let pack_changed = self.icon_style_applied.as_ref().map(|a| &a.0) != Some(&style);
        tang_android_bridge::actions::set_icon_style(&want.0, want.1, want.2, want.3);
        if pack_changed {
            self.pack_covers = match tang_core::icon_pack::pack_id(&style) {
                Some(p) => tang_core::icon_pack::components(&tang_android_bridge::actions::icon_pack_components(p)),
                None => Default::default(),
            };
        }
        self.icon_style_applied = Some(want);
        // Re-render exactly the icons on screen now; the rest load lazily.
        let ids: Vec<_> = self.icons.keys().cloned().collect();
        let keys: Vec<_> = ids.iter().filter_map(|id| self.by_id.get(id).map(|&i| tang_android_bridge::icons::IconKey::new(&self.raw[i], self.icon_px))).collect();
        self.theme_stage = Some(super::ThemeStage { bundle: b.id.clone(), target: key.to_string(), at: Instant::now(), wait: ids.into_iter().collect(), icons: Default::default() });
        self.worker.request(keys, true);
        log::info!("theme {} staged: waiting for icons", id);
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
        self.commit_preset(&st.target, &st.bundle, true);
        self.last_icon_query = None;
        self.drawer_icons_requested = false;
        false
    }

    /// `>theme next` / picker "Next background": next background of the
    /// shown look's wallpaper bundle (colours follow only while unremixed).
    pub(super) fn theme_next(&mut self) -> bool {
        let key = self.owner_key(self.current_ws());
        let mut l = self.look_at(&key);
        if !l.next_background(&self.bundles.list) {
            return false;
        }
        self.edit_look(&key, |x| *x = l);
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
                    self.bundles = Bundles { wall: std::mem::take(&mut self.bundles.wall), ..Bundles::load(&self.paths.themes, &self.paths.cache) };
                    self.set_default_bundle(&id);
                }
                Err(e) => log::error!("theme import {}: {e}", p.display()),
            }
            let _ = std::fs::remove_dir_all(&p);
        }
    }

    /// Root of Tang-owned look images (`files/looks/…`).
    pub(super) fn looks_dir(&self) -> std::path::PathBuf {
        self.paths.state.parent().map_or_else(|| std::path::PathBuf::from("looks"), |p| p.join("looks"))
    }

    /// What the system wallpaper should show for the shown look at `w`×`h`
    /// physical px, or None (leave the system's alone). The key for a
    /// `Bundle` wallpaper is the legacy one, so migration never re-hangs.
    fn wallpaper_wanted(&self, w: u32, h: u32) -> Option<(String, WallSource)> {
        self.wallpaper_wanted_for(&self.current_look(), w, h)
    }

    /// [`Self::wallpaper_wanted`] for any look (adoption records the key of
    /// the look it wrote, not whatever is on screen by then).
    fn wallpaper_wanted_for(&self, l: &Look, w: u32, h: u32) -> Option<(String, WallSource)> {
        let (key, src) = match &l.wallpaper {
            look::WallpaperSrc::Bundle { id, bg } => {
                let b = self.bundles.list.iter().find(|b| &b.id == id)?;
                let i = *bg as usize;
                let key = wallpaper_key(&b.id, &b.backdrop, i, w, h)?;
                let src = match &b.backdrop {
                    Backdrop::System => return None,
                    Backdrop::Generated => {
                        let mut t = b.theme_at(i)?.clone();
                        t.name = b.id.clone();
                        WallSource::Ridges(t)
                    }
                    Backdrop::Images(_) => WallSource::Image(b.background(i)?.image.clone()),
                };
                (key, src)
            }
            look::WallpaperSrc::File { path } => (format!("file:{path}@{w}x{h}"), WallSource::Image(Image::File(self.looks_dir().join(path)))),
            look::WallpaperSrc::System => {
                // Leaving a Tang-hung look for a system one: put the user's
                // own wallpaper back once, if we saved it.
                // Only theme images count as Tang-hung: a `file:` key is the
                // user's own adopted pick, never to be replaced by an older one.
                let hung = self.bundles.wall.want.as_deref().is_some_and(|k| !k.starts_with(SYSTEM_KEY) && !k.starts_with("user:") && !k.starts_with("file:"));
                let u = self.state.user_wallpaper.as_ref().filter(|_| hung)?;
                (format!("user:{}@{w}x{h}", u.path), WallSource::Image(Image::File(self.looks_dir().join(&u.path))))
            }
        };
        // Content fingerprint: a re-imported / edited theme under the same id
        // and index still re-hangs.
        Some((format!("{key}~{:016x}", src.fingerprint()), src))
    }

    /// Each settled frame: keep the system (home) wallpaper on the shown
    /// look's. Deduped by key, so it only fires when a look edit or a
    /// workspace switch actually changes it; never mid-slide or staged.
    pub(super) fn sync_system_wallpaper(&mut self, w: u32, h: u32, cx: &mut Context<Self>) {
        if self.slide_progress().is_some() || self.bundles.slide_from.is_some() || self.theme_stage.is_some() || w == 0 || h == 0 {
            return;
        }
        // Portrait-normalised: rotating home doesn't re-set the wallpaper.
        let (w, h) = (w.min(h), w.max(h));
        // Known size for adoption keys, even when nothing gets set this run.
        self.bundles.wall.size = (w, h);
        if self.bundles.wall.adopting {
            return;
        }
        if self.bundles.wall.pending_assume {
            // An adoption landed before the size was known: record what is
            // up as hung instead of re-setting it with Tang's own crop.
            self.bundles.wall.pending_assume = false;
            let want = self.wallpaper_wanted(w, h).map_or_else(|| format!("{SYSTEM_KEY}adopted"), |(k, _)| k);
            self.bundles.wall.assume(&want, &self.paths.cache);
            return;
        }
        if !self.bundles.wall.reconciled {
            self.bundles.wall.reconciled = true;
            if self.reconcile_adopted(cx) {
                return;
            }
        }
        let Some((key, src)) = self.wallpaper_wanted(w, h) else { return };
        // First hang over the user's own wallpaper: save it so a system look
        // can restore it later.
        let users_up = self.bundles.wall.want.as_deref().is_none_or(|k| k.starts_with(SYSTEM_KEY));
        let was_adopted = self.bundles.wall.want.as_deref().is_some_and(|k| k.starts_with(SYSTEM_KEY));
        let Some(gen) = self.bundles.wall.request(&key) else { return };
        if was_adopted {
            // Leaving an adopted wallpaper for a Tang hang: drop the on-disk
            // `system:` marker now, so a hang that never lands (refused,
            // killed) can't make the next launch re-adopt over this pick.
            let _ = std::fs::remove_file(self.paths.cache.join(WALL_KEY_FILE));
        }
        let cur = self.bundles.wall.home_gen.clone();
        // motion: static (a value, not a mount)
        let save_user = (self.state.user_wallpaper.is_none() && users_up && !self.bundles.wall.copy_denied).then(|| self.looks_dir().join(USER_WALLPAPER));
        self.spawn_wallpaper_set(src, key, cur, gen, w, h, 1, save_user, cx);
    }

    /// First sync after launch: the cache says an external wallpaper was
    /// adopted as `system:<key>` but the look on disk doesn't have it (killed
    /// before the state write landed). Re-adopt instead of re-hanging the
    /// old preset over the user's pick. True = handled, don't hang.
    fn reconcile_adopted(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.bundles.wall.want.as_deref().and_then(|k| k.strip_prefix(SYSTEM_KEY)).map(str::to_string) else { return false };
        let ws = self.layout.workspaces.get(self.current_ws()).map(|w| look::ws_key(&w.id));
        if key != look::DEFAULT_LOOK && Some(&key) != ws.as_ref() {
            return false;
        }
        let l = self.look_at(&key);
        if !l.inherit && l.wallpaper == look::WallpaperSrc::System {
            return false;
        }
        log::info!("adopted wallpaper for look {key} missing from state: re-adopting, not re-hanging");
        let tuning = Some((self.config.palette_mode, self.config.palette));
        self.edit_look(&key, |l| {
            l.adopt_wallpaper(look::WallpaperSrc::System, tuning);
        });
        self.bundles.wallpaper_theme = None;
        self.wallpaper_key = None;
        self.apply_bundle();
        self.save_state(cx);
        true
    }

    /// Theme changed / resumed / recreated: if the system wallpaper id moved
    /// and Tang didn't move it, the user changed it outside Tang. Adopt it
    /// into the shown look (never re-hang over it); colours follow it.
    pub(super) fn check_external_wallpaper(&mut self, cx: &mut Context<Self>) {
        if self.bundles.wall.inflight > 0 || self.bundles.wall.adopting || self.bundles.wall.checking || self.slide_progress().is_some() || self.bundles.slide_from.is_some() || self.theme_stage.is_some() {
            return;
        }
        // The id read is a binder call: off the UI thread.
        self.bundles.wall.checking = true;
        let task = cx.background_executor().spawn(async move { tang_android_bridge::theme::wallpaper_id(1) });
        cx.spawn(async move |this, cx| {
            let id = task.await;
            let _ = this.update(cx, |v, cx| {
                v.bundles.wall.checking = false;
                if let Some(id) = id {
                    v.on_wallpaper_id(id, cx);
                }
            });
        })
        .detach();
    }

    fn on_wallpaper_id(&mut self, id: i32, cx: &mut Context<Self>) {
        super::emboss_proto::reload();
        // Tang's own set may have started while the id was being read.
        if self.bundles.wall.inflight > 0 || self.bundles.wall.adopting {
            return;
        }
        let seen = self.bundles.wall.seen;
        self.bundles.wall.set_seen(id, &self.paths.cache);
        let Some(seen) = seen else { return }; // first run: just learn the id
        if seen == id {
            return;
        }
        // A pick from the picker lands in the look being edited; otherwise
        // the shown workspace's own look (forked if it inherited), never the
        // default every inheriting workspace shares.
        let pick = self.look_pick.take().filter(|(_, at)| at.elapsed() < std::time::Duration::from_secs(600)).map(|(k, _)| k);
        let key = pick.unwrap_or_else(|| match self.layout.workspaces.get(self.current_ws()) {
            Some(w) => look::ws_key(&w.id),
            None => look::DEFAULT_LOOK.into(),
        });
        log::info!("system wallpaper changed outside Tang ({seen} → {id}): adopting into look {key}");
        let rel = format!("{key}/{id}.img");
        let dest = self.looks_dir().join(&rel);
        self.bundles.wall.adopting = true;
        let task = cx.background_executor().spawn(async move { tang_android_bridge::theme::copy_system_wallpaper(&dest.to_string_lossy()) });
        cx.spawn(async move |this, cx| {
            let copied = task.await;
            let _ = this.update(cx, |v, cx| {
                v.bundles.wall.adopting = false;
                v.adopt_wallpaper(&key, if copied { look::WallpaperSrc::File { path: rel } } else { look::WallpaperSrc::System });
                // Persist now: the cache already says "adopted" (seen id and
                // hung key), so a kill before the next Pause would otherwise
                // leave the old look on disk and re-hang it on relaunch.
                v.save_state(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn adopt_wallpaper(&mut self, key: &str, src: look::WallpaperSrc) {
        let tuning = Some((self.config.palette_mode, self.config.palette));
        let mut undo = None;
        let system = src == look::WallpaperSrc::System;
        self.edit_look(key, |l| undo = l.adopt_wallpaper(src, tuning));
        self.bundles.wallpaper_theme = None;
        self.wallpaper_key = None;
        self.apply_bundle();
        let shown = self.owner_key(self.current_ws()) == key;
        if shown {
            // The image is already up: record it as hung so nothing re-sets
            // it. Keyed from the look just written, at the real size.
            let (w, h) = self.bundles.wall.size;
            if system {
                self.bundles.wall.assume(&format!("{SYSTEM_KEY}{key}"), &self.paths.cache);
            } else if w == 0 || h == 0 {
                self.bundles.wall.pending_assume = true;
            } else {
                let l = self.look_at(key);
                let want = self.wallpaper_wanted_for(&l, w, h).map_or_else(|| format!("{SYSTEM_KEY}{key}"), |(k, _)| k);
                self.bundles.wall.assume(&want, &self.paths.cache);
            }
        } else {
            // Picked for a look that isn't on screen: put the shown
            // workspace's own wallpaper back on the next settled frame.
            self.bundles.wall.forget();
        }
        if let Some(colors) = undo {
            let mut before = self.look_at(key);
            before.colors = colors;
            self.look_undo = Some((key.to_string(), before, Instant::now(), true));
            tang_android_bridge::actions::toast("New wallpaper, new twang! Colours follow it now. Undo in Themes if you want the old gang.");
        } else {
            tang_android_bridge::actions::toast("New wallpaper? Bang! Tang's colours ride along.");
        }
    }

    /// Picker "Undo" (6 s): an adopted wallpaper's colour flip (colours
    /// only, the new wallpaper stays) or a preset slapped on a remix (whole look).
    pub(super) fn undo_adopt_colours(&mut self, cx: &mut Context<Self>) {
        let Some((key, before, at, colours_only)) = self.look_undo.take() else { return };
        if at.elapsed() > std::time::Duration::from_secs(6) {
            return;
        }
        if colours_only {
            self.edit_look(&key, |l| l.colors = before.colors);
        } else {
            self.edit_look(&key, |l| *l = before);
        }
        self.save_state(cx);
    }

    /// Picker "lock screen" row: the active bundle's background on the lock
    /// screen too (opt-in; bypasses the home dedupe).
    pub(super) fn set_lock_wallpaper(&mut self, w: u32, h: u32, cx: &mut Context<Self>) {
        let (w, h) = (w.min(h), w.max(h));
        let Some((key, src)) = self.wallpaper_wanted(w, h) else {
            log::info!("lock wallpaper: the look leaves the wallpaper to the system");
            return;
        };
        // Own generation: a lock set never cancels an in-flight home set.
        let cur = self.bundles.wall.lock_gen.clone();
        let gen = WallSync::bump(&cur);
        self.spawn_wallpaper_set(src, key, cur, gen, w, h, 2, None, cx);
    }

    /// Rasterise + WallpaperManager.setBitmap off the UI thread. A newer
    /// request supersedes this one (checked before each slow step).
    #[allow(clippy::too_many_arguments)]
    fn spawn_wallpaper_set(&mut self, src: WallSource, key: String, cur: Arc<AtomicU64>, gen: u64, w: u32, h: u32, which: i32, save_user: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        let tried_user = save_user.is_some();
        let shows = if which == 1 { Some(self.current_look().wallpaper) } else { None };
        let shows = shows.filter(|w| !matches!(w, look::WallpaperSrc::System));
        let serial = self.bundles.wall.serial.clone();
        if which == 1 {
            self.bundles.wall.inflight += 1;
            self.bundles.wall.size = (w, h);
        }
        let log_key = key.clone();
        let stale = move || cur.load(Ordering::SeqCst) != gen;
        let task = cx.background_executor().spawn(async move {
            if stale() {
                return Err(SUPERSEDED.to_string());
            }
            let t0 = Instant::now();
            let img = match &src {
                // Home: the whole image, scaled to the screen height (never
                // narrower than the screen), so Android has width to pan
                // with the pager's offsets (parallax). Lock: centred crop.
                WallSource::Image(i) if which == 1 => rasterise_full(i, w, h)?,
                WallSource::Image(i) => rasterise(i, w, h)?,
                WallSource::Ridges(t) => ridges_raster(t, w, h).ok_or("ridges: pixmap")?,
            };
            if stale() {
                return Err(SUPERSEDED.to_string());
            }
            let (w, h) = img.dimensions();
            // Opaque RGBA straight to Java (ARGB_8888's byte order): no
            // second full-size copy here or on the Java heap.
            let mut rgba = img.into_raw();
            for a in rgba.iter_mut().skip(3).step_by(4) {
                *a = 255;
            }
            // Serialise setBitmap and re-check under the lock: an older set
            // that finishes converting late can't land over a newer one.
            let _guard = serial.lock().unwrap_or_else(|e| e.into_inner());
            if stale() {
                return Err(SUPERSEDED.to_string());
            }
            let saved_user = save_user.is_some_and(|p| tang_android_bridge::theme::copy_system_wallpaper(&p.to_string_lossy()));
            let ok = tang_android_bridge::theme::set_system_wallpaper(&mut rgba, w, h, which)?;
            // v2 prototype: keep Tang's own copy of the home wallpaper so the
            // emboss sheet can bend it without storage access.
            if ok && which == 1 && super::emboss_proto::on() {
                let (png, idf) = super::emboss_proto::own_copy();
                let tmp = png.with_extension("png.tmp");
                let saved = std::fs::File::create(&tmp).map_err(|e| e.to_string()).and_then(|f| {
                    use image::ImageEncoder;
                    image::codecs::png::PngEncoder::new_with_quality(std::io::BufWriter::new(f), image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::NoFilter)
                        .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
                });
                match saved.and_then(|_| std::fs::rename(&tmp, &png).map_err(|e| e.to_string())) {
                    Ok(()) => if let Some(id) = tang_android_bridge::theme::wallpaper_id(1) { let _ = std::fs::write(&idf, id.to_string()); },
                    Err(e) => log::warn!("emboss: keep wallpaper copy: {e}"),
                }
            }
            drop(rgba);
            purge_heap();
            log::info!("system wallpaper {log_key} (flags {which}) → {ok} in {:?}", t0.elapsed());
            // Tang's own set: learn its id here (binder call, off the UI thread).
            let id = if ok && which == 1 { tang_android_bridge::theme::wallpaper_id(1) } else { None };
            Ok((ok, saved_user, id))
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, _| {
                if which == 1 {
                    v.bundles.wall.inflight = v.bundles.wall.inflight.saturating_sub(1);
                }
                if tried_user && matches!(r, Ok((true, false, _))) {
                    // Copy refused (no storage access on Android 13+): don't
                    // retry on every hang.
                    v.bundles.wall.copy_denied = true;
                }
                if matches!(r, Ok((_, true, _))) {
                    v.state.user_wallpaper = Some(look::UserWallpaper { path: USER_WALLPAPER.into() });
                    v.state_dirty = true;
                }
                let id = r.as_ref().ok().and_then(|(_, _, id)| *id);
                let r = r.map(|(ok, _, _)| ok);
                match r {
                Ok(true) => {
                    if which == 1 {
                        if shows.is_some() && v.state.system_shows != shows {
                            v.state.system_shows = shows;
                            v.state_dirty = true;
                        }
                        v.bundles.wall.succeeded(&key, &v.paths.cache);
                        // A new system wallpaper: the cached Wallpaper (auto)
                        // palette was generated from the old one.
                        v.bundles.wallpaper_theme = None;
                        v.bundles.wallpaper_tuning = None;
                        // Tang's own set: its id so it is never "adopted".
                        if let Some(id) = id {
                            v.bundles.wall.set_seen(id, &v.paths.cache);
                        }
                    }
                }
                Err(e) if e == SUPERSEDED => {}
                r => {
                    match r {
                        Ok(_) => log::error!("system wallpaper {key}: setBitmap refused"),
                        Err(e) => log::error!("system wallpaper {key}: {e}"),
                    }
                    if which == 1 {
                        v.bundles.wall.failed(&key);
                    }
                }
            }});
        })
        .detach();
    }
}

const SUPERSEDED: &str = "superseded";

/// Prefix of the dedupe key recorded when a system look adopts what is up.
const SYSTEM_KEY: &str = "system:";

/// The user's own wallpaper, saved before Tang's first hang (under looks/).
const USER_WALLPAPER: &str = "_user/orig.img";

/// Where a system wallpaper comes from (built on the UI thread, rasterised
/// on the background executor).
enum WallSource {
    Image(Image),
    Ridges(Theme),
}

impl WallSource {
    /// Stable content fingerprint (SipHash with fixed keys): file size +
    /// mtime for user images, asset path for built-ins, palette for ridges.
    fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match self {
            WallSource::Image(Image::File(p)) => {
                p.hash(&mut h);
                if let Ok(m) = std::fs::metadata(p) {
                    m.len().hash(&mut h);
                    if let Ok(t) = m.modified().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).map_err(std::io::Error::other)) {
                        t.as_nanos().hash(&mut h);
                    }
                }
            }
            WallSource::Image(Image::Asset(a)) => a.hash(&mut h),
            WallSource::Ridges(t) => format!("{t:?}").hash(&mut h),
        }
        h.finish()
    }
}

/// Dedupe key for the system wallpaper: bundle, background, portrait size.
/// None = the bundle has nothing to hang (Wallpaper (auto)).
pub(super) fn wallpaper_key(id: &str, backdrop: &Backdrop, bg: usize, w: u32, h: u32) -> Option<String> {
    match backdrop {
        Backdrop::System => None,
        Backdrop::Generated => Some(format!("{id}#ridges{bg}@{w}x{h}")),
        Backdrop::Images(v) if v.is_empty() => None,
        // "+pan": the home set keeps the full width (parallax); the suffix
        // re-hangs pre-parallax (screen-cropped) sets once.
        Backdrop::Images(v) => Some(format!("{id}#{}@{w}x{h}+pan", bg.min(v.len() - 1))),
    }
}

/// Latest-wins dedupe for system wallpaper sets. `want` is the last home key
/// requested (persisted once set, so a restart doesn't re-hang the same
/// image; cleared on failure so it retries, at most [`WALL_RETRIES`] times
/// per key). `home_gen` / `lock_gen` let an in-flight set notice it was
/// superseded by a newer one for the same screen; `serial` keeps setBitmap
/// calls one at a time.
#[derive(Default)]
pub(super) struct WallSync {
    want: Option<String>,
    /// System wallpaper id last seen (after Tang's own set, or observed):
    /// a different id later = the user changed it outside Tang.
    pub seen: Option<i32>,
    /// Home sets in flight (their colour callbacks are Tang's own).
    pub inflight: u32,
    /// An external wallpaper is being copied in.
    pub adopting: bool,
    /// The wallpaper id is being read (off the UI thread).
    pub checking: bool,
    /// An adoption landed before the viewport size was known: record the
    /// adopted key on the next sync instead of re-setting.
    pub pending_assume: bool,
    /// Portrait size of the last home set (keys for adopted looks).
    pub size: (u32, u32),
    /// The startup adopted-key / look check ran this session.
    pub reconciled: bool,
    /// Copying the user's wallpaper was refused this session.
    pub copy_denied: bool,
    fails: Option<(String, u32)>,
    home_gen: Arc<AtomicU64>,
    lock_gen: Arc<AtomicU64>,
    serial: Arc<Mutex<()>>,
}

const WALL_RETRIES: u32 = 3;

const WALL_KEY_FILE: &str = "system-wallpaper.key";

const WALL_ID_FILE: &str = "system-wallpaper.id";

impl WallSync {
    pub fn load(cache: &std::path::Path) -> Self {
        let want = std::fs::read_to_string(cache.join(WALL_KEY_FILE)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let seen = std::fs::read_to_string(cache.join(WALL_ID_FILE)).ok().and_then(|s| s.trim().parse().ok());
        WallSync { want, seen, ..Default::default() }
    }

    /// Remember the system wallpaper id (persisted beside the key).
    pub fn set_seen(&mut self, id: i32, cache: &std::path::Path) {
        if self.seen == Some(id) {
            return;
        }
        self.seen = Some(id);
        let _ = std::fs::create_dir_all(cache);
        if let Err(e) = std::fs::write(cache.join(WALL_ID_FILE), id.to_string()) {
            log::error!("{WALL_ID_FILE}: {e}");
        }
    }

    /// What is up already matches `key` (an adopted external wallpaper):
    /// record it as hung so nothing re-sets it.
    pub fn assume(&mut self, key: &str, cache: &std::path::Path) {
        self.want = Some(key.to_string());
        self.fails = None;
        Self::bump(&self.home_gen);
        let _ = std::fs::create_dir_all(cache);
        if let Err(e) = std::fs::write(cache.join(WALL_KEY_FILE), key) {
            log::error!("{WALL_KEY_FILE}: {e}");
        }
    }

    /// Drop the recorded key (and anything in flight): the next sync re-sets
    /// what the shown look wants.
    pub fn forget(&mut self) {
        self.want = None;
        self.fails = None;
        Self::bump(&self.home_gen);
    }

    /// New home generation if `key` differs from the last request (and
    /// hasn't failed too often); None = skip.
    pub fn request(&mut self, key: &str) -> Option<u64> {
        if self.want.as_deref() == Some(key) {
            return None;
        }
        if matches!(&self.fails, Some((k, n)) if k == key && *n >= WALL_RETRIES) {
            return None;
        }
        self.want = Some(key.to_string());
        Some(Self::bump(&self.home_gen))
    }

    /// Supersede anything in flight on that counter.
    pub fn bump(gen: &AtomicU64) -> u64 {
        gen.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// A home set for `key` failed: forget it so a later frame retries.
    fn failed(&mut self, key: &str) {
        if self.want.as_deref() == Some(key) {
            self.want = None;
        }
        match &mut self.fails {
            Some((k, n)) if k == key => *n += 1,
            f => *f = Some((key.to_string(), 1)),
        }
    }

    /// A home set for `key` landed: persist it (only if still the latest).
    fn succeeded(&mut self, key: &str, cache: &std::path::Path) {
        self.fails = None;
        if self.want.as_deref() != Some(key) {
            return;
        }
        let _ = std::fs::create_dir_all(cache);
        if let Err(e) = std::fs::write(cache.join(WALL_KEY_FILE), key) {
            log::error!("{WALL_KEY_FILE}: {e}");
        }
    }
}

/// The ridges rasterised with tiny-skia at physical size (geometry from
/// `tang_theme::ridges::ridges`).
fn ridges_raster(t: &Theme, w: u32, h: u32) -> Option<image::RgbaImage> {
    use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
    let r = tang_theme::ridges::ridges(t, w as f32, h as f32);
    let mut pm = Pixmap::new(w, h)?;
    let paint = |c: tang_theme::Rgb, a: f32| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn imgs(n: usize) -> Backdrop {
        let one = || bundle::Background { name: String::new(), image: Image::File(PathBuf::from("a.png")), theme: None };
        Backdrop::Images((0..n).map(|_| one()).collect())
    }

    #[test]
    fn key_none_for_auto_some_for_images_and_ridges() {
        assert_eq!(wallpaper_key("wallpaper", &Backdrop::System, 0, 1080, 2400), None);
        assert_eq!(wallpaper_key("x", &imgs(0), 0, 1080, 2400), None);
        assert_eq!(wallpaper_key("x", &imgs(2), 1, 1080, 2400).as_deref(), Some("x#1@1080x2400+pan"));
        // Home sets keep the full width (parallax): Tang plate 1440×2160 on a 10a.
        assert_eq!(full_width(1440, 2160, 1080, 2424), 1616);
        assert_eq!(full_width(950, 1266, 1080, 2424), 1818);
        // Narrower than the screen: never under the screen width.
        assert_eq!(full_width(1000, 4000, 1080, 2424), 1080);
        assert_eq!(full_width(10, 0, 1080, 2424), 1080);
        assert_eq!(wallpaper_key("x", &imgs(2), 1, 1080, 2400), wallpaper_key("x", &imgs(2), 1, 1080, 2400));
        assert_ne!(wallpaper_key("x", &imgs(2), 0, 1080, 2400), wallpaper_key("x", &imgs(2), 1, 1080, 2400));
        assert_ne!(wallpaper_key("x", &imgs(2), 0, 1080, 2400), wallpaper_key("y", &imgs(2), 0, 1080, 2400));
        assert_eq!(wallpaper_key("ridge", &Backdrop::Generated, 3, 1080, 2400).as_deref(), Some("ridge#ridges3@1080x2400"));
        assert_ne!(wallpaper_key("ridge", &Backdrop::Generated, 0, 1, 2), wallpaper_key("ridge", &Backdrop::Generated, 1, 1, 2));
    }

    #[test]
    fn sync_dedupes_and_latest_wins() {
        let mut s = WallSync::default();
        let g1 = s.request("a#0@1x2").unwrap();
        assert_eq!(s.request("a#0@1x2"), None, "same image again: skip");
        let h = s.home_gen.clone();
        let g2 = s.request("b#0@1x2").unwrap();
        assert!(g2 > g1);
        assert_ne!(h.load(Ordering::SeqCst), g1, "first set is now stale");
        assert_eq!(h.load(Ordering::SeqCst), g2);
        // Back to the first: a real change again.
        assert!(s.request("a#0@1x2").is_some());
        // A lock-screen set never supersedes an in-flight home set.
        let home = s.home_gen.load(Ordering::SeqCst);
        WallSync::bump(&s.lock_gen.clone());
        assert_eq!(s.home_gen.load(Ordering::SeqCst), home);
        assert_eq!(s.request("a#0@1x2"), None);
    }

    #[test]
    fn failure_retries_then_gives_up() {
        let dir = std::env::temp_dir().join(format!("tang-wall-f-{}", std::process::id()));
        let mut s = WallSync::default();
        for _ in 0..WALL_RETRIES {
            assert!(s.request("a#0@1x2").is_some());
            s.failed("a#0@1x2");
        }
        assert_eq!(s.request("a#0@1x2"), None, "gave up after retries");
        assert!(s.request("b#0@1x2").is_some(), "other keys still go");
        s.succeeded("b#0@1x2", &dir);
        assert!(s.request("a#0@1x2").is_some(), "success resets the budget");
        // A stale success (older key) doesn't persist over the newer want.
        s.succeeded("b#0@1x2", &dir);
        assert_eq!(WallSync::load(&dir).want.as_deref(), Some("b#0@1x2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_key_persists() {
        let dir = std::env::temp_dir().join(format!("tang-wall-{}", std::process::id()));
        let mut s = WallSync::load(&dir);
        assert!(s.request("a#0@1x2").is_some());
        s.succeeded("a#0@1x2", &dir);
        let mut t = WallSync::load(&dir);
        assert_eq!(t.request("a#0@1x2"), None, "restart: already hung");
        assert!(t.request("b#0@1x2").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
