//! Models page (design: Figma "Models page"): the AI models running on the phone.
//! Live (what runs now, what it costs Tang, recent runs) · Models · History.
//!
//! Readings are only what Tang can measure honestly: the run log the model callers
//! write (`tang_core::models`), Tang's own CPU and memory from /proc, and the
//! battery from Android. Sampled once a second while the page shows; nothing else ticks.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{canvas, div, prelude::*, px, AnyElement, Context, ScrollHandle};
use tang_core::models as mm;
use tang_theme::Theme;
use tang_ui::{c, Type, TypeExt};

use super::LauncherView;

const SIDE: f32 = 16.0;
const TABS: [&str; 3] = ["Live", "Models", "History"];
/// Seconds of CPU history in the Live sparkline.
const HIST: usize = 60;

#[derive(Default)]
pub(crate) struct ModelsUi {
    tab: usize,
    chips: tang_ui::ChipRowMotion,
    chip_scroll: ScrollHandle,
    scroll: ScrollHandle,
    ticking: bool,
    s: Sample,
    runs: Vec<mm::Run>,
    runs_at: Option<Instant>,
}

#[derive(Default)]
struct Sample {
    at: Option<Instant>,
    ticks: Option<u64>,
    /// Tang's CPU, % of the whole phone (all cores).
    cpu: Option<f32>,
    hist: VecDeque<f32>,
    rss: Option<u64>,
    total: Option<u64>,
    battery: Option<tang_android_bridge::feed::Battery>,
}

impl Sample {
    fn take(&mut self) {
        let now = Instant::now();
        let ticks = mm::cpu_ticks();
        if let (Some(at), Some(a), Some(b)) = (self.at, self.ticks, ticks) {
            // Clock ticks are 100 Hz on Android and Linux.
            let secs = now.duration_since(at).as_secs_f32().max(0.001);
            let pct = ((b.saturating_sub(a)) as f32 / 100.0 / secs / mm::cores() as f32 * 100.0).clamp(0.0, 100.0);
            self.cpu = Some(pct);
            self.hist.push_back(pct);
            while self.hist.len() > HIST { self.hist.pop_front(); }
        }
        self.at = Some(now);
        self.ticks = ticks;
        self.rss = mm::rss_bytes();
        self.total = mm::mem_total_bytes();
        self.battery = tang_android_bridge::feed::battery();
    }
}

fn gb(b: u64) -> String { format!("{:.1} GB", b as f64 / 1e9) }
fn mb(b: u64) -> String { if b >= 1_000_000_000 { gb(b) } else { format!("{} MB", b / 1_000_000) } }
fn dur(ms: u64) -> String {
    if ms < 1000 { format!("{ms} ms") } else if ms < 60_000 { format!("{:.1} s", ms as f64 / 1000.0) } else { format!("{} m {} s", ms / 60_000, ms / 1000 % 60) }
}
fn ago(ms: i64) -> String {
    let s = ms / 1000;
    if s < 60 { "just now".into() } else if s < 3600 { format!("{} min ago", s / 60) } else if s < 86_400 { format!("{} h ago", s / 3600) } else { format!("{} d ago", s / 86_400) }
}
fn txt(ty: Type, col: gpui::Rgba, s: impl Into<gpui::SharedString>) -> gpui::Div { div().ty(ty).text_color(col).child(s.into()) }

/// Size of a model's folder on disk.
fn dir_bytes(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p).map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()).unwrap_or(0)
}

impl LauncherView {
    pub(super) fn models_page_leave(&mut self) {
        self.models.ticking = false;
    }

    /// Local-time offset in seconds (from the Lowdown's clock; 0 before it has one).
    fn models_tz(&self) -> i64 {
        let now = mm::now_ms() / 1000;
        self.lowdown_facts.as_ref().map_or(0, |f| ((f.now.secs - now) as f64 / 900.0).round() as i64 * 900)
    }

