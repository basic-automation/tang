//! Read this thang (docs/design/read-aloud.md): the reader's play control, the mini player,
//! the highlight hook and the "Read aloud" group in Feed settings.
//!
//! Text prep, the queue and resume live in `tang_feed::speak` (tested); the engine is
//! `ReadAloud.java` (phone voice, MediaSession, focus, foreground service) behind
//! `tang_android_bridge::speak`. Nothing here synthesises: script building and polling run
//! on the background executor and the UI thread only mirrors the chunk index (120 Hz rule).
use super::*;
use tang_android_bridge::speak as eng;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tang_feed::speak::{self as sp, Cmd, Player, Source, State};

/// What "Hear it" says.
const SAMPLE_LINE: &str = "Dang! This is how I sound reading your thangs.";

#[derive(Default)]
pub(crate) struct SpeakUi {
    /// Article being read: (feed_url, item key).
    key: Option<(String, String)>,
    title: String,
    pub(super) script: Option<Arc<sp::Script>>,
    player: Option<Player>,
    polling: bool,
    err: Option<String>,
    voices: Vec<eng::Voice>,
    dl: Option<Arc<Dl>>,
    dl_err: Option<String>,
    /// Chunk the reader last scrolled to follow, and the running follow-scroll (from, to, at).
    followed: Option<usize>,
    follow: Option<(f32, f32, Instant)>,
    /// The user scrolled the reader away while it was reading: stop following
    /// until the player's crosshair (or a new start / jump) snaps it back.
    pub(super) unfollowed: bool,
    /// Bottom inset the player was last docked above (it sits at inset + 12, PLAYER_H tall).
    pub(super) inset: f32,
    /// A "Hear it" sample may be playing.
    pub(super) sampling: bool,
}

/// Mini player height (two rows) and its gap above the nav inset; the reader pads by this.
pub(super) const PLAYER_H: f32 = 96.0;

/// Engine commands run in order on one worker thread: Play (a JNI call that copies the
/// script) stays off the frame, and a quick Stop can never overtake the Play before it.
fn send(f: impl FnOnce() + Send + 'static) {
    static Q: std::sync::OnceLock<Mutex<mpsc::Sender<Box<dyn FnOnce() + Send>>>> = std::sync::OnceLock::new();
    let q = Q.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::Builder::new().name("speak-cmd".into()).spawn(move || { for f in rx { f() } }).ok();
        Mutex::new(tx)
    });
    let _ = q.lock().unwrap().send(Box::new(f));
}

struct Dl { done: AtomicU64, cancel: AtomicBool, result: Mutex<Option<Result<(), String>>> }

fn feed_dir() -> std::path::PathBuf { br::dir(&actions::files_dir()) }
fn resume_key(feed_url: &str, key: &str) -> String { format!("{feed_url}\u{1f}{key}") }
// A speed saved before the 3x cap reads (and plays) as 3x.
fn rate_label(r: f32) -> String { format!("{}x", (r.min(3.0) * 100.0).round() / 100.0) }


impl SpeakUi {
    /// The mini player is up (reading or paused, not finished/stopped).
    pub(crate) fn active(&self) -> bool { self.player.as_ref().is_some_and(|p| matches!(p.state, State::Playing | State::Paused)) }
}

impl LauncherView {
    fn speak_is_this(&self, e: &Entry) -> bool {
        self.feed.speak.key.as_ref().is_some_and(|(f, k)| *f == e.item.feed_url && *k == e.item.key)
    }

    /// Header "Read aloud": play/pause this article, or start it (from its saved place).
    pub(super) fn feed_speak_tap(&mut self, cx: &mut Context<Self>) {
        let Some((e, Some(Ok(_)), _)) = self.feed.article.as_ref().map(|x| (x.0.clone(), x.1.clone(), ())) else { return };
        if self.speak_is_this(&e) && self.feed.speak.player.as_ref().is_some_and(|p| p.state != State::Done) {
            self.feed_speak_cmd(|p| p.toggle(), cx);
            return;
        }
        self.feed_speak_start(None, cx);
    }

    /// Tapped a sentence in the reader (block `bi`, byte `at` of its plain text):
    /// read aloud from that sentence, starting read-aloud if it isn't running.
    pub(super) fn feed_speak_jump(&mut self, bi: usize, at: usize, cx: &mut Context<Self>) {
        self.feed_speak_jump_to(Source::Block(bi), at, cx)
    }

    /// Two presses on the same target within 400 ms: true on the second.
    pub(super) fn feed_speak_dbl_down(&mut self, key: usize) -> bool {
        let now = Instant::now();
        let dbl = self.feed.speak_down.is_some_and(|(k, t0)| k == key && now.duration_since(t0).as_millis() < 400);
        self.feed.speak_down = if dbl { None } else { Some((key, now)) };
        dbl
    }

