//! Phase 5 home pager in the app: horizontal swipes move between the pages
//! of the current workspace (tang_core::pager); Feed / Recordings are
//! special full-height pages; the workspace bar (name chips under the
//! wordmark) switches workspaces.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, Context, ScrollWheelEvent, SharedString, TouchPhase};
use tang_core::motion::{land_vel, Spring, LAND};
const LAND_SPRING: tang_core::motion::Cfg = LAND;
use tang_core::pager::{self, decide, Availability, Outcome, PageKind, Swipe};
use tang_ui::icon::motion::{follow_lag, lead_index, rubber, EDGE_STRETCH, PAGE_SPRING, SETTLE_SPRING};
use tang_ui::{c, ca, Type, TypeExt};

use super::LauncherView;

/// Which way a pan locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    H,
    V,
}

/// A home pan in progress (motion-polish item 1): where it started, the
/// accumulated dx/dy, its axis once past the slop, the last 100 ms of dx
/// samples (release velocity) and `page_x` at the grab.
#[derive(Default, Clone)]
pub(super) struct HPan {
    pub(super) start: Option<gpui::Point<gpui::Pixels>>,
    dx: f32,
    dy: f32,
    pub(super) lock: Option<Axis>,
    samples: VecDeque<(Instant, f32)>,
    pub(super) base: f32,
    /// A horizontal pan ended here: its momentum (no Started) is swallowed
    /// by `page_pan` until that momentum's Ended or a new touch (3 s cap);
    /// `hpan_idle` / frame requests only count it until settled + 300 ms.
    ended_h: Option<Instant>,
}

/// Velocity window, like the drawer's.
const V_WINDOW: Duration = Duration::from_millis(100);
/// Release velocity clamp, pages/s.
const MAX_PAGES_PER_S: f32 = 6.0;

impl LauncherView {
    /// +1 left-to-right; every page-motion sign goes through it (RTL: −1).
    pub(super) fn page_dir(&self) -> f32 {
        1.0
    }

    /// Momentum of an ended horizontal pan is still being swallowed.
    fn swallowing(&self) -> bool {
        let Some(t) = self.hpan.ended_h else { return false };
        let settled_long = self.page_settled_at.is_some_and(|s| s.elapsed() >= Duration::from_millis(300));
        t.elapsed() < Duration::from_secs(3) && !settled_long
    }

    /// No horizontal pan (or its momentum) in progress.
    pub(super) fn hpan_idle(&self) -> bool {
        self.hpan.start.is_none() && !self.swallowing()
    }

    pub(super) fn availability(&self) -> Availability {
        // Feed arrives with Phase 7; until then its slots are skipped.
        Availability { feed: self.feed_page_available(), recordings: self.recordings_page_available() }
    }

    /// Wallpaper parallax, once per frame: the pager's scroll position as
    /// Launcher3's (x, step), sent only when it moved (≥ 1/4096). Held while
    /// a workspace slide runs, so the slide and the offsets never fight; the
    /// new workspace's position lands when the slide ends.
    pub(super) fn sync_wallpaper_offsets(&mut self) {
        if self.ws_slide.is_some() {
            return;
        }
        let (pages, cur) = self.pager_state();
        let vis = pager::visible(&pages, self.availability());
        let Some(i) = vis.iter().position(|p| *p == cur) else { return };
        let pos = i as f32 - self.page_x.pos * self.page_dir();
        let (x, step) = pager::wallpaper_offset(pos, vis.len(), self.page_dir() < 0.0);
        let q = |v: f32| (v * 4096.0).round();
        if self.wall_offsets.is_some_and(|(px_, ps)| q(px_) == q(x) && ps == step) {
            return;
        }
        self.wall_offsets = Some((x, step));
        tang_android_bridge::actions::set_wallpaper_offsets(x, step);
        gpui_wgpu::emboss::set_pan(x);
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
        self.search.text().is_empty() && !self.drawer_open() && !matches!(self.page_kind(), PageKind::Grid)
    }

    /// Neighbour of the shown page that way (`Swipe::Left` = the next one).
    pub(super) fn page_neighbour(&self, s: Swipe) -> Option<(String, PageKind)> {
        let (pages, cur) = self.pager_state();
        let pg = pager::Pager::new(self.current_ws(), cur);
        let id = pg.swipe_target(&pages, self.availability(), s)?.to_string();
        pages.into_iter().find(|(p, _)| *p == id)
    }

