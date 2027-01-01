//! The v2 materials, for shared pieces that don't know where they are drawn.
//!
//! A page is **paper**: one taut sheet that buttons push up and fields press
//! into. A menu or sheet over it is **glass**. Cards, buttons, switches and
//! fields ask for a [`piece`]; at paint it takes the material of whatever it
//! lies on ([`begin`] is painted first by each page, sheet and menu), and its
//! shape goes to the renderer. Off ([`on`] false): callers draw the flat look.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{canvas, div, px, AnyElement, IntoElement, Styled};

/// Glass: x, y, w, h, radius (negative: floating), kind. See `emboss_proto::update`.
pub type Glass = Rc<RefCell<Vec<[f32; 6]>>>;
/// Paper: x, y, w, h, radius (negative: a well), clip top, clip bottom, squeeze.
pub type Paper = Rc<RefCell<Vec<[f32; 8]>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Paper,
    /// The app drawer's sheet: paper with its own list of shapes.
    Drawer,
    Glass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Stands out of its surface: a button, a card.
    Raised,
    /// Pressed into it: a field, a switch's track.
    Well,
    /// The selected segment, riding in a well (4 dp in from its walls).
    Pill,
}

/// Marks a raised piece that turns into a well when it lies on a raised card
/// (the sheet can't be pushed up twice); see [`settle`].
const AUTO: f32 = -1.0;

thread_local! {
    static SINKS: RefCell<Option<Sinks>> = const { RefCell::new(None) };
    static SURFACE: Cell<Surface> = const { Cell::new(Surface::Paper) };
    static LEVEL: Cell<f32> = const { Cell::new(1.0) };
}

/// Where the shapes go, and the border colour (h, s, l) of the quad at which
/// the renderer draws the floating glass.
#[derive(Clone)]
pub struct Sinks {
    pub glass: Glass,
    pub paper: Paper,
    pub drawer: Paper,
    pub mark: [f32; 3],
}

/// Set once a frame by the view; `None` = the flat look.
pub fn install(sinks: Option<Sinks>) {
    SINKS.with(|s| *s.borrow_mut() = sinks);
}

/// The glass goes over everything painted before this. Window-sized, so it
/// sorts after all it covers (the renderer orders by overlap); never drawn.
fn paint_mark([h, s, l]: [f32; 3], window: &mut gpui::Window) {
    let b = gpui::Bounds { origin: gpui::point(px(0.0), px(0.0)), size: window.viewport_size() };
    window.paint_quad(gpui::quad(b, px(0.0), gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }, px(1.0), gpui::Hsla { h, s, l, a: 0.004 }, gpui::BorderStyle::Solid));
}
pub fn on() -> bool {
    SINKS.with(|s| s.borrow().is_some())
}

/// What is painted after this lies on `surface`; `level` 0..1: how far its
/// pieces have grown in.
pub fn begin(surface: Surface, level: f32) -> AnyElement {
    canvas(|_, _, _| {}, move |_, _, _, _| {
        SURFACE.with(|s| s.set(surface));
        LEVEL.with(|l| l.set(level.clamp(0.0, 1.0)));
    })
    .absolute()
    .size_0()
    .into_any_element()
}

/// What is painted after this lies on `surface`; the level stays.
pub fn on_surface(surface: Surface) -> AnyElement {
    canvas(|_, _, _| {}, move |_, _, _, _| SURFACE.with(|s| s.set(surface))).absolute().size_0().into_any_element()
}

/// Only the level of what is painted after this.
pub fn level(level: f32) -> AnyElement {
    canvas(|_, _, _| {}, move |_, _, _, _| LEVEL.with(|l| l.set(level.clamp(0.0, 1.0)))).absolute().size_0().into_any_element()
}

/// A rect scaled about its centre.
fn grown([x, y, w, h]: [f32; 4], a: f32) -> [f32; 4] {
    [x + w * (1.0 - a) / 2.0, y + h * (1.0 - a) / 2.0, w * a, h * a]
}

/// The shape under an element's content: add it as the first child of a
/// `relative` / `absolute` box. Nothing when v2 is off.
pub fn piece(r: f32, kind: Kind) -> AnyElement {
    let Some(Sinks { glass, paper, drawer, .. }) = SINKS.with(|s| s.borrow().clone()) else { return div().absolute().size_0().into_any_element() };
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let mask = window.content_mask().bounds;
        let m = b.intersect(&mask);
        if f32::from(m.size.width) <= 2.0 || f32::from(m.size.height) <= 2.0 {
            return;
        }
        let a = LEVEL.with(|l| l.get());
        if a <= 0.05 {
            return;
        }
        let surface = SURFACE.with(|s| s.get());
        if surface == Surface::Glass {
            let [x, y, w, h] = grown([m.origin.x.into(), m.origin.y.into(), m.size.width.into(), m.size.height.into()], a);
            glass.borrow_mut().push([x, y, w, h, r.min(h / 2.0), if kind == Kind::Well { -1.0 } else { -2.0 }]);
            return;
        }
        // Full height, with the lines its list cuts it off at: the sheet settles there.
        let (y0, y1): (f32, f32) = (b.origin.y.into(), (b.origin.y + b.size.height).into());
        let (top, bottom): (f32, f32) = (mask.origin.y.into(), (mask.origin.y + mask.size.height).into());
        let own = (top - y0).abs() < 0.5 && (bottom - y1).abs() < 0.5;
        let [x, y, w, h] = grown([m.origin.x.into(), y0, m.size.width.into(), y1 - y0], a);
        let squeeze = match kind {
            Kind::Raised => AUTO,
            Kind::Well => 1.0,
            Kind::Pill => 10.0 / 4.0,
        };
        let clip_top = if !own && top > 1.0 { top } else { f32::MIN };
        let clip_bottom = if !own && bottom < f32::from(window.viewport_size().height) - 1.0 { bottom } else { f32::MAX };
        let out = if surface == Surface::Drawer { &drawer } else { &paper };
        out.borrow_mut().push([x, y, w, h, if kind == Kind::Well { -r } else { r }, clip_top, clip_bottom, squeeze]);
    })
    .absolute()
    .inset_0()
    .into_any_element()
}

