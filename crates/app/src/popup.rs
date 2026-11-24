//! The long-press popup: Pixel Launcher's app-popup layout (header, Open,
//! shortcut rows, divider, round system-action buttons) in Tang's retro
//! style (2px text outline, hard accent offset shadow, muted fills). Built
//! from tang-ui primitives; the pieces tang-ui lacks (28px popup card, round
//! icon button, notch) live here.

use std::time::{Duration, Instant};

use gpui::{canvas, div, point, px, Div, ParentElement, PathBuilder, Pixels, Point, Rgba, Styled};
use launcher_theme::{Rgb, Theme};
use tang_ui::{c, ca, hard_shadow};

pub const OPEN: Duration = Duration::from_millis(180);
pub const CLOSE: Duration = Duration::from_millis(100);
pub const RADIUS: f32 = 20.0;
pub const BORDER: f32 = 2.0;
pub const SHADOW: f32 = 4.0;
pub const HEADER_H: f32 = 24.0;
pub const ROW_H: f32 = 40.0;
pub const SHORTCUT_ICON: f32 = 24.0;
/// Round system-action button.
pub const BUTTON: f32 = 36.0;
pub const GLYPH: f32 = 18.0;
pub const PAD: f32 = 8.0;
/// Gap between the pressed row and the card.
pub const GAP: f32 = 10.0;
pub const NOTCH: f32 = 8.0;
/// Icon tab bar (design `popup_v2`, "tabs2"): a `muted` pill the card's
/// width less 16 dp each side; the selected segment, inset `TAB_INSET`, is
/// filled with the text colour and its glyph drawn in `bg`. Hits are 48 dp tall.
pub const TABS_H: f32 = 32.0;
pub const TAB_INSET: f32 = 4.0;
pub const TAB_GLYPH: f32 = 18.0;
/// Gap between the tab bar and the list (design TABS 34 = bar + gap; 32 + 4 here).
pub const TABS_GAP: f32 = 4.0;
/// Card-edge inset of the tab bar, row content and footer text (design 14 → 16).
pub const INSET: f32 = 16.0;
/// Permission row glyph (design 20/24 scale).
pub const PERM_GLYPH: f32 = 20.0;
/// Permissions tab footer ("Tap a switch → its system page.").
pub const FOOTER_H: f32 = 24.0;
pub const FOOTER_TEXT: &str = "Tap a switch \u{2192} its system page.";
/// Permission state switch (design `toggle`: 36×20 track; knob 14 → 16 per size rule, 2 dp inset).
pub const SWITCH_W: f32 = 36.0;
pub const SWITCH_H: f32 = 20.0;
pub const KNOB: f32 = 16.0;
pub const MAX_W: f32 = 256.0;
/// Scrim alpha at full open.
pub const SCRIM: f32 = 0.40;

/// Card height for placement: header, rows (Open + shortcuts), divider, buttons.
pub fn height(rows: usize) -> f32 {
    // header, rows, divider (+ its PAD margins), the button row's PAD/2 top padding, buttons, bottom PAD, border.
    PAD + HEADER_H + rows as f32 * ROW_H + 1.0 + PAD + PAD / 2.0 + BUTTON + PAD + 2.0 * BORDER
}

/// Card height of the Permissions tab with `rows` permission rows.
pub fn perms_height(rows: usize) -> f32 {
    PAD + HEADER_H + TABS_H + TABS_GAP + rows.max(1) as f32 * ROW_H + FOOTER_H + PAD + 2.0 * BORDER
}

/// Card height for either tab: the taller one, so switching tabs never moves the card.
pub fn tabbed_height(action_rows: usize, perm_rows: usize) -> f32 {
    (height(action_rows) + TABS_H + TABS_GAP).max(perms_height(perm_rows))
}