    /// Show page `id` of the current workspace (the commit point: leave
    /// hooks and the snap haptic). The caller moves `page_x`.
    pub(super) fn go_page(&mut self, id: &str) {
        let (pages, cur) = self.pager_state();
        if cur == id {
            return;
        }
        if pages.iter().any(|(p, k)| *p == cur && *k == PageKind::Recordings) {
            self.recordings_page_leave();
        }
        if pages.iter().any(|(p, k)| *p == cur && *k == PageKind::Radar) {
            self.radar_page_leave();
        }
        if pages.iter().any(|(p, k)| *p == cur && *k == PageKind::Models) {
            self.models_page_leave();
        }
        // Feed enters on its first render (feed_view.rs).
        if pages.iter().any(|(p, k)| *p == cur && *k == PageKind::Feed) {
            self.feed_page_leave();
        }
        if let Some(i) = pages.iter().position(|(p, _)| p == id) {
            self.layout.current_page = Some(i);
            self.buzz(tang_android_bridge::actions::Haptic::ClockTick);
        }
    }

    /// Go to page `id` with a PAGE settle when it is one visible slot away
    /// (re-based so nothing jumps), else a snap. Accessibility scroll
    /// actions, HOME and drag flips land here.
    pub(super) fn go_page_animated(&mut self, id: &str) {
        let slot = if self.page_neighbour(Swipe::Left).is_some_and(|(p, _)| p == id) {
            Some(-1.0)
        } else if self.page_neighbour(Swipe::Right).is_some_and(|(p, _)| p == id) {
            Some(1.0)
        } else {
            None
        };
        let from_chrome = if self.special_page_shown() { 0.0 } else { 1.0 };
        // Far-jump side: later pages come in from the far side of travel.
        let far_dir = {
            let (pages, cur) = self.pager_state();
            let at = |x: &str| pages.iter().position(|(p, _)| p == x).unwrap_or(0) as f32;
            (at(id) - at(&cur)).signum() * self.page_dir()
        };
        self.go_page(id);
        match slot {
            // The new page was drawn at slot `s`: re-base onto it and settle.
            Some(s) => {
                self.page_x.pos -= s * self.page_dir();
                let sw = if s < 0.0 { Swipe::Left } else { Swipe::Right };
                self.page_land(self.page_x.vel, sw);
            }
            None => {
                // C3 far jump (§5.3): no snap; the target comes in from the
                // side of travel with α (both ends drawn is a follow-up).
                self.page_x = Spring::with(PAGE_SPRING, 0.0, 0.0, 0.0);
                if far_dir != 0.0 {
                    self.fx.far_jump(far_dir, from_chrome);
                }
            }
        }
        self.page_settled_at = None;
    }

    /// Drawn page offset in px: `page_x` slots, with the overshoot rubber-
    /// banded on a side that has no page.
    pub(super) fn page_offset_px(&self, vw: f32) -> f32 {
        let o = self.page_x.pos * vw;
        // o < 0 reveals the next page (Swipe::Left) when page_dir = 1.
        let s = if o * self.page_dir() < 0.0 { Swipe::Left } else { Swipe::Right };
        if o == 0.0 || self.page_neighbour(s).is_some() {
            o
        } else {
            rubber(o, EDGE_STRETCH)
        }
    }

    /// C1 (§5.3): α of the home chrome (pill, Tang widgets) during a page
    /// swipe: 1 − the fraction travelled toward a special page from a grid
    /// page, or the fraction toward a grid page from a special page. No
    /// commit-point cut: it rides page_x.
    pub(super) fn chrome_alpha(&self, vw: f32) -> f32 {
        let special = self.special_page_shown();
        let off = self.page_offset_px(vw);
        if off == 0.0 || vw <= 0.0 {
            return if special { 0.0 } else { 1.0 };
        }
        let s = if off * self.page_dir() < 0.0 { Swipe::Left } else { Swipe::Right };
        let f = (off.abs() / vw).clamp(0.0, 1.0);
        match self.page_neighbour(s) {
            Some((_, k)) if (k == PageKind::Grid) == special => if special { f } else { 1.0 - f },
            _ => if special { 0.0 } else { 1.0 },
        }
    }

