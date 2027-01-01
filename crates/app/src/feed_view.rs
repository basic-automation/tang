//! −1 feed page (ROADMAP Phase 7; design build.py "phase7" + "ranking":
//! feed_header, hero_card, compact_card, feed_page, p7_*).
//!
//! Hosted by the Phase 5 pager like Recordings: `feed_page` draws the page,
//! `feed_page_enter` / `feed_page_leave` bracket a visit. All parsing,
//! storage, ranking and network policy live in `tang-feed`; this file is
//! state + drawing. Network and SQLite work runs on the background executor
//! behind one `Mutex<Engine>`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{canvas, div, img, prelude::*, px, AnyElement, Context, LongPressEvent, MouseButton, MouseDownEvent, RenderImage, ScrollHandle, ScrollWheelEvent, TouchPhase};
use tang_android_bridge::{actions, feed as br};
use super::reader_select::{self as rsel, ReadSel};
use tang_theme::Theme;
use tang_feed::discover::{self, Found};
use tang_feed::engine::{age_label, last_worked, read_or_cached, status_line, Engine, Report};
use tang_ui::{Type, TypeExt};
use tang_feed::fetch::{HttpTransport, Outcome, Request, Transport};
use tang_feed::flog::{self, Kind};
use tang_feed::lists::{self, Host};
use tang_feed::model::{ListSource, OpenIn, Subscription};
use tang_feed::prefs::{Density, Leading, Prefs, ReadFont, ReadTheme, Width};
use tang_ui::reading::{Colors as ReadColors, Face, Palette};
use tang_feed::rank::{self, Algorithm, Ctx, Output, Ranked, Weights};
use tang_feed::reader::{self, Article, Block, Inline};
use tang_feed::rules::{self, RuleSet};
use tang_feed::script::{self, Script};
use tang_feed::signals::ReadClock;
use tang_feed::store::{Entry, Flag};
use tang_feed::thumbs::{self, ThumbCache};
use tang_feed::{opml, preview, tags};
use tang_ui::{c, ca, hard_shadow, rec_glyph, RecGlyph};

use super::{text_input, FocusedField, LauncherView, TextFieldState};

#[path = "feed_smart.rs"]
mod smart;
#[path = "feed_history.rs"]
mod feed_history;
#[path = "feed_speak.rs"]
mod speak;
use crate::popup;

// Design numbers (build.py feed_header / hero_card / compact_card).
const SIDE: f32 = 16.0;
const HEADER_H: f32 = 128.0;
const HERO_H: f32 = 288.0;
const HERO_IMG_H: f32 = 160.0;
const COMPACT_H: f32 = 128.0;
const THUMB_W: f32 = 72.0;
const THUMB_H: f32 = 72.0;
const GAP: f32 = 12.0;
/// v2: paper bumps need room for both ridges, or neighbours merge.
const PAPER_GAP: f32 = 32.0;
const BTN: f32 = 32.0;
/// Line height used to size text bands (a touch over the 1.25 ramp, so a
/// clamped title never clips at the card bottom).
const TEXT_LINE: f32 = 1.3;
/// Title lines the hero and compact cards clamp to (with an ellipsis).
const HERO_LINES: usize = 2;
const COMPACT_LINES: usize = 3;
/// Title lines on a compact card with no thumbnail (sized to its text, no blank tail).
const COMPACT_TEXT_LINES: usize = 2;
/// The card meta row: the 28 dp ⋮ ring or a Details line, whichever is taller.
fn meta_row(s: f32) -> f32 { 28f32.max(10.0 * s * TEXT_LINE) }
const PULL_TRIGGER: f32 = 72.0;
/// Items drawn from the store per visit (exit target: < 150 ms with 500).
const LOAD_LIMIT: usize = 2000;

/// Local hour 0–23: the only clock a feed script sees.
struct RankIn { subs: Arc<Vec<Subscription>>, cur: Option<(String, String)>, prefs: Prefs, tag: Option<String> }

impl PartialEq for RankIn {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.subs, &o.subs) && self.cur == o.cur && self.tag == o.tag && self.prefs == o.prefs
    }
}

struct RankOut { ranked: Vec<Ranked>, digest: Option<(i64, Vec<rank::DigestGroup>)>, fallback: Option<String> }

/// The list in its order. Read (opened) articles leave the feed for History; the
/// one being read stays until the reader closes (user, 2026-11-30).
fn rank_list(entries: &[Entry], i: &RankIn) -> RankOut {
    let shown: Vec<Entry> = entries.iter().filter(|e| !e.opened || i.cur.as_ref().is_some_and(|(f, k)| *f == e.item.feed_url && *k == e.item.key)).cloned().collect();
    let p = &i.prefs;
    let ctx = Ctx { now: now_s(), subs: &i.subs, tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: (now_s() / 3600) as u64, tag_filter: i.tag.as_deref() };
    if let Algorithm::Script(n) = &p.algorithm {
        let (ranked, fallback) = match Script::compile(p.scripts.get(n).map_or("", |s| s.as_str()), local_hour()) {
            Ok(sc) => { let r = sc.rank(&shown, &ctx); (r.ranked, r.fallback.map(|e| e.to_string())) }
            Err(e) => (match rank::rank(&shown, &Algorithm::ForYou, &ctx, None) { Output::List(v) => v, _ => vec![] }, Some(e.to_string())),
        };
        return RankOut { ranked, digest: None, fallback };
    }
    let rules = match &p.algorithm { Algorithm::Rules(n) => p.rules.get(n).and_then(|s| RuleSet::parse(s).ok()), _ => None };
    match rank::rank(&shown, &p.algorithm, &ctx, rules.as_ref()) {
        Output::List(ranked) => RankOut { ranked, digest: None, fallback: None },
        Output::Digest { slot_start, groups } => RankOut { ranked: vec![], digest: Some((slot_start, groups)), fallback: None },
    }
}

fn local_hour() -> i64 { super::rec_view::now_local().rem_euclid(86_400) / 3600 }

fn now_s() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Screen {
    #[default]
    List,
    Reader,
    Add,
    AddUrl,
    Browse,
    ListDetail(usize),
    AddGit,
    Manage,
    Sort,
    Weights,
    Rules(String),
    /// Rhai script editor (Phase 7.5).
    Script(String),
    /// The Lowdown's ranking script (Phase 9), opened from Settings › The Lowdown.
    LowdownScript,
    Why(usize),
    Tags(usize),
    YourTags,
    /// Per-feed ⋮ in Manage.
    FeedMenu(String),
    Settings,
    /// Smart topics opt-in / status (Phase 7.5).
    Smart,
    /// Read aloud group (voice, speed, code blocks, Tang voice download).
    ReadAloud,
    /// "More like this" for ranked item i.
    Similar(usize),
    /// Feed reset confirm (from Settings).
    ConfirmReset(Reset),
    /// Reader font / theme / size sheet (from the reader's Aa or Feed settings).
    Reading,
}

/// `feed.menu` value for the header's ⋮ menu (item menus use the row index).
pub(super) const HEADER_MENU: usize = usize::MAX;

/// The three feed resets in Feed settings (docs/design/feed-reset.md).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Reset { Articles, Learning, StartOver }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Url,
    Git,
    Tag,
    Rules,
    Rename,
    NewTag,
    Retag,
}

/// A feed found by "Add by URL", with a preview of its first items.
#[derive(Clone)]
struct Candidate {
    found: Found,
    preview: Vec<String>,
    error: Option<String>,
}

#[derive(Clone)]
struct ListView {
    source: ListSource,
    /// Feeds per OPML file once fetched.
    feeds: Option<Result<Vec<Subscription>, String>>,
}

#[derive(Clone, Default)]
struct GitPick {
    host: Option<Host>,
    files: Vec<(String, Option<Vec<Subscription>>, bool)>,
    keep_sync: bool,
    status: Option<String>,
}

/// D1: a cheap per-entry key for the list FLIP (no string clones per frame).
fn feed_key(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub(super) struct Feed {
    eng: Option<Arc<Mutex<Engine>>>,
    /// Tag chip row motion (spec R) and its scroll.
    chips: tang_ui::ChipRowMotion,
    /// Tag chips' last tag list and labels (rebuilt only when the tags change).
    chip_tags: Vec<String>,
    chip_labels: Vec<gpui::SharedString>,
    chip_scroll: ScrollHandle,
    prefs: Prefs,
    /// Feed page whose settings `prefs` holds (each Feed page has its own).
    prefs_page: String,
    entries: Vec<Entry>,
    ranked: Vec<Ranked>,
    /// D1: card FLIP / insert / remove.
    pub(super) flip: tang_ui::flip::Flip<u64>,
    digest: Option<(i64, Vec<rank::DigestGroup>)>,
    hosted: bool,
    pub screen: Screen,
    refreshing: bool,
    report: Option<Report>,
    last_refreshed: Option<i64>,
    tag: Option<String>,
    scroll: ScrollHandle,
    sheet_scroll: ScrollHandle,
    pub(super) menu: Option<usize>,
    /// Source page opened from an article / card menu: back returns there, not to Manage.
    source_from_menu: bool,
    thumbs: HashMap<String, Option<Arc<RenderImage>>>,
    cache: Option<Arc<ThumbCache>>,
    pub(super) focus: Option<Field>,
    pub(super) input: TextFieldState,
    status: Option<String>,
    candidates: Vec<Candidate>,
    picked: BTreeSet<String>,
    add_tag: String,
    /// The History chip is on: the list shows read articles by date.
    pub(super) history: bool,
    history_items: Vec<Entry>,
    history_dirty: bool,
    history_scroll: ScrollHandle,
    /// Date-rail drag: the label shown in the bubble.
    history_scrub: Option<String>,
    /// Last press on a reader paragraph (block, when).
    speak_down: Option<(usize, Instant)>,
    /// Set by a second quick press on paragraph `bi`; the click that follows jumps read-aloud.
    speak_dbl: Option<usize>,
    /// Reader text selection, the texts it can land on this frame, and its bar's bounds.
    sel: Option<ReadSel>,
    sel_texts: rsel::Texts,
    sel_bar: Rc<Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Each field keeps its own text (they share one edit buffer while focused).
    url_text: String,
    git_text: String,
    lists: Vec<ListView>,
    git: GitPick,
    article: Option<(Entry, Option<Result<Article, String>>, ReadClock)>,
    /// Reader image URLs tapped to load (metered networks): each image waits for its own tap.
    show_images: HashSet<String>,
    /// Reader / card image URLs whose fetch or decode failed (a tap retries).
    thumb_fail: std::collections::HashSet<String>,
    /// Last unmetered answer and when it was read (re-read every few seconds, not once per article).
    net: Cell<(Option<Instant>, bool)>,
    /// Items whose card preview was looked up (or is being looked up) this session.
    preview_asked: std::collections::HashSet<u64>,
    preview_in_flight: usize,
    /// Cards that gained a photo after they were laid out: true grows in place,
    /// false swapped instantly (the card was above the viewport; scroll compensated).
    grown: HashMap<u64, bool>,
    pull: f32,
    seen_past: usize,
    /// Card size picked in settings, applied once the list has faded out.
    density_next: Option<Density>,
    /// End of the built card window (thumbnails load only near it).
    near_hi: usize,
    rename_target: Option<String>,
    rules_status: String,
    rules_test: Option<String>,
    /// Why the chosen script fell back to For you, shown as a state card.
    script_fallback: Option<String>,
    /// D5: the last rules-test line, drawn while it closes.
    rules_test_last: std::cell::RefCell<String>,
    /// D2: state cards' presence and their prepaint bounds.
    cards_flip: tang_ui::flip::Flip<u64>,
    card_rec: super::FlipRec<u64>,
    suggestions: Vec<String>,
    gen: u64,
    picking: bool,
    kb: f32,
    /// Window scale (px per dp), for natural-size image caps.
    scale: f32,
    /// Exit-test log state: page-enter time, scroll gesture (start, frames), Browse window open.
    open_t0: Option<Instant>,
    refresh_after_reload: bool,
    /// Clear articles landed mid-refresh: run a full refresh when the current one ends.
    pending_refresh: bool,
    /// Clear the gang is wiping the store; the header says fetching until the refetch lands.
    clearing: bool,
    /// Start over landed mid-refresh: that refresh re-adds old items, so clear again when it ends.
    pending_start_over: bool,
    subs_cache: std::cell::RefCell<Option<(u64, Arc<Vec<Subscription>>)>>,
    /// Last seen fetch_state.last_success per failing feed (render reads it when the engine is busy).
    err_last: std::cell::RefCell<std::collections::HashMap<String, Option<i64>>>,
    /// Last Feed-settings snapshot (status, feeds, lists), same reason.
    manage_cache: std::cell::RefCell<Option<(Vec<tang_feed::engine::FeedStatus>, Vec<Subscription>, Vec<ListSource>)>>,
    /// Paints of the list during a scroll gesture: (first, last, count). Counted in a paint hook,
    /// not in render — render no longer runs every frame while scrolling.
    paints: Rc<Cell<(Option<Instant>, Option<Instant>, u32)>>,
    scroll_t0: Option<(Option<Instant>, Instant, u32)>,
    browse_logged: bool,
    smart: smart::SmartUi,
    /// Reading faces: inflated off the UI thread and registered on first use.
    read_faces: HashMap<Face, FaceLoad>,
    /// The face the reader last drew in (logged on change: "reader face …").
    read_drawn: Option<Face>,
    /// Reading-theme cross-fade: colours at the change and when it started.
    read_fade: Option<(ReadColors, Instant)>,
    /// Font / size / spacing / margin change: fade the text out, apply `Some(prefs)`, fade back in (`None`).
    read_swap: Option<(Instant, Option<tang_feed::prefs::Reading>)>,
    pub(super) speak: speak::SpeakUi,
}

/// Load state of a reading face; the reader draws in DM Mono until it is `Ready`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FaceLoad { Loading, Ready, Failed }

/// Reading-text swap: fade out, then (once the new face is ready, at most `SWAP_WAIT`) fade in.
const SWAP_OUT: f32 = 0.09;
const SWAP_IN: f32 = 0.14;
const SWAP_WAIT: f32 = 1.5;

impl Default for Feed {
    fn default() -> Self {
        Self {
            eng: None, prefs: Prefs::default(), prefs_page: String::new(), entries: vec![], ranked: vec![], flip: tang_ui::flip::Flip::new(tang_ui::flip::Layout::Slots, false), digest: None, hosted: false, screen: Screen::List,
            refreshing: false, report: None, last_refreshed: None, tag: None, chips: Default::default(), chip_tags: Vec::new(), chip_labels: Vec::new(), chip_scroll: ScrollHandle::new(), scroll: ScrollHandle::new(), sheet_scroll: ScrollHandle::new(),
            menu: None, scale: 1.0, thumbs: HashMap::new(), cache: None, focus: None, input: text_input::single("", text_input::cap::FEED), status: None, candidates: vec![],
            source_from_menu: false, picked: BTreeSet::new(), add_tag: String::new(), history: false, history_items: vec![], history_dirty: true, history_scroll: ScrollHandle::new(), history_scrub: None, speak_down: None, speak_dbl: None, sel: None, sel_texts: Default::default(), sel_bar: Default::default(), url_text: String::new(), git_text: String::new(), lists: vec![], git: GitPick::default(), article: None, show_images: HashSet::new(), thumb_fail: Default::default(), net: Cell::new((None, false)), preview_asked: Default::default(), preview_in_flight: 0, grown: HashMap::new(),
            pull: 0.0, seen_past: 0, density_next: None, near_hi: 0, rename_target: None, rules_status: String::new(), rules_test: None, script_fallback: None, rules_test_last: Default::default(), cards_flip: Default::default(), card_rec: Default::default(), suggestions: vec![], gen: 0, picking: false, kb: 0.0, open_t0: None, refresh_after_reload: false, pending_refresh: false, pending_start_over: false, subs_cache: Default::default(), err_last: Default::default(), manage_cache: Default::default(), paints: Default::default(), scroll_t0: None, browse_logged: false, smart: Default::default(), read_faces: Default::default(), read_drawn: None, read_fade: None, read_swap: None, clearing: false, speak: Default::default(),
        }
    }
}

/// DM Mono ramp text (P, Details or Label).
fn dm(ty: Type, col: gpui::Rgba, s: impl Into<gpui::SharedString>) -> gpui::Div {
    div().ty(ty).text_color(col).child(s.into())
}
/// Reader text styling: the reading face at `size` dp (× system font scale), `lh` × size leading.
fn read_style(d: gpui::Div, face: Face, size: f32, lh: f32, bold: bool) -> gpui::Div {
    d.font_family(face.family()).font_weight(if bold && face.has_bold() { gpui::FontWeight::BOLD } else { gpui::FontWeight::NORMAL })
        .text_size(tang_ui::rem(size)).line_height(gpui::relative(lh))
}
fn read_text(face: Face, size: f32, lh: f32, bold: bool, col: gpui::Rgba, s: impl Into<gpui::SharedString>) -> gpui::Div {
    read_style(div(), face, size, lh, bold).text_color(col).child(s.into())
}
/// Reader headings: Tang keeps its Righteous ramp; other faces use their Bold.
fn read_heading(face: Face, size: f32, tang: Type, col: gpui::Rgba, s: impl Into<gpui::SharedString>) -> gpui::Div {
    if face == Face::Tang { rt(tang, col, s) } else { read_text(face, size, 1.25, true, col, s) }
}
/// A heading (or the title) with the read-aloud highlight over its spoken ranges.
/// It registers as selectable text `key` in `sel.0`; `sel.2` is its selected range, `sel.3` the fill.
fn read_heading_hl(face: Face, size: f32, tang: Type, col: gpui::Rgba, s: String, spoken: &[(std::ops::Range<usize>, f32)], fill: impl Fn(f32) -> gpui::Hsla, sel: (&rsel::Texts, usize, Option<std::ops::Range<usize>>, gpui::Hsla)) -> gpui::Div {
    let hl = heading_spans(&s, spoken).into_iter().map(|(r, al)| (r, gpui::HighlightStyle { background_color: Some(fill(al)), ..Default::default() })).collect::<Vec<_>>();
    let hl = rsel::overlay(hl, sel.2, sel.3);
    let text = gpui::StyledText::new(s.clone()).with_highlights(hl);
    sel.0.push(sel.1, text.layout().clone(), s);
    if face == Face::Tang { div().ty(tang).text_color(col).child(text) } else { read_style(div(), face, size, 1.25, true).text_color(col).child(text) }
}
/// Spoken ranges clamped to `s`, on char boundaries, visible (α > 0).
fn heading_spans(s: &str, spoken: &[(std::ops::Range<usize>, f32)]) -> Vec<(std::ops::Range<usize>, f32)> {
    spoken.iter().map(|(r, al)| (r.start.min(s.len())..r.end.min(s.len()), *al))
        .filter(|(r, al)| !r.is_empty() && s.is_char_boundary(r.start) && s.is_char_boundary(r.end) && *al > 0.0)
        .collect()
}
/// Keeps frames coming while the reading theme cross-fades.
/// Set while the article page is drawn this frame; LauncherView::render turns it into
/// keep-screen-on (one frame late, cleared every frame so leaving the page lets the screen sleep).
pub(crate) static ARTICLE_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn fade_frame() -> AnyElement {
    canvas(|_, window, _| window.request_animation_frame(), |_, _, _, _| {}).absolute().size_0().into_any_element()
}
fn face_of(f: ReadFont) -> Face {
    match f { ReadFont::Tang => Face::Tang, ReadFont::Serif => Face::Serif, ReadFont::Sans => Face::Sans, ReadFont::Hyperlegible => Face::Hyperlegible, ReadFont::Dyslexic => Face::Dyslexic }
}
fn palette_of(t: ReadTheme) -> Palette {
    match t { ReadTheme::Wallpaper => Palette::Wallpaper, ReadTheme::Paper => Palette::Paper, ReadTheme::Sepia => Palette::Sepia, ReadTheme::Dusk => Palette::Dusk, ReadTheme::Night => Palette::Night }
}
/// Righteous ramp text (H2-H4).
fn rt(ty: Type, col: gpui::Rgba, s: impl Into<gpui::SharedString>) -> gpui::Div {
    div().ty(ty).text_color(col).child(s.into())
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("").trim_start_matches("www.").to_string()
}

impl LauncherView {
    // ---------- pager contract ----------

    /// A feed text field has the keyboard (keeps the page up while the IME is open).
    /// v2 paper look: cards and keys are raised paper, the tag row is glass.
    fn feed_paper(&self) -> bool { self.glass_menus() }

    /// A raised paper bump under this element (its bounds, clipped to what shows).
    fn feed_bump(&self, r: f32) -> impl IntoElement { paper_bump(self.paper_cards.clone(), r) }
}

pub(super) fn paper_bump(out: Rc<std::cell::RefCell<Vec<super::emboss_proto::PaperCard>>>, r: f32) -> impl IntoElement {
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let mask = window.content_mask().bounds;
            let m = b.intersect(&mask);
            if f32::from(m.size.width) <= 1.0 || f32::from(m.size.height) <= 1.0 { return }
            // The edges of the list it scrolls in (not the window's, nor its own box's).
            let (y0, y1): (f32, f32) = (b.origin.y.into(), (b.origin.y + b.size.height).into());
            let (top, bottom): (f32, f32) = (mask.origin.y.into(), (mask.origin.y + mask.size.height).into());
            let own = (top - y0).abs() < 0.5 && (bottom - y1).abs() < 0.5;
            let mut c = super::emboss_proto::card([m.origin.x.into(), y0, m.size.width.into(), y1 - y0, r]);
            if !own && top > 1.0 { c[5] = top }
            if !own && bottom < f32::from(window.viewport_size().height) - 1.0 { c[6] = bottom }
            out.borrow_mut().push(c);
        }).absolute().inset_0()
}

/// A reader image in its raised paper frame, which hugs an image capped at `cap` wide.
fn framed(im: AnyElement, v2: bool, cap: Option<f32>, bump: Option<impl IntoElement>) -> gpui::Div {
    div().relative().w_full().flex_none().when(v2, |d| d.p(px(8.0)).when_some(cap, |d, w| d.max_w(px(w + 16.0)).mx_auto())).children(bump).child(im)
}

/// A scrolling list on the paper: its content fades into the sheet where the
/// sheet dips under the list's edges (the renderer, at this marker).
pub(super) fn list_edges(list: AnyElement, bottom: f32) -> AnyElement {
    let [h, s, l] = gpui_wgpu::emboss::EDGE_MARK;
    div().relative().flex_1().min_h_0().flex().flex_col().child(list)
        .child(div().absolute().top_0().left_0().right_0().bottom(px(bottom)).bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }))
        .into_any_element()
}

impl LauncherView {

    pub(super) fn feed_has_focus(&self) -> bool {
        self.feed.focus.is_some()
    }

    /// Feed slots exist unless `feed = false` in Home settings.
    pub(super) fn feed_page_available(&self) -> bool {
        self.layout.home.feed
    }

    /// The article reader is open (the feed page dots fade out over it).
    pub(super) fn feed_reading(&self) -> bool {
        self.feed_reader_shown()
    }

    /// The reader stays drawn under any sheet opened over an open article (Aa,
    /// Why, Tags, Similar), so changes preview on the real text and closing the
    /// sheet lands back at the same scroll.
    fn feed_reader_shown(&self) -> bool {
        self.feed.article.is_some() && self.feed.screen != Screen::List
    }

    /// The pager arrived on a Feed page: load from the store, refresh feeds older
    /// than 15 min, schedule the charging + unmetered job.
    pub(super) fn feed_page_enter(&mut self, cx: &mut Context<Self>) {
        if !self.feed_page_available() {
            return;
        }
        super::mem_soak::feed_entered();
        self.feed.hosted = true;
        self.feed.seen_past = 0;
        self.feed.open_t0 = Some(Instant::now());
        // Back to an article left open: its clock runs again, and a running
        // read-aloud scrolls the reader to the sentence being read.
        if let Some(a) = self.feed.article.as_mut() {
            a.2.visible(mono());
            self.feed.screen = Screen::Reader;
            self.feed_speak_refollow();
        }
        let Some(eng) = self.feed_engine() else { return };
        // Another Feed page than last time: switch to its own settings.
        let page = self.pager_state().1;
        if page != self.feed.prefs_page {
            self.feed.prefs = Prefs::load_for(&eng.lock().unwrap().store, &page);
            self.feed.prefs_page = page;
            self.feed.gen += 1;
        }
        br::configure_job(true);
        let _ = self.feed_subs(); // prime the cache while the lock is free
        // Refresh only once the stored list is up, so the open isn't stuck behind the engine lock.
        self.feed.refresh_after_reload = true;
        self.feed_reload(cx);
    }

    /// Left the page: close transient UI, stop the reader clock.
    pub(super) fn feed_page_leave(&mut self) {
        super::mem_soak::feed_left();
        if !self.feed.hosted {
            return;
        }
        // An open article stays open while the feed is away (user,
        // 2026-11-30): only its read-time clock pauses; sheets close.
        if let Some(a) = self.feed.article.as_mut() {
            a.2.hidden(mono());
        }
        self.feed.hosted = false;
        self.feed.menu = None;
        if self.feed.screen != Screen::Reader || self.feed.article.is_none() {
            self.feed.screen = if self.feed.article.is_some() { Screen::Reader } else { Screen::List };
        }
        if self.feed.focus.take().is_some() {
            self.blur_field();
        }
    }

    /// `feed = false`: cancel the job; the store is left untouched.
    pub(super) fn feed_set_enabled(&mut self, on: bool) {
        self.layout.home.feed = on;
        self.layout_dirty = true;
        if !on {
            self.feed_page_leave();
            br::configure_job(false);
        }
    }

    /// Back: sheet → reader → list. False when the page has nothing to close.
    pub(super) fn feed_back(&mut self) -> bool {
        if !self.feed.hosted {
            return false;
        }
        if self.feed.focus.take().is_some() {
            self.blur_field();
            return true;
        }
        if self.feed.menu.take().is_some() {
            return true;
        }
        let back = match &self.feed.screen {
            Screen::List => return false,
            Screen::Reader => { self.feed_close_article(); Screen::List }
            Screen::AddUrl | Screen::Browse | Screen::AddGit => Screen::Add,
            Screen::ListDetail(_) => Screen::Browse,
            Screen::Weights | Screen::Rules(_) | Screen::Script(_) => Screen::Sort,
            Screen::LowdownScript => { if self.feed.focus.take().is_some() { self.blur_field(); } Screen::List }
            Screen::Why(_) | Screen::Tags(_) if self.feed.article.is_some() => Screen::Reader,
            Screen::FeedMenu(_) if self.feed.source_from_menu => { self.feed.source_from_menu = false; if self.feed.article.is_some() { Screen::Reader } else { Screen::List } }
            Screen::FeedMenu(_) => Screen::Manage,
            Screen::YourTags | Screen::Smart | Screen::ReadAloud | Screen::ConfirmReset(_) => Screen::Settings,
            Screen::Reading if self.feed.article.is_some() => Screen::Reader,
            Screen::Reading => Screen::Settings,
            Screen::Similar(_) if self.feed.article.is_some() => Screen::Reader,
            _ => Screen::List,
        };
        self.feed.screen = back;
        true
    }

    fn feed_engine(&mut self) -> Option<Arc<Mutex<Engine>>> {
        if self.feed.eng.is_none() {
            let files = actions::files_dir();
            flog::init(files.join("feed-log.csv"), "ui");
            match Engine::open(&br::dir(&files)) {
                Ok(e) => {
                    tang_feed::speak::drop_legacy(&br::dir(&files));
                    self.feed.prefs_page = self.pager_state().1;
                    self.feed.prefs = Prefs::load_for(&e.store, &self.feed.prefs_page);
                    if self.feed.prefs.smart_topics { br::configure_smart_job(true) }
                    self.feed.eng = Some(Arc::new(Mutex::new(e)));
                    let cache_dir = files.parent().map(|p| p.join("cache")).unwrap_or(files.clone()).join("feed-thumbs");
                    self.feed.cache = ThumbCache::new(cache_dir, thumbs::DEFAULT_CAP_BYTES).ok().map(Arc::new);
                }
                Err(e) => {
                    log::error!("feed: open store: {e}");
                    self.feed.status = Some(format!("Feed store: {e}"));
                }
            }
        }
        self.feed.eng.clone()
    }

    /// feeds.toml was replaced (config import): drop the engine so the next
    /// visit reopens it from disk.
    pub(super) fn feed_reopen(&mut self) {
        self.feed_page_leave();
        self.feed.eng = None;
        *self.feed.subs_cache.borrow_mut() = None;
        self.feed.prefs_page.clear();
    }

    fn feed_save_prefs(&self) {
        if let Some(e) = &self.feed.eng {
            let e = e.lock().unwrap();
            let _ = self.feed.prefs.save_for(&e.store, &self.feed.prefs_page);
            // The charging embed job is device-wide: it follows the global
            // flag, which mirrors the page changed last.
            let mut g = Prefs::load(&e.store);
            if g.smart_topics != self.feed.prefs.smart_topics {
                g.smart_topics = self.feed.prefs.smart_topics;
                let _ = g.save(&e.store);
            }
        }
    }

    // ---------- data ----------