/// A floating card's glass. What is painted after it lies on glass.
pub fn float(r: f32) -> AnyElement {
    let Some(Sinks { glass, mark, .. }) = SINKS.with(|s| s.borrow().clone()) else { return div().absolute().size_0().into_any_element() };
    canvas(|_, _, _| {}, move |b, _, window, _| {
        SURFACE.with(|s| s.set(Surface::Glass));
        paint_mark(mark, window);
        let m = b.intersect(&window.content_mask().bounds);
        let a = LEVEL.with(|l| l.get());
        let [x, y, w, h] = grown([m.origin.x.into(), m.origin.y.into(), m.size.width.into(), m.size.height.into()], a);
        if w > 4.0 && h > 4.0 {
            glass.borrow_mut().push([x, y, w, h, -r, 0.0]);
        }
    })
    .absolute()
    .inset_0()
    .into_any_element()
}

/// A bottom sheet's glass: it runs past the screen's bottom edge and rides
/// its sheet's slide, so it never grows.
pub fn sheet(r: f32) -> AnyElement {
    let Some(Sinks { glass, mark, .. }) = SINKS.with(|s| s.borrow().clone()) else { return div().absolute().size_0().into_any_element() };
    canvas(|_, _, _| {}, move |b, _, window, _| {
        SURFACE.with(|s| s.set(Surface::Glass));
        paint_mark(mark, window);
        LEVEL.with(|l| l.set(1.0));
        glass.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), f32::from(b.size.height) + 48.0, -r, 0.0]);
    })
    .absolute()
    .inset_0()
    .into_any_element()
}

/// One raised card under a run of rows in a list: each row adds this as its
/// first child, saying whether it starts / ends the run.
pub fn group(first: bool, last: bool, r: f32) -> AnyElement {
    thread_local!(static RUN: Cell<Option<gpui::Bounds<gpui::Pixels>>> = const { Cell::new(None) });
    let Some(Sinks { paper, .. }) = SINKS.with(|s| s.borrow().clone()) else { return div().absolute().size_0().into_any_element() };
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let run = RUN.with(|c| if first { b } else { c.get().map_or(b, |o| o.union(&b)) });
        RUN.with(|c| c.set((!last).then_some(run)));
        if !last {
            return;
        }
        let mask = window.content_mask().bounds;
        if f32::from(run.intersect(&mask).size.height) <= 2.0 {
            return;
        }
        let a = LEVEL.with(|l| l.get());
        let [x, y, w, h] = grown([run.origin.x.into(), run.origin.y.into(), run.size.width.into(), run.size.height.into()], a);
        if a > 0.05 {
            paper.borrow_mut().push([x, y, w, h, r, mask.origin.y.into(), (mask.origin.y + mask.size.height).into(), 1.0]);
        }
    })
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Before the shapes go out: a raised piece on a raised card is pressed in
/// instead (pushed up twice it would not show).
pub fn settle(cards: &mut [[f32; 8]]) {
    for i in 0..cards.len() {
        if cards[i][7] != AUTO {
            continue;
        }
        let c = cards[i];
        let on_card = cards.iter().enumerate().any(|(j, o)| {
            j != i && o[4] > 0.0 && o[2] * o[3] > c[2] * c[3] * 1.2
                && c[0] >= o[0] - 1.0 && c[1] >= o[1] - 1.0 && c[0] + c[2] <= o[0] + o[2] + 1.0 && c[1] + c[3] <= o[1] + o[3] + 1.0
        });
        if on_card {
            cards[i][4] = -c[4];
        }
        cards[i][7] = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(x: f32, y: f32, w: f32, h: f32, sq: f32) -> [f32; 8] {
        [x, y, w, h, 12.0, f32::MIN, f32::MAX, sq]
    }

    #[test]
    fn a_button_on_a_card_is_pressed_in() {
        let mut v = vec![card(0.0, 0.0, 300.0, 200.0, 1.0), card(20.0, 20.0, 100.0, 40.0, AUTO), card(0.0, 300.0, 100.0, 40.0, AUTO)];
        settle(&mut v);
        assert_eq!(v.iter().map(|c| c[4]).collect::<Vec<_>>(), [12.0, -12.0, 12.0]);
        assert!(v.iter().all(|c| c[7] == 1.0));
    }

    #[test]
    fn growth_keeps_the_centre() {
        assert_eq!(grown([10.0, 10.0, 100.0, 40.0], 0.5), [35.0, 20.0, 50.0, 20.0]);
    }
}