    /// How high each page's raised paper stands during a swipe (`emboss::set_swell`):
    /// a page sinks flat by the time it is halfway out, and one coming in rises
    /// over its second half. The same before and after the swipe commits.
    pub(super) fn page_swell(&self, vw: f32, scale: f32) -> [f32; 4] {
        let bar = self.cmd_rect.get().map_or(0.0, |r| r[1] - 8.0) * scale;
        let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
        if self.drawer_open() || self.page_over() { return [0.0, 1.0, 1.0, bar] }
        let (jump, _) = self.fx.jump_look();
        if jump < 1.0 { return [0.0, ease(jump), ease(jump), bar] }
        let off = self.page_offset_px(vw);
        let side = if off * self.page_dir() < 0.0 { Swipe::Left } else { Swipe::Right };
        if off == 0.0 || vw <= 0.0 || self.page_neighbour(side).is_none() { return [0.0, 1.0, 1.0, bar] }
        let f = (off.abs() / vw).min(1.0);
        let (here, next) = (ease(1.0 - 2.0 * f), ease(2.0 * f - 1.0));
        if off > 0.0 { [off * scale, next, here, bar] } else { [(vw + off) * scale, here, next, bar] }
    }

    /// A second finger landed (radar map pinch): the page swipe the first finger
    /// may have started is cancelled, the page springs back, and the rest of that
    /// touch is swallowed (as after a released swipe) so it can't restart one.
    pub(super) fn page_cancel_pan(&mut self) {
        self.page_two_finger = true;
        self.page_reset();
        self.page_x.cfg = PAGE_SPRING;
        self.page_x.release(0.0, 0.0);
        self.page_settled_at = None;
    }

    /// A touch went down on home: a settling page stops dead under it.
    pub(super) fn page_grab(&mut self) {
        // Stops dead (vel 0) but keeps its target: a tap that never locks
        // lets it resume settling from rest; a pan that locks holds it.
        if !self.page_x.settled() {
            self.page_x.vel = 0.0;
            self.hpan.base = self.page_x.pos;
            self.follow = None;
        }
    }

    /// Workspace switch, Paused, rotation: no page motion survives.
    pub(super) fn page_snap(&mut self) {
        self.page_x = Spring::with(PAGE_SPRING, 0.0, 0.0, 0.0);
        self.page_reset();
        self.follow = None;
    }

    /// Drops the pan state but keeps a released horizontal pan's momentum
    /// stamp (`ended_h`): HOME, a workspace snap and a two-finger cancel all
    /// throw away an in-flight pan, yet that pan's still-arriving tail must
    /// stay swallowable. A tail let through arms a phantom pan on the settling
    /// page — it grabs the spring dead and freezes the transition mid-slide.
    pub(super) fn page_reset(&mut self) {
        let ended_h = self.hpan.ended_h;
        self.hpan = HPan { ended_h, ..Default::default() };
    }

    /// Feed scroll-wheel (touch pan) events from home / special pages.
    /// Returns true when the event belongs to a horizontal page swipe.
    pub(super) fn page_pan(&mut self, e: &ScrollWheelEvent, vw: f32) -> bool {
        let d = e.delta.pixel_delta(px(16.0));
        let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
        let ended = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        // A two-finger gesture (radar map) owns this touch until it lifts: no page
        // swipe from it, even after one finger leaves. A new touch clears the hold.
        if self.page_two_finger {
            if matches!(e.touch_phase, TouchPhase::Started) && !self.radar.pinching {
                self.page_two_finger = false;
            } else {
                if ended && !self.radar.pinching { self.page_two_finger = false }
                return true;
            }
        }
        // On Android the event position is the finger's *current* position,
        // so a pan is tracked by phase: it starts on Started (or the first
        // event after the last one ended) and lasts until Ended / Cancelled.
        let started = matches!(e.touch_phase, TouchPhase::Started);
        log::debug!("page pan: {:?} dx {dx:.1} dy {dy:.1} live {} lock {:?}", e.touch_phase, self.hpan.start.is_some(), self.hpan.lock);
        // After a horizontal pan lifts, its fling momentum keeps arriving
        // (Moved…, then its own Ended): swallow it until that Ended or a new
        // touch (Started), for its whole run, not just until the page
        // settles: a tail let through starts a fresh pan and drags the page
        // (the feed's late rubber-band pull right after landing).
        if pager::swallow_momentum(started, self.hpan.start.is_some(), self.hpan.ended_h.map(|t| t.elapsed())) {
            if ended {
                self.hpan.ended_h = None;
            }
            return true;
        }
        if started || self.hpan.start.is_none() {
            // A new touch: grab a settling page where it is.
            self.page_grab();
            self.hpan = HPan { start: Some(e.position), base: self.page_x.pos, ..Default::default() };
        }
        let slop = self.touch_slop;
        let dir = self.page_dir();
        let now = Instant::now();
        let p = &mut self.hpan;
        p.dx += dx;
        p.dy += dy;
        if p.lock.is_none() {
            if p.dx.abs() > slop && p.dx.abs() > p.dy.abs() {
                p.lock = Some(Axis::H);
            } else if p.dy.abs() > slop && p.dy.abs() > p.dx.abs() {
                p.lock = Some(Axis::V);
            }
        }
        match p.lock {
            // Vertical: drawer / shade handle it; page_x untouched.
            Some(Axis::V) => {
                if ended {
                    p.start = None;
                }
                false
            }
            None => {
                if ended {
                    p.start = None;
                }
                false
            }
            Some(Axis::H) => {
                p.samples.push_back((now, dx));
                while p.samples.front().is_some_and(|(at, _)| now.duration_since(*at) > V_WINDOW) {
                    p.samples.pop_front();
                }
                // 1:1 under the finger (the slop travelled is included).
                let x = p.base + dir * p.dx / vw.max(1.0);
                self.page_x.hold(x);
                self.page_settled_at = None;
                if ended {
                    self.page_release(vw);
                }
                true
            }
        }
    }

