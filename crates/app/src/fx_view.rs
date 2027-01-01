//! Enter/exit presences of `LauncherView`'s overlays and pages
//! (docs/specs/motion-entrances.md). One `Animator` for the view, ticked by
//! the window `FrameClock`; every `Fx` is synced from state at the top of
//! render, before the tick, so a handler's change starts on this frame.
//!
//! Overlays keep their `Option` / flag semantics: handlers still `take()` or
//! clear them (HOME and Back included, B17 / B18), and the `Fx` keeps a
//! snapshot so the overlay is drawn through its exit. While exiting, the
//! snapshot is swapped back into the field for the duration of the view call
//! only (render-time), and an occluding cover keeps the fading overlay's own
//! handlers from firing (its state is already gone).

use gpui::{div, prelude::*, AnyElement};
use tang_android_bridge::{events::PinRequest, widget_providers::Provider};
use tang_ui::enter::{wrap, Animator, Corner, Flag, Fx, Look, MotionEnv, Pattern};
use tang_motion::{Dir, Transition};

use super::edit_view::{Confirm, Edit};
use super::{AppId, DropTarget, HomeMenu, IconPicker, LauncherView, WeatherSheet};

type Pt = gpui::Point<gpui::Pixels>;

/// Single-element sheets carry their scrim inside the element: they rise a
/// quarter of P2's travel (24 dp in, 16 dp out) so the scrim's top edge never
/// shows a band (gpui can't move the card without its scrim there).
pub(crate) const SHEET_IN_ONE: f32 = 0.25;

/// How an overlay's elements are styled while it moves.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Layers {
    /// Element 0 is a full-screen scrim (α only, P7); the rest take the pattern.
    ScrimFirst,
    /// One element with its scrim inside (see [`SHEET_IN_ONE`]).
    One,
    /// Every element takes the pattern.
    All,
    /// A full-screen push whose own rows are under every tap (settings,
    /// recordings, edit): blocked for its short exit so a tap meant for home
    /// can't hit a fading row's handler.
    Push,
}

/// Per-view motion state: the animator and every overlay presence.
pub(crate) struct Motion {
    pub a: Animator,
    pub env: MotionEnv,
    // B1 home long-press menu (P3 + P7)
    pub home_menu: Fx<HomeMenu>,
    // B2 widget menu (P3)
    pub widget_menu: Fx<Pt>,
    // B3 lowdown menu (P3)
    pub lowdown_menu: Fx<Pt>,
    // B6 weather details (P3)
    pub weather_details: Flag,
    // Phase 9 Day sheet
    pub day_sheet: Flag,
    // B7 weather sheet (P2)
    pub weather_sheet: Fx<WeatherSheet>,
    pub calendars: Fx<super::calendars_view::CalSheet>,
    // Config import diff sheet (P2)
    pub config_import: Fx<super::backup_view::ImportSheet>,
    // Calendars sheet pages (P1 push inside the sheet)
    pub cal_page: OnChange<super::calendars_view::CalScreen>,
    // B8 icon picker (P2)
    pub icon_picker: Fx<IconPicker>,
    // A12 widget picker (P2 full height)
    pub widget_picker: Fx<Vec<Provider>>,
    // B9 pin sheet (P2)
    pub pin: Fx<PinRequest>,
    // B4 folder menu (P3)
    pub folder_menu: Fx<(String, Pt)>,
    // B5 folder remove confirm (P2 + P7)
    pub folder_remove: Fx<String>,
    // A4 shape picker (P2)
    pub shape_picker: Flag,
    // B13 drop bar (P8 rise from the top)
    pub drop_bar: Fx<Vec<DropTarget>>,
    // B10 widget resize overlay (P3): (id, rect)
    pub widget_edit: Fx<(i32, [f32; 4])>,
    // Lifted widget ghost (picker drag / move): pops in under the finger, fades where it lands
    pub wdrag: Fx<[f32; 4]>,
    // Its drop footprint (rect, fits): fades in / out on and off the grid
    pub wdrag_cell: Fx<([f32; 4], bool)>,
    // Dropped Android widget awaiting bind / configure: placeholder in its slot
    pub wdrag_pending: Fx<[f32; 4]>,
    // B15 app preview (P3 + P7)
    pub preview: Fx<(AppId, tang_core::layout::Instance, Pt)>,
    // A8 add-page sheet, A9 theme picker, A10 edit confirm (P2 over edit)
    pub edit_add: Flag,
    pub edit_picker: Fx<Option<String>>,
    pub edit_confirm: Fx<Confirm>,
    // Rename workspace sheet (P2 over edit)
    pub edit_rename: Flag,
    // B11 recordings overflow menu (P3), B12 feed item menu (P3 + P7)
    pub rec_menu: Flag,
    pub feed_menu: Fx<usize>,
    // A1 settings (P1 from the right), A13 recordings overlay (P1), A6 edit screen (P2 full height)
    pub settings: Flag,
    pub rec: Flag,
    pub edit: Fx<Edit>,
    // C31 safe mode (P9 full screen): the presence lives above render's early return
    pub safe: Flag,
    // C4 home hidden while typing (§5.2: P9 / Swap)
    pub home: Flag,
    // C3 far page jump (§5.3): the target page comes in from ±96 dp with α (PAGE).
    pub jump: tang_motion::SpringRef<f32>,
    pub jump_dir: f32,
    /// Pill chrome α on the page the far jump left (blended to the target's).
    pub jump_chrome_from: f32,
    // C12 results card with recording rows (P8 rise)
    pub rec_card: Flag,
    // A16 / A17 feed: reader push / list pop, sub-screen sheets (P2)
    pub feed_screen: OnChange<bool>,
    pub feed_sheet: Fx<super::feed_view::Screen>,
    // Read this thang: mini player (P8 rise), the sentence highlight crossfade (P9: the old
    // sentence fades out while the new one fades in) and the player's play/pause text (P5)
    pub feed_speak: Flag,
    pub feed_speak_hl: tang_ui::enter::Swap<Option<usize>>,
    pub feed_speak_lbl: tang_ui::enter::Swap<bool>,
    // C33 slider readouts (P5 roll; thumb stays 1:1): [Cols, DockIcons, ReadRate]
    pub slider: [tang_ui::enter::Swap<u32>; 3],
    // C20 wordmark text (P5, sequenced)
    pub wordmark: tang_ui::enter::Swap<String>,
    // D6 rec notice banner (P4 slot + P8)
    pub rec_notice: Fx<String>,
    // A14 rec sub-pages (P1)
    pub rec_page: OnChange<u8>,
}

