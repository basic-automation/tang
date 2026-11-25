//! Phase 5 theme bundles in the app: which bundle is active (config default
//! or the current workspace's override), its colours (per background), and
//! the system wallpaper kept in step with it. Tang draws no backdrop of its
//! own: the window is always transparent over the system wallpaper, which is
//! set (off the UI thread, deduped) when the bundle in effect changes it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::Context;
use launcher_theme::bundle::{self, Backdrop, Bundle, Image};
use launcher_theme::Theme;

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
}

impl Bundles {
    pub fn load(themes_dir: &std::path::Path, cache: &std::path::Path) -> Self {
        let (list, errs) = bundle::list(Some(themes_dir));
        for e in errs {
            log::error!("theme bundle skipped: {e}");
        }
        log::info!("theme bundles: {}", list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>().join(", "));
        Bundles { list, slide_from: None, wallpaper_theme: None, wall: WallSync::load(cache) }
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
            self.apply_bundle();
            self.bundles.slide_from = Some((old, self.themes.active().clone()));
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
                    self.bundles = Bundles { wall: std::mem::take(&mut self.bundles.wall), ..Bundles::load(&self.paths.themes, &self.paths.cache) };
                    self.set_default_bundle(&id);
                }
                Err(e) => log::error!("theme import {}: {e}", p.display()),
            }
            let _ = std::fs::remove_dir_all(&p);
        }
    }

    /// What the system wallpaper should show for the active bundle at `w`×`h`
    /// physical px, or None (Wallpaper (auto): leave the system's alone).
    fn wallpaper_wanted(&self, w: u32, h: u32) -> Option<(String, WallSource)> {
        let b = self.active_bundle();
        let i = self.bundle_bg(&b.id);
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
        // Content fingerprint: a re-imported / edited theme under the same id
        // and index still re-hangs.
        Some((format!("{key}~{:016x}", src.fingerprint()), src))
    }

    /// Each settled frame: keep the system (home) wallpaper on the active
    /// bundle's background. Deduped by key, so it only fires when the
    /// default theme, the picked background or the shown workspace's bundle
    /// actually changes it; never mid-slide or while a theme is staged.
    pub(super) fn sync_system_wallpaper(&mut self, w: u32, h: u32, cx: &mut Context<Self>) {
        if self.slide_progress().is_some() || self.bundles.slide_from.is_some() || self.theme_stage.is_some() || w == 0 || h == 0 {
            return;
        }
        // Portrait-normalised: rotating home doesn't re-set the wallpaper.
        let (w, h) = (w.min(h), w.max(h));
        let Some((key, src)) = self.wallpaper_wanted(w, h) else { return };
        let Some(gen) = self.bundles.wall.request(&key) else { return };
        let cur = self.bundles.wall.home_gen.clone();
        self.spawn_wallpaper_set(src, key, cur, gen, w, h, 1, cx);
    }

    /// Picker "lock screen" row: the active bundle's background on the lock
    /// screen too (opt-in; bypasses the home dedupe).
    pub(super) fn set_lock_wallpaper(&mut self, w: u32, h: u32, cx: &mut Context<Self>) {
        let (w, h) = (w.min(h), w.max(h));
        let Some((key, src)) = self.wallpaper_wanted(w, h) else {
            log::info!("lock wallpaper: {} has no background of its own", self.active_bundle().id);
            return;
        };
        // Own generation: a lock set never cancels an in-flight home set.
        let cur = self.bundles.wall.lock_gen.clone();
        let gen = WallSync::bump(&cur);
        self.spawn_wallpaper_set(src, key, cur, gen, w, h, 2, cx);
    }

    /// Rasterise + WallpaperManager.setBitmap off the UI thread. A newer
    /// request supersedes this one (checked before each slow step).
    #[allow(clippy::too_many_arguments)]
    fn spawn_wallpaper_set(&mut self, src: WallSource, key: String, cur: Arc<AtomicU64>, gen: u64, w: u32, h: u32, which: i32, cx: &mut Context<Self>) {
        let serial = self.bundles.wall.serial.clone();
        let log_key = key.clone();
        let stale = move || cur.load(Ordering::SeqCst) != gen;
        let task = cx.background_executor().spawn(async move {
            if stale() {
                return Err(SUPERSEDED.to_string());
            }
            let t0 = Instant::now();
            let img = match &src {
                WallSource::Image(i) => rasterise(i, w, h)?,
                WallSource::Ridges(t) => ridges_raster(t, w, h).ok_or("ridges: pixmap")?,
            };
            if stale() {
                return Err(SUPERSEDED.to_string());
            }
            let argb: Vec<i32> = img.pixels().map(|p| (u32::from(p.0[3]) << 24 | u32::from(p.0[0]) << 16 | u32::from(p.0[1]) << 8 | u32::from(p.0[2])) as i32).collect();
            drop(img);
            // Serialise setBitmap and re-check under the lock: an older set
            // that finishes converting late can't land over a newer one.
            let _guard = serial.lock().unwrap_or_else(|e| e.into_inner());
            if stale() {
                return Err(SUPERSEDED.to_string());
            }
            let ok = launcher_android_bridge::theme::set_system_wallpaper(&argb, w, h, which)?;
            log::info!("system wallpaper {log_key} (flags {which}) → {ok} in {:?}", t0.elapsed());
            Ok(ok)
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, _| match r {
                Ok(true) => {
                    if which == 1 {
                        v.bundles.wall.succeeded(&key, &v.paths.cache);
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
            });
        })
        .detach();
    }
}

const SUPERSEDED: &str = "superseded";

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
        Backdrop::Images(v) => Some(format!("{id}#{}@{w}x{h}", bg.min(v.len() - 1))),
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
    fails: Option<(String, u32)>,
    home_gen: Arc<AtomicU64>,
    lock_gen: Arc<AtomicU64>,
    serial: Arc<Mutex<()>>,
}

const WALL_RETRIES: u32 = 3;

const WALL_KEY_FILE: &str = "system-wallpaper.key";

impl WallSync {
    pub fn load(cache: &std::path::Path) -> Self {
        let want = std::fs::read_to_string(cache.join(WALL_KEY_FILE)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        WallSync { want, ..Default::default() }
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
/// `launcher_theme::ridges::ridges`).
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
        assert_eq!(wallpaper_key("x", &imgs(2), 1, 1080, 2400).as_deref(), Some("x#1@1080x2400"));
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