    /// Finger lifted on a horizontal pan: commit, cancel or edge-release.
    fn page_release(&mut self, vw: f32) {
        let now = Instant::now();
        let dir = self.page_dir();
        let p = &mut self.hpan;
        let span = p.samples.front().map(|(at, _)| now.duration_since(*at).as_secs_f32()).unwrap_or(0.0).max(0.016);
        let v = p.samples.iter().map(|(_, d)| d).sum::<f32>() / span;
        let moved = p.dx * dir;
        p.start = None;
        p.ended_h = Some(now);
        let base = p.base;
        // Finger moving left (dx < 0) reveals the page on the right.
        let s = if moved < 0.0 { Swipe::Left } else { Swipe::Right };
        let target = self.page_neighbour(s);
        let progress = (self.page_x.pos - base).abs();
        let toward = if moved < 0.0 { -v } else { v };
        let vel = (self.page_dir() * v / vw.max(1.0)).clamp(-MAX_PAGES_PER_S, MAX_PAGES_PER_S);
        let out = decide(progress, toward, self.fling.max(50.0), target.is_some());
        log::info!("page pan: {out:?} {s:?} (dx {:.0}, v {v:.0} px/s, progress {progress:.2})", self.hpan.dx);
        match out {
            Outcome::Commit => {
                let (id, _) = target.unwrap();
                let shift = if s == Swipe::Left { 1.0 } else { -1.0 };
                self.go_page(&id);
                // Re-base: the neighbour was drawn one slot over.
                self.page_x.pos += shift;
                self.page_land(vel, s);
                self.follow = Some((now, v));
            }
            Outcome::Cancel | Outcome::Edge => {
                self.page_x.cfg = PAGE_SPRING;
                self.page_x.release(vel, 0.0);
                if out == Outcome::Edge {
                    self.edge_wobble = Some(now);
                }
            }
        }
        self.page_settled_at = None;
    }

    /// Settle onto the page just shown after travelling `s`: PAGE when there
    /// is a page further that way, else LAND (no overshoot into the edge).
    fn page_land(&mut self, vel: f32, s: Swipe) {
        if self.page_neighbour(s).is_some() {
            self.page_x.cfg = PAGE_SPRING;
            self.page_x.release(vel, 0.0);
        } else {
            self.page_x.cfg = LAND_SPRING;
            let v = land_vel(self.page_x.pos, vel);
            self.page_x.release(v, 0.0);
        }
    }