/// Read-only state switch: `accent` track with the knob right when on,
/// `muted` track with a `text_dim` knob left when off.
/// Network / Sensors use the slashed variant only when not granted.
pub fn perm_glyph(p: launcher_core::Perm, granted: bool) -> Glyph {
    use launcher_core::Perm;
    match p {
        Perm::Network if granted => Glyph::Wifi,
        Perm::Network => Glyph::WifiOff,
        Perm::Sensors if granted => Glyph::Sensors,
        Perm::Sensors => Glyph::SensorsOff,
        Perm::Camera => Glyph::Camera,
        Perm::Microphone => Glyph::Mic,
        Perm::Location => Glyph::Pin,
        Perm::Nearby => Glyph::Nearby,
        Perm::Notifications => Glyph::Bell,
        Perm::Contacts => Glyph::Person,
    }
}

pub fn switch(t: &Theme, on: bool) -> Div {
    let inset = (SWITCH_H - KNOB) / 2.0;
    let knob = div()
        .absolute()
        .top(px(inset))
        .left(px(if on { SWITCH_W - KNOB - inset } else { inset }))
        .size(px(KNOB))
        .rounded(px(KNOB))
        .bg(c(if on { t.surface() } else { t.text_dim() }));
    div()
        .relative()
        .flex_none()
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .rounded(px(SWITCH_H))
        .bg(c(if on { t.accent() } else { muted(t) }))
        .child(knob)
}

pub fn muted(t: &Theme) -> Rgb {
    t.palette.muted.to_rgb_in(launcher_theme::output_gamut())
}

/// Tang card at the popup's `RADIUS`: surface fill, `BORDER` text outline,
/// hard (no-blur) accent shadow offset (`SHADOW`, `SHADOW`).
pub fn card(t: &Theme) -> Div {
    div()
        .rounded(px(RADIUS))
        .bg(c(t.surface()))
        .border(px(BORDER))
        .border_color(c(t.text()))
        .shadow(hard_shadow(t.accent(), SHADOW, SHADOW))
}

/// Round action button: muted fill tinted ~15% toward text, no outline.
pub fn round_button(t: &Theme) -> Div {
    div()
        .size(px(BUTTON))
        .flex_none()
        .rounded(px(BUTTON))
        .bg(c(muted(t)))
        .flex()
        .items_center()
        .justify_center()
}

/// Subtle text-coloured tint (~15%) laid over a muted fill.
pub fn tint(t: &Theme) -> Rgba {
    ca(t.text(), 0x26)
}

/// Header text: small caps look (uppercase, hair-spaced letters).
pub fn small_caps(s: &str) -> String {
    let up: Vec<String> = s.chars().map(|ch| ch.to_uppercase().to_string()).collect();
    up.join("\u{200A}")
}

/// Small triangle pointing at the pressed row: `down` when the card is above it.
pub fn notch(fill: Rgba, outline: Rgba, down: bool) -> impl gpui::IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (o, w, h) = (b.origin, b.size.width, b.size.height);
            let p = |x: Pixels, y: Pixels| -> Point<Pixels> { point(o.x + x, o.y + y) };
            let (base, tip) = if down { (px(0.), h) } else { (h, px(0.)) };
            let mut f = PathBuilder::fill();
            f.move_to(p(px(0.), base));
            f.line_to(p(w / 2., tip));
            f.line_to(p(w, base));
            f.close();
            if let Ok(path) = f.build() {
                window.paint_path(path, fill);
            }
            let mut s = PathBuilder::stroke(px(BORDER));
            s.move_to(p(px(0.), base));
            s.line_to(p(w / 2., tip));
            s.line_to(p(w, base));
            if let Ok(path) = s.build() {
                window.paint_path(path, outline);
            }
        },
    )
    .w(px(NOTCH * 2.0))
    .h(px(NOTCH))
}

