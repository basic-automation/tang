//! Accessibility wiring (3.7 K): controls mark themselves with [`A11y::mark`]
//! (a paint-time probe that records the bounds they were drawn at); once per
//! frame [`A11y::flush`] sends the previous frame's nodes to Java when they
//! changed. Nothing is built while no accessibility service is on.
//! Strings and encoding live in `launcher_core::a11y`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{canvas, AnyElement, IntoElement, Styled};
use launcher_android_bridge::a11y as bridge;
use launcher_core::a11y::{encode, Node, Role};

/// Key of the popup scrim node: nodes painted before it sit under the
/// popup and are left out while it is open.
pub const SCRIM: &str = "menu-scrim";

#[derive(Default)]
pub struct A11y {
    painted: Rc<RefCell<Vec<Node>>>,
    sent: Option<String>,
}

impl A11y {
    pub fn on(&self) -> bool {
        bridge::enabled()
    }

    /// An absolute, full-size child that records its parent's painted
    /// (clipped) bounds as a node. `None` while accessibility is off.
    pub fn mark(&self, key: impl Into<String>, role: Role, text: impl Into<String>, flags: u16) -> Option<AnyElement> {
        self.mark_slop(key, role, text, flags, 0.0)
    }

    /// Like [`A11y::mark`] but the node reaches `slop` dp past the parent's
    /// top and bottom edges: a 40 dp row with 4 dp slop reports its 48 dp
    /// hit area (spec J), still clipped to what is visible.
    pub fn mark_slop(&self, key: impl Into<String>, role: Role, text: impl Into<String>, flags: u16, slop: f32) -> Option<AnyElement> {
        if !self.on() {
            return None;
        }
        let (sink, key, text) = (self.painted.clone(), key.into(), text.into());
        Some(
            canvas(|_, _, _| {}, move |b, _, window, _| {
                let b = b.intersect(&window.content_mask().bounds);
                let rect = [b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into()];
                sink.borrow_mut().push(Node::new(key.clone(), rect, role, text.clone(), flags));
            })
            .absolute()
            .left_0()
            .right_0()
            .top(gpui::px(-slop))
            .bottom(gpui::px(-slop))
            .into_any_element(),
        )
    }

    /// Send last frame's nodes, after `under` (nodes drawn beneath every
    /// marked control, e.g. app tiles), if they changed. Clears the list for
    /// this frame. Call once per frame before the tree is built. True when
    /// something was sent: draw one more frame so this frame's marks (which
    /// may differ again) are flushed too, until the list settles.
    pub fn flush(&mut self, under: Vec<Node>, scale: f32) -> bool {
        let painted = std::mem::take(&mut *self.painted.borrow_mut());
        if !self.on() {
            if self.sent.as_deref().is_some_and(|s| !s.is_empty()) {
                bridge::update("");
                self.sent = Some(String::new());
            }
            return false;
        }
        let mut nodes = under;
        nodes.extend(painted);
        // While the popup is open only it (and its scrim) can be reached.
        if let Some(i) = nodes.iter().rposition(|n| n.key == SCRIM) {
            nodes.drain(..i);
        }
        let s = encode(&nodes, scale);
        if self.sent.as_ref() != Some(&s) {
            bridge::update(&s);
            self.sent = Some(s);
            return true;
        }
        false
    }
}