impl Motion {
    pub fn new() -> Self {
        let pop = Pattern::Popover { anchor: Corner::TopLeft };
        let mut a = Animator::with_capacity(64, 8);
        let jump = a.spring(1.0f32, tang_motion::tokens::PAGE, tang_motion::Unit::Progress);
        let slider = [tang_ui::enter::Swap::text(&mut a, 0), tang_ui::enter::Swap::text(&mut a, 0), tang_ui::enter::Swap::text(&mut a, 0)];
        let wordmark = tang_ui::enter::Swap::text(&mut a, String::new());
        let feed_speak_hl = tang_ui::enter::Swap::new(&mut a, None);
        let feed_speak_lbl = tang_ui::enter::Swap::text(&mut a, false);
        Motion {
            jump,
            jump_dir: 1.0,
            jump_chrome_from: 1.0,
            rec_card: Fx::new(Pattern::Toast),
            feed_screen: OnChange::new(Pattern::Push { dir: 1 }),
            feed_sheet: Fx::new(Pattern::Sheet),
            feed_speak: Fx::new(Pattern::Sheet),
            feed_speak_hl,
            feed_speak_lbl,
            rec_page: OnChange::new(Pattern::Push { dir: 1 }),
            rec_notice: Fx::new(Pattern::Item),
            slider,
            wordmark,
            a,
            env: MotionEnv::default(),
            home_menu: Fx::staggered(pop),
            widget_menu: Fx::new(pop),
            lowdown_menu: Fx::new(pop),
            weather_details: Fx::new(pop),
            day_sheet: Fx::staggered(Pattern::Sheet),
            weather_sheet: Fx::staggered(Pattern::Sheet),
            calendars: Fx::staggered(Pattern::Sheet),
            config_import: Fx::staggered(Pattern::Sheet),
            cal_page: OnChange::new(Pattern::Push { dir: 1 }),
            icon_picker: Fx::staggered(Pattern::Sheet),
            widget_picker: Fx::new(Pattern::Sheet),
            pin: Fx::new(Pattern::Sheet),
            folder_menu: Fx::new(pop),
            folder_remove: Fx::new(Pattern::Sheet),
            shape_picker: Fx::new(Pattern::Sheet),
            drop_bar: Fx::new(Pattern::Custom(Transition::Slide(Dir::Up, 24.0))),
            preview: Fx::new(pop),
            widget_edit: Fx::new(pop),
            wdrag: Fx::new(pop),
            wdrag_cell: Fx::new(pop),
            wdrag_pending: Fx::new(pop),
            edit_add: Fx::new(Pattern::Sheet),
            edit_picker: Fx::new(Pattern::Sheet),
            edit_confirm: Fx::new(Pattern::Sheet),
            edit_rename: Fx::new(Pattern::Sheet),
            rec_menu: Fx::new(Pattern::Popover { anchor: Corner::TopRight }),
            feed_menu: Fx::new(pop),
            settings: Fx::staggered(Pattern::Push { dir: 1 }),
            rec: Fx::staggered(Pattern::Push { dir: 1 }),
            edit: Fx::staggered(Pattern::Sheet),
            safe: Fx::new(Pattern::Swap),
            home: Fx::new(Pattern::Swap),
        }
    }
    /// Reduce-motion path (α only, 120 / 80 ms).
    pub fn rm(&self) -> bool {
        self.env.reduced()
    }
    pub fn ds(&self) -> f32 {
        self.env.distance_scale()
    }

