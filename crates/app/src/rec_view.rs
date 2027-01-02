//! Call recordings screen (ROADMAP 3.6; design build.py "recordings":
//! cr_access, cr_list, cr_playing, cr_select, cr_cleanup, cr_search).
//!
//! A full-screen overlay like Home settings. Data comes from
//! `tang_android_bridge::recordings` (listing off the GPUI thread);
//! filtering, grouping, formatting and review sets from
//! `tang_core::recordings`. Nothing here animates, so reduce motion
//! (animator scale 0) needs no special case.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::Duration;

use gpui::{canvas, div, prelude::*, px, AnyElement, Context, LongPressEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollHandle, ScrollWheelEvent, TouchPhase};
use tang_android_bridge::recordings::{self as br, Access, Event, Permission, Position};
use tang_core::recordings::{self as rc, Direction, Filter, Recording, ReviewSet};
use tang_theme::Theme;
use tang_ui::{c, ca, hard_shadow, rec_glyph, Type, TypeExt, rec_row_card, rec_row_head, RecDir, RecGlyph, RecRowData, RecRowState};
use tang_ui::glyph::Glyph;

use super::{text_input, FocusedField, LauncherView, TextFieldState};
use crate::popup;

/// Average glyph advance used to split the action row by label length.
const CHAR_W: f32 = 7.0;
const POLL: Duration = Duration::from_millis(250);
const SEARCH_HITS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Page {
    #[default]
    List,
    Access,
    Storage,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Focus {
    #[default]
    None,
    Search,
    /// Editing the note of this file (display name).
    Note(String),
}

/// D10: a cheap per-recording key (no string clones per frame).
fn rec_key(uri: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    uri.hash(&mut h);
    h.finish()
}

impl Rec {
    /// Drop the field focus (the keyboard is handled by the caller).
    pub(super) fn clear_focus(&mut self) {
        self.focus = Focus::None;
    }
}

#[derive(Default)]
pub(super) struct Rec {
    pub open: bool,
    /// D7: the last state message, drawn while it fades out.
    state_last: std::cell::RefCell<(String, bool)>,
    /// What the rows were measured under (a change: measure them again), and the
    /// scroll offset they were last painted at.
    rows_sig: Cell<[u32; 4]>,
    painted_off: Rc<Cell<f32>>,
    /// D8: the last selection, for the action bar's exit.
    select_last: std::cell::RefCell<BTreeSet<String>>,
    /// D11: the last note line, drawn while it closes.
    note_last: std::cell::RefCell<(String, bool)>,
    /// D10: row FLIP and the bounds its prepaint recorded.
    flip: tang_ui::flip::Flip<u64>,
    flip_rec: super::FlipRec<u64>,
    /// Filter chip row motion (spec R) and its scroll.
    chips: tang_ui::ChipRowMotion,
    chip_scroll: ScrollHandle,
    page: Page,
    access: Access,
    recs: Vec<Recording>,
    loaded: bool,
    loading: bool,
    load_gen: u64,
    error: Option<String>,
    filter: Filter,
    pub(super) query: TextFieldState,
    focus: Focus,
    pub(super) note_buf: TextFieldState,
    /// Expanded (playing or paused) row: uri.
    playing: Option<String>,
    pos: Position,
    speed: f32,
    poll_gen: u64,
    waves: HashMap<String, Vec<u8>>,
    /// Select mode: chosen uris.
    select: Option<BTreeSet<String>>,
    pub(super) menu: bool,
    /// A long press just started select mode on this row: swallow its click.
    swallow: Option<String>,
    notice: Option<String>,
    pub(super) scroll: ScrollHandle,
    phone_settings: Option<bool>,
    /// Opened from Settings: the final Back returns there.
    from_settings: bool,
    /// Access screen: true = "Grant this folder only" (secondary: the system
    /// picker refuses Recordings/CallRecordings on GrapheneOS / Android 11+).
    choose_folder: bool,
    /// Waveform x / width (window px) as last painted.
    wave: Rc<Cell<(f32, f32)>>,
    /// A finger / pointer is dragging the scrub knob: the poll must not
    /// move it; the seek happens on release.
    scrubbing: bool,
    /// Touch pan on the waveform: (pan start position, accumulated dx).
    /// Pans report their start as `position`, with momentum events after
    /// the lift at that same position (`scrub_done` swallows those).
    scrub_pan: Option<(gpui::Point<gpui::Pixels>, f32)>,
    scrub_done: Option<gpui::Point<gpui::Pixels>>,
    /// Expanded card's window y top / bottom as last painted (note editor:
    /// keep it above the keyboard).
    card: Rc<Cell<Option<(f32, f32)>>>,
    /// Review from Storage: (scroll wanted, first selected row's window y).
    reveal: Rc<Cell<(bool, Option<f32>)>>,
    /// D11: the reveal's scroll glide (from, to, since).
    reveal_anim: Cell<Option<(f32, f32, std::time::Instant)>>,
    /// Main search has probed access once.
    probed: bool,
    /// Java's outside-change observer is registered (screen up).
    watching: bool,
    /// Cached `br::is_grapheneos()` (package lookups; asked once).
    grapheneos: Cell<Option<bool>>,
    /// Rendered as pager page content (Phase 5) rather than the overlay.
    hosted: bool,
}

/// Where recordings come from, for the empty / access copy.
fn source_text(grapheneos: bool) -> String {
    if grapheneos {
        format!("The Phone app stashes recordings in {}.", rc::FOLDER)
    } else {
        "Tang reads call recordings from Samsung, OnePlus / Oppo / Realme and Xiaomi phone apps (Recordings/Call, Recordings/Call Recordings, MIUI/sound_recorder/call_rec), or a folder you pick. Google Phone hoards its recordings, so Tang can't show 'em.".to_string()
    }
}

/// Local wall-clock epoch seconds (recording times are local, see core).
pub(super) fn now_local() -> i64 {
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: std::ffi::c_long,
        zone: *const std::ffi::c_char,
    }
    extern "C" {
        fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
    }
    let utc = super::now() as i64;
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    // SAFETY: bionic localtime_r fills `tm` (time_t is 64-bit on arm64).
    let ok = unsafe { !localtime_r(&utc, tm.as_mut_ptr()).is_null() };
    if ok {
        utc + unsafe { tm.assume_init() }.gmtoff as i64
    } else {
        utc
    }
}

fn dir(d: Option<Direction>) -> Option<RecDir> {
    match d {
        Some(Direction::In) => Some(RecDir::In),
        Some(Direction::Out) => Some(RecDir::Out),
        _ => None,
    }
}

fn row_data(r: &Recording, sounding: bool) -> RecRowData {
    RecRowData {
        title: r.title().to_string(),
        title_dim: !r.is_contact(),
        dir: dir(r.direction),
        detail: rc::row_detail(r),
        duration: rc::fmt_duration(r.duration_ms),
        size: rc::fmt_size(r.size),
        sounding,
    }
}

fn muted(t: &Theme) -> gpui::Rgba {
    c(popup::muted(t))
}

/// 36×20 switch as in the Permissions tab: accent track + surface knob when
/// on, muted track + text_dim knob when off.
/// Invisible touch target over a smaller visual: extends the parent's box by
/// `dx` / `dy` on each side (parent must be `relative`, not clipping), so a
/// 32 dp control still takes a 48 dp press without moving the layout.
fn hit(dx: f32, dy: f32) -> gpui::Div {
    div().absolute().left(px(-dx)).right(px(-dx)).top(px(-dy)).bottom(px(-dy))
}

fn caps(s: &str, t: &Theme) -> gpui::Div {
    div().px(px(24.0)).h(px(24.0)).flex().items_center().ty(Type::Details).text_color(c(t.text_dim())).child(s.to_uppercase())
}

const SIDE: f32 = 16.0;

/// A paper pill's or key's text button (48 dp), raised out of the sheet.
fn key_label(t: &Theme, label: impl Into<gpui::SharedString>) -> gpui::Div {
    div().relative().ty(Type::H4).text_color(c(t.text())).child(label.into())
}

impl LauncherView {
    // ---------- v2 paper ----------

    /// The page is on the paper sheet (v2); else the outlined cards.
    fn rec_paper(&self) -> bool { self.glass_menus() }

    /// Under this element: paper raised (r > 0) or pressed in (r < 0) to its box.
    fn rec_bump(&self, r: f32) -> gpui::AnyElement { super::feed_view::paper_bump(self.paper_cards.clone(), r).into_any_element() }

    /// A list on the sheet: its content settles into it at the list's edges.
    /// `bottom`: the inset the list stops above.
    fn rec_edges(&self, list: AnyElement, bottom: f32) -> AnyElement {
        if self.rec_paper() { super::feed_view::list_edges(list, bottom) } else { list }
    }

    /// As the overlay, this screen owns the sheet: drop what home raised under it.
    fn rec_own_sheet(&self) -> impl IntoElement {
        self.own_sheet()
    }

    // ---------- page API (Phase 5 pager) ----------

    /// GrapheneOS (cached after the first ask).
    pub(super) fn rec_is_grapheneos(&self) -> bool {
        if let Some(g) = self.rec.grapheneos.get() {
            return g;
        }
        let g = br::is_grapheneos();
        self.rec.grapheneos.set(Some(g));
        g
    }

    /// Whether the recordings page should exist (pager page, Settings row):
    /// always on GrapheneOS, elsewhere once a granted source lists something.
    /// Call [`Self::recordings_prepare`] first so non-GrapheneOS phones have
    /// probed access and loaded once.
    pub(super) fn recordings_page_available(&self) -> bool {
        rc::page_available(self.rec_is_grapheneos(), self.rec.access.any(), if self.rec.loaded { self.rec.recs.len() } else { 0 })
    }

    /// Probe access and list once (off-thread); cheap after the first call.
    pub(super) fn recordings_prepare(&mut self, cx: &mut Context<Self>) {
        if !self.rec.probed && !self.rec.loaded && !self.rec.loading {
            self.rec.probed = true;
            self.rec.access = br::access();
            self.rec_reload(cx);
        }
    }