    /// Double-tapped the title, a heading or a sentence: read aloud from there.
    pub(super) fn feed_speak_jump_to(&mut self, src: Source, at: usize, cx: &mut Context<Self>) {
        let Some(e) = self.feed.article.as_ref().map(|x| x.0.clone()) else { return };
        if self.speak_is_this(&e) {
            if let (Some(s), Some(_)) = (self.feed.speak.script.clone(), self.feed.speak.player.as_ref()) {
                let Some(i) = sp::chunk_at(&s, src, at) else { return };
                flog::event(&["speak", "jump", &i.to_string()]);
                self.feed_speak_cmd(|p| p.jump(i), cx);
                self.feed_speak_refollow();
                return;
            }
        }
        self.feed_speak_start(Some((src, at)), cx);
    }

    /// Build this article's script and play it from `jump` (a tapped sentence) or its saved place.
    fn feed_speak_start(&mut self, jump: Option<(Source, usize)>, cx: &mut Context<Self>) {
        let Some((e, Some(Ok(a)), _)) = self.feed.article.as_ref().map(|x| (x.0.clone(), x.1.clone(), ())) else { return };
        self.feed_speak_stop();
        let opts = sp::Options { read_code: self.feed.prefs.read_code };
        let eng_store = self.feed.eng.clone();
        let rkey = resume_key(&e.item.feed_url, &e.item.key);
        let title = e.item.title.clone();
        let author = e.item.author.clone();
        self.feed.speak.key = Some((e.item.feed_url.clone(), e.item.key.clone()));
        self.feed.speak.title = title.clone();
        self.feed.speak.err = None;
        self.feed_speak_refollow();
        let task = cx.background_executor().spawn(async move {
            // Same author the reader shows: the feed's, else the page's byline.
            let by = author.or_else(|| a.byline.clone());
            let s = sp::build_script(Some(&title), by.as_deref(), &a, opts);
            let saved = eng_store.and_then(|e| sp::load_resume(&e.lock().unwrap().store, &rkey));
            let from = jump.and_then(|(src, at)| sp::chunk_at(&s, src, at)).unwrap_or_else(|| sp::resume_index(&s, saved));
            (Arc::new(s), from)
        });
        cx.spawn(async move |this, cx| {
            let (s, from) = task.await;
            let _ = this.update(cx, |v, cx| {
                if !v.feed.speak.key.as_ref().is_some_and(|(f, k)| *f == e.item.feed_url && *k == e.item.key) { return }
                v.feed.speak.script = Some(s.clone());
                v.feed.speak.player = Some(Player::new(s.chunks.len(), from));
                flog::event(&["speak", "start", &from.to_string()]);
                v.feed_speak_cmd(|p| if jump.is_some() { p.jump(from) } else { p.play() }, cx);
                if jump.is_some() { v.feed_speak_refollow(); }
            });
        }).detach();
    }

    /// Apply a player transition and send its engine command.
    fn feed_speak_cmd(&mut self, f: impl FnOnce(&mut Player) -> Cmd, cx: &mut Context<Self>) {
        let Some(p) = self.feed.speak.player.as_mut() else { return };
        let cmd = f(p);
        match cmd {
            Cmd::PlayFrom(i) => {
                let Some(s) = self.feed.speak.script.clone() else { return };
                let chunks: Vec<String> = s.chunks.iter().map(|c| c.text.clone()).collect();
                let name = self.feed.speak.key.as_ref().map(|(f, _)| self.feed_subs().iter().find(|s| s.url == *f).map(|s| s.title.clone()).unwrap_or_else(|| host_of(f))).unwrap_or_default();
                let (rate, mut voice, title) = (self.feed.prefs.read_rate.min(3.0), self.feed.prefs.read_voice.clone(), self.feed.speak.title.clone());
                if sp::effective_voice(&voice, sp::voice_installed(&feed_dir())).is_none() { voice.clear() }
                send(move || { eng::start(&chunks, i, rate, &voice, &title, &name); });
            }
            Cmd::Pause => { send(eng::pause); self.feed_speak_save(); }
            Cmd::Resume => send(eng::resume),
            Cmd::Stop => { send(eng::stop); self.feed_speak_save(); }
            Cmd::None => {}
        }
        self.feed_speak_poll(cx);
        cx.notify();
    }