    /// Anything set during this render still needs frames (render-time
    /// changes land after the clock's frame request).
    pub fn needs_frame(&self) -> bool {
        self.a.moving() > 0 || self.feed_screen.moving() || self.rec_page.moving()
    }

    /// C3: start a far page jump toward `dir` (±1).
    pub fn far_jump(&mut self, dir: f32, chrome_from: f32) {
        self.jump_dir = dir.signum();
        self.jump_chrome_from = chrome_from;
        self.a.jump(self.jump, 0.0);
        let cfg = if self.rm() { tang_motion::presence::rm_spring(tang_motion::tokens::RM_IN_MS) } else { tang_motion::tokens::PAGE };
        self.a.to(self.jump, 1.0, cfg);
    }
    /// Chrome α during a far jump: source → target by the jump's progress.
    pub fn jump_chrome(&self, target: f32) -> f32 {
        if !self.a.is_moving(self.jump) {
            return target;
        }
        let v = self.a.get(self.jump).clamp(0.0, 1.0);
        self.jump_chrome_from + (target - self.jump_chrome_from) * v
    }

    /// (α, dx) of the page during a far jump (identity at rest).
    pub fn jump_look(&self) -> (f32, f32) {
        let v = self.a.get(self.jump);
        if v >= 1.0 && !self.a.is_moving(self.jump) {
            return (1.0, 0.0);
        }
        let dx = if self.rm() { 0.0 } else { (1.0 - v) * 96.0 * self.jump_dir * self.ds() };
        (v.clamp(0.0, 1.0), dx)
    }

    /// Style an overlay's elements by its presence. Settled: untouched (no
    /// wrapper, no cost). Exiting: an occluding cover on top.
    pub fn layer<T: Clone>(&self, fx: &Fx<T>, els: Vec<AnyElement>, layers: Layers) -> Vec<AnyElement> {
        let Some(p) = fx.p else { return els };
        if p.settled(&self.a) {
            return els;
        }
        let ds = self.ds();
        let full = fx.look(&self.a, ds);
        let one = fx.look(&self.a, ds * SHEET_IN_ONE);
        let scrim = Look { alpha: full.alpha.clamp(0.0, 1.0), ..Look::default() };
        let exiting = fx.exiting();
        let mut out: Vec<AnyElement> = els
            .into_iter()
            .enumerate()
            .map(|(i, el)| {
                // Exiting scrim: drawn as a plain, non-occluding dim so a tap
                // during the exit reaches what is below (taps stay immediate).
                if exiting && layers == Layers::ScrimFirst && i == 0 {
                    // Glass has no scrim to take away.
                    if tang_ui::skin::on() { return div().absolute().size_0().into_any_element() }
                    return div().absolute().inset_0().bg(gpui::rgba(0x0000_0059)).opacity(scrim.alpha).into_any_element();
                }
                let l = match layers {
                    Layers::ScrimFirst if i == 0 => scrim,
                    Layers::One => one,
                    _ => full,
                };
                wrap(div().absolute().top_0().left_0().size_full(), &l)
                    .child(tang_ui::skin::level(l.alpha)).child(el).child(tang_ui::skin::level(1.0)).into_any_element()
            })
            .collect();
        // Only single-element modal sheets (their scrim is inside the element
        // and can't be separated) block input during their short exit.
        // Scrim-first overlays drop their occluding scrim above; full-screen
        // pushes (settings, recordings, edit) keep it: their rows cover the screen.
        if exiting && matches!(layers, Layers::One | Layers::Push) && !out.is_empty() {
            out.push(div().id("fx-exit-cover").absolute().inset_0().occlude().into_any_element());
        }
        out
    }

