//! Glyph paths that can be drawn two ways (perf, Phase 8):
//!
//! - **At rest** they are rasterized once on the CPU (tiny-skia) into a
//!   cached BGRA image and painted as a sprite. No GPU path is drawn, so
//!   GPUI never allocates its full-screen path intermediate + 4x MSAA
//!   textures (~52 MB on the 10a) for a screen of still icons.
//! - **Mid-moment** (a glyph animating) they replay into `gpui::PathBuilder`
//!   as before.
//!
//! [`PathBuilder`] mirrors the subset of `gpui::PathBuilder` the glyph code
//! uses, so the geometry code is unchanged. Styles match lyon's defaults
//! (what GPUI tessellates with): butt caps, miter joins (limit 4), even-odd
//! fill.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{point, Pixels, Point, RenderImage, Rgba};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmd {
    Move(f32, f32),
    Line(f32, f32),
    /// Quadratic: control, to.
    Quad(f32, f32, f32, f32),
    /// SVG arc: radii, x rotation (radians), large, sweep, to.
    Arc(f32, f32, f32, bool, bool, f32, f32),
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PathBuilder {
    /// `Some(width)` = stroke, `None` = fill.
    stroke: Option<f32>,
    cmds: Vec<Cmd>,
}

impl PathBuilder {
    pub fn stroke(width: Pixels) -> Self {
        Self { stroke: Some(f32::from(width)), cmds: vec![] }
    }
    pub fn fill() -> Self {
        Self { stroke: None, cmds: vec![] }
    }
    pub fn move_to(&mut self, p: Point<Pixels>) {
        self.cmds.push(Cmd::Move(f32::from(p.x), f32::from(p.y)));
    }
    pub fn line_to(&mut self, p: Point<Pixels>) {
        self.cmds.push(Cmd::Line(f32::from(p.x), f32::from(p.y)));
    }
    /// Quadratic curve (same argument order as `gpui::PathBuilder::curve_to`).
    pub fn curve_to(&mut self, to: Point<Pixels>, ctrl: Point<Pixels>) {
        self.cmds.push(Cmd::Quad(f32::from(ctrl.x), f32::from(ctrl.y), f32::from(to.x), f32::from(to.y)));
    }
    pub fn arc_to(&mut self, radii: Point<Pixels>, x_rotation: Pixels, large_arc: bool, sweep: bool, to: Point<Pixels>) {
        self.cmds.push(Cmd::Arc(f32::from(radii.x), f32::from(radii.y), f32::from(x_rotation), large_arc, sweep, f32::from(to.x), f32::from(to.y)));
    }
    pub fn close(&mut self) {
        self.cmds.push(Cmd::Close);
    }

    /// The same path for GPUI's GPU renderer (moments).
    pub fn to_gpui(&self) -> gpui::PathBuilder {
        let mut pb = match self.stroke {
            Some(w) => gpui::PathBuilder::stroke(gpui::px(w)),
            None => gpui::PathBuilder::fill(),
        };
        let pt = |x: f32, y: f32| point(gpui::px(x), gpui::px(y));
        for c in &self.cmds {
            match *c {
                Cmd::Move(x, y) => pb.move_to(pt(x, y)),
                Cmd::Line(x, y) => pb.line_to(pt(x, y)),
                Cmd::Quad(cx, cy, x, y) => pb.curve_to(pt(x, y), pt(cx, cy)),
                Cmd::Arc(rx, ry, rot, large, sweep, x, y) => pb.arc_to(pt(rx, ry), gpui::px(rot), large, sweep, pt(x, y)),
                Cmd::Close => pb.close(),
            }
        }
        pb
    }

    /// Draw onto `pm`, coordinates already in pixmap pixels.
    fn raster(&self, pm: &mut tiny_skia::Pixmap, paint: &tiny_skia::Paint) {
        let mut b = tiny_skia::PathBuilder::new();
        let mut cur = (0.0f32, 0.0f32);
        for c in &self.cmds {
            match *c {
                Cmd::Move(x, y) => {
                    b.move_to(x, y);
                    cur = (x, y);
                }
                Cmd::Line(x, y) => {
                    b.line_to(x, y);
                    cur = (x, y);
                }
                Cmd::Quad(cx, cy, x, y) => {
                    b.quad_to(cx, cy, x, y);
                    cur = (x, y);
                }
                Cmd::Arc(rx, ry, rot, large, sweep, x, y) => {
                    let arc = lyon_geom::SvgArc {
                        from: lyon_geom::point(cur.0, cur.1),
                        to: lyon_geom::point(x, y),
                        radii: lyon_geom::vector(rx, ry),
                        x_rotation: lyon_geom::Angle::radians(rot),
                        flags: lyon_geom::ArcFlags { large_arc: large, sweep },
                    };
                    if arc.is_straight_line() {
                        b.line_to(x, y);
                    } else {
                        arc.for_each_cubic_bezier(&mut |c: &lyon_geom::CubicBezierSegment<f32>| {
                            b.cubic_to(c.ctrl1.x, c.ctrl1.y, c.ctrl2.x, c.ctrl2.y, c.to.x, c.to.y);
                        });
                    }
                    cur = (x, y);
                }
                Cmd::Close => b.close(),
            }
        }
        let Some(path) = b.finish() else { return };
        let t = tiny_skia::Transform::identity();
        match self.stroke {
            Some(w) => {
                let stroke = tiny_skia::Stroke { width: w, miter_limit: 4.0, line_cap: tiny_skia::LineCap::Butt, line_join: tiny_skia::LineJoin::Miter, dash: None };
                pm.stroke_path(&path, paint, &stroke, t, None);
            }
            None => pm.fill_path(&path, paint, tiny_skia::FillRule::EvenOdd, t, None),
        }
    }
}

