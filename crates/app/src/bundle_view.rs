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
    /// Key that failed to load; don't retry every frame.
    failed: Option<BackdropKey>,
}

impl Bundles {
    pub fn load(themes_dir: &std::path::Path) -> Self {
        let (list, errs) = bundle::list(Some(themes_dir));
        for e in errs {
            log::error!("theme bundle skipped: {e}");
        }
        log::info!("theme bundles: {}", list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>().join(", "));
        Bundles { list, backdrop: None, failed: None }
    }
}

/// Cover-crop `src` to `w`×`h` (centre), BGRA for gpui, P3-encoded if needed.
fn cover(src: image::DynamicImage, w: u32, h: u32) -> Option<Arc<RenderImage>> {
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let k = (w as f32 / sw).max(h as f32 / sh);
    let (cw, ch) = ((w as f32 / k).round() as u32, (h as f32 / k).round() as u32);
    let (cx, cy) = (((sw as u32).saturating_sub(cw)) / 2, ((sh as u32).saturating_sub(ch)) / 2);
    let cropped = src.crop_imm(cx, cy, cw.min(sw as u32), ch.min(sh as u32));
    let mut rgba = image::imageops::resize(&cropped.to_rgba8(), w, h, image::imageops::FilterType::Triangle);
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    if launcher_theme::output_gamut() == Gamut::DisplayP3 {
        launcher_theme::srgb8_to_p3_in_place(&mut rgba, true);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(rgba)])))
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
        self.layout.default_workspace()
    }

    /// Id of the bundle in effect: the current workspace's, else config's.
    pub(super) fn bundle_id(&self) -> String {
        self.layout.workspace_theme(self.current_ws(), &self.config.theme).to_string()
    }

    pub(super) fn active_bundle(&self) -> &Bundle {
        bundle::resolve(&self.bundles.list, &self.bundle_id(), &self.config.theme)
    }

    fn bundle_bg(&self, id: &str) -> usize {
        self.state.bundle_bg.get(id).copied().unwrap_or(0) as usize
    }

    /// Wallpaper (auto) is in effect: colours come from the system wallpaper.
    pub(super) fn bundle_is_wallpaper(&self) -> bool {
        bundle::uses_palette_mode(self.active_bundle())
    }

    /// Make the active bundle's colours current (one frame: the next render
    /// reads them). Wallpaper (auto) regenerates from the system palette.
    pub(super) fn apply_bundle(&mut self) {
        if self.bundle_is_wallpaper() {
            self.wallpaper_key = None;
            self.refresh_wallpaper();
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
        if self.config.theme == id {
            return;
        }
        self.config.theme = id.to_string();
        if let Err(e) = self.config.save(&self.paths.config) {
            log::error!("config.toml: {e}");
        }
        self.config_mtime = crate::persist::mtime(&self.paths.config);
        self.apply_bundle();
        self.rebuild(false);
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

    /// The bundle's wallpaper behind everything (Wallpaper (auto) = none: the
    /// window is transparent over the system wallpaper).
    pub(super) fn backdrop_view(&mut self, vw: f32, vh: f32, scale: f32, _cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = self.active_bundle().clone();
        match &b.backdrop {
            Backdrop::System => None,
            Backdrop::Generated => {
                let t = self.themes.active().clone();
                Some(ridges_view(t).absolute().inset_0().into_any_element())
            }
            Backdrop::Images(_) => {
                let i = self.bundle_bg(&b.id);
                let (w, h) = ((vw * scale).round() as u32, (vh * scale).round() as u32);
                let key = (b.id.clone(), i, w, h);
                if self.bundles.backdrop.as_ref().map(|(k, _)| k) != Some(&key) && self.bundles.failed.as_ref() != Some(&key) {
                    let t0 = Instant::now();
                    let bg = b.background(i)?;
                    let img = read(&bg.image).and_then(|bytes| image::load_from_memory(&bytes).map_err(|e| e.to_string()));
                    match img.ok().and_then(|im| cover(im, w, h)) {
                        Some(r) => {
                            log::info!("backdrop {} #{i} decoded at {w}x{h} in {:?}", b.id, t0.elapsed());
                            self.bundles.backdrop = Some((key, r));
                        }
                        None => {
                            log::error!("backdrop {} #{i}: could not load", b.id);
                            self.bundles.failed = Some(key);
                            return Some(ridges_view(self.themes.active().clone()).absolute().inset_0().into_any_element());
                        }
                    }
                }
                let (_, r) = self.bundles.backdrop.as_ref()?;
                Some(div().absolute().inset_0().child(img(r.clone()).size_full()).into_any_element())
            }
        }
    }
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
