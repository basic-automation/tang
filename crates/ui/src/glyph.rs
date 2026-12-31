//! Tang's stroke glyphs: Material-style outline icons drawn as paths on a
//! 24-unit grid (no assets), plus the round button's one-shot glyph moments
//! (Phase 3.7 O): [`glyph_moment`] draws a glyph mid-moment, `bump` being
//! `sin(π·p)` (out and back once) and `p` the moment's progress.

use crate::pen::{self, PathBuilder};
use gpui::{canvas, point, px, Pixels, Point, Rgba, Styled};

/// Default glyph size in the context menu (dp).
pub const GLYPH: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Open,
    Info,
    Uninstall,
    /// Uninstall updates (3.7 L): the trash with a counter-clockwise undo
    /// arrow in place of the lid handle.
    UninstallUpdates,
    Hide,
    Pause,
    Keyboard,
    Calendar,
    Alarm,
    Battery,
    Cloud,
    Sun,
    Rain,
    Snow,
    Fog,
    Storm,
    /// Actions tab.
    Bolt,
    /// Permissions tab.
    Shield,
    /// Network permission granted.
    Wifi,
    /// No Network permission.
    WifiOff,
    /// Sensors permission granted.
    Sensors,
    /// Sensors permission (sensors_off).
    SensorsOff,
    Camera,
    Mic,
    /// Location.
    Pin,
    /// Nearby devices (bluetooth rune).
    Nearby,
    /// Notifications.
    Bell,
    /// Contacts.
    Person,
    /// Widgets: a 2×2 grid of squares.
    Widgets,
    /// Media: filled play triangle.
    Play,
    /// Read aloud: a speaker with two sound waves.
    Speaker,
    /// Media: two filled pause bars.
    PauseBars,
    /// Media: skip to previous (bar + triangle pointing left).
    SkipPrev,
    /// Media: skip to next.
    SkipNext,
    /// Close (×).
    Close,
    /// Undo: a counter-clockwise arrow (head at the left, tail curling down right).
    Undo,
    /// Retry / refresh: a clockwise ring arrow.
    Retry,
    /// Share: three nodes joined by two lines.
    Share,
    /// Edit: a pencil.
    Edit,
    /// Done: a check mark.
    Check,
    /// Add: a plus.
    Plus,
    /// Crosshair (my_location): ring, four ticks, centre dot.
    Crosshair,
    /// Pan (open_with): four arrows pointing out from the centre.
    Pan,
    /// Warning: a triangle with a bang (safe mode).
    Warning,
    /// Search: a lens with a handle.
    Search,
    /// A page of lines: the Feed / reads (Lowdown v2 headline).
    Feed,
}

/// Bolt tab glyph moment: translation (grid units) at `bump`.
pub fn bolt_zap(bump: f32) -> (f32, f32) {
    (1.5 * bump, -1.5 * bump)
}

/// Shield tab glyph moment: (x, y) rotated 8°·bump about the shield's
/// bottom point (12, 22) on the 24 grid.
pub fn shield_nod(x: f32, y: f32, bump: f32) -> (f32, f32) {
    let (sn, cs) = (8f32.to_radians() * bump).sin_cos();
    let (dx, dy) = (x - 12.0, y - 22.0);
    (12.0 + dx * cs - dy * sn, 22.0 + dx * sn + dy * cs)
}

/// A Material-style outline icon drawn with strokes (no assets).
pub fn glyph(g: Glyph, color: Rgba) -> impl gpui::IntoElement {
    glyph_at(g, color, GLYPH)
}

/// [`glyph`] at `size` px.
pub fn glyph_at(g: Glyph, color: Rgba, size: f32) -> impl gpui::IntoElement {
    glyph_moment(g, color, size, 0.0, 1.0)
}

