//! Smart topics UI (Phase 7.5): opt-in sheet, download, topic chips → topic filter,
//! "More like this". The vectors come from the charging job (`android-bridge::feed`).
use super::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tang_feed::smart::{self, Key, Topic};

#[derive(Default)]
pub(super) struct SmartUi {
    vecs: Option<Arc<HashMap<Key, Vec<f32>>>>,
    loading: bool,
    topics: Vec<Topic>,
    /// Active topic filter: label + its articles.
    pub(super) topic: Option<(String, HashSet<Key>)>,
    dl: Option<Arc<Dl>>,
    err: Option<String>,
    confirm_off: bool,
}

struct Dl { done: AtomicU64, cancel: AtomicBool, result: Mutex<Option<Result<(), String>>> }

fn mb(b: u64) -> String { format!("{:.0} MB", b as f64 / 1e6) }

fn feed_dir() -> std::path::PathBuf { br::dir(&actions::files_dir()) }

impl LauncherView {
    pub(crate) fn feed_smart_on(&self) -> bool { self.feed.prefs.smart_topics && smart::installed(&feed_dir()) }

    pub(crate) fn feed_smart_open(&mut self, cx: &mut Context<Self>) {
        self.feed.smart.err = None;
        self.feed.smart.confirm_off = false;
        self.feed.screen = Screen::Smart;
        self.feed_smart_load(cx);
    }

    /// Vectors (and topics) from the store, in the background.
    pub(super) fn feed_smart_load(&mut self, cx: &mut Context<Self>) {
        if self.feed.smart.loading || !self.feed_smart_on() { return }
        let Some(eng) = self.feed.eng.clone() else { return };
        self.feed.smart.loading = true;
        let entries = self.feed.entries.clone();
        let task = cx.background_executor().spawn(async move {
            let v = eng.lock().unwrap().store.vectors().unwrap_or_default();
            let topics = smart::topics(&entries, &v);
            (Arc::new(v), topics)
        });
        cx.spawn(async move |this, cx| {
            let (v, topics) = task.await;
            let _ = this.update(cx, |me, cx| { me.feed.smart.vecs = Some(v); me.feed.smart.topics = topics; me.feed.smart.loading = false; cx.notify(); });
        }).detach();
    }