    /// Full-screen overlay (search entry, Settings).
    #[allow(dead_code)] // Phase 5 pager API
    pub(super) fn open_recordings(&mut self, cx: &mut Context<Self>) {
        self.rec_open(cx);
    }

    #[allow(dead_code)] // Phase 5 pager API
    pub(super) fn close_recordings(&mut self) {
        self.rec_close();
    }

    /// The recordings screen as pager page content: same pages as the
    /// overlay, minus the overlay chrome (no absolute / occluding layer, no
    /// back chevron on the list). Fills its parent; `top` / `bottom` are the
    /// insets the page should keep clear (status bar, keyboard / nav bar).
    #[allow(dead_code)] // Phase 5 pager API
    pub(super) fn recordings_page(&mut self, top: f32, bottom: f32, _window: &mut gpui::Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.rec.hosted {
            self.rec.hosted = true;
            self.rec.from_settings = false;
            if self.rec.playing.is_none() {
                self.rec.scroll.set_offset(gpui::Point::default());
            }
            if self.rec.phone_settings.is_none() {
                self.rec.phone_settings = Some(br::has_phone_settings());
            }
            self.rec.access = br::access();
            self.rec.page = if self.rec.access.any() { Page::List } else { Page::Access };
            self.rec_reload(cx);
            self.rec_sync_watch();
        }
        let t = self.themes.active().clone();
        div()
            .id("recordings-page")
            .size_full()
            .relative()
            .when(!self.rec_paper(), |d| d.bg(c(t.bg())))
            .pt(px(top))
            .flex()
            .flex_col()
            .text_color(c(t.text()))
            .child(self.rec_body(&t, bottom, cx))
            .children(self.fx.layer_one(&self.fx.rec_menu, self.fx.rec_menu.mounted().then(|| self.rec_menu_view(&t, top, cx))))
            .into_any_element()
    }

    /// The pager moved away from the page: stop playback, drop transient
    /// state (selection, menu, note editing).
    #[allow(dead_code)] // Phase 5 pager API
    pub(super) fn recordings_page_leave(&mut self) {
        if !self.rec.hosted {
            return;
        }
        let open = self.rec.open;
        // An open (expanded) recording stays open, paused, and the list keeps
        // its place; otherwise the next visit starts at the latest.
        let keep = self.rec.playing.take();
        if keep.is_some() {
            br::pause();
            self.rec.pos.playing = false;
        }
        self.rec_close();
        self.rec.playing = keep;
        self.rec.open = open;
        self.rec.hosted = false;
        self.rec_sync_watch();
    }

    /// Observe outside file changes only while the screen is up.
    fn rec_sync_watch(&mut self) {
        let want = self.rec_active();
        if want != self.rec.watching {
            self.rec.watching = want;
            br::watch(want);
        }
    }

    /// Overlay open or hosted as a page: input / taps belong to the screen.
    fn rec_active(&self) -> bool {
        self.rec.open || self.rec.hosted
    }

    // ---------- state ----------

    pub(super) fn rec_open(&mut self, cx: &mut Context<Self>) {
        self.rec.open = true;
        self.rec.from_settings = false;
        self.rec.access = br::access();
        self.rec.page = if self.rec.access.any() { Page::List } else { Page::Access };
        if self.rec.phone_settings.is_none() {
            self.rec.phone_settings = Some(br::has_phone_settings());
        }
        self.blur_field();
        self.rec_reload(cx);
        self.rec_sync_watch();
    }

    /// Opened from the Settings sheet: the final Back reopens it.
    pub(super) fn rec_from_settings(&mut self) {
        self.rec.from_settings = true;
    }

    /// Launcher paused (lock, app switch): pause playback, stop polling.
    pub(super) fn rec_pause_for_background(&mut self) {
        if self.rec.playing.is_some() {
            br::pause();
            self.rec.pos.playing = false;
            self.rec.poll_gen += 1;
        }
    }

    pub(super) fn rec_close(&mut self) {
        if self.rec.playing.take().is_some() {
            br::stop();
        }
        self.rec.poll_gen += 1;
        if self.rec.focus != Focus::None {
            self.rec.focus = Focus::None;
            self.blur_field();
        }
        self.rec.open = false;
        self.rec.select = None;
        self.rec.menu = false;
        self.rec.notice = None;
        self.rec.query.set_text("");
        self.rec_sync_watch();
    }

    /// Back inside the screen: note → menu → selection → sub-page → close.
    /// Returns false when the screen is not open.
    pub(super) fn rec_back(&mut self) -> bool {
        if !self.rec_active() {
            return false;
        }
        if self.rec.focus != Focus::None {
            self.rec.focus = Focus::None;
            self.blur_field();
        } else if self.rec.menu {
            self.rec.menu = false;
        } else if self.rec.select.take().is_some() {
        } else if self.rec.page != Page::List && self.rec.access.any() {
            self.rec.page = Page::List;
        } else if self.rec.hosted && !self.rec.open {
            // A page has nothing to close: the pager owns Back from here.
            return false;
        } else {
            self.rec_close();
            if std::mem::take(&mut self.rec.from_settings) {
                self.settings_open = true;
            }
        }
        true
    }