    /// Mirror the engine's chunk index: ~8 Hz while reading so the highlight keeps up with the
    /// voice, every 2 s while paused (only to notice a resume from the notification / headset).
    /// Renders only when something moved.
    fn feed_speak_poll(&mut self, cx: &mut Context<Self>) {
        if self.feed.speak.polling || !self.feed.speak.active() { return }
        self.feed.speak.polling = true;
        cx.spawn(async move |this, cx| loop {
            let paused = this.update(cx, |v, _| v.feed.speak.player.as_ref().is_some_and(|p| p.state == State::Paused)).unwrap_or(false);
            cx.background_executor().timer(Duration::from_millis(if paused { 2000 } else { 120 })).await;
            let st = cx.background_executor().spawn(async { eng::poll() }).await;
            let keep = this.update(cx, |v, cx| {
                let Some(p) = v.feed.speak.player.as_mut() else { v.feed.speak.polling = false; return false };
                let before = (p.index, p.state);
                match st.state {
                    eng::PLAYING => p.on_chunk(st.index),
                    eng::DONE if p.state == State::Playing => { p.on_done(); v.feed_speak_save(); flog::event(&["speak", "done"]); }
                    eng::ERROR if p.state == State::Playing => {
                        p.stop();
                        v.feed.speak.err = Some("No offline voice on this phone, dang. Add one in Android's text-to-speech settings.".into());
                    }
                    // The notification / headset / focus loss paused or stopped it.
                    eng::PAUSED if p.state == State::Playing => { p.on_chunk(st.index); let _ = p.pause(); v.feed_speak_save(); }
                    eng::IDLE if p.state == State::Playing => { p.on_chunk(st.index); let _ = p.stop(); v.feed_speak_save(); }
                    _ => {}
                }
                let p = v.feed.speak.player.as_ref().unwrap();
                if (p.index, p.state) != before { cx.notify() }
                let go = v.feed.speak.active();
                if !go { v.feed.speak.polling = false }
                go
            }).unwrap_or(false);
            if !keep { break }
        }).detach();
    }

    fn feed_speak_save(&self) {
        let (Some((f, k)), Some(s), Some(p), Some(e)) = (self.feed.speak.key.clone(), self.feed.speak.script.clone(), self.feed.speak.player.clone(), self.feed.eng.clone()) else { return };
        let r = p.resume(s.hash);
        std::thread::spawn(move || { let _ = sp::save_resume(&e.lock().unwrap().store, &resume_key(&f, &k), r); });
    }

    /// Stop reading (saves the place). Exits via the mini player's presence.
    pub(super) fn feed_speak_stop(&mut self) {
        if let Some(p) = self.feed.speak.player.as_mut() {
            if p.state != State::Idle { let _ = p.stop(); send(eng::stop); }
        }
        self.feed_speak_save();
        self.feed.speak.player = None;
    }

    /// Feed reset "Start over": stop, cancel a voice download, drop state.
    pub(super) fn feed_speak_forget(&mut self) {
        self.feed_speak_stop();
        if let Some(d) = self.feed.speak.dl.take() { d.cancel.store(true, Ordering::Relaxed) }
        self.feed.speak = SpeakUi::default();
    }

    /// Highlight hook for the reader: the sentences drawn in block `bi` as (byte range into the
    /// block's plain text, α). The outgoing sentence fades out while the new one fades in
    /// (`fx.feed_speak_hl` crossfade), so nothing blinks or pops.
    pub(super) fn feed_speak_ranges(&self, bi: usize) -> Vec<(std::ops::Range<usize>, f32)> {
        self.feed_speak_ranges_of(Source::Block(bi))
    }

    /// Spoken byte ranges (and crossfade α) inside one script source: the title, a heading or a
    /// paragraph. Headings and the title highlight too (they used to have no hook, so a heading
    /// or the title being read showed nothing while the player counted on).
    pub(super) fn feed_speak_ranges_of(&self, src: Source) -> Vec<(std::ops::Range<usize>, f32)> {
        let Some(e) = self.feed.article.as_ref().map(|a| &a.0) else { return vec![] };
        let Some(s) = self.feed.speak.script.as_ref().filter(|_| self.speak_is_this(e)) else { return vec![] };
        // motion: static (byte ranges, not children; α comes from fx.feed_speak_hl)
        self.fx.feed_speak_hl.items(&self.fx.a, self.fx.ds())
            .filter_map(|(i, l)| { let ch = s.chunks.get(i?)?; (ch.source == src).then(|| (ch.start..ch.end, l.alpha.clamp(0.0, 1.0))) })
            .collect()
    }

    /// Chunk index the highlight follows (the crossfade key; None fades it out).
    pub(crate) fn feed_speak_index(&self) -> Option<usize> {
        // motion: static (an index, not a child)
        self.feed.speak.active().then(|| self.feed.speak.player.as_ref().map(|p| p.index)).flatten()
    }

    /// Reading (not paused): keys the player's play / pause text roll.
    pub(crate) fn feed_speak_playing(&self) -> bool {
        self.feed.speak.player.as_ref().is_some_and(|p| p.state == State::Playing)
    }