    fn feed_smart_download(&mut self, cx: &mut Context<Self>) {
        if self.feed.smart.dl.is_some() { return }
        let dl = Arc::new(Dl { done: AtomicU64::new(0), cancel: AtomicBool::new(false), result: Mutex::new(None) });
        self.feed.smart.dl = Some(dl.clone());
        self.feed.smart.err = None;
        let d2 = dl.clone();
        std::thread::Builder::new().name("smart-dl".into()).spawn(move || {
            let r = smart::download(&feed_dir(), &|done, _| d2.done.store(done, Ordering::Relaxed), &d2.cancel);
            *d2.result.lock().unwrap() = Some(r);
        }).ok();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let fin = dl.result.lock().unwrap().take();
            let gone = this.update(cx, |me, cx| {
                if let Some(r) = fin.clone() {
                    me.feed.smart.dl = None;
                    match r {
                        Ok(()) => {
                            me.feed.prefs.smart_topics = true;
                            me.feed_save_prefs();
                            flog::event(&["smart", "installed"]);
                            br::configure_smart_job(true);
                            me.feed_smart_on_demand(cx);
                        }
                        Err(e) => me.feed.smart.err = Some(e),
                    }
                }
                cx.notify();
            }).is_err();
            if gone || fin.is_some() { break }
        }).detach();
    }

    /// While plugged in, embed new articles right away (unplugged, the hourly SmartJob does it).
    pub(super) fn feed_smart_on_demand(&mut self, cx: &mut Context<Self>) {
        if !self.feed_smart_on() || !br::charging() { return }
        let files = actions::files_dir();
        let task = cx.background_executor().spawn(async move { br::smart_run(&files, "refresh") });
        cx.spawn(async move |this, cx| {
            if task.await.is_some_and(|p| p.embedded > 0) {
                let _ = this.update(cx, |me, cx| { me.feed.smart.vecs = None; me.feed_smart_load(cx); });
            }
        }).detach();
    }

    /// Feed reset "Start over": cancel a download in flight and drop all smart UI state.
    pub(super) fn feed_smart_forget(&mut self) {
        if let Some(d) = self.feed.smart.dl.take() { d.cancel.store(true, Ordering::Relaxed) }
        self.feed.smart = SmartUi::default();
    }

    fn feed_smart_off(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.feed.smart.dl.take() { d.cancel.store(true, Ordering::Relaxed) }
        self.feed.prefs.smart_topics = false;
        self.feed_save_prefs();
        br::configure_smart_job(false);
        let dir = feed_dir();
        let r = match &self.feed.eng { Some(e) => smart::remove(&dir, &e.lock().unwrap().store), None => Ok(()) };
        self.feed.smart = SmartUi { err: r.err(), ..Default::default() };
        flog::event(&["smart", "removed"]);
        self.feed_rerank();
        cx.notify();
    }

    /// Topic filter, applied after ranking.
    /// Lowdown smart picks: go to the Feed page with the topic card filtering to `keys`.
    pub(crate) fn feed_show_reads(&mut self, label: String, keys: Vec<Key>) {
        let Some(id) = self.pager_state().0.into_iter().find(|(_, k)| *k == tang_core::pager::PageKind::Feed).map(|(id, _)| id) else { return };
        self.feed.smart.topic = Some((label, keys.into_iter().collect()));
        self.go_page_animated(&id);
        self.feed_rerank();
    }

    pub(super) fn feed_smart_filter(&mut self) {
        if let Some((_, keys)) = &self.feed.smart.topic {
            self.feed.ranked.retain(|r| keys.contains(&smart::key(&r.entry)));
        }
    }

    pub(super) fn feed_smart_card(&mut self, t: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (label, keys) = self.feed.smart.topic.clone()?;
        Some(tang_ui::inset_card(t).id("feed-topic").p_4().flex().items_center().gap_2()
            .child(div().flex_1().min_w_0().flex().flex_col()
                .child(rt(Type::H4, c(t.text()), format!("Topic: {label}")))
                .child(dm(Type::Details, c(t.text_dim()), format!("{} articles hang together here", keys.len()))))
            .child(div().id("feed-topic-clear").h(px(36.0)).px_4().map(|d| tang_ui::pill_key(d, 18.0, t.text(), t.bg())).flex().items_center()
                .child(dm(Type::P, c(if tang_ui::skin::on() { t.text() } else { t.bg() }), "Show all"))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.smart.topic = None; v.feed_rerank(); cx.notify(); })))
            .into_any_element())
    }

    pub(super) fn feed_sheet_smart(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let on = self.feed_smart_on();
        let total = smart::download_bytes();
        let mut d = div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, "Smart topics", "Groups your library by meanin', not just tags. Bang!"));
        let info = |id: &'static str, k: &str, v: String| div().id(id).px_5().min_h(px(40.0)).py_1().flex().items_center().gap_3()
            .child(div().w(px(80.0)).flex_none().child(dm(Type::Details, c(t.text_dim()), k.to_uppercase())))
            .child(div().flex_1().min_w_0().child(dm(Type::P, c(t.text()), v)));
        d = d.child(info("fsm-model", "Model", "all-MiniLM-L6-v2 · int8 · ONNX Runtime".into()))
            .child(info("fsm-dl", "Download", format!("Once, {} from the tang-models release only · checksums pinned", mb(total))))
            .child(info("fsm-runs", "Runs", "Right after new articles while plugged in; about hourly on battery (not when low)".into()))
            .child(info("fsm-privacy", "Privacy", "Vectors stay on this phone. Nothin' leaves, no shebang.".into()));
        if let Some(e) = self.feed.smart.err.clone() {
            d = d.child(div().px_5().child(dm(Type::P, c(t.danger()), format!("That went bang: {e}"))));
        }
        if let Some(dl) = self.feed.smart.dl.clone() {
            let done = dl.done.load(Ordering::Relaxed);
            let frac = (done as f32 / total.max(1) as f32).clamp(0.0, 1.0);
            return d.child(div().px_5().pt_2().flex().flex_col().gap_1()
                    .child(dm(Type::Details, c(t.text_dim()), format!("Downloadin' {} of {}", mb(done), mb(total))))
                    // Progress bar, then ✕ (Cancel) at its end.
                    .child(div().flex().items_center().gap_1().mr(px(-12.0))
                        .child(div().flex_1().h(px(6.0)).rounded(px(3.0)).bg(c(popup::muted(t))).child(div().h_full().w(gpui::relative(frac)).rounded(px(3.0)).bg(c(t.accent()))))
                        .child(self.icon_btn("fsm-cancel", "", "Cancel", tang_ui::glyph::Glyph::Close, t.text(), 48.0)
                            .on_click(cx.listener(|v, _, _w, cx| { if let Some(d) = &v.feed.smart.dl { d.cancel.store(true, Ordering::Relaxed) } cx.notify(); })))))
                .into_any_element();
        }
        if !on {
            return d.child(self.sheet_button(t, "fsm-get", format!("Download {}", mb(total))).on_click(cx.listener(|v, _, _w, cx| { v.feed_smart_download(cx); cx.notify(); })))
                .child(self.sheet_row(t, "fsm-not-now", "Not now".into(), String::new(), false)
                    .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Settings; cx.notify(); })))
                .into_any_element();
        }
        let count = self.feed.smart.vecs.as_ref().map(|v| v.len());
        let status = match count {
            None => "Countin' vectors…".to_string(),
            Some(0) => "No vectors yet · the first pass runs within the hour, or right away when plugged in".into(),
            Some(n) => format!("{n} of {} articles have a vector", self.feed.entries.len()),
        };
        d = d.child(div().px_5().pt_2().child(dm(Type::Details, c(t.text_dim()), status)))
            .child(div().px_5().pt_2().child(dm(Type::Details, c(t.text_dim()), "TOPICS FOUND IN YOUR LIBRARY")));
        let mut chips = div().px_5().flex().flex_wrap().gap_1();
        for (k, tp) in self.feed.smart.topics.iter().enumerate() {
            let active = self.feed.smart.topic.as_ref().is_some_and(|(l, _)| *l == tp.label);
            let tp2 = tp.clone();
            chips = chips.child(div().id(("fsm-topic", k)).h(px(32.0)).px_3().rounded(px(16.0)).map(|d| if tang_ui::skin::on() { d.relative().child(tang_ui::skin::piece(16.0, if active { tang_ui::skin::Kind::Well } else { tang_ui::skin::Kind::Raised })) } else { d.border_2().border_color(c(if active { t.accent() } else { t.text() })).when(active, |d| d.bg(c(t.accent()))) }).flex().items_center()
                .child(dm(Type::Details, c(if active { if tang_ui::skin::on() { t.accent() } else { t.bg() } } else { t.text() }), format!("{} · {}", tp.label, tp.keys.len())))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.feed.smart.topic = Some((tp2.label.clone(), tp2.keys.iter().cloned().collect()));
                    v.feed.screen = Screen::List;
                    v.feed_rerank();
                    cx.notify();
                })));
        }
        if self.feed.smart.topics.is_empty() && count.is_some() {
            chips = chips.child(dm(Type::P, c(t.text_dim()), "Not enough vectors to hang topics on yet."));
        }
        d = d.child(chips);
        let off_label = if self.feed.smart.confirm_off { "Tap again: delete the model and vectors" } else { "Turn smart topics off" };
        d.child(self.sheet_row(t, "fsm-off", off_label.into(), format!("Deletes the {} model and every vector", mb(total)), self.feed.smart.confirm_off)
                .on_click(cx.listener(|v, _, _w, cx| {
                    if v.feed.smart.confirm_off { v.feed_smart_off(cx) } else { v.feed.smart.confirm_off = true }
                    cx.notify();
                })))
            .into_any_element()
    }

    pub(super) fn feed_open_similar(&mut self, i: usize, cx: &mut Context<Self>) {
        self.feed.menu = None;
        self.feed.screen = Screen::Similar(i);
        if self.feed.smart.vecs.is_none() { self.feed_smart_load(cx) }
    }

    pub(super) fn feed_sheet_similar(&mut self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(r) = self.feed.ranked.get(i).cloned() else { return div().into_any_element() };
        let mut d = div().flex().flex_col().gap_1().child(self.sheet_title(t, "More like this thang", &r.entry.item.title));
        let Some(vecs) = self.feed.smart.vecs.clone() else { return d.child(div().px_5().child(dm(Type::P, c(t.text_dim()), "Loadin' vectors…"))).into_any_element() };
        if !vecs.contains_key(&smart::key(&r.entry)) {
            return d.child(div().px_5().child(dm(Type::P, c(t.text_dim()), "This one has no vector yet. It gets one within the hour. Hang tight."))).into_any_element();
        }
        let subs = self.feed_subs();
        let sim: Vec<(Entry, f32)> = smart::similar(&smart::key(&r.entry), &self.feed.entries, &vecs, 10, 0.35).into_iter().map(|(e, s)| (e.clone(), s)).collect();
        if sim.is_empty() { d = d.child(div().px_5().child(dm(Type::P, c(t.text_dim()), "Nothin' close enough in your library. Dang."))) }
        for (k, (e, s)) in sim.into_iter().enumerate() {
            let feed = subs.iter().find(|x| x.url == e.item.feed_url).map(|x| x.title.clone()).unwrap_or_else(|| host_of(&e.item.feed_url));
            let key = smart::key(&e);
            let link = e.item.link.clone();
            d = d.child(self.sheet_row(t, ("fsim", k), e.item.title.clone(), format!("{feed} · {:.0}% alike", s * 100.0), false)
                .on_click(cx.listener(move |v, _, _w, cx| {
                    match v.feed.ranked.iter().position(|r| smart::key(&r.entry) == key) {
                        Some(j) => v.feed_open_item(j, cx),
                        None => { if let Some(l) = &link { br::open_url(l, true); } }
                    }
                    cx.notify();
                })));
        }
        d.into_any_element()
    }
}
