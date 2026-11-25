//! Phase 5 home pager in the app: horizontal swipes move between the pages
//! of the current workspace (launcher_core::pager); Feed / Recordings are
//! special full-height pages; the workspace bar (name chips under the
//! wordmark) switches workspaces.

use gpui::{div, prelude::*, px, AnyElement, Context, ScrollWheelEvent, SharedString, TouchPhase};
use launcher_core::pager::{self, Availability, PageKind, Swipe};
use tang_ui::{c, ca, Type, TypeExt};

use super::LauncherView;

/// A horizontal pan in progress: its start position and accumulated dx/dy.
#[derive(Default, Clone, Copy)]
pub(super) struct HPan {
    start: Option<gpui::Point<gpui::Pixels>>,
    dx: f32,
    dy: f32,
    /// The pan already decided (swiped, or turned out vertical).
    done: bool,
    /// A decided horizontal pan ended here: its momentum (no Started) is swallowed briefly.
    ended_h: Option<std::time::Instant>,
}

/// Fraction of the width a pan must travel to flip a page.
const FLIP: f32 = 0.18;

impl LauncherView {
    /// No horizontal pan (or its momentum) in progress.
    pub(super) fn hpan_idle(&self) -> bool {
        self.hpan.start.is_none() && !self.hpan.ended_h.is_some_and(|t| t.elapsed().as_millis() < 3000)
    }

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
        // On Android the event position is the finger's *current* position,
        // so a pan is tracked by phase: it starts on Started (or the first
        // event after the last one ended) and lasts until Ended / Cancelled.
        let started = matches!(e.touch_phase, TouchPhase::Started);
        log::debug!("page pan: {:?} dx {dx:.1} dy {dy:.1} start {:?} done {}", e.touch_phase, self.hpan.start.is_some(), self.hpan.done);
        // After a decided horizontal pan lifts, its fling momentum keeps
        // arriving (Moved…, then its own Ended, ~1 s on the 10a): swallow
        // all of it until that Ended or a new touch (Started). 3 s cap.
        if !started && self.hpan.start.is_none() && self.hpan.ended_h.is_some_and(|t| t.elapsed().as_millis() < 3000) {
            if ended {
                self.hpan.ended_h = None;
            }
            return true;
        }
        if started || self.hpan.start.is_none() {
            self.hpan = HPan { start: Some(e.position), ..Default::default() };
        }
        // Momentum after the pan decided keeps the same start: swallow it.
        let p = &mut self.hpan;
        if p.done {
            let horizontal = p.dx.abs() > p.dy.abs();
            if ended {
                p.start = None;
                if horizontal {
                    p.ended_h = Some(std::time::Instant::now());
                }
            }
            return horizontal;
        }
        p.dx += dx;
        p.dy += dy;
        if p.dy.abs() > p.dx.abs() && p.dy.abs() > 12.0 {
            // Vertical: drawer / shade handle it.
            p.done = true;
            if ended {
                p.start = None;
            }
            return false;
        }
        if p.dx.abs() < vw * FLIP {
            if ended {
                p.start = None;
            }
            return p.dx.abs() > 12.0;
        }
        if ended {
            p.start = None;
            p.ended_h = Some(std::time::Instant::now());
        }
        p.done = true;
        // Finger moving left (dx < 0) reveals the page on the right.
        let s = if p.dx < 0.0 { Swipe::Left } else { Swipe::Right };
        log::info!("page pan: flip {s:?} (dx {:.0})", p.dx);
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
    pub(super) fn workspace_chips(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(b) = self.workspace_bar_inner(cx) else { return div().into_any_element() };
        // Estimated chip row width (13 sp text ≈ 7.5 dp/char + 24 dp padding,
        // 4 dp gaps, 8 dp capsule padding): fade the edges only when it scrolls.
        let est: f32 = self.layout.workspaces.iter().map(|w| w.name.chars().count() as f32 * 7.5 + 28.0).sum::<f32>() + 8.0;
        let t = self.themes.active();
        let fade = |angle: f32| {
            let solid: gpui::Hsla = gpui::Rgba::from(tang_ui::ca(t.surface(), 0xe6)).into();
            let clear: gpui::Hsla = gpui::Rgba::from(tang_ui::ca(t.surface(), 0x00)).into();
            div().absolute().top_0().bottom_0().w(px(20.0)).bg(gpui::linear_gradient(angle, gpui::linear_color_stop(solid, 0.0), gpui::linear_color_stop(clear, 1.0)))
        };
        div()
            .relative()
            .w_full()
            .child(div().id("ws-widget").w_full().overflow_x_scroll().child(div().min_w_full().flex().justify_center().child(b)))
            .when(est > width, |d| d.child(fade(90.0).left_0()).child(fade(270.0).right_0()))
            .into_any_element()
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
        let order = self.layout.workspace_order();
        let of = order.len();
        let chips = order.into_iter().enumerate().map(|(n, i)| {
            let on = i == cur;
            let ax = self.a11y.mark(
                format!("ws-chip/{i}"),
                launcher_core::a11y::Role::Button,
                launcher_core::a11y::workspace(&self.layout.workspaces[i].name, n + 1, of),
                launcher_core::a11y::flag::CLICKABLE | if on { launcher_core::a11y::flag::SELECTED } else { 0 },
            );
            let bounds = self.chip_bounds.clone();
            let name: SharedString = self.layout.workspaces[i].name.clone().into();
            div()
                .id(("ws-chip", i))
                .px_3()
                .h(px(28.0))
                .rounded(px(14.0))
                .flex()
                .items_center()
                .ty(Type::P)
                .when(on, |d| d.bg(c(t.text())).text_color(c(t.bg())))
                .when(!on, |d| d.text_color(c(t.text())))
                .whitespace_nowrap()
                .relative()
                .when(hot == Some(i), |d| d.border_2().border_color(c(t.accent())))
                .child(name)
                .children(ax)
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