    /// Reader bottom padding so the docked player never covers the end of the article.
    pub(super) fn feed_speak_pad(&self) -> f32 {
        if self.fx.feed_speak.mounted() { PLAYER_H + 12.0 } else { 0.0 }
    }

    /// Keep the sentence being read on screen: when the chunk changes and its (estimated) line
    /// is outside the part of the reader the player doesn't cover, glide the scroll so it sits a
    /// quarter of the way down. `first` = child index of block 0 in the reader body. Call each
    /// reader render; it steps its own spring and asks for frames while it moves.
    /// Returns true while the glide is moving: the caller keeps frames coming (a paused
    /// player has no poll renders, so without that the glide stalled after one step).
    /// Follow the sentence being read again on the next frame (the reader
    /// came back on screen).
    pub(super) fn feed_speak_refollow(&mut self) {
        self.feed.speak.followed = None;
        self.feed.speak.follow = None;
        self.feed.speak.unfollowed = false;
    }

    /// The user scrolled the reader: while reading aloud, stop following the voice.
    pub(super) fn feed_speak_user_scrolled(&mut self) {
        if self.feed.speak.active() && !self.feed.speak.unfollowed {
            self.feed.speak.unfollowed = true;
            self.feed.speak.follow = None;
        }
    }

    pub(super) fn feed_speak_follow(&mut self, first: usize) -> bool {
        if self.feed.speak.unfollowed { return false }
        let sc = self.feed.sheet_scroll.clone();
        if let Some(i) = self.feed_speak_index().filter(|i| self.feed.speak.followed != Some(*i)) {
            self.feed.speak.followed = Some(i);
            let target = self.feed.speak.script.as_ref().and_then(|s| {
                let ch = s.chunks.get(i)?;
                let Source::Block(bi) = ch.source else { return None };
                let len = s.chunks.iter().filter(|c| c.source == ch.source).map(|c| c.end).max().unwrap_or(1).max(1);
                let b = sc.bounds_for_item(first + bi)?;
                let view = sc.bounds();
                let (top, h) = (f32::from(view.top()), f32::from(view.size.height));
                // The player sits above the bottom inset: the line must clear its top edge.
                let bot = top + h - self.feed.speak.inset - PLAYER_H - 12.0 - 8.0;
                let from = f32::from(sc.offset().y);
                // child_bounds are layout bounds: where the block sits at scroll offset 0. Add the
                // offset for its place on screen (without it the target overshot by the scroll so
                // far: right at the top of an article, further off the longer you read).
                let y = follow_screen_y(f32::from(b.top()), f32::from(b.size.height), ch.start, len, from);
                // The whole sentence (its last line too) must clear the player, not just its start.
                let y_end = follow_screen_y(f32::from(b.top()), f32::from(b.size.height), ch.end, len, from) + 32.0;
                if y >= top + 16.0 && y_end <= bot { return None }
                let max = f32::from(sc.max_offset().y).abs();
                let to = (from - (y - top - h * 0.25)).clamp(-max, 0.0);
                ((to - from).abs() > 1.0).then_some((from, to))
            });
            if let Some((from, to)) = target { self.feed.speak.follow = Some((from, to, Instant::now())) }
        }
        if self.feed.speak.follow.is_some() && self.feed_speak_index().is_none() { self.feed.speak.follow = None }
        if let Some((from, to, at)) = self.feed.speak.follow {
            let (e, moving) = tang_motion::sampled::since(tang_motion::tokens::SLIDE, at.elapsed().as_secs_f32(), self.motion_k_raw());
            let mut off = sc.offset();
            off.y = px(from + (to - from) * e);
            sc.set_offset(off);
            if moving { self.icons_moving.set(true); return true }
            self.feed.speak.follow = None;
        }
        false
    }