    /// Re-list off the GPUI thread (only with access). Also used by the main
    /// search to load recordings once.
    pub(super) fn rec_reload(&mut self, cx: &mut Context<Self>) {
        if !self.rec.access.any() {
            return;
        }
        self.rec.loading = true;
        self.rec.load_gen += 1;
        let gen = self.rec.load_gen;
        let (names, direction) = (self.state.rec_names && self.rec.access.contacts, self.state.rec_direction && self.rec.access.call_log);
        let notes = self.state.rec_notes.clone();
        let task = cx.background_executor().spawn(async move { br::list(names, direction, &notes) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |v, cx| {
                if v.rec.load_gen != gen {
                    return;
                }
                v.rec.loading = false;
                match r {
                    Ok(recs) => {
                        v.rec.error = None;
                        v.rec.recs = recs;
                        v.rec_found = None;
                        v.rec.loaded = true;
                        if rc::prune_notes(&mut v.state.rec_notes, &v.rec.recs) {
                            v.save_state(cx);
                        }
                        let alive: BTreeSet<&str> = v.rec.recs.iter().map(|r| r.uri.as_str()).collect();
                        if let Some(s) = &mut v.rec.select {
                            s.retain(|u| alive.contains(u.as_str()));
                        }
                    }
                    Err(e) => {
                        log::error!("recordings: list: {e}");
                        v.rec.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn rec_event(&mut self, code: i32, cx: &mut Context<Self>) {
        match Event::from_code(code) {
            Some(Event::List) => {
                // Only a newly granted *primary* access leaves the access
                // screen; an optional toggle (contacts, call log) keeps it open.
                let had = self.rec.access.any();
                self.rec.probed = false;
                self.rec.access = br::access();
                if self.rec_active() && self.rec.page == Page::Access && !had && self.rec.access.any() {
                    self.rec.page = Page::List;
                }
                if self.rec_active() || self.rec.loaded {
                    self.rec_reload(cx);
                }
            }
            Some(Event::Changed) => {
                // Outside file change (Java observes only while the screen
                // is up): relist without another access probe.
                if self.rec_active() {
                    self.rec_reload(cx);
                }
            }
            Some(Event::Playback) => {
                self.rec.pos = br::position();
                if self.rec.pos.playing {
                    self.rec_poll(cx);
                }
            }
            Some(Event::Waveform) => {
                if let Some(r) = self.rec.playing.as_ref().and_then(|u| self.rec.recs.iter().find(|r| &r.uri == u)).cloned() {
                    if let Some(w) = br::waveform(&r, rc::WAVE_BARS as u32) {
                        self.rec.waves.insert(r.uri.clone(), w);
                    }
                }
            }
            Some(Event::TrashDone) => {
                self.rec.select = None;
                self.rec.notice = None;
                if self.rec.playing.take().is_some() {
                    br::stop();
                }
                self.rec_reload(cx);
            }
            Some(Event::TrashCancelled) | None => {}
        }
    }

    /// Poll the player while it sounds (no per-frame loop).
    fn rec_poll(&mut self, cx: &mut Context<Self>) {
        self.rec.poll_gen += 1;
        let gen = self.rec.poll_gen;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
            let go = this
                .update(cx, |v, cx| {
                    if v.rec.poll_gen != gen || v.rec.playing.is_none() {
                        return false;
                    }
                    if v.rec.scrubbing {
                        return true;
                    }
                    v.rec.pos = br::position();
                    cx.notify();
                    v.rec.pos.playing
                })
                .unwrap_or(false);
            if !go {
                break;
            }
        })
        .detach();
    }

    fn rec_tap(&mut self, uri: &str, cx: &mut Context<Self>) {
        if self.rec.swallow.as_deref() == Some(uri) {
            self.rec.swallow = None;
            return;
        }
        if let Some(sel) = &mut self.rec.select {
            if !sel.remove(uri) {
                sel.insert(uri.to_string());
            }
            return;
        }
        if self.rec.playing.as_deref() == Some(uri) {
            // Play / pause in place.
            self.rec.pos = br::position();
            if self.rec.pos.playing {
                br::pause();
                self.rec.pos.playing = false;
            } else if self.rec.pos.completed {
                br::play(uri, 0);
                br::speed(self.rec.speed.max(1.0));
                self.rec_poll(cx);
            } else {
                br::resume();
                self.rec_poll(cx);
            }
            return;
        }
        self.rec_play(uri, cx);
    }

    fn rec_play(&mut self, uri: &str, cx: &mut Context<Self>) {
        let Some(r) = self.rec.recs.iter().find(|r| r.uri == uri).cloned() else { return };
        self.rec.playing = Some(uri.to_string());
        self.rec.pos = Position { duration_ms: r.duration_ms, ..Default::default() };
        if self.rec.speed == 0.0 {
            self.rec.speed = 1.0;
        }
        if br::play(uri, 0) {
            if self.rec.speed != 1.0 {
                br::speed(self.rec.speed);
            }
            self.rec.pos.playing = true;
            self.rec_poll(cx);
        } else {
            self.rec.notice = Some("Dang, that thang won't play.".into());
        }
        if !self.rec.waves.contains_key(uri) {
            if let Some(w) = br::waveform(&r, rc::WAVE_BARS as u32) {
                self.rec.waves.insert(uri.to_string(), w);
            }
        }
    }

    fn rec_long_press(&mut self, uri: &str) {
        if self.rec.select.is_some() {
            return;
        }
        self.buzz(tang_android_bridge::actions::Haptic::LongPress);
        if self.rec.playing.take().is_some() {
            br::stop();
        }
        self.rec.select = Some([uri.to_string()].into_iter().collect());
        self.rec.swallow = Some(uri.to_string());
    }

    fn rec_scrub_ms(&self, x: f32) -> u64 {
        let (x0, w) = self.rec.wave.get();
        rc::scrub_ms(x - x0, w, self.rec.pos.duration_ms.max(1))
    }

    /// Drag: the knob follows the finger; nothing is sought yet.
    fn rec_scrub_move(&mut self, x: f32) {
        self.rec.scrubbing = true;
        self.rec.pos.pos_ms = self.rec_scrub_ms(x);
    }

    /// Release (or a plain tap): seek once to where the knob is.
    fn rec_scrub_end(&mut self, x: Option<f32>) {
        if let Some(x) = x {
            self.rec.pos.pos_ms = self.rec_scrub_ms(x);
        } else if !self.rec.scrubbing {
            return;
        }
        self.rec.scrubbing = false;
        br::seek(self.rec.pos.pos_ms as u32);
    }

    fn rec_trash(&mut self, uris: Vec<String>) {
        let ok: Vec<&str> =
            uris.iter().filter(|u| self.rec.recs.iter().any(|r| &&r.uri == u && r.trashable)).map(String::as_str).collect();
        if ok.is_empty() {
            self.rec.notice = Some("Trashin' needs “Allow all audio” (⋮ → Access).".into());
            return;
        }
        if ok.len() < uris.len() {
            self.rec.notice = Some(format!("{} not in MediaStore: Share or Open only.", rc::count_label(uris.len() - ok.len())));
        }
        if !br::trash(&ok, false) {
            self.rec.notice = Some("Android said hell no to the trash.".into());
        }
    }

    /// Enter in the search field (close it) or the note (save it).
    pub(super) fn rec_submit(&mut self, f: FocusedField, cx: &mut Context<Self>) {
        if f == FocusedField::RecNote {
            if let Focus::Note(name) = self.rec.focus.clone() {
                if rc::set_note(&mut self.state.rec_notes, &name, self.rec.note_buf.text()) {
                    let note = self.state.rec_notes.get(&name).cloned();
                    if let Some(r) = self.rec.recs.iter_mut().find(|r| r.display_name == name) {
                        r.note = note;
                        self.rec_found = None;
                    }
                    self.save_state(cx);
                }
            }
        }
        self.rec.focus = Focus::None;
        self.blur_field();
    }

    /// Typing in the hosted page's search or note: the page stays up over the keyboard.
    pub(super) fn rec_has_focus(&self) -> bool {
        self.rec.hosted && matches!(self.focused, Some(FocusedField::RecSearch | FocusedField::RecNote))
    }

    pub(super) fn rec_focus_search(&mut self) {
        self.rec_focus(Focus::Search);
    }

    fn rec_focus(&mut self, f: Focus) {
        let field = match &f {
            Focus::Note(_) => FocusedField::RecNote,
            _ => FocusedField::RecSearch,
        };
        if field == FocusedField::RecSearch && self.rec.query.edit.max_chars() == usize::MAX {
            let q = self.rec.query.text().to_string();
            self.rec.query = text_input::single(&q, text_input::cap::REC);
        }
        self.rec.focus = f;
        if matches!(self.rec.focus, Focus::None) {
            return;
        }
        self.focus_field(field);
    }

    // ---------- main search ----------

    /// Recording rows (and the "Call recordings" entry) for the main search.
    pub(super) fn rec_result_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let q = self.search.text().trim().to_string();
        if q.is_empty() || self.drawer_open() {
            return vec![];
        }
        // Probe access once (not per frame: each probe is a binder call to
        // UriGrantsManager); later grants arrive as Event::List.
        if !self.rec.loaded && !self.rec.loading && self.rec.error.is_none() && !self.rec.probed {
            self.rec.probed = true;
            self.rec.access = br::access();
            self.rec_reload(cx);
        }
        let t = self.themes.active().clone();
        let now = now_local();
        let mut out = vec![];
        let row = |id: gpui::ElementId, title: String, sub: String, glyph: RecGlyph| {
            div()
                .id(id)
                // Condensed result row (3.7 M): max(40 dp, rem(40)), icon rem(24).
                .flex_none()
                .h(px(tang_ui::results::row_height()))
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .size(px(tang_ui::results::icon_size()))
                        .flex_none()
                        .rounded_full()
                        .bg(muted(&t))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(rec_glyph(glyph, c(t.text()), tang_ui::results::gear_size())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::H4).text_color(c(t.text())).child(title))
                        .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::Details).text_color(c(t.text_dim())).child(sub)),
                )
        };
        if self.rec.access.any() {
            // (Every recording's text, once per query rather than every frame.)
            if self.rec_found.as_ref().is_none_or(|(k, _)| *k != q) {
                self.rec_found = Some((q.clone(), rc::search_hits(&self.rec.recs, &q, SEARCH_HITS)));
            }
            for i in self.rec_found.as_ref().map(|f| f.1.clone()).unwrap_or_default() {
                let r = &self.rec.recs[i];
                let uri = r.uri.clone();
                out.push(
                    row(("rec-hit", i).into(), r.title().to_string(), rc::search_subtitle(r, now), RecGlyph::Play)
                        .on_click(cx.listener(move |v, _, _w, cx| {
                            v.search.set_text("");
                            v.rec_open(cx);
                            v.rec_play(&uri, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        if rc::entry_matches(&q) || !out.is_empty() {
            let sub = if self.rec.loaded { format!("Tang · {}", rc::count_label(self.rec.recs.len())) } else { "Tang".into() };
            out.push(
                row("rec-entry".into(), "Call recordings".into(), sub, RecGlyph::Play)
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.search.set_text("");
                        v.rec_open(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    // ---------- views ----------

    pub(super) fn rec_view(&mut self, top: f32, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.themes.active().clone();
        let body = self.rec_body(&t, bottom, cx);
        div()
            .id("recordings")
            .absolute()
            .inset_0()
            .occlude()
            .map(|d| if self.rec_paper() { d.child(self.rec_own_sheet()) } else { d.bg(c(t.bg())) })
            .pt(px(top))
            .flex()
            .flex_col()
            .text_color(c(t.text()))
            .child(body)
            .children(self.fx.layer_one(&self.fx.rec_menu, self.fx.rec_menu.mounted().then(|| self.rec_menu_view(&t, top, cx))))
            .into_any_element()
    }

    fn rec_body(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        // A14: sub-pages push in from the right; returning to the list comes from the left (P1).
        let key = self.rec.page as u8;
        let dir = if self.rec.page == Page::List { -1 } else { 1 };
        let (rm, ds) = (self.fx.rm(), self.fx.ds());
        let l = self.fx.rec_page.look(&mut self.fx.a, &key, Some(tang_ui::enter::Pattern::Push { dir }), rm, ds);
        let body = match self.rec.page {
            Page::Access => self.rec_access_view(t, bottom, cx),
            Page::Storage => self.rec_storage_view(t, bottom, cx),
            Page::List => self.rec_list_view(t, bottom, cx),
        };
        if l == tang_ui::enter::Look::default() {
            return body;
        }
        tang_ui::enter::wrap(div().relative().flex_1().min_h_0().flex().flex_col(), &l).child(body).into_any_element()
    }

    /// Back chevron, title (H2), dim subline, round ⋮. Hosted as a pager
    /// page, the list has no chevron (nothing to go back to).
    fn rec_header(&self, t: &Theme, title: &str, sub: String, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let paper = self.rec_paper();
        div()
            .id("rec-header")
            .pt(px(8.0))
            .pl(px(4.0))
            .pr(px(16.0))
            .flex()
            .items_start()
            .flex_none()
                        // A15 (P8 dot + padding GROW): the back chevron pops in / out and the
            // hosted 20 dp padding grows in its place.
            .when(paper, |d| d.pt(px(0.0)))
            .pl(px(if paper { SIDE } else { 20.0 * (1.0 - self.tog(190, 0, !(self.rec.hosted && !self.rec.open && self.rec.page == Page::List)).clamp(0.0, 1.0)) }))
            .children({
                let b = self.tog(190, 0, !(self.rec.hosted && !self.rec.open && self.rec.page == Page::List));
                (b > 0.0).then_some(b)
            }.map(|b| {
                div()
                    .id("rec-back")
                    .relative()
                    .size(px(48.0 * b.clamp(0.0, 1.0)))
                    .opacity(b.clamp(0.0, 1.0))
                    .when(paper, |d| d.mr(px(16.0 * b.clamp(0.0, 1.0))).active(|d| d.opacity(0.7)).when(b >= 0.5, |d| d.child(self.rec_bump(24.0))))
                    .when(!paper, |d| d.overflow_hidden())
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(rec_glyph(RecGlyph::Back, c(t.text()), 24.0))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.rec_back();
                        cx.notify();
                    }))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt(px(if paper { 0.0 } else { 6.0 }))
                    .flex()
                    .flex_col()
                    .child(div().map(|d| if paper { d.ty(if self.rec.page == Page::List && !self.rec.open { Type::H1 } else { Type::H2 }).whitespace_nowrap() } else { d.ty(Type::H2).font_weight(gpui::FontWeight::BOLD) }).text_color(c(t.text())).child(self.rolled(191, 0, &title.to_string())))
                    // D8 (P5): header counts / sub-line roll.
                    .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().ty(Type::Details).text_color(c(t.text_dim())).child(self.rolled(192, 0, &sub.to_string()))),
            )
            .child(
                div()
                    .id("rec-more")
                    .relative()
                    .children(self.a11y.mark("rec-more", tang_core::a11y::Role::Button, "More recording options", tang_core::a11y::flag::CLICKABLE))
                    .when(paper, |d| d.active(|d| d.opacity(0.7)).child(self.rec_bump(24.0)))
                    .size(px(48.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(32.0))
                            .rounded(px(16.0))
                            .when(!paper, |d| d.bg(c(t.surface())).border(px(1.5)).border_color(c(t.text())))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(4.0))
                            .children((0..3).map(|_| div().size(px(4.0)).rounded(px(2.0)).bg(c(t.text())))),
                    )
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.rec.menu = !v.rec.menu;
                        cx.notify();
                    })),
            )
    }

    fn rec_menu_view(&self, t: &Theme, top: f32, cx: &mut Context<Self>) -> AnyElement {
        let item = |id: &'static str, label: &'static str| {
            div().id(id).h(px(48.0)).px_4().flex().items_center().ty(Type::H4).text_color(c(t.text())).active(|d| d.bg(muted(t))).child(label)
        };
        div()
            .absolute()
            .inset_0()
            .child(
                div().id("rec-menu-scrim").absolute().inset_0().on_click(cx.listener(|v, _, _w, cx| {
                    v.rec.menu = false;
                    cx.notify();
                })),
            )
            .children(self.float_marker())
            .child(
                self.menu_card(t)
                    .absolute()
                    .top(px(top + 56.0))
                    .right(px(16.0))
                    .w(px(192.0))
                    .py_1()
                    .flex()
                    .flex_col()
                    .occlude()
                    .child(item("rec-m-storage", "Storage & cleanup").on_click(cx.listener(|v, _, _w, cx| {
                        v.rec.menu = false;
                        v.rec.select = None;
                        v.rec.page = Page::Storage;
                        cx.notify();
                    })))
                    .child(item("rec-m-access", "Access").on_click(cx.listener(|v, _, _w, cx| {
                        v.rec.menu = false;
                        v.rec.select = None;
                        v.rec.access = br::access();
                        v.rec.page = Page::Access;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn rec_list_view(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let now = now_local();
        let sel = rc::select(&self.rec.recs, self.rec.filter, self.rec.query.text());
        let groups = rc::group_by_day(&self.rec.recs, &sel, now);
        let selecting = self.rec.select.is_some();
        let paper = self.rec_paper();

        // Review from Storage: bring the first pre-selected row to the top
        // once it has been painted (the row's canvas reports its y).
        // D11: the reveal glides there (SLIDE) instead of jumping.
        if let (true, Some(y)) = self.rec.reveal.get() {
            self.rec.reveal.set((false, None));
            let top = f32::from(self.rec.scroll.bounds().top());
            let from = f32::from(self.rec.scroll.offset().y);
            let to = from - (y - top - 8.0).max(0.0);
            self.rec.reveal_anim.set(Some((from, to, std::time::Instant::now())));
        }
        if let Some((from, to, at)) = self.rec.reveal_anim.get() {
            let (e, moving) = tang_motion::sampled::since(tang_motion::tokens::SLIDE, at.elapsed().as_secs_f32(), self.motion_k_raw());
            let mut off = self.rec.scroll.offset();
            off.y = px(from + (to - from) * e);
            self.rec.scroll.set_offset(off);
            if moving {
                self.icons_moving.set(true);
            } else {
                self.rec.reveal_anim.set(None);
            }
        }

        // Note editor open: lift the expanded card above the keyboard
        // (`bottom` already includes the IME inset). One step per paint.
        if matches!(self.rec.focus, Focus::Note(_)) {
            if let Some((_, card_bottom)) = self.rec.card.take() {
                let limit = f32::from(self.rec.scroll.bounds().bottom()) - if paper { 0.0 } else { bottom } - 16.0;
                if card_bottom > limit && limit > 0.0 {
                    let mut off = self.rec.scroll.offset();
                    off.y -= px(card_bottom - limit);
                    self.rec.scroll.set_offset(off);
                }
            }
        }

        // Header: normal, or ✕ + "N selected" + size.
        let header = if let Some(s) = &self.rec.select {
            let idx: Vec<usize> = (0..self.rec.recs.len()).filter(|&i| s.contains(&self.rec.recs[i].uri)).collect();
            div()
                .pt(px(8.0))
                .pl(px(4.0))
                .flex()
                .items_start()
                .flex_none()
                .when(paper, |d| d.pt(px(0.0)).pl(px(SIDE)).gap(px(16.0)))
                .child(
                    div()
                        .id("rec-sel-close")
                        .relative()
                        .children(self.a11y.mark("rec-sel-close", tang_core::a11y::Role::Button, "Stop selecting", tang_core::a11y::flag::CLICKABLE))
                        .when(paper, |d| d.active(|d| d.opacity(0.7)).child(self.rec_bump(24.0)))
                        .size(px(48.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(rec_glyph(RecGlyph::Close, c(t.text()), 20.0))
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.rec.select = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .pt(px(if paper { 0.0 } else { 6.0 }))
                        .flex()
                        .flex_col()
                        .child(div().map(|d| if paper { d.ty(Type::H1) } else { d.ty(Type::H2).font_weight(gpui::FontWeight::BOLD) }).child(format!("{} selected", idx.len())))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(rc::fmt_size(rc::total_size(&self.rec.recs, &idx)))),
                )
                .into_any_element()
        } else {
            self.rec_header(t, "Call recordings", rc::header_subline(&self.rec.recs), cx).into_any_element()
        };
        // D8 (P9): the select header and the normal header swap with a fade.
        let hl = self.tog(200, 0, self.rec.select.is_some()).clamp(0.0, 1.0);
        let ha = if self.rec.select.is_some() { hl } else { 1.0 - hl };
        let header = div().opacity(ha).child(header).into_any_element();

        // Search field (inverted pill, hard shadow).
        let empty = self.rec.query.text().is_empty();
        let editing = self.rec.focus == Focus::Search;
        // D8 (P4): the search pill closes (slot GROW + α) on entering select
        // mode and grows back on leaving it; the chips and list follow smoothly.
        let search_lv = self.tog(225, 0, !selecting).clamp(0.0, 1.0);
        let search = (search_lv > 0.0).then(|| {
            // Text field · Pill (muted, focus ring + halo, ✓ submits).
            let body: AnyElement = if editing {
                let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
                div().w_full().child(self.text_field_el("rec-search-field", FocusedField::RecSearch, &style, "Find a name, number or note…", cx)).into_any_element()
            } else if empty {
                div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c(t.text_dim())).child("Find a name, number or note…").into_any_element()
            } else {
                self.rec.query.text().to_string().into_any_element()
            };
            self.pill_field("rec-search", "rec-search-done", FocusedField::RecSearch, body, 1.0, !selecting, cx)
                .mx(px(16.0))
                .mt(px(if paper { 12.0 } else { 8.0 }))
                .ty(Type::P)
                .on_click(cx.listener(|v, _, _w, cx| {
                    if v.rec.focus != Focus::Search {
                        v.rec_focus(Focus::Search);
                    }
                    cx.notify();
                }))
        });

        let chips = {
            let labels: Vec<gpui::SharedString> = Filter::ALL.iter().map(|f| f.label().into()).collect();
            let ts = cx.text_system().clone();
            let widths = self.rec.chips.widths(&labels, |l| tang_ui::measure_cx(&ts, l, Type::P));
            let sel = Filter::ALL.iter().position(|&f| f == self.rec.filter).unwrap_or(0);
            let taps = Filter::ALL
                .iter()
                .map(|&f| {
                    Box::new(cx.listener(move |v, _: &gpui::ClickEvent, _w, cx| {
                        v.rec.filter = f;
                        v.rec.scroll.set_offset(gpui::Point::default());
                        cx.notify();
                    })) as Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>
                })
                .collect();
            let k = crate::ui::motion_k(self.anim_scale, tang_ui::pill::reduce_motion());
            let scroll = self.rec.chip_scroll.clone();
            let marks = Filter::ALL.iter().enumerate().map(|(i, f)| self.a11y.mark(format!("rec-chip/{i}"), tang_core::a11y::Role::Button, f.label().to_string(),
                tang_core::a11y::flag::CLICKABLE | if i == sel { tang_core::a11y::flag::SELECTED } else { 0 })).collect();
            if paper { tang_ui::chip_row::GLASS_SINK.with(|g| *g.borrow_mut() = Some(self.paper_pills.clone())); }
            let row = tang_ui::chip_row(t, "rec-chip", &mut self.rec.chips, &labels, &widths, sel, &[], &scroll, if paper { 6.0 } else { SIDE }, k, taps, marks);
            if paper {
                // The Feed's tag row: a well, the current filter a raised pill in it.
                let out = self.paper_cards.clone();
                div().px(px(SIDE)).pt(px(16.0)).flex_none().child(
                    div().relative().h(px(48.0)).rounded(px(24.0)).overflow_hidden().flex().items_center()
                        .child(canvas(|_, _, _| {}, move |b, _, _, _| {
                            out.borrow_mut().push(super::emboss_proto::card([b.origin.x.into(), b.origin.y.into(), b.size.width.into(), b.size.height.into(), -24.0]));
                        }).absolute().inset_0())
                        .child(div().absolute().top_0().bottom_0().left(px(6.0)).right(px(6.0)).overflow_hidden().flex().items_center().child(row)),
                )
            } else {
                div().pt(px(16.0)).pb(px(8.0)).flex_none().child(row)
            }
        };

        let mut list = div()
            .id("rec-list")
            // A horizontal page swipe must not scroll the list (gpui maps x→y otherwise).
            .restrict_scroll_to_axis()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.rec.scroll)
            .when(paper, |d| d.pt(px(12.0)).mb(px(bottom)));
        // On paper the list stops above the page dots / nav bar, and fades there.
        let under = if paper { 0.0 } else { bottom };

        // Optional review reminder (only while Tang is open).
        let old = rc::review(&self.rec.recs, ReviewSet::Old, now);
        if !selecting && rc::should_remind(self.state.rec_remind, old.len(), self.state.rec_reminded, now) {
            let n = old.len();
            list = list.child(
                div()
                    .relative()
                    .mx(px(16.0))
                    .mb(px(if paper { 16.0 } else { 8.0 }))
                    .p(px(if paper { 16.0 } else { 12.0 }))
                    .rounded(px(16.0))
                    .map(|d| if paper { d.child(self.rec_bump(24.0)) } else { d.bg(muted(t)) })
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().ty(Type::P).child(format!("{} older than 90 days.", rc::count_label(n))))
                    .child(div().ty(Type::P).font_weight(gpui::FontWeight::BOLD).child("Review"))
                    .child(hit(0.0, 4.0).id("rec-remind").on_click(cx.listener(move |v, _, _w, cx| {
                        v.state.rec_reminded = now;
                        v.save_state(cx);
                        v.rec_start_review(ReviewSet::Old);
                        cx.notify();
                    }))),
            );
        }
        // D6: the notice banner rises in a growing slot (P8 in a P4 slot) and
        // leaves the same way; its text is kept through the exit.
        let rm = self.fx.rm();
        if self.fx.rec_notice.sync(&mut self.fx.a, self.rec.notice.as_ref(), rm) {
            self.icons_moving.set(true);
        }
        if let Some(n) = self.fx.rec_notice.drawn().cloned() {
            let l = self.fx.rec_notice.look(&self.fx.a, self.fx.ds());
            list = list.child(
                tang_ui::enter::wrap(div(), &l)
                    .relative()
                    .max_h(px(160.0 * l.height_k.clamp(0.0, 1.0)))
                    .overflow_hidden()
                    .mx(px(16.0))
                    .mb(px(if paper { 16.0 } else { 8.0 }))
                    .p(px(if paper { 16.0 } else { 12.0 }))
                    .rounded(px(16.0))
                    .map(|d| if paper { d.child(self.rec_bump(24.0)) } else { d.border(px(1.2)).border_color(c(t.text())) })
                    .ty(Type::P)
                    .child(n)
                    .child(hit(0.0, 4.0).id("rec-notice").on_click(cx.listener(|v, _, _w, cx| {
                        v.rec.notice = None;
                        cx.notify();
                    }))),
            );
        }

        // Empty / error states.
        let state_msg = if let Some(e) = &self.rec.error {
            Some((format!("Couldn't read recordings.\n{e}"), true))
        } else if !self.rec.loaded {
            Some(("Loading recordings…".to_string(), false))
        } else if self.rec.recs.is_empty() {
            Some((format!("Not a dang call on tape. {}", source_text(self.rec_is_grapheneos())), false))
        } else if sel.is_empty() {
            Some(("Nothang matches.".to_string(), false))
        } else {
            None
        };
        let no_match = state_msg.as_ref().is_some_and(|(m, _)| m == "Nothang matches.");
        // D7 (P9): loading / empty / error states crossfade (the message rolls)
        // and the block fades out when rows arrive; D11: retry pops in (P8).
        let sm = self.tog(194, 0, state_msg.is_some()).clamp(0.0, 1.0);
        if let Some(m) = &state_msg {
            *self.rec.state_last.borrow_mut() = m.clone();
        }
        let state_msg = if sm > 0.0 { Some(self.rec.state_last.borrow().clone()) } else { None };
        if let Some((msg, retry)) = state_msg {
            let rt_lv = self.tog(196, 0, retry).clamp(0.0, 1.0);
            let cl_lv = self.tog(197, 0, no_match).clamp(0.0, 1.0);
            let retry = rt_lv > 0.0;
            list = list.child(
                div()
                    .opacity(sm)
                    .px(px(24.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(div().ty(Type::P).text_color(c(t.text_dim())).child(self.rolled(195, 0, &msg)))
                    .children(retry.then(|| {
                        div().opacity(rt_lv).ml(px(-12.0)).child(self.icon_btn_disc("rec-retry", "", "Retry", Glyph::Retry, t.accent(), t.bg(), 48.0).on_click(cx.listener(|v, _, _w, cx| {
                            v.rec.error = None;
                            v.rec.access = br::access();
                            v.rec_reload(cx);
                            cx.notify();
                        })))
                    }))
                    // No match: ✕ clears the filter and the search.
                    .children((cl_lv > 0.0).then(|| {
                        div().opacity(cl_lv).ml(px(-12.0)).child(self.icon_btn("rec-clear", "", "Clear", Glyph::Close, t.text(), 48.0).on_click(cx.listener(|v, _, _w, cx| {
                            v.rec.filter = Filter::All;
                            v.rec.query.set_text("");
                            cx.notify();
                        })))
                    })),
            );
        }

        // D10 (P4): filter / search / delete / new recordings: rows FLIP from
        // their old place (bounds from prepaint), new ones grow in (search
        // hits stagger), removed ones close their slot.
        for (k, b) in self.rec.flip_rec.borrow_mut().drain(..) {
            self.rec.flip.record(&k, b);
        }
        let keys: Vec<u64> = groups.iter().flat_map(|(_, idx)| idx.iter().map(|&i| rec_key(&self.rec.recs[i].uri))).collect();
        let (rows, moving) = self.rec.flip.frame(&keys, std::time::Instant::now(), self.motion_k_raw(), tang_ui::pill::reduce_motion());
        if moving {
            self.icons_moving.set(true);
        }
        let fxs: std::collections::HashMap<u64, tang_ui::flip::RowFx> = rows.iter().map(|(k, f)| (*k, *f)).collect();
        // Leaving rows draw (as closing slots) right after the row they followed.
        let mut after: std::collections::HashMap<Option<u64>, Vec<(u64, tang_ui::flip::RowFx)>> = Default::default();
        let mut prev = None;
        for (k, f) in &rows {
            if f.leaving {
                after.entry(prev).or_default().push((*k, *f));
            } else {
                prev = Some(*k);
            }
        }
        let closing = |list: gpui::Stateful<gpui::Div>, key: Option<u64>, flip: &tang_ui::flip::Flip<u64>| -> gpui::Stateful<gpui::Div> {
            let mut list = list;
            for (k, f) in after.get(&key).into_iter().flatten() {
                list = list.child(div().flex_none().h(px(flip.height(k) * f.grow)));
            }
            list
        };
        list = closing(list, None, &self.rec.flip);
        // Rows at their usual (closed) height are laid out once in a box of it,
        // and those more than half a screen away are just that box, empty. Not
        // while rows move, nor for TalkBack or the reveal, which need them all.
        let closed = rows.iter().map(|(k, _)| self.rec.flip.height(k)).filter(|h| *h > 0.0).fold(f32::MAX, f32::min);
        let (view, off) = (self.rec.scroll.bounds(), f32::from(self.rec.scroll.offset().y));
        let sig = [tang_ui::font_scale().to_bits(), f32::from(view.size.width).to_bits(), paper as u32, selecting as u32];
        let same = self.rec.rows_sig.replace(sig) == sig;
        let still = same && !moving && !self.a11y.on() && !self.rec.reveal.get().0 && f32::from(view.size.height) > 0.0;
        let built_at = still.then_some(off);
        // Where a row is now: where its probe last saw it, moved by the scroll since.
        let since = off - self.rec.painted_off.get();
        let far = |b: [f32; 4]| { let (y, vh) = (b[1] - f32::from(view.origin.y) + since, f32::from(view.size.height)); y + b[3] < -0.5 * vh || y > 1.5 * vh };
        for (day, idx) in groups {
            list = list.child(caps(&day, t).when(paper, |d| d.flex_none().mb(px(8.0))));
            for i in idx {
                let key = rec_key(&self.rec.recs[i].uri);
                let fx = fxs.get(&key).copied().unwrap_or(tang_ui::flip::RowFx::REST);
                let probe = super::flip_probe((self.rec.flip_rec.clone(), key), fx);
                let h = self.rec.flip.height(&key);
                let plain = still && fx.is_rest() && (h - closed).abs() < 0.5 && self.rec.playing.as_deref() != Some(self.rec.recs[i].uri.as_str());
                if plain && self.rec.flip.last(&key).is_some_and(|b| far(b)) {
                    // motion: static (an off-screen slot keeper)
                    list = closing(list.child(div().relative().flex_none().h(px(h)).child(probe)), Some(key), &self.rec.flip);
                    continue;
                }
                let row = self.rec_row_view(t, i, cx);
                if plain {
                    let el = div().relative().child(row).child(probe).into_any_element();
                    list = closing(list.child(super::boxed(el).w_full().h(px(h)).flex_none()), Some(key), &self.rec.flip);
                    continue;
                }
                list = list.child(if fx.is_rest() {
                    div().relative().child(row).child(probe)
                } else {
                    div().relative()
                        // Clip only while the slot grows / closes (never during a pure move), from its measured height.
                        .when(fx.grow < 1.0, |d| d.max_h(px({ let h = self.rec.flip.height(&key); if h > 0.0 { h } else { 400.0 } } * fx.grow)).overflow_hidden())
                        .child(div().relative().left(px(fx.dx)).top(px(fx.dy)).opacity(fx.alpha).child(row).child(probe))
                });
                list = closing(list, Some(key), &self.rec.flip);
            }
            list = list.child(div().h(px(8.0)).flex_none());
        }
        list = list.child(div().h(px(if selecting { 96.0 } else { 24.0 } + under)).flex_none());

        // D8 (P8 rise + P10): the action bar rises from the bottom and sinks
        // with its last selection; the buttons dim while nothing is selected.
        let bar_lv = self.tog(198, 0, self.rec.select.is_some()).clamp(0.0, 1.0);
        if let Some(s) = &self.rec.select {
            *self.rec.select_last.borrow_mut() = s.clone();
        }
        let sel_snapshot = (bar_lv > 0.0).then(|| self.rec.select.clone().unwrap_or_else(|| self.rec.select_last.borrow().clone()));
        let bar = sel_snapshot.as_ref().map(|s| {
            let uris: Vec<String> = s.iter().cloned().collect();
            let mimes: Vec<String> = self.rec.recs.iter().filter(|r| s.contains(&r.uri)).map(|r| r.mime.clone()).collect();
            let mime = if mimes.iter().all(|m| Some(m) == mimes.first()) { mimes.first().cloned().unwrap_or_default() } else { "audio/*".into() };
            let share_uris = uris.clone();
            let n = uris.len();
            let dim = 1.0 - 0.5 * self.tog(199, 0, n == 0).clamp(0.0, 1.0);
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .map(|d| if paper {
                    // Paper pushed up through the list, like the feed's + (only one thing does at a time).
                    let [h, s, l] = gpui_wgpu::emboss::TALL_MARK;
                    d.left(px(SIDE)).right(px(SIDE)).bottom(px(bottom + 12.0)).h(px(64.0)).px(px(8.0)).rounded(px(24.0))
                        .child(self.rec_bump(24.0 + super::emboss_proto::TALL))
                        .child(div().absolute().inset_0().bg(gpui::Hsla { h: 0.0, s: 0.0, l: 0.5, a: 0.004 }).border_1().border_color(gpui::Hsla { h, s, l, a: 0.004 }))
                } else {
                    d.pt(px(16.0)).pb(px(16.0 + bottom)).px(px(16.0)).bg(c(t.surface())).border_t(px(1.2)).border_color(c(t.text()))
                })
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .occlude()
                .mb(px(-(if paper { 96.0 + bottom } else { 96.0 }) * (1.0 - bar_lv)))
                .opacity(bar_lv)
                .child(self.icon_btn("rec-share", "", "Share", Glyph::Share, t.text(), 48.0).opacity(dim).on_click(cx.listener(move |_v, _, _w, _cx| {
                    if !share_uris.is_empty() {
                        let u: Vec<&str> = share_uris.iter().map(String::as_str).collect();
                        br::share(&u, &mime);
                    }
                })))
                .child(self.icon_btn("rec-trash", "", "Delete", Glyph::Uninstall, t.danger(), 48.0).opacity(dim).on_click(cx.listener(move |v, _, _w, cx| {
                    if !uris.is_empty() {
                        v.rec_trash(uris.clone());
                        cx.notify();
                    }
                })))
        });

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(search.map(|el| if search_lv >= 1.0 { el.into_any_element() } else { div().flex_none().h(px(if paper { 60.0 } else { 56.0 } * search_lv)).overflow_hidden().opacity(search_lv).child(el).into_any_element() }))
            .child(chips)
            .child(self.rec_edges(super::boxed(list.into_any_element()).flex_1().min_h_0().into_any_element(), bottom))
            // A fling scrolls without rebuilding: build again before the empty slots show.
            .child({
                let (scroll, this, painted) = (self.rec.scroll.clone(), cx.entity().downgrade(), self.rec.painted_off.clone());
                canvas(|_, _, _| {}, move |_, _, _, app| {
                    painted.set(scroll.offset().y.into());
                    if built_at.is_some_and(|o| (f32::from(scroll.offset().y) - o).abs() > 0.2 * f32::from(scroll.bounds().size.height)) {
                        let this = this.clone();
                        app.defer(move |app| { let _ = this.update(app, |_, cx| cx.notify()); });
                    }
                }).absolute().size_0()
            })
            .children(bar)
            .into_any_element()
    }

    fn rec_row_view(&self, t: &Theme, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let r = &self.rec.recs[i];
        let uri = r.uri.clone();
        let playing = self.rec.playing.as_deref() == Some(r.uri.as_str()) && self.rec.select.is_none();
        let st = match &self.rec.select {
            Some(s) if s.contains(&r.uri) => RecRowState::Selected,
            Some(_) => RecRowState::Selecting,
            None if playing => RecRowState::Playing,
            None => RecRowState::Default,
        };
        let head_uri = uri.clone();
        let paper = self.rec_paper();
        // The play key sits in a round well pressed into the card.
        let head = rec_row_head(t, st, &row_data(r, playing && self.rec.pos.playing), paper.then(|| self.rec_bump(-20.0)))
            .id(("rec-head", i))
            .on_click(cx.listener(move |v, _, _w, cx| {
                v.rec_tap(&head_uri, cx);
                cx.notify();
            }));
        // Touch long press → select mode (same recogniser as result rows).
        let entity = cx.entity().downgrade();
        let lp_uri = uri.clone();
        let lp = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                let (entity, uri) = (entity.clone(), lp_uri.clone());
                window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                    // Only the 64 dp head starts selecting; presses on the
                    // expanded player (knob, pills) are left alone.
                    let in_head = e.start_position.y < bounds.origin.y + px(64.0);
                    if !phase.bubble() || e.phase != TouchPhase::Started || !visible.contains(&e.start_position) || !in_head {
                        return;
                    }
                    if let Some(entity) = entity.upgrade() {
                        let took = entity.update(cx, |v, cx| {
                            if v.rec_active() && v.rec.page == Page::List && !v.rec.menu {
                                v.rec_long_press(&uri);
                                cx.notify();
                                return true;
                            }
                            false
                        });
                        if took {
                            // The overlay swallows the gesture: home tiles
                            // underneath must not open their popup.
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let mut card = if paper {
            div().w_full().flex().flex_col().rounded(px(24.0)).relative().child(self.rec_bump(24.0)).child(head)
        } else {
            rec_row_card(t, st).relative().child(head)
        };
        // D9: the now-playing player opens out of its row and folds back (P4
        // slot GROW + α), instead of appearing at once.
        let pl = self.tog(193, rec_key(&r.uri), playing).clamp(0.0, 1.0);
        if pl > 0.0 && !playing {
            card = card.child(div().max_h(px(240.0 * pl)).overflow_hidden().opacity(pl).child(self.rec_player_view(t, r, cx)));
        }
        if playing {
            let cell = self.rec.card.clone();
            card = card.child(div().max_h(px(if pl >= 1.0 { 2000.0 } else { 240.0 * pl })).overflow_hidden().opacity(pl).child(self.rec_player_view(t, r, cx))).child(
                canvas(|_, _, _| {}, move |b, _, _, _| cell.set(Some((b.origin.y.into(), b.bottom().into())))).absolute().inset_0(),
            );
        }
        // motion: static (an invisible probe canvas)
        let reveal = (st == RecRowState::Selected).then(|| {
            let cell = self.rec.reveal.clone();
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    if let (true, None) = cell.get() {
                        cell.set((true, Some(b.origin.y.into())));
                        window.refresh();
                    }
                },
            )
            .absolute()
            .inset_0()
        });
        div().mx(px(16.0)).mb(px(if paper { 16.0 } else { 8.0 })).relative().child(card).child(lp).children(reveal).into_any_element()
    }

    /// Expanded row: waveform with scrub knob, elapsed / total, action pills.
    fn rec_player_view(&self, t: &Theme, r: &Recording, cx: &mut Context<Self>) -> gpui::Div {
        let dur = self.rec.pos.duration_ms.max(r.duration_ms).max(1);
        let frac = (self.rec.pos.pos_ms as f32 / dur as f32).clamp(0.0, 1.0);
        let bars = rc::resample(self.rec.waves.get(&r.uri).map(Vec::as_slice).unwrap_or(&[]), rc::WAVE_BARS);
        let (accent, rest, knob, shadow) = (c(t.accent()), muted(t), c(t.text()), c(t.accent()));
        let paper = self.rec_paper();
        let wave_cell = self.rec.wave.clone();
        let wave = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let x0: f32 = b.origin.x.into();
                let w: f32 = b.size.width.into();
                let y0: f32 = b.origin.y.into();
                let h: f32 = b.size.height.into();
                wave_cell.set((x0, w));
                let n = bars.len().max(1) as f32;
                let step = w / n;
                for (k, &v) in bars.iter().enumerate() {
                    let bh = 6.0 + (h - 10.0) * v as f32 / 255.0;
                    let bx = x0 + k as f32 * step;
                    let done = (k as f32 + 0.5) / n <= frac;
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(gpui::point(px(bx), px(y0 + (h - bh) / 2.0)), gpui::size(px((step - 2.0).max(1.0)), px(bh))),
                        if done { accent } else { rest },
                    ).corner_radii(px(1.5)));
                }
                // Scrub knob (16 dp, text fill, accent hard shadow 2).
                let kx = x0 + frac * w;
                let ky = y0 + h / 2.0;
                for (dx, col) in [(2.0, shadow), (0.0, knob)].into_iter().skip(paper as usize) {
                    window.paint_quad(
                        gpui::fill(gpui::Bounds::new(gpui::point(px(kx - 8.0 + dx), px(ky - 8.0 + dx)), gpui::size(px(16.0), px(16.0))), col)
                            .corner_radii(px(8.0)),
                    );
                }
            },
        )
        .size_full();
        // Touch drags arrive as scroll-wheel pans. Element scroll listeners
        // follow hover (the last tap), so match the pan's start position
        // against the waveform bounds, like the settings sliders.
        let entity = cx.entity().downgrade();
        let pan = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let down = entity.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _w, cx| {
                    if phase.bubble() && b.contains(&e.position) {
                        if let Some(v) = down.upgrade() {
                            v.update(cx, |v, _| v.rec.scrub_done = None);
                        }
                    }
                });
                let entity = entity.clone();
                window.on_mouse_event(move |e: &ScrollWheelEvent, phase, _w, cx| {
                    if !phase.bubble() || !b.contains(&e.position) {
                        return;
                    }
                    let Some(entity) = entity.upgrade() else { return };
                    cx.stop_propagation();
                    entity.update(cx, |v, cx| {
                        let ended = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
                        if e.touch_phase == TouchPhase::Started {
                            // A new gesture: momentum swallowing is over.
                            v.rec.scrub_done = None;
                        }
                        if v.rec.scrub_done == Some(e.position) {
                            if ended {
                                v.rec.scrub_done = None;
                            }
                            return;
                        }
                        if v.rec.scrub_pan.is_some_and(|(p, _)| p != e.position) {
                            v.rec.scrub_pan = None;
                        }
                        let dx: f32 = e.delta.pixel_delta(px(16.0)).x.into();
                        let (start, acc) = v.rec.scrub_pan.get_or_insert((e.position, 0.0));
                        *acc += dx;
                        let x = f32::from(start.x) + *acc;
                        if ended {
                            v.rec.scrub_pan = None;
                            v.rec.scrub_done = Some(e.position);
                            v.rec_scrub_end(Some(x));
                        } else {
                            v.rec_scrub_move(x);
                        }
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0();
        let scrub_hit = hit(0.0, 8.0)
            .id("rec-wave")
            .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, _w, cx| {
                cx.stop_propagation();
                v.rec_scrub_move(e.position.x.into());
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _w, cx| {
                if e.pressed_button == Some(MouseButton::Left) && v.rec.scrubbing {
                    v.rec_scrub_move(e.position.x.into());
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, e: &MouseUpEvent, _w, cx| {
                v.rec_scrub_end(Some(e.position.x.into()));
                cx.notify();
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _e: &MouseUpEvent, _w, cx| {
                v.rec_scrub_end(None);
                cx.notify();
            }))
            .child(pan);
        let scrub = div().relative().mx(px(16.0)).mt(px(16.0)).h(px(32.0)).child(wave).child(scrub_hit);
        let times = div()
            .mx(px(16.0))
            .mt(px(4.0))
            .h(px(16.0))
            .flex()
            .justify_between()
            .ty(Type::Details)
            .text_color(c(t.text_dim()))
            .child(rc::fmt_duration(self.rec.pos.pos_ms))
            .child(rc::fmt_duration(dur));

        let speed = rc::speed_label(if self.rec.speed == 0.0 { 1.0 } else { self.rec.speed });
        // Speed stays a text chip (its value is the label); Share, Open in…,
        // Note and Delete are icon buttons ("prefer icons to text").
        let (uri, mime, name) = (r.uri.clone(), r.mime.clone(), r.display_name.clone());
        let note = r.note.clone();
        let speed_chip = div().id(("rec-act", 0usize)).relative().flex_none().w(px(4.0 * CHAR_W + 16.0)).h(px(32.0)).rounded(px(16.0))
            .map(|d| if paper { d.child(self.rec_bump(-16.0)) } else { d.border(px(1.2)).border_color(c(t.text())).bg(c(t.bg())) }).text_color(c(t.text())).ty(Type::P)
            .flex().items_center().justify_center().whitespace_nowrap().child(speed.to_string())
            .child(hit(2.0, 8.0).id("rec-speed-hit").on_click(cx.listener(|v, _, _w, cx| {
                v.rec.speed = rc::next_speed(if v.rec.speed == 0.0 { 1.0 } else { v.rec.speed });
                br::speed(v.rec.speed);
                cx.notify();
            })));
        let (u1, m1, u2, m2, u3) = (uri.clone(), mime.clone(), uri.clone(), mime, uri);
        let actions = div().mx(px(12.0)).mt(px(8.0)).mb(px(8.0)).h(px(48.0)).flex().items_center().gap(px(4.0))
            .child(speed_chip)
            .child(div().flex_1())
            .child(self.icon_btn("rec-act-share", name.clone(), "Share", Glyph::Share, t.text(), 48.0).on_click(cx.listener(move |_v, _, _w, cx| { br::share(&[u1.as_str()], &m1); cx.notify(); })))
            .child(self.icon_btn("rec-act-open", name.clone(), "Open in…", Glyph::Open, t.text(), 48.0).on_click(cx.listener(move |_v, _, _w, cx| { br::open(&u2, &m2); cx.notify(); })))
            .child(self.icon_btn("rec-act-note", name.clone(), "Note", Glyph::Edit, t.text(), 48.0).on_click(cx.listener(move |v, _, _w, cx| {
                v.rec.note_buf = text_input::single(&note.clone().unwrap_or_default(), text_input::cap::REC);
                v.rec_focus(Focus::Note(name.clone()));
                cx.notify();
            })))
            .child(self.icon_btn("rec-act-del", r.display_name.clone(), "Delete", Glyph::Uninstall, t.danger(), 48.0).on_click(cx.listener(move |v, _, _w, cx| { v.rec_trash(vec![u3.clone()]); cx.notify(); })));
        // motion: static (the note line itself grows in via tog 203)
        let mut note_field = matches!(&self.rec.focus, Focus::Note(n) if *n == r.display_name).then(|| {
            let style = tang_ui::text_field::TextFieldStyle::from_theme(t);
            let field = self.text_field_el("rec-note-field", FocusedField::RecNote, &style, "Jot sumthang, Enter saves it", cx);
            // Text field · Pill: ✓ (or the keyboard ✓) saves the note.
            self.pill_field("rec-note", "rec-note-done", FocusedField::RecNote, field, 1.0, true, cx).into_any_element()
        });
        let note_line = match &self.rec.focus {
            Focus::Note(n) if *n == r.display_name => Some((self.rec.note_buf.text().to_string(), true)),
            _ => r.note.clone().map(|n| (n, false)),
        };
        div()
            .flex()
            .flex_col()
            .child(scrub)
            .child(times)
            .child(actions)
            .children({
                // D11 (P4): the note line grows in / closes; its text rolls.
                let nl = self.tog(203, rec_key(&r.uri), note_line.is_some()).clamp(0.0, 1.0);
                if let Some(x) = &note_line { *self.rec.note_last.borrow_mut() = x.clone(); }
                (nl > 0.0).then(|| (note_line.clone().unwrap_or_else(|| self.rec.note_last.borrow().clone()), nl))
            }.map(|((n, editing), nl)| {
                // Editing: the pill is the box, so the old note box (fill and
                // padding) folds away on its own level instead of nesting.
                let box_lv = 1.0 - self.tog(253, rec_key(&r.uri), editing).clamp(0.0, 1.0);
                div()
                    .max_h(px(160.0 * nl))
                    .overflow_hidden()
                    .opacity(nl)
                    .mx(px(16.0))
                    .mb(px(16.0))
                    .px(px(12.0 * box_lv))
                    .py(px(8.0 * box_lv))
                    .rounded(px(12.0))
                    .when(!paper, |d| d.bg(tang_ui::enter::fade(gpui::Rgba::from(ca(t.text(), 0x10)), box_lv)))
                    .ty(Type::P)
                    .child(match note_field.take() {
                        Some(f) if editing => f,
                        _ => n.into_any_element(),
                    })
            }))
    }

    fn rec_start_review(&mut self, set: ReviewSet) {
        let idx = rc::review(&self.rec.recs, set, now_local());
        if self.rec.playing.take().is_some() {
            br::stop();
        }
        self.rec.filter = Filter::All;
        self.rec.query.set_text("");
        self.rec.page = Page::List;
        self.rec.select = Some(idx.iter().map(|&i| self.rec.recs[i].uri.clone()).collect());
        self.rec.scroll.set_offset(gpui::Point::default());
        self.rec.reveal.set((!idx.is_empty(), None));
    }

    fn rec_access_view(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let all = !self.rec.choose_folder;
        let a = self.rec.access;
        let paper = self.rec_paper();
        let bump = |r: f32| self.rec_bump(r);
        let option = |id: &'static str, title: &'static str, desc: &'static str, on: bool, granted: bool| {
            div()
                .id(id)
                .mx(px(16.0))
                .mb(px(if paper { 16.0 } else { 12.0 }))
                .p(px(16.0))
                .rounded(px(16.0))
                .map(|d| if paper { d.relative().child(bump(24.0)) } else {
                    d.bg(c(t.surface())).border(px(if on { 2.0 } else { 1.2 })).border_color(c(if on { t.accent() } else { t.text() }))
                        .when(on, |d| d.shadow(hard_shadow(t.accent(), 3.0, 3.0)))
                })
                .flex()
                .gap(px(12.0))
                .child(
                    div()
                        .mt(px(2.0))
                        .size(px(18.0))
                        .flex_none()
                        .rounded(px(9.0))
                        .border(px(1.5))
                        .border_color(c(t.text()))
                        .when(on, |d| d.bg(c(t.accent()))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(div().ty(Type::H4).font_weight(gpui::FontWeight::SEMIBOLD).child(if granted { format!("{title} ✓") } else { title.to_string() }))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(desc)),
                )
        };
        let toggle_row = |id: &'static str, title: &'static str, desc: &'static str, on: bool| {
            div()
                .id(id)
                .px(px(24.0))
                .min_h(px(48.0))
                .mb(px(8.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().ty(Type::H4).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                        .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(desc)),
                )
                .child(self.toggle_view(id, on))
        };
        let names_on = self.state.rec_names && a.contacts;
        let dir_on = self.state.rec_direction && a.call_log;
        let cta = if all { if a.all_audio { "Done" } else { "Allow all audio…" } } else if a.folder { "Pick another folder…" } else { "Pick a folder…" };
        div()
            .id("rec-access")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.rec_edges(
                div()
                    .id("rec-access-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    // First run has no list to go back to (render cr_access
                    // has no chevron); system Back still closes.
                    .children((self.tog(201, 0, a.any()) > 0.0).then(|| {
                        // A15: the access page's back chevron pops in / out (P8).
                        let b = self.tog(201, 0, a.any()).clamp(0.0, 1.0);
                        div()
                            .id("rec-access-back")
                            .opacity(b)
                            .size(px(48.0 * b))
                            .relative()
                            .map(|d| if paper { d.flex_none().ml(px(SIDE)).mt(px(12.0)).mb(px(16.0)).when(b >= 0.5, |d| d.child(bump(24.0))) } else { d.ml(px(4.0)) })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(rec_glyph(RecGlyph::Back, c(t.text()), 24.0))
                            .on_click(cx.listener(|v, _, _w, cx| {
                                v.rec_back();
                                cx.notify();
                            }))
                    }))
                    .child(div().h(px(24.0 * (1.0 - self.tog(201, 0, a.any()).clamp(0.0, 1.0)))))
                    .child(div().px(px(if paper { SIDE } else { 24.0 })).map(|d| if paper { d.ty(Type::H1) } else { d.ty(Type::H2).font_weight(gpui::FontWeight::BOLD) }).child("Call recordings"))
                    .child(
                        div()
                            .px(px(if paper { SIDE } else { 24.0 }))
                            .pt(px(8.0))
                            .pb(px(24.0))
                            .ty(Type::P)
                            .text_color(c(t.text_dim()))
                            .child(format!("{} Tang can show, play and tidy them up.", source_text(self.rec_is_grapheneos()))),
                    )
                    .child(
                        option(
                            "rec-opt-all",
                            "Allow all audio",
                            "Recommended. Read-only access to audio files (music too). Tang only looks in the call recordings folder and never uploads a thang.",
                            all,
                            a.all_audio,
                        )
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.rec.choose_folder = false;
                            cx.notify();
                        })),
                    )
                    .child(
                        option(
                            "rec-opt-folder",
                            "Grant one folder only",
                            "Least access, where the system allows it. GrapheneOS / Android 11+ refuse Recordings/CallRecordings in the picker (\u{201c}Can't use this folder\u{201d}); this works only for a vendor app's own folder.",
                            !all,
                            a.folder,
                        )
                        .on_click(cx.listener(|v, _, _w, cx| {
                            v.rec.choose_folder = true;
                            cx.notify();
                        })),
                    )
                    .child(div().pt(px(12.0)).child(caps("Extra twang", t)))
                    .child(toggle_row("rec-t-names", "Show contact names", "Contacts permission · names instead of numbers", names_on).on_click(
                        cx.listener(|v, _, _w, cx| {
                            v.state.rec_names = !(v.state.rec_names && v.rec.access.contacts);
                            if v.state.rec_names && !v.rec.access.contacts {
                                br::request_permission(Permission::Contacts);
                            }
                            v.save_state(cx);
                            v.rec_reload(cx);
                            cx.notify();
                        }),
                    ))
                    .child(toggle_row("rec-t-dir", "Show call direction", "Call log permission · matched by time and number", dir_on).on_click(
                        cx.listener(|v, _, _w, cx| {
                            v.state.rec_direction = !(v.state.rec_direction && v.rec.access.call_log);
                            if v.state.rec_direction && !v.rec.access.call_log {
                                br::request_permission(Permission::CallLog);
                            }
                            v.save_state(cx);
                            v.rec_reload(cx);
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .mx(px(16.0))
                            .mt(px(8.0))
                            .mb(px(24.0))
                            .p(px(16.0))
                            .rounded(px(16.0))
                            .map(|d| if paper { d.relative().child(bump(24.0)) } else { d.bg(muted(t)) })
                            .ty(Type::P)
                            .child("Recording laws differ by place. GrapheneOS leaves tellin' the other party to you."),
                    ).into_any_element(),
                0.0,
            ))
            .child(
                (if paper {
                    div().id("rec-cta").relative().h(px(48.0)).rounded(px(24.0)).flex().items_center().justify_center().active(|d| d.opacity(0.7))
                        .children(self.a11y.mark("rec-cta", tang_core::a11y::Role::Button, cta, tang_core::a11y::flag::CLICKABLE))
                        .child(bump(24.0)).child(key_label(t, cta))
                } else {
                    self.btn(tang_ui::button("rec-cta", cta).label_type(Type::H4), false)
                })
                    .when(paper, |d| d.mt(px(16.0)))
                    .mx(px(16.0))
                    .mb(px(16.0 + bottom))
                    .flex_none()
                    .on_click(cx.listener(move |v, _, _w, cx| {
                        if all {
                            if v.rec.access.all_audio {
                                v.rec.page = Page::List;
                            } else {
                                br::request_permission(Permission::AllAudio);
                            }
                        } else {
                            br::pick_folder();
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn rec_storage_view(&mut self, t: &Theme, bottom: f32, cx: &mut Context<Self>) -> AnyElement {
        let now = now_local();
        let s = rc::storage(&self.rec.recs, now);
        let paper = self.rec_paper();
        let total = (s.contacts + s.unknown + s.old).max(1) as f32;
        let segs = [("Contacts", s.contacts, c(t.accent())), ("Strangers", s.unknown, c(t.danger())), ("Older than 90 days", s.old, c(t.text_dim()))];
        let bar = div().mx(px(16.0)).mt(px(24.0)).h(px(24.0)).flex().gap(px(4.0)).flex_none().when(paper, |d| d.relative().rounded(px(12.0)).p(px(6.0)).child(self.rec_bump(-12.0))).children(
            segs.iter().filter(|x| x.1 > 0).map(|&(_, v, col)| div().flex_grow(v as f32 / total).flex_basis(px(0.0)).min_w(px(8.0)).h_full().rounded(px(6.0)).bg(col)),
        );
        let legend = div().px(px(24.0)).pt(px(12.0)).flex().flex_col().gap(px(8.0)).children(segs.iter().map(|&(n, v, col)| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().size(px(12.0)).rounded(px(2.0)).bg(col))
                .child(div().ty(Type::P).child(format!("{n} · {}", rc::fmt_size(v))))
        }));
        let mut body = div()
            .id("rec-storage")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .when(paper, |d| d.mb(px(bottom)))
            .flex()
            .flex_col()
            .child(bar)
            .child(legend)
            .child(div().h(px(16.0)));
        for (k, set) in ReviewSet::ALL.iter().enumerate() {
            let idx = rc::review(&self.rec.recs, *set, now);
            let d = if idx.is_empty() { "nothang here".to_string() } else { format!("{} · {}", rc::count_label(idx.len()), rc::fmt_size(rc::total_size(&self.rec.recs, &idx))) };
            let set = *set;
            body = body.child(
                div()
                    .mx(px(16.0))
                    .mt(px(if paper { 16.0 } else { 12.0 }))
                    .min_h(px(72.0))
                    .px(px(16.0))
                    .rounded(px(16.0))
                    .map(|d| if paper { d.relative().child(self.rec_bump(24.0)) } else { d.bg(c(t.surface())).border(px(1.2)).border_color(c(t.text())) })
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(div().ty(Type::P).font_weight(gpui::FontWeight::SEMIBOLD).child(set.label()))
                            .child(div().ty(Type::Details).text_color(c(t.text_dim())).child(d)),
                    )
                    .children((self.tog(202, k as u64, !idx.is_empty()) > 0.0).then(|| {
                        // D11 (P8): a cleanup set's Review button pops in / out.
                        let b = self.tog(202, k as u64, !idx.is_empty()).clamp(0.0, 1.0);
                        div()
                            .relative()
                            .opacity(b)
                            .h(px(32.0))
                            .w(px(80.0 * b))
                            .rounded(px(16.0))
                            .map(|d| if paper { d.when(b >= 0.5, |d| d.child(self.rec_bump(-16.0))) } else { d.bg(muted(t)) })
                            .ty(Type::P)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("Review")
                            .child(hit(0.0, 8.0).id(("rec-review", k)).on_click(cx.listener(move |v, _, _w, cx| {
                                v.rec_start_review(set);
                                cx.notify();
                            })))
                    })),
            );
        }
        let remind = self.state.rec_remind;
        body = body
            .child(
                div()
                    .id("rec-remind-t")
                    .px(px(24.0))
                    .pt(px(24.0))
                    .min_h(px(48.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().flex_1().ty(Type::P).font_weight(gpui::FontWeight::SEMIBOLD).child("Holler about old recordings"))
                    .child(self.toggle_view("rec-remind", remind))
                    .on_click(cx.listener(|v, _, _w, cx| {
                        v.state.rec_remind = !v.state.rec_remind;
                        v.save_state(cx);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .px(px(24.0))
                    .pt(px(8.0))
                    .ty(Type::Details)
                    .text_color(c(t.text_dim()))
                    .child("Tang never deletes a thang on its own. Every cleanup ends at Android's trash prompt, and you got 30 days to get it back."),
            );
        if self.rec.phone_settings == Some(true) {
            body = body.child(
                div()
                    .id("rec-phone")
                    .mx(px(16.0))
                    .mt(px(24.0))
                    .h(px(48.0))
                    .rounded(px(16.0))
                    .map(|d| if paper { d.relative().active(|d| d.opacity(0.7)).child(self.rec_bump(24.0)) } else { d.border(px(1.2)).border_color(c(t.text())) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .ty(Type::P)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Recording settings (Phone app) ↗")
                    .on_click(cx.listener(|_v, _, _w, _cx| {
                        br::open_phone_settings();
                    })),
            );
        }
        body = body.child(div().h(px(24.0 + if paper { 0.0 } else { bottom })).flex_none());
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.rec_header(t, "Storage & cleanup", format!("{} in {}", rc::fmt_size(s.total), rc::count_label(s.count)), cx))
            .child(self.rec_edges(body.into_any_element(), bottom))
            .into_any_element()
    }
}