    /// Re-read items from the store (background) and re-rank.
    fn feed_reload(&mut self, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        self.feed.gen += 1;
        let gen = self.feed.gen;
        // Ranked there too: the whole library takes tens of ms, a visible hitch mid-scroll.
        let how = self.feed_rank_in();
        let task = cx.background_executor().spawn(async move {
            let (entries, last) = {
                let e = eng.lock().unwrap();
                (e.store.all(LOAD_LIMIT).unwrap_or_default(), e.last_refreshed().ok().flatten())
            };
            let out = rank_list(&entries, &how);
            (entries, last, out, how)
        });
        cx.spawn(async move |this, cx| {
            let (entries, last, out, how) = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.feed.gen != gen {
                    return;
                }
                let old = (std::mem::replace(&mut v.feed.entries, entries), std::mem::take(&mut v.feed.ranked));
                // Freeing thousands of articles takes a while as well.
                cx.background_executor().spawn(async move { drop(old) }).detach();
                v.feed.last_refreshed = last;
                // Something it depends on changed meanwhile (a sort, a tag, an opened article): rank again.
                if v.feed_rank_in() == how { v.feed_show_ranked(out) } else { v.feed_rerank() }
                if std::mem::take(&mut v.feed.refresh_after_reload) {
                    v.feed_refresh(true, cx);
                }
                if let Some(t0) = v.feed.open_t0.take() {
                    let feeds = v.feed_subs().len();
                    flog::event(&["open", &t0.elapsed().as_millis().to_string(), &v.feed.entries.len().to_string(), &feeds.to_string()]);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Subscriptions, cached until the engine saves a change (was cloned under the lock several times per frame).
    fn feed_subs(&self) -> Arc<Vec<Subscription>> {
        let Some(eng) = &self.feed.eng else { return Arc::new(vec![]) };
        let mut c = self.feed.subs_cache.borrow_mut();
        // Never wait on the engine lock in a frame: a reload / refresh holding it
        // stalled the home ⇄ feed swipe ~200 ms. Busy → last cached list.
        match eng.try_lock() {
            Ok(e) => { if c.as_ref().map_or(true, |(g, _)| *g != e.gen) { *c = Some((e.gen, Arc::new(e.subs.feeds.clone()))) } }
            Err(_) if c.is_some() => {}
            Err(_) => { let e = eng.lock().unwrap(); *c = Some((e.gen, Arc::new(e.subs.feeds.clone()))) }
        }
        c.as_ref().unwrap().1.clone()
    }

    /// What the order of the list depends on, besides the articles.
    fn feed_rank_in(&self) -> RankIn {
        RankIn {
            subs: self.feed_subs(),
            cur: self.feed.article.as_ref().map(|a| (a.0.item.feed_url.clone(), a.0.item.key.clone())),
            prefs: self.feed.prefs.clone(),
            tag: self.feed.tag.clone(),
        }
    }

    fn feed_rerank(&mut self) {
        let out = rank_list(&self.feed.entries, &self.feed_rank_in());
        self.feed_show_ranked(out);
    }

    fn feed_show_ranked(&mut self, out: RankOut) {
        let list = out.digest.is_none();
        self.feed.ranked = out.ranked; self.feed.digest = out.digest; self.feed.script_fallback = out.fallback;
        if list { self.feed_smart_filter() }
    }

    /// `open_page`: only feeds older than 15 min (the page-open rule); else all due.
    fn feed_refresh(&mut self, open_page: bool, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        if self.feed.refreshing {
            return;
        }
        self.feed.refreshing = true;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let now = now_s();
            let due = {
                let e = eng.lock().unwrap();
                if open_page { e.due(now, true) } else { Ok(e.subs.feeds.iter().filter(|f| !f.muted).map(|f| f.url.clone()).collect()) }
            };
            let due = match due { Ok(d) => d, Err(e) => return Err(e.to_string()) };
            // Fetch without holding the lock across the network (the UI can still read), 6 at a time.
            let reqs = eng.lock().unwrap().requests(&due);
            let fetched = tang_feed::engine::fetch_parallel(&HttpTransport::default(), reqs, tang_feed::engine::FETCH_WORKERS);
            let mut e = eng.lock().unwrap();
            let replay = tang_feed::engine::Replay::new(fetched);
            e.refresh(&replay, &due, now).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                v.feed.refreshing = false;
                match r {
                    Ok(rep) => {
                        flog::event(&["refresh", &rep.fetched.to_string(), &rep.new_items.to_string(), &rep.errors.len().to_string()]);
                        if rep.new_items > 0 { v.feed_smart_on_demand(cx) }
                        v.feed.report = Some(rep)
                    }
                    Err(e) => log::error!("feed refresh: {e}"),
                }
                if std::mem::take(&mut v.feed.pending_start_over) { v.feed.pending_refresh = false; v.feed_start_over(cx); return }
                v.feed_reload(cx);
                if std::mem::take(&mut v.feed.pending_refresh) { v.feed_refresh(false, cx) }
            });
        })
        .detach();
    }

    fn feed_mark(&mut self, i: usize, f: impl FnOnce(&tang_feed::store::Store, &str, &str) + Send + 'static, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        let Some(r) = self.feed.ranked.get(i) else { return };
        let (feed, key) = (r.entry.item.feed_url.clone(), r.entry.item.key.clone());
        cx.background_executor().spawn(async move { f(&eng.lock().unwrap().store, &feed, &key) }).detach();
    }

    // ---------- thumbnails ----------

    /// Card style for ranked item `i`: picked from whether it HAS a thumbnail
    /// URL (not whether it loaded), so heights never jump when images land.
    fn feed_kind(&self, i: usize) -> CardKind {
        card_kind(self.feed.prefs.density, has_thumb(&self.feed.ranked[i].entry.item))
    }

    /// Card height for `item`. A card whose photo was resolved after layout grows
    /// from its text height to its photo height (the only height change a card has).
    fn feed_card_h(&self, item: &tang_feed::Item) -> f32 {
        let (d, s) = (self.feed.prefs.density, tang_ui::font_scale());
        let full = card_h_at(card_kind(d, has_thumb(item)), s);
        let k = feed_key(&item.key);
        match self.feed.grown.get(&k) {
            Some(true) if has_thumb(item) => {
                let from = card_h_at(card_kind(d, false), s);
                from + (full - from) * self.appear_lv(192, k)
            }
            _ => full,
        }
    }

    /// Prefix sums of the ranked cards' heights (see `card_tops`).
    fn feed_tops(&self) -> Vec<f32> {
        card_tops(self.feed.ranked.iter().map(|r| self.feed_card_h(&r.entry.item)))
    }

    /// Unmetered right now (JNI), re-read at most every 5 s.
    fn feed_unmetered(&self) -> bool {
        let (at, v) = self.feed.net.get();
        if at.is_some_and(|t| t.elapsed().as_secs_f32() < 5.0) { return v }
        let v = br::unmetered();
        self.feed.net.set((Some(Instant::now()), v));
        v
    }

    /// Look up card photos for aggregator items near the viewport (`lo..hi`) that
    /// have none: unmetered only, at most `preview::MAX_IN_FLIGHT` pages at once,
    /// each item asked once (the store keeps the answer, "none found" included).
    fn feed_previews(&mut self, lo: usize, hi: usize, cx: &mut Context<Self>) {
        if self.feed.preview_in_flight >= preview::MAX_IN_FLIGHT || self.feed.eng.is_none() { return }
        let want: Vec<(u64, String, String, String)> = self.feed.ranked.iter().take(hi).skip(lo)
            .filter(|r| !has_thumb(&r.entry.item))
            .filter_map(|r| { let l = r.entry.item.link.clone()?; Some((feed_key(&r.entry.item.key), r.entry.item.feed_url.clone(), r.entry.item.key.clone(), l)) })
            .filter(|(k, f, _, l)| !self.feed.preview_asked.contains(k) && l.starts_with("https://") && preview::off_feed(f, l))
            .take(preview::MAX_IN_FLIGHT - self.feed.preview_in_flight).collect();
        if want.is_empty() || !preview::may_resolve(self.feed_unmetered() || self.feed.prefs.images_on_data) { return }
        for (k, feed, key, link) in want {
            self.feed.preview_asked.insert(k);
            self.feed.preview_in_flight += 1;
            let eng = self.feed.eng.clone().unwrap();
            let (f2, k2) = (feed.clone(), key.clone());
            let task = cx.background_executor().spawn(async move {
                if let Ok(Some(known)) = eng.lock().unwrap().store.preview(&feed, &key) { return known }
                let found = match HttpTransport::with_timeout(preview::PAGE_TIMEOUT_SECS).get_prefix(&link, Kind::Preview, preview::PAGE_CAP_BYTES) {
                    Ok(b) => preview::find(&link, &String::from_utf8_lossy(&b)),
                    // A failed fetch is not "none found": it may be asked again next session.
                    Err(_) => return None,
                };
                let _ = eng.lock().unwrap().store.set_preview(&feed, &key, found.as_deref(), now_s());
                found
            });
            cx.spawn(async move |this, cx| {
                let url = task.await;
                let _ = this.update(cx, |v, cx| {
                    v.feed.preview_in_flight = v.feed.preview_in_flight.saturating_sub(1);
                    if let Some(u) = url { v.feed_set_preview(&f2, &k2, u) }
                    cx.notify();
                });
            }).detach();
        }
    }

    /// An item gained a card photo: the card grows into its photo form in place,
    /// or, when it lies wholly above the viewport, swaps at once with the scroll moved
    /// by the same amount so nothing on screen shifts.
    fn feed_set_preview(&mut self, feed: &str, key: &str, url: String) {
        if !preview::acceptable(&url) { return }
        let same = |it: &tang_feed::Item| it.feed_url == feed && it.key == key && it.thumbnail.is_none();
        for e in self.feed.entries.iter_mut().filter(|e| same(&e.item)) { e.item.thumbnail = Some(url.clone()) }
        let Some(i) = self.feed.ranked.iter().position(|r| same(&r.entry.item)) else { return };
        let old = self.feed_tops();
        let off = -f32::from(self.feed.scroll.offset().y);
        self.feed.ranked[i].entry.item.thumbnail = Some(url);
        let k = feed_key(key);
        let above = self.feed.screen == Screen::List && old[i + 1] - GAP <= off;
        self.feed.grown.insert(k, !above);
        if above {
            let d = self.feed_card_h(&self.feed.ranked[i].entry.item) - (old[i + 1] - old[i] - GAP);
            self.feed.scroll.set_offset(gpui::point(px(0.0), px(-(off + d))));
        }
    }

    /// Card index range to build: one screen above to about two below the viewport.
    fn feed_window(&self, tops: &[f32]) -> (usize, usize) {
        window_range(-f32::from(self.feed.scroll.offset().y), f32::from(self.feed.scroll.bounds().size.height), tops)
    }

    /// Only cards within about two screens of the viewport may load thumbnails
    /// (the list draws every card; 500 items must not mean 500 image requests).
    fn feed_near_view(&self, i: usize) -> bool {
        i < self.feed.near_hi + 4
    }

    /// Swap the card size behind a faded-out list, keeping the card at the
    /// top of the screen at the top and not marking anything read that the
    /// new heights merely moved above the offset.
    fn feed_apply_density(&mut self, d: Density) {
        let old = self.feed_tops();
        let off = -f32::from(self.feed.scroll.offset().y);
        let i = old[1..].partition_point(|y| y - GAP <= off);
        let frac = (off - old.get(i).copied().unwrap_or(0.0)).max(0.0);
        self.feed.prefs.density = d;
        self.feed_save_prefs();
        let new = self.feed_tops();
        let h = new.get(i + 1).zip(new.get(i)).map_or(0.0, |(b, a)| b - a);
        let y = new.get(i).copied().unwrap_or(0.0) + frac.min(h);
        self.feed.scroll.set_offset(gpui::point(px(0.0), px(-y)));
        let past = new[1..].partition_point(|t| 8.0 + t <= y);
        self.feed.seen_past = self.feed.seen_past.max(past);
    }

    fn feed_thumb(&mut self, url: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some(t) = self.feed.thumbs.get(url) {
            return t.clone();
        }
        // The page is open, so thumbnails may load on any network (roadmap rule).
        if !url.starts_with("https://") {
            self.feed.thumb_fail.insert(url.to_string());
            return None;
        }
        if !thumbs::may_fetch_thumbs(self.feed_unmetered(), self.feed.hosted) {
            return None;
        }
        self.feed.thumbs.insert(url.to_string(), None);
        let (u, cache) = (url.to_string(), self.feed.cache.clone());
        let task = cx.background_executor().spawn(async move {
            let bytes = match cache.as_ref().and_then(|c| c.get(&u)) {
                Some(b) => b,
                None => {
                    let req = Request::plain(u.clone(), Kind::Thumb);
                    match HttpTransport::default().get(&req) {
                        Outcome::Fresh { body, .. } => {
                            if let Some(c) = &cache { let _ = c.put(&u, &body); }
                            body
                        }
                        _ => return None,
                    }
                }
            };
            decode_thumb(&bytes)
        });
        let key = url.to_string();
        cx.spawn(async move |this, cx| {
            let im = task.await;
            let _ = this.update(cx, |v, cx| {
                if im.is_none() { v.feed.thumb_fail.insert(key.clone()); }
                v.feed.thumbs.insert(key, im);
                cx.notify();
            });
        })
        .detach();
        None
    }

    // ---------- input ----------

    /// The rules / script editor changed: re-check it.
    pub(super) fn feed_rules_changed(&mut self) {
        let src = self.feed.input.text();
        self.feed.rules_status = match self.feed.screen {
            Screen::Script(_) => script::status_line(src),
            Screen::LowdownScript => tang_core::lowdown_script::status_line(src),
            _ => rules::status_line(src),
        };
    }

    /// Focus a feed field. Single-line fields get a fresh state holding
    /// `initial`; the rules / script editor keeps its document.
    /// Save the shared edit buffer into the field it belongs to (focus moving
    /// away, ✓, tap outside), so another field never shows its text.
    pub(super) fn feed_stash(&mut self, f: Field) {
        let t = self.feed.input.text().to_string();
        match f {
            Field::Url => self.feed.url_text = t,
            Field::Git => self.feed.git_text = t,
            Field::Tag => self.feed.add_tag = t.trim().to_string(),
            _ => {}
        }
    }

    pub(super) fn feed_focus(&mut self, f: Field, initial: String) {
        if self.feed.focus == Some(f) && self.focused == Some(FocusedField::Feed(f)) {
            return;
        }
        if let Some(prev) = self.feed.focus.filter(|p| *p != f) {
            self.feed_stash(prev);
        }
        self.feed.focus = Some(f);
        if f == Field::Rules {
            if self.feed.input.edit.mode() != tang_core::text_edit::Mode::MultiLine {
                self.feed.input = text_input::multi(&initial, text_input::cap::FEED_EDITOR);
            }
        } else {
            self.feed.input = text_input::single(&initial, text_input::cap::FEED);
        }
        self.focus_field(FocusedField::Feed(f));
    }

    pub(super) fn feed_submit(&mut self, f: Field, cx: &mut Context<Self>) {
        // URL and Git read their own saved value (the shared buffer may hold
        // another field's text); the callers stash the focused field first.
        let text = match f {
            Field::Url => self.feed.url_text.trim().to_string(),
            Field::Git => self.feed.git_text.trim().to_string(),
            _ => self.feed.input.text().trim().to_string(),
        };
        match f {
            Field::Url if !text.is_empty() => self.feed_discover(text, cx),
            Field::Git if !text.is_empty() => self.feed_git_list(text, cx),
            Field::Tag => self.feed.add_tag = text,
            Field::NewTag if !text.is_empty() => {
                if let Screen::Tags(i) = self.feed.screen {
                    let mut e = self.feed.ranked.get(i).map(|r| r.entry.clone());
                    if let Some(e) = e.as_mut() {
                        if !e.user_tags.contains(&text) { e.user_tags.push(text.to_lowercase()) }
                        self.feed_save_tags(i, e.user_tags.clone(), e.rejected_tags.clone(), cx);
                    }
                }
            }
            Field::Retag => {
                if let (Some(url), Some(eng)) = (self.feed.rename_target.take(), self.feed.eng.clone()) {
                    let tags: Vec<String> = text.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                    let _ = eng.lock().unwrap().edit(&url, |s| s.tags = tags);
                    self.feed_rerank();
                }
            }
            Field::Rename => {
                if let (Some(url), Some(eng)) = (self.feed.rename_target.take(), self.feed.eng.clone()) {
                    if !text.is_empty() { let _ = eng.lock().unwrap().edit(&url, |s| s.title = text); }
                }
            }
            _ => {}
        }
    }

    // ---------- add / discover ----------