    /// [`layer`](Self::layer) for an `Option` view.
    pub fn layer_one<T: Clone>(&self, fx: &Fx<T>, el: Option<AnyElement>) -> Vec<AnyElement> {
        self.layer(fx, el.into_iter().collect(), Layers::One)
    }
}

/// Enter-on-change for a surface whose content is replaced in place (P1
/// lateral push / P9 swap): when `key` changes, the new content enters with
/// `pattern` from where the previous entrance had got to (interruptible).
pub(crate) struct OnChange<K> {
    last: Option<K>,
    p: Option<tang_motion::Presence>,
    pattern: Pattern,
}

impl<K: PartialEq + Clone> OnChange<K> {
    pub const fn new(pattern: Pattern) -> Self {
        OnChange { last: None, p: None, pattern }
    }
    /// Call each render with the current key and the pattern for this change
    /// (e.g. push direction from the tab order). First sight is at rest.
    pub fn look(&mut self, a: &mut Animator, key: &K, pattern: Option<Pattern>, rm: bool, ds: f32) -> Look {
        if self.last.as_ref() != Some(key) {
            let first = self.last.is_none();
            self.last = Some(key.clone());
            if !first {
                if let Some(p) = self.p.take() {
                    a.free(p.p);
                }
                let mut p = tang_motion::Presence::new(a, pattern.unwrap_or(self.pattern), false);
                p.set(a, true, rm);
                self.p = Some(p);
            }
        }
        match self.p {
            Some(p) if p.settled(a) => {
                a.free(p.p);
                self.p = None;
                Look::default()
            }
            Some(p) => p.look(a, ds),
            None => Look::default(),
        }
    }
    pub fn moving(&self) -> bool {
        self.p.is_some()
    }
}

/// Draw `$view` with `$field` holding the exiting snapshot when the live
/// value is gone (render-time only; restored right after).
macro_rules! drawn {
    ($self:ident, $field:ident, $fx:ident, $view:expr) => {{
        let restore = $self.$field.is_none() && $self.fx.$fx.mounted();
        if restore {
            $self.$field = $self.fx.$fx.drawn().cloned();
        }
        let els = $view;
        if restore {
            $self.$field = None;
        }
        els
    }};
}
macro_rules! drawn_flag {
    ($self:ident, $field:ident, $fx:ident, $view:expr) => {{
        let restore = !$self.$field && $self.fx.$fx.mounted();
        if restore {
            $self.$field = true;
        }
        let els = $view;
        if restore {
            $self.$field = false;
        }
        els
    }};
}
pub(crate) use {drawn, drawn_flag};

impl LauncherView {
    /// Home grid, dock and Tang widgets are on screen (not hidden by typing,
    /// the keyboard, safe mode or the drawer): §5.2's search swap reads it.
    pub(crate) fn home_drawn(&self) -> bool {
        self.search.text().is_empty() && (!self.keyboard || self.editing_wordmark || self.folder_rename.is_some())
    }

    /// Sync every presence from state, then tick. Returns values still moving.
    pub(crate) fn motion_frame(&mut self, reduce: bool) -> u32 {
        self.fx.env = MotionEnv::new(reduce || tang_ui::pill::reduce_motion(), self.anim_scale);
        let busy = self.sync_fx();
        let moving = self.fx.a.tick(&self.clock, &self.fx.env);
        moving + busy as u32
    }