    /// Per-frame page settle; returns whether it needs another frame.
    pub(super) fn page_tick(&mut self, dt: f32, k: f32) -> bool {
        let tracking = self.hpan.start.is_some() && self.hpan.lock == Some(Axis::H);
        if tracking {
            return false;
        }
        if !self.page_x.settled() {
            let before = self.page_x.pos - self.page_x.target;
            self.page_x.step(dt, k);
            // A landing never crosses into the edge (a slowed time scale
            // can leave a hair of overshoot): it rests there instead.
            let after = self.page_x.pos - self.page_x.target;
            if self.page_x.cfg == LAND_SPRING && before * after < 0.0 {
                self.page_x.pos = self.page_x.target;
                self.page_x.vel = 0.0;
            }
            if self.page_x.settled() {
                self.page_settled_at = Some(Instant::now());
            }
            return true;
        }
        if self.page_settled_at.is_none() {
            self.page_settled_at = Some(Instant::now());
        }
        // Keep frames for the momentum window's 300 ms tail.
        self.swallowing()
    }

    /// Follow-through: column `col` (of `cols`) offset in dp, and whether it moves.
    pub(super) fn follow_dx(&self, col: usize, cols: usize, vw: f32, k: f32) -> (f32, bool) {
        let Some((at, v)) = self.follow else { return (0.0, false) };
        let k = tang_ui::menu::shorten(k);
        let travel = self.page_dir() * v.signum();
        let lag = follow_lag(v, vw, lead_index(col, cols, travel), cols);
        let (dur, ease) = tang_ui::motion_ext::sampled_easing(gpui::SpringConfig::new(SETTLE_SPRING.0, SETTLE_SPRING.1, SETTLE_SPRING.2), 0.001);
        let t = at.elapsed().as_secs_f32() / k / dur.as_secs_f32();
        if t >= 1.0 {
            return (0.0, false);
        }
        (-travel * lag * (1.0 - ease(t.max(0.0))), true)
    }

    /// Indicator wobble at an edge release: x offset of the shown page's dot.
    pub(super) fn edge_wobble_dx(&self, k: f32) -> (f32, bool) {
        let Some(at) = self.edge_wobble else { return (0.0, false) };
        let k = tang_ui::menu::shorten(k);
        let t = at.elapsed().as_secs_f32() / k / 0.28;
        if t >= 1.0 {
            return (0.0, false);
        }
        // n = 4 half-swings, a = 0.08 of the 20 dp dot slot, decaying.
        (20.0 * 0.08 * (std::f32::consts::PI * 4.0 * t).sin() * (1.0 - t), true)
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
            // 10 dp room above and below (pulled back) so the chips' 48 dp hits aren't clipped.
            .child(div().id("ws-widget").w_full().py(px(10.0)).my(px(-10.0)).overflow_x_scroll().child(div().min_w_full().flex().justify_center().child(b)))
            // motion: static (edge fades follow the chip row layout)
            .when(est > width && !tang_ui::skin::on(), |d| d.child(fade(90.0).left_0()).child(fade(270.0).right_0()))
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
                tang_core::a11y::Role::Button,
                tang_core::a11y::workspace(&self.layout.workspaces[i].name, n + 1, of),
                tang_core::a11y::flag::CLICKABLE | if on { tang_core::a11y::flag::SELECTED } else { 0 },
            );
            let bounds = self.chip_bounds.clone();
            let name: SharedString = self.layout.workspaces[i].name.clone().into();
            // The 28 dp pill sits in a 48 dp tall hit area (spec J): the tap,
            // the TalkBack node and the drag-hover bounds all use the outer box.
            let pill = div()
                .px_3()
                .h(px(24.0))
                .rounded(px(12.0))
                .flex()
                .items_center()
                .ty(Type::P)
                .relative()
                .when(on, |d| if tang_ui::skin::on() { d.text_color(c(t.accent())).child(tang_ui::skin::piece(12.0, tang_ui::skin::Kind::Pill)) } else { d.bg(c(t.text())).text_color(c(t.bg())) })
                .when(!on, |d| d.text_color(c(t.text())))
                .whitespace_nowrap()
                .when(hot == Some(i), |d| d.border_2().border_color(c(t.accent())))
                .child(name);
            div()
                .id(("ws-chip", i))
                .h(px(48.0))
                // Pulled back so the capsule keeps its 36 dp look.
                .my(px(-10.0))
                .flex()
                .items_center()
                .relative()
                .child(pill)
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
                .child(div().relative().p_1().rounded(px(18.0)).map(|d| if tang_ui::skin::on() { d.child(tang_ui::skin::piece(18.0, tang_ui::skin::Kind::Well)) } else { d.bg(ca(t.surface(), 0xe6)) }).flex().gap_1().children(chips))
                .into_any_element(),
        )
    }
}