    /// Header button: the same pill and text whatever the state (the player shows the state).
    pub(super) fn feed_speak_button(&self, text: gpui::Rgba, dim: gpui::Rgba, ring: f32, bump: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        use tang_core::a11y as ax;
        let ready = matches!(self.feed.article.as_ref().map(|a| &a.1), Some(Some(Ok(_))));
        let col = if ready { text } else { dim };
        // A raised paper key (`bump`); on a coloured reading page, an outline.
        div().id("feed-reader-speak").size(px(48.0)).flex().items_center().justify_center().relative().active(|d| d.opacity(0.7)).children(bump)
            .children(self.a11y.mark("feed-reader-speak", ax::Role::Button, "Read aloud", ax::flag::CLICKABLE))
            .child(div().size(px(40.0)).rounded(px(20.0)).border_2().border_color(tang_ui::enter::fade(col, ring)).flex().items_center().justify_center()
                .child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Speaker, col, 22.0)))
            .on_click(cx.listener(|v, _, _w, cx| { v.feed_speak_tap(cx); cx.notify(); }))
            .into_any_element()
    }

    /// Mini player docked at the bottom of the reader; enters / exits through `fx.feed_speak`.
    /// Two rows: status · speed · hang up, then back / play-pause / next. The play-pause and
    /// status text roll through `fx.feed_speak_lbl` (P5), never swapping in one frame.
    pub(super) fn feed_speak_player(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.feed.speak.inset = bottom;
        if !self.fx.feed_speak.mounted() { return None }
        let l = self.fx.feed_speak.look(&self.fx.a, self.fx.ds());
        let (&shown, ll) = self.fx.feed_speak_lbl.sequenced(&self.fx.a, self.fx.ds());
        let (idx, len) = self.feed.speak.player.as_ref().map_or((0, 0), |p| (p.index, p.len));
        use tang_core::a11y as ax;
        let btn = |id: &'static str, label: String| div().id(id).relative()
            .children(self.a11y.mark(id, ax::Role::Button, label.clone(), ax::flag::CLICKABLE))
            .h(px(40.0)).min_w(px(40.0)).px_3().rounded(px(20.0)).flex().items_center().justify_center()
            .active(|d| d.bg(c(popup::muted(t)))).child(dm(Type::P, c(t.text()), label));
        let status = tang_ui::enter::wrap(div().child(dm(Type::Details, c(t.text_dim()), if shown { "Readin' the thang" } else { "Paused, hang on" })), &ll);
        use tang_ui::glyph::{glyph_at, Glyph};
        let icon = |id: &'static str, label: &'static str, g: Glyph, size: f32, bx: f32| div().id(id).relative()
            .children(self.a11y.mark(id, ax::Role::Button, label, ax::flag::CLICKABLE))
            .size(px(bx)).rounded(px(bx / 2.0)).flex().items_center().justify_center()
            .active(|d| d.bg(c(popup::muted(t)))).child(glyph_at(g, c(t.text()), size));
        // Play/pause icon rolls through the label sequence (P5), never swapping in one frame.
        let toggle = tang_ui::enter::wrap(div().child(glyph_at(if shown { Glyph::PauseBars } else { Glyph::Play }, c(t.bg()), 28.0)), &ll);
        // Rises in from below the screen edge and sinks back out, like a sheet: the
        // Sheet look's travel (96 dp in, 64 out) stretched to the player's full height,
        // overshoot capped at 4 dp so it lands instead of bobbing.
        let rise = (l.dy / 96.0 * (PLAYER_H + bottom + 24.0)).max(-4.0);
        // Bottom-docked: the entrance offset goes into `bottom` (enter::wrap sets `top`,
        // which with a fixed height pinned the player to the top until the motion ended).
        let el = div().id("feed-speak-player").absolute().left(px(SIDE + l.dx)).right(px(SIDE - l.dx)).bottom(px(bottom + 12.0 - rise)).h(px(PLAYER_H)).occlude()
            .opacity(l.alpha.clamp(0.0, 1.0))
            .rounded(px(24.0))
            .map(|d| if self.glass_menus() && self.feed.prefs.reading.theme == tang_feed::prefs::ReadTheme::Wallpaper {
                // v2: paper pushed up through the article, like the feed's +.
                let [h, s, l] = gpui_wgpu::emboss::TALL_MARK;
                d.child(crate::ui::feed_view::paper_bump(self.paper_cards.clone(), 24.0 + crate::ui::emboss_proto::TALL))
                    .child(div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }))
            } else { d.border_2().border_color(c(t.text())).bg(c(t.surface())) })
            .px_2().py_1().flex().flex_col().justify_center().gap_1()
            .child(div().pl_2().flex().items_center().gap_1()
                .child(div().flex_1().min_w_0().relative().flex().items_center().gap_1().overflow_hidden()
                    .children(self.a11y.mark("fsp-status", ax::Role::View, format!("{}, {} of {}", if shown { "Readin' the thang" } else { "Paused, hang on" }, idx + 1, len), 0))
                    .child(status)
                    .child(dm(Type::Details, c(t.text_dim()), format!("· {} of {}", idx + 1, len)).whitespace_nowrap()))
                .child(btn("fsp-rate", rate_label(self.feed.prefs.read_rate)).on_click(cx.listener(|v, _, _w, cx| {
                    v.feed.prefs.read_rate = sp::next_rate(v.feed.prefs.read_rate);
                    v.feed_save_prefs();
                    v.feed_speak_cmd(|p| p.rate_changed(), cx);
                })))
                // Crosshair: snap the reader back to the sentence being read. Always
                // drawn (no pop); bright while you've scrolled away, dim while following.
                .child({
                    let away = self.feed.speak.unfollowed;
                    div().id("fsp-follow").relative()
                        .children(self.a11y.mark("fsp-follow", ax::Role::Button, if away { "Follow along: scroll back to the sentence being read" } else { "Following the sentence being read" }, ax::flag::CLICKABLE))
                        .size(px(40.0)).rounded(px(20.0)).flex().items_center().justify_center()
                        .active(|d| d.bg(c(popup::muted(t))))
                        .child(glyph_at(Glyph::Crosshair, if away { c(t.accent()) } else { c(t.text_dim()) }, 22.0))
                        .on_click(cx.listener(|v, _, _w, cx| { v.feed_speak_refollow(); cx.notify(); }))
                })
                .child(icon("fsp-close", "Stop reading aloud", Glyph::Close, 20.0, 40.0).on_click(cx.listener(|v, _, _w, cx| { v.feed_speak_stop(); cx.notify(); }))))
            .child(div().flex().items_center().justify_center().gap_6()
                .child(icon("fsp-prev", "Previous sentence", Glyph::SkipPrev, 24.0, 48.0).on_click(cx.listener(|v, _, _w, cx| v.feed_speak_cmd(|p| p.skip(-1), cx))))
                .child(div().id("fsp-toggle").relative()
                    .children(self.a11y.mark("fsp-toggle", ax::Role::Button, if shown { "Pause" } else { "Play" }, ax::flag::CLICKABLE))
                    .size(px(48.0)).rounded(px(24.0)).bg(c(t.text())).flex().items_center().justify_center()
                    .active(|d| d.opacity(0.8)).child(toggle)
                    .on_click(cx.listener(|v, _, _w, cx| v.feed_speak_cmd(|p| p.toggle(), cx))))
                .child(icon("fsp-next", "Next sentence", Glyph::SkipNext, 24.0, 48.0).on_click(cx.listener(|v, _, _w, cx| v.feed_speak_cmd(|p| p.skip(1), cx)))));
        Some(el.into_any_element())
    }

    // ---------------------------------------------------------------- Feed settings → Read aloud

    pub(super) fn feed_speak_settings_open(&mut self, cx: &mut Context<Self>) {
        self.feed.screen = Screen::ReadAloud;
        let task = cx.background_executor().spawn(async { eng::voices() });
        cx.spawn(async move |this, cx| {
            let v = task.await;
            let _ = this.update(cx, |me, cx| { me.feed.speak.voices = v; cx.notify(); });
        }).detach();
    }

    pub(crate) fn feed_read_rate(&self) -> f32 { self.feed.prefs.read_rate }

    /// Slider (and anything else) setting the read-aloud speed.
    pub(crate) fn feed_set_read_rate(&mut self, r: f32, cx: &mut Context<Self>) {
        self.feed.prefs.read_rate = r.clamp(0.1, 3.0);
        self.feed_save_prefs();
        self.feed_speak_cmd(|p| p.rate_changed(), cx);
    }

    /// The Read aloud sheet is gone (closed, back, or the page left): silence any "Hear it".
    pub(super) fn feed_speak_sample_off(&mut self) {
        if self.feed.speak.sampling { self.feed.speak.sampling = false; send(eng::sample_stop); }
    }

    fn feed_pick_voice(&mut self, id: String, cx: &mut Context<Self>) {
        self.feed_speak_sample_off();
        self.feed.prefs.read_voice = id;
        self.feed_save_prefs();
        self.feed_speak_cmd(|p| p.rate_changed(), cx);
    }

    pub(super) fn feed_speak_settings_sub(&self) -> String {
        let voice = if self.feed.prefs.read_voice.starts_with(sp::TANG_PREFIX) && sp::voice_installed(&feed_dir()) { "Tang voice" } else { "Phone voice" };
        format!("{voice} · {}", rate_label(self.feed.prefs.read_rate))
    }

    pub(super) fn feed_sheet_read_aloud(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.feed.prefs;
        let voices = self.feed.speak.voices.clone();
        let cur = p.read_voice.clone();
        let mut d = div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, "Read aloud", "Out loud, on this phone only, no cloud twang."));
        // Every installed offline voice, grouped by language (device language
        // first, as the phone lists them): pick one, or hear it first.
        d = d.child(div().px_5().pt_2().ty(Type::Label).text_color(c(t.text_dim())).child("VOICE OF THE GANG"))
            .child(self.sheet_row(t, "fra-voice-default", format!("{} Phone's default voice", if cur.is_empty() { "\u{3}" } else { "\u{4}" }), "Whatever the phone's set to".into(), cur.is_empty())
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_pick_voice(String::new(), cx); })));
        if sp::voice_installed(&feed_dir()) {
            let mut last: Option<&str> = None;
            for (i, (name, label, group)) in sp::tang_voices().into_iter().enumerate() {
                if last != Some(group) {
                    d = d.child(div().px_5().pt_3().ty(Type::Label).text_color(c(t.accent())).child(format!("TANG VOICE · {}", group.to_uppercase())));
                    last = Some(group);
                }
                let id = format!("{}{name}", sp::TANG_PREFIX);
                let on = id == cur;
                let (id_pick, id_hear) = (id.clone(), id);
                let hear = div().id(("fra-tang-hear", i)).relative()
                    .children(self.a11y.mark(format!("fra-tang-hear/{i}"), tang_core::a11y::Role::Button, format!("Hear {label}"), tang_core::a11y::flag::CLICKABLE))
                    .flex_none().h(px(48.0)).px_2().flex().items_center().justify_center()
                    .child(div().px_3().py_1().map(|d| if tang_ui::skin::on() { tang_ui::pill_key(d, 12.0, t.text(), t.bg()) } else { d.rounded(px(12.0)).bg(c(popup::muted(t))) }).child(dm(Type::Details, c(t.text()), "Hear it")))
                    .on_click(cx.listener(move |v, _, _w, cx| { v.feed.speak.sampling = true; eng::sample(&id_hear, SAMPLE_LINE); cx.stop_propagation(); }));
                d = d.child(self.sheet_row(t, ("fra-tang-voice", i), format!("{} {label}", if on { "\u{3}" } else { "\u{4}" }), String::new(), on)
                    .child(hear)
                    .on_click(cx.listener(move |v, _, _w, cx| { v.feed_pick_voice(id_pick.clone(), cx); })));
            }
        }
        if voices.is_empty() {
            d = d.child(div().px_5().py_2().ty(Type::Details).text_color(c(t.text_dim())).child("Loadin' the gang…"));
        }
        let mut last_lang: Option<String> = None;
        for (i, vo) in voices.iter().enumerate() {
            if last_lang.as_deref() != Some(vo.lang.as_str()) {
                let name = if vo.lang.is_empty() { "Voices".to_string() } else { vo.lang.to_uppercase() };
                d = d.child(div().px_5().pt_3().ty(Type::Label).text_color(c(t.accent())).child(name));
                last_lang = Some(vo.lang.clone());
            }
            let on = vo.id == cur;
            let (id_pick, id_hear) = (vo.id.clone(), vo.id.clone());
            let hear = div().id(("fra-hear", i)).relative()
                .children(self.a11y.mark(format!("fra-hear/{i}"), tang_core::a11y::Role::Button, format!("Hear {}", vo.label), tang_core::a11y::flag::CLICKABLE))
                .flex_none().h(px(48.0)).px_2().flex().items_center().justify_center()
                .child(div().px_3().py_1().map(|d| if tang_ui::skin::on() { tang_ui::pill_key(d, 12.0, t.text(), t.bg()) } else { d.rounded(px(12.0)).bg(c(popup::muted(t))) }).child(dm(Type::Details, c(t.text()), "Hear it")))
                .on_click(cx.listener(move |v, _, _w, cx| {
                    v.feed.speak.sampling = true;
                    eng::sample(&id_hear, SAMPLE_LINE);
                    cx.stop_propagation();
                }));
            d = d.child(
                self.sheet_row(t, ("fra-voice", i), format!("{} {}", if on { "\u{3}" } else { "\u{4}" }, vo.label), String::new(), on)
                    .child(hear)
                    .on_click(cx.listener(move |v, _, _w, cx| { v.feed_pick_voice(id_pick.clone(), cx); })),
            );
        }
        let mut d = d
            .child(self.slider(crate::ui::SliderKey::ReadRate, crate::ui::RATE_MIN_TENTHS, crate::ui::RATE_MAX_TENTHS, crate::ui::rate_tenths(p.read_rate), "Reading speed", "0.1x to 3x · the player changes this same one", cx))
            .child(self.sheet_row(t, "fra-code", "Read code blocks aloud".into(), "Off: skips them with a short cue".into(), false).child(self.toggle_view("feed-read-code", p.read_code))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.prefs.read_code = !v.feed.prefs.read_code; v.feed_save_prefs(); cx.notify(); })));
        if let Some(e) = self.feed.speak.err.clone().or(self.feed.speak.dl_err.clone()) {
            d = d.child(div().px_5().child(dm(Type::P, c(t.danger()), e)));
        }
        // Tang voice (neural, opt-in download from the pinned read-aloud-v1 release).
        if !sp::voice_available() {
            return d.child(self.sheet_row(t, "fra-tang", "Tang voice".into(), "Neural voice download · not available yet".into(), false)).into_any_element();
        }
        let total = sp::voice_bytes();
        let mb = |b: u64| format!("{:.0} MB", b as f64 / 1e6);
        if let Some(dl) = self.feed.speak.dl.clone() {
            let done = dl.done.load(Ordering::Relaxed);
            let frac = (done as f32 / total.max(1) as f32).clamp(0.0, 1.0);
            return d.child(div().px_5().pt_2().flex().flex_col().gap_1()
                    .child(dm(Type::Details, c(t.text_dim()), format!("Downloadin' {} of {}", mb(done), mb(total))))
                    // Progress bar, then ✕ (Cancel) at its end.
                    .child(div().flex().items_center().gap_1().mr(px(-12.0))
                        .child(div().flex_1().h(px(6.0)).rounded(px(3.0)).bg(c(popup::muted(t))).child(div().h_full().w(gpui::relative(frac)).rounded(px(3.0)).bg(c(t.accent()))))
                        .child(self.icon_btn("fra-cancel", "", "Cancel download", tang_ui::glyph::Glyph::Close, t.text(), 48.0)
                            .on_click(cx.listener(|v, _, _w, cx| { if let Some(d) = &v.feed.speak.dl { d.cancel.store(true, Ordering::Relaxed) } cx.notify(); })))))
                .into_any_element();
        }
        if sp::voice_installed(&feed_dir()) {
            d.child(self.sheet_row(t, "fra-tang-del", "Delete the Tang voice".into(), format!("Installed, {} · back to the phone voice", mb(total)), false)
                .on_click(cx.listener(|v, _, _w, cx| {
                    v.feed.speak.dl_err = sp::voice_remove(&feed_dir()).err();
                    if v.feed.prefs.read_voice.starts_with(sp::TANG_PREFIX) { v.feed_pick_voice(String::new(), cx) }
                    cx.notify();
                })))
                .into_any_element()
        } else {
            d.child(self.sheet_button(t, "fra-tang-get", format!("Get the Tang voice ({}, Wi-Fi only)", mb(total)))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_speak_download(cx); cx.notify(); })))
                .into_any_element()
        }
    }

    fn feed_speak_download(&mut self, cx: &mut Context<Self>) {
        if self.feed.speak.dl.is_some() { return }
        if !br::unmetered() { self.feed.speak.dl_err = Some("Wi-Fi only for this one, mang. Metered data stays unbanged.".into()); return }
        let dl = Arc::new(Dl { done: AtomicU64::new(0), cancel: AtomicBool::new(false), result: Mutex::new(None) });
        self.feed.speak.dl = Some(dl.clone());
        self.feed.speak.dl_err = None;
        let d2 = dl.clone();
        std::thread::Builder::new().name("voice-dl".into()).spawn(move || {
            let r = sp::voice_download(&feed_dir(), &|done, _| d2.done.store(done, Ordering::Relaxed), &d2.cancel);
            *d2.result.lock().unwrap() = Some(r);
        }).ok();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let fin = dl.result.lock().unwrap().take();
            let gone = this.update(cx, |me, cx| {
                if let Some(r) = fin.clone() {
                    me.feed.speak.dl = None;
                    if let Err(e) = r { me.feed.speak.dl_err = Some(format!("That went bang: {e}")) } else { flog::event(&["speak", "voice-installed"]); if !me.feed.prefs.read_voice.starts_with(sp::TANG_PREFIX) { me.feed_pick_voice(sp::TANG_DEFAULT.into(), cx) } }
                }
                cx.notify();
            }).is_err();
            if gone || fin.is_some() { break }
        }).detach();
    }
}

/// Screen y of a chunk inside a block of the scrolling reader: `top`/`height` are the block's
/// layout bounds (offset 0), `offset` the scroll offset (≤ 0), `start`/`len` its byte span.
fn follow_screen_y(top: f32, height: f32, start: usize, len: usize, offset: f32) -> f32 {
    top + offset + height * (start as f32 / len.max(1) as f32)
}

#[cfg(test)]
mod follow_tests {
    use super::follow_screen_y;
    #[test]
    fn screen_y_adds_the_scroll_offset() {
        // A block laid out at 2000 px, scrolled 1500 px down, sits at 500 on screen.
        assert_eq!(follow_screen_y(2000.0, 100.0, 0, 10, -1500.0), 500.0);
        // Halfway through the block's text is halfway down the block.
        assert_eq!(follow_screen_y(2000.0, 100.0, 5, 10, -1500.0), 550.0);
        // At the top of the article (offset 0) the old and new maths agree.
        assert_eq!(follow_screen_y(400.0, 40.0, 0, 4, 0.0), 400.0);
    }
}
