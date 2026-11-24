//! Phase 5 home pager in the app: horizontal swipes move between the pages
//! of the current workspace (launcher_core::pager); Feed / Recordings are
//! special full-height pages; the workspace bar (name chips under the
//! wordmark) switches workspaces.

use gpui::{div, prelude::*, px, AnyElement, Context, ScrollWheelEvent, SharedString, TouchPhase};
use launcher_core::pager::{self, Availability, PageKind, Swipe};
use tang_ui::{c, ca};

use super::LauncherView;

/// A horizontal pan in progress: its start position and accumulated dx/dy.
#[derive(Default, Clone, Copy)]
pub(super) struct HPan {
    start: Option<gpui::Point<gpui::Pixels>>,
    dx: f32,
    dy: f32,
    /// The pan already decided (swiped, or turned out vertical).
    done: bool,
}

/// Fraction of the width a pan must travel to flip a page.
const FLIP: f32 = 0.18;

impl LauncherView {
    pub(super) fn availability(&self) -> Availability {
        // Feed arrives with Phase 7; until then its slots are skipped.
        Availability { feed: self.feed_page_available(), recordings: self.recordings_page_available() }
    }

    /// (pages of the current workspace, id of the page shown).
    pub(super) fn pager_state(&self) -> (Vec<(String, PageKind)>, String) {
        let ws = self.current_ws();
        let pages = self.layout.pager_pages(ws);
        let home = self.layout.workspaces.get(ws).map_or(0, |w| w.home_page as usize);
        let i = self.layout.current_page.filter(|&i| i < pages.len()).unwrap_or(home);
        let cur = pages.get(i).map(|p| p.0.clone()).unwrap_or_default();
        let av = self.availability();
        // A hidden page (e.g. Recordings went away) falls back like the pager does.
        let mut p = pager::Pager::new(ws, cur);
        p.clamp(&pages, home, av);
        (pages, p.page)
    }

    /// Kind of the page shown now.
    pub(super) fn page_kind(&self) -> PageKind {
        let (pages, cur) = self.pager_state();
        pages.into_iter().find(|(id, _)| *id == cur).map_or(PageKind::Grid, |(_, k)| k)
    }

    /// A special (non-grid) page is on screen: no pill, no dock.
    pub(super) fn special_page_shown(&self) -> bool {
        self.query.is_empty() && !self.drawer_open() && !matches!(self.page_kind(), PageKind::Grid)
    }

    /// Show page `id` of the current workspace.
    pub(super) fn go_page(&mut self, id: &str) {
        let (pages, cur) = self.pager_state();
        if cur == id {
            return;
        }
        if pages.iter().any(|(p, k)| *p == cur && *k == PageKind::Recordings) {
            self.recordings_page_leave();
        }
        // Feed enters on its first render (feed_view.rs).
        if pages.iter().any(|(p, k)| *p == cur && *k == PageKind::Feed) {
            self.feed_page_leave();
        }
        if let Some(i) = pages.iter().position(|(p, _)| p == id) {
            self.layout.current_page = Some(i);
            self.buzz(launcher_android_bridge::actions::Haptic::ClockTick);
        }
    }

    /// Feed scroll-wheel (touch pan) events from home / special pages.
    /// Returns true when the event belongs to a horizontal page swipe.
    pub(super) fn page_pan(&mut self, e: &ScrollWheelEvent, vw: f32) -> bool {
        let d = e.delta.pixel_delta(px(16.0));
        let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
        let ended = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        let fresh = self.hpan.start != Some(e.position);
        if fresh {
            if matches!(e.touch_phase, TouchPhase::Started) || self.hpan.start.is_none() || self.hpan.done {
                self.hpan = HPan { start: Some(e.position), ..Default::default() };
            }
        }
        // Momentum after the pan decided keeps the same start: swallow it.
        let p = &mut self.hpan;
        if p.done {
            if ended {
                p.start = None;
            }
            return p.dx.abs() > p.dy.abs();
        }
        p.dx += dx;
        p.dy += dy;
        if p.dy.abs() > p.dx.abs() && p.dy.abs() > 12.0 {
            // Vertical: drawer / shade handle it.
            p.done = true;
            return false;
        }
        if p.dx.abs() < vw * FLIP {
            if ended {
                p.start = None;
            }
            return p.dx.abs() > 12.0;
        }
        p.done = true;
        // Finger moving left (dx < 0) reveals the page on the right.
        let s = if p.dx < 0.0 { Swipe::Left } else { Swipe::Right };
        let (pages, cur) = self.pager_state();
        let pg = pager::Pager::new(self.current_ws(), cur);
        match pg.swipe_target(&pages, self.availability(), s) {
            Some(id) => {
                let id = id.to_string();
                self.go_page(&id);
            }
            None => {}
        }
        true
    }

    /// Workspace bar: name chips on one `surface` capsule under the wordmark;
    /// current chip inverted. Hidden with a single workspace.
    /// The Workspaces widget: the bar's chips, one row, scrolling when narrow.
    pub(super) fn workspace_chips(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.workspace_bar_inner(cx) {
            Some(b) => div().id("ws-widget").w_full().overflow_x_scroll().child(div().min_w_full().flex().justify_center().child(b)).into_any_element(),
            None => div().into_any_element(),
        }
    }

    pub(super) fn workspace_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.layout.workspaces.len() < 2 {
            return None;
        }
        self.workspace_bar_inner(cx)
    }

    fn workspace_bar_inner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.themes.active().clone();
        let cur = self.current_ws();
        let hot = self.drag.as_ref().filter(|d| d.lifted).and_then(|_| self.chip_hover.highlighted(cur));
        let chips = self.layout.workspace_order().into_iter().map(|i| {
            let on = i == cur;
            let bounds = self.chip_bounds.clone();
            let name: SharedString = self.layout.workspaces[i].name.clone().into();
            div()
                .id(("ws-chip", i))
                .px_3()
                .h(px(28.0))
                .rounded(px(14.0))
                .flex()
                .items_center()
                .text_size(tang_ui::rem(13.0))
                .when(on, |d| d.bg(c(t.text())).text_color(c(t.bg())))
                .when(!on, |d| d.text_color(c(t.text())))
                .whitespace_nowrap()
                .relative()
                .when(hot == Some(i), |d| d.border_2().border_color(c(t.accent())))
                .child(name)
                // Record where the chip is, for drag-hover hit tests.
                .child(
                    gpui::canvas(move |b, _, _| bounds.borrow_mut().push((b, i)), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.switch_workspace(i);
                    cx.notify();
                }))
        });
        Some(
            div()
                .flex()
                .justify_center()
                .child(div().p_1().rounded(px(18.0)).bg(ca(t.surface(), 0xe6)).flex().gap_1().children(chips))
                .into_any_element(),
        )
    }
}