    fn models_tick(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.models;
        if m.s.at.is_none_or(|t| t.elapsed() >= Duration::from_millis(950)) { m.s.take(); }
        if m.runs_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) || mm::live().is_some() {
            m.runs = mm::load(&tang_android_bridge::actions::files_dir());
            m.runs_at = Some(Instant::now());
        }
        // One timer at a time, once a second, only while this page shows (no frame requests).
        if !m.ticking {
            m.ticking = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let go = this.update(cx, |v, cx| {
                        if !v.models.ticking || v.page_kind() != tang_core::pager::PageKind::Models { v.models.ticking = false; return false; }
                        cx.notify();
                        true
                    }).unwrap_or(false);
                    if !go { break; }
                }
            }).detach();
        }
    }

    /// A raised paper card (ridge + cup), or the plain card off paper.
    fn models_card(&self, t: &Theme, id: &'static str) -> gpui::Stateful<gpui::Div> {
        let base = div().id(id).relative().rounded(px(20.0)).p(px(16.0)).flex().flex_col().gap(px(12.0));
        if self.glass_menus() { base.child(super::feed_view::paper_bump(self.paper_cards.clone(), 24.0)) } else { base.bg(c(t.surface())) }
    }

    /// A latex well (8 dp) with an accent level `f` (0–1).
    fn models_well(&self, t: &Theme, f: f32) -> gpui::Div {
        let out = self.paper_cards.clone();
        let paper = self.glass_menus();
        div().relative().h(px(8.0)).w_full().rounded(px(4.0)).when(!paper, |d| d.bg(c(super::popup::muted(t))))
            .when(paper, |d| d.child(canvas(|_, _, _| {}, move |b, _, _, _| {
                out.borrow_mut().push(super::emboss_proto::card([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), -4.0]));
            }).absolute().inset_0()))
            .child(div().absolute().left_0().top_0().bottom_0().w(gpui::relative(f.clamp(0.0, 1.0))).min_w(px(8.0)).rounded(px(4.0)).bg(c(t.accent())))
    }

    fn models_row(&self, t: &Theme, label: &str, value: String) -> gpui::Div {
        div().flex().items_center().gap(px(8.0))
            .child(txt(Type::Details, c(t.text_dim()), label.to_string()).flex_1())
            .child(txt(Type::Details, c(t.text()), value))
    }

    fn models_meter(&self, t: &Theme, label: &str, value: String, f: f32) -> gpui::Div {
        div().flex().flex_col().gap(px(8.0)).child(self.models_row(t, label, value)).child(self.models_well(t, f))
    }

    fn models_head(&self, t: &Theme, left: &str, right: &str) -> gpui::Div {
        self.models_row(t, left, right.to_string())
    }

    pub(super) fn models_page(&mut self, top: f32, bottom: f32, _window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        self.models_tick(cx);
        let t = self.themes.active().clone();
        let paper = self.glass_menus();
        let live = mm::live();
        let sub = match live { Some(_) => "1 thang runnin\u{2019} \u{b7} all on this phone".to_string(), None => "All quiet \u{b7} all on this phone".to_string() };
        // Tabs: the Feed's tag row in a latex well, the current tab a raised paper pill.
        let labels: Vec<gpui::SharedString> = TABS.iter().map(|s| (*s).into()).collect();
        let ts = cx.text_system().clone();
        let widths = self.models.chips.widths(&labels, |l| tang_ui::measure_cx(&ts, l, Type::P));
        let sel = self.models.tab;
        let taps: Vec<Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>> = (0..TABS.len())
            .map(|i| Box::new(cx.listener(move |v, _: &gpui::ClickEvent, _w, cx| { v.models.tab = i; v.models.scroll = ScrollHandle::new(); cx.notify(); })) as Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>)
            .collect();
        let marks = TABS.iter().enumerate().map(|(i, l)| self.a11y.mark(format!("models-tab/{i}"), tang_core::a11y::Role::Button, l.to_string(),
            tang_core::a11y::flag::CLICKABLE | if i == sel { tang_core::a11y::flag::SELECTED } else { 0 })).collect();
        let k = crate::ui::motion_k(self.anim_scale, tang_ui::pill::reduce_motion());
        if paper { tang_ui::chip_row::GLASS_SINK.with(|g| *g.borrow_mut() = Some(self.paper_pills.clone())); }
        let chip_scroll = self.models.chip_scroll.clone();
        let chips = tang_ui::chip_row(&t, "models-tab", &mut self.models.chips, &labels, &widths, sel, &[], &chip_scroll, if paper { 6.0 } else { SIDE }, k, taps, marks);
        let chips: AnyElement = if paper {
            let out = self.paper_cards.clone();
            div().px(px(SIDE)).child(
                div().relative().h(px(48.0)).rounded(px(24.0)).overflow_hidden().flex().items_center()
                    .child(canvas(|_, _, _| {}, move |b, _, _, _| {
                        out.borrow_mut().push(super::emboss_proto::card([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height), -24.0]));
                    }).absolute().inset_0())
                    .child(div().absolute().top_0().bottom_0().left(px(6.0)).right(px(6.0)).overflow_hidden().flex().items_center().child(chips)),
            ).into_any_element()
        } else { chips };
        let header = div().id("models-header").flex_none().flex().flex_col().gap(px(12.0))
            .child(div().px(px(SIDE)).flex().flex_col().gap(px(4.0))
                .child(div().ty(Type::H1).text_color(c(t.text())).child("Models"))
                .child(txt(Type::Details, c(t.text_dim()), sub)))
            .child(chips);
        // The tab body crossfades as the tab changes (nothing pops).
        let body: Vec<AnyElement> = match sel { 0 => self.models_live(&t, live), 1 => self.models_list(&t, live), _ => self.models_history(&t) };
        let lv = self.tog(270, sel as u64, true).clamp(0.0, 1.0);
        let list = div().id("models-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.models.scroll)
            .child(div().px(px(SIDE)).pt(px(12.0)).pb(px(bottom + 16.0)).flex().flex_col().gap(px(32.0)).opacity(lv).children(body));
        div().id("models-page").size_full().relative().when(!paper, |d| d.bg(c(t.bg()))).pt(px(top)).flex().flex_col().text_color(c(t.text()))
            .children(self.a11y.mark("models-page", tang_core::a11y::Role::Pane, "Models", 0))
            .child(header).child(if paper { super::feed_view::list_edges(list.into_any_element(), 0.0) } else { list.into_any_element() }).into_any_element()
    }

    fn models_live(&self, t: &Theme, live: Option<(&'static str, &'static str, i64)>) -> Vec<AnyElement> {
        let s = &self.models.s;
        let runs = &self.models.runs;
        let now = mm::now_ms();
        let tz = self.models_tz();
        let dim = c(t.text_dim());
        // Now: the running job, else the last run.
        let mut now_card = self.models_card(t, "models-now");
        match (live, runs.last()) {
            (Some((_, task, since)), _) => {
                now_card = now_card
                    .child(div().flex().items_center().gap(px(8.0)).child(div().size(px(8.0)).rounded(px(4.0)).bg(c(t.accent())))
                        .child(txt(Type::Details, dim, format!("Workin\u{2019} on {} \u{b7} {}", task.to_lowercase(), mm::SMART.name))))
                    .child(div().flex().items_baseline().gap(px(8.0)).child(txt(Type::H2, c(t.text()), dur((now - since).max(0) as u64))).child(txt(Type::Details, dim, "so far")));
            }
            (None, Some(r)) => {
                now_card = now_card
                    .child(txt(Type::Details, dim, format!("Last ran {} \u{b7} {}", ago(now - r.at_ms), mm::SMART.name)))
                    .child(div().flex().items_baseline().gap(px(8.0)).child(txt(Type::H2, c(t.text()), format!("{:.0}", r.rate()))).child(txt(Type::Details, dim, "items/s")))
                    .child(txt(Type::Details, dim, format!("{} \u{b7} {} embedded \u{b7} {}", r.task, r.items, dur(r.ms))));
            }
            (None, None) => {
                now_card = now_card
                    .child(txt(Type::H4, c(t.text()), "Nothang\u{2019}s run yet"))
                    .child(txt(Type::Details, dim, "Smart topics runs after a feed refresh once it\u{2019}s on in Feed settings."));
            }
        }
        // Phone: what Tang itself costs right now.
        let mut phone = self.models_card(t, "models-phone").child(self.models_head(t, "Tang on this phone", &format!("{} cores", mm::cores())));
        if let Some(p) = s.cpu {
            let hist: Vec<f32> = s.hist.iter().copied().collect();
            let peak = hist.iter().copied().fold(5.0f32, f32::max);
            // The last minute of CPU, in a latex well (like the mock's sparkline cup).
            let out = self.paper_cards.clone();
            let paper = self.glass_menus();
            let bars = div().relative().h(px(48.0)).w_full().rounded(px(16.0)).p(px(8.0))
                .when(!paper, |d| d.bg(c(super::popup::muted(t))))
                .when(paper, |d| d.child(canvas(|_, _, _| {}, move |b, _, _, _| {
                    out.borrow_mut().push(super::emboss_proto::card([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), -16.0]));
                }).absolute().inset_0()))
                .child(div().size_full().flex().items_end().gap(px(1.0))
                    .children((0..HIST).map(|i| {
                        let v = hist.len().checked_sub(HIST - i).and_then(|j| hist.get(j)).copied().unwrap_or(0.0);
                        let h = (v / peak).clamp(0.0, 1.0);
                        div().flex_1().h(gpui::relative(h)).min_h(px(if v > 0.0 { 2.0 } else { 0.0 })).rounded(px(1.0)).bg(c(t.accent()))
                    })));
            phone = phone.child(self.models_meter(t, "CPU", format!("{p:.0} %"), p / 100.0)).child(bars);
        } else {
            phone = phone.child(self.models_row(t, "CPU", "measurin\u{2019}\u{2026}".into()));
        }
        if let (Some(r), Some(tot)) = (s.rss, s.total) {
            phone = phone.child(self.models_meter(t, "Memory", format!("{} of {}", mb(r), gb(tot)), r as f32 / tot as f32));
        }
        if let Some(b) = s.battery {
            if let Some(tc) = b.temp_c {
                let feel = if tc < 35.0 { "cool" } else if tc < 42.0 { "warm" } else { "hot" };
                phone = phone.child(self.models_meter(t, "Heat", format!("{tc:.0} \u{b0}C \u{b7} {feel}"), (tc - 20.0) / 30.0));
            }
            phone = phone.child(self.models_meter(t, "Battery", format!("{} %{}", b.level, if b.plugged { " \u{b7} plugged in" } else { "" }), b.level as f32 / 100.0));
        }
        // Recent runs, newest first.
        let mut recent = self.models_card(t, "models-recent").child(self.models_head(t, "Recent runs", ""));
        if runs.is_empty() {
            recent = recent.child(txt(Type::Details, dim, "None yet."));
        }
        for r in runs.iter().rev().take(5) {
            // Today: the clock time; older: how long ago (a bare time reads as today).
            let same_day = (r.at_ms / 1000 + tz).div_euclid(86_400) == (now / 1000 + tz).div_euclid(86_400);
            let when = if same_day { tang_core::clock::time(r.at_ms / 1000 + tz) } else { ago(now - r.at_ms) };
            let rate = if r.ok { format!("{:.0} /s", r.rate()) } else { "failed".into() };
            recent = recent.child(div().flex().items_center().gap(px(12.0))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                    .child(txt(Type::Details, c(t.text()), format!("{} \u{b7} {}", r.task, r.items)))
                    .child(txt(Type::Details, dim, format!("{when} \u{b7} {} \u{b7} {}", r.why, dur(r.ms)))))
                .child(txt(Type::Details, c(t.text()), rate)));
        }
        vec![now_card.into_any_element(), phone.into_any_element(), recent.into_any_element()]
    }

    fn models_list(&self, t: &Theme, live: Option<(&'static str, &'static str, i64)>) -> Vec<AnyElement> {
        let dim = c(t.text_dim());
        let paper = self.glass_menus();
        let chip = |id: &'static str, label: &str| {
            // A small raised paper chip (state, not a button).
            let base = div().id(id).relative().rounded(px(16.0)).px(px(12.0)).py(px(6.0)).flex_none();
            let base = if paper { base.child(super::feed_view::paper_bump(self.paper_cards.clone(), 16.0)) } else { base.bg(c(super::popup::muted(t))) };
            base.child(txt(Type::Details, c(t.text()), label.to_string()))
        };
        let fd = tang_feed::smart::dir(&tang_android_bridge::feed::dir(&tang_android_bridge::actions::files_dir()));
        let installed = tang_feed::smart::installed(&tang_android_bridge::feed::dir(&tang_android_bridge::actions::files_dir()));
        let runs = &self.models.runs;
        let now = mm::now_ms();
        let last = runs.last().map_or("Hasn\u{2019}t run yet".to_string(), |r| format!("Last ran {}", ago(now - r.at_ms)));
        let state = if live.is_some() { "Running" } else if installed { "Ready" } else { "Not installed" };
        let size = if installed { format!(" \u{b7} {}", mb(dir_bytes(&fd))) } else { String::new() };
        let row = |id: &'static str, name: &str, role: String, stats: String, st: &'static str, chip_id: &'static str| {
            self.models_card(t, id).child(div().flex().items_center().gap(px(12.0))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
                    .child(txt(Type::H4, c(t.text()), name.to_string()))
                    .child(txt(Type::Details, dim, role))
                    .child(txt(Type::Details, dim, stats)))
                .child(chip(chip_id, st)))
        };
        vec![
            row("models-smart", mm::SMART.name, format!("{}{size}", mm::SMART.role), last, state, "models-smart-state").into_any_element(),
            row("models-voice", "Phone voice", "Read aloud \u{b7} the phone\u{2019}s offline voice".into(), "Runs in Android\u{2019}s speech engine".into(), "System", "models-voice-state").into_any_element(),
            row("models-later", "Summary + transcripts", "The Lowdown summary and call transcripts".into(), "They show up here when they land".into(), "Not here yet", "models-later-state").into_any_element(),
            txt(Type::Details, dim, "Models only run on this phone. Nothang leaves it.").into_any_element(),
        ]
    }

    fn models_history(&self, t: &Theme) -> Vec<AnyElement> {
        let dim = c(t.text_dim());
        let runs = &self.models.runs;
        let tz = self.models_tz() * 1000;
        let day = |ms: i64| (ms + tz).div_euclid(86_400_000);
        let now = mm::now_ms();
        let today = day(now);
        let start = today * 86_400_000 - tz;
        let td = mm::totals(runs, start, now + 1);
        let wk = mm::totals(runs, start - 7 * 86_400_000, start);
        let avg = |x: u64| x as f64 / 7.0;
        let cell = |label: &'static str, v: String, d: String| div().flex_1().flex().flex_col().gap(px(2.0))
            .child(txt(Type::Details, dim, label)).child(txt(Type::H2, c(t.text()), v)).child(txt(Type::Details, dim, d));
        let today_card = self.models_card(t, "models-today").child(self.models_head(t, "Today", "vs. 7-day average"))
            .child(div().flex().gap(px(12.0))
                .child(cell("Runs", td.runs.to_string(), format!("avg {:.1}", avg(wk.runs))))
                .child(cell("Items", td.items.to_string(), format!("avg {:.0}", avg(wk.items)))))
            .child(div().flex().gap(px(12.0))
                .child(cell("Model time", dur(td.ms), format!("avg {}", dur(avg(wk.ms) as u64))))
                .child(cell("Rate", if td.ms > 0 { format!("{:.0} /s", td.items as f64 * 1000.0 / td.ms as f64) } else { "\u{2014}".into() }, "items per second".into())));
        // Runs by day, 5 weeks, oldest first (left to right, top to bottom).
        let per = mm::per_day(runs, today, 35, day);
        let top = per.iter().copied().max().unwrap_or(0).max(1);
        let grid = div().flex().flex_col().gap(px(4.0)).children((0..5).map(|w| div().flex().gap(px(4.0)).children((0..7).map(|d| {
            let n = per[w * 7 + d];
            let q = div().w(px(32.0)).h(px(16.0)).rounded(px(4.0));
            if n == 0 { q.bg(c(super::popup::muted(t))) } else { q.bg(c(t.accent())).opacity(0.25 + 0.75 * n as f32 / top as f32) }
        }))));
        let heat = self.models_card(t, "models-heat").child(self.models_head(t, "Runs by day", "Last 5 weeks")).child(grid);
        // Items by task, last 7 days.
        let mut by: Vec<(String, u64)> = Vec::new();
        for r in runs.iter().filter(|r| r.at_ms >= start - 6 * 86_400_000) {
            match by.iter_mut().find(|(k, _)| *k == r.task) { Some(e) => e.1 += r.items, None => by.push((r.task.clone(), r.items)) }
        }
        by.sort_by(|a, b| b.1.cmp(&a.1));
        let sum: u64 = by.iter().map(|x| x.1).sum::<u64>().max(1);
        let mut tasks = self.models_card(t, "models-tasks").child(self.models_head(t, "Items by task", "This week"));
        if by.is_empty() { tasks = tasks.child(txt(Type::Details, dim, "None yet.")); }
        for (k, n) in &by {
            tasks = tasks.child(self.models_meter(t, k, format!("{n} \u{b7} {:.0} %", *n as f64 * 100.0 / sum as f64), *n as f32 / sum as f32));
        }
        vec![today_card.into_any_element(), heat.into_any_element(), tasks.into_any_element()]
    }
}
