//! Feed › History (user, 2026-11-30): every article opened in the reader,
//! latest first, under day headers, with a Google-Photos-style date rail on
//! the right: drag it to jump through time, a bubble names the day under the
//! finger, month marks sit along it. Read articles leave the main feed.
use super::*;
use tang_core::recordings::{civil_from_days, day_label, DAY};

/// Fixed row heights (dp): positions are computed, never measured.
const HEAD_H: f32 = 40.0;
const ROW_H: f32 = 72.0;
const RAIL_W: f32 = 48.0;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// One line of the History list.
enum Line {
    Head(String),
    Item(usize),
}

impl LauncherView {
    /// Load the History list from the store when it may have changed.
    pub(super) fn feed_history_load(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.feed.history_dirty) {
            return;
        }
        let Some(eng) = self.feed.eng.clone() else { return };
        let task = cx.background_executor().spawn(async move { eng.lock().unwrap().store.history(5000).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let items = task.await;
            let _ = this.update(cx, |v, cx| {
                v.feed.history_items = items;
                cx.notify();
            });
        })
        .detach();
    }

    /// Local day number of an article's latest open (`opened_at` 0 → "Earlier").
    fn history_day(e: &Entry, tz: i64) -> Option<i64> {
        // motion: static (a value, not a mount)
        (e.opened_at > 0).then(|| (e.opened_at + tz).div_euclid(DAY))
    }

    fn history_lines(&self, tz: i64, today: i64) -> (Vec<Line>, Vec<(f32, String)>) {
        let mut lines = vec![];
        let mut heads = vec![]; // (y, label) of each day header
        let mut last: Option<Option<i64>> = None;
        let mut y = 0.0;
        for (i, e) in self.feed.history_items.iter().enumerate() {
            let d = Self::history_day(e, tz);
            if last != Some(d) {
                let label = d.map_or_else(|| "Earlier".to_string(), |d| day_label(d, today));
                heads.push((y, label.clone()));
                lines.push(Line::Head(label));
                y += HEAD_H;
                last = Some(d);
            }
            lines.push(Line::Item(i));
            y += ROW_H;
        }
        (lines, heads)
    }

    pub(super) fn feed_history_view(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        self.feed_history_load(cx);
        let tz = crate::ui::rec_view::now_local() - now_s();
        let today = (now_s() + tz).div_euclid(DAY);
        let (lines, heads) = self.history_lines(tz, today);
        let total: f32 = heads.len() as f32 * HEAD_H + self.feed.history_items.len() as f32 * ROW_H;
        let subs = self.feed_subs();
        let mut col = div().id("feed-history").size_full().overflow_y_scroll().track_scroll(&self.feed.history_scroll)
            .pr(px(RAIL_W)).pl(px(SIDE)).pb(px(bottom + 16.0)).flex().flex_col();
        if self.feed.history_items.is_empty() {
            col = col.child(div().pt_6().px_2().ty(Type::P).text_color(c(t.text_dim()))
                .child("Nothin' read yet. Open an article and it hangs out here, out of your feed."));
        }
        for line in lines {
            col = match line {
                Line::Head(label) => col.child(div().flex_none().h(px(HEAD_H)).relative().flex().items_end().pb_1()
                    .children(self.a11y.mark(format!("feed-hist-head/{label}"), tang_core::a11y::Role::View, label.clone(), tang_core::a11y::flag::HEADING))
                    .ty(Type::Label).text_color(c(t.accent())).child(label.to_uppercase())),
                Line::Item(i) => {
                    let e = &self.feed.history_items[i];
                    let src = subs.iter().find(|s| s.url == e.item.feed_url).map(|s| s.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| host_of(&e.item.feed_url));
                    let when = if e.opened_at > 0 {
                        let s = (e.opened_at + tz).rem_euclid(DAY);
                        format!("{}:{:02}", s / 3600, (s % 3600) / 60)
                    } else {
                        String::new()
                    };
                    let meta = if when.is_empty() { src.clone() } else { format!("{src} · {when}") };
                    let entry = e.clone();
                    let title = e.item.title.clone();
                    col.child(
                        div().id(("feed-hist", i)).relative()
                            .children(self.a11y.mark(format!("feed-hist/{i}"), tang_core::a11y::Role::Button, format!("{title}, {meta}"), tang_core::a11y::flag::CLICKABLE))
                            .flex_none().h(px(ROW_H)).flex().flex_col().justify_center().gap_1()
                            .active(|d| d.bg(c(popup::muted(t))))
                            .child(self.feed_history_long_press(i, cx))
                            .child(div().ty(Type::H4).text_color(c(t.text())).overflow_hidden().whitespace_nowrap().text_ellipsis().child(title))
                            .child(div().ty(Type::Details).text_color(c(t.text_dim())).overflow_hidden().whitespace_nowrap().text_ellipsis().child(meta))
                            .on_click(cx.listener(move |v, _, _w, cx| {
                                if v.feed.history_menu.is_some() { return }
                                // Re-reading bumps it to the top of History.
                                if let Some(eng) = v.feed.eng.clone() {
                                    let (f, k) = (entry.item.feed_url.clone(), entry.item.key.clone());
                                    std::thread::spawn(move || { let _ = eng.lock().unwrap().store.opened(&f, &k); });
                                }
                                v.feed.history_dirty = true;
                                v.feed_open_entry(entry.clone(), cx);
                                cx.notify();
                            })),
                    )
                }
            };
        }
        div().relative().flex_1().min_h_0()
            .child(col)
            // motion: static (the rail exists while the list has rows; it arrives with the list)
            .children((total > 0.0).then(|| self.feed_history_rail(t, &heads, total, bottom, cx)))
            .into_any_element()
    }

    fn feed_history_long_press(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        canvas(|_, _, _| {}, move |bounds, _, window, _| {
            let visible = bounds.intersect(&window.content_mask().bounds);
            let entity = entity.clone();
            window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) { return }
                let Some(entity) = entity.upgrade() else { return };
                let took = entity.update(cx, |v, cx| {
                    if !v.feed.history || v.feed.history_menu.is_some() || v.feed.article.is_some() { return false }
                    v.feed.history_menu = Some(i);
                    v.buzz(actions::Haptic::LongPress);
                    cx.notify();
                    true
                });
                if took { window.prevent_default(); cx.stop_propagation(); }
            });
        }).absolute().inset_0()
    }

    /// Long-press menu on a History row: literal labels, like the feed's article menu.
    pub(super) fn feed_history_menu(&mut self, t: &Theme, i: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(e) = self.feed.history_items.get(i).cloned() else { self.feed.history_menu = None; return vec![] };
        use tang_core::a11y as ax;
        let row = |id: &'static str, label: &str, accent: bool| div().id(id).relative().children(self.a11y.mark(id, ax::Role::Button, label.to_string(), ax::flag::CLICKABLE)).h(px(48.0)).px_4().flex().items_center().active(|d| d.bg(c(popup::muted(t))))
            .child(div().ty(Type::H4).text_color(c(if accent { t.accent() } else { t.text() })).child(label.to_string()));
        let link = e.item.link.clone().unwrap_or_default();
        let (l2, l3, title, feed_url) = (link.clone(), link.clone(), e.item.title.clone(), e.item.feed_url.clone());
        let source = self.feed_subs().iter().find(|s| s.url == feed_url).map(|s| s.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| host_of(&feed_url));
        let (e_open, e_back) = (e.clone(), e.clone());
        let card = popup::card(t).id("hist-menu").absolute().left(px(SIDE)).right(px(SIDE)).top(px(header_h(tang_ui::font_scale()) + 40.0)).occlude().flex().flex_col().py_2()
            .children(self.a11y.mark("hist-menu", ax::Role::Pane, ax::feed_menu_pane(&e.item.title), 0))
            .child(div().px_4().pb_1().ty(Type::Details).text_color(c(t.text_dim())).child(popup::small_caps(&format!("history · {}", host_of(&link)))))
            .child(row("hm-open", "Open article", false).on_click(cx.listener(move |v, _, _w, cx| {
                v.feed.history_menu = None;
                v.feed.history_dirty = true;
                v.feed_open_entry(e_open.clone(), cx);
                cx.notify();
            })))
            .child(row("hm-browser", "Open in browser", false).on_click(cx.listener(move |v, _, _w, cx| { br::open_url(&l2, true); v.feed.history_menu = None; cx.notify(); })))
            .child(row("hm-share", "Share link", false).on_click(cx.listener(move |v, _, _w, cx| { br::share_text(&title, &l3); v.feed.history_menu = None; cx.notify(); })))
            .child(row("hm-back", "Remove from History (put back in the feed as unread)", false).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(eng) = v.feed.eng.clone() {
                    let (f, k) = (e_back.item.feed_url.clone(), e_back.item.key.clone());
                    let _ = eng.lock().unwrap().store.unopened(&f, &k);
                }
                v.feed.history_items.retain(|x| !(x.item.feed_url == e_back.item.feed_url && x.item.key == e_back.item.key));
                v.feed.history_menu = None;
                v.feed_rerank();
                cx.notify();
            })))
            .child(row("hm-mute", &format!("Mute {source} (hide all its articles)"), true).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(e) = v.feed.eng.clone() { let _ = e.lock().unwrap().edit(&feed_url, |s| s.muted = true); }
                v.feed.history_menu = None; v.feed_rerank(); cx.notify();
            })));
        vec![
            div().id("hist-menu-scrim").absolute().inset_0().occlude().bg(ca(t.bg(), 0x8c))
                .children(self.a11y.mark("hist-menu-scrim", ax::Role::Button, ax::CLOSE_MENU, ax::flag::CLICKABLE | ax::flag::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| { v.feed.history_menu = None; cx.notify(); })).into_any_element(),
            card.into_any_element(),
        ]
    }

    /// The date rail: month marks along the right edge; drag (or tap) to jump.
    fn feed_history_rail(&self, t: &Theme, heads: &[(f32, String)], total: f32, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let scroll = self.feed.history_scroll.clone();
        // Month marks: the first day header of each month, placed by its share
        // of the list (the rail maps list height onto its own height).
        let tz = crate::ui::rec_view::now_local() - now_s();
        let mut marks: Vec<(f32, String)> = vec![];
        let mut last_month = None;
        for e in &self.feed.history_items {
            let Some(d) = Self::history_day(e, tz) else { continue };
            let (y, m, _) = civil_from_days(d);
            if last_month != Some((y, m)) {
                last_month = Some((y, m));
                // y of this day's header
                let label = day_label(d, (now_s() + tz).div_euclid(DAY));
                if let Some((hy, _)) = heads.iter().find(|(_, l)| *l == label) {
                    marks.push((*hy / total, format!("{} {}", MONTHS[(m - 1) as usize], y % 100)));
                }
            }
        }
        let heads_owned: Vec<(f32, String)> = heads.to_vec();
        let bubble = self.feed.history_scrub.clone();
        let entity = cx.entity().downgrade();
        let jump = move |v: &mut Self, frac: f32, rail_h: f32| {
            let view_h = rail_h;
            let max = (total - view_h + 48.0).max(0.0);
            let y = (frac.clamp(0.0, 1.0) * max).round();
            scroll.set_offset(gpui::point(px(0.0), px(-y)));
            v.feed.history_scrub = heads_owned.iter().rev().find(|(hy, _)| *hy <= y + 1.0).map(|(_, l)| l.clone());
        };
        let jump = std::rc::Rc::new(jump);
        let rail = {
            let (entity, jump) = (entity.clone(), jump.clone());
            canvas(|_, _, _| {}, move |b, _, window, _| {
                let top: f32 = b.origin.y.into();
                let h: f32 = b.size.height.into();
                let inside = move |p: gpui::Point<gpui::Pixels>| b.contains(&p);
                let frac_at = move |p: gpui::Point<gpui::Pixels>| (f32::from(p.y) - top) / h.max(1.0);
                // Touch: claim a free drag that starts on the rail.
                {
                    let (entity, jump) = (entity.clone(), jump.clone());
                    window.on_mouse_event(move |e: &gpui::TouchDragEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let Some(ent) = entity.upgrade() else { return };
                        if e.phase == TouchPhase::Started {
                            if !inside(e.start_position) {
                                return;
                            }
                            window.prevent_default();
                        } else if !ent.read(cx).feed.history_scrub.is_some() && !inside(e.start_position) {
                            return;
                        }
                        let ended = matches!(e.phase, TouchPhase::Ended | TouchPhase::Cancelled);
                        let p = if e.phase == TouchPhase::Started { e.start_position } else { e.position };
                        ent.update(cx, |v, cx| {
                            jump(v, frac_at(p), h);
                            if ended {
                                v.feed.history_scrub = None;
                            }
                            cx.notify();
                        });
                        cx.stop_propagation();
                    });
                }
                // Mouse (desktop): press and drag on the rail.
                {
                    let (entity, jump) = (entity.clone(), jump.clone());
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _w, cx| {
                        if !phase.bubble() || !inside(e.position) {
                            return;
                        }
                        let Some(ent) = entity.upgrade() else { return };
                        ent.update(cx, |v, cx| { jump(v, frac_at(e.position), h); cx.notify(); });
                        cx.stop_propagation();
                    });
                }
                {
                    let (entity, jump) = (entity.clone(), jump.clone());
                    window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, _w, cx| {
                        if !phase.bubble() || e.pressed_button != Some(MouseButton::Left) {
                            return;
                        }
                        let Some(ent) = entity.upgrade() else { return };
                        if ent.read(cx).feed.history_scrub.is_none() {
                            return;
                        }
                        ent.update(cx, |v, cx| { jump(v, frac_at(e.position), h); cx.notify(); });
                    });
                }
                {
                    let entity = entity.clone();
                    window.on_mouse_event(move |_e: &gpui::MouseUpEvent, phase, _w, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let Some(ent) = entity.upgrade() else { return };
                        if ent.read(cx).feed.history_scrub.is_some() {
                            ent.update(cx, |v, cx| { v.feed.history_scrub = None; cx.notify(); });
                        }
                    });
                }
            })
            .absolute()
            .inset_0()
        };
        // Thumb: where the list is now.
        let off = -f32::from(self.feed.history_scroll.offset().y);
        let mut el = div().id("feed-history-rail").absolute().top_0().right_0().bottom(px(bottom)).w(px(RAIL_W))
            .children(self.a11y.mark("feed-history-rail", tang_core::a11y::Role::View, "Date rail: drag to jump through History", 0));
        for (frac, label) in marks {
            el = el.child(div().absolute().right(px(6.0)).top(gpui::relative(frac)).ty(Type::Details).text_color(c(t.text_dim())).child(label));
        }
        let thumb_frac = if total > 0.0 { (off / total).clamp(0.0, 1.0) } else { 0.0 };
        el = el.child(div().absolute().right(px(2.0)).top(gpui::relative(thumb_frac)).w(px(4.0)).h(px(40.0)).rounded(px(2.0)).bg(c(t.accent())));
        if let Some(label) = bubble {
            el = el.child(
                div().absolute().right(px(RAIL_W)).top(gpui::relative(thumb_frac)).px_3().py_2().rounded(px(16.0)).bg(c(t.accent()))
                    .ty(Type::H4).text_color(c(t.bg())).whitespace_nowrap().child(label),
            );
        }
        el.child(rail).into_any_element()
    }
}