/// [`glyph_at`] mid-moment: `bump` in 0..=1 is the moment's offset
/// (`sin(π·p)`), `prog` its progress (the Hide slash redraws to `prog`).
/// At rest (`bump` 0, `prog` 1) every glyph has its usual geometry.
pub fn glyph_moment(g: Glyph, color: Rgba, size: f32, bump: f32, prog: f32) -> impl gpui::IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            // At rest: a cached sprite rasterized on the CPU (no GPU path,
            // so no full-screen path textures); mid-moment: GPU paths.
            let rest = bump == 0.0 && prog >= 1.0;
            if rest {
                let sf = window.scale_factor();
                let side = f32::from(b.size.width.min(b.size.height));
                let n = (side * sf).round().max(1.0) as u32;
                let key: pen::Key = (g as u64, n, 0, pen::color_bytes(color));
                let img = pen::cached(key, || {
                    let paths = glyph_paths(g, point(px(0.0), px(0.0)), px(n as f32 / 24.0), bump, prog);
                    pen::rasterize(&paths, n, n, color)
                });
                if let Some(img) = img {
                    let bounds = gpui::Bounds::new(b.origin, gpui::size(px(side), px(side)));
                    let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), img, 0, false);
                }
                return;
            }
            let s = b.size.width.min(b.size.height) / 24.0;
            for pb in glyph_paths(g, b.origin, s, bump, prog) {
                if let Ok(path) = pb.to_gpui().build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(size))
}