/// Open/close progress in 0..=1 (1 = fully open) and whether it is still moving.
/// Animator duration scale (0 = reduce motion), set by the view on resume.
pub static ANIM_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub fn anim_scale() -> f32 {
    f32::from_bits(ANIM_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn progress(opened: Instant, closing: Option<Instant>) -> (f32, bool) {
    let k = anim_scale();
    if k <= 0.0 {
        // Reduce motion: jump to the end state.
        return (if closing.is_some() { 0.0 } else { 1.0 }, false);
    }
    let (opened, closing) = (stretch(opened, k), closing.map(|c| stretch(c, k)));
    match closing {
        Some(at) => {
            let t = (at.elapsed().as_secs_f32() / CLOSE.as_secs_f32()).min(1.0);
            // Emphasized accelerate: slow start, quick exit.
            let from = open_curve(opened, at);
            (from * (1.0 - t * t), t < 1.0)
        }
        None => {
            let t = (opened.elapsed().as_secs_f32() / OPEN.as_secs_f32()).min(1.0);
            (decelerate(t), t < 1.0)
        }
    }
}

fn open_curve(opened: Instant, at: Instant) -> f32 {
    decelerate((at.saturating_duration_since(opened).as_secs_f32() / OPEN.as_secs_f32()).min(1.0))
}

/// Approximation of M3 emphasized-decelerate (cubic-bezier(0.05, 0.7, 0.1, 1)).
fn decelerate(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(4)
}

#[derive(Clone, Copy)]
pub enum Glyph {
    Open,
    Info,
    Uninstall,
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
}


/// Glyph for a glance / forecast weather kind.
pub fn weather_glyph(g: launcher_core::glance::WeatherGlyph) -> Glyph {
    use launcher_core::glance::WeatherGlyph as W;
    match g {
        W::Clear => Glyph::Sun,
        W::Cloud => Glyph::Cloud,
        W::Rain => Glyph::Rain,
        W::Snow => Glyph::Snow,
        W::Fog => Glyph::Fog,
        W::Storm => Glyph::Storm,
    }
}

/// A Material-style outline icon drawn with strokes (no assets).
pub fn glyph(g: Glyph, color: Rgba) -> impl gpui::IntoElement {
    glyph_at(g, color, GLYPH)
}

/// [`glyph`] at `size` px.
pub fn glyph_at(g: Glyph, color: Rgba, size: f32) -> impl gpui::IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let s = b.size.width.min(b.size.height) / 24.0;
            let o = b.origin;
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
                    ar.move_to(p(14., 4.));
                    ar.line_to(p(20., 4.));
                    ar.line_to(p(20., 10.));
                    ar.move_to(p(20., 4.));
                    ar.line_to(p(11., 13.));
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
                    d.move_to(p(12., 7.4));
                    d.line_to(p(12., 8.2));
                    paths.push(d);
                }
                Glyph::Uninstall => {
                    let mut lid = PathBuilder::stroke(w);
                    lid.move_to(p(4., 6.));
                    lid.line_to(p(20., 6.));
                    lid.move_to(p(9., 6.));
                    lid.line_to(p(9.5, 3.5));
                    lid.line_to(p(14.5, 3.5));
                    lid.line_to(p(15., 6.));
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
                    bars.move_to(p(10., 9.));
                    bars.line_to(p(10., 15.));
                    bars.move_to(p(14., 9.));
                    bars.line_to(p(14., 15.));
                    paths.push(bars);
                }
                Glyph::Hide => {
                    // visibility_off: an eye with a slash.
                    let mut eye = PathBuilder::stroke(w);
                    eye.move_to(p(2., 12.));
                    eye.curve_to(p(22., 12.), p(12., 3.));
                    eye.curve_to(p(2., 12.), p(12., 21.));
                    paths.push(eye);
                    let mut pupil = PathBuilder::stroke(w);
                    pupil.move_to(p(12., 9.));
                    pupil.arc_to(p(3., 3.) - o, px(0.), false, true, p(12., 15.));
                    pupil.arc_to(p(3., 3.) - o, px(0.), false, true, p(12., 9.));
                    paths.push(pupil);
                    let mut slash = PathBuilder::stroke(w);
                    slash.move_to(p(4., 3.));
                    slash.line_to(p(20., 21.));
                    paths.push(slash);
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
            for pb in paths {
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(size))
}

/// Shift a start time so elapsed time runs `1/k` as fast (duration scale k).
fn stretch(at: Instant, k: f32) -> Instant {
    if (k - 1.0).abs() < 1e-3 {
        return at;
    }
    let e = at.elapsed().as_secs_f32();
    Instant::now() - std::time::Duration::from_secs_f32(e / k)
}