    fn feed_discover(&mut self, typed: String, cx: &mut Context<Self>) {
        let url = discover::normalise_input(&typed);
        self.feed.candidates.clear();
        if tang_feed::fetch::check_url(&url).is_err() {
            self.feed.status = Some("Not HTTPS — Tang only fetches feeds over HTTPS".into());
            return;
        }
        self.feed.status = Some("Looking for feeds…".into());
        let task = cx.background_executor().spawn(async move { discover_feeds(&url) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                v.feed.status = match &r { Ok(c) if c.is_empty() => Some("No feeds found on that page".into()), Ok(_) => None, Err(e) => Some(e.clone()) };
                v.feed.candidates = r.unwrap_or_default();
                v.feed.picked = v.feed.candidates.iter().filter(|c| c.error.is_none()).take(1).map(|c| c.found.url.clone()).collect();
                cx.notify();
            });
        })
        .detach();
    }

    fn feed_subscribe_picked(&mut self, list: Option<String>, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        let tag = self.feed.add_tag.trim().to_string();
        let mut subs = vec![];
        let titles: HashMap<String, String> = self.feed.candidates.iter().map(|c| (c.found.url.clone(), c.found.title.clone().unwrap_or_default()))
            .chain(self.feed.lists.iter().filter_map(|l| l.feeds.as_ref()?.as_ref().ok()).flatten().map(|s| (s.url.clone(), s.title.clone())))
            .chain(self.feed.git.files.iter().filter_map(|f| f.1.as_ref()).flatten().map(|s| (s.url.clone(), s.title.clone())))
            .collect();
        for u in &self.feed.picked {
            let mut s = Subscription::new(u.clone(), titles.get(u).cloned().unwrap_or_default());
            if !tag.is_empty() { s.tags = tang_feed::model::split_tags([tag.as_str()]) }
            s.list = list.clone();
            subs.push(s);
        }
        let asked = subs.len();
        let n = { let mut e = eng.lock().unwrap(); e.subscribe_all(subs).map(|x| x.0).unwrap_or(0) };
        // Feeds already followed merge their tags instead of doubling up.
        let merged = asked.saturating_sub(n);
        self.feed.status = Some(match (n, merged) {
            (0, m) if m > 0 => "Already followed: tags merged".to_string(),
            (n, 0) => format!("Added {n} feed{}", if n == 1 { "" } else { "s" }),
            (n, m) => format!("Added {n} feed{} · {m} already followed, tags merged", if n == 1 { "" } else { "s" }),
        });
        self.feed.picked.clear();
        self.feed.screen = Screen::List;
        br::configure_job(true);
        self.feed.refreshing = false;
        self.feed_refresh(true, cx);
    }

    fn feed_import_opml(&mut self, cx: &mut Context<Self>) {
        // SAF picker lives in Java; the result comes back as text through the pending channel.
        let _ = cx;
        self.feed.status = Some("Pick an .opml file…".into());
        self.feed.picking = true;
        br::pick_document("feed-opml");
    }

    /// The picked OPML text (from the document picker callback).
    pub(super) fn feed_opml_picked(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(eng) = self.feed_engine() else { return };
        let t0 = Instant::now();
        match opml::import(text) {
            Ok(subs) => {
                let n = subs.len();
                let r = eng.lock().unwrap().subscribe_all(subs);
                match &r {
                    Ok((a, _)) => flog::event(&["import", &n.to_string(), &a.to_string(), &t0.elapsed().as_millis().to_string()]),
                    Err(e) => flog::event(&["import-error", &e.to_string()]),
                }
                self.feed.status = Some(match r { Ok((a, h)) => format!("Imported {a} feeds{}", if h > 0 { format!(" · {h} HTTP-only refused") } else { String::new() }), Err(e) => e.to_string() });
                self.feed_refresh(true, cx);
            }
            Err(e) => { flog::event(&["import-error", &e.to_string()]); self.feed.status = Some(e.to_string()) }
        }
        cx.notify();
    }

    fn feed_open_lists(&mut self, cx: &mut Context<Self>) {
        self.feed.screen = Screen::Browse;
        let mine: Vec<ListSource> = self.feed.eng.as_ref().map(|e| e.lock().unwrap().subs.lists.clone()).unwrap_or_default();
        self.feed.lists = lists::builtins().into_iter().chain(mine).map(|source| ListView { source, feeds: None }).collect();
        // Fetched only now, while the Browse sheet is open.
        for i in 0..self.feed.lists.len() {
            let urls = self.feed.lists[i].source.opml_urls.clone();
            let task = cx.background_executor().spawn(async move { fetch_opml_all(&urls) });
            cx.spawn(async move |this, cx| {
                let r = task.await;
                let _ = this.update(cx, |v, cx| {
                    if let Some(l) = v.feed.lists.get_mut(i) { l.feeds = Some(r) }
                    v.feed_sync_offer(i);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Keep in sync: note feeds new in the list (offered as unchecked rows, never added).
    fn feed_sync_offer(&mut self, i: usize) {
        let Some(l) = self.feed.lists.get(i) else { return };
        if !l.source.keep_in_sync { return }
        let Some(Ok(cur)) = &l.feeds else { return };
        let Some(eng) = self.feed.eng.clone() else { return };
        let mut e = eng.lock().unwrap();
        let new: Vec<String> = lists::new_in_list(&l.source, cur, &e.subs.feeds).iter().map(|s| s.url.clone()).collect();
        if let Some(src) = e.subs.lists.iter_mut().find(|x| x.id == l.source.id) {
            src.seen.extend(new);
            let _ = e.save();
        }
    }

    fn feed_git_list(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(host) = lists::classify(&url) else {
            self.feed.git.status = Some("Use an HTTPS Git repo or .opml URL".into());
            return;
        };
        self.feed.git = GitPick { host: Some(host.clone()), keep_sync: true, status: Some("Reading the repository…".into()), ..Default::default() };
        let task = cx.background_executor().spawn(async move {
            let paths = match lists::tree_url(&host) {
                None => vec![String::new()],
                Some(t) => match get_text(&t, Kind::List) { Ok(j) => lists::opml_paths(&j), Err(e) => return Err(e) },
            };
            Ok(paths.into_iter().map(|p| { let u = lists::raw_url(&host, &p); let subs = get_text(&u, Kind::List).ok().and_then(|x| opml::import(&x).ok()); (if p.is_empty() { u } else { p }, subs) }).collect::<Vec<_>>())
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok(files) if files.is_empty() => v.feed.git.status = Some("No .opml files in that repository".into()),
                    Ok(files) => { v.feed.git.status = None; v.feed.git.files = files.into_iter().map(|(p, s)| (p, s, true)).collect() }
                    Err(e) => v.feed.git.status = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn feed_add_git_list(&mut self, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        let Some(host) = self.feed.git.host.clone() else { return };
        let urls: Vec<String> = self.feed.git.files.iter().filter(|f| f.2).map(|f| lists::raw_url(&host, &f.0).replace(&lists::raw_url(&host, ""), "").to_string())
            .map(|p| if p.starts_with("https://") { p } else { lists::raw_url(&host, &p) }).collect();
        let name = match &host { Host::GitHub { owner, repo } | Host::Gitea { owner, repo, .. } => format!("{owner}/{repo}"), Host::GitLab { path, .. } => path.clone(), Host::DirectOpml(u) => host_of(u) };
        let feeds: Vec<String> = self.feed.git.files.iter().filter(|f| f.2).filter_map(|f| f.1.as_ref()).flatten().map(|s| s.url.clone()).collect();
        {
            let mut e = eng.lock().unwrap();
            let id = format!("git:{name}");
            e.subs.lists.retain(|l| l.id != id);
            e.subs.lists.push(ListSource { id, name, opml_urls: urls, keep_in_sync: self.feed.git.keep_sync, seen: feeds });
            let _ = e.save();
        }
        self.feed_open_lists(cx);
    }

    // ---------- tags / why ----------

    fn feed_save_tags(&mut self, i: usize, user: Vec<String>, rejected: Vec<String>, cx: &mut Context<Self>) {
        if let Some(r) = self.feed.ranked.get_mut(i) {
            r.entry.user_tags = user.clone();
            r.entry.rejected_tags = rejected.clone();
        }
        self.feed_mark(i, move |s, f, k| { let _ = s.set_tags(f, k, &user, &rejected); }, cx);
        self.feed_tag_suggestions(i);
    }

    fn feed_tag_suggestions(&mut self, i: usize) {
        if let Some(r) = self.feed.ranked.get(i) {
            self.feed.suggestions = tags::suggest(&r.entry, &self.feed.entries, 3);
        }
    }

    fn feed_less_like(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(r) = self.feed.ranked.get(i).cloned() else { return };
        let ft = self.feed_subs().iter().find(|s| s.url == r.entry.item.feed_url).map(|s| s.tags.clone()).unwrap_or_default();
        let t = tags::effective(&r.entry, &ft);
        self.feed.prefs.tag_weights.less_like(&t);
        self.feed_save_prefs();
        self.feed_mark(i, |s, f, k| { let _ = s.flag(f, k, Flag::LessLike); }, cx);
        if let Some(e) = self.feed.entries.iter_mut().find(|e| e.item.key == r.entry.item.key && e.item.feed_url == r.entry.item.feed_url) { e.less_like = true }
        self.feed.screen = Screen::List;
        self.feed.menu = None;
        self.feed_rerank();
    }

    // ---------- reader ----------

    fn feed_open_item(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(r) = self.feed.ranked.get(i).cloned() else { return };
        self.feed_mark(i, |s, f, k| { let _ = s.opened(f, k); }, cx);
        if let Some(e) = self.feed.entries.iter_mut().find(|e| e.item.key == r.entry.item.key && e.item.feed_url == r.entry.item.feed_url) { e.read = true; e.opened = true }
        if let Some(x) = self.feed.ranked.get_mut(i) { x.entry.read = true; x.entry.opened = true }
        self.feed_open_entry(r.entry, cx);
    }

    /// Open an article (from the list or History): browser or the reader.
    fn feed_open_entry(&mut self, entry: Entry, cx: &mut Context<Self>) {
        // The list's menus don't follow into the reader.
        self.feed.menu = None;
        struct R { entry: Entry }
        let r = R { entry };
        let open_in = self.feed_subs().iter().find(|s| s.url == r.entry.item.feed_url).map_or(OpenIn::Reader, |s| s.open_in);
        let Some(link) = r.entry.item.link.clone() else { return };
        if open_in == OpenIn::Browser {
            br::open_url(&link, true);
            return;
        }
        let mut clock = ReadClock::new();
        clock.visible(Instant::now().elapsed().as_secs_f64() + mono());
        self.feed.show_images.clear();
        let content = r.entry.item.content.clone().filter(|_| r.entry.item.words >= 150);
        // Shorter feed text is still the fallback when the page comes back emptier.
        let feed_content = if content.is_none() { r.entry.item.content.clone().or_else(|| r.entry.item.summary.clone()) } else { None };
        let fetched_page = content.is_none();
        // The page is fetched anyway: an aggregator item with no photo takes its preview from it.
        let want_preview = fetched_page && !has_thumb(&r.entry.item) && preview::off_feed(&r.entry.item.feed_url, &link);
        let (eng, pf, pk) = (self.feed.eng.clone(), r.entry.item.feed_url.clone(), r.entry.item.key.clone());
        if want_preview { self.feed.preview_asked.insert(feed_key(&pk)); }
        self.feed.article = Some((r.entry.clone(), None, clock));
        self.feed.screen = Screen::Reader;
        self.feed.sheet_scroll = ScrollHandle::new();
        let task = cx.background_executor().spawn(async move {
            // Google News links are a script redirect: read the publisher's page instead.
            let link = if content.is_none() { tang_feed::gnews::resolve(&link).unwrap_or(link) } else { link };
            let html = match content { Some(c) => c, None => get_text(&link, Kind::Article)? };
            let found = if want_preview { Some(preview::find(&link, &html)) } else { None };
            if let (Some(f), Some(eng)) = (&found, &eng) { let _ = eng.lock().unwrap().store.set_preview(&pf, &pk, f.as_deref(), now_s()); }
            let mut art = reader::extract(&link, &html);
            // A page that rendered with scripts gives less than the feed already carried:
            // read the feed's own copy instead (GitLab activity, SPA blogs).
            if let Some(fc) = feed_content.as_deref() {
                let alt = reader::extract(&link, fc);
                if alt.words > art.words { art.blocks = alt.blocks; art.words = alt.words }
            }
            Ok::<_, String>((art, found.flatten(), pf, pk))
        });
        cx.spawn(async move |this, cx| {
            let a = task.await;
            let _ = this.update(cx, |v, cx| {
                let a = a.map(|(a, found, f, k)| { if let Some(u) = found { v.feed_set_preview(&f, &k, u) } a });
                if let Some(x) = v.feed.article.as_mut() { x.1 = Some(a) }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stop the reader clock and store read time, depth and the speed sample.
    fn feed_close_article(&mut self) {
        let Some((e, art, mut clock)) = self.feed.article.take() else { return };
        self.feed.sel = None;
        clock.hidden(mono());
        let depth = scroll_depth(&self.feed.sheet_scroll);
        let words = match &art { Some(Ok(a)) if a.words > 0 => a.words, _ => e.item.words };
        let secs = clock.total;
        flog::event(&["read", &host_of(&e.item.feed_url), &format!("{secs:.0}")]);
        if self.feed.prefs.speed.observe(e.read_secs + secs, words, depth) {
            self.feed_save_prefs();
        }
        if let Some(eng) = self.feed.eng.clone() {
            std::thread::spawn(move || { let _ = eng.lock().unwrap().store.reading(&e.item.feed_url, &e.item.key, secs, depth); });
        }
        // The article just read leaves the list (it's in History now).
        self.feed_rerank();
        if self.feed.history {
            self.feed.history_dirty = true;
        }
    }

    // ---------- drawing ----------

    /// The feed as pager page content. `top` / `bottom` are the insets to keep clear.
    pub(super) fn feed_page(&mut self, top: f32, bottom: f32, window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        let _trace = actions::trace("tang feed_page");
        if !self.feed.hosted {
            self.feed_page_enter(cx);
        }
        self.feed.kb = self.bottom_inset(window.scale_factor());
        self.feed.scale = window.scale_factor();
        if self.feed_reader_shown() { ARTICLE_SHOWN.store(true, std::sync::atomic::Ordering::Relaxed); }
        let browsing = matches!(self.feed.screen, Screen::Browse | Screen::ListDetail(_) | Screen::AddGit);
        if browsing != self.feed.browse_logged {
            self.feed.browse_logged = browsing;
            flog::event(&["browse", if browsing { "open" } else { "close" }]);
        }
        if self.feed.picking {
            if let Some((tag, text)) = br::take_document() {
                self.feed.picking = false;
                match tag.as_str() {
                    "feed-opml" => self.feed_opml_picked(&text, cx),
                    "feed-rules" => self.feed_rules_picked(&text, cx),
                    _ => {}
                }
            }
        }
        let t = self.themes.active().clone();
        // v2: the list and the reader sit on home's paper (grain, wallpaper peek, glare).
        let paper = self.feed_paper();
        let mut root = div().id("feed-page").size_full().relative().when(!paper, |d| d.bg(c(t.bg()))).pt(px(top)).flex().flex_col().text_color(c(t.text()));
        // A16: the reader pushes in from the right; Back brings the list in from the left (P1).
        let reading = self.feed_reader_shown();
        let (rm, ds) = (self.fx.rm(), self.fx.ds());
        let dir = if reading { 1 } else { -1 };
        let l = self.fx.feed_screen.look(&mut self.fx.a, &reading, Some(tang_ui::enter::Pattern::Push { dir }), rm, ds);
        let layer = tang_ui::enter::wrap(div().relative().flex_1().min_h_0().flex().flex_col(), &l);
        if reading {
            root = root.child(layer.child(self.feed_reader_view(&t, bottom, cx)));
        } else {
            // FAB (design: FAB · Standard): Add, bottom-right over the list.
            // Occlude: the card under the FAB must not take its tap.
            let fab = div().absolute().right(px(SIDE)).bottom(px(bottom + 16.0)).occlude().child(
                if self.feed_paper() {
                    // Paper: a raised paper bump, the glyph in ink.
                    self.icon_btn_press_hook(div().id("feed-add").relative().flex_none().size(px(48.0)).rounded(px(24.0))
                        .children(self.a11y.mark("feed-add".to_string(), tang_core::a11y::Role::Button, tang_core::a11y::FEED_ADD, tang_core::a11y::flag::CLICKABLE))
                        .active(|d| d.opacity(0.88))
                        .child(self.feed_bump(24.0 + super::emboss_proto::TALL))
                        // Its paper and shadow go over the list behind it (the renderer, at this marker).
                        .child({ let [h, s, l] = gpui_wgpu::emboss::TALL_MARK; div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }) })
                        .child(div().absolute().inset_0().flex().items_center().justify_center().child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Plus, c(t.text()), 24.0))), "feed-add".to_string())
                } else {
                    self.fab("feed-add", tang_core::a11y::FEED_ADD, tang_ui::glyph::Glyph::Plus, t.accent(), t.bg())
                }
                    .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Add; v.feed.status = None; cx.notify(); })));
            root = root.child(layer.child(self.feed_header(&t, cx)).child({
                let plain = !(self.feed.history);
                let list = self.feed_list(&t, bottom, cx);
                if paper && plain { list_edges(list, bottom) } else { list }
            }).child(fab));
        }
        // B12: the item menu enters / exits through its presence.
        if let Some(&i) = self.fx.feed_menu.drawn() {
            let els = self.feed_item_menu(&t, i, cx);
            root = root.children(self.fx.layer(&self.fx.feed_menu, els, super::fx_view::Layers::ScrimFirst));
        }
        // Read aloud sheet closed (back, close or the page left): silence "Hear it" now.
        if !matches!(self.feed.screen, Screen::ReadAloud) { self.feed_speak_sample_off(); }
        // A16 / A17: sub-screen sheets rise and sink (P2); the snapshot screen
        // is restored for the exit's view call only.
        if let Some(shown) = self.fx.feed_sheet.drawn().cloned() {
            let live = std::mem::replace(&mut self.feed.screen, shown);
            let els = self.feed_sheet(&t, bottom, cx);
            self.feed.screen = live;
            root = root.children(self.fx.layer(&self.fx.feed_sheet, els, super::fx_view::Layers::ScrimFirst));
        }
        if let Some(article) = &mut self.feed.article {
            // Scrolling the reader counts as activity (splits long visible intervals).
            article.2.activity(mono());
        }
        root.into_any_element()
    }

    fn feed_header(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let updated = header_status(now_s(), self.feed.refreshing, self.feed.clearing, self.feed.pending_refresh, self.feed.last_refreshed);
        let ax_btn = |key: &str, text: &str| self.a11y.mark(key.to_string(), tang_core::a11y::Role::Button, text, tang_core::a11y::flag::CLICKABLE);
        let (ax_sort, ax_more) = (ax_btn("feed-sort", tang_core::a11y::FEED_SORT), ax_btn("feed-more", "More feed options"));
        let slop = (popup::ROW_HIT - BTN) / 2.0;
        let paper = self.feed_paper();
        let pc = self.paper_cards.clone();
        let bump = move |r: f32| paper_bump(pc.clone(), r);
        let btn = |id: &'static str, g: RecGlyph| {
            if paper {
                // v2: a round paper key (48 dp ridge, the cup inside); the glyph sits in the cup.
                return div().id(id).relative().size(px(popup::ROW_HIT)).my(px(-slop)).flex().items_center().justify_center().group(id)
                    .child(bump(popup::ROW_HIT / 2.0))
                    .child(div().id("ring").size(px(40.0)).rounded(px(20.0)).flex().items_center().justify_center()
                        .group_active(id, |d| d.bg(c(popup::muted(t)))).child(rec_glyph(g, c(t.text()), 20.0)));
            }
            // 48 dp hit (and a11y node) around the 32 dp ring, pulled back
            // vertically to the ring's height; side by side at a 48 dp stride so
            // neighbouring hits never overlap (rings sit 16 dp apart).
            div().id(id).relative().size(px(popup::ROW_HIT)).my(px(-slop)).flex().items_center().justify_center().group(id)
                .child(div().id("ring").size(px(BTN)).rounded(px(BTN)).border_2().border_color(c(t.text())).flex().items_center().justify_center()
                    .group_active(id, |d| d.bg(c(popup::muted(t)))).child(rec_glyph(g, c(t.text()), 20.0)))
        };
        // Tags: never wait on the engine mid-animation (a refresh may hold it);
        // reuse the last list and rebuild labels only when the tags change.
        if let Some(tags) = self.feed.eng.as_ref().and_then(|e| e.try_lock().ok().map(|g| g.tags())) {
            if tags != self.feed.chip_tags {
                self.feed.chip_labels = std::iter::once("All".into()).chain(tags.iter().map(|tg| gpui::SharedString::from(tg.clone()))).collect();
                self.feed.chip_tags = tags;
            }
        } else if self.feed.eng.is_none() && !self.feed.chip_tags.is_empty() {
            self.feed.chip_tags.clear();
            self.feed.chip_labels = vec!["All".into()];
        }
        if self.feed.chip_labels.is_empty() {
            self.feed.chip_labels = vec!["All".into()];
        }
        let tags = self.feed.chip_tags.clone();
        // History (read articles, by date) is a header button, not a tag.
        let labels = self.feed.chip_labels.clone();
        let ts = cx.text_system().clone();
        let widths = self.feed.chips.widths(&labels, |l| tang_ui::measure_cx(&ts, l, tang_ui::Type::P));
        // History keeps the tag row as it was (a tag tap leaves History).
        let sel = self.feed.tag.as_deref().and_then(|tg| tags.iter().position(|x| x == tg)).map_or(0, |i| i + 1);
        let mut taps: Vec<Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>> =
            vec![Box::new(cx.listener(|v, _: &gpui::ClickEvent, _w, cx| { v.feed.history = false; v.feed.tag = None; v.feed_rerank(); cx.notify(); }))];
        for tg in tags.iter().cloned() {
            taps.push(Box::new(cx.listener(move |v, _: &gpui::ClickEvent, _w, cx| {
                v.feed.history = false;
                v.feed.tag = if v.feed.tag.as_deref() == Some(tg.as_str()) { None } else { Some(tg.clone()) };
                v.feed.scroll = ScrollHandle::new();
                v.feed_rerank();
                cx.notify();
            })));
        }
        let k = crate::ui::motion_k(self.anim_scale, tang_ui::pill::reduce_motion());
        let chip_scroll = self.feed.chip_scroll.clone();
        let marks = labels.iter().enumerate().map(|(i, l)| self.a11y.mark(format!("feed-chip/{i}"), tang_core::a11y::Role::Button, l.to_string(),
            tang_core::a11y::flag::CLICKABLE | if i == sel { tang_core::a11y::flag::SELECTED } else { 0 })).collect();
        if paper { tang_ui::chip_row::GLASS_SINK.with(|g| *g.borrow_mut() = Some(self.paper_pills.clone())); }
        let chips = tang_ui::chip_row(t, "feed-chip", &mut self.feed.chips, &labels, &widths, sel, &[], &chip_scroll, if paper { 6.0 } else { SIDE }, k, taps, marks);
        // v2: the tags sit in a well pressed into the paper (the command bar's
        // latex well); the selected tag is a raised paper pill inside it.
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
        div().id("feed-header").min_h(px(header_h(tang_ui::font_scale()))).flex_none().flex().flex_col()
            .child(
                div().px(px(SIDE)).flex().items_center()
                    .child(div().flex_1().ty(Type::H1).text_color(c(t.text())).child("Feed"))
                    .child(div().flex().mr(px(-slop))
                        // History toggles: the ring fills while it shows.
                        .child({
                            let on = self.feed.history;
                            // The fill fades in and out with History (nothing pops).
                            let lv = self.tog(262, 0, on).clamp(0.0, 1.0);
                            let rs = if paper { 40.0 } else { BTN };
                            let b = div().id("feed-history").relative().size(px(popup::ROW_HIT)).my(px(-slop)).flex().items_center().justify_center().group("feed-history")
                                .when(paper, |d| d.child(self.feed_bump(popup::ROW_HIT / 2.0)))
                                .child(div().id("ring").relative().size(px(rs)).rounded(px(rs)).when(!paper, |d| d.border_2().border_color(c(t.text()))).flex().items_center().justify_center()
                                    .group_active("feed-history", |d| d.bg(c(popup::muted(t))))
                                    .child(div().absolute().inset_0().rounded(px(rs)).bg(c(t.text())).opacity(lv))
                                    .child(div().absolute().inset_0().flex().items_center().justify_center().opacity(1.0 - lv).child(rec_glyph(RecGlyph::History, c(t.text()), 20.0)))
                                    .child(div().absolute().inset_0().flex().items_center().justify_center().opacity(lv).child(rec_glyph(RecGlyph::History, c(t.bg()), 20.0))));
                            b.children(self.a11y.mark("feed-history".to_string(), tang_core::a11y::Role::Button, "History",
                                    tang_core::a11y::flag::CLICKABLE | if on { tang_core::a11y::flag::SELECTED } else { 0 }))
                                .on_click(cx.listener(|v, _, _w, cx| {
                                    v.feed.history = !v.feed.history;
                                    if v.feed.history {
                                        v.feed.history_dirty = true;
                                        v.feed.history_scroll = ScrollHandle::new();
                                    }
                                    cx.notify();
                                }))
                        })
                        .child(btn("feed-sort", RecGlyph::Sort).children(ax_sort).on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Sort; cx.notify(); })))
                        // Overflow: Refresh and Feed settings (settings live behind ⋮).
                        .child(btn("feed-more", RecGlyph::More).children(ax_more).on_click(cx.listener(|v, _, _w, cx| { v.feed.menu = Some(HEADER_MENU); cx.notify(); })))
),
            )
            .child(div().px(px(SIDE)).flex().flex_wrap().gap_x_2()
                .child(dm(Type::Details, c(t.text_dim()), updated))
                .child(dm(Type::Details, c(t.text_dim()), format!("· {}", self.feed.prefs.algorithm.label()))))
            .child(div().pt(px(10.0)).child(chips))
            .into_any_element()
    }

    fn feed_list(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.feed.history {
            return self.feed_history_view(t, bottom, cx);
        }
        let subs = self.feed_subs();
        let mut col = div().id("feed-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.feed.scroll)
            .mb(px(bottom)).px(px(SIDE)).pt(px(8.0)).pb(px(16.0)).flex().flex_col().gap(px(if self.feed_paper() { PAPER_GAP } else { GAP }))
            .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _w, cx| {
                // Redraw the launcher only when something visible changes: the scroll itself
                // repaints without it (a notify per event cost ~10 fps on the 10a).
                let tops = v.feed_tops();
                let before = (v.feed_window(&tops), v.feed.pull > 8.0, v.feed.seen_past);
                match e.touch_phase {
                    TouchPhase::Started => { v.feed.scroll_t0 = Some((None, Instant::now(), 0)); v.feed.paints.set((None, None, 0)); let _ = flog::frame_summary(); }
                    // fps over the frames actually painted during the gesture: (frames − 1) / (last − first).
                    TouchPhase::Ended | TouchPhase::Cancelled => if let (Some(_), (Some(first), Some(last), n)) = (v.feed.scroll_t0.take(), v.feed.paints.get()) {
                        let ms = (last - first).as_secs_f64() * 1000.0;
                        if n >= 5 && ms > 0.0 { flog::event(&["frames", &n.to_string(), &format!("{ms:.0}"), &format!("{:.0}", (n - 1) as f64 * 1000.0 / ms), &flog::frame_summary().unwrap_or_default()]); }
                    },
                    _ => {}
                }
                let dy: f32 = e.delta.pixel_delta(px(16.0)).y.into();
                let at_top = f32::from(v.feed.scroll.offset().y) >= -0.5;
                if at_top && dy > 0.0 { v.feed.pull += dy } else if dy < 0.0 { v.feed.pull = 0.0 }
                if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    if v.feed.pull > PULL_TRIGGER { v.feed_refresh(false, cx) }
                    v.feed.pull = 0.0;
                }
                v.feed_scrolled_past(&tops, cx);
                if (v.feed_window(&tops), v.feed.pull > 8.0, v.feed.seen_past) != before || v.feed.pull > PULL_TRIGGER {
                    cx.notify();
                }
            }));
        let paints = self.feed.paints.clone();
        let counting = self.feed.scroll_t0.is_some();
        // A fling or momentum scroll moves the offset without wheel events: if
        // the painted offset no longer matches the built window, rebuild it
        // (otherwise the bottom spacer shows as blank past the last built card).
        // Filled below from the drawn rows (leaving ones included), so the check
        // matches the window actually built.
        let win: std::rc::Rc<std::cell::RefCell<Option<(Vec<f32>, (usize, usize))>>> = Default::default();
        let (scroll, this, win_p) = (self.feed.scroll.clone(), cx.entity().downgrade(), win.clone());
        col = col.child(canvas(|_, _, _| {}, move |_, _, _, app| {
            if win_p.borrow().as_ref().is_some_and(|(ty, built)| window_range(-f32::from(scroll.offset().y), f32::from(scroll.bounds().size.height), ty) != *built) {
                let this = this.clone();
                app.defer(move |app| { let _ = this.update(app, |_, cx| cx.notify()); });
            }
            let (f, _, n) = paints.get();
            let now = Instant::now();
            paints.set((f.or(Some(now)), Some(now), n + 1));
            flog::painted();
        }).absolute().size_0());
        let _ = counting;
        // D2 (P8 in a P4 slot + P5): the pull / refreshing line grows in, its
        // text rolls between states, and it closes when done.
        let pl = self.tog(180, 0, self.feed.pull > 8.0 || self.feed.refreshing).clamp(0.0, 1.0);
        if pl > 0.0 {
            let label = if self.feed.refreshing { "Fetching the gang…" } else if self.feed.pull > PULL_TRIGGER { "Let go, bang" } else { "Pull for fresh slang" };
            col = col.child(div().flex().justify_center().max_h(px(24.0 * pl)).overflow_hidden().opacity(pl)
                .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(self.rolled(181, 0, label))));
        }
        // D2 (P8 in a P4 slot): state cards (status, empty, offline, errors,
        // nothing-yet) grow in and close their slot when they go.
        for (k, b) in self.feed.card_rec.borrow_mut().drain(..) {
            self.feed.cards_flip.record(&k, b);
        }
        let cards = self.feed_state_cards(t, &subs, cx);
        let keys: Vec<u64> = cards.iter().map(|(k, _)| *k).collect();
        let (shown, cmov) = self.feed.cards_flip.frame(&keys, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if cmov {
            self.icons_moving.set(true);
        }
        let mut cards: std::collections::HashMap<u64, AnyElement> = cards.into_iter().collect();
        for (k, fx) in shown {
            match cards.remove(&k).filter(|_| !fx.leaving) {
                Some(el) => {
                    let probe = super::flip_probe((self.feed.card_rec.clone(), k), fx);
                    col = col.child(if fx.is_rest() { div().relative().child(el).child(probe) } else {
                        div().relative().when(fx.grow < 1.0, |d| d.max_h(px({ let h = self.feed.cards_flip.height(&k); if h > 0.0 { h } else { 320.0 } } * fx.grow)).overflow_hidden()).child(div().relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).child(el).child(probe))
                    });
                }
                None => col = col.child(div().flex_none().h(px(self.feed.cards_flip.height(&k) * fx.grow))),
            }
        }
        // D2 (P9): digest <-> list crossfade.
        let dg = self.tog(182, 0, self.feed.digest.is_some()).clamp(0.0, 1.0);
        if let Some((slot, groups)) = self.feed.digest.clone() {
            col = col.child(div().opacity(dg).top(px(8.0 * (1.0 - dg))).relative().child(self.feed_digest_card(t, slot, &groups, cx)));
            return col.into_any_element();
        }
        // Card size switch: fade the list out, swap sizes, fade back in.
        let dz = self.tog(184, 0, self.feed.density_next.is_some()).clamp(0.0, 1.0);
        if dz >= 0.999 {
            if let Some(d) = self.feed.density_next.take() {
                self.feed_apply_density(d);
                cx.notify();
            }
        }
        let list_a = (1.0 - dg) * (1.0 - dz);
        // Each card's height is known up front (its style is fixed by whether it
        // has a thumbnail URL), so prefix sums place every card and only those near
        // the viewport are built; spacers keep the scroll extent (665 cards per
        // frame dropped a scroll gesture to 8 fps on the 10a).
        // D1 (P4): refresh / re-rank FLIPs cards from their old slot (known
        // heights: positions are known, no measuring), new items grow in from
        // the top with a stagger, dropped ones close their slot.
        let keys: Vec<u64> = self.feed.ranked.iter().map(|r| feed_key(&r.entry.item.key)).collect();
        let (rows, moving) = self.feed.flip.frame(&keys, Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        let index: std::collections::HashMap<u64, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
        // Leaving rows keep the height they last had.
        let hs: Vec<f32> = rows.iter().map(|(k, _)| match index.get(k) {
            Some(&i) => self.feed_card_h(&self.feed.ranked[i].entry.item),
            None => self.feed.flip.height(k),
        }).collect();
        let ty = card_tops(hs.iter().copied());
        for (d, (k, _)) in rows.iter().enumerate() {
            self.feed.flip.record(k, [0.0, ty[d], 0.0, hs[d]]);
        }
        let m = rows.len();
        let (lo, hi) = window_range(-f32::from(self.feed.scroll.offset().y), f32::from(self.feed.scroll.bounds().size.height), &ty);
        // Pictures load a little further ahead than cards are built.
        let near = (lo + 12).min(m);
        self.feed.near_hi = near;
        self.feed_previews(lo, near.min(self.feed.ranked.len()), cx);
        *win.borrow_mut() = Some((ty.clone(), (lo, hi)));
        if lo > 0 { col = col.child(div().flex_none().h(px(ty[lo] - GAP))) }
        for (d, (k, fx)) in rows[lo..hi].iter().enumerate() {
            let d = lo + d;
            let h = hs[d];
            let Some(&i) = index.get(k).filter(|_| !fx.leaving) else {
                // Dropped: its slot closes (GROW) — the entry is gone from the ranking.
                col = col.child(div().flex_none().h(px((h * fx.grow).max(0.0) - GAP * (1.0 - fx.grow))));
                continue;
            };
            let el = match self.feed_kind(i) {
                CardKind::Photo | CardKind::Text => self.feed_big(t, i, &subs, cx),
                CardKind::Thumb | CardKind::Line => self.feed_compact(t, i, &subs, cx),
            };
            let el = super::boxed(el).w_full().h(px(card_h_at(self.feed_kind(i), tang_ui::font_scale()))).flex_none().into_any_element();
            let el = if list_a < 1.0 { div().opacity(list_a).child(el).into_any_element() } else { el };
            // A card growing into its photo form: clipped to its current height.
            let full = card_h_at(self.feed_kind(i), tang_ui::font_scale());
            let el = if h < full - 0.5 { div().flex_none().h(px(h)).overflow_hidden().child(el).into_any_element() } else { el };
            col = col.child(if fx.is_rest() { el } else {
                div().flex_none().when(fx.grow < 1.0, |d| d.max_h(px(h * fx.grow)).overflow_hidden())
                    .child(div().relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).child(el)).into_any_element()
            });
        }
        if hi < m { col = col.child(div().flex_none().h(px(ty[m] - ty[hi] - GAP))) }
        col.into_any_element()
    }

    fn feed_state_cards(&mut self, t: &Theme, subs: &[Subscription], cx: &mut Context<Self>) -> Vec<(u64, AnyElement)> {
        // Paper: a raised paper bump like the story cards, not the flat card.
        let (paper, pc) = (self.feed_paper(), self.paper_cards.clone());
        let card = |id: &'static str| (if paper { div().relative().rounded(px(20.0)).child(paper_bump(pc.clone(), 24.0)) } else { tang_ui::card(t) }).id(id).p_4().flex().flex_col().gap_2();
        let action = |id: &'static str, label: &'static str| div().id(id).mt_1().h(px(36.0)).px_4().self_start().map(|d| tang_ui::pill_key(d, 18.0, t.text(), t.bg())).flex().items_center()
            .child(dm(Type::P, c(if tang_ui::skin::on() { t.text() } else { t.bg() }), label));
        let mut out = vec![];
        if let Some(s) = self.feed.status.clone() {
            out.push((feed_key("feed-status"), card("feed-status").child(dm(Type::P, c(t.text()), s)).on_click(cx.listener(|v, _, _w, cx| { v.feed.status = None; cx.notify(); })).into_any_element()));
        }
        if let Some(why) = self.feed.script_fallback.clone() {
            out.push((feed_key("feed-script-fallback"), card("feed-script-fallback").child(rt(Type::H4, c(t.danger()), "Your script went bang · showin' For you"))
                .child(dm(Type::P, c(t.text_dim()), why))
                .child(action("feed-script-fix", "Edit script").on_click(cx.listener(|v, _, _w, cx| {
                    if let Algorithm::Script(n) = v.feed.prefs.algorithm.clone() { v.feed_open_script(n); }
                    cx.notify();
                }))).into_any_element()));
        }
        if let Some(tc) = self.feed_smart_card(t, cx) { out.push((feed_key("feed-topic"), tc)) }
        if subs.is_empty() {
            out.push((feed_key("feed-empty"), card("feed-empty").child(rt(Type::H3, c(t.text()), "Not a dang feed yet")).child(dm(Type::P, c(t.text_dim()), "Add one by URL, pick from a curated list, or brang your own list from Git."))
                .child(action("feed-empty-add", "Add feeds").relative().children(self.a11y.mark("feed-empty-add", tang_core::a11y::Role::Button, "Add feeds", tang_core::a11y::flag::CLICKABLE)).on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Add; cx.notify(); }))).into_any_element()));
            return out;
        }
        if let Some(r) = &self.feed.report {
            if r.offline {
                let lw = last_worked(now_s(), self.feed.last_refreshed);
                let ago = lw[..1].to_uppercase() + &lw[1..];
                out.push((feed_key("feed-offline"), card("feed-offline").child(rt(Type::H4, c(t.text()), "Offline · showin' the stash")).child(dm(Type::P, c(t.text_dim()), format!("{ago}. Pull to retry when you're back online."))).into_any_element()));
            } else {
                // Only the (≤ 3) feeds shown: status() of every feed per frame cost hundreds of queries.
                let shown: Vec<(String, Option<i64>)> = r.errors.iter().take(3).map(|(u, _)| (u.clone(),
                    self.feed.eng.as_ref().and_then(|e| {
                        let mut cache = self.feed.err_last.borrow_mut();
                        let mut slot = cache.get(u).copied();
                        let r = read_or_cached(e, &mut slot, |e| e.store.fetch_state(u).ok().and_then(|s| s.last_success));
                        cache.insert(u.clone(), r);
                        r
                    }))).collect();
                let subs_now = self.feed_subs();
                for (i, (url, err)) in r.errors.iter().take(3).enumerate() {
                    let name = subs_now.iter().find(|s| &s.url == url).map(|s| s.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| host_of(url));
                    let last = last_worked(now_s(), shown.get(i).and_then(|x| x.1));
                    let u = url.clone();
                    // Feed settings live behind ⋮ / long-press (user decision), not a button on the card.
                    let u2 = u.clone();
                    use tang_core::a11y as ax;
                    let ax_card = self.a11y.mark(format!("feed-err/{url}"), ax::Role::Button, ax::feed_error(&name, err), ax::flag::LONG_CLICKABLE);
                    let ax_more = self.a11y.mark(format!("feed-err-more/{url}"), ax::Role::Button, ax::feed_error_more(&name), ax::flag::CLICKABLE);
                    out.push((feed_key(&format!("feed-err-{url}")), (if paper { div().relative().rounded(px(20.0)).child(paper_bump(pc.clone(), 24.0)) } else { tang_ui::card(t) }).id(("feed-err", i)).relative().p_4().flex().flex_col().gap_2()
                        .children(ax_card)
                        .child(div().flex().items_center()
                            .child(div().flex_1().min_w_0().child(rt(Type::H4, c(t.danger()), format!("{name} ain't answerin'. Dang!"))))
                            // 28 dp circle, 48 dp hit (−10 dp margins keep the card's layout).
                            .child(div().id(("feed-err-more", i)).size(px(48.0)).m(px(-10.0)).flex_none().flex().items_center().justify_center().relative().children(ax_more)
                                .child(div().id(("feed-err-dot", i)).size(px(24.0)).rounded(px(12.0)).flex().items_center().justify_center()
                                .active(|d| d.bg(c(popup::muted(t)))).child(rec_glyph(RecGlyph::More, c(t.text()), 18.0)))
                                .on_click(cx.listener(move |v, _, _w, cx| { v.feed.source_from_menu = false; v.feed.screen = Screen::FeedMenu(u.clone()); cx.notify(); }))))
                        .child(dm(Type::P, c(t.text_dim()), format!("{err} · {last} · tryin' again, slower each time")))
                        .child(self.feed_err_long_press(u2, cx))
                        .into_any_element()));
                }
            }
        }
        if self.feed.ranked.is_empty() && self.feed.digest.is_none() && !self.feed.refreshing {
            out.push((feed_key("feed-nothing"), card("feed-nothing").child(dm(Type::P, c(t.text_dim()), if self.feed.tag.is_some() { "Nothing under this tag yet." } else { "Nothing yet. Pull to refresh." })).into_any_element()));
        }
        out
    }

    /// Mark read on scroll past (card heights are known, so positions are too).
    fn feed_scrolled_past(&mut self, ty: &[f32], cx: &mut Context<Self>) {
        if !self.feed.prefs.mark_read_on_scroll || self.feed.digest.is_some() {
            return;
        }
        let off = -f32::from(self.feed.scroll.offset().y);
        let past = ty[1..].partition_point(|y| 8.0 + y <= off);
        for i in self.feed.seen_past..past {
            if self.feed.ranked[i].entry.read { continue }
            self.feed.ranked[i].entry.read = true;
            self.feed_mark(i, |s, f, k| { let _ = s.scrolled_past(f, k, true); }, cx);
        }
        self.feed.seen_past = self.feed.seen_past.max(past);
    }

    fn feed_source(r: &Ranked, subs: &[Subscription]) -> String {
        subs.iter().find(|s| s.url == r.entry.item.feed_url).map(|s| s.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| host_of(&r.entry.item.feed_url))
    }

    /// Card node (title + source; tap opens, long-press menu), laid first so
    /// the ⋮ node painted inside the card stays on top of it.
    fn feed_card_mark(&self, key: String, r: &Ranked, subs: &[Subscription]) -> Option<AnyElement> {
        use tang_core::a11y as ax;
        self.a11y.mark(key, ax::Role::Button, ax::feed_card_by(&r.entry.item.title, &Self::feed_source(r, subs), r.entry.item.author.as_deref()), ax::flag::CLICKABLE | ax::flag::LONG_CLICKABLE)
    }

    fn feed_meta(&self, t: &Theme, r: &Ranked, subs: &[Subscription]) -> gpui::Div {
        let name = Self::feed_source(r, subs);
        div().flex().items_center().gap(px(6.0)).min_w_0()
            // D4 (P8 dot): the unread dot shrinks away when read (and pops back).
            .child({
                let fk = feed_key(&r.entry.item.key);
                let u = self.tog(170, fk, !r.entry.read);
                div().size(px(8.0)).flex_none().flex().items_center().justify_center()
                    .child(div().size(px(8.0 * u.max(0.0))).rounded(px(4.0)).bg(tang_ui::enter::fade(c(t.accent()), u.clamp(0.0, 1.0))))
            })
            // D4 (P5): the age label rolls when it ticks over.
            .child(div().ty(Type::Details).text_color(c(t.text_dim())).line_height(gpui::relative(TEXT_LINE)).overflow_hidden().whitespace_nowrap().text_ellipsis()
                .child(self.rolled(171, feed_key(&r.entry.item.key), format!("{name} · {}", age_label(now_s(), r.entry.when())))))
    }

    fn feed_more_btn(&self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        use tang_core::a11y as ax;
        let title = self.feed.ranked.get(i).map(|r| r.entry.item.title.clone()).unwrap_or_default();
        // 48 dp hit (and node) around the 28 dp ring; negative margins keep the card's layout.
        let slop = (popup::ROW_HIT - 28.0) / 2.0;
        div().id(("feed-more", i)).relative().size(px(popup::ROW_HIT)).m(px(-slop)).flex_none().flex().items_center().justify_center().group("feed-more")
            .child(div().id("ring").size(px(24.0)).flex().items_center().justify_center().rounded(px(12.0)).group_active("feed-more", |d| d.bg(c(popup::muted(t))))
                .child(rec_glyph(RecGlyph::More, c(t.text()), 18.0)))
            .children(self.a11y.mark(format!("feed-more/{i}"), ax::Role::Button, ax::feed_more(&title), ax::flag::CLICKABLE))
            // The ⋮ owns its tap: the card's own click (open + mark read) must not also fire.
            .on_mouse_down(MouseButton::Left, |_, _w, cx| cx.stop_propagation())
            .on_click(cx.listener(move |v, _, _w, cx| { cx.stop_propagation(); v.feed.menu = Some(i); v.buzz(actions::Haptic::LongPress); cx.notify(); }))
            .into_any_element()
    }

    fn feed_long_press(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        canvas(|_, _, _| {}, move |bounds, _, window, _| {
            let visible = bounds.intersect(&window.content_mask().bounds);
            let entity = entity.clone();
            window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) { return }
                if let Some(entity) = entity.upgrade() {
                    let took = entity.update(cx, |v, cx| {
                        if v.feed.hosted && v.feed.screen == Screen::List && v.feed.menu.is_none() {
                            v.feed.menu = Some(i);
                            v.buzz(actions::Haptic::LongPress);
                            cx.notify();
                            return true;
                        }
                        false
                    });
                    if took { window.prevent_default(); cx.stop_propagation(); }
                }
            });
        }).absolute().inset_0()
    }

    /// Long-press on a per-feed error card → that feed's settings.
    fn feed_err_long_press(&self, url: String, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        canvas(|_, _, _| {}, move |bounds, _, window, _| {
            let visible = bounds.intersect(&window.content_mask().bounds);
            let (entity, url) = (entity.clone(), url.clone());
            window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) { return }
                if let Some(entity) = entity.upgrade() {
                    let took = entity.update(cx, |v, cx| {
                        if v.feed.hosted && v.feed.screen == Screen::List && v.feed.menu.is_none() {
                            v.feed.source_from_menu = false;
                            v.feed.screen = Screen::FeedMenu(url.clone());
                            v.buzz(actions::Haptic::LongPress);
                            cx.notify();
                            return true;
                        }
                        false
                    });
                    if took { window.prevent_default(); cx.stop_propagation(); }
                }
            });
        }).absolute().inset_0()
    }

    /// "Big pics" card: a photo card (fixed image band; the placeholder shows
    /// until the thumbnail fades in) or, with no thumbnail, a text-only card.
    fn feed_big(&mut self, t: &Theme, i: usize, subs: &[Subscription], cx: &mut Context<Self>) -> AnyElement {
        let r = self.feed.ranked[i].clone();
        let kind = self.feed_kind(i);
        let photo = kind == CardKind::Photo;
        let image = r.entry.item.thumbnail.clone().filter(|_| photo && self.feed_near_view(i)).and_then(|u| self.feed_thumb(&u, cx));
        let title_col = if r.entry.read { t.text_dim() } else { t.text() };
        let ax_card = self.feed_card_mark(format!("feed-card/{i}"), &r, subs);
        // D3 (P6): the photo fades in over its placeholder band; the band's
        // height never changes, so nothing below moves.
        let lv = self.tog(160, feed_key(&r.entry.item.key), image.is_some()).clamp(0.0, 1.0);
        let paper = self.feed_paper();
        let mut card = div().id(("feed-hero", i)).relative().children(ax_card).h(px(card_h_at(kind, tang_ui::font_scale()))).flex_none().rounded(px(20.0))
            .when(paper, |d| d.child(self.feed_bump(24.0)).p(px(8.0)))
            .when(!paper, |d| d.bg(c(t.surface())).border_2().border_color(c(t.text())).shadow(hard_shadow(t.accent(), 4.0, 4.0)).overflow_hidden())
            .flex().flex_col();
        if photo {
            // Until (or unless) the photo arrives the band shows the source's
            // letter, so a failed fetch reads as a cover, not a broken hole.
            let src = Self::feed_source(&r, subs);
            let ir = if paper { 16.0 } else { 0.0 };
            card = card.child(div().relative().h(px(HERO_IMG_H - if paper { 8.0 } else { 0.0 })).flex_none().overflow_hidden().rounded_t(px(20.0)).when(paper, |d| d.rounded(px(ir))).bg(c(popup::muted(t)))
                    .flex().items_center().justify_center()
                    .when(lv < 1.0, |d| d.child(div().opacity(1.0 - lv).child(tang_ui::letter_face(t, 56.0, &src))))
                    .children(image.map(|im| img(im).absolute().top_0().left_0().w_full().h(px(HERO_IMG_H)).rounded_t(px(20.0)).object_fit(gpui::ObjectFit::Cover).opacity(lv))))
                .when(!paper, |d| d.child(div().h(px(2.0)).flex_none().bg(c(t.text()))));
        }
        card = card
            .child(div().p(px(12.0)).flex().flex_col().gap(px(8.0))
                .child(div().flex().items_center().child(div().flex_1().min_w_0().child(self.feed_meta(t, &r, subs))).child(self.feed_more_btn(t, i, cx)))
                .child(rt(Type::H3, c(title_col), r.entry.item.title.clone()).line_height(gpui::relative(TEXT_LINE)).line_clamp(HERO_LINES).text_ellipsis()))
            .child(self.feed_long_press(i, cx))
            .on_click(cx.listener(move |v, _, _w, cx| { v.feed_open_item(i, cx); cx.notify(); }));
        card.into_any_element()
    }

    fn feed_compact(&mut self, t: &Theme, i: usize, subs: &[Subscription], cx: &mut Context<Self>) -> AnyElement {
        let r = self.feed.ranked[i].clone();
        let image = r.entry.item.thumbnail.clone().filter(|_| self.feed_near_view(i)).and_then(|u| self.feed_thumb(&u, cx));
        let lv_in = self.tog(161, feed_key(&r.entry.item.key), image.is_some()).clamp(0.0, 1.0);
        let title_col = if r.entry.read { t.text_dim() } else { t.text() };
        let ax_card = self.feed_card_mark(format!("feed-card/{i}"), &r, subs);
        let kind = self.feed_kind(i);
        let lines = if kind == CardKind::Line { COMPACT_TEXT_LINES } else { COMPACT_LINES };
        let paper = self.feed_paper();
        div().id(("feed-item", i)).relative().children(ax_card).h(px(card_h_at(kind, tang_ui::font_scale()))).flex_none().rounded(px(18.0))
            .when(paper, |d| d.child(self.feed_bump(24.0)))
            .when(!paper, |d| d.bg(c(t.surface())).border_2().border_color(c(t.text())).shadow(hard_shadow(t.accent(), 3.0, 3.0))).flex().gap(px(10.0)).pl(px(12.0)).pr(px(12.0)).pt(px(12.0))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(6.0))
                .child(div().flex().items_center().child(div().flex_1().min_w_0().child(self.feed_meta(t, &r, subs))).when(lv_in < 1.0, |d| d.child(div().opacity(1.0 - lv_in).child(self.feed_more_btn(t, i, cx)))))
                .child(rt(Type::H4, c(title_col), r.entry.item.title.clone()).line_height(gpui::relative(TEXT_LINE)).line_clamp(lines).text_ellipsis()))
            // D3 (P6): a thumbnail arriving fades in; the ⋯ button crossfades to its new spot (D4 P8).
            .children(image.map(|im| div().flex().flex_col().items_end().gap(px(2.0)).opacity(lv_in)
                .child(self.feed_more_btn(t, i, cx))
                .child(div().w(px(THUMB_W)).h(px(THUMB_H)).flex_none().rounded(px(10.0)).overflow_hidden().child(img(im).w(px(THUMB_W)).h(px(THUMB_H)).rounded(px(10.0)).object_fit(gpui::ObjectFit::Cover)))))
            .child(self.feed_long_press(i, cx))
            .on_click(cx.listener(move |v, _, _w, cx| { v.feed_open_item(i, cx); cx.notify(); }))
            .into_any_element()
    }

    fn feed_digest_card(&mut self, t: &Theme, slot: i64, groups: &[rank::DigestGroup], cx: &mut Context<Self>) -> AnyElement {
        let mut card = tang_ui::inset_card(t).id("feed-digest").p_4().flex().flex_col().gap_3()
            .child(rt(Type::H3, c(t.text()), "Digest"))
            .child(dm(Type::Details, c(t.text_dim()), format!("Top 5 per tag · rang since {}", age_label(now_s(), slot - 12 * 3600))));
        if groups.is_empty() {
            card = card.child(dm(Type::P, c(t.text_dim()), "Nothing new in the last day."));
        }
        for (gi, g) in groups.iter().enumerate() {
            card = card.child(dm(Type::Details, c(t.accent()), popup::small_caps(&g.tag)));
            for (ii, e) in g.items.iter().enumerate() {
                let link = e.item.link.clone();
                let col = if e.read { t.text_dim() } else { t.text() };
                card = card.child(div().id(("feed-dg", gi * 10 + ii)).active(|d| d.bg(c(popup::muted(t)))).child(rt(Type::H4, c(col), e.item.title.clone()).line_height(gpui::relative(TEXT_LINE)).line_clamp(2).text_ellipsis())
                    .on_click(cx.listener(move |_v, _, _w, _cx| { if let Some(l) = &link { br::open_url(l, true); } })));
            }
        }
        card.into_any_element()
    }

    // ---------- long-press popup ----------

    /// Header ⋮: Refresh and Feed settings, under the button (literal rows).
    fn feed_header_menu(&mut self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use tang_core::a11y as ax;
        let row = |id: &'static str, label: &str| div().id(id).relative().children(self.a11y.mark(id, ax::Role::Button, label.to_string(), ax::flag::CLICKABLE)).h(px(48.0)).px_4().flex().items_center().active(|d| d.bg(c(popup::muted(t))))
            .child(rt(Type::H4, c(t.text()), label.to_string()));
        let card = (if self.glass_menus() { self.menu_card(t) } else { popup::card(t) }).id("feed-header-menu").absolute().right(px(SIDE)).w(px(192.0)).top(px(48.0)).occlude().flex().flex_col().py_2()
            .children(self.a11y.mark("feed-header-menu", ax::Role::Pane, "Feed options", 0))
            .child(row("fh-refresh", tang_core::a11y::FEED_REFRESH).on_click(cx.listener(|v, _, _w, cx| { v.feed.menu = None; v.feed_refresh(false, cx); cx.notify(); })))
            .child(row("fh-settings", "Feed settings").on_click(cx.listener(|v, _, _w, cx| { v.feed.menu = None; v.feed.screen = Screen::Settings; cx.notify(); })));
        // A tap anywhere outside closes it (clear scrim: the page stays visible).
        vec![
            div().id("feed-header-menu-scrim").absolute().inset_0().occlude()
                .children(self.a11y.mark("feed-header-menu-scrim", ax::Role::Button, ax::CLOSE_MENU, ax::flag::CLICKABLE | ax::flag::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| { v.feed.menu = None; cx.notify(); })).into_any_element(),
        ].into_iter().chain(self.float_marker()).chain([card.into_any_element()]).collect()
    }

    fn feed_item_menu(&mut self, t: &Theme, i: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if i == HEADER_MENU {
            return self.feed_header_menu(t, cx);
        }
        let Some(r) = self.feed.ranked.get(i).cloned() else { self.feed.menu = None; return vec![] };
        use tang_core::a11y as ax;
        let row = |id: &'static str, label: &str, accent: bool| div().id(id).relative().children(self.a11y.mark(id, ax::Role::Button, label.to_string(), ax::flag::CLICKABLE)).min_h(px(48.0)).py(px(10.0)).px_4().flex().items_center().active(|d| d.bg(c(popup::muted(t))))
            // Long labels (Mute "a long feed name" …) wrap inside the card.
            .child(div().flex_1().min_w_0().child(rt(Type::H4, c(if accent { t.accent() } else { t.text() }), label.to_string())));
        let link = r.entry.item.link.clone().unwrap_or_default();
        let (l2, l3, title, feed_url) = (link.clone(), link.clone(), r.entry.item.title.clone(), r.entry.item.feed_url.clone());
        // Plain, literal labels: this menu says exactly what each row does (user, 2026-11-30).
        let read_label = if r.entry.read { "Mark as unread" } else { "Mark as read" };
        let source = self.feed_subs().iter().find(|s| s.url == feed_url).map(|s| s.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| host_of(&feed_url));
        let card = (if self.glass_menus() { self.menu_card(t) } else { popup::card(t) }).id("feed-menu").absolute().left(px(SIDE)).right(px(SIDE)).top(px(header_h(tang_ui::font_scale()) + 40.0)).occlude().flex().flex_col().py_2()
            .children(self.a11y.mark("feed-menu", ax::Role::Pane, ax::feed_menu_pane(&r.entry.item.title), 0))
            .child(div().px_4().pb_1().child(dm(Type::Details, c(t.text_dim()), popup::small_caps(&format!("article · {}", host_of(&link))))))
            .child(row("fm-read", read_label, false).on_click(cx.listener(move |v, _, _w, cx| {
                let now_read = !v.feed.ranked.get(i).map_or(false, |r| r.entry.read);
                if let Some(x) = v.feed.ranked.get_mut(i) { x.entry.read = now_read }
                let opened = v.feed.ranked.get(i).is_some_and(|r| r.entry.opened);
                v.feed_mark(i, move |s, f, k| { let _ = s.set_read(f, k, now_read); if !now_read && opened { let _ = s.unopened(f, k); } }, cx);
                if !now_read && opened {
                    // Unread again: out of History, back in the feed.
                    if let Some(x) = v.feed.ranked.get(i) { let (f, k) = (x.entry.item.feed_url.clone(), x.entry.item.key.clone()); v.feed.history_items.retain(|h| !(h.item.feed_url == f && h.item.key == k)); }
                    if let Some(x) = v.feed.ranked.get_mut(i) { x.entry.opened = false }
                    if let Some(x) = v.feed.ranked.get(i) { let (f, k) = (x.entry.item.feed_url.clone(), x.entry.item.key.clone()); for e in v.feed.entries.iter_mut().filter(|e| e.item.feed_url == f && e.item.key == k) { e.opened = false; e.read = false; } }
                    v.feed.history_dirty = true;
                    v.feed.menu = None;
                    v.feed_rerank();
                    cx.notify();
                    return;
                }
                v.feed.menu = None; cx.notify();
            })))
            .child(row("fm-browser", "Open in browser", false).on_click(cx.listener(move |v, _, _w, cx| { br::open_url(&l2, true); v.feed.menu = None; cx.notify(); })))
            .child(row("fm-share", "Share link", false).on_click(cx.listener(move |v, _, _w, cx| {
                br::share_text(&title, &l3);
                v.feed_mark(i, |s, f, k| { let _ = s.flag(f, k, Flag::Shared); }, cx);
                v.feed.menu = None; cx.notify();
            })))
            .child(row("fm-why", "Why this is in your feed", false).on_click(cx.listener(move |v, _, _w, cx| { v.feed.menu = None; v.feed.screen = Screen::Why(i); cx.notify(); })))
            // motion: static smart topics can't toggle while the item menu is open; the row enters with the menu sheet
            .when(self.feed_smart_on(), |d| d.child(row("fm-similar", "Show similar articles", false).on_click(cx.listener(move |v, _, _w, cx| { v.feed_open_similar(i, cx); cx.notify(); }))))
            .child(row("fm-tags", "Edit tags", false).on_click(cx.listener(move |v, _, _w, cx| { v.feed.menu = None; v.feed_tag_suggestions(i); v.feed.screen = Screen::Tags(i); cx.notify(); })))
            .child(row("fm-less", "Hide this and show fewer like it", false).on_click(cx.listener(move |v, _, _w, cx| { v.feed_less_like(i, cx); cx.notify(); })))
            // The source's own page (rename, tags, open in, mute, unfollow …).
            .child(row("fm-source", &format!("Manage source · {source}"), false).on_click(cx.listener(move |v, _, _w, cx| {
                v.feed.menu = None; v.feed.source_from_menu = true; v.feed.screen = Screen::FeedMenu(feed_url.clone()); cx.notify();
            })));
        vec![
            div().id("feed-menu-scrim").absolute().inset_0().occlude().when(!self.glass_menus(), |d| d.bg(ca(t.bg(), 0x8c)))
                .children(self.a11y.mark("feed-menu-scrim", ax::Role::Button, ax::CLOSE_MENU, ax::flag::CLICKABLE | ax::flag::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| { v.feed.menu = None; cx.notify(); })).into_any_element(),
        ].into_iter().chain(self.float_marker()).chain([card.into_any_element()]).collect()
    }

    // ---------- reader ----------

    fn feed_reader_view(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some((e, art)) = self.feed.article.as_ref().map(|a| (a.0.clone(), a.1.clone())) else { return div().into_any_element() };
        let subs = self.feed_subs();
        let name = subs.iter().find(|s| s.url == e.item.feed_url).map(|s| s.title.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| host_of(&e.item.feed_url));
        let link = e.item.link.clone().unwrap_or_default();
        let wpm = self.feed.prefs.speed.wpm();
        let (alpha, swapping) = self.feed_read_swap();
        let face = self.feed_read_face(cx);
        // Text selection: its bar goes where last frame laid the text out; then this frame's texts.
        let now_sel = Instant::now();
        if self.feed.sel.as_ref().is_some_and(|s| s.faded(now_sel)) { self.feed.sel = None }
        let sel = self.feed.sel.clone();
        let sel_al = sel.as_ref().map_or(0.0, |s| s.alpha(now_sel));
        let texts = self.feed.sel_texts.clone();
        let bar_at = sel.as_ref().filter(|s| s.gone.is_none() && s.drag.is_none()).and_then(|s| {
            let (a, b) = s.ordered();
            let (pa, _) = texts.pos_start(a)?;
            let (pb, lh) = texts.pos(b).unwrap_or((pa, px(24.0)));
            // Above the selection, or under its end handle when that's off the top.
            Some(if f32::from(pa.y) > 160.0 { gpui::point(pa.x, pa.y - px(64.0)) } else { gpui::point(pb.x, pb.y + lh + px(rsel::HANDLE + 8.0)) })
        });
        texts.clear();
        let sel_fill: gpui::Hsla = tang_ui::enter::fade(ca(t.accent(), 0x66), sel_al).into();
        let sel_anim = sel.as_ref().is_some_and(|s| s.gone.is_some() || sel_al < 1.0);
        let (k, fading) = self.feed_read_colors(t);
        let fading = fading || swapping;
        let rd = self.feed.prefs.reading;
        // v2: the page is home's paper, its keys raised out of it. Another reading
        // theme (sepia, night, …) lays its own flat page over that, fading in.
        let v2 = self.feed_paper();
        let page_a = if v2 { self.tog(263, 0, rd.theme != ReadTheme::Wallpaper).clamp(0.0, 1.0) } else { 1.0 };
        let paper = page_a < 0.999;
        let bump = { let pc = self.paper_cards.clone(); move |r: f32| paper.then(|| paper_bump(pc.clone(), r)) };
        let flat = 1.0 - page_a;
        let ring = tang_ui::enter::fade(c(k.text), page_a);
        let lh = rd.line_height();
        let gap = rd.size_dp() * lh * 0.75 * tang_ui::font_scale();
        let side = match rd.width { Width::Narrow => 32.0, Width::Normal => SIDE + 4.0, Width::Wide => SIDE };
        use tang_core::a11y as ax;
        let chrome = div().pl(px(if v2 { SIDE } else { 4.0 })).pr(px(SIDE)).h(px(if v2 { 64.0 } else { 48.0 })).flex().items_center().when(!v2, |d| d.gap_1()).flex_none()
            .child(div().id("feed-reader-back").size(px(48.0)).flex().items_center().justify_center().relative().active(|d| d.opacity(0.7)).children(bump(24.0)).child(rec_glyph(RecGlyph::Back, c(k.text), 24.0))
                .children(self.a11y.mark("feed-reader-back", ax::Role::Button, ax::FEED_READER_BACK, ax::flag::CLICKABLE))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_close_article(); v.feed.screen = Screen::List; cx.notify(); })))
            // Spacer. The feed name used to sit here, but Aa + Read this thang + Open in
            // Vanadium leave it ~0 dp, so it ellipsized to a lone stray "." glyph; the name
            // already leads the meta line under the title.
            .child(div().flex_1().min_w_0())
            // Reading font / theme / size sheet; 48 dp target.
            .child(div().id("feed-reader-aa").size(px(48.0)).flex().items_center().justify_center().relative().active(|d| d.opacity(0.7)).children(bump(24.0))
                .children(self.a11y.mark("feed-reader-aa", ax::Role::Button, ax::FEED_READER_AA, ax::flag::CLICKABLE))
                .child(rt(Type::H4, c(k.text), "Aa"))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Reading; cx.notify(); })))
            .child(self.feed_speak_button(c(k.text), c(k.dim), page_a, bump(24.0).map(|b| b.into_any_element()), cx))
            // ↗ in a 40 dp round outline, 48 dp touch target; label stays literal.
            .child({
                let l = link.clone();
                div().id("feed-reader-vanadium").size(px(48.0)).flex().items_center().justify_center().relative()
                    .children(self.a11y.mark("feed-reader-open", ax::Role::Button, ax::FEED_READER_OPEN, ax::flag::CLICKABLE))
                    .children(bump(24.0))
                    .child(div().size(px(40.0)).rounded(px(20.0)).border_2().border_color(ring).flex().items_center().justify_center()
                        .child(tang_ui::glyph::glyph_at(tang_ui::glyph::Glyph::Open, c(k.text), 20.0)))
                    .active(move |d| d.opacity(0.7))
                    .on_click(cx.listener(move |_v, _, _w, _cx| { br::open_url(&l, true); }))
            })
            // ⋮ The card's menu, for the article being read (same rows, same actions).
            .child({
                let e3 = e.clone();
                div().id("feed-reader-more").size(px(48.0)).flex().items_center().justify_center().relative()
                    .children(self.a11y.mark("feed-reader-more", ax::Role::Button, "More options for this article", ax::flag::CLICKABLE))
                    // Same key (or 40 dp outline ring) as ↗ next to it.
                    .children(bump(24.0))
                    .child(div().size(px(40.0)).rounded(px(20.0)).border_2().border_color(ring).flex().items_center().justify_center()
                        .child(tang_ui::rec_glyph(RecGlyph::More, c(k.text), 20.0)))
                    .active(move |d| d.opacity(0.7))
                    .on_click(cx.listener(move |v, _, _w, cx| { v.feed.menu = Some(v.feed_ranked_slot(e3.clone())); cx.notify(); }))
            });
        let mut body = div().id("feed-reader").opacity(alpha).flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.feed.sheet_scroll)
            // A drag of the reader while it reads aloud stops the auto-follow (crosshair resumes).
            .on_scroll_wheel(cx.listener(|v, _: &ScrollWheelEvent, _w, cx| { v.feed_speak_user_scrolled(); cx.notify(); })).mb(px(bottom)).px(px(side)).when(v2, |d| d.pt(px(12.0))).pb(px(24.0 + self.feed_speak_pad())).flex().flex_col().gap(px(gap));
        let mut following = false;
        match &art {
            None => body = body.child(read_text(face, rd.size_dp(), lh, false, c(k.dim), "Loading…").relative().children(self.a11y.mark("feed-reader-loading", ax::Role::View, "Loading…", 0))),
            Some(Err(err)) => {
                let msg = format!("Couldn't load the article: {err}");
                let (e2, l2) = (e.clone(), link.clone());
                body = body.child(div().p_4().rounded(px(12.0)).bg(tang_ui::enter::fade(c(k.code), page_a)).children(bump(24.0)).relative().children(self.a11y.mark("feed-reader-error", ax::Role::View, msg.clone(), 0)).child(read_text(face, rd.size_dp(), lh, false, c(k.text), msg)))
                    // ⟳ Retry and ↗ Open in browser.
                    .child(div().flex().gap_2().ml(px(-12.0))
                        .child(self.icon_btn_disc("feed-reader-retry", "", "Retry", tang_ui::glyph::Glyph::Retry, self.themes.active().accent(), self.themes.active().bg(), 48.0).on_click(cx.listener(move |v, _, _w, cx| { v.feed_open_entry(e2.clone(), cx); cx.notify(); })))
                        .child(self.icon_btn("feed-reader-browser", "", "Open in browser", tang_ui::glyph::Glyph::Open, k.text, 48.0).on_click(cx.listener(move |_v, _, _w, _cx| { br::open_url(&l2, true); }))))
            }
            Some(Ok(a)) => {
                let hero = a.hero.clone().or(e.item.thumbnail.clone());
                // Read aloud follows the sentence: block 0 sits after [hero], title, meta.
                following = self.feed_speak_follow(hero.is_some() as usize + 2);
                if let Some(h) = hero {
                    let im = self.feed_reader_image(k, "feed-hero-img", h.clone(), None, None, cx);
                    body = body.child(framed(im.into_any_element(), v2, self.feed_image_cap(&h, None), bump(24.0)));
                }
                // motion: static (reader meta, fixed while the reader is open)
                let hl_fill = |al: f32| -> gpui::Hsla { tang_ui::enter::fade(ca(t.accent(), 0x40), al).into() };
                let title_sp = self.feed_speak_ranges_of(tang_feed::speak::Source::Title);
                body = body.child(read_heading_hl(face, rd.size_dp() * 1.4, Type::H2, c(k.text), e.item.title.clone(), &title_sp, hl_fill, (&texts, 0, sel.as_ref().and_then(|x| x.range_in(0, e.item.title.len())), sel_fill)).relative()
                        .children(self.a11y.mark("feed-reader-title", ax::Role::View, e.item.title.clone(), ax::flag::HEADING))
                        // Double-tap the title: read aloud from the top.
                        .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                            if v.feed_speak_dbl_down(usize::MAX) { v.feed_speak_jump_to(tang_feed::speak::Source::Title, 0, cx) }
                        })))
                    .child({
                        // Feed author first (aggregators never store their submitter), else the page's byline.
                        let meta = ax::feed_reader_meta(&name, e.item.author.as_deref().or(a.byline.as_deref()), &age_label(now_s(), e.when()), a.minutes(wpm));
                        read_text(face, rd.size_dp() * 0.8, 1.4, false, c(k.dim), meta.clone()).relative().children(self.a11y.mark("feed-reader-meta", ax::Role::View, meta, 0))
                    });
                let mut links = 0usize;
                for (bi, b) in a.blocks.iter().enumerate() {
                    body = match b {
                        Block::Heading(l, s) => { let l = *l; let sp = self.feed_speak_ranges(bi); body.child(read_heading_hl(face, rd.size_dp() * if l <= 2 { 1.25 } else { 1.1 }, if l <= 2 { Type::H2 } else { Type::H4 }, c(k.text), s.clone(), &sp, hl_fill, (&texts, bi + 1, sel.as_ref().and_then(|x| x.range_in(bi + 1, s.len())), sel_fill)).relative()
                            .children(self.a11y.mark(format!("feed-reader-h/{bi}"), ax::Role::View, s.clone(), ax::flag::HEADING))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, _w, cx| {
                                if v.feed_speak_dbl_down(bi) { v.feed_speak_jump(bi, 0, cx) }
                            }))) }
                        Block::Para(v) | Block::Bullet(v) | Block::Quote(v) => {
                            // Links are tappable in place (accent + underline); they open in Vanadium.
                            let mut txt = String::from(if matches!(b, Block::Bullet(_)) { "• " } else { "" });
                            let (mut ranges, mut hrefs) = (vec![], vec![]);
                            for i in v {
                                match i {
                                    Inline::Text(s) => txt.push_str(s),
                                    Inline::Link { text, href } => {
                                        let a = txt.len();
                                        txt.push_str(text);
                                        ranges.push(a..txt.len());
                                        hrefs.push(href.clone());
                                    }
                                }
                            }
                            let style = gpui::HighlightStyle {
                                color: Some(c(k.link).into()),
                                underline: Some(gpui::UnderlineStyle { thickness: px(1.0), color: Some(c(k.link).into()), wavy: false }),
                                ..Default::default()
                            };
                            let link_words: Vec<&str> = ranges.iter().filter_map(|r| txt.get(r.clone())).collect();
                            let ax_txt = self.a11y.mark(format!("feed-reader-p/{bi}"), ax::Role::View, ax::reader_para(&txt, &link_words), 0);
                            // Read-aloud highlight hook: the sentence being read crossfades with the last one.
                            let lead = if matches!(b, Block::Bullet(_)) { "• ".len() } else { 0 };
                            // Spoken text over a link keeps the underline and inverts (link-coloured
                            // fill, page-coloured letters) so the highlight shows on red links too.
                            let spoken: Vec<_> = self.feed_speak_ranges(bi).into_iter()
                                .map(|(r, al)| ((r.start + lead).min(txt.len())..(r.end + lead).min(txt.len()), al))
                                .filter(|(r, al)| !r.is_empty() && txt.is_char_boundary(r.start) && txt.is_char_boundary(r.end) && *al > 0.0)
                                .collect();
                            let hl: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = para_segments(&ranges, &spoken).into_iter().map(|(r, link, al)| {
                                let st = match (link, al) {
                                    (true, None) => style,
                                    (true, Some(al)) => gpui::HighlightStyle {
                                        color: Some(mix(c(k.link), c(k.bg), al).into()),
                                        background_color: Some(tang_ui::enter::fade(c(k.link), al).into()),
                                        ..style
                                    },
                                    (false, Some(al)) => gpui::HighlightStyle { background_color: Some(tang_ui::enter::fade(ca(t.accent(), 0x40), al).into()), ..Default::default() },
                                    (false, None) => gpui::HighlightStyle::default(),
                                };
                                (r, st)
                            }).collect();
                            let tlen = txt.len();
                            let hl = rsel::overlay(hl, sel.as_ref().and_then(|x| x.range_in(bi + 1, tlen)), sel_fill);
                            let txt_sel = txt.clone();
                            let styled = gpui::StyledText::new(txt).with_highlights(hl);
                            texts.push(bi + 1, styled.layout().clone(), txt_sel);
                            links += 1;
                            // Double-tap a sentence: read aloud from there (links come first, so a tap on a link opens it).
                            let n_links = ranges.len();
                            let mut click = ranges;
                            let mut sent_at = vec![];
                            if let Some(pt) = tang_feed::speak::plain_text(b) {
                                for (s0, e0) in tang_feed::speak::split_sentences(&pt) {
                                    let r = (s0 + lead).min(tlen)..(e0 + lead).min(tlen);
                                    if !r.is_empty() { click.push(r); sent_at.push(s0); }
                                }
                            }
                            let me = cx.entity().downgrade();
                            let text = gpui::InteractiveText::new(("feed-para", links), styled)
                                .on_click(click, move |ix, _w, cx| {
                                    if let Some(h) = hrefs.get(ix) { br::open_url(h, true); return }
                                    let Some(&at) = sent_at.get(ix - n_links) else { return };
                                    // Double-tap a sentence: read aloud from there (a single tap leaves reading alone).
                                    // Two quick presses on this paragraph (seen by its mouse-down) arm a jump;
                                    // the text's click, which lands with the second tap, names the sentence.
                                    let _ = me.update(cx, |v, cx| {
                                        if v.feed.speak_dbl == Some(bi) {
                                            v.feed.speak_dbl = None;
                                            v.feed_speak_jump(bi, at, cx);
                                        }
                                    });
                                });
                            let quote = matches!(b, Block::Quote(_));
                            body.child(read_style(div().relative(), face, rd.size_dp(), lh, false).text_color(c(k.text)).child(text).children(ax_txt)
                                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, _w, _cx| {
                                    let now = Instant::now();
                                    let dbl = v.feed.speak_down.is_some_and(|(b0, t0)| b0 == bi && now.duration_since(t0).as_millis() < 400);
                                    v.feed.speak_dbl = dbl.then_some(bi);
                                    v.feed.speak_down = if dbl { None } else { Some((bi, now)) };
                                }))
                                .pl(px(if quote { 12.0 } else { 0.0 })).border_l(px(if quote { 2.0 } else { 0.0 })).border_color(c(k.link)))
                        }
                        Block::Table { head, rows } => {
                            // Columns share one width so cells line up; wide tables scroll sideways.
                            let cols = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)).max(1);
                            let fit = cols <= 3;
                            let size = rd.size_dp() * 0.8;
                            let cell = |txt: &str, bold: bool, col: gpui::Rgba| {
                                let d = div().px(px(10.0)).py(px(8.0)).child(read_text(face, size, 1.35, bold, col, txt.to_string()));
                                if fit { d.flex_1().min_w_0() } else { d.w(px(144.0)).flex_none() }
                            };
                            let row = |cells: &[String], bold: bool, col: gpui::Rgba| {
                                let mut r = div().flex().flex_row().border_b(px(1.0)).border_color(ca(k.text, 0x26));
                                if fit { r = r.w_full() }
                                for k2 in 0..cols { r = r.child(cell(cells.get(k2).map(String::as_str).unwrap_or(""), bold, col)) }
                                r
                            };
                            // A wide grid needs its real width, or it is squeezed to the screen and
                            // there is nothing to scroll to.
                            let mut grid = div().flex().flex_col();
                            grid = if fit { grid.w_full() } else { grid.w(px(150.0 * cols as f32)).flex_none() };
                            if !head.is_empty() { grid = grid.child(row(head, true, c(k.text)).bg(tang_ui::enter::fade(c(k.code), page_a))) }
                            for r in rows { grid = grid.child(row(r, false, c(k.text))) }
                            let spoken = head.iter().chain(rows.iter().flatten()).cloned().collect::<Vec<_>>().join(", ");
                            let ax_t = self.a11y.mark(format!("feed-reader-table/{bi}"), ax::Role::View, format!("Table: {spoken}"), 0);
                            // Raised out of the paper, like code.
                            body.child(div().relative().w_full().children(bump(16.0)).child(div().id(("feed-table", bi)).relative().w_full().rounded(px(if v2 { 16.0 } else { 10.0 })).border_1().border_color(tang_ui::enter::fade(ca(k.text, 0x26), page_a))
                                .overflow_x_scroll().restrict_scroll_to_axis().child(grid).children(ax_t)))
                        }
                        Block::Code(s) => body.child(div().relative().p(px(if v2 { 16.0 } else { 12.0 })).rounded(px(if v2 { 16.0 } else { 10.0 })).bg(tang_ui::enter::fade(c(k.code), page_a)).children(bump(16.0)).child(dm(Type::Details, c(k.text), s.clone()))),
                        Block::Image { src, w, h, .. } => {
                            let ratio = (*w).zip(*h).filter(|(w, h)| *w > 0 && *h > 0).map(|(w, h)| w as f32 / h as f32);
                            let im = self.feed_reader_image(k, "feed-img", src.clone(), ratio, *w, cx).id(("feed-img", bi));
                            body.child(framed(im.into_any_element(), v2, self.feed_image_cap(src, *w), bump(24.0)))
                        }
                    };
                }
            }
        }
        let player = self.feed_speak_player(t, bottom, cx);
        // motion: static (invisible frame driver while the reading theme cross-fades)
        let sel_layer = self.feed_sel_layer(t, sel, sel_al, bar_at, cx);
        let body = if v2 && flat > 0.99 { list_edges(body.into_any_element(), bottom) } else { body.into_any_element() };
        div().size_full().relative().flex().flex_col()
            // A coloured page runs up under the status bar too.
            .child(div().absolute().top(px(-120.0)).left_0().right_0().bottom_0().bg(tang_ui::enter::fade(c(k.bg), page_a)))
            .child(chrome).child(body).children((fading || following || sel_anim).then(fade_frame)).children(player).children(sel_layer).into_any_element()
    }

    /// Selection overlay: the handles, the touches that make and move a selection, and the
    /// floating Copy · Select all · Share bar (at `bar_at`, window coords).
    fn feed_sel_layer(&mut self, t: &Theme, sel: Option<ReadSel>, al: f32, bar_at: Option<gpui::Point<gpui::Pixels>>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use gpui::{point, TouchDragEvent};
        let texts = self.feed.sel_texts.clone();
        let me = cx.entity().downgrade();
        let accent: gpui::Hsla = c(t.accent()).into();
        let bar_bounds = self.feed.sel_bar.clone();
        let layer = canvas(|_, _, _| (), move |_, _, window, _| {
            // Handle tips (bottom-left of each end's glyph), drawn this frame and hit-tested below.
            let tips = sel.as_ref().filter(|s| s.gone.is_none()).map(|s| {
                let (a, b) = s.ordered();
                let tip = |r: Option<(gpui::Point<gpui::Pixels>, gpui::Pixels)>| r.map(|(p, lh)| point(p.x, p.y + lh));
                (tip(texts.pos_start(a)), tip(texts.pos(b)), s.a <= s.b)
            });
            if let (Some(s), Some((ta, tb, _))) = (&sel, tips) {
                let _ = s;
                if let Some(p) = ta { rsel::paint_handle(window, p, true, accent, al) }
                if let Some(p) = tb { rsel::paint_handle(window, p, false, accent, al) }
            }
            let near = move |p: gpui::Point<gpui::Pixels>, tip: Option<gpui::Point<gpui::Pixels>>, start: bool| tip.is_some_and(|t| {
                let cx0 = f32::from(t.x) + if start { -rsel::HANDLE / 2.0 } else { rsel::HANDLE / 2.0 };
                let cy0 = f32::from(t.y) + rsel::HANDLE / 2.0;
                let (dx, dy) = (f32::from(p.x) - cx0, f32::from(p.y) - cy0);
                dx * dx + dy * dy < rsel::HANDLE_HIT * rsel::HANDLE_HIT
            });
            // Long-press selects a word; moving on (finger still down) extends it.
            let (tx, m) = (texts.clone(), me.clone());
            window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() { return }
                let Some(m) = m.upgrade() else { return };
                let p = if e.phase == TouchPhase::Started { e.start_position } else { e.position };
                let mut took = false;
                m.update(cx, |v, cx| {
                    match e.phase {
                        TouchPhase::Started => {
                            let Some((k, i)) = tx.hit(p).filter(|_| tx.inside(p)) else { return };
                            let w = rsel::word_at(&tx.text(k).unwrap_or_default(), i);
                            v.feed.sel = Some(ReadSel { a: (k, w.start), b: (k, w.end), at: Instant::now(), gone: None, drag: Some(true), word: ((k, w.start), (k, w.end)) });
                        }
                        TouchPhase::Moved => {
                            let Some(s) = v.feed.sel.as_mut().filter(|s| s.drag == Some(true) && s.gone.is_none()) else { return };
                            if let Some(e2) = tx.hit(p) { s.extend_word(e2) }
                        }
                        _ => { if let Some(s) = v.feed.sel.as_mut() { if s.drag.is_none() { return } s.drag = None } }
                    }
                    took = true;
                    cx.notify();
                });
                if took { window.prevent_default(); cx.stop_propagation() }
            });
            // A drag that starts on a handle moves that end (the finger sits below the text).
            let (tx, m) = (texts.clone(), me.clone());
            window.on_mouse_event(move |e: &TouchDragEvent, phase, window, cx| {
                if !phase.bubble() { return }
                let Some((ta, tb, a_first)) = tips else { return };
                let Some(m) = m.upgrade() else { return };
                let mut took = false;
                m.update(cx, |v, cx| {
                    let Some(s) = v.feed.sel.as_mut().filter(|s| s.gone.is_none()) else { return };
                    match e.phase {
                        TouchPhase::Started => {
                            // Which stored end each handle shows: the start handle is the earlier end.
                            let on_b = if near(e.start_position, tb, false) { a_first } else if near(e.start_position, ta, true) { !a_first } else { return };
                            s.drag = Some(on_b);
                        }
                        TouchPhase::Moved => {
                            let Some(on_b) = s.drag else { return };
                            let lift = tx.pos(if on_b { s.b } else { s.a }).map_or(px(24.0), |(_, lh)| lh);
                            if let Some(e2) = tx.hit(point(e.position.x, e.position.y - lift)) { if on_b { s.b = e2 } else { s.a = e2 } }
                        }
                        // motion: static (drag only names the held handle; releasing it changes nothing on screen)
                        _ => { if s.drag.take().is_none() { return } }
                    }
                    took = true;
                    cx.notify();
                });
                if took { window.prevent_default(); cx.stop_propagation() }
            });
            // A tap anywhere else lets the selection go.
            let (m, bar) = (me.clone(), bar_bounds.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, _window, cx| {
                if !phase.bubble() { return }
                if bar.get().is_some_and(|b| b.contains(&e.position)) { return }
                if let Some((ta, tb, _)) = tips { if near(e.position, ta, true) || near(e.position, tb, false) { return } }
                let Some(m) = m.upgrade() else { return };
                m.update(cx, |v, cx| {
                    if let Some(s) = v.feed.sel.as_mut().filter(|s| s.gone.is_none()) { s.gone = Some(Instant::now()); cx.notify() }
                });
            });
        }).absolute().inset_0();
        let mut out = vec![layer.into_any_element()];
        if let Some(at) = bar_at {
            use tang_core::a11y as ax;
            let item = |id: &'static str, label: &'static str| {
                div().id(id).h(px(48.0)).px(px(12.0)).flex().items_center().relative().ty(Type::P).text_color(c(t.text()))
                    .children(self.a11y.mark(id.to_string(), ax::Role::Button, label, ax::flag::CLICKABLE))
                    .active(|d| d.opacity(0.6)).child(label)
            };
            let bb = self.feed.sel_bar.clone();
            // v2: floating glass, like the menus.
            let bar = (if self.glass_menus() { div().relative().children(self.float_marker()).child(self.menu_card(t).absolute().inset_0()) }
                else { div().bg(c(t.surface())).border_2().border_color(c(t.text())).shadow(tang_ui::hard_shadow(t.accent(), 3.0, 3.0)) })
                .flex().items_center().px(px(6.0)).rounded(px(24.0)).opacity(al)
                .child(item("feed-sel-copy", "Copy").on_click(cx.listener(|v, _, _w, cx| {
                    if let Some(s) = v.feed.sel.as_mut() {
                        let txt = v.feed.sel_texts.selected(s);
                        if !txt.is_empty() { tang_android_bridge::clipboard::set_text(&txt, "Tang") }
                        s.gone = Some(Instant::now());
                    }
                    cx.notify();
                })))
                .child(item("feed-sel-all", "Select all").on_click(cx.listener(|v, _, _w, cx| {
                    let last = v.feed.sel_texts.last();
                    if let (Some(s), Some(l)) = (v.feed.sel.as_mut(), last) { s.a = (0, 0); s.b = l }
                    cx.notify();
                })))
                .child(item("feed-sel-share", "Share").on_click(cx.listener(|v, _, _w, cx| {
                    let title = v.feed.article.as_ref().map(|a| a.0.item.title.clone()).unwrap_or_default();
                    if let Some(s) = v.feed.sel.as_mut() {
                        let txt = v.feed.sel_texts.selected(s);
                        if !txt.is_empty() { br::share_text(&title, &txt); }
                        s.gone = Some(Instant::now());
                    }
                    cx.notify();
                })))
                // Its bounds, so a tap on the bar doesn't count as a tap away.
                .child(canvas(move |b, _, _| bb.set(Some(b)), |_, _, _, _| {}).absolute().inset_0());
            out.push(gpui::deferred(gpui::anchored().position(point(at.x - px(24.0), at.y)).snap_to_window_with_margin(px(8.0)).child(bar)).with_priority(2).into_any_element());
        } else {
            self.feed.sel_bar.set(None);
        }
        out
    }

    /// The face to draw the reader in now: the chosen one once it is registered, else DM Mono.
    /// A face's first use inflates it off the UI thread; registering happens on a later frame.
    fn feed_read_face(&mut self, cx: &mut Context<Self>) -> Face {
        let f = face_of(self.feed.prefs.reading.font);
        self.feed_load_face(f, cx);
        let drawn = if f == Face::Tang || self.feed.read_faces.get(&f) == Some(&FaceLoad::Ready) { f } else { Face::Tang };
        if self.feed.read_drawn != Some(drawn) {
            self.feed.read_drawn = Some(drawn);
            log::info!("reader face {drawn:?} (chosen {f:?})");
        }
        drawn
    }

    /// Start loading `f` if it has never been tried. A failed face is not marked loaded:
    /// it stays `Failed` (logged once) and the reader shows DM Mono, never an unknown family.
    /// Inter is registered (the paper look's lowdown uses it; else DM Mono).
    pub(super) fn inter_ready(&self) -> bool {
        self.feed.read_faces.get(&Face::Sans) == Some(&FaceLoad::Ready)
    }

    pub(super) fn feed_load_face(&mut self, f: Face, cx: &mut Context<Self>) {
        if f == Face::Tang || self.feed.read_faces.contains_key(&f) { return }
        self.feed.read_faces.insert(f, FaceLoad::Loading);
        let task = cx.background_executor().spawn(async move { f.font_data() });
        cx.spawn(async move |this, cx| {
            let data = task.await;
            let _ = this.update(cx, |v, cx| {
                let n = data.len();
                let ok = n == 2 && match cx.text_system().add_fonts(data.into_iter().map(std::borrow::Cow::Owned).collect()) {
                    Ok(()) => true,
                    Err(e) => { log::error!("load reading font {f:?}: {e:#}"); false }
                };
                if n != 2 { log::error!("load reading font {f:?}: {n} of 2 files inflated"); }
                v.feed.read_faces.insert(f, if ok { FaceLoad::Ready } else { FaceLoad::Failed });
                // Reader already showing DM Mono in place of this face: fade across to it.
                if ok && face_of(v.feed.prefs.reading.font) == f && v.feed.read_swap.is_none() && matches!(v.feed.screen, Screen::Reader | Screen::Reading) {
                    let cur = v.feed.prefs.reading;
                    v.feed_set_reading(cur, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Change font / size / spacing / margins: the text fades out, the change lands, it fades in.
    fn feed_set_reading(&mut self, new: tang_feed::prefs::Reading, cx: &mut Context<Self>) {
        self.feed_load_face(face_of(new.font), cx);
        let (alpha, _) = self.feed_read_swap();
        // Continue from the opacity shown now so a quick second tap never jumps.
        let back = std::time::Duration::from_secs_f32((1.0 - alpha) * SWAP_OUT);
        let t0 = Instant::now().checked_sub(back).unwrap_or_else(Instant::now);
        self.feed.read_swap = Some((t0, Some(new)));
    }

    /// Reading-text opacity this frame; `true` while a swap runs (keeps the frame driver on).
    fn feed_read_swap(&mut self) -> (f32, bool) {
        let Some((t0, pending)) = self.feed.read_swap else { return (1.0, false) };
        let el = t0.elapsed().as_secs_f32();
        match pending {
            Some(new) => {
                if el < SWAP_OUT { return (1.0 - el / SWAP_OUT, true) }
                let f = face_of(new.font);
                if el < SWAP_WAIT && self.feed.read_faces.get(&f) == Some(&FaceLoad::Loading) { return (0.0, true) }
                // The theme has its own cross-fade; keep whatever it is now.
                let next = tang_feed::prefs::Reading { theme: self.feed.prefs.reading.theme, ..new };
                if self.feed.prefs.reading != next {
                    self.feed.prefs.reading = next;
                    self.feed_save_prefs();
                }
                self.feed.read_swap = Some((Instant::now(), None));
                (0.0, true)
            }
            None => {
                if el >= SWAP_IN { self.feed.read_swap = None; return (1.0, false) }
                let p = el / SWAP_IN;
                (1.0 - (1.0 - p) * (1.0 - p), true)
            }
        }
    }

    /// Target reader colours for the current reading theme (wallpaper colours held to 7:1).
    fn feed_read_target(&self, t: &Theme) -> ReadColors {
        let wall = ReadColors { bg: t.bg(), text: t.text(), dim: t.text_dim(), link: t.accent(), code: popup::muted(t) };
        palette_of(self.feed.prefs.reading.theme).colors(wall)
    }

    /// Reader colours this frame, mid cross-fade if the theme just changed; `true` while fading.
    fn feed_read_colors(&mut self, t: &Theme) -> (ReadColors, bool) {
        let target = self.feed_read_target(t);
        match self.feed.read_fade {
            Some((from, t0)) => {
                let p = (t0.elapsed().as_secs_f32() / 0.18).min(1.0);
                if p >= 1.0 { self.feed.read_fade = None; return (target, false) }
                let e = 1.0 - (1.0 - p) * (1.0 - p);
                (tang_ui::reading::lerp(from, target, e), true)
            }
            None => (target, false),
        }
    }

    /// Change the reading theme with a cross-fade from the colours shown now.
    fn feed_set_read_theme(&mut self, th: ReadTheme, t: &Theme) {
        if self.feed.prefs.reading.theme == th { return }
        let (now, _) = self.feed_read_colors(t);
        self.feed.read_fade = Some((now, Instant::now()));
        self.feed.prefs.reading.theme = th;
        self.feed_save_prefs();
    }

    /// The width a reader image is capped at (see [`image_cap_dp`]), for its frame.
    fn feed_image_cap(&self, src: &str, tag_w: Option<u32>) -> Option<f32> {
        let natural = self.feed.thumbs.get(src).and_then(|o| o.as_ref()).map(|im| im.size(0).width.0 as f32).filter(|w| *w > 0.0);
        image_cap_dp(tag_w, natural, self.feed.scale)
    }

    /// Reader images: loaded by themselves on unmetered networks, else on a tap. The box is
    /// reserved up front at the tag's aspect ratio (16:9 when it gives none) and never
    /// changes height: the picture fades in inside it (letterboxed when its real shape
    /// differs), so the text below never moves. Loading, failed and tap-to-load are
    /// separate states; a failed image retries on a tap.
    /// Inline images never draw wider than their natural size (decoded pixels, or the
    /// tag's `width` before load, ÷ window scale): small ones (avatars, icons) sit
    /// centred at their own size instead of being blown up blurry across the column.
    fn feed_reader_image(&mut self, k: ReadColors, id: &'static str, src: String, ratio: Option<f32>, tag_w: Option<u32>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let auto = thumbs::auto_load_inline(self.feed_unmetered() || self.feed.prefs.images_on_data);
        let asked = self.feed.thumbs.contains_key(&src);
        let failed = self.feed.thumb_fail.contains(&src);
        let mut im = self.feed.thumbs.get(&src).cloned().flatten();
        let st = thumbs::img_state(im.is_some(), failed, asked, auto, self.feed.show_images.contains(&src));
        if st == thumbs::ImgState::Loading && !asked { im = self.feed_thumb(&src, cx) }
        let lv = self.tog(193, feed_key(&src), im.is_some()).clamp(0.0, 1.0);
        let label = match st {
            thumbs::ImgState::Failed => Some("Image went bang · tap to try again, gang"),
            thumbs::ImgState::TapToLoad => Some("Tap to load image, hang"),
            _ => None,
        };
        let natural = im.as_ref().map(|im| { let z = im.size(0); (z.width.0 as f32, z.height.0 as f32) }).filter(|(w, h)| *w > 0.0 && *h > 0.0);
        let cap = image_cap_dp(tag_w, natural.map(|n| n.0), self.feed.scale);
        // A capped (small) image takes its own shape once decoded, so it isn't letterboxed.
        let ratio = ratio.or_else(|| cap.and(natural).map(|(w, h)| w / h));
        let fit = if ratio.is_some() { gpui::ObjectFit::Cover } else { gpui::ObjectFit::Contain };
        div().id(id).relative().w_full().when_some(cap, |d, w| d.max_w(px(w)).mx_auto()).flex_none().aspect_ratio(ratio.unwrap_or(16.0 / 9.0).clamp(0.5, 3.0)).rounded(px(12.0)).overflow_hidden().bg(c(k.code))
            .children(label.and_then(|l| self.a11y.mark(format!("feed-img/{src}"), tang_core::a11y::Role::Button, l, tang_core::a11y::flag::CLICKABLE)))
            .children(label.map(|l| div().absolute().inset_0().flex().items_center().justify_center().opacity(1.0 - lv).child(dm(Type::Details, c(k.dim), l))))
            .children(im.map(|im| img(im).absolute().top_0().left_0().size_full().rounded(px(12.0)).object_fit(fit).opacity(lv)))
            .on_click(cx.listener(move |v, _, _w, cx| {
                if v.feed.thumb_fail.remove(&src) { v.feed.thumbs.remove(&src); }
                v.feed.show_images.insert(src.clone());
                let _ = v.feed_thumb(&src, cx);
                cx.notify();
            }))
    }

    // ---------- sheets ----------

    fn feed_sheet(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let content = match self.feed.screen.clone() {
            Screen::Add => self.feed_sheet_add(t, cx),
            Screen::AddUrl => self.feed_sheet_url(t, cx),
            Screen::Browse => self.feed_sheet_browse(t, cx),
            Screen::ListDetail(i) => self.feed_sheet_list(t, i, cx),
            Screen::AddGit => self.feed_sheet_git(t, cx),
            Screen::Manage => self.feed_sheet_manage(t, cx),
            Screen::FeedMenu(u) => self.feed_sheet_feed(t, u, cx),
            Screen::Sort => self.feed_sheet_sort(t, cx),
            Screen::Weights => self.feed_sheet_weights(t, cx),
            Screen::Rules(n) => self.feed_sheet_rules(t, n, cx),
            Screen::Script(n) => self.feed_sheet_script(t, n, cx),
            Screen::LowdownScript => self.feed_sheet_lowdown_script(t, cx),
            Screen::Why(i) => self.feed_sheet_why(t, i, cx),
            Screen::Tags(i) => self.feed_sheet_tags(t, i, cx),
            Screen::YourTags => self.feed_sheet_your_tags(t, cx),
            Screen::Settings => self.feed_sheet_settings(t, cx),
            Screen::Smart => self.feed_sheet_smart(t, cx),
            Screen::ReadAloud => self.feed_sheet_read_aloud(t, cx),
            Screen::Similar(i) => self.feed_sheet_similar(t, i, cx),
            Screen::ConfirmReset(r) => self.feed_sheet_confirm_reset(t, r, cx),
            Screen::Reading => self.feed_sheet_reading(t, cx),
            Screen::List | Screen::Reader => return vec![],
        };
        let kb = if self.feed.focus.is_some() { self.feed.kb } else { 0.0 };
        // v2: the sheet is floating glass (as the menus), its shape sent to the
        // renderer at paint; it runs past the screen's bottom edge.
        let glass = self.glass_menus();
        let out = self.home_glass.clone();
        let sheet = div().id("feed-sheet").absolute().left_0().right_0().bottom_0().max_h(gpui::relative(0.88)).occlude()
            .when(!glass, |d| d.bg(c(t.surface())).border_2().border_color(c(t.text())))
            .when(glass, |d| d.child(canvas(|_, _, _| {}, move |b, _, _, _| {
                out.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), f32::from(b.size.height) + 48.0, -24.0, 0.0]);
            }).absolute().inset_0()))
            .rounded_t(px(24.0)).pb(px(bottom.max(kb) + 16.0)).flex().flex_col()
            .child(div().pt_2().pb_2().flex().justify_center().child(div().w(px(32.0)).h(px(4.0)).rounded(px(2.0)).bg(c(t.text_dim()))))
            .child(div().id("feed-sheet-body").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap_1().child(content));
        vec![
            // COVER: nodes painted before the sheet (the reader, the list) are hidden from TalkBack.
            div().id("feed-sheet-scrim").absolute().inset_0().occlude().when(!glass, |d| d.bg(ca(t.bg(), 0x8c)))
                .children(self.a11y.mark(format!("{}feed-sheet", crate::a11y::COVER), tang_core::a11y::Role::Button, tang_core::a11y::CLOSE_SHEET, tang_core::a11y::flag::DISMISSABLE))
                .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _w, cx| {
                    if v.feed.focus.take().is_some() { v.blur_field(); }
                    v.feed.screen = if v.feed.article.is_some() { Screen::Reader } else { Screen::List };
                    cx.notify();
                })).into_any_element(),
        ].into_iter().chain(self.float_marker()).chain([sheet.into_any_element()]).collect()
    }

    fn sheet_title(&self, t: &Theme, title: &str, sub: &str) -> gpui::Div {
        use tang_core::a11y as ax;
        div().px_5().pb_2().relative().flex().flex_col().gap_1()
            .children(self.a11y.mark(format!("feed-sheet-title/{title}"), ax::Role::View, title.to_string(), ax::flag::HEADING))
            // motion: static (sheet title / subtitle fixed per sheet; sheets animate as a whole)
            .child(rt(Type::H2, c(t.text()), title.to_string())).when(!sub.is_empty(), |d| d.child(dm(Type::Details, c(t.text_dim()), sub.to_string())))
    }

    /// A leading "\u{1} " / "\u{2} " in `title` draws a checked / empty box (DM Mono has no ☑);
    /// "\u{3} " / "\u{4} " draws a filled / empty radio dot for single-choice groups.
    fn sheet_row(&self, t: &Theme, id: impl Into<gpui::ElementId>, title: String, sub: String, on: bool) -> gpui::Stateful<gpui::Div> {
        let (marker, title) = row_marker(title);
        use tang_core::a11y as ax;
        let (role, flags) = match marker {
            Some(RowMarker::Check(b)) => (ax::Role::Toggle, ax::flag::CLICKABLE | ax::flag::CHECKABLE | if b { ax::flag::CHECKED } else { 0 }),
            Some(RowMarker::Radio(b)) => (ax::Role::Button, ax::flag::CLICKABLE | ax::flag::CHECKABLE | if b { ax::flag::CHECKED | ax::flag::SELECTED } else { 0 }),
            None => (ax::Role::Button, ax::flag::CLICKABLE | if on { ax::flag::SELECTED } else { 0 }),
        };
        let label = if sub.is_empty() { title.clone() } else { format!("{title}, {sub}") };
        let mark = self.a11y.mark(format!("feed-sheet-row/{title}"), role, label, flags);
        let tk = super::tkey(&title);
        let ripple_key = format!("feed-sheet-row/{title}");
        let wave = marker.and_then(|_| self.icon_btn_ripple(&ripple_key));
        let indicator = marker.map(|m| {
            let b = matches!(m, RowMarker::Check(true) | RowMarker::Radio(true));
            let p = self.tog(172, tk, b).clamp(0.0, 1.0);
            let kind = if matches!(m, RowMarker::Check(_)) { tang_ui::MarkerKind::Check } else { tang_ui::MarkerKind::Radio };
            // Check strokes in / radio dot grows; the outline waves on press.
            div().size(px(20.0)).flex_none().child(tang_ui::marker(kind, 22.0, 2.0, p, c(t.text()), c(t.accent()), c(t.bg()), wave).size_full())
        });
        let row = div().id(id).relative()
            .children(mark)
            .px_5().min_h(px(48.0)).py_1().flex().items_center().gap_3().active(|d| d.bg(c(popup::muted(t)))).when(on, |d| if tang_ui::skin::on() { d.relative().child(div().absolute().top_0().bottom_0().left(px(8.0)).right(px(8.0)).child(tang_ui::skin::piece(16.0, tang_ui::skin::Kind::Well))) } else { d.bg(c(popup::muted(t))) })
            .children(indicator)
            .child(div().flex_1().min_w_0().flex().flex_col()
                .child(rt(Type::H4, c(if on { t.accent() } else { t.text() }), title))
                // motion: static (row subtitle fixed per row; sheets animate as a whole)
                .when(!sub.is_empty(), |d| d.child(dm(Type::Details, c(t.text_dim()), sub).overflow_hidden().whitespace_nowrap().text_ellipsis())));
        if marker.is_some() { self.icon_btn_press_hook(row, ripple_key) } else { row }
    }

    fn sheet_button(&self, t: &Theme, id: &'static str, label: String) -> gpui::Stateful<gpui::Div> {
        self.sheet_btn(t, tang_ui::button(id, label))
    }

    /// A shared [`tang_ui::Button`] inset like the sheet's other rows, with its TalkBack mark.
    fn sheet_btn(&self, t: &Theme, b: tang_ui::Button) -> gpui::Stateful<gpui::Div> {
        let (id, label) = b.id_label();
        let mark = self.a11y.mark(id.to_string(), tang_core::a11y::Role::Button, label.to_string(), tang_core::a11y::flag::CLICKABLE);
        if self.glass_menus() {
            // Glass sheet: the button is a raised glass pill (the sheet's own glass, normal out).
            let out = self.home_glass.clone();
            return div().id(id).relative().h(px(48.0)).rounded(px(24.0)).flex().items_center().justify_center()
                .child(canvas(|_, _, _| {}, move |b, _, _, _| {
                    out.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), 24.0, -2.0]);
                }).absolute().inset_0())
                .active(|d| d.opacity(0.88))
                .child(dm(Type::P, c(t.text()), label.to_string()))
                .children(mark).mx_5().mt_2();
        }
        b.render(t).children(mark).mx_5().mt_2()
    }

    /// Glass on a glass sheet: kind -1 = a well pressed into it, -2 = a raised glass pill.
    pub(super) fn glass_piece<E: gpui::Styled + gpui::ParentElement>(&self, d: E, r: f32, kind: f32) -> E {
        let out = self.home_glass.clone();
        let (dx, dy) = self.glass_lead.get();
        d.rounded(px(r)).relative().child(canvas(|_, _, _| {}, move |b, _, _, _| {
            out.borrow_mut().push([f32::from(b.origin.x) + dx, f32::from(b.origin.y) + dy, b.size.width.into(), b.size.height.into(), r, kind]);
        }).absolute().inset_0())
    }

    fn field(&self, t: &Theme, id: &'static str, f: Field, placeholder: &str, value: String, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let focused = self.feed.focus == Some(f);
        let inner: AnyElement = if focused {
            let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
            div().ty(Type::P).text_color(c(t.text())).child(self.text_field_el(gpui::SharedString::from(format!("{id}-field")), FocusedField::Feed(f), &style, placeholder.to_string(), cx)).into_any_element()
        } else {
            let shown = if value.is_empty() { placeholder.to_string() } else { value.clone() };
            dm(Type::P, c(if value.is_empty() { t.text_dim() } else { t.text() }), shown).into_any_element()
        };
        let err = f == Field::Url && self.feed_url_error().is_some();
        let ax_text = if value.is_empty() { placeholder.to_string() } else { value };
        let ax_flags = tang_core::a11y::flag::CLICKABLE | tang_core::a11y::flag::EDITABLE | if focused { tang_core::a11y::flag::FOCUSED } else { 0 };
        if self.glass_menus() {
            // Glass sheet: the field is a well pressed into the sheet's glass; focus / error
            // tint its text line instead of a border.
            let out = self.home_glass.clone();
            let line = if err { Some(t.danger()) } else if focused { Some(t.accent()) } else { None };
            return div().id(id).relative().min_h(px(48.0)).rounded(px(24.0)).px(px(20.0)).flex().items_center()
                .child(canvas(|_, _, _| {}, move |b, _, _, _| {
                    out.borrow_mut().push([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), 24.0, -1.0]);
                }).absolute().inset_0())
                .when_some(line, |d, col| d.child(div().absolute().left(px(20.0)).right(px(20.0)).bottom(px(8.0)).h(px(2.0)).rounded(px(1.0)).bg(c(col))))
                .children(self.a11y.mark(id, tang_core::a11y::Role::EditText, ax_text, ax_flags)).mx_5().child(div().flex_1().child(inner));
        }
        self.boxed_field(t, 0xFEED0 + f as u64, focused, err, if focused { self.key_wave(FocusedField::Feed(f)) } else { None }).id(id)
            .children(self.a11y.mark(id, tang_core::a11y::Role::EditText, ax_text, ax_flags)).mx_5().child(inner)
    }

    fn feed_sheet_add(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div().flex().flex_col()
            .child(self.sheet_title(t, "Feed the feed", "Everything stays on the phone. No accounts."))
            .child(self.sheet_row(t, "fa-url", "Add a feed by URL".into(), "Paste a site or feed address; Tang sniffs out the feed".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::AddUrl; v.feed.candidates.clear(); v.feed.status = None; v.feed.url_text.clear(); v.feed_focus(Field::Url, String::new()); cx.notify(); })))
            .child(self.sheet_row(t, "fa-lists", "Browse curated lists".into(), "Community lists on GitHub, fetched only when you ask".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_open_lists(cx); cx.notify(); })))
            .child(self.sheet_row(t, "fa-git", "Add a list from Git".into(), "Any GitHub / GitLab / Codeberg repo or OPML URL".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::AddGit; v.feed.git = GitPick::default(); v.feed.git_text.clear(); v.feed_focus(Field::Git, String::new()); cx.notify(); })))
            .child(self.sheet_row(t, "fa-opml", "Import OPML file".into(), "Brang it from another reader".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_import_opml(cx); v.feed.screen = Screen::List; cx.notify(); })))
            .child(self.sheet_row(t, "fa-manage", "Manage feeds".into(), "Remove, rename, re-tag, mute".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Manage; cx.notify(); })))
            .child(self.sheet_row(t, "fa-settings", "Feed settings".into(), "Reading speed, mark read on scroll, export".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Settings; cx.notify(); })))
            .into_any_element()
    }

    fn feed_tag_field(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let tag = self.feed.add_tag.clone();
        div().flex().flex_col().gap_1().child(div().px_5().child(dm(Type::Details, c(t.text_dim()), "TAG")))
            .child(self.field(t, "fa-tag", Field::Tag, "Pick a tag (optional)", if self.feed.focus == Some(Field::Tag) { String::new() } else { tag.clone() }, cx)
                .on_click(cx.listener(move |v, _, _w, cx| { let cur = v.feed.add_tag.clone(); v.feed_focus(Field::Tag, cur); cx.notify(); })))
            .into_any_element()
    }

    /// The add-by-URL field's error, if the last discover refused or found nothing.
    fn feed_url_error(&self) -> Option<&str> {
        self.feed.status.as_deref().filter(|s| matches!(self.feed.screen, Screen::AddUrl) && (s.starts_with("Not HTTPS") || s.starts_with("No feeds found")))
    }

    fn feed_sheet_url(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let typed = if self.feed.focus == Some(Field::Url) { String::new() } else { self.feed.url_text.clone() };
        let mut d = div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, "Add a feed by URL", "Site or feed address. HTTPS only. No sketchy shit."))
            .child(self.field(t, "fu-field", Field::Url, "example.com or https://…/feed.xml", typed, cx)
                .on_click(cx.listener(|v, _, _w, cx| { let cur = v.feed.url_text.clone(); v.feed_focus(Field::Url, cur); cx.notify(); })));
        // D5 (P8 + P5): the discover status line rises in and rolls on change.
        // A visible submit: the keyboard's action key alone isn't discoverable
        // (and some keyboards send no action for URL fields).
        if self.feed.candidates.is_empty() {
            d = d.child(self.sheet_button(t, "fu-go", "Find feed".into()).on_click(cx.listener(|v, _, _w, cx| {
                if let Some(ff) = v.feed.focus.take() { v.feed_stash(ff); }
                v.blur_field();
                v.feed_submit(Field::Url, cx);
                cx.notify();
            })));
        }
        // Error helper (danger) fades in with the field's danger border.
        let ek = self.fade(255, 0, self.feed_url_error().is_some(), 120);
        if let Some(s) = self.feed.status.clone() { let (a, b) = (c(t.accent()), c(t.danger())); let col = gpui::Rgba { r: a.r + (b.r - a.r) * ek, g: a.g + (b.g - a.g) * ek, b: a.b + (b.b - a.b) * ek, a: a.a + (b.a - a.a) * ek }; d = d.child(div().px_5().ty(Type::Details).text_color(col).child(self.rolled(175, 0, &s))) }
        for (i, cand) in self.feed.candidates.clone().into_iter().enumerate() {
            let on = self.feed.picked.contains(&cand.found.url);
            let sub = match &cand.error { Some(e) => e.clone(), None => cand.preview.iter().take(2).cloned().collect::<Vec<_>>().join(" · ") };
            let u = cand.found.url.clone();
            d = d.child(self.sheet_row(t, ("fu-cand", i), format!("{} {}", if on { "\u{1}" } else { "\u{2}" }, cand.found.title.clone().unwrap_or_else(|| host_of(&cand.found.url))), sub, on)
                .when(cand.error.is_none(), |r| r.on_click(cx.listener(move |v, _, _w, cx| { if !v.feed.picked.remove(&u) { v.feed.picked.insert(u.clone()); } cx.notify(); }))));
        }
        if !self.feed.candidates.is_empty() {
            let n = self.feed.picked.len();
            d = d.child(self.feed_tag_field(t, cx))
                .child(self.sheet_button(t, "fu-sub", if n == 1 { "Subscribe".into() } else { format!("Subscribe to {n}") })
                    .on_click(cx.listener(|v, _, _w, cx| { if let Some(ff) = v.feed.focus.take() { v.feed_stash(ff); v.blur_field(); } v.feed_subscribe_picked(None, cx); cx.notify(); })));
        }
        d.into_any_element()
    }

    fn feed_sheet_browse(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut d = div().flex().flex_col().gap_2().child(self.sheet_title(t, "Browse lists", "Fetched from raw.githubusercontent.com / your Git host only while this sheet's open. Nothang else goes out."));
        for (i, l) in self.feed.lists.clone().into_iter().enumerate() {
            let mine = l.source.id.starts_with("git:");
            let (sub, chips) = match &l.feeds {
                None => ("Loading…".to_string(), vec![]),
                Some(Err(e)) => (e.clone(), vec![]),
                Some(Ok(f)) => (format!("{} feeds{}", f.len(), if l.source.keep_in_sync { " · in sync" } else { "" }), lists::categories(f).into_iter().take(4).collect()),
            };
            if self.glass_menus() {
                // Glass sheet: the list is a well pressed into the glass, its categories raised glass pills in it.
                let mut row = div().flex().flex_wrap().gap_2();
                for (cat, n) in chips { row = row.child(self.glass_piece(div().h(px(32.0)).px_3().flex().items_center().child(dm(Type::Details, c(t.text()), format!("{cat} · {n}"))), 16.0, -2.0)) }
                let card = self.glass_piece(div().id(("fb-list", i)).mx_5().p_4().flex().flex_col().gap_2()
                    .child(rt(Type::H4, c(if mine { t.accent() } else { t.text() }), l.source.name.clone())).child(dm(Type::Details, c(t.text_dim()), sub)).child(row), 24.0, -1.0);
                d = d.child(card.on_click(cx.listener(move |v, _, _w, cx| { v.feed.picked.clear(); v.feed.screen = Screen::ListDetail(i); cx.notify(); })));
                continue;
            }
            let mut card = tang_ui::inset_card(t).id(("fb-list", i)).mx_5().p_3().flex().flex_col().gap_2().border_color(if self.tog(177, i as u64, mine) > 0.5 { c(t.accent()) } else { c(t.text()) })
                .border_color(tang_ui::enter::fade(c(t.accent()), self.tog(177, i as u64, mine).clamp(0.0, 1.0)))
                .child(rt(Type::H4, c(t.text()), l.source.name.clone())).child(dm(Type::Details, c(t.text_dim()), sub));
            let mut row = div().flex().flex_wrap().gap_1();
            for (cat, n) in chips { row = row.child(tang_ui::tag(t, format!("{cat} · {n}"))) }
            card = card.child(row);
            d = d.child(card.on_click(cx.listener(move |v, _, _w, cx| { v.feed.picked.clear(); v.feed.screen = Screen::ListDetail(i); cx.notify(); })));
        }
        d.child(self.sheet_row(t, "fb-git", "+  Add a list from Git…".into(), String::new(), false)
            .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::AddGit; v.feed.git = GitPick::default(); v.feed.git_text.clear(); v.feed_focus(Field::Git, String::new()); cx.notify(); })))
            .into_any_element()
    }

    fn feed_sheet_list(&mut self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = self.feed.lists.get(i).cloned() else { return div().into_any_element() };
        let subscribed: BTreeSet<String> = self.feed_subs().iter().map(|s| s.url.clone()).collect();
        let feeds = match &l.feeds { Some(Ok(f)) => f.clone(), _ => vec![] };
        let new_ids: BTreeSet<String> = feeds.iter().filter(|f| !l.source.seen.contains(&f.url)).map(|f| f.url.clone()).collect();
        let selectable: Vec<String> = feeds.iter().filter(|f| !subscribed.contains(&f.url) && f.url.starts_with("https://")).map(|f| f.url.clone()).collect();
        let n = self.feed.picked.len();
        let all_on = !selectable.is_empty() && selectable.iter().all(|u| self.feed.picked.contains(u));
        let mut d = div().flex().flex_col().gap_1().child(self.sheet_title(t, &l.source.name, &format!("{} picked", n)))
            .child(self.sheet_row(t, "fl-all", format!("{} Select all", if all_on { "\u{1}" } else { "\u{2}" }), format!("{n} picked"), false)
                .on_click(cx.listener(move |v, _, _w, cx| { if all_on { v.feed.picked.clear() } else { v.feed.picked.extend(selectable.clone()) } cx.notify(); })));
        let mut last_tag = String::new();
        for (fi, f) in feeds.into_iter().enumerate() {
            let tg = f.tags.first().cloned().unwrap_or_default();
            if tg != last_tag { d = d.child(div().px_5().pt_2().child(dm(Type::Details, c(t.text_dim()), popup::small_caps(&tg)))); last_tag = tg; }
            let subd = subscribed.contains(&f.url);
            let http = !f.url.starts_with("https://");
            let on = subd || self.feed.picked.contains(&f.url);
            let sub = if subd { "hangin' on".into() } else if http { "HTTP only — refused".into() } else if l.source.keep_in_sync && new_ids.contains(&f.url) { format!("new · {}", host_of(&f.url)) } else { host_of(&f.url) };
            let u = f.url.clone();
            d = d.child(self.sheet_row(t, ("fl-feed", fi), format!("{} {}", if on { "\u{1}" } else { "\u{2}" }, f.title), sub, false)
                .when(subd || http, |r| r.opacity(0.5))
                .when(!subd && !http, |r| r.on_click(cx.listener(move |v, _, _w, cx| { if !v.feed.picked.remove(&u) { v.feed.picked.insert(u.clone()); } cx.notify(); }))));
        }
        let tag = if self.feed.add_tag.is_empty() { l.source.name.clone() } else { self.feed.add_tag.clone() };
        let id = l.source.id.clone();
        d.child(self.feed_tag_field(t, cx))
            .child(self.sheet_button(t, "fl-add", format!("Add {n} feeds · tag {tag}")).on_click(cx.listener(move |v, _, _w, cx| {
                // No tag picked → each feed keeps its OPML group as the tag.
                if v.feed.add_tag.trim().is_empty() {
                    let Some(eng) = v.feed.eng.clone() else { return };
                    let feeds: Vec<Subscription> = v.feed.lists.get(i).and_then(|l| l.feeds.clone()).and_then(|r| r.ok()).unwrap_or_default()
                        .into_iter().filter(|f| v.feed.picked.contains(&f.url)).map(|mut f| { f.list = Some(id.clone()); f }).collect();
                    let n = eng.lock().unwrap().subscribe_all(feeds).map(|x| x.0).unwrap_or(0);
                    v.feed.status = Some(format!("Added {n} feeds"));
                    v.feed.picked.clear();
                    v.feed.screen = Screen::List;
                    br::configure_job(true);
                    v.feed_refresh(true, cx);
                } else {
                    v.feed_subscribe_picked(Some(id.clone()), cx);
                }
                cx.notify();
            })))
            .into_any_element()
    }

    fn feed_sheet_git(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let typed = if self.feed.focus == Some(Field::Git) { String::new() } else { self.feed.git_text.clone() };
        let mut d = div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, "Add a list from Git", "Any HTTPS Git host or a direct .opml URL. Read only when you browse lists."))
            .child(self.field(t, "fg-field", Field::Git, "https://codeberg.org/you/feeds", typed, cx)
                .on_click(cx.listener(|v, _, _w, cx| { let cur = v.feed.git_text.clone(); v.feed_focus(Field::Git, cur); cx.notify(); })));
        if self.feed.git.files.is_empty() {
            d = d.child(self.sheet_button(t, "fg-go", "Fetch list".into()).on_click(cx.listener(|v, _, _w, cx| {
                if let Some(ff) = v.feed.focus.take() { v.feed_stash(ff); }
                v.blur_field();
                v.feed_submit(Field::Git, cx);
                cx.notify();
            })));
        }
        if let Some(s) = self.feed.git.status.clone() { d = d.child(div().px_5().ty(Type::Details).text_color(c(t.accent())).child(self.rolled(176, 0, &s))) }
        for (i, (path, subs, on)) in self.feed.git.files.clone().into_iter().enumerate() {
            let sub = subs.as_ref().map_or("couldn't read".to_string(), |s| lists::summarize(s));
            d = d.child(self.sheet_row(t, ("fg-file", i), format!("{} {}", if on { "\u{1}" } else { "\u{2}" }, path.rsplit('/').next().unwrap_or(&path)), sub, false)
                .on_click(cx.listener(move |v, _, _w, cx| { if let Some(f) = v.feed.git.files.get_mut(i) { f.2 = !f.2 } cx.notify(); })));
        }
        if !self.feed.git.files.is_empty() {
            let ks = self.feed.git.keep_sync;
            d = d.child(self.sheet_row(t, "fg-sync", "Keep in sync".into(), "Re-reads the list when you open Browse lists, never behind your back. New feeds get offered, never slipped in.".into(), false)
                    .child(self.toggle_view("feed-keep-sync", ks)).on_click(cx.listener(|v, _, _w, cx| { v.feed.git.keep_sync = !v.feed.git.keep_sync; cx.notify(); })))
                .child(self.sheet_button(t, "fg-add", "Add list".into()).on_click(cx.listener(|v, _, _w, cx| { v.feed_add_git_list(cx); cx.notify(); })));
        }
        d.into_any_element()
    }

    fn feed_sheet_manage(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (status, subs, lists_) = match &self.feed.eng {
            Some(e) => read_or_cached(e, &mut self.feed.manage_cache.borrow_mut(), |e| (e.status().unwrap_or_default(), e.subs.feeds.clone(), e.subs.lists.clone())),
            None => (vec![], vec![], vec![]),
        };
        let mut d = div().flex().flex_col().gap_1().child(self.sheet_title(t, "Your feed gang", &format!("{} feed{} · {} list{}", subs.len(), if subs.len() == 1 { "" } else { "s" }, lists_.len(), if lists_.len() == 1 { "" } else { "s" })));
        let mut tags_: Vec<String> = vec![];
        for s in &subs { let k = s.tags.first().cloned().unwrap_or_else(|| "Untagged".into()); if !tags_.contains(&k) { tags_.push(k) } }
        let now = now_s();
        let mut n = 0usize;
        for tg in tags_ {
            d = d.child(div().px_5().pt_2().child(dm(Type::Details, c(t.text_dim()), popup::small_caps(&tg))));
            for s in subs.iter().filter(|s| s.tags.first().map_or("Untagged", |x| x.as_str()) == tg) {
                let st = status.iter().find(|x| x.url == s.url);
                let age = st.and_then(|x| x.last_success).map_or("never".into(), |x| age_label(now, x));
                let sub = match st.and_then(|x| x.error.clone()) {
                    Some(e) => format!("busted: {e} · last ok {age}"),
                    None if s.muted => format!("shushed · {age}"),
                    None => format!("{} · {age}", host_of(&s.url)),
                };
                let col = if st.and_then(|x| x.error.as_ref()).is_some() { t.danger() } else if s.muted { t.text_dim() } else { t.text() };
                let u = s.url.clone();
                n += 1;
                let name = if s.title.is_empty() { host_of(&s.url) } else { s.title.clone() };
                let ax_row = self.a11y.mark(format!("fm-feed/{}", s.url), tang_core::a11y::Role::View, format!("{name}, {sub}"), 0);
                let ax_more = self.a11y.mark(format!("fm-more/{}", s.url), tang_core::a11y::Role::Button, format!("Options for {name}"), tang_core::a11y::flag::CLICKABLE);
                d = d.child(div().id(("fm-feed", n)).relative().children(ax_row).px_5().min_h(px(48.0)).flex().items_center().gap_3()
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(rt(Type::H4, c(col), if s.title.is_empty() { host_of(&s.url) } else { s.title.clone() }).overflow_hidden().whitespace_nowrap().text_ellipsis())
                        .child(dm(Type::Details, c(t.text_dim()), sub).overflow_hidden().whitespace_nowrap().text_ellipsis()))
                    .child(div().id(("fm-more", n)).relative().children(ax_more).size(px(36.0)).flex().items_center().justify_center().child(rec_glyph(RecGlyph::More, c(t.text()), 18.0))
                        .on_click(cx.listener(move |v, _, _w, cx| { v.feed.source_from_menu = false; v.feed.screen = Screen::FeedMenu(u.clone()); cx.notify(); }))));
            }
        }
        if !lists_.is_empty() {
            d = d.child(div().px_5().pt_3().child(dm(Type::Details, c(t.text_dim()), "LISTS")));
            for (i, l) in lists_.iter().enumerate() {
                let count = subs.iter().filter(|s| s.list.as_deref() == Some(&l.id)).count();
                let sub = if l.keep_in_sync { format!("in sync · {count} feeds") } else { format!("{count} feeds from this list") };
                d = d.child(self.sheet_row(t, ("fm-list", i), l.name.clone(), sub, false));
            }
        }
        d.child(self.sheet_row(t, "fm-export", "Export OPML".into(), "Share your subscriptions as a file".into(), false).on_click(cx.listener(|v, _, _w, _cx| {
            let x = opml::export(&v.feed_subs());
            br::share_text("Tang feeds.opml", &x);
        }))).into_any_element()
    }

    fn feed_sheet_feed(&mut self, t: &Theme, url: String, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.feed_subs().iter().find(|s| s.url == url).cloned() else { return div().into_any_element() };
        let edit = |id: &'static str, title: String, sub: String, on: bool| self.sheet_row(t, id, title, sub, on);
        let (u1, u2, u3, u4, u5, u6) = (url.clone(), url.clone(), url.clone(), url.clone(), url.clone(), url.clone());
        let floor_h = s.refresh_floor_secs / 3600;
        div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, if s.title.is_empty() { &url } else { &s.title }, &url))
            .child(edit("ff-rename", "Rename".into(), s.title.clone(), false).on_click(cx.listener(move |v, _, _w, cx| {
                let cur = v.feed_subs().iter().find(|s| s.url == u1).map(|s| s.title.clone()).unwrap_or_default();
                v.feed.rename_target = Some(u1.clone()); v.feed_focus(Field::Rename, cur); cx.notify();
            })))
            .children({
                // D5 (P4): the inline field grows in / closes under its row.
                let lv = self.tog(173, super::tkey("Rename"), self.feed.focus == Some(Field::Rename)).clamp(0.0, 1.0);
                (lv > 0.0).then(|| div().max_h(px(64.0 * lv)).overflow_hidden().opacity(lv).child(self.field(t, "ff-rename-field", Field::Rename, "Name", String::new(), cx)))
            })
            .child(edit("ff-tag", "Re-tag".into(), if s.tags.is_empty() { "untagged · comma-separated".into() } else { s.tags.join(", ") }, false).on_click(cx.listener(move |v, _, _w, cx| {
                let cur = v.feed_subs().iter().find(|s| s.url == u2).map(|s| s.tags.join(", ")).unwrap_or_default();
                v.feed.rename_target = Some(u2.clone()); v.feed_focus(Field::Retag, cur); cx.notify();
            })))
            .children({
                // D5 (P4): the inline field grows in / closes under its row.
                let lv = self.tog(173, super::tkey("Retag"), self.feed.focus == Some(Field::Retag)).clamp(0.0, 1.0);
                (lv > 0.0).then(|| div().max_h(px(64.0 * lv)).overflow_hidden().opacity(lv).child(self.field(t, "ff-tag-field", Field::Retag, "tech, news", String::new(), cx)))
            })
            .child(edit("ff-mute", if s.muted { "Unmute".into() } else { "Mute".into() }, "Shushed feeds don't refresh or show".into(), false).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(e) = v.feed.eng.clone() { let _ = e.lock().unwrap().edit(&u3, |s| s.muted = !s.muted); }
                v.feed_rerank(); cx.notify();
            })))
            .child(edit("ff-floor", "Refresh interval floor".into(), if floor_h == 0 { "default (2 h, charging + unmetered)".into() } else { format!("at most every {floor_h} h") }, false).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(e) = v.feed.eng.clone() { let _ = e.lock().unwrap().edit(&u4, |s| s.refresh_floor_secs = match s.refresh_floor_secs / 3600 { 0 => 6 * 3600, 6 => 12 * 3600, 12 => 24 * 3600, _ => 0 }); }
                cx.notify();
            })))
            .child(edit("ff-open", "Open articles in".into(), match s.open_in { OpenIn::Reader => "Reader view".into(), OpenIn::Browser => "Vanadium".into() }, false).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(e) = v.feed.eng.clone() { let _ = e.lock().unwrap().edit(&u5, |s| s.open_in = if s.open_in == OpenIn::Reader { OpenIn::Browser } else { OpenIn::Reader }); }
                cx.notify();
            })))
            .child(div().id("ff-remove").px_5().min_h(px(48.0)).py_1().flex().flex_col().justify_center().active(|d| d.bg(c(popup::muted(t))))
                .child(rt(Type::H4, c(t.danger()), "Remove feed")).child(dm(Type::Details, c(t.text_dim()), "Its stored articles are deleted")).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(e) = v.feed.eng.clone() { let _ = e.lock().unwrap().remove(&u6); }
                // From an article's menu: its source is gone, so back to the feed list.
                if std::mem::take(&mut v.feed.source_from_menu) { v.feed_close_article(); v.feed.screen = Screen::List } else { v.feed.screen = Screen::Manage }
                v.feed_reload(cx); cx.notify();
            })))
            .into_any_element()
    }

    fn feed_sheet_sort(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let cur = self.feed.prefs.algorithm.clone();
        let mut algos: Vec<Algorithm> = Algorithm::builtins().to_vec();
        algos.extend(self.feed.prefs.rules.keys().map(|k| Algorithm::Rules(k.clone())));
        algos.extend(self.feed.prefs.scripts.keys().map(|k| Algorithm::Script(k.clone())));
        let mut d = div().flex().flex_col().gap_1().child(self.sheet_title(t, "Sort the gang", "Everythang gets scored on this phone. Nothang about your reading leaves it."));
        for (i, a) in algos.into_iter().enumerate() {
            let on = a == cur;
            let a2 = a.clone();
            let mut row = self.sheet_row(t, ("fs-algo", i), a.label(), a.description().into(), on).on_click(cx.listener(move |v, _, _w, cx| {
                v.feed.prefs.algorithm = a2.clone(); v.feed_save_prefs(); v.feed_rerank(); v.feed.screen = Screen::List; cx.notify();
            }));
            if a.editable() {
                let a3 = a.clone();
                row = row.child(self.icon_btn("fs-edit", i.to_string(), "Edit", tang_ui::glyph::Glyph::Edit, t.text(), 48.0)
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        cx.stop_propagation();
                        match &a3 {
                            Algorithm::Script(n) => v.feed_open_script(n.clone()),
                            Algorithm::Rules(n) => { let src = v.feed.prefs.rules.get(n).cloned().unwrap_or_default(); v.feed.rules_status = rules::status_line(&src); v.feed.rules_test = None; v.feed.input = text_input::multi(&src, text_input::cap::FEED_EDITOR); v.feed.screen = Screen::Rules(n.clone()); }
                            _ => v.feed.screen = Screen::Weights,
                        }
                        cx.notify();
                    })));
            }
            d = d.child(row);
        }
        d.child(self.sheet_row(t, "fs-new", "+ New rules file".into(), "Start from For you".into(), false).on_click(cx.listener(|v, _, _w, cx| {
            let n = (1..).map(|i| format!("Rules {i}")).find(|n| !v.feed.prefs.rules.contains_key(n)).unwrap();
            let src = "base = \"for_you\"\n\n[[rule]]\nif = { tag = \"example\" }\nadd = 0.5\n".to_string();
            v.feed.rules_status = rules::status_line(&src); v.feed.rules_test = None; v.feed.input = text_input::multi(&src, text_input::cap::FEED_EDITOR); v.feed.screen = Screen::Rules(n); cx.notify();
        })))
        .child(self.sheet_row(t, "fs-new-script", "+ New script".into(), "Rhai · fn score(a, me) · your code, your rang".into(), false).on_click(cx.listener(|v, _, _w, cx| {
            let n = (1..).map(|i| format!("Script {i}")).find(|n| !v.feed.prefs.scripts.contains_key(n)).unwrap();
            v.feed.input = text_input::multi(script::TEMPLATE, text_input::cap::FEED_EDITOR);
            v.feed.rules_status = script::status_line(v.feed.input.text()); v.feed.rules_test = None; v.feed.screen = Screen::Script(n); cx.notify();
        })))
        .child(self.sheet_row(t, "fs-import", "Import…".into(), "A rules .toml or script .rhai file".into(), false).on_click(cx.listener(|_v, _, _w, _cx| {
            _v.feed.picking = true;
            br::pick_document("feed-rules");
        })))
        .into_any_element()
    }

    fn feed_open_script(&mut self, n: String) {
        let src = self.feed.prefs.scripts.get(&n).cloned().unwrap_or_default();
        self.feed.rules_status = script::status_line(&src); self.feed.rules_test = None; self.feed.input = text_input::multi(&src, text_input::cap::FEED_EDITOR); self.feed.screen = Screen::Script(n);
    }

    /// A rules file (or a Rhai script, told apart by `fn score`) picked through the document picker.
    pub(super) fn feed_rules_picked(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.contains("fn score") {
            let n = (1..).map(|i| format!("Imported script {i}")).find(|n| !self.feed.prefs.scripts.contains_key(n)).unwrap();
            self.feed.input = text_input::multi(text, text_input::cap::FEED_EDITOR);
            self.feed.rules_status = script::status_line(text); self.feed.rules_test = None;
            self.feed.screen = Screen::Script(n);
            cx.notify();
            return;
        }
        let n = (1..).map(|i| format!("Imported {i}")).find(|n| !self.feed.prefs.rules.contains_key(n)).unwrap();
        self.feed.input = text_input::multi(text, text_input::cap::FEED_EDITOR);
        self.feed.rules_status = rules::status_line(text);
        self.feed.screen = Screen::Rules(n);
        cx.notify();
    }

    fn feed_sheet_weights(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let w = self.feed.prefs.weights.clone();
        type Get = fn(&Weights) -> f64;
        type Set = fn(&mut Weights, f64);
        let sliders: [(&str, &str, &str, Get, Set, f64); 6] = [
            ("Recency", "old's fine", "fresh only", |w| w.recency, |w, x| w.recency = x, 2.0),
            ("Read ratio", "ignore", "what I finish", |w| w.read_ratio, |w, x| w.read_ratio = x, 2.0),
            ("Tag affinity", "ignore", "my tags rule", |w| w.tags, |w, x| w.tags = x, 2.0),
            ("Feed priority", "ignore", "priority feeds", |w| w.priority, |w, x| w.priority = x, 2.0),
            ("Mix it up", "allow runs", "max 3 in a row", |w| w.diversity, |w, x| w.diversity = x, 2.0),
            ("Wildcard", "0 %", "30 %", |w| w.exploration, |w, x| w.exploration = x, 0.3),
        ];
        let mut d = div().flex().flex_col().gap_2().child(self.sheet_title(t, "For you", "Weights · changes hit live"));
        for (i, (name, lo, hi, get, set, max)) in sliders.into_iter().enumerate() {
            let val = get(&w);
            let frac = (val / max).clamp(0.0, 1.0) as f32;
            let label = if name == "Wildcard" { format!("{:.0} %", val * 100.0) } else { format!("{val:.1}") };
            let steps = 10.0;
            let ax_slider = self.a11y.mark(format!("fw-track/{i}"), tang_core::a11y::Role::View, format!("{name}, {label}, slider from {lo} to {hi}"), tang_core::a11y::flag::CLICKABLE);
            d = d.child(div().px_5().flex().flex_col().gap_1()
                .child(div().flex().child(rt(Type::H4, c(t.text()), name).flex_1()).child(dm(Type::Details, c(t.accent()), label)))
                .child(div().id(("fw-track", i)).h(px(24.0)).relative().children(ax_slider).flex().items_center()
                    .child(div().h(px(4.0)).w_full().rounded(px(2.0)).bg(c(popup::muted(t))))
                    .child(div().absolute().left(gpui::relative(frac)).ml(px(-10.0)).size(px(20.0)).rounded(px(10.0)).bg(c(t.accent())).border_2().border_color(c(t.text())))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                        let width: f32 = w.viewport_size().width.into();
                        let x = ((f32::from(e.position.x) - 20.0) / (width - 40.0)).clamp(0.0, 1.0);
                        set(&mut v.feed.prefs.weights, ((x * steps).round() / steps) as f64 * max);
                        v.feed_save_prefs(); v.feed_rerank(); cx.notify();
                    }))
                    .on_mouse_move(cx.listener(move |v, e: &gpui::MouseMoveEvent, w, cx| {
                        if e.pressed_button != Some(MouseButton::Left) { return }
                        let width: f32 = w.viewport_size().width.into();
                        let x = ((f32::from(e.position.x) - 20.0) / (width - 40.0)).clamp(0.0, 1.0);
                        set(&mut v.feed.prefs.weights, ((x * steps).round() / steps) as f64 * max);
                        v.feed_rerank(); cx.notify();
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|v, _: &gpui::MouseUpEvent, _w, _cx| v.feed_save_prefs())))
                .child(div().flex().child(dm(Type::Label, c(t.text_dim()), lo).flex_1()).child(dm(Type::Label, c(t.text_dim()), hi))));
        }
        d = d.child(div().px_5().pt_2().child(dm(Type::Details, c(t.text_dim()), "SNEAK PEEK · top of your feed")));
        let prev = if self.feed.prefs.algorithm == Algorithm::ForYou { self.feed.ranked.clone() } else {
            let subs = self.feed_subs(); let p = &self.feed.prefs;
            let ctx = Ctx { now: now_s(), subs: &subs, tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: (now_s() / 3600) as u64, tag_filter: None };
            match rank::rank(&self.feed.entries, &Algorithm::ForYou, &ctx, None) { Output::List(v) => v, _ => vec![] }
        };
        for (i, r) in prev.iter().take(3).enumerate() {
            d = d.child(div().px_5().flex().gap_2().child(dm(Type::Details, c(t.accent()), format!("{}", i + 1))).child(rt(Type::H4, c(t.text()), r.entry.item.title.clone()).line_clamp(1)));
        }
        d.child(self.sheet_button(t, "fw-reset", "Reset to defaults".into()).on_click(cx.listener(|v, _, _w, cx| { v.feed.prefs.weights = Weights::default(); v.feed_save_prefs(); v.feed_rerank(); cx.notify(); })))
            .into_any_element()
    }

    /// Line-numbered editor shared by rules and scripts; the status line's
    /// error line is marked. The text is the shared multi-line field (mono,
    /// unwrapped, so numbers line up with its lines).
    fn feed_code_view(&self, t: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let src = self.feed.input.text();
        let bad = self.feed.rules_status.strip_prefix("line ").and_then(|r| r.split(':').next()).and_then(|n| n.parse::<usize>().ok());
        let total = src.split('\n').count();
        let mut nums = div().flex().flex_col().flex_none();
        for i in 0..total {
            let num = if bad == Some(i + 1) { t.danger() } else { t.text_dim() };
            nums = nums.child(dm(Type::Details, c(num), format!("{:>2}", i + 1)));
        }
        let style = tang_ui::text_field::TextFieldStyle::from_theme(t).mono(true);
        let text = div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().ty(Type::Details).text_color(c(t.text()))
            .child(self.text_field_el("feed-editor-field", FocusedField::Feed(Field::Rules), &style, "", cx));
        // The danger border (and its one shake) waits for blur/Save; the status
        // line below stays live while typing, so the border doesn't flash per key.
        let focused = self.feed.focus == Some(Field::Rules);
        let err = !focused && !self.feed.rules_status.is_empty() && !self.feed.rules_status.starts_with('✓');
        self.boxed_field(t, 0xFEED_F0, focused, err, if focused { self.key_wave(FocusedField::Feed(Field::Rules)) } else { None }).mx_5().p_3().flex().gap_2()
            .child(nums).child(text)
    }

    /// Settings › The Lowdown › Ranking script: the Feed page's script sheet, editing
    /// `files/lowdown-script.rhai` (the default script when there is none).
    pub(crate) fn feed_open_lowdown_script(&mut self) -> bool {
        let Some(id) = self.pager_state().0.into_iter().find(|(_, k)| *k == tang_core::pager::PageKind::Feed).map(|(id, _)| id) else { return false };
        let src = std::fs::read_to_string(actions::files_dir().join(tang_core::lowdown_script::SCRIPT_FILE)).unwrap_or_else(|_| tang_core::lowdown_script::DEFAULT_SCRIPT.to_owned());
        self.feed.input = text_input::multi(&src, text_input::cap::FEED_EDITOR);
        self.feed.rules_status = tang_core::lowdown_script::status_line(&src);
        self.feed.rules_test = None;
        self.feed.screen = Screen::LowdownScript;
        self.go_page_animated(&id);
        true
    }

    fn feed_sheet_lowdown_script(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        use tang_core::lowdown_script as ls;
        let ok = self.feed.rules_status.starts_with('✓');
        let ax_edit = self.a11y.mark("fsc-edit/lowdown", tang_core::a11y::Role::Button, "Edit the Lowdown's ranking script", tang_core::a11y::flag::CLICKABLE);
        div().flex().flex_col().gap_2()
            .child(self.sheet_title(t, "Lowdown ranking script", "Rhai · fn score(item, hour) → number, or () to hide. No network, no files, no clock but hour. 20,000 ops per item."))
            .child(self.feed_code_view(t, cx).id("lsc-editor").relative().children(ax_edit).on_click(cx.listener(|v, _, _w, cx| { let cur = v.feed.input.text().to_string(); v.feed_focus(Field::Rules, cur); cx.notify(); })))
            .child(div().px_5().child(dm(Type::Details, c(if ok { t.accent() } else { t.danger() }), self.feed.rules_status.clone())))
            .children(self.feed.rules_test.clone().map(|s| tang_ui::inset_card(t).mx_5().p_3().child(dm(Type::Details, c(t.text()), s))))
            .child(div().flex()
                .child(self.sheet_button(t, "lsc-test", "Test on today".into()).flex_1().on_click(cx.listener(|v, _, _w, cx| {
                    v.feed.rules_test = Some(match v.lowdown_rank_preview(v.feed.input.text()) {
                        None => "No Lowdown to test on yet.".into(),
                        Some(Err(e)) => format!("Went bang: {e}\nThe Lowdown would use the built-in table."),
                        Some(Ok(lines)) => lines,
                    });
                    cx.notify();
                })))
                .child(self.sheet_button(t, "lsc-reset", "Reset".into()).flex_1().on_click(cx.listener(|v, _, _w, cx| {
                    v.feed.input = text_input::multi(ls::DEFAULT_SCRIPT, text_input::cap::FEED_EDITOR);
                    v.feed.rules_status = ls::status_line(ls::DEFAULT_SCRIPT);
                    v.feed.rules_test = None;
                    cx.notify();
                }))))
            .child(self.sheet_button(t, "lsc-use", "Use script".into()).on_click(cx.listener(|v, _, _w, cx| {
                let src = v.feed.input.text().to_string();
                if ls::status_line(&src).starts_with('✓') {
                    let path = actions::files_dir().join(ls::SCRIPT_FILE);
                    // The default script is the built-in table: no file, so table changes reach it.
                    if src.trim() == ls::DEFAULT_SCRIPT.trim() { let _ = std::fs::remove_file(&path); } else { let _ = std::fs::write(&path, &src); }
                    if v.feed.focus.take().is_some() { v.blur_field(); }
                    v.feed.screen = Screen::List;
                    v.refresh_lowdown();
                }
                cx.notify();
            })))
            .into_any_element()
    }

    fn feed_sheet_script(&mut self, t: &Theme, name: String, cx: &mut Context<Self>) -> AnyElement {
        let ok = self.feed.rules_status.starts_with('✓');
        // 3.7: the code mirror is the sheet's main clickable — it speaks what tapping it opens.
        let ax_edit = self.a11y.mark(format!("fsc-edit/{name}"), tang_core::a11y::Role::Button, format!("Edit script for {name}"), tang_core::a11y::flag::CLICKABLE);
        let (n2, n3) = (name.clone(), name.clone());
        div().flex().flex_col().gap_2()
            .child(self.sheet_title(t, &name, "Rhai · fn score(a, me) → number, or () to hide. No network, no files, no clock but hour(). 50,000 ops per article."))
            .child(self.feed_code_view(t, cx).id("fsc-editor").relative().children(ax_edit).on_click(cx.listener(|v, _, _w, cx| { let cur = v.feed.input.text().to_string(); v.feed_focus(Field::Rules, cur); cx.notify(); })))
            .child(div().px_5().child(dm(Type::Details, c(if ok { t.accent() } else { t.danger() }), self.feed.rules_status.clone())))
            .children(self.feed.rules_test.clone().map(|s| tang_ui::inset_card(t).mx_5().p_3().child(dm(Type::Details, c(t.text()), s))))
            .child(div().flex()
                .child(self.sheet_button(t, "fsc-test", "Test on top article".into()).flex_1().on_click(cx.listener(|v, _, _w, cx| {
                    let target = v.feed.ranked.first().map(|r| r.entry.clone()).or_else(|| v.feed.entries.first().cloned());
                    v.feed.rules_test = Some(match target {
                        None => "No articles to test on yet.".into(),
                        Some(e) => {
                            let subs = v.feed_subs(); let p = &v.feed.prefs;
                            let ctx = Ctx { now: now_s(), subs: &subs, tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: 0, tag_filter: None };
                            match Script::compile(v.feed.input.text(), local_hour()).and_then(|sc| sc.trial(&e, &v.feed.entries, &ctx)) {
                                Ok(tr) => format!("“{}”\nscore {} · {:.2} ms · {} / {} ops", e.item.title,
                                    tr.score.map_or("() → hidden".into(), |s| format!("{s:.3}")), tr.time.as_secs_f64() * 1000.0, tr.ops, script::MAX_OPS),
                                Err(err) => err.to_string(),
                            }
                        }
                    });
                    cx.notify();
                })))
                .child(self.sheet_button(t, "fsc-run", "Run on feed".into()).flex_1().on_click(cx.listener(|v, _, _w, cx| {
                    let subs = v.feed_subs(); let p = &v.feed.prefs;
                    let ctx = Ctx { now: now_s(), subs: &subs, tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: 0, tag_filter: None };
                    v.feed.rules_test = Some(match Script::compile(v.feed.input.text(), local_hour()) {
                        Err(e) => e.to_string(),
                        Ok(sc) => { let r = sc.rank(&v.feed.entries, &ctx);
                            match r.fallback {
                                Some(e) => format!("Went bang: {e}\nThe feed would fall back to For you."),
                                None => format!("Whole feed: {} articles in {:.0} ms · max {} / {} ops\nTop: {}", r.ranked.len(), r.time.as_secs_f64() * 1000.0, r.max_ops, script::MAX_OPS,
                                    r.ranked.first().map_or("—".into(), |x| x.entry.item.title.clone())),
                            } }
                    });
                    cx.notify();
                }))))
            .child(self.sheet_button(t, "fsc-use", "Use script".into()).on_click(cx.listener(move |v, _, _w, cx| {
                if Script::compile(v.feed.input.text(), local_hour()).is_ok() {
                    v.feed.prefs.scripts.insert(n2.clone(), v.feed.input.text().to_string());
                    v.feed.prefs.algorithm = Algorithm::Script(n2.clone());
                    v.feed_save_prefs(); v.feed_rerank();
                    if v.feed.focus.take().is_some() { v.blur_field(); }
                    v.feed.screen = Screen::List;
                }
                cx.notify();
            })))
            .child(self.sheet_row(t, "fsc-share", "Share as a file".into(), String::new(), false).on_click(cx.listener(move |v, _, _w, _cx| { br::share_text(&format!("{n3}.rhai"), v.feed.input.text()); })))
            .into_any_element()
    }

    fn feed_sheet_rules(&mut self, t: &Theme, name: String, cx: &mut Context<Self>) -> AnyElement {
        let n_lines = self.feed.input.text().lines().count().max(1);
        let lines = self.feed_code_view(t, cx);
        // 3.7: the code mirror is the sheet's main clickable — it speaks what tapping it opens.
        let ax_edit = self.a11y.mark(format!("fr-edit/{name}"), tang_core::a11y::Role::Button, format!("Edit rules for {name}"), tang_core::a11y::flag::CLICKABLE);
        let ok = self.feed.rules_status.starts_with('✓');
        let n2 = name.clone();
        div().flex().flex_col().gap_2()
            .child(self.sheet_title(t, &name, "TOML, applied top to bottom. if = { tag | source | age_lt | read_ratio_feed_gt } → add | mul | hide"))
            .child(lines.id("fr-editor").relative().children(ax_edit).on_click(cx.listener(move |v, _, _w, cx| { let cur = v.feed.input.text().to_string(); v.feed_focus(Field::Rules, cur); cx.notify(); })))
            .child(div().px_5().child(dm(Type::Details, c(if ok { t.accent() } else { t.danger() }), self.feed.rules_status.clone())))
            .children({
                // D5 (P4 + P5): the rules test result grows in and rolls when re-run.
                let lv = self.tog(178, 0, self.feed.rules_test.is_some()).clamp(0.0, 1.0);
                if let Some(s) = &self.feed.rules_test { *self.feed.rules_test_last.borrow_mut() = s.clone(); }
                let s = self.feed.rules_test_last.borrow().clone();
                (lv > 0.0).then(|| div().px_5().max_h(px(96.0 * lv)).overflow_hidden().opacity(lv).ty(Type::Details).text_color(c(t.text())).child(self.rolled(179, 0, &s)))
            })
            .child(div().px_5().child(dm(Type::Label, c(t.text_dim()), format!("{n_lines} lines"))))
            .child(div().flex().child(self.sheet_button(t, "fr-test", "Test on feed".into()).flex_1().on_click(cx.listener(|v, _, _w, cx| {
                match RuleSet::parse(v.feed.input.text()) {
                    Ok(rs) => {
                        let subs = v.feed_subs(); let p = &v.feed.prefs;
                        let ctx = Ctx { now: now_s(), subs: &subs, tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: 0, tag_filter: None };
                        v.feed.rules_test = Some(rs.test(&v.feed.entries, &ctx).summary());
                    }
                    Err(e) => v.feed.rules_test = Some(e.to_string()),
                }
                cx.notify();
            })))
            .child(self.sheet_button(t, "fr-save", "Save".into()).flex_1().on_click(cx.listener(move |v, _, _w, cx| {
                if RuleSet::parse(v.feed.input.text()).is_ok() {
                    v.feed.prefs.rules.insert(n2.clone(), v.feed.input.text().to_string());
                    v.feed.prefs.algorithm = Algorithm::Rules(n2.clone());
                    v.feed_save_prefs(); v.feed_rerank();
                    if v.feed.focus.take().is_some() { v.blur_field(); }
                    v.feed.screen = Screen::List;
                }
                cx.notify();
            }))))
            .child(self.sheet_row(t, "fr-share", "Share as a file".into(), String::new(), false).on_click(cx.listener(move |v, _, _w, _cx| { br::share_text(&format!("{name}.toml"), v.feed.input.text()); })))
            .into_any_element()
    }

    fn feed_sheet_why(&mut self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(r) = self.feed.ranked.get(i).cloned() else { return div().into_any_element() };
        // Lists without scores (Latest…) still explain with the For-you terms.
        let why = r.why.clone().unwrap_or_else(|| {
            let subs = self.feed_subs(); let p = &self.feed.prefs;
            let ctx = Ctx { now: now_s(), subs: &subs, tag_weights: &p.tag_weights, weights: &p.weights, wpm: p.speed.wpm(), seed: 0, tag_filter: None };
            let terms = rank::terms(&r.entry, &ctx, &rank::feed_read_ratios(&self.feed.entries, p.speed.wpm()));
            let total = terms.iter().map(|x| x.value).sum();
            rank::Why { terms, total, rank: i + 1 }
        });
        let max = why.terms.iter().map(|x| x.value.abs()).fold(0.01, f64::max);
        let mut d = div().flex().flex_col().gap_2()
            .child(self.sheet_title(t, "Why this is in your feed", &format!("#{} · score {:.2} · {}", why.rank, why.total, self.feed.prefs.algorithm.label())))
            .child(div().px_5().child(rt(Type::H4, c(t.text()), r.entry.item.title.clone()).line_clamp(2)));
        for (k, term) in why.terms.iter().enumerate() {
            let neg = term.value < 0.0;
            let frac = (term.value.abs() / max) as f32;
            d = d.child(div().id(("fy-term", k)).px_5().flex().flex_col().gap_1()
                .child(div().flex().child(rt(Type::H4, c(t.text()), term.name).flex_1()).child(dm(Type::Details, c(if neg { t.danger() } else { t.accent() }), format!("{:+.2}", if term.value.abs() < 0.005 { 0.0 } else { term.value }))))
                .child(div().h(px(6.0)).w_full().rounded(px(3.0)).bg(c(popup::muted(t))).child(div().h_full().w(gpui::relative(frac)).rounded(px(3.0)).bg(c(if neg { t.danger() } else { t.accent() }))))
                .child(dm(Type::Details, c(t.text_dim()), term.reason.clone())));
        }
        d.child(self.sheet_row(t, "fy-less", "Hide this and show fewer like it".into(), "Lowers the weight of its tags by one".into(), false).on_click(cx.listener(move |v, _, _w, cx| { v.feed_less_like(i, cx); cx.notify(); })))
            .child(self.sheet_row(t, "fy-tags", "Edit tags".into(), String::new(), false).on_click(cx.listener(move |v, _, _w, cx| { v.feed_tag_suggestions(i); v.feed.screen = Screen::Tags(i); cx.notify(); })))
            .into_any_element()
    }

    fn feed_sheet_tags(&mut self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(r) = self.feed.ranked.get(i).cloned() else { return div().into_any_element() };
        let e = r.entry.clone();
        let wpm = self.feed.prefs.speed.wpm();
        let expected = e.item.words as f64 / wpm * 60.0;
        let progress = match tang_feed::signals::read_ratio(e.read_secs, e.item.words, wpm) {
            Some(rr) => format!("read {} of ~{} · read ratio {rr:.2}", mmss(e.read_secs), mmss(expected)),
            None => "too short for a read ratio".into(),
        };
        // D5 (P10): a tag chip's fill tweens when it is toggled.
        let pill = |id: (&'static str, usize), label: String, filled: bool| {
            let f = self.tog(174, super::tkey(&label), filled).clamp(0.0, 1.0);
            div().id(id).h(px(32.0)).px_3().rounded(px(16.0)).map(|d| if tang_ui::skin::on() { d.relative().child(tang_ui::skin::piece(16.0, if f > 0.5 { tang_ui::skin::Kind::Well } else { tang_ui::skin::Kind::Raised })) } else { d.border_2().border_color(c(if f > 0.5 { t.accent() } else { t.text() })).bg(tang_ui::enter::fade(c(t.accent()), f)) }).flex().items_center().gap_1().child(dm(Type::Details, c(if f > 0.5 { if tang_ui::skin::on() { t.accent() } else { t.bg() } } else { t.text() }), label))
        };
        let mut yours = div().px_5().flex().flex_wrap().gap_1();
        for (k, tg) in e.user_tags.iter().enumerate() {
            let tg2 = tg.clone();
            // 3.7: the pill's ✕ is an icon-only button — it speaks what it removes.
            let ax_rm = self.a11y.mark(format!("ft-remove/{tg}"), tang_core::a11y::Role::Button, format!("Remove the {tg} tag"), tang_core::a11y::flag::CLICKABLE);
            yours = yours.child(pill(("ft-yours", k), tg.clone(), true).child(rec_glyph(RecGlyph::Close, c(if tang_ui::skin::on() { t.accent() } else { t.bg() }), 12.0)).on_click(cx.listener(move |v, _, _w, cx| {
                if let Some(x) = v.feed.ranked.get(i).map(|r| r.entry.clone()) { let u: Vec<String> = x.user_tags.into_iter().filter(|t| *t != tg2).collect(); v.feed_save_tags(i, u, x.rejected_tags, cx); }
                cx.notify();
            })).relative().children(ax_rm));
        }
        let mut feed = div().px_5().flex().flex_wrap().gap_1();
        for (k, tg) in e.item.categories.iter().enumerate() { feed = feed.child(pill(("ft-feed", k), tg.clone(), false)) }
        let mut sugg = div().px_5().flex().flex_wrap().gap_2();
        for (k, tg) in self.feed.suggestions.clone().into_iter().enumerate() {
            let (a, b) = (tg.clone(), tg.clone());
            // 3.7: the suggested-tag ✓/✕ discs speak their action and the tag.
            let ax_keep = self.a11y.mark(format!("ft-keep/{tg}"), tang_core::a11y::Role::Button, format!("Keep the {tg} tag"), tang_core::a11y::flag::CLICKABLE);
            let ax_drop = self.a11y.mark(format!("ft-drop/{tg}"), tang_core::a11y::Role::Button, format!("Drop the {tg} tag"), tang_core::a11y::flag::CLICKABLE);
            sugg = sugg.child(div().flex().items_center().gap_1().child(dm(Type::Details, c(t.text()), tg.clone()))
                .child(div().id(("ft-keep", k)).relative().children(ax_keep).size(px(24.0)).rounded(px(12.0)).border_2().border_color(c(t.text())).flex().items_center().justify_center().child(rec_glyph(RecGlyph::Check, c(t.text()), 16.0))
                    .on_click(cx.listener(move |v, _, _w, cx| { if let Some(x) = v.feed.ranked.get(i).map(|r| r.entry.clone()) { let mut u = x.user_tags; u.push(a.clone()); v.feed_save_tags(i, u, x.rejected_tags, cx); } cx.notify(); })))
                .child(div().id(("ft-drop", k)).relative().children(ax_drop).size(px(24.0)).rounded(px(12.0)).border_2().border_color(c(t.text())).flex().items_center().justify_center().child(rec_glyph(RecGlyph::Close, c(t.text()), 16.0))
                    .on_click(cx.listener(move |v, _, _w, cx| { if let Some(x) = v.feed.ranked.get(i).map(|r| r.entry.clone()) { let mut rj = x.rejected_tags; rj.push(b.clone()); v.feed_save_tags(i, x.user_tags, rj, cx); } cx.notify(); }))));
        }
        div().flex().flex_col().gap_2()
            .child(self.sheet_title(t, "Tags", &e.item.title))
            .child(div().px_5().child(dm(Type::Details, c(t.text_dim()), "YOURS"))).child(yours)
            .child(div().px_5().child(dm(Type::Details, c(t.text_dim()), "FROM THE FEED"))).child(feed)
            .child(div().px_5().child(dm(Type::Details, c(t.text_dim()), "SUGGESTED"))).child(sugg)
            .child(self.field(t, "ft-add", Field::NewTag, "+ add a tag…", String::new(), cx).on_click(cx.listener(|v, _, _w, cx| { v.feed_focus(Field::NewTag, String::new()); cx.notify(); })))
            .child(div().px_5().child(dm(Type::Details, c(t.text_dim()), progress)))
            .child(self.sheet_row(t, "ft-your", "Your tags".into(), "Weights −3 … +3".into(), false).on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::YourTags; cx.notify(); })))
            .into_any_element()
    }

    fn feed_sheet_your_tags(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let subs = self.feed_subs();
        let counts = tags::counts(&self.feed.entries, |u| subs.iter().find(|s| s.url == u).map(|s| s.tags.clone()).unwrap_or_default());
        let mut names: Vec<String> = counts.keys().cloned().collect();
        for k in self.feed.prefs.tag_weights.0.keys() { if !names.contains(k) { names.push(k.clone()) } }
        names.sort_by(|a, b| self.feed.prefs.tag_weights.get(b).abs().cmp(&self.feed.prefs.tag_weights.get(a).abs()).then(counts.get(b).cmp(&counts.get(a))));
        let mut d = div().flex().flex_col().gap_1().child(self.sheet_title(t, "Your tags", "How hard each hangs in For you, rules and scripts"));
        for (k, tg) in names.into_iter().take(60).enumerate() {
            let w = self.feed.prefs.tag_weights.get(&tg);
            let col = if w > 0 { t.accent() } else if w < 0 { t.danger() } else { t.text_dim() };
            let (a, b) = (tg.clone(), tg.clone());
            let ax_minus = self.a11y.mark(format!("fyt-minus/{tg}"), tang_core::a11y::Role::Button, format!("Lower {tg}, now {w:+}"), tang_core::a11y::flag::CLICKABLE);
            let ax_plus = self.a11y.mark(format!("fyt-plus/{tg}"), tang_core::a11y::Role::Button, format!("Raise {tg}, now {w:+}"), tang_core::a11y::flag::CLICKABLE);
            let step = |id: (&'static str, usize), g: &'static str| div().id(id).size(px(32.0)).rounded(px(16.0)).border_2().border_color(c(t.text())).flex().items_center().justify_center().child(dm(Type::P, c(t.text()), g));
            d = d.child(div().px_5().h(px(48.0)).flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().flex().flex_col().child(rt(Type::H4, c(t.text()), tg.clone())).child(dm(Type::Details, c(t.text_dim()), format!("{} articles", counts.get(&tg).copied().unwrap_or(0)))))
                .child(step(("fyt-minus", k), "−").relative().children(ax_minus).on_click(cx.listener(move |v, _, _w, cx| { v.feed.prefs.tag_weights.step(&a, -1); v.feed_save_prefs(); v.feed_rerank(); cx.notify(); })))
                .child(div().w(px(24.0)).flex().justify_center().child(dm(Type::P, c(col), format!("{w:+}"))))
                .child(step(("fyt-plus", k), "+").relative().children(ax_plus).on_click(cx.listener(move |v, _, _w, cx| { v.feed.prefs.tag_weights.step(&b, 1); v.feed_save_prefs(); v.feed_rerank(); cx.notify(); }))));
        }
        d.into_any_element()
    }

    fn feed_sheet_settings(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let sp = &self.feed.prefs.speed;
        let speed = if sp.learned() { format!("{:.0} wpm · learned from {} articles", sp.wpm(), sp.samples.len()) } else { format!("{:.0} wpm · a common average, not measured for you yet", sp.wpm()) };
        let mr = self.feed.prefs.mark_read_on_scroll;
        div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, "Feed settings", "Stored on this phone only."))
            .child(self.sheet_row(t, "fst-scroll", "Mark read on scroll past".into(), String::new(), false).child(self.toggle_view("feed-mark-read", mr))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.prefs.mark_read_on_scroll = !v.feed.prefs.mark_read_on_scroll; v.feed_save_prefs(); cx.notify(); })))
            .child(self.sheet_row(t, "fst-images", "Load images on mobile data".into(), if self.feed.prefs.images_on_data { "On: card and article images load by themselves".into() } else { "Off: tap each image to load it".into() }, false)
                .child(self.toggle_view("feed-images-data", self.feed.prefs.images_on_data))
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.prefs.images_on_data = !v.feed.prefs.images_on_data; v.feed_save_prefs(); cx.notify(); })))
            .child(self.sheet_row(t, "fst-density", "Card size".into(), match self.feed.density_next.unwrap_or(self.feed.prefs.density) {
                    Density::Big => "Large · big photos".into(),
                    Density::Compact => "Compact · small thumbnails".into(),
                }, false)
                .on_click(cx.listener(|v, _, _w, cx| {
                    // Applied in feed_list once the list has faded out (no jump).
                    let cur = v.feed.density_next.unwrap_or(v.feed.prefs.density);
                    let next = match cur { Density::Big => Density::Compact, Density::Compact => Density::Big };
                    v.feed.density_next = (next != v.feed.prefs.density).then_some(next);
                    cx.notify();
                })))
            .child(self.sheet_row(t, "fst-reading", "Reading".into(), "Font, size, spacing and theme".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Reading; cx.notify(); })))
            .child(self.sheet_row(t, "fst-speed", "Reading speed".into(), speed, false))
            .child(self.sheet_row(t, "fst-reset", "Reset reading speed".into(), "Back to 230 wpm".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.prefs.speed.reset(); v.feed_save_prefs(); cx.notify(); })))
            .child(self.sheet_row(t, "fst-smart", "Smart topics".into(), if self.feed_smart_on() { "On · topics and More like this".into() } else { "Off · opt-in model download".into() }, false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_smart_open(cx); cx.notify(); })))
            .child(self.sheet_row(t, "fst-read-aloud", "Read aloud".into(), self.feed_speak_settings_sub(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_speak_settings_open(cx); cx.notify(); })))
            .child(self.sheet_row(t, "fst-tags", "Your tags".into(), "Weights −3 … +3".into(), false).on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::YourTags; cx.notify(); })))
            .child(self.sheet_row(t, "fst-clear", "Clear articles".into(), "Deletes stored articles; feeds fetch fresh ones".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::ConfirmReset(Reset::Articles); cx.notify(); })))
            .child(self.sheet_row(t, "fst-unlearn", "Reset what Tang learned".into(), "Forgets learned weights, tags and reading speed".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::ConfirmReset(Reset::Learning); cx.notify(); })))
            .child(self.sheet_row(t, "fst-start-over", "Reset the Feed completely".into(), "Deletes feeds, articles, learning and Smart topics".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::ConfirmReset(Reset::StartOver); cx.notify(); })))
            .child(self.sheet_row(t, "fst-off", "Turn the feed page off".into(), "Feed slots are skipped; nothing runs in the background".into(), false)
                .on_click(cx.listener(|v, _, _w, cx| { v.feed_set_enabled(false); cx.notify(); })))
            .into_any_element()
    }
}