/// Rasterize `paths` (built in a `w`×`h` px box at origin 0) in `color`:
/// a premultiplied BGRA image, as GPUI's sprites expect.
pub fn rasterize(paths: &[PathBuilder], w: u32, h: u32, color: Rgba) -> Option<Arc<RenderImage>> {
    let mut pm = tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8((color.r * 255.0).round() as u8, (color.g * 255.0).round() as u8, (color.b * 255.0).round() as u8, (color.a * 255.0).round() as u8);
    paint.anti_alias = true;
    for p in paths {
        p.raster(&mut pm, &paint);
    }
    // tiny-skia: premultiplied RGBA. GPUI sprites: BGRA (premultiplied).
    let mut data = pm.take();
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(w.max(1), h.max(1), data)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

/// Cache key: which glyph (any hashable id), pixel size, colour bytes.
pub type Key = (u64, u32, u32, [u8; 4]);

thread_local! {
    static CACHE: std::cell::RefCell<HashMap<Key, Arc<RenderImage>>> = std::cell::RefCell::new(HashMap::new());
}

/// Most cached glyph images kept; past it the cache starts over (themes
/// and sizes change rarely, so it refills with what's on screen).
const CACHE_MAX: usize = 512;

/// Cached image for `key`, rasterizing with `build` on a miss.
pub fn cached(key: Key, build: impl FnOnce() -> Option<Arc<RenderImage>>) -> Option<Arc<RenderImage>> {
    CACHE.with(|c| {
        if let Some(img) = c.borrow().get(&key) {
            return Some(img.clone());
        }
        let img = build()?;
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(key, img.clone());
        Some(img)
    })
}

/// Paint a cached sprite filling `b` (logical px): `build(w, h, sf)` makes
/// the paths in device pixels (a `w`×`h` px box at origin 0, `sf` device px
/// per logical px) on a cache miss. `id` names the drawing (with its
/// variant), e.g. `hash("chevron-up")`.
pub fn paint_cached(window: &mut gpui::Window, b: gpui::Bounds<Pixels>, id: u64, color: Rgba, build: impl FnOnce(f32, f32, f32) -> Vec<PathBuilder>) {
    let sf = window.scale_factor();
    let (lw, lh) = (f32::from(b.size.width), f32::from(b.size.height));
    let (w, h) = ((lw * sf).round().max(1.0) as u32, (lh * sf).round().max(1.0) as u32);
    let img = cached((id, w, h, color_bytes(color)), || rasterize(&build(w as f32, h as f32, sf), w, h, color));
    if let Some(img) = img {
        let _ = window.paint_image(b, b, gpui::Corners::default(), img, 0, false);
    }
}

/// Stable id for [`paint_cached`] from a name.
pub fn id(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    h.finish() | (1 << 63)
}

pub fn color_bytes(c: Rgba) -> [u8; 4] {
    [c.r, c.g, c.b, c.a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn rasterizes_a_ring_and_a_line() {
        let mut ring = PathBuilder::stroke(px(4.0));
        ring.move_to(point(px(24.0), px(8.0)));
        ring.arc_to(point(px(16.0), px(16.0)), px(0.0), false, true, point(px(24.0), px(40.0)));
        ring.arc_to(point(px(16.0), px(16.0)), px(0.0), false, true, point(px(24.0), px(8.0)));
        let img = rasterize(&[ring], 48, 48, Rgba { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }).unwrap();
        let px_at = |x: usize, y: usize| { let b = img.as_bytes(0).unwrap(); let i = (y * 48 + x) * 4; [b[i], b[i + 1], b[i + 2], b[i + 3]] };
        // On the ring (left edge at x = 8): opaque red, stored BGRA.
        assert_eq!(px_at(8, 24), [0, 0, 255, 255]);
        // Centre: empty.
        assert_eq!(px_at(24, 24)[3], 0);
    }

    #[test]
    fn gpui_replay_keeps_style() {
        let mut f = PathBuilder::fill();
        f.move_to(point(px(0.0), px(0.0)));
        f.line_to(point(px(10.0), px(0.0)));
        f.line_to(point(px(0.0), px(10.0)));
        f.close();
        assert!(f.to_gpui().build().is_ok());
    }
}