/// The glyph's paths in a box at `o` with `s` px per grid unit.
fn glyph_paths(g: Glyph, o: Point<Pixels>, s: Pixels, bump: f32, prog: f32) -> Vec<PathBuilder> {
    {
        {
            let p = |x: f32, y: f32| -> Point<Pixels> { point(o.x + s * x, o.y + s * y) };
            let w = s * 2.0;
            // Full circle centred (x, y), radius r, in 24-unit glyph space.
            let ring = |pb: &mut PathBuilder, x: f32, y: f32, r: f32| {
                pb.move_to(p(x, y - r));
                pb.arc_to(p(r, r) - o, px(0.), false, true, p(x, y + r));
                pb.arc_to(p(r, r) - o, px(0.), false, true, p(x, y - r));
            };
            let mut paths: Vec<PathBuilder> = Vec::new();
            match g {
                Glyph::Open => {
                    // open_in_new: box with an arrow out of the corner.
                    let mut bx = PathBuilder::stroke(w);
                    bx.move_to(p(11., 4.));
                    bx.line_to(p(4., 4.));
                    bx.line_to(p(4., 20.));
                    bx.line_to(p(20., 20.));
                    bx.line_to(p(20., 13.));
                    paths.push(bx);
                    let mut ar = PathBuilder::stroke(w);
                    // Moment: the arrow (head + shaft) darts out of the box.
                    let a = |x: f32, y: f32| p(x + 2.0 * bump, y - 2.0 * bump);
                    ar.move_to(a(14., 4.));
                    ar.line_to(a(20., 4.));
                    ar.line_to(a(20., 10.));
                    ar.move_to(a(20., 4.));
                    ar.line_to(a(11., 13.));
                    paths.push(ar);
                }
                Glyph::Info => {
                    let mut c = PathBuilder::stroke(w);
                    c.move_to(p(12., 3.));
                    c.arc_to(p(9., 9.) - o, px(0.), false, true, p(12., 21.));
                    c.arc_to(p(9., 9.) - o, px(0.), false, true, p(12., 3.));
                    paths.push(c);
                    let mut l = PathBuilder::stroke(w);
                    l.move_to(p(12., 11.));
                    l.line_to(p(12., 17.));
                    paths.push(l);
                    let mut d = PathBuilder::stroke(w * 1.2);
                    // Moment: the dot hops up.
                    d.move_to(p(12., 7.4 - 3.0 * bump));
                    d.line_to(p(12., 8.2 - 3.0 * bump));
                    paths.push(d);
                }
                Glyph::Uninstall => {
                    // Moment: the lid (line + handle) tips open about (4, 6).
                    let (sn, cs) = (-18f32.to_radians() * bump).sin_cos();
                    let l = |x: f32, y: f32| {
                        let (dx, dy) = (x - 4.0, y - 6.0);
                        p(4.0 + dx * cs - dy * sn, 6.0 + dx * sn + dy * cs)
                    };
                    let mut lid = PathBuilder::stroke(w);
                    lid.move_to(l(4., 6.));
                    lid.line_to(l(20., 6.));
                    lid.move_to(l(9., 6.));
                    lid.line_to(l(9.5, 3.5));
                    lid.line_to(l(14.5, 3.5));
                    lid.line_to(l(15., 6.));
                    paths.push(lid);
                    let mut body = PathBuilder::stroke(w);
                    body.move_to(p(6., 6.));
                    body.line_to(p(7., 20.));
                    body.line_to(p(17., 20.));
                    body.line_to(p(18., 6.));
                    body.move_to(p(10., 10.));
                    body.line_to(p(10., 16.));
                    body.move_to(p(14., 10.));
                    body.line_to(p(14., 16.));
                    paths.push(body);
                }
                Glyph::UninstallUpdates => {
                    // Moment: the undo arrow turns back a little about its centre (12, 3).
                    let (sn, cs) = (-30f32.to_radians() * bump).sin_cos();
                    let r = |x: f32, y: f32| {
                        let (dx, dy) = (x - 12.0, y - 3.5);
                        p(12.0 + dx * cs - dy * sn, 3.5 + dx * sn + dy * cs)
                    };
                    let mut lid = PathBuilder::stroke(w);
                    lid.move_to(p(4., 7.));
                    lid.line_to(p(20., 7.));
                    paths.push(lid);
                    // Undo: an arc over the lid, open at the left, arrowhead at its start.
                    let mut ar = PathBuilder::stroke(w);
                    ar.move_to(r(9.5, 4.5));
                    ar.line_to(r(11., 2.));
                    ar.line_to(r(14., 2.));
                    ar.line_to(r(15.5, 4.));
                    ar.move_to(r(9.5, 4.5));
                    ar.line_to(r(9.5, 2.));
                    ar.move_to(r(9.5, 4.5));
                    ar.line_to(r(12., 4.5));
                    paths.push(ar);
                    let mut body = PathBuilder::stroke(w);
                    body.move_to(p(6., 7.));
                    body.line_to(p(7., 20.));
                    body.line_to(p(17., 20.));
                    body.line_to(p(18., 7.));
                    body.move_to(p(10., 11.));
                    body.line_to(p(10., 16.));
                    body.move_to(p(14., 11.));
                    body.line_to(p(14., 16.));
                    paths.push(body);
                }
                Glyph::Calendar => {
                    let mut bx = PathBuilder::stroke(w);
                    bx.move_to(p(3., 5.));
                    bx.line_to(p(21., 5.));
                    bx.line_to(p(21., 21.));
                    bx.line_to(p(3., 21.));
                    bx.close();
                    bx.move_to(p(3., 10.));
                    bx.line_to(p(21., 10.));
                    bx.move_to(p(8., 3.));
                    bx.line_to(p(8., 7.));
                    bx.move_to(p(16., 3.));
                    bx.line_to(p(16., 7.));
                    paths.push(bx);
                }
                Glyph::Alarm => {
                    let mut c = PathBuilder::stroke(w);
                    c.move_to(p(12., 5.5));
                    c.arc_to(p(7.5, 7.5) - o, px(0.), false, true, p(12., 20.5));
                    c.arc_to(p(7.5, 7.5) - o, px(0.), false, true, p(12., 5.5));
                    paths.push(c);
                    let mut h = PathBuilder::stroke(w);
                    h.move_to(p(12., 9.));
                    h.line_to(p(12., 13.));
                    h.line_to(p(15., 15.));
                    h.move_to(p(4., 6.));
                    h.line_to(p(7., 3.5));
                    h.move_to(p(20., 6.));
                    h.line_to(p(17., 3.5));
                    paths.push(h);
                }
                Glyph::Battery => {
                    let mut b2 = PathBuilder::stroke(w);
                    b2.move_to(p(2., 7.));
                    b2.line_to(p(20., 7.));
                    b2.line_to(p(20., 17.));
                    b2.line_to(p(2., 17.));
                    b2.close();
                    b2.move_to(p(22., 10.));
                    b2.line_to(p(22., 14.));
                    b2.move_to(p(5., 10.));
                    b2.line_to(p(5., 14.));
                    b2.move_to(p(8., 10.));
                    b2.line_to(p(8., 14.));
                    paths.push(b2);
                }
                Glyph::Cloud | Glyph::Rain | Glyph::Snow | Glyph::Storm => {
                    // Cloud raised a little when something falls from it.
                    let lift = if matches!(g, Glyph::Cloud) { 0. } else { 3. };
                    let mut cl = PathBuilder::stroke(w);
                    cl.move_to(p(6., 18. - lift));
                    for (x, y) in [(3., 15.), (4., 11.), (8., 10.), (10., 6.), (15., 5.5), (18., 9.), (21., 12.), (20., 17.), (17., 18.)] {
                        cl.line_to(p(x, y - lift));
                    }
                    cl.close();
                    paths.push(cl);
                    let mut fall = PathBuilder::stroke(w);
                    match g {
                        Glyph::Rain => {
                            for x in [8., 12., 16.] {
                                fall.move_to(p(x, 18.));
                                fall.line_to(p(x - 1., 22.));
                            }
                        }
                        Glyph::Snow => {
                            for x in [8., 12., 16.] {
                                fall.move_to(p(x, 19.5));
                                fall.line_to(p(x, 20.5));
                            }
                        }
                        Glyph::Storm => {
                            fall.move_to(p(13., 16.));
                            fall.line_to(p(10., 20.));
                            fall.line_to(p(14., 20.));
                            fall.line_to(p(11., 23.));
                        }
                        _ => {}
                    }
                    paths.push(fall);
                }
                Glyph::Sun => {
                    let mut c = PathBuilder::stroke(w);
                    c.move_to(p(12., 7.5));
                    c.arc_to(p(4.5, 4.5) - o, px(0.), false, true, p(12., 16.5));
                    c.arc_to(p(4.5, 4.5) - o, px(0.), false, true, p(12., 7.5));
                    paths.push(c);
                    let mut r = PathBuilder::stroke(w);
                    for (a, b, c2, d) in [(12., 1.5, 12., 4.), (12., 20., 12., 22.5), (1.5, 12., 4., 12.), (20., 12., 22.5, 12.),
                                          (4.6, 4.6, 6.3, 6.3), (17.7, 17.7, 19.4, 19.4), (4.6, 19.4, 6.3, 17.7), (17.7, 6.3, 19.4, 4.6)] {
                        r.move_to(p(a, b));
                        r.line_to(p(c2, d));
                    }
                    paths.push(r);
                }
                Glyph::Fog => {
                    let mut f = PathBuilder::stroke(w);
                    for (y, a, b) in [(7., 4., 20.), (12., 2., 22.), (17., 5., 19.)] {
                        f.move_to(p(a, y));
                        f.line_to(p(b, y));
                    }
                    paths.push(f);
                }
                Glyph::Pause => {
                    // pause_circle: a ring with two bars (hourglass-free).
                    let mut c = PathBuilder::stroke(w);
                    c.move_to(p(12., 3.));
                    c.arc_to(p(9., 9.) - o, px(0.), false, true, p(12., 21.));
                    c.arc_to(p(9., 9.) - o, px(0.), false, true, p(12., 3.));
                    paths.push(c);
                    let mut bars = PathBuilder::stroke(w);
                    // Moment: the bars slide past each other.
                    bars.move_to(p(10., 9. + 2.0 * bump));
                    bars.line_to(p(10., 15. + 2.0 * bump));
                    bars.move_to(p(14., 9. - 2.0 * bump));
                    bars.line_to(p(14., 15. - 2.0 * bump));
                    paths.push(bars);
                }
                Glyph::Hide => {
                    // visibility_off: an eye with a slash. Moment: the eye
                    // blinks (opening 1 − 0.9·bump, pupil hidden below half
                    // open) and the slash redraws from its start to `prog`.
                    let open = 1.0 - 0.9 * bump;
                    let e = |x: f32, y: f32| p(x, 12.0 + (y - 12.0) * open);
                    let mut eye = PathBuilder::stroke(w);
                    eye.move_to(e(2., 12.));
                    eye.curve_to(e(22., 12.), e(12., 3.));
                    eye.curve_to(e(2., 12.), e(12., 21.));
                    paths.push(eye);
                    if open >= 0.5 {
                        let mut pupil = PathBuilder::stroke(w);
                        pupil.move_to(e(12., 9.));
                        pupil.arc_to(p(3., 3. * open) - o, px(0.), false, true, e(12., 15.));
                        pupil.arc_to(p(3., 3. * open) - o, px(0.), false, true, e(12., 9.));
                        paths.push(pupil);
                    }
                    let k = prog.clamp(0.0, 1.0);
                    if k > 0.0 {
                        let mut slash = PathBuilder::stroke(w);
                        slash.move_to(p(4., 3.));
                        slash.line_to(p(4. + 16. * k, 3. + 18. * k));
                        paths.push(slash);
                    }
                }
                Glyph::Play => {
                    let mut f = PathBuilder::fill();
                    f.move_to(p(8., 5.)); f.line_to(p(19., 12.)); f.line_to(p(8., 19.)); f.close();
                    paths.push(f);
                }
                Glyph::Speaker => {
                    let mut b = PathBuilder::stroke(w);
                    b.move_to(p(3.5, 9.)); b.line_to(p(7.5, 9.)); b.line_to(p(12., 4.5)); b.line_to(p(12., 19.5)); b.line_to(p(7.5, 15.)); b.line_to(p(3.5, 15.)); b.close();
                    paths.push(b);
                    for (x, r, bulge) in [(15., 3.25f32, 3.25f32), (17.25, 6.75, 6.)] {
                        let mut a = PathBuilder::stroke(w);
                        a.move_to(p(x, 12. - r)); a.curve_to(p(x, 12. + r), p(x + bulge, 12.));
                        paths.push(a);
                    }
                }
                Glyph::PauseBars => {
                    for x in [6.5f32, 13.5] {
                        let mut f = PathBuilder::fill();
                        f.move_to(p(x, 5.)); f.line_to(p(x + 4., 5.)); f.line_to(p(x + 4., 19.)); f.line_to(p(x, 19.)); f.close();
                        paths.push(f);
                    }
                }
                Glyph::SkipPrev | Glyph::SkipNext => {
                    let m = |x: f32| if g == Glyph::SkipNext { 24. - x } else { x };
                    let mut bar = PathBuilder::fill();
                    bar.move_to(p(m(6.), 6.)); bar.line_to(p(m(8.), 6.)); bar.line_to(p(m(8.), 18.)); bar.line_to(p(m(6.), 18.)); bar.close();
                    paths.push(bar);
                    let mut tri = PathBuilder::fill();
                    tri.move_to(p(m(9.5), 12.)); tri.line_to(p(m(18.), 6.)); tri.line_to(p(m(18.), 18.)); tri.close();
                    paths.push(tri);
                }
                Glyph::Crosshair => {
                    let mut c = PathBuilder::stroke(w);
                    ring(&mut c, 12., 12., 7.);
                    c.move_to(p(12., 1.)); c.line_to(p(12., 5.));
                    c.move_to(p(12., 19.)); c.line_to(p(12., 23.));
                    c.move_to(p(1., 12.)); c.line_to(p(5., 12.));
                    c.move_to(p(19., 12.)); c.line_to(p(23., 12.));
                    paths.push(c);
                    let mut d = PathBuilder::fill();
                    ring(&mut d, 12., 12., 2.5);
                    paths.push(d);
                }
                Glyph::Pan => {
                    let mut l = PathBuilder::stroke(w);
                    l.move_to(p(12., 3.)); l.line_to(p(12., 21.));
                    l.move_to(p(3., 12.)); l.line_to(p(21., 12.));
                    // Heads: a chevron at each end.
                    l.move_to(p(9., 6.)); l.line_to(p(12., 3.)); l.line_to(p(15., 6.));
                    l.move_to(p(9., 18.)); l.line_to(p(12., 21.)); l.line_to(p(15., 18.));
                    l.move_to(p(6., 9.)); l.line_to(p(3., 12.)); l.line_to(p(6., 15.));
                    l.move_to(p(18., 9.)); l.line_to(p(21., 12.)); l.line_to(p(18., 15.));
                    paths.push(l);
                }
                Glyph::Warning => {
                    let mut tri = PathBuilder::stroke(w);
                    tri.move_to(p(12., 3.)); tri.line_to(p(22., 20.)); tri.line_to(p(2., 20.)); tri.close();
                    tri.move_to(p(12., 9.)); tri.line_to(p(12., 14.));
                    paths.push(tri);
                    let mut d = PathBuilder::fill();
                    ring(&mut d, 12., 17., 1.2);
                    paths.push(d);
                }
                Glyph::Feed => {
                    let mut l = PathBuilder::stroke(w);
                    l.move_to(p(5., 4.)); l.line_to(p(19., 4.)); l.line_to(p(19., 20.)); l.line_to(p(5., 20.)); l.close();
                    for y in [9., 12.5, 16.] { l.move_to(p(8.5, y)); l.line_to(p(15.5, y)); }
                    paths.push(l);
                }
                Glyph::Search => {
                    let mut l = PathBuilder::stroke(w);
                    ring(&mut l, 10., 10., 6.);
                    l.move_to(p(14.5, 14.5)); l.line_to(p(20., 20.));
                    paths.push(l);
                }
                Glyph::Undo => {
                    // Moment: the arrow nudges left.
                    let dx = -2.0 * bump;
                    let q = |x: f32, y: f32| p(x + dx, y);
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(q(8., 5.)); a.line_to(q(4., 9.)); a.line_to(q(8., 13.));
                    a.move_to(q(4., 9.)); a.line_to(q(14., 9.));
                    // Quarter-circle-ish tail about (14, 15), r 6.
                    for (x, y) in [(17.0, 9.8), (19.2, 12.0), (20.0, 15.0), (19.2, 18.0), (17.0, 20.2)] {
                        a.line_to(q(x, y));
                    }
                    paths.push(a);
                }
                Glyph::Retry => {
                    // Ring r 7 about (12,12), open at the top right; head at the end.
                    let rot = 40f32.to_radians() * bump;
                    let g = |deg: f32| { let a = deg.to_radians() + rot; (12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin()) };
                    let pt = |deg: f32| { let (x, y) = g(deg); p(x, y) };
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(pt(-60.0));
                    let mut d = -60.0;
                    while d < 240.0 { d += 20.0; a.line_to(pt(d)); }
                    paths.push(a);
                    let (tx, ty) = g(-60.0);
                    let mut h = PathBuilder::stroke(w);
                    h.move_to(p(tx - 4.5, ty - 0.5)); h.line_to(p(tx, ty)); h.line_to(p(tx + 0.5, ty - 4.5));
                    paths.push(h);
                }
                Glyph::Share => {
                    let mut l = PathBuilder::stroke(w);
                    l.move_to(p(8., 11.)); l.line_to(p(16., 7.));
                    l.move_to(p(8., 13.)); l.line_to(p(16., 17.));
                    paths.push(l);
                    for (cx0, cy0) in [(18., 5.5), (6., 12.), (18., 18.5)] {
                        let mut c = PathBuilder::stroke(w);
                        let r = 2.5 + 0.5 * bump;
                        c.move_to(p(cx0 + r, cy0));
                        for k in 1..=16 { let a = k as f32 / 16.0 * std::f32::consts::TAU; c.line_to(p(cx0 + r * a.cos(), cy0 + r * a.sin())); }
                        paths.push(c);
                    }
                }
                Glyph::Edit => {
                    let dy = -1.5 * bump;
                    let q = |x: f32, y: f32| p(x, y + dy);
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(q(4., 20.)); a.line_to(q(5., 15.)); a.line_to(q(16., 4.)); a.line_to(q(20., 8.)); a.line_to(q(9., 19.)); a.line_to(q(4., 20.));
                    a.move_to(q(13.5, 6.5)); a.line_to(q(17.5, 10.5));
                    paths.push(a);
                }
                Glyph::Check => {
                    let k = 1.0 + 0.1 * bump;
                    let q = |x: f32, y: f32| p(12.0 + (x - 12.0) * k, 12.0 + (y - 12.0) * k);
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(q(5., 12.5)); a.line_to(q(10., 17.5)); a.line_to(q(19., 7.));
                    paths.push(a);
                }
                Glyph::Plus => {
                    let (sn, cs) = (90f32.to_radians() * bump).sin_cos();
                    let r = |x: f32, y: f32| { let (dx, dy) = (x - 12.0, y - 12.0); p(12.0 + dx * cs - dy * sn, 12.0 + dx * sn + dy * cs) };
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(r(12., 5.)); a.line_to(r(12., 19.));
                    a.move_to(r(5., 12.)); a.line_to(r(19., 12.));
                    paths.push(a);
                }
                Glyph::Close => {
                    let mut x = PathBuilder::stroke(w);
                    x.move_to(p(6., 6.)); x.line_to(p(18., 18.));
                    x.move_to(p(18., 6.)); x.line_to(p(6., 18.));
                    paths.push(x);
                }
                Glyph::Widgets => {
                    // Four squares; moment: each shrinks toward the centre.
                    let k = 1.0 - 0.4 * bump;
                    let q = |x: f32, y: f32| p(12.0 + (x - 12.0) * k, 12.0 + (y - 12.0) * k);
                    let mut a = PathBuilder::stroke(w);
                    for (x0, y0) in [(4., 4.), (14., 4.), (4., 14.), (14., 14.)] {
                        a.move_to(q(x0, y0));
                        a.line_to(q(x0 + 6., y0));
                        a.line_to(q(x0 + 6., y0 + 6.));
                        a.line_to(q(x0, y0 + 6.));
                        a.close();
                    }
                    paths.push(a);
                }
                Glyph::Keyboard => {
                    // keyboard: outlined body, two rows of keys, a space bar.
                    let mut body = PathBuilder::stroke(w);
                    body.move_to(p(4., 5.));
                    body.line_to(p(20., 5.));
                    body.line_to(p(22., 7.));
                    body.line_to(p(22., 17.));
                    body.line_to(p(20., 19.));
                    body.line_to(p(4., 19.));
                    body.line_to(p(2., 17.));
                    body.line_to(p(2., 7.));
                    body.close();
                    paths.push(body);
                    let mut keys = PathBuilder::stroke(w);
                    for y in [9.5, 12.5] {
                        for x in [6., 10., 14., 18.] {
                            keys.move_to(p(x - 0.6, y));
                            keys.line_to(p(x + 0.6, y));
                        }
                    }
                    keys.move_to(p(8., 16.));
                    keys.line_to(p(16., 16.));
                    paths.push(keys);
                }
                Glyph::Bolt => {
                    // Moment (tab switch): a zap, (+1.5, −1.5)·bump and back.
                    let (zx, zy) = bolt_zap(bump);
                    let p = |x: f32, y: f32| p(x + zx, y + zy);
                    let mut b = PathBuilder::stroke(w);
                    b.move_to(p(13., 2.));
                    b.line_to(p(5., 14.));
                    b.line_to(p(12., 14.));
                    b.line_to(p(11., 22.));
                    b.line_to(p(19., 10.));
                    b.line_to(p(12., 10.));
                    b.close();
                    paths.push(b);
                }
                Glyph::Shield => {
                    // Moment (tab switch): a nod, 8°·bump about the bottom
                    // point (12, 22); points rotate before the path is built.
                    let p = |x: f32, y: f32| {
                        let (rx, ry) = shield_nod(x, y, bump);
                        p(rx, ry)
                    };
                    let mut sh = PathBuilder::stroke(w);
                    sh.move_to(p(12., 2.));
                    sh.line_to(p(20., 5.));
                    sh.line_to(p(20., 11.));
                    sh.curve_to(p(12., 22.), p(20., 18.));
                    sh.curve_to(p(4., 11.), p(4., 18.));
                    sh.line_to(p(4., 5.));
                    sh.close();
                    paths.push(sh);
                }
                Glyph::WifiOff | Glyph::Wifi => {
                    // wifi_off: three arcs, a dot, and a slash.
                    let mut arcs = PathBuilder::stroke(w);
                    arcs.move_to(p(2., 9.));
                    arcs.curve_to(p(22., 9.), p(12., 0.));
                    arcs.move_to(p(5., 13.));
                    arcs.curve_to(p(19., 13.), p(12., 6.));
                    arcs.move_to(p(8.5, 16.5));
                    arcs.curve_to(p(15.5, 16.5), p(12., 13.));
                    paths.push(arcs);
                    let mut dot = PathBuilder::stroke(w * 1.4);
                    dot.move_to(p(12., 19.6));
                    dot.line_to(p(12., 20.4));
                    paths.push(dot);
                    if matches!(g, Glyph::WifiOff) {
                        let mut slash = PathBuilder::stroke(w);
                        slash.move_to(p(3., 3.));
                        slash.line_to(p(21., 21.));
                        paths.push(slash);
                    }
                }
                Glyph::SensorsOff | Glyph::Sensors => {
                    let mut a = PathBuilder::stroke(w);
                    ring(&mut a, 12., 12., 2.5);
                    a.move_to(p(7., 7.));
                    a.line_to(p(5., 9.5));
                    a.line_to(p(5., 14.5));
                    a.line_to(p(7., 17.));
                    a.move_to(p(17., 7.));
                    a.line_to(p(19., 9.5));
                    a.line_to(p(19., 14.5));
                    a.line_to(p(17., 17.));
                    if matches!(g, Glyph::SensorsOff) {
                        a.move_to(p(3., 3.));
                        a.line_to(p(21., 21.));
                    }
                    paths.push(a);
                }
                Glyph::Camera => {
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(p(3., 7.));
                    a.line_to(p(8., 7.));
                    a.line_to(p(9.5, 4.5));
                    a.line_to(p(14.5, 4.5));
                    a.line_to(p(16., 7.));
                    a.line_to(p(21., 7.));
                    a.line_to(p(21., 19.));
                    a.line_to(p(3., 19.));
                    a.close();
                    ring(&mut a, 12., 12.5, 3.6);
                    paths.push(a);
                }
                Glyph::Mic => {
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(p(9., 6.));
                    a.curve_to(p(15., 6.), p(12., 1.5));
                    a.line_to(p(15., 11.));
                    a.curve_to(p(9., 11.), p(12., 15.5));
                    a.close();
                    a.move_to(p(6., 11.));
                    a.curve_to(p(18., 11.), p(12., 21.));
                    a.move_to(p(12., 17.5));
                    a.line_to(p(12., 21.));
                    paths.push(a);
                }
                Glyph::Pin => {
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(p(12., 21.));
                    a.line_to(p(6.5, 13.5));
                    a.curve_to(p(17.5, 13.5), p(12., 0.));
                    a.close();
                    ring(&mut a, 12., 9.5, 2.4);
                    paths.push(a);
                }
                Glyph::Nearby => {
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(p(6.5, 7.5));
                    a.line_to(p(17., 16.5));
                    a.line_to(p(12., 21.));
                    a.line_to(p(12., 3.));
                    a.line_to(p(17., 7.5));
                    a.line_to(p(6.5, 16.5));
                    paths.push(a);
                }
                Glyph::Bell => {
                    let mut a = PathBuilder::stroke(w);
                    a.move_to(p(4., 18.));
                    a.line_to(p(6., 16.));
                    a.line_to(p(6., 11.));
                    a.curve_to(p(18., 11.), p(12., 1.));
                    a.line_to(p(18., 16.));
                    a.line_to(p(20., 18.));
                    a.close();
                    a.move_to(p(10., 21.));
                    a.line_to(p(14., 21.));
                    paths.push(a);
                }
                Glyph::Person => {
                    let mut a = PathBuilder::stroke(w);
                    ring(&mut a, 12., 8., 4.);
                    a.move_to(p(4., 21.));
                    a.curve_to(p(20., 21.), p(12., 9.));
                    paths.push(a);
                }
            }
            paths
        }
    }
}