impl LauncherView {
    /// Reading sheet: a live sample in the chosen face / theme / size, then the choices.
    /// The sheet itself stays in Tang chrome; only the sample takes the reading theme.
    fn feed_sheet_reading(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (alpha, swapping) = self.feed_read_swap();
        let face = self.feed_read_face(cx);
        let (k, fading) = self.feed_read_colors(t);
        let fading = fading || swapping;
        // Rows show the choice being swapped to, not the one fading out.
        let rd = match self.feed.read_swap { Some((_, Some(n))) => n, _ => self.feed.prefs.reading };
        let cur = self.feed.prefs.reading;
        let sz = cur.size_dp();
        let sample = div().id("frd-sample").mx_5().mb_2().p_4().rounded(px(16.0)).border_2().border_color(c(t.text())).bg(c(k.bg)).flex().flex_col().gap_1()
            .child(div().opacity(alpha).flex().flex_col().gap_1()
                .child(read_heading(face, sz * 1.25, Type::H4, c(k.text), "Read your way"))
                .child(read_text(face, sz, cur.line_height(), false, c(k.text), "The quick feed went bang; the lazy reader sprang."))
                .child(read_text(face, sz * 0.8, 1.4, false, c(k.link), "A link that rang")))
            // motion: static (invisible frame driver while the reading theme cross-fades)
            .children(fading.then(fade_frame));
        let head = |s: &'static str| div().px_5().pt_3().pb_1().child(dm(Type::Label, c(t.text_dim()), s));
        let mark = |on: bool, s: &str| format!("{} {s}", if on { '\u{3}' } else { '\u{4}' });
        let mut col = div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, "Read your way, gang", "Only the reader changes; the launcher keeps its tang."))
            .child(sample)
            .child(head("Page tang"));
        for (th, label) in [(ReadTheme::Wallpaper, "Wallpaper"), (ReadTheme::Paper, "Paper"), (ReadTheme::Sepia, "Sepia"), (ReadTheme::Dusk, "Dusk"), (ReadTheme::Night, "Night")] {
            col = col.child(self.sheet_row(t, ("frd-theme", th as usize), mark(rd.theme == th, label), String::new(), false)
                .on_click(cx.listener(move |v, _, _w, cx| { let t = v.themes.active().clone(); v.feed_set_read_theme(th, &t); cx.notify(); })));
        }
        col = col.child(head("Letter gang"));
        for (f, label, sub) in [
            (ReadFont::Tang, "Tang mono", "DM Mono, the house twang"),
            (ReadFont::Serif, "Serif swang", "Literata, built for long reads"),
            (ReadFont::Sans, "Sans sprang", "Inter, clean screen slang"),
            (ReadFont::Hyperlegible, "Hyperlegible, clear as a clang", "Atkinson: b d p q never tangle"),
            (ReadFont::Dyslexic, "OpenDyslexic, no letter wrang", "Weighted bottoms keep letters hanging"),
        ] {
            col = col.child(self.sheet_row(t, ("frd-font", f as usize), mark(rd.font == f, label), sub.into(), false)
                .on_click(cx.listener(move |v, _, _w, cx| { let mut r = v.feed_reading_next(); r.font = f; v.feed_set_reading(r, cx); cx.notify(); })));
        }
        let step = |id: &'static str, glyph: &'static str| div().id(id).relative()
            .children(self.a11y.mark(id, tang_core::a11y::Role::Button, if glyph == "+" { tang_core::a11y::READ_SIZE_UP } else { tang_core::a11y::READ_SIZE_DOWN }, tang_core::a11y::flag::CLICKABLE))
            .size(px(40.0)).flex_none().rounded(px(20.0)).border_2().border_color(c(t.text())).flex().items_center().justify_center().child(rt(Type::H4, c(t.text()), glyph));
        col = col.child(self.sheet_row(t, "frd-size", "Size".into(), format!("{:.0} dp", rd.size_dp()), false)
            .child(div().flex().gap_2()
                .child(step("frd-size-down", "−").on_click(cx.listener(|v, _, _w, cx| { let mut r = v.feed_reading_next(); r.size = r.size.min(4).saturating_sub(1); v.feed_set_reading(r, cx); cx.notify(); })))
                .child(step("frd-size-up", "+").on_click(cx.listener(|v, _, _w, cx| { let mut r = v.feed_reading_next(); r.size = (r.size + 1).min(4); v.feed_set_reading(r, cx); cx.notify(); })))));
        col = col.child(head("Breathing room"));
        for (l, label) in [(Leading::Compact, "Compact"), (Leading::Normal, "Normal"), (Leading::Airy, "Airy")] {
            col = col.child(self.sheet_row(t, ("frd-lead", l as usize), mark(rd.leading == l, label), String::new(), false)
                .on_click(cx.listener(move |v, _, _w, cx| { let mut r = v.feed_reading_next(); r.leading = l; v.feed_set_reading(r, cx); cx.notify(); })));
        }
        col = col.child(head("Margins"));
        for (w, label) in [(Width::Narrow, "Narrow"), (Width::Normal, "Normal"), (Width::Wide, "Wide")] {
            col = col.child(self.sheet_row(t, ("frd-width", w as usize), mark(rd.width == w, label), String::new(), false)
                .on_click(cx.listener(move |v, _, _w, cx| { let mut r = v.feed_reading_next(); r.width = w; v.feed_set_reading(r, cx); cx.notify(); })));
        }
        col.into_any_element()
    }

    /// Reading prefs a new tap builds on: a swap still pending, else the live ones.
    fn feed_reading_next(&self) -> tang_feed::prefs::Reading {
        match self.feed.read_swap { Some((_, Some(n))) => n, _ => self.feed.prefs.reading }
    }

    fn feed_sheet_confirm_reset(&mut self, t: &Theme, r: Reset, cx: &mut Context<Self>) -> AnyElement {
        let (title, sub, go) = match r {
            Reset::Articles => ("Clear the gang?", "Articles, fetch state and smart vectors go bang. Feeds, settings and what you like hang on.", "Delete articles"),
            Reset::Learning => ("Forget my slang?", "Read dots, signals, tag weights, sort weights and reading speed go bang. Articles, feeds, sort, scripts and Smart topics hang on.", "Forget learning"),
            Reset::StartOver => ("Start the whole shebang over?", "Every feed, article, like, sort, script, rule, Smart topics model and cached image goes bang, like the feed never rang. The page itself hangs on.", "Reset feed"),
        };
        div().flex().flex_col().gap_1()
            .child(self.sheet_title(t, title, sub))
            .child(self.sheet_btn(t, tang_ui::button("frs-go", go).danger())
                .on_click(cx.listener(move |v, _, _w, cx| { match r { Reset::Articles => v.feed_clear_articles(cx), Reset::Learning => v.feed_reset_learning(cx), Reset::StartOver => v.feed_start_over(cx) } })))
            .child(self.sheet_btn(t, tang_ui::button("frs-cancel", "Cancel").outlined())
                .on_click(cx.listener(|v, _, _w, cx| { v.feed.screen = Screen::Settings; cx.notify(); })))
            .into_any_element()
    }

    /// Clear articles: off the UI thread under the engine lock; any in-flight reload is
    /// discarded (gen bump); a refresh in flight finishes, then a full one follows.
    fn feed_clear_articles(&mut self, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        self.feed.gen += 1;
        self.feed.screen = Screen::List;
        self.feed.entries.clear();
        self.feed.digest = None;
        // Nothing is fetched now: the old "rang in just now" would lie until the refetch lands.
        self.feed.clearing = true;
        self.feed.last_refreshed = None;
        self.feed_rerank();
        cx.notify();
        let task = cx.background_executor().spawn(async move { eng.lock().unwrap().store.clear_articles() });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Err(e) = r { log::error!("feed clear articles: {e}") }
                flog::event(&["reset", "articles"]);
                v.feed.clearing = false;
                v.feed_reload(cx);
                if v.feed.refreshing { v.feed.pending_refresh = true } else { v.feed_refresh(false, cx) }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reset learning: per-item signals and learned prefs back to defaults; config stays.
    fn feed_reset_learning(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &self.feed.eng {
            if let Err(e) = e.lock().unwrap().store.reset_signals() { log::error!("feed reset signals: {e}") }
        }
        for e in &mut self.feed.entries {
            e.read = false; e.opened = false; e.read_secs = 0.0; e.depth = 0.0; e.scrolled_past = false;
            e.shared = false; e.less_like = false; e.user_tags.clear(); e.rejected_tags.clear();
        }
        self.feed.gen += 1; // a reload in flight would bring the old read dots back
        self.feed.prefs.reset_learning();
        self.feed_save_prefs();
        self.feed_rerank();
        flog::event(&["reset", "learning"]);
        self.feed.screen = Screen::List;
        cx.notify();
    }
}

