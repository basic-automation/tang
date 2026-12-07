//! Accessibility wiring (3.7 K): controls mark themselves with [`A11y::mark`]
//! (a paint-time probe that records the bounds they were drawn at); once per
//! frame [`A11y::flush`] sends the previous frame's nodes to Java when they
//! changed. Nothing is built while no accessibility service is on.
//! Strings and encoding live in `tang_core::a11y`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{canvas, AnyElement, IntoElement, Styled};
use tang_android_bridge::a11y as bridge;
use tang_core::a11y::{encode, Node, Role};

/// Key of the popup scrim node: nodes painted before it sit under the
/// popup and are left out while it is open.
pub const SCRIM: &str = "menu-scrim";
/// Key prefix of a full-screen surface (editor, sheet) that hides every
/// node painted before it, like [`SCRIM`].
pub const COVER: &str = "cover/";

/// Covers whose `over` tiles (an open folder's or the drawer's apps,
/// painted inside them) stay reachable while that cover is the top one.
const OVER_OWNERS: [&str; 2] = ["cover/folder", "cover/drawer"];

/// The nodes TalkBack may reach: `under` then `painted`, cut at the last
/// scrim / cover (a popup, menu or full-screen surface hides everything
/// painted before it), then `over` only while the top cover owns those
/// tiles: a picker, sheet or menu opened over the drawer or a folder hides
/// its tiles too.
pub fn reachable(under: Vec<Node>, painted: Vec<Node>, over: Vec<Node>) -> Vec<Node> {
    let mut nodes = under;
    nodes.extend(painted);
    let top = nodes.iter().rposition(|n| n.key == SCRIM || n.key.starts_with(COVER));
    if let Some(i) = top {
        nodes.drain(..i);
    }
    if top.is_none() || OVER_OWNERS.contains(&nodes[0].key.as_str()) {
        nodes.extend(over);
    }
    nodes
}

#[derive(Default)]
pub struct A11y {
    painted: Rc<RefCell<Vec<Node>>>,
    sent: Option<String>,
    /// Last flush ran with accessibility on. Marks are built only while it
    /// is on, so the first flush after it turns on (e.g. uiautomator or
    /// TalkBack attaching) has nothing painted yet: always draw once more,
    /// or a page that never redraws on its own (Feed) stays empty.
    primed: bool,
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
        self.mark_reach(key, role, text, flags, 0.0, slop)
    }

    /// Like [`A11y::mark_slop`] but the node also reaches `lead` dp past the
    /// parent's left edge (a narrow edge control, e.g. the A–Z rail, whose
    /// node is widened to 48 dp toward the content).
    pub fn mark_reach(&self, key: impl Into<String>, role: Role, text: impl Into<String>, flags: u16, lead: f32, slop: f32) -> Option<AnyElement> {
        self.mark_box(key, role, text, flags, lead, (slop, slop))
    }

    /// A clonable marker for a button node (for components in `tang_ui` that
    /// can't reach the registry, e.g. the text field's selection toolbar).
    pub fn button_marker(&self) -> tang_ui::text_field::BarMark {
        let painted = self.painted.clone();
        tang_ui::text_field::BarMark(std::rc::Rc::new(move |key: String, text: &'static str| {
            let reg = A11y { painted: painted.clone(), sent: None, primed: false };
            reg.mark(key, Role::Button, text, tang_core::a11y::flag::CLICKABLE)
        }))
    }

    /// Like [`A11y::mark_reach`] with separate (top, bottom) slop: a list
    /// row whose touch area only extends at the list's ends.
    pub fn mark_box(&self, key: impl Into<String>, role: Role, text: impl Into<String>, flags: u16, lead: f32, (top, bottom): (f32, f32)) -> Option<AnyElement> {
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
            .left(gpui::px(-lead))
            .right_0()
            .top(gpui::px(-top))
            .bottom(gpui::px(-bottom))
            .into_any_element(),
        )
    }

    /// Send last frame's nodes, after `under` (nodes drawn beneath every
    /// marked control, e.g. app tiles), if they changed. Clears the list for
    /// this frame. Call once per frame before the tree is built. True when
    /// something was sent: draw one more frame so this frame's marks (which
    /// may differ again) are flushed too, until the list settles.
    /// `over` nodes (tiles drawn inside a cover, e.g. an open folder's
    /// apps) are appended after the painted ones so a cover keeps them.
    pub fn flush(&mut self, under: Vec<Node>, over: Vec<Node>, scale: f32) -> bool {
        let painted = std::mem::take(&mut *self.painted.borrow_mut());
        if !self.on() {
            self.primed = false;
            if self.sent.as_deref().is_some_and(|s| !s.is_empty()) {
                bridge::update("");
                self.sent = Some(String::new());
            }
            return false;
        }
        let nodes = reachable(under, painted, over);
        let s = encode(&nodes, scale);
        let fresh = !std::mem::replace(&mut self.primed, true);
        if self.sent.as_ref() != Some(&s) {
            bridge::update(&s);
            self.sent = Some(s);
            return true;
        }
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(key: &str) -> Node {
        Node::new(key, [0.0, 0.0, 10.0, 10.0], Role::Button, key, 0)
    }
    fn keys(v: Vec<Node>) -> Vec<String> {
        v.into_iter().map(|n| n.key).collect()
    }

    #[test]
    fn nothing_open_keeps_everything() {
        let r = reachable(vec![n("tile/1")], vec![n("pill")], vec![]);
        assert_eq!(keys(r), ["tile/1", "pill"]);
    }

    #[test]
    fn widget_picker_hides_home_behind_it() {
        // Home's tiles, folder, page dots and the Lowdown painted first, then the picker.
        let painted = vec![n("folder/x"), n("page-dots"), n("lowdown-date"), n("cover/widget-picker"), n("widgets-back"), n("wp-tang/0")];
        let r = reachable(vec![n("tile/pocketcasts")], painted, vec![]);
        assert_eq!(keys(r), ["cover/widget-picker", "widgets-back", "wp-tang/0"]);
    }

    #[test]
    fn folder_and_drawer_keep_their_tiles() {
        for c in OVER_OWNERS {
            let r = reachable(vec![], vec![n("pill"), n(c), n("folder-name")], vec![n("tile/a")]);
            assert_eq!(keys(r), [c, "folder-name", "tile/a"]);
        }
    }

    #[test]
    fn surface_over_drawer_hides_drawer_tiles() {
        for top in ["cover/widget-picker", SCRIM, "cover/icon-picker"] {
            let r = reachable(vec![], vec![n("cover/drawer"), n(top), n("row")], vec![n("tile/a")]);
            assert_eq!(keys(r), [top, "row"]);
        }
    }
}