    /// State -> presence targets (motion-entrances §4 rows noted per line).
    fn sync_fx(&mut self) -> bool {
        let rm = self.fx.rm();
        let home = self.home_drawn();
        let wm = self.wordmark_label();
        let wd = self.wdrag_ghost();
        let wd_cell = self.wdrag_cell_rect().map(|r| (r, self.wdrag.as_ref().is_some_and(|d| d.fits)));
        let wd_pending = self.pending_rect();
        let speak_hl = self.feed_speak_index();
        let speak_playing = self.feed_speak_playing();
        // Read before borrowing fx mutably.
        let rate = match self.slider_pending { Some((super::SliderKey::ReadRate, v)) => v, _ => super::rate_tenths(self.feed_read_rate()) };
        let m = &mut self.fx;
        let a = &mut m.a;
        let mut busy = false;
        busy |= m.home_menu.sync(a, self.home_menu.as_ref(), rm);
        busy |= m.widget_menu.sync(a, self.widget_menu.as_ref(), rm);
        busy |= m.lowdown_menu.sync(a, self.lowdown_menu.as_ref(), rm);
        busy |= m.weather_details.sync_flag(a, self.weather_details && self.forecast.is_some(), rm);
        busy |= m.day_sheet.sync_flag(a, self.day_sheet && self.lowdown_facts.is_some(), rm);
        busy |= m.weather_sheet.sync(a, self.weather_sheet.as_ref(), rm);
        busy |= m.calendars.sync(a, self.calendars.as_ref(), rm);
        busy |= m.config_import.sync(a, self.config_import.as_ref(), rm);
        busy |= m.cal_page.moving();
        busy |= m.icon_picker.sync(a, self.icon_picker.as_ref(), rm);
        busy |= m.widget_picker.sync(a, self.widget_picker.as_ref(), rm);
        busy |= m.pin.sync(a, self.pin_request.as_ref(), rm);
        // B4: a drag lift closes the folder menu; the drag stays 1:1 above it.
        busy |= m.folder_menu.sync(a, self.folder_menu.as_ref().filter(|_| self.drag.as_ref().map_or(true, |d| !d.lifted)), rm);
        busy |= m.folder_remove.sync(a, self.folder_confirm_remove.as_ref(), rm);
        busy |= m.shape_picker.sync_flag(a, self.shape_picker, rm);
        let lifted = self.drag.as_ref().is_some_and(|d| d.lifted) || self.wdrag.as_ref().is_some_and(|d| d.lifted);
        let bar = (lifted && !self.drop_targets.is_empty()).then_some(&self.drop_targets);
        busy |= m.drop_bar.sync(a, bar, rm);
        busy |= m.preview.sync(a, self.preview.as_ref(), rm);
        let we = self.widget_edit.as_ref().map(|_| self.we_last.get());
        busy |= m.widget_edit.sync(a, we.as_ref(), rm);
        busy |= m.wdrag.sync(a, wd.as_ref(), rm);
        busy |= m.wdrag_cell.sync(a, wd_cell.as_ref(), rm);
        busy |= m.wdrag_pending.sync(a, wd_pending.as_ref(), rm);
        busy |= m.edit_add.sync_flag(a, self.edit.add_page, rm);
        busy |= m.edit_picker.sync(a, self.edit.picker.as_ref(), rm);
        busy |= m.edit_confirm.sync(a, self.edit.confirm.as_ref(), rm);
        busy |= m.edit_rename.sync_flag(a, self.edit.renaming.is_some(), rm);
        busy |= m.rec_menu.sync_flag(a, self.rec.menu, rm);
        busy |= m.feed_menu.sync(a, self.feed.menu.as_ref(), rm);
        busy |= m.settings.sync_flag(a, self.settings_open, rm);
        busy |= m.rec.sync_flag(a, self.rec.open, rm);
        busy |= m.edit.sync(a, self.edit.screen.as_ref(), rm);
        busy |= m.safe.sync_flag(a, self.safe_mode, rm);
        busy |= m.home.sync_flag(a, home, rm);
        let sheet = (!matches!(self.feed.screen, super::feed_view::Screen::List | super::feed_view::Screen::Reader)).then_some(&self.feed.screen);
        busy |= m.feed_sheet.sync(a, sheet, rm);
        busy |= m.feed_speak.sync_flag(a, self.feed.speak.active() && self.feed.screen == super::feed_view::Screen::Reader, rm);
        m.feed_speak_hl.set(a, speak_hl, rm);
        m.feed_speak_lbl.set(a, speak_playing, rm);
        busy |= m.feed_speak_hl.moving(a) || m.feed_speak_lbl.moving(a);
        // C33 / C20: values roll (P5, sequenced text).
        let cols = match self.slider_pending { Some((super::SliderKey::Cols, v)) => v, _ => self.layout.columns };
        let dock = match self.slider_pending { Some((super::SliderKey::DockIcons, v)) => v, _ => self.layout.dock().icons_per_row };
        m.slider[0].set(a, cols, rm);
        m.slider[1].set(a, dock, rm);
        m.slider[2].set(a, rate, rm);
        m.wordmark.set(a, wm, rm);
        busy |= m.slider.iter().any(|s| s.moving(a)) || m.wordmark.moving(a);
        busy |= m.feed_screen.moving() || m.rec_page.moving();
        busy
    }
}