impl LauncherView {
    /// Start over (docs/design/feed-reset.md): the feed as if never used. Under the engine lock:
    /// subscriptions, every table (kv/prefs included) and the smart model go; then the image
    /// cache. In-memory state goes back to what a fresh `feed_engine` open yields, and
    /// `reschedule_jobs` re-reads the now-default prefs (smart off → SmartJob cancelled;
    /// FeedJob finds no feeds and does nothing). The feed page stays in the layout.
    fn feed_start_over(&mut self, cx: &mut Context<Self>) {
        let Some(eng) = self.feed.eng.clone() else { return };
        if self.feed.refreshing { self.feed.pending_start_over = true }
        self.feed_smart_forget();
        self.feed_speak_forget();
        self.feed.gen += 1;
        self.feed.screen = Screen::List;
        self.feed.prefs = Prefs::default();
        self.feed.entries.clear();
        self.feed.ranked.clear();
        self.feed.digest = None;
        self.feed.report = None;
        self.feed.last_refreshed = None;
        self.feed.status = None;
        self.feed.script_fallback = None;
        self.feed.tag = None;
        self.feed.article = None;
        self.feed.thumbs.clear();
        self.feed.thumb_fail.clear();
        self.feed.grown.clear();
        self.feed.preview_asked.clear();
        self.feed.suggestions.clear();
        *self.feed.subs_cache.borrow_mut() = None;
        cx.notify();
        let cache = self.feed.cache.clone();
        let task = cx.background_executor().spawn(async move {
            let r = eng.lock().unwrap().start_over().map_err(|e| e.to_string());
            let c = cache.map_or(Ok(()), |c| c.clear().map_err(|e| e.to_string()));
            r.and(c)
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                if let Err(e) = r { log::error!("feed start over: {e}") }
                flog::event(&["reset", "start-over"]);
                super::reschedule_jobs(&v.layout);
                v.feed_reload(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// Which card an item gets. Picked from the density and whether the item has
/// a thumbnail URL, never from load state, so a card's height is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardKind {
    /// Big pics, with a thumbnail: image band over the text.
    Photo,
    /// Big pics, no thumbnail: text only, no empty image area.
    Text,
    /// Compact, with a thumbnail: small side thumbnail.
    Thumb,
    /// Compact, no thumbnail: shorter, sized to two title lines.
    Line,
}

fn card_kind(d: Density, thumb: bool) -> CardKind {
    match (d, thumb) {
        (Density::Big, true) => CardKind::Photo,
        (Density::Big, false) => CardKind::Text,
        (Density::Compact, true) => CardKind::Thumb,
        (Density::Compact, false) => CardKind::Line,
    }
}

/// An item "has a photo" when its thumbnail URL is one we would fetch.
fn has_thumb(item: &tang_feed::Item) -> bool {
    item.thumbnail.as_deref().is_some_and(|u| u.starts_with("https://"))
}

/// Card height for `k` at font scale `s`.
fn card_h_at(k: CardKind, s: f32) -> f32 {
    match k {
        CardKind::Photo => hero_h_at(true, s),
        CardKind::Text => hero_h_at(false, s),
        CardKind::Thumb => compact_h_at(s),
        CardKind::Line => compact_text_h_at(s),
    }
}

/// Prefix sums: `tops[i]` is card `i`'s top, `tops[n]` the list end plus one
/// GAP (cards are separated by GAP), so `tops.len() == n + 1`.
fn card_tops(hs: impl IntoIterator<Item = f32>) -> Vec<f32> {
    let mut out = vec![0.0];
    let mut y = 0.0;
    for h in hs {
        y += h + GAP;
        out.push(y);
    }
    out
}

/// Cards `lo..hi` to build at scroll offset `off` over prefix sums `tops`
/// (binary search for the first card whose bottom is below `off`). `lo`
/// never passes `hi` (a top spacer past the last card grew the extent:
/// blank screens below).
/// Cards past a third of a screen (`view` tall; 0 = not laid out yet) below are left out.
fn window_range(off: f32, view: f32, tops: &[f32]) -> (usize, usize) {
    let n = tops.len().saturating_sub(1);
    let first = tops[1..].partition_point(|y| y - GAP <= off);
    let mut hi = (first + 10).min(n);
    if view > 0.0 { hi = hi.min(tops[..n].partition_point(|y| *y < off + view * 1.33)).max((first + 1).min(n)); }
    (first.saturating_sub(2).min(hi.saturating_sub(10)), hi)
}

/// Hero card height at font scale `s`: the image band stays fixed, the text
/// band (meta row + HERO_LINES H3 title lines) grows with rem. Text-only
/// cards drop the band (no empty image block).
fn hero_h_at(has_image: bool, s: f32) -> f32 {
    let text = |s: f32| meta_row(s) + HERO_LINES as f32 * 18.0 * s * TEXT_LINE;
    let h = HERO_H + (text(s) - text(1.0)).max(0.0);
    if has_image { h } else { h - HERO_IMG_H - 2.0 }
}

/// Compact card with no thumbnail: 12 dp top + meta row + 6 dp gap + two H4
/// title lines + 12 dp bottom (no blank tail under a short title).
fn compact_text_h_at(s: f32) -> f32 {
    12.0 + meta_row(s) + 6.0 + COMPACT_TEXT_LINES as f32 * 16.0 * s * TEXT_LINE + 12.0
}

/// Compact card height at font scale `s`: meta line + three H4 title lines grow
/// with rem (the thumbnail column is fixed and already shorter).

fn compact_h_at(s: f32) -> f32 {
    let text = |s: f32| meta_row(s) + COMPACT_LINES as f32 * 16.0 * s * TEXT_LINE;
    COMPACT_H + (text(s) - text(1.0)).max(0.0)
}

/// Header height at font scale `s`: the title row, status line and chip row
/// grow with rem; the menu card anchors under it.
fn header_h(s: f32) -> f32 {
    // Title row (H1 = 2 rem, never under the 32 dp buttons), status (Details),
    // chip row (P chip + its padding), each scaling only its text part.
    let text = |s: f32| (2.0 * 16.0 * s * TEXT_LINE).max(BTN) + 10.0 * s * TEXT_LINE + 2.0 * 16.0 * s;
    HEADER_H + (text(s) - text(1.0)).max(0.0)
}

fn mono() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn mmss(s: f64) -> String { format!("{}:{:02}", (s / 60.0) as u64, (s % 60.0) as u64) }

fn scroll_depth(h: &ScrollHandle) -> f64 {
    let max: f32 = h.max_offset().y.into();
    let off: f32 = (-f32::from(h.offset().y)).max(0.0);
    if max <= 1.0 { 1.0 } else { (off / max).clamp(0.0, 1.0) as f64 }
}

fn get_text(url: &str, kind: Kind) -> Result<String, String> {
    let req = Request::plain(url, kind);
    match HttpTransport::default().get(&req) {
        Outcome::Fresh { body, .. } => Ok(String::from_utf8_lossy(&body).into_owned()),
        Outcome::Status { code, .. } => Err(format!("HTTP {code}")),
        Outcome::Blocked => Err(tang_feed::fetch::BLOCKED_MSG.into()),
        Outcome::Failed(e) => Err(e),
        Outcome::NotModified => Err("not modified".into()),
    }
}

fn fetch_opml_all(urls: &[String]) -> Result<Vec<Subscription>, String> {
    let mut all: Vec<Subscription> = vec![];
    let mut err = None;
    for u in urls {
        match get_text(u, Kind::List).and_then(|x| opml::import(&x).map_err(|e| e.to_string())) {
            Ok(mut subs) => {
                // A per-category file without groups: the file name is the tag.
                let name = u.rsplit('/').next().unwrap_or("").trim_end_matches(".opml").replace("%20", " ").replace("%26", "&");
                for s in &mut subs { if s.tags.is_empty() && !name.is_empty() { s.tags.push(name.clone()) } }
                for s in subs { if !all.iter().any(|x| x.url == s.url) { all.push(s) } }
            }
            Err(e) => err = Some(e),
        }
    }
    if all.is_empty() { Err(err.unwrap_or_else(|| "empty list".into())) } else { Ok(all) }
}

/// Feed URL or site URL → candidate feeds with their first items. When the
/// address itself is down or has no feed, the site's `blog.` / `www.` hosts are
/// tried too (codinghorror.com 522s; blog.codinghorror.com has the feed).
fn discover_feeds(url: &str) -> Result<Vec<Candidate>, String> {
    let first = discover_feeds_at(url);
    if matches!(&first, Ok(v) if !v.is_empty()) { return first }
    // A bot challenge covers the whole site; its siblings only burn a minute.
    if matches!(&first, Err(e) if e == tang_feed::fetch::BLOCKED_MSG) { return first }
    for alt in discover::sibling_hosts(url) {
        if let Ok(v) = discover_feeds_at(&alt) { if !v.is_empty() { return Ok(v) } }
    }
    first
}

fn discover_feeds_at(url: &str) -> Result<Vec<Candidate>, String> {
    let preview = |u: &str| -> Result<(String, Vec<String>), String> {
        let body = get_text(u, Kind::Discover)?;
        let p = tang_feed::parse::parse(u, body.as_bytes()).map_err(|e| e.to_string())?;
        Ok((p.title, p.items.iter().take(3).map(|i| i.title.clone()).collect()))
    };
    let body = get_text(url, Kind::Discover)?;
    // The URL itself is a feed.
    if let Ok(p) = tang_feed::parse::parse(url, body.as_bytes()) {
        let title = if p.title.trim().is_empty() { host_of(url) } else { p.title };
        return Ok(vec![Candidate { found: Found { url: url.to_string(), title: Some(title) }, preview: p.items.iter().take(3).map(|i| i.title.clone()).collect(), error: None }]);
    }
    let mut found = discover::links_in_html(url, &body);
    if found.is_empty() {
        // No <link rel=alternate>: feed links in the body (RSS icons), then common
        // paths under the page and under the site root. Probed in parallel; the
        // first candidate in priority order that parses as a feed wins.
        let mut cands = discover::anchor_candidates(url, &body);
        let root = discover::root_of(url);
        for base in [url.to_string(), root.clone()] {
            for u in discover::common_candidates(&base) { if !cands.contains(&u) { cands.push(u) } }
        }
        if root.trim_end_matches('/') != url.trim_end_matches('/') {
            if let Ok(rb) = get_text(&root, Kind::Discover) { found = discover::links_in_html(&root, &rb) }
        }
        if found.is_empty() {
            let hit = std::thread::scope(|s| {
                let hs: Vec<_> = cands.iter().map(|u| s.spawn(|| preview(u).ok())).collect();
                hs.into_iter().zip(cands.iter()).find_map(|(h, u)| h.join().ok().flatten().map(|r| (u.clone(), r)))
            });
            if let Some((u, (title, pv))) = hit {
                return Ok(vec![Candidate { found: Found { url: u, title: Some(title).filter(|t| !t.is_empty()) }, preview: pv, error: None }]);
            }
        }
    }
    found.truncate(6);
    Ok(found.into_iter().map(|f| {
        if tang_feed::fetch::check_url(&f.url).is_err() {
            return Candidate { found: f, preview: vec![], error: Some("HTTP only — refused (Tang only fetches over HTTPS)".into()) };
        }
        match preview(&f.url) { Ok((title, p)) => { let mut f = f; if !title.is_empty() { f.title = Some(title) } Candidate { found: f, preview: p, error: None } } Err(e) => Candidate { found: f, preview: vec![], error: Some(e) } }
    }).collect())
}

/// Decoded and shrunk in `tang_feed::thumbs::decode` (desktop-tested); wrapped for GPUI here.
fn decode_thumb(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let (w, h, bgra) = thumbs::decode(bytes)?;
    let buf = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

/// Header status: busy (fetching wording) while a refresh runs, Clear the gang is wiping,
/// or a refetch is owed; otherwise the real last-success time.
fn header_status(now: i64, refreshing: bool, clearing: bool, pending_refresh: bool, last: Option<i64>) -> String {
    status_line(now, refreshing || clearing || pending_refresh, last)
}

#[cfg(test)]
mod header_status_tests {
    use super::header_status;

    #[test]
    fn clear_the_gang_never_claims_a_fresh_fetch() {
        let fetching = header_status(100, true, false, false, None);
        // Wiping, or waiting on the owed refetch: fetching, even with a just-now timestamp lying around.
        assert_eq!(header_status(100, false, true, false, Some(95)), fetching);
        assert_eq!(header_status(100, false, false, true, Some(95)), fetching);
        // Refetch landed: the real time.
        assert_eq!(header_status(100, false, false, false, Some(95)), "rang in just now");
        assert_eq!(header_status(100, false, false, false, None), "ain't rang yet");
    }
}

#[cfg(test)]
mod rem_tests {
    use super::*;

    #[test]
    fn cards_and_header_grow_with_font_scale() {
        // Font scale 1 keeps the design numbers.
        assert_eq!(compact_h_at(1.0), COMPACT_H);
        assert_eq!(hero_h_at(true, 1.0), HERO_H);
        assert_eq!(header_h(1.0), HEADER_H);
        // At 2.0 the compact card holds its padding, meta and 3 H4 lines.
        assert!(compact_h_at(2.0) >= 12.0 + 10.0 * 2.0 * 1.25 + 6.0 + 3.0 * 32.0 * 1.25);
        assert!(hero_h_at(false, 2.0) > hero_h_at(false, 1.0));
        assert!(header_h(2.0) > HEADER_H);
    }

    #[test]
    fn window_never_starts_past_its_end() {
        for n in [0usize, 1, 5, 30] {
            let tops = card_tops((0..n).map(|i| if i % 3 == 0 { 286.0 } else { 120.0 }));
            for off in [0.0, 500.0, 5_000.0, 50_000.0] {
                let (lo, hi) = window_range(off, 0.0, &tops);
                assert!(lo <= hi && hi <= n, "n={n} off={off} → {lo}..{hi}");
            }
        }
        // Scrolled far past the end: the last cards are still built.
        let tops = card_tops([120.0; 30]);
        assert_eq!(window_range(50_000.0, 0.0, &tops), (20, 30));
    }

    #[test]
    fn tops_are_prefix_sums_with_gaps() {
        let tops = card_tops([100.0, 286.0, 50.0]);
        assert_eq!(tops, vec![0.0, 100.0 + GAP, 386.0 + 2.0 * GAP, 436.0 + 3.0 * GAP]);
        assert_eq!(card_tops(std::iter::empty()), vec![0.0]);
    }

    #[test]
    fn window_follows_mixed_heights() {
        // Photo, text, photo, then many text cards.
        let hs = [286.0, 110.0, 286.0].into_iter().chain(std::iter::repeat(110.0).take(40));
        let tops = card_tops(hs);
        assert_eq!(window_range(0.0, 0.0, &tops), (0, 10));
        // Inside card 2 (top = 410): first visible is 2, so build from 0.
        assert_eq!(window_range(tops[2] + 5.0, 0.0, &tops).0, 0);
        // At card 20's top exactly, card 19's bottom is above: first = 20.
        let (lo, hi) = window_range(tops[20], 0.0, &tops);
        assert_eq!((lo, hi), (18, 30));
        // One dp into the gap after card 19 still counts card 19 as gone.
        assert_eq!(window_range(tops[20] - GAP + 0.5, 0.0, &tops), (18, 30));
        // Matches a linear scan for every offset.
        for o in (0..8000).step_by(37) {
            let off = o as f32;
            let first = (0..43).find(|&i| tops[i + 1] - GAP > off).unwrap_or(43);
            let hi = (first + 10).min(43);
            assert_eq!(window_range(off, 0.0, &tops), (first.saturating_sub(2).min(hi.saturating_sub(10)), hi), "off={off}");
        }
    }

    #[test]
    fn kinds_pick_by_thumbnail_and_density() {
        assert_eq!(card_kind(Density::Big, true), CardKind::Photo);
        assert_eq!(card_kind(Density::Big, false), CardKind::Text);
        assert_eq!(card_kind(Density::Compact, true), CardKind::Thumb);
        assert_eq!(card_kind(Density::Compact, false), CardKind::Line);
        for s in [1.0, 1.3, 2.0] {
            assert!(card_h_at(CardKind::Photo, s) > card_h_at(CardKind::Text, s));
            assert!(card_h_at(CardKind::Thumb, s) > card_h_at(CardKind::Line, s));
            // The text-only compact card fits its padding, meta and two lines.
            assert!(card_h_at(CardKind::Line, s) >= 12.0 + meta_row(s) + 6.0 + 2.0 * 16.0 * s * TEXT_LINE + 12.0);
        }
    }

    #[test]
    fn clamped_titles_fit_inside_cards() {
        for s in [1.0, 1.3, 2.0] {
            // Hero: image band + 14 dp padding top/bottom + meta row + 8 dp gap + title lines.
            let hero_need = HERO_IMG_H + 2.0 + 28.0 + meta_row(s) + 8.0 + HERO_LINES as f32 * 18.0 * s * TEXT_LINE;
            assert!(hero_h_at(true, s) >= hero_need, "hero at {s}: {} < {hero_need}", hero_h_at(true, s));
            // Compact: 12 dp top + meta row + 6 dp gap + title lines + 12 dp bottom.
            let compact_need = 12.0 + meta_row(s) + 6.0 + COMPACT_LINES as f32 * 16.0 * s * TEXT_LINE + 12.0;
            assert!(compact_h_at(s) >= compact_need, "compact at {s}: {} < {compact_need}", compact_h_at(s));
        }
    }
}

/// The leading indicator a sheet row draws: on/off checkbox or single-choice radio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowMarker { Check(bool), Radio(bool) }

/// Split a sheet-row title's marker prefix ("\u{1}"/"\u{2}" check, "\u{3}"/"\u{4}" radio).
fn row_marker(title: String) -> (Option<RowMarker>, String) {
    for (p, m) in [("\u{1} ", RowMarker::Check(true)), ("\u{2} ", RowMarker::Check(false)), ("\u{3} ", RowMarker::Radio(true)), ("\u{4} ", RowMarker::Radio(false))] {
        if let Some(x) = title.strip_prefix(p) { return (Some(m), x.to_string()); }
    }
    (None, title)
}

#[cfg(test)]
mod row_marker_tests {
    use super::*;
    #[test]
    fn radio_and_check_prefixes() {
        assert_eq!(row_marker("\u{3} Paper".into()), (Some(RowMarker::Radio(true)), "Paper".into()));
        assert_eq!(row_marker("\u{4} Slim".into()), (Some(RowMarker::Radio(false)), "Slim".into()));
        assert_eq!(row_marker("\u{1} Gang".into()), (Some(RowMarker::Check(true)), "Gang".into()));
        assert_eq!(row_marker("\u{2} Gang".into()), (Some(RowMarker::Check(false)), "Gang".into()));
        assert_eq!(row_marker("Plain".into()), (None, "Plain".into()));
    }
}

/// Linear blend from `a` to `b` by `t` (0..=1).
fn mix(a: gpui::Rgba, b: gpui::Rgba, t: f32) -> gpui::Rgba {
    let t = t.clamp(0.0, 1.0);
    gpui::Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

/// Split a paragraph into non-overlapping styled segments: each is (range, inside a
/// link, read-aloud alpha). Unstyled gaps are left out. Overlaps keep both marks so a
/// spoken sentence inside a link still highlights.
fn para_segments(links: &[std::ops::Range<usize>], spoken: &[(std::ops::Range<usize>, f32)]) -> Vec<(std::ops::Range<usize>, bool, Option<f32>)> {
    let mut cuts: Vec<usize> = links.iter().flat_map(|r| [r.start, r.end]).chain(spoken.iter().flat_map(|(r, _)| [r.start, r.end])).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<(std::ops::Range<usize>, bool, Option<f32>)> = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let link = links.iter().any(|r| r.start <= a && b <= r.end);
        let al = spoken.iter().filter(|(r, _)| r.start <= a && b <= r.end).map(|(_, al)| *al).fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.max(x))));
        if !link && al.is_none() { continue }
        match out.last_mut() {
            Some((r, l, x)) if r.end == a && *l == link && *x == al => r.end = b,
            _ => out.push((a..b, link, al)),
        }
    }
    out
}

#[cfg(test)]
mod para_segment_tests {
    use super::*;
    #[test]
    fn spoken_sentence_inside_a_link_keeps_both_marks() {
        // link 4..20, sentence 0..12
        let s = para_segments(&[4..20], &[(0..12, 1.0)]);
        assert_eq!(s, vec![(0..4, false, Some(1.0)), (4..12, true, Some(1.0)), (12..20, true, None)]);
    }
    #[test]
    fn sentence_wholly_within_link_and_plain_links() {
        assert_eq!(para_segments(&[0..30], &[(5..10, 0.5)]), vec![(0..5, true, None), (5..10, true, Some(0.5)), (10..30, true, None)]);
        assert_eq!(para_segments(&[2..4, 6..8], &[]), vec![(2..4, true, None), (6..8, true, None)]);
    }

    #[test]
    fn heading_spans_clamp_and_skip_invisible() {
        // Headings / the title highlight like paragraphs (they had no hook before).
        assert_eq!(heading_spans("Share", &[(0..5, 1.0)]), vec![(0..5, 1.0)]);
        assert_eq!(heading_spans("Share", &[(0..9, 0.5)]), vec![(0..5, 0.5)]);
        assert!(heading_spans("Share", &[(0..5, 0.0)]).is_empty());
        assert!(heading_spans("é", &[(0..1, 1.0)]).is_empty());
    }
}

/// Widest an inline image may draw, in dp: its decoded pixel width ÷ `scale` once
/// loaded, else the tag's width attribute read as the same pixels (so the common case,
/// tag = file size, doesn't jump width/height when the image decodes). None = no cap.
fn image_cap_dp(tag_w: Option<u32>, natural_px: Option<f32>, scale: f32) -> Option<f32> {
    natural_px.filter(|w| *w > 0.0).or_else(|| tag_w.filter(|w| *w > 0).map(|w| w as f32)).map(|w| w / scale.max(1.0))
}

#[cfg(test)]
mod image_cap_tests {
    use super::image_cap_dp;
    #[test]
    fn small_images_keep_their_natural_dp_width() {
        // 96 px avatar on a 2.6x phone: ~37 dp, not the full column.
        assert!((image_cap_dp(None, Some(96.0), 2.6).unwrap() - 36.92).abs() < 0.01);
        // Before decode, the tag's width stands in.
        assert!((image_cap_dp(Some(96), None, 2.6).unwrap() - 36.92).abs() < 0.01);
        // Decoded size wins over a (possibly wrong) tag.
        assert!((image_cap_dp(Some(48), Some(2600.0), 2.6).unwrap() - 1000.0).abs() < 0.01);
        assert_eq!(image_cap_dp(None, None, 2.6), None);
        assert_eq!(image_cap_dp(Some(0), Some(0.0), 2.6), None);
    }
}
