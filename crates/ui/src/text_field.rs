//! The shared text field (docs/design/text-fields.md §6): caret, selection
//! highlight, teardrop handles, floating toolbar and touch gestures over a
//! [`tang_core::text_edit::TextEdit`].
//!
//! Layout: the text is a `StyledText`; its `TextLayout` (kept from the last
//! frame) does hit-testing and caret/selection geometry. gpui's line-layout
//! cache reshapes only when the text or wrap width changes, and caret, blink,
//! highlight and handle frames only read the cached layout (120 Hz rule).
//!
//! Every overlay animates in and out (nothing pops): caret fade + blink ramps
//! + slide, highlight fade, handle scale/fade, toolbar scale/fade/rise,
//! placeholder crossfade.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, fill, point, px, quad, size, AnyElement, App, BorderStyle, Bounds, Corners, ElementId, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement, LongPressEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, StyledText, TextLayout, TouchPhase, Window,
};
use tang_core::text_edit::{toolbar_items, Mode, TextEdit, ToolbarItem};
use tang_theme::{Rgb, Theme};

pub use gesture::{GestureState, Handle};

/// Teardrop handle size (dp).
pub const HANDLE: f32 = 20.0;
/// Touch target around a handle (dp).
pub const HANDLE_HIT: f32 = 48.0;
/// Movement before a press becomes a drag (dp).
pub const TOUCH_SLOP: f32 = 8.0;
pub const DOUBLE_TAP_MS: u64 = 300;
const CARET_FADE: Duration = Duration::from_millis(120);
const BLINK_HALF: Duration = Duration::from_millis(500);
const BLINK_RAMP: Duration = Duration::from_millis(100);
const SOLID_AFTER_EDIT: Duration = Duration::from_millis(500);
const SEL_IN: Duration = Duration::from_millis(120);
const SEL_OUT: Duration = Duration::from_millis(100);
const HANDLE_IN: Duration = Duration::from_millis(150);
const HANDLE_OUT: Duration = Duration::from_millis(100);
const HANDLE_STAGGER: Duration = Duration::from_millis(20);
const BAR_IN: Duration = Duration::from_millis(180);
const BAR_OUT: Duration = Duration::from_millis(120);
const PLACEHOLDER_FADE: Duration = Duration::from_millis(120);
/// New glyphs rise this far (dp) as they fade in (the command bar's pop-in,
/// standard for every field).
const GLYPH_RISE: f32 = 6.0;
/// Noodle caret: slices and the extra start delay of the top slice.
const NOODLE_SLICES: usize = 10;
const NOODLE_LAG: Duration = Duration::from_millis(64);
/// Typing motion (glyph pop-in, caret slide): the HOLD spring, sampled.
fn type_spring() -> tang_motion::sampled::SampledSpring {
    tang_motion::sampled::cached(tang_motion::tokens::HOLD)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CaretStyle {
    /// 2 dp rounded bar.
    #[default]
    Bar,
    /// The search pill's noodle: sliced bar whose slices lag on a move.
    Noodle,
}

#[derive(Clone, Debug)]
pub struct TextFieldStyle {
    pub text: Hsla,
    pub placeholder: Hsla,
    pub caret: Hsla,
    pub selection: Hsla,
    pub handle: Hsla,
    pub toolbar_bg: Hsla,
    pub toolbar_fg: Hsla,
    pub caret_style: CaretStyle,
    pub mono: bool,
    pub line_numbers: bool,
    /// Accessibility probe for the selection toolbar's buttons (key, literal
    /// label → a full-size child that records the node). The app passes its
    /// registry's marker; None leaves the bar unlabelled (desktop tests).
    pub bar_mark: Option<BarMark>,
}

/// See [`TextFieldStyle::bar_mark`].
#[derive(Clone)]
pub struct BarMark(pub Rc<dyn Fn(String, &'static str) -> Option<AnyElement>>);
impl std::fmt::Debug for BarMark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("BarMark") }
}

impl TextFieldStyle {
    /// Wallpaper theme tokens: caret/handles = accent, selection = accent
    /// at 32 %, toolbar = surface with text ink.
    pub fn from_theme(t: &Theme) -> Self {
        Self::on(t, t.text(), t.text_dim())
    }

    /// Same, for text drawn in `ink` (e.g. the inverted search pill).
    pub fn on(t: &Theme, ink: Rgb, placeholder: Rgb) -> Self {
        Self {
            text: hsla(ink, 1.0),
            placeholder: hsla(placeholder, 1.0),
            caret: hsla(t.accent(), 1.0),
            selection: hsla(t.accent(), 0.32),
            handle: hsla(t.accent(), 1.0),
            toolbar_bg: hsla(t.surface(), 1.0),
            toolbar_fg: hsla(t.text(), 1.0),
            caret_style: CaretStyle::Noodle,
            mono: false,
            line_numbers: false,
            bar_mark: None,
        }
    }

    pub fn noodle(mut self, ink: Rgb) -> Self {
        self.caret_style = CaretStyle::Noodle;
        self.caret = hsla(ink, 1.0);
        self
    }

    pub fn mono(mut self, line_numbers: bool) -> Self {
        self.mono = true;
        self.line_numbers = line_numbers;
        self
    }
}

fn hsla(c: Rgb, a: f32) -> Hsla {
    let mut h: Hsla = gpui::rgb(c.0).into();
    h.a = a;
    h
}

/// What the field reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldEvent {
    /// Gesture effects to apply (in order) to this field's state.
    Effects(Vec<gesture::Effect>),
    /// A toolbar button.
    Toolbar(ToolbarItem),
    /// A tap elsewhere in the app while this field is focused.
    OutsideTap,
}

pub type FieldHandler = Rc<dyn Fn(FieldEvent, &mut Window, &mut App)>;

/// Follow-ups after [`TextFieldState::apply`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub focus: bool,
    pub ime_sync: bool,
    pub haptic: bool,
}

/// Toolbar presence (kept through its exit animation).
#[derive(Clone, Debug, Default)]
struct Toolbar {
    items: Vec<ToolbarItem>,
    shown: bool,
    at: Option<Instant>,
}

/// One field's editing + presentation state, owned by its view.
#[derive(Clone)]
pub struct TextFieldState {
    pub edit: TextEdit,
    gesture: Rc<RefCell<GestureState>>,
    layout: Rc<RefCell<Option<TextLayout>>>,
    geo: Rc<Cell<Geo>>,
    focus: (bool, Option<Instant>),
    last_activity: Instant,
    caret_from: Rc<Cell<(Point<Pixels>, Instant, Point<Pixels>)>>,
    handles: (bool, Option<Instant>),
    toolbar: Toolbar,
    anim: Rc<RefCell<RenderAnim>>,
    scroll_x: Rc<Cell<f32>>,
    wake: Rc<Cell<Option<Instant>>>,
    /// Text revision the IME mirror last agreed with.
    pub synced_rev: u64,
}

/// Presentation bookkeeping the render updates from model changes.
#[derive(Clone, Debug, Default)]
struct RenderAnim {
    sel_vis: (bool, Option<Instant>),
    empty_since: (bool, Option<Instant>),
    typed_at: Vec<(Range<usize>, Instant)>,
    seen_rev: u64,
    activity: Option<Instant>,
    /// Last text change after the first render (drives the field's key wave).
    keyed: Option<Instant>,
}

/// Geometry captured at paint, read by handlers and the next frame.
#[derive(Clone, Copy, Debug, Default)]
struct Geo {
    bounds: Bounds<Pixels>,
    caret: Point<Pixels>,
    line_h: f32,
    start: Point<Pixels>,
    end: Point<Pixels>,
    toolbar: Bounds<Pixels>,
    /// Window width, for clamping the toolbar on screen.
    view_w: f32,
}

impl Default for TextFieldState {
    fn default() -> Self {
        Self::new("", Mode::SingleLine, usize::MAX)
    }
}

impl TextFieldState {
    /// Seconds into the key wave (a sine ripple of the field's shape on every
    /// text change), or None once it has settled or under reduce motion.
    pub fn key_wave(&self) -> Option<f32> {
        if crate::pill::reduce_motion() {
            return None;
        }
        let e = self.anim.borrow().keyed?.elapsed();
        (e < crate::menu::RIPPLE).then(|| e.as_secs_f32())
    }

    pub fn new(text: &str, mode: Mode, max_chars: usize) -> Self {
        let now = Instant::now();
        Self {
            edit: TextEdit::new(text, mode, max_chars),
            gesture: Rc::default(),
            layout: Rc::default(),
            geo: Rc::default(),
            focus: (false, None),
            last_activity: now,
            caret_from: Rc::new(Cell::new((Point::default(), now - Duration::from_secs(1), Point::default()))),
            handles: (false, None),
            toolbar: Toolbar::default(),
            anim: Rc::new(RefCell::new(RenderAnim { empty_since: (text.is_empty(), None), ..Default::default() })),
            scroll_x: Rc::default(),
            wake: Rc::default(),
            synced_rev: 0,
        }
    }

    pub fn text(&self) -> &str {
        self.edit.text()
    }
    pub fn is_focused(&self) -> bool {
        self.focus.0
    }

    pub fn set_focused(&mut self, on: bool) {
        if self.focus.0 != on {
            self.focus = (on, Some(Instant::now()));
            self.touch();
            if !on {
                self.edit.unmark();
                self.hide_toolbar();
                self.show_handles(false);
                *self.gesture.borrow_mut() = GestureState::default();
            }
        }
    }

    /// Keep the caret solid for a moment (edits, moves, drags).
    pub fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    /// Replace the text programmatically (clear, restore).
    pub fn set_text(&mut self, s: &str) {
        self.edit.set_text(s);
        self.touch();
    }

    pub fn show_handles(&mut self, on: bool) {
        if self.handles.0 != on {
            self.handles = (on, Some(Instant::now()));
        }
    }

    pub fn handles_shown(&self) -> bool {
        self.handles.0
    }

    /// Open the toolbar for the current selection (`clip_has_text` checked
    /// once, here, never per frame).
    pub fn show_toolbar(&mut self, clip_has_text: bool) {
        let items = toolbar_items(self.edit.selection(), self.edit.text().len(), clip_has_text);
        if items.is_empty() {
            self.hide_toolbar();
            return;
        }
        if !self.toolbar.shown {
            self.toolbar.at = Some(Instant::now());
        }
        self.toolbar.shown = true;
        self.toolbar.items = items;
    }

    pub fn hide_toolbar(&mut self) {
        if self.toolbar.shown {
            self.toolbar.shown = false;
            self.toolbar.at = Some(Instant::now());
        }
    }

    pub fn toolbar_shown(&self) -> bool {
        self.toolbar.shown
    }

    /// An IME / key edit arrived: Android hides the toolbar and handles.
    pub fn on_ime_edit(&mut self) {
        self.hide_toolbar();
        if self.edit.selection().is_empty() {
            self.show_handles(false);
        }
        self.touch();
    }

    /// Apply gesture effects to the model and presentation. Returns what
    /// the owner must still do (focus, IME sync, haptic).
    pub fn apply(&mut self, fx: &[gesture::Effect], clip_has_text: impl Fn() -> bool) -> Applied {
        use gesture::Effect::*;
        let mut out = Applied::default();
        for e in fx {
            match *e {
                Focus => out.focus = true,
                SetCaret(i) => {
                    self.edit.unmark();
                    self.edit.set_caret(i);
                    self.touch();
                }
                SetSel { anchor, head } => {
                    self.edit.unmark();
                    self.edit.set_selection(anchor, head);
                    self.touch();
                }
                SelectWord(i) => {
                    self.edit.unmark();
                    self.edit.select_word_at(i);
                    self.touch();
                }
                ShowHandles(on) => self.show_handles(on),
                ShowToolbar => self.show_toolbar(clip_has_text()),
                HideToolbar => self.hide_toolbar(),
                ToggleToolbar => {
                    if self.toolbar.shown {
                        self.hide_toolbar()
                    } else {
                        self.show_toolbar(clip_has_text())
                    }
                }
                Haptic => out.haptic = true,
                ImeSync => out.ime_sync = true,
            }
        }
        // Selection changes always reach the IME (caret moved under it).
        if fx.iter().any(|e| matches!(e, SetSel { .. } | SelectWord(_))) {
            out.ime_sync = true;
        }
        out
    }

    /// Hit-test a window point against the last frame's layout.
    pub fn index_at(&self, p: Point<Pixels>) -> usize {
        index_at(&self.layout, &self.geo, self.edit.text(), p)
    }
}

fn index_at(layout: &RefCell<Option<TextLayout>>, geo: &Cell<Geo>, text: &str, p: Point<Pixels>) -> usize {
    let Some(l) = layout.borrow().clone() else { return text.len() };
    if text.is_empty() {
        return 0;
    }
    let g = geo.get();
    // Clamp into the text block so a touch beside the text still lands.
    let b = l.bounds();
    let y = p.y.max(b.top() + px(1.)).min(b.bottom() - px(1.));
    // Left of the line (the field's padding) is the start, not the end:
    // index_for_position reports Err(len) for points outside the line.
    if p.x <= b.left() {
        return 0;
    }
    let i = match l.index_for_position(point(p.x, y)) {
        Ok(i) | Err(i) => i.min(text.len()),
    };
    let _ = g;
    // Snap to the nearer grapheme boundary.
    let prev = TextEdit::prev_grapheme(text, (i + 1).min(text.len()));
    if prev <= i {
        let next = TextEdit::next_grapheme(text, prev);
        if next == i {
            return i;
        }
        return prev;
    }
    i
}

// ── easing helpers (pure) ──

fn age(at: Option<Instant>, now: Instant) -> Duration {
    at.map_or(Duration::from_secs(10), |a| now.saturating_duration_since(a))
}

/// 0..1 progress over `d`.
fn prog(at: Option<Instant>, now: Instant, d: Duration) -> f32 {
    (age(at, now).as_secs_f32() / d.as_secs_f32()).clamp(0.0, 1.0)
}

/// Emphasized-decelerate-ish ease out.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Presence 0..1 of something toggled at `at` to `on`.
pub fn presence(on: bool, at: Option<Instant>, now: Instant, d_in: Duration, d_out: Duration) -> f32 {
    if on {
        ease_out(prog(at, now, d_in))
    } else if at.is_none() {
        0.0
    } else {
        1.0 - ease_out(prog(at, now, d_out))
    }
}

/// Blink opacity `t` after the last activity: solid for 500 ms, then
/// 500 on / 500 off with 100 ms ramps. Returns (opacity, ramping).
pub fn blink(since_activity: Duration) -> (f32, bool) {
    if since_activity < SOLID_AFTER_EDIT {
        return (1.0, false);
    }
    let period = BLINK_HALF * 2;
    let t = (since_activity - SOLID_AFTER_EDIT).as_secs_f32() % period.as_secs_f32();
    let (half, ramp) = (BLINK_HALF.as_secs_f32(), BLINK_RAMP.as_secs_f32());
    // [0, half): on, ramp down at its end; [half, 2half): off, ramp up at its end.
    if t < half - ramp {
        (1.0, false)
    } else if t < half {
        (1.0 - (t - (half - ramp)) / ramp, true)
    } else if t < 2.0 * half - ramp {
        (0.0, false)
    } else {
        ((t - (2.0 * half - ramp)) / ramp, true)
    }
}

/// Time until the blink next starts ramping (for a timer wake).
fn next_blink_ramp(since: Duration) -> Duration {
    if since < SOLID_AFTER_EDIT {
        return SOLID_AFTER_EDIT - since + BLINK_HALF - BLINK_RAMP;
    }
    let period = BLINK_HALF * 2;
    let t = Duration::from_secs_f32((since - SOLID_AFTER_EDIT).as_secs_f32() % period.as_secs_f32());
    let marks = [BLINK_HALF - BLINK_RAMP, period - BLINK_RAMP, period + BLINK_HALF - BLINK_RAMP];
    marks.iter().find(|m| **m > t).map_or(Duration::from_millis(16), |m| *m - t)
}

/// Literal label for a toolbar item (buttons never rhyme); same as the a11y label
/// (`a11y::toolbar_label`).
pub fn toolbar_label(i: ToolbarItem) -> &'static str {
    match i {
        ToolbarItem::Cut => "Cut",
        ToolbarItem::Copy => "Copy",
        ToolbarItem::Paste => "Paste",
        ToolbarItem::SelectAll => "Select all",
    }
}

/// Plain screen-reader label for a toolbar item.
pub fn toolbar_a11y_label(i: ToolbarItem) -> &'static str {
    match i {
        ToolbarItem::Cut => tang_core::a11y::TF_CUT,
        ToolbarItem::Copy => tang_core::a11y::TF_COPY,
        ToolbarItem::Paste => tang_core::a11y::TF_PASTE,
        ToolbarItem::SelectAll => tang_core::a11y::TF_SELECT_ALL,
    }
}

/// Boxed text-field chrome (forms.py `text_field_unified`, Style=Boxed): r12,
/// `fill`, 2 dp border crossfading text_dim → accent with `focus` and → danger
/// with `err`, a 4 dp accent halo ring at 18 % on focus (an absolute child, so
/// the caller must not clip overflow on this box), height 48. `dx` is the
/// head-shake offset (0 under reduce motion). Levels are 0..1 from the caller.
pub fn boxed_chrome(t: &Theme, fill: Rgb, focus: f32, err: f32, dx: f32, wave: Option<f32>) -> gpui::Div {
    let mix = |a: gpui::Rgba, b: gpui::Rgba, k: f32| gpui::Rgba { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: a.a + (b.a - a.a) * k };
    let (focus, err) = (focus.clamp(0.0, 1.0), err.clamp(0.0, 1.0));
    let border = mix(mix(crate::c(t.text_dim()), crate::c(t.accent()), focus), crate::c(t.danger()), err);
    let d = div().relative().left(px(dx)).min_h(px(BOXED_H)).px_3().py_2().rounded(px(12.0));
    // v2: a latex well pressed into what it lies on; only focus and errors draw a line.
    if crate::skin::on() {
        let line = focus.max(err);
        return d.px_4().rounded(px(BOXED_H / 2.0)).child(crate::skin::piece(BOXED_H / 2.0, crate::skin::Kind::Well))
            .child(div().absolute().left(px(20.0)).right(px(20.0)).bottom(px(6.0)).h(px(2.0)).rounded(px(1.0)).opacity(line).bg(border));
    }
    // A keystroke waves the box's own fill and border (text_motion::key_wave).
    let d = match wave {
        Some(tw) => d.child(crate::text_motion::key_wave(crate::c(fill), Some((border, 2.0)), 12.0, tw).absolute().inset_0()),
        None => d.bg(crate::c(fill)).border_2().border_color(border),
    };
    // No focus halo (user, 2026-12-04): the border alone marks focus.
    d
}

/// Boxed field height (dp).
pub const BOXED_H: f32 = 48.0;
/// Focus halo width (dp) and alpha.
pub const HALO_DP: f32 = 4.0;
pub const HALO_ALPHA: f32 = 0.18;

/// Toasts after toolbar actions (§6.7).
pub mod toast {
    pub const CUT: &str = "Yanked it, bang!";
    pub const COPY: &str = "Snagged, the clipboard sang!";
    pub const EMPTY_CLIP: &str = "Clipboard's empty, dang.";
    pub const TRIMMED: &str = "Too long, it went clang. Trimmed it, mang.";
}

/// Render a field. The caller styles text size/colour/font on a parent;
/// `on` receives gesture effects and toolbar presses.
pub fn text_field(id: impl Into<ElementId>, st: &TextFieldState, style: &TextFieldStyle, placeholder: impl Into<SharedString>, on: FieldHandler) -> AnyElement {
    let id: ElementId = id.into();
    let now = Instant::now();
    let text = st.edit.text().to_string();
    let focused = st.focus.0;
    let mode = st.edit.mode();
    let sel = st.edit.selection();
    let marked = st.edit.marked();

    // Bookkeeping that keys animations off model changes.
    let mut an = st.anim.borrow_mut();
    if st.edit.rev() != an.seen_rev {
        // New glyphs fade in (the pill's per-char entrance, as an alpha ramp).
        if !sel.is_empty() || sel.head == 0 || an.seen_rev == 0 {
            an.typed_at.clear();
        } else {
            let start = TextEdit::prev_grapheme(&text, sel.head);
            an.typed_at.retain(|(r, _)| r.end <= start);
            an.typed_at.push((start..sel.head, now));
        }
        if an.seen_rev != 0 {
            an.keyed = Some(now);
        }
        an.seen_rev = st.edit.rev();
        an.activity = Some(now);
    }
    an.typed_at.retain(|(r, at)| r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end) && now.saturating_duration_since(*at) < type_spring().duration());
    let empty = text.is_empty();
    if an.empty_since.0 != empty {
        an.empty_since = (empty, Some(now));
    }
    let sel_on = focused && !sel.is_empty();
    if an.sel_vis.0 != sel_on {
        an.sel_vis = (sel_on, Some(now));
    }
    let last_activity = an.activity.map_or(st.last_activity, |a| a.max(st.last_activity));
    let mut moving = false;
    let caret_p = presence(focused, st.focus.1, now, CARET_FADE, CARET_FADE);
    // Reduce motion: a steady caret (pill.rs caret_blinks did the same).
    let (blink_a, ramping) = if crate::pill::reduce_motion() { (1.0, false) } else { blink(now.saturating_duration_since(last_activity)) };
    let dragging = st.gesture.borrow().is_dragging();
    let caret_a = caret_p * if dragging || !sel.is_empty() { if sel.is_empty() { 1.0 } else { 0.0 } } else { blink_a };
    let sel_a = presence(an.sel_vis.0, an.sel_vis.1, now, SEL_IN, SEL_OUT);
    let handles_on = st.handles.0 && focused;
    let hp0 = presence(handles_on, st.handles.1, now, HANDLE_IN, HANDLE_OUT);
    let hp1 = presence(handles_on, st.handles.1.map(|a| a + HANDLE_STAGGER), now, HANDLE_IN, HANDLE_OUT);
    let bar_p = presence(st.toolbar.shown && focused, st.toolbar.at, now, BAR_IN, BAR_OUT);
    let ph_p = match an.empty_since.1 {
        None => if empty { 1.0 } else { 0.0 },
        at => presence(empty, at, now, PLACEHOLDER_FADE, PLACEHOLDER_FADE),
    };
    if (focused && ramping) || (caret_p > 0.0 && caret_p < 1.0) || (sel_a > 0.0 && sel_a < 1.0) || (hp1 > 0.0 && hp1 < 1.0) || (hp0 > 0.0 && hp0 < 1.0) || (bar_p > 0.0 && bar_p < 1.0) || (ph_p > 0.0 && ph_p < 1.0) || !an.typed_at.is_empty() {
        moving = true;
    }

    // Text with composing underline and fading new glyphs.
    let mut hl: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    if let Some(m) = marked.clone() {
        hl.push((m, HighlightStyle { underline: Some(gpui::UnderlineStyle { thickness: px(1.), color: Some(style.text), wavy: false }), ..Default::default() }));
    }
    // New glyphs are hidden in the text and drawn by the overlay, rising
    // GLYPH_RISE dp as they fade in (no Vec unless something is typing).
    let reduced = crate::pill::reduce_motion();
    let mut rising: Vec<(Range<usize>, f32)> = Vec::new();
    for (r, at) in &an.typed_at {
        let sp = type_spring();
        let k = if reduced { 1.0 } else { sp.ease((now.saturating_duration_since(*at).as_secs_f32() / sp.duration().as_secs_f32()).clamp(0.0, 1.0)) };
        if k >= 1.0 || marked.as_ref().is_some_and(|m| m.start < r.end && r.start < m.end) {
            continue;
        }
        // gpui blends a highlight colour over the text colour (a clear one
        // changes nothing); fade_out(1) is what hides the glyph.
        if !hl.iter().any(|(h, _)| h.start < r.end && r.start < h.end) {
            hl.push((r.clone(), HighlightStyle { fade_out: Some(1.0), ..Default::default() }));
            rising.push((r.clone(), k));
        }
    }
    hl.sort_by_key(|(r, _)| r.start);
    drop(an);
    // An empty StyledText has no line; a zero-width space keeps the height.
    let shown: SharedString = if empty { "\u{200b}".into() } else { text.clone().into() };
    let styled = if hl.is_empty() || empty { StyledText::new(shown) } else { StyledText::new(shown).with_highlights(hl) };
    *st.layout.borrow_mut() = Some(styled.layout().clone());

    let layout = st.layout.clone();
    let geo = st.geo.clone();
    let scroll = st.scroll_x.clone();
    let wake = st.wake.clone();
    let single = mode == Mode::SingleLine;
    let text_for_paint = text.clone();
    let style_p = style.clone();
    let caret_from = st.caret_from.clone();
    let gs = st.gesture.clone();
    let text_g = text.clone();
    let on_p = on.clone();
    let multi = !single;
    let toolbar_shown = st.toolbar.shown && focused;

    // Overlay: highlight, caret, handles; gesture input.
    let overlay = canvas(
        // The field's own hitbox (plus the row's left inset): presses only
        // count when nothing occluding (a sheet, a menu) sits on top.
        |b: Bounds<Pixels>, window: &mut Window, _| {
            let pad = px(32.);
            window.insert_hitbox(Bounds::new(point(b.left() - pad, b.top()), size(b.size.width + pad, b.size.height)), gpui::HitboxBehavior::Normal)
        },
        move |bounds, hitbox: gpui::Hitbox, window, cx| {
            let Some(l) = layout.borrow().clone() else { return };
            let text = &text_for_paint;
            let lh: f32 = l.line_height().into();
            let pos = |i: usize| -> Point<Pixels> {
                if text.is_empty() {
                    return l.bounds().origin;
                }
                l.position_for_index(i.min(text.len())).unwrap_or_else(|| {
                    let b = l.bounds();
                    point(b.right(), b.top())
                })
            };
            let r = sel.range();
            let (ps, pe, ph) = (pos(r.start), pos(r.end), pos(sel.head));
            let mut g = geo.get();
            g.bounds = bounds;
            g.view_w = f32::from(window.viewport_size().width);
            g.line_h = lh;
            g.start = ps;
            g.end = pe;
            // Caret slide: a new target starts a short glide from where it was.
            let prev_target = g.caret;
            g.caret = ph;
            geo.set(g);
            let _ = prev_target;
            // Single-line: keep the caret inside the visible width.
            if single {
                let x: f32 = (ph.x - l.bounds().left()).into();
                let w: f32 = bounds.size.width.into();
                let tw: f32 = l.bounds().size.width.into();
                // Text that fits never scrolls: a content-sized field (pill
                // label, wordmark, rename chips) is exactly as wide as its
                // text, and the 4 dp caret margin used to shift it left by
                // 4 dp, clipping the first glyph.
                let s = if tw <= w + 0.5 {
                    0.0
                } else {
                    let mut s = scroll.get();
                    if x - s > w - 4.0 {
                        s = x - w + 4.0;
                    } else if x - s < 0.0 {
                        s = x.max(0.0);
                    }
                    s.clamp(0.0, tw - w + 4.0)
                };
                if (s - scroll.get()).abs() > 0.5 {
                    scroll.set(s);
                    window.refresh();
                }
            }

            // Selection highlight (one rect per visual line).
            if sel_a > 0.0 && !r.is_empty() {
                let mut c = style_p.selection;
                c.a *= sel_a;
                let tb = l.bounds();
                let rects: Vec<Bounds<Pixels>> = if (ps.y - pe.y).abs() < px(1.) {
                    vec![Bounds::from_corners(ps, point(pe.x, pe.y + px(lh)))]
                } else {
                    let mut v = vec![Bounds::from_corners(ps, point(tb.right(), ps.y + px(lh)))];
                    let mut y = ps.y + px(lh);
                    while y + px(0.5) < pe.y {
                        v.push(Bounds::from_corners(point(tb.left(), y), point(tb.right(), y + px(lh))));
                        y += px(lh);
                    }
                    v.push(Bounds::from_corners(point(tb.left(), pe.y), point(pe.x, pe.y + px(lh))));
                    v
                };
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    for b in rects {
                        window.paint_quad(fill(b, c));
                    }
                });
            }

            // Rising new glyphs (hidden in the text above).
            if !rising.is_empty() {
                let ts = window.text_style();
                let fs = ts.font_size.to_pixels(window.rem_size());
                window.with_content_mask(Some(gpui::ContentMask { bounds: bounds.dilate(px(GLYPH_RISE)) }), |window| {
                    for (gr, k) in &rising {
                        let Some(slice) = text.get(gr.clone()) else { continue };
                        let mut run = ts.to_run(slice.len());
                        let mut c = style_p.text;
                        c.a *= k.clamp(0.0, 1.0);
                        run.color = c;
                        let line = window.text_system().shape_line(SharedString::from(slice.to_string()), fs, &[run], None);
                        let o = pos(gr.start);
                        let _ = line.paint(point(o.x, o.y + px(GLYPH_RISE * (1.0 - k))), px(lh), gpui::TextAlign::Left, None, window, cx);
                    }
                });
                window.request_animation_frame();
            }

            // Caret.
            if caret_a > 0.0 && r.is_empty() {
                let mut c = style_p.caret;
                c.a *= caret_a;
                let now = Instant::now();
                let sp = type_spring();
                let slide = |at: Instant| if reduced { 1.0 } else { sp.ease(prog(Some(at), now, sp.duration())) };
                let (from, at, to) = caret_from.get();
                let k = slide(at);
                let cur = point(from.x + (to.x - from.x) * k, from.y + (to.y - from.y) * k);
                if to != ph {
                    // New target: glide from wherever the caret is now.
                    let start = if to == Point::default() || f32::from((ph.y - to.y).abs()) > lh * 4.0 { ph } else { cur };
                    caret_from.set((start, now, ph));
                    window.request_animation_frame();
                }
                let (from, at, to) = caret_from.get();
                let k = slide(at);
                // The top slice starts NOODLE_LAG later, so it settles last.
                if k < 1.0 || slide(at + NOODLE_LAG) < 1.0 {
                    window.request_animation_frame();
                }
                let shown = point(from.x + (to.x - from.x) * k, from.y + (to.y - from.y) * k);
                // Caret: 2 dp wide, 1 dp clear of the glyph before it, as tall
                // as the type (1.25 em, never the whole line), centred on the line.
                let fs: f32 = window.text_style().font_size.to_pixels(window.rem_size()).into();
                let ch = (fs * 1.25).min(lh);
                let shown = point(shown.x + px(1.), shown.y + px((lh - ch) / 2.0));
                let (from, to) = (point(from.x + px(1.), from.y), point(to.x + px(1.), to.y));
                window.with_content_mask(Some(gpui::ContentMask { bounds: bounds.dilate(px(2.)) }), |window| match style_p.caret_style {
                    CaretStyle::Bar => window.paint_quad(quad(Bounds::new(point(shown.x - px(1.), shown.y), size(px(2.), px(ch))), px(1.), c, px(0.), c, BorderStyle::default())),
                    CaretStyle::Noodle => {
                        // Each slice springs from the old x to the new one;
                        // the bottom goes first and each slice above starts a
                        // little later, so the caret bends and straightens.
                        // Neighbours are bridged so a fast move stays unbroken.
                        let n = NOODLE_SLICES;
                        let sh = ch / n as f32;
                        let x_of = |b: usize| {
                            let kb = slide(at + NOODLE_LAG.mul_f32(b as f32 / (n - 1) as f32));
                            from.x + (to.x - from.x) * kb
                        };
                        // At rest it is one solid bar (slices only while it
                        // bends: their seams show as beads on device).
                        if (x_of(n - 1) - x_of(0)).abs() < px(0.25) {
                            let x = x_of(0);
                            window.paint_quad(quad(Bounds::new(point(x - px(1.), shown.y), size(px(2.), px(ch))), px(1.), c, px(0.), c, BorderStyle::default()));
                        } else {
                            let mut x = x_of(0);
                            for b in 0..n {
                                let up = if b + 1 < n { x_of(b + 1) } else { x };
                                let (l, w) = (x.min(up), (x - up).abs());
                                let y = shown.y + px(ch - sh * (b + 1) as f32);
                                // Square seams, 1 px overlap; only the ends round.
                                let top = if b + 1 < n { y - px(1.) } else { y };
                                let r = Corners { top_left: px(if b + 1 == n { 1. } else { 0. }), top_right: px(if b + 1 == n { 1. } else { 0. }), bottom_left: px(if b == 0 { 1. } else { 0. }), bottom_right: px(if b == 0 { 1. } else { 0. }) };
                                window.paint_quad(quad(Bounds::new(point(l - px(1.), top), size(px(2.) + w, px(sh + 1.))), r, c, px(0.), c, BorderStyle::default()));
                                x = up;
                            }
                        }
                    }
                });
            }

            // Teardrop handles under the selection ends (or the caret).
            let hc = style_p.handle;
            let hs = HANDLE;
            let draw = |window: &mut Window, tip: Point<Pixels>, kind: Handle, p: f32| {
                if p <= 0.0 {
                    return;
                }
                let s = hs * (0.4 + 0.6 * p);
                let mut c = hc;
                c.a *= p;
                let y = tip.y + px(lh);
                let (x, corners) = match kind {
                    // Point at the text: the corner nearest the tip is square.
                    Handle::Start => (tip.x - px(s), Corners { top_left: px(s / 2.), top_right: px(0.), bottom_right: px(s / 2.), bottom_left: px(s / 2.) }),
                    Handle::End => (tip.x, Corners { top_left: px(0.), top_right: px(s / 2.), bottom_right: px(s / 2.), bottom_left: px(s / 2.) }),
                    Handle::Caret => (tip.x - px(s / 2.), Corners::all(px(s / 2.))),
                };
                let top = if kind == Handle::Caret { y + px(2.) } else { y };
                window.paint_quad(quad(Bounds::new(point(x, top), size(px(s), px(s))), corners, c, px(0.), c, BorderStyle::default()));
                if kind == Handle::Caret {
                    window.paint_quad(fill(Bounds::new(point(tip.x - px(1.), y - px(1.)), size(px(2.), px(4.))), c));
                }
            };
            if r.is_empty() {
                draw(window, ph, Handle::Caret, hp0);
            } else {
                draw(window, ps, Handle::Start, hp0);
                draw(window, pe, Handle::End, hp1);
            }

            // Wake for the next blink ramp instead of rendering every frame.
            if moving {
                window.request_animation_frame();
            } else if focused {
                let now = Instant::now();
                let due = now + next_blink_ramp(now.saturating_duration_since(last_activity)).min(Duration::from_millis(1000));
                if wake.get().is_none_or(|w| w <= Instant::now()) {
                    wake.set(Some(due));
                    let wake2 = wake.clone();
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(due.saturating_duration_since(Instant::now())).await;
                        wake2.set(None);
                        let _ = cx.update(|cx| cx.refresh_windows());
                    })
                    .detach();
                }
            }

            // ── gestures ──
            let hit_handle = move |p: Point<Pixels>| -> Option<Handle> {
                if !handles_on {
                    return None;
                }
                let near = |tip: Point<Pixels>, dx: f32| {
                    let c = point(tip.x + px(dx), tip.y + px(lh + hs / 2.));
                    (p.x - c.x).abs() < px(HANDLE_HIT / 2.) && (p.y - c.y).abs() < px(HANDLE_HIT / 2.)
                };
                if r.is_empty() {
                    return near(ph, 0.0).then_some(Handle::Caret);
                }
                // Short words overlap the two hit boxes: take the nearer centre.
                let d2 = |tip: Point<Pixels>, dx: f32| {
                    let (x, y) = (f32::from(p.x - tip.x) - dx, f32::from(p.y - tip.y) - (lh + hs / 2.));
                    x * x + y * y
                };
                match (near(ps, -hs / 2.), near(pe, hs / 2.)) {
                    (true, true) => Some(if d2(ps, -hs / 2.) < d2(pe, hs / 2.) { Handle::Start } else { Handle::End }),
                    (true, false) => Some(Handle::Start),
                    (false, true) => Some(Handle::End),
                    _ => None,
                }
            };
            let visible = bounds.intersect(&window.content_mask().bounds);
            let ctx = move |focused: bool, idx: usize, at: Point<Pixels>| gesture::Ctx { focused, multi_line: multi, sel, idx, x: at.x.into(), y: at.y.into(), now: Instant::now() };
            let text_l = text_g.clone();
            let hit_handle_t = hit_handle.clone();
            let (lay, geo2, on2) = (layout.clone(), geo.clone(), on_p.clone());
            let gs_d = gs.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() || e.button != MouseButton::Left {
                    return;
                }
                let h = hit_handle(e.position);
                // The row's side padding counts (a pill's inset): a tap just
                // left of the text is the start, right of it the end.
                // The left inset is outside the (clipped) hitbox: test the
                // field's nearest edge point there, so occluders still win.
                let p = e.position;
                let in_band = p.y >= visible.top() && p.y < visible.bottom() && p.x >= visible.left() - px(32.) && p.x < visible.left();
                let probe = if in_band { point(visible.left() + px(1.), p.y) } else { p };
                let inside = hitbox.is_hovered_at(probe, window);
                let on_bar = toolbar_shown && geo2.get().toolbar.contains(&e.position);
                if on_bar {
                    return;
                }
                if !inside && h.is_none() {
                    gs_d.borrow_mut().outside_down = focused.then_some(e.position);
                    return;
                }
                let idx = index_at(&lay, &geo2, &text_l, e.position);
                let fx = gs_d.borrow_mut().step(gesture::Input::Down { handle: h }, &ctx(focused, idx, e.position), &text_l);
                if h.is_some() {
                    cx.stop_propagation();
                }
                on2(FieldEvent::Effects(fx), window, cx);
            });
            let (lay, geo2, on2, gs_m, text_l) = (layout.clone(), geo.clone(), on_p.clone(), gs.clone(), text_g.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if !phase.bubble() || !gs_m.borrow().is_active() {
                    return;
                }
                let idx = index_at(&lay, &geo2, &text_l, e.position);
                let fx = gs_m.borrow_mut().step(gesture::Input::Move, &ctx(focused, idx, e.position), &text_l);
                let claimed = gs_m.borrow().is_dragging();
                if claimed {
                    cx.stop_propagation();
                    window.prevent_default();
                }
                if !fx.is_empty() {
                    on2(FieldEvent::Effects(fx), window, cx);
                }
            });
            let (lay, geo2, on2, gs_u, text_l) = (layout.clone(), geo.clone(), on_p.clone(), gs.clone(), text_g.clone());
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if !phase.bubble() || e.button != MouseButton::Left {
                    return;
                }
                // Take first: the handler may blur this field, which borrows the
                // gesture again (an `if let` scrutinee's borrow lives through the block).
                let outside = gs_u.borrow_mut().outside_down.take();
                if let Some(d) = outside {
                    let moved = (e.position.x - d.x).abs() > px(TOUCH_SLOP) || (e.position.y - d.y).abs() > px(TOUCH_SLOP);
                    if !moved {
                        on2(FieldEvent::OutsideTap, window, cx);
                    }
                    return;
                }
                if !gs_u.borrow().is_active() {
                    return;
                }
                let idx = index_at(&lay, &geo2, &text_l, e.position);
                let fx = gs_u.borrow_mut().step(gesture::Input::Up, &ctx(focused, idx, e.position), &text_l);
                on2(FieldEvent::Effects(fx), window, cx);
            });
            // Touch: GPUI turns a moving finger into an axis-locked scroll and
            // never sends Down/Move for it, so the caret and the handles could
            // not be dragged. A touch that starts on a handle, or near the
            // caret of the focused field, is claimed as a free 2-D drag and fed
            // to the same gesture as Down / Move / Up.
            let (lay, geo2, on2, gs_t, text_l) = (layout.clone(), geo.clone(), on_p.clone(), gs.clone(), text_g.clone());
            window.on_mouse_event(move |e: &gpui::TouchDragEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                let p = if e.phase == TouchPhase::Started { e.start_position } else { e.position };
                let idx = index_at(&lay, &geo2, &text_l, p);
                match e.phase {
                    TouchPhase::Started => {
                        let h = hit_handle_t(e.start_position);
                        let g = geo2.get();
                        let near_caret = focused
                            && sel.is_empty()
                            && (f32::from(e.start_position.x) - f32::from(g.caret.x)).abs() < 24.0
                            && (f32::from(e.start_position.y) - (f32::from(g.caret.y) + g.line_h / 2.0)).abs() < g.line_h.max(24.0);
                        if h.is_none() && !near_caret {
                            return;
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        let fx = gs_t.borrow_mut().step(gesture::Input::Down { handle: h }, &ctx(focused, idx, e.start_position), &text_l);
                        on2(FieldEvent::Effects(fx), window, cx);
                    }
                    TouchPhase::Moved => {
                        if !gs_t.borrow().is_active() {
                            return;
                        }
                        cx.stop_propagation();
                        let fx = gs_t.borrow_mut().step(gesture::Input::Move, &ctx(focused, idx, p), &text_l);
                        if !fx.is_empty() {
                            on2(FieldEvent::Effects(fx), window, cx);
                        }
                    }
                    _ => {
                        if !gs_t.borrow().is_active() {
                            return;
                        }
                        let fx = gs_t.borrow_mut().step(gesture::Input::Up, &ctx(focused, idx, p), &text_l);
                        on2(FieldEvent::Effects(fx), window, cx);
                    }
                }
            });
            let (lay, geo2, on2, gs_l, text_l) = (layout.clone(), geo.clone(), on_p.clone(), gs.clone(), text_g.clone());
            let bar_l = geo.clone();
            window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                // No Down precedes a touch long press (taps alone synthesize
                // one), so a Started over the field starts the gesture itself.
                let fresh = e.phase == TouchPhase::Started
                    && visible.contains(&e.start_position)
                    && !(toolbar_shown && bar_l.get().toolbar.contains(&e.start_position));
                if !gs_l.borrow().is_active() && !fresh {
                    return;
                }
                let p = if e.phase == TouchPhase::Started { e.start_position } else { e.position };
                let idx = index_at(&lay, &geo2, &text_l, p);
                let ph = match e.phase {
                    TouchPhase::Started => gesture::Phase::Began,
                    TouchPhase::Moved => gesture::Phase::Moved,
                    _ => gesture::Phase::Ended,
                };
                let fx = gs_l.borrow_mut().step(gesture::Input::LongPress(ph), &ctx(focused, idx, p), &text_l);
                if gs_l.borrow().is_dragging() || !fx.is_empty() {
                    window.prevent_default();
                    cx.stop_propagation();
                }
                if !fx.is_empty() {
                    on2(FieldEvent::Effects(fx), window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    let scroll_x = if single { st.scroll_x.get() } else { 0.0 };
    let mut body = div().relative().min_w_0().overflow_hidden();
    body = if single { body.whitespace_nowrap() } else { body };
    let text_el = div().relative().left(px(-scroll_x)).child(styled);
    let placeholder: SharedString = placeholder.into();
    let ph_el = div().absolute().top_0().left_0().whitespace_nowrap().text_color(style.placeholder).opacity(ph_p).child(placeholder.clone());
    // Zero-height, invisible copy in flow: a content-sized field is never
    // narrower than its placeholder (the absolute one adds no width, so an
    // empty content-sized field was 0 wide and clipped it away).
    let ph_size = div().h_0().overflow_hidden().whitespace_nowrap().opacity(0.).child(placeholder);
    let mut root = div().id(id.clone()).relative().w_full().child(body.child(text_el).child(ph_size).child(ph_el)).child(overlay);
    if style.mono {
        root = root.font_family("Fira Code");
    }

    // Floating toolbar: centred above the selection, flips below near the
    // top, 16 dp gutter; kept through its exit.
    if bar_p > 0.0 && !st.toolbar.items.is_empty() {
        let g = st.geo.get();
        let mid_x: f32 = ((f32::from(g.start.x) + f32::from(g.end.x)) / 2.0) - f32::from(g.bounds.left());
        let top_rel: f32 = f32::from(g.start.y) - f32::from(g.bounds.top());
        let bar_h = 48.0;
        let flip = f32::from(g.start.y) - bar_h - 8.0 < 56.0;
        // Shared menu motion (toolbar and long-press popup are this one bar).
        // GPUI cannot scale a div, so the 0.9 -> 1 scale is approximated:
        // the bar's box (fill + border) is drawn at scale x size around its
        // centre behind the items, and the items fade with the bar.
        let (_, scale, rise) = crate::text_motion::menu_motion(bar_p);
        // Enters moving away from the text: up when above, down when flipped below.
        let y = if flip { top_rel + g.line_h + HANDLE + 8.0 - rise } else { top_rel - bar_h - 8.0 + rise };
        // Centre on the selection with the bar's real width (last frame's
        // measure; a generous guess before it is known), 16 dp from both edges.
        let bar_w = if g.toolbar.size.width > px(0.) { f32::from(g.toolbar.size.width) } else { 360.0 };
        let (lo, hi) = (16.0 - f32::from(g.bounds.left()), g.view_w - 16.0 - bar_w - f32::from(g.bounds.left()));
        let bar_left = (mid_x - bar_w / 2.0).min(hi).max(lo);
        let geo3 = st.geo.clone();
        let items = st.toolbar.items.clone();
        let bar = div()
            .id(("tf-bar", 0usize))
            .absolute()
            .top(px(y))
            .left(px(bar_left))
            .flex()
            .flex_row()
            .items_center()
            .h(px(bar_h))
            .px(px(4.))
            .child({
                let (ix, iy) = (bar_w * (1.0 - scale) / 2.0, bar_h * (1.0 - scale) / 2.0);
                div()
                    .absolute()
                    .left(px(ix))
                    .right(px(ix))
                    .top(px(iy))
                    .bottom(px(iy))
                    .rounded(px(24. * scale))
                    .bg(style.toolbar_bg)
                    .border(px(2.))
                    .border_color(style.toolbar_fg)
            })
            .text_color(style.toolbar_fg)
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .opacity(bar_p)
            .occlude()
            .children(items.into_iter().map(|it| {
                let on = on.clone();
                let key = format!("tf-bar-{}", toolbar_a11y_label(it));
                let node = style.bar_mark.as_ref().and_then(|m| (m.0)(key.clone(), toolbar_a11y_label(it)));
                div()
                    .id(SharedString::from(key))
                    .relative()
                    .children(node)
                    .min_h(px(48.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .child(toolbar_label(it))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on(FieldEvent::Toolbar(it), window, cx);
                    })
            }))
            .child(canvas(|_, _, _| {}, move |b, _, _, _| {
                let mut g = geo3.get();
                g.toolbar = b;
                geo3.set(g);
            }).absolute().top_0().left_0().size_full());
        let _ = toolbar_shown;
        root = root.child(gpui::deferred(bar).with_priority(2));
    }
    root.into_any_element()
}

/// The gesture state machine as a pure reducer (§6.5), tested without GPUI.
pub mod gesture {
    use std::ops::Range;
    use std::time::{Duration, Instant};

    use gpui::{Pixels, Point};
    use tang_core::text_edit::{Selection, TextEdit};

    use super::{DOUBLE_TAP_MS, TOUCH_SLOP};

    /// The press landed on the caret (within one grapheme of it).
    fn near_caret(text: &str, idx: usize, head: usize) -> bool {
        idx == head || TextEdit::prev_grapheme(text, head) == idx || TextEdit::next_grapheme(text, head) == idx
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Handle {
        Start,
        End,
        Caret,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Phase {
        Began,
        Moved,
        Ended,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Input {
        Down { handle: Option<Handle> },
        Move,
        Up,
        LongPress(Phase),
    }

    /// What the owner applies to its state.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Effect {
        Focus,
        SetCaret(usize),
        SetSel { anchor: usize, head: usize },
        SelectWord(usize),
        ShowHandles(bool),
        ShowToolbar,
        HideToolbar,
        ToggleToolbar,
        Haptic,
        /// Push the model to the IME mirror.
        ImeSync,
    }

    /// Per-event context.
    #[derive(Clone, Copy, Debug)]
    pub struct Ctx {
        pub focused: bool,
        pub multi_line: bool,
        pub sel: Selection,
        /// Hit-tested index under the pointer.
        pub idx: usize,
        pub x: f32,
        pub y: f32,
        pub now: Instant,
    }

    #[derive(Clone, Debug, PartialEq, Default)]
    pub enum Gesture {
        #[default]
        Idle,
        Pressed { x: f32, y: f32, t0: Instant, idx: usize },
        /// Not ours (unfocused drag, field scroll): ignore until up.
        PassThrough,
        DraggingCaret,
        SelectingByDrag { word: Range<usize> },
        DraggingHandle { which: Handle, fixed: usize },
    }

    #[derive(Clone, Debug, Default)]
    pub struct GestureState {
        pub g: Gesture,
        pub last_tap: Option<(Instant, usize)>,
        /// A press outside the focused field (blur on a clean tap).
        pub outside_down: Option<Point<Pixels>>,
    }

    impl GestureState {
        pub fn is_active(&self) -> bool {
            self.g != Gesture::Idle
        }
        pub fn is_dragging(&self) -> bool {
            matches!(self.g, Gesture::DraggingCaret | Gesture::SelectingByDrag { .. } | Gesture::DraggingHandle { .. })
        }

        pub fn step(&mut self, input: Input, c: &Ctx, text: &str) -> Vec<Effect> {
            use Effect::*;
            let mut fx = Vec::new();
            let g = std::mem::take(&mut self.g);
            self.g = match (g, input) {
                // A tap shows the caret handle right under the text, so the
                // second tap of a double-tap lands on it: inside the double-tap
                // window it is a plain press (a drag from it still moves the
                // caret via Pressed → DraggingCaret).
                (_, Input::Down { handle: Some(h) })
                    if c.focused
                        && !(h == Handle::Caret
                            && self.last_tap.is_some_and(|(at, _)| c.now.saturating_duration_since(at) < Duration::from_millis(DOUBLE_TAP_MS))) =>
                {
                    let r = c.sel.range();
                    let fixed = match h {
                        Handle::Start => r.end,
                        Handle::End => r.start,
                        Handle::Caret => c.sel.head,
                    };
                    fx.push(HideToolbar);
                    Gesture::DraggingHandle { which: h, fixed }
                }
                (_, Input::Down { .. }) => Gesture::Pressed { x: c.x, y: c.y, t0: c.now, idx: c.idx },
                (Gesture::Pressed { x, y, t0, idx }, Input::Move) => {
                    let (dx, dy) = ((c.x - x).abs(), (c.y - y).abs());
                    if dx.max(dy) <= TOUCH_SLOP {
                        Gesture::Pressed { x, y, t0, idx }
                    } else if !c.focused || dy > dx || !(c.sel.is_empty() && near_caret(text, idx, c.sel.head)) {
                        // Only a drag that starts on the caret moves it; any
                        // other swipe (page change, scroll) passes through.
                        Gesture::PassThrough
                    } else {
                        fx.extend([HideToolbar, SetCaret(c.idx)]);
                        Gesture::DraggingCaret
                    }
                }
                (Gesture::Idle, Input::LongPress(Phase::Began)) => {
                    // Touch platforms synthesize Down/Up only for a completed
                    // tap, so a stationary long press arrives from Idle; the
                    // owner forwards it only when it started over the field.
                    if !c.focused {
                        fx.push(Focus);
                    }
                    let word = TextEdit::word_range_at(text, c.idx);
                    fx.extend([SelectWord(c.idx), Haptic, ShowHandles(true), HideToolbar]);
                    Gesture::SelectingByDrag { word }
                }
                (Gesture::Pressed { idx, .. }, Input::LongPress(Phase::Began)) => {
                    if !c.focused {
                        fx.push(Focus);
                    }
                    let word = TextEdit::word_range_at(text, idx);
                    fx.extend([SelectWord(idx), Haptic, ShowHandles(true), HideToolbar]);
                    Gesture::SelectingByDrag { word }
                }
                (Gesture::Pressed { t0, idx, .. }, Input::Up) => {
                    let quick = c.now.saturating_duration_since(t0) < Duration::from_millis(DOUBLE_TAP_MS);
                    let near = |a: usize, b: usize| a == b || TextEdit::prev_grapheme(text, a) == b || TextEdit::next_grapheme(text, a) == b;
                    let double = quick && c.focused && self.last_tap.is_some_and(|(at, i)| c.now.saturating_duration_since(at) < Duration::from_millis(DOUBLE_TAP_MS) && near(i, idx));
                    if double {
                        self.last_tap = None;
                        fx.extend([SelectWord(idx), ShowHandles(true), ShowToolbar]);
                    } else {
                        self.last_tap = Some((c.now, idx));
                        if !c.focused {
                            fx.extend([Focus, SetCaret(idx), ImeSync]);
                        } else if c.sel.is_empty() && idx == c.sel.head {
                            fx.extend([ShowHandles(true), ToggleToolbar]);
                        } else {
                            fx.extend([SetCaret(idx), ShowHandles(true), HideToolbar, ImeSync]);
                        }
                    }
                    Gesture::Idle
                }
                (Gesture::DraggingCaret, Input::Move) => {
                    fx.push(SetCaret(c.idx));
                    Gesture::DraggingCaret
                }
                (Gesture::DraggingCaret, Input::Up) => {
                    fx.push(ImeSync);
                    Gesture::Idle
                }
                (Gesture::SelectingByDrag { word }, Input::LongPress(Phase::Moved) | Input::Move) => {
                    let w = TextEdit::word_range_at(text, c.idx);
                    let (anchor, head) = if c.idx >= word.start { (word.start, w.end.max(word.end)) } else { (word.end, w.start.min(word.start)) };
                    fx.push(SetSel { anchor, head });
                    Gesture::SelectingByDrag { word }
                }
                (Gesture::SelectingByDrag { .. }, Input::LongPress(Phase::Ended) | Input::Up) => {
                    fx.extend([ImeSync, ShowToolbar]);
                    Gesture::Idle
                }
                (Gesture::DraggingHandle { which, fixed }, Input::Move) => {
                    if which == Handle::Caret {
                        fx.push(SetCaret(c.idx));
                        Gesture::DraggingHandle { which, fixed }
                    } else {
                        // Keep at least one grapheme selected; crossing swaps roles.
                        let mut head = c.idx;
                        if head == fixed {
                            head = if which == Handle::End { TextEdit::next_grapheme(text, fixed) } else { TextEdit::prev_grapheme(text, fixed) };
                            if head == fixed {
                                head = if which == Handle::End { TextEdit::prev_grapheme(text, fixed) } else { TextEdit::next_grapheme(text, fixed) };
                            }
                        }
                        let which = if head < fixed { Handle::Start } else { Handle::End };
                        fx.push(SetSel { anchor: fixed, head });
                        Gesture::DraggingHandle { which, fixed }
                    }
                }
                (Gesture::DraggingHandle { .. }, Input::Up) => {
                    fx.extend([ImeSync, ShowToolbar]);
                    Gesture::Idle
                }
                (Gesture::PassThrough, Input::Up) => Gesture::Idle,
                (g @ (Gesture::PassThrough | Gesture::DraggingHandle { .. } | Gesture::DraggingCaret | Gesture::SelectingByDrag { .. }), _) => g,
                (Gesture::Pressed { x, y, t0, idx }, _) => Gesture::Pressed { x, y, t0, idx },
                (_, _) => Gesture::Idle,
            };
            fx
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn ctx(focused: bool, sel: Selection, idx: usize, x: f32, now: Instant) -> Ctx {
            Ctx { focused, multi_line: false, sel, idx, x, y: 0.0, now }
        }

        #[test]
        fn tap_focuses_then_places_caret() {
            let t0 = Instant::now();
            let mut g = GestureState::default();
            let text = "hello world";
            g.step(Input::Down { handle: None }, &ctx(false, Selection::caret(11), 3, 30.0, t0), text);
            let fx = g.step(Input::Up, &ctx(false, Selection::caret(11), 3, 30.0, t0), text);
            assert_eq!(fx, vec![Effect::Focus, Effect::SetCaret(3), Effect::ImeSync]);
            // A later tap (not a double) on a focused field moves the caret.
            let t1 = t0 + Duration::from_millis(800);
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(3), 8, 80.0, t1), text);
            let fx = g.step(Input::Up, &ctx(true, Selection::caret(3), 8, 80.0, t1), text);
            assert!(fx.contains(&Effect::SetCaret(8)) && fx.contains(&Effect::ImeSync));
            assert_eq!(g.g, Gesture::Idle);
        }

        #[test]
        fn sideways_swipe_passes_through_unless_it_starts_on_the_caret() {
            let t0 = Instant::now();
            let text = "hello world";
            let mut g = GestureState::default();
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(11), 2, 20.0, t0), text);
            g.step(Input::Move, &ctx(true, Selection::caret(11), 6, 60.0, t0), text);
            assert_eq!(g.g, Gesture::PassThrough, "page swipe from mid-text");
            let mut g = GestureState::default();
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(3), 3, 30.0, t0), text);
            let fx = g.step(Input::Move, &ctx(true, Selection::caret(3), 6, 60.0, t0), text);
            assert_eq!(g.g, Gesture::DraggingCaret);
            assert!(fx.contains(&Effect::SetCaret(6)));
        }

        #[test]
        fn double_tap_selects_word() {
            let t0 = Instant::now();
            let mut g = GestureState::default();
            let text = "hello world";
            let s = Selection::caret(0);
            g.step(Input::Down { handle: None }, &ctx(true, s, 7, 70.0, t0), text);
            g.step(Input::Up, &ctx(true, s, 7, 70.0, t0), text);
            let t1 = t0 + Duration::from_millis(150);
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(7), 7, 70.0, t1), text);
            let fx = g.step(Input::Up, &ctx(true, Selection::caret(7), 7, 70.0, t1), text);
            assert_eq!(fx, vec![Effect::SelectWord(7), Effect::ShowHandles(true), Effect::ShowToolbar]);
        }

        #[test]
        fn double_tap_on_the_caret_handle_selects_word() {
            // Phone regression: the first tap shows the caret handle under the
            // text and the second tap hits it; it used to open the caret menu.
            let t0 = Instant::now();
            let mut g = GestureState::default();
            let text = "tang gang";
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(9), 2, 20.0, t0), text);
            g.step(Input::Up, &ctx(true, Selection::caret(9), 2, 20.0, t0), text);
            let t1 = t0 + Duration::from_millis(170);
            g.step(Input::Down { handle: Some(Handle::Caret) }, &ctx(true, Selection::caret(2), 2, 20.0, t1), text);
            let fx = g.step(Input::Up, &ctx(true, Selection::caret(2), 2, 20.0, t1), text);
            assert_eq!(fx, vec![Effect::SelectWord(2), Effect::ShowHandles(true), Effect::ShowToolbar]);
            // Later, a press on the caret handle is a handle drag again.
            let t2 = t1 + Duration::from_millis(900);
            g.step(Input::Down { handle: Some(Handle::Caret) }, &ctx(true, Selection::caret(2), 2, 20.0, t2), text);
            assert!(matches!(g.g, Gesture::DraggingHandle { .. }));
        }

        #[test]
        fn stationary_long_press_selects_word_and_shows_toolbar() {
            // Touch: no Down before the long press, finger never moves.
            let t0 = Instant::now();
            let text = "one two three";
            let mut g = GestureState::default();
            let fx = g.step(Input::LongPress(Phase::Began), &ctx(false, Selection::caret(0), 5, 50.0, t0), text);
            assert_eq!(fx, vec![Effect::Focus, Effect::SelectWord(5), Effect::Haptic, Effect::ShowHandles(true), Effect::HideToolbar]);
            let fx = g.step(Input::LongPress(Phase::Ended), &ctx(true, Selection { anchor: 4, head: 7 }, 5, 50.0, t0), text);
            assert_eq!(fx, vec![Effect::ImeSync, Effect::ShowToolbar]);
            assert_eq!(g.g, Gesture::Idle);
            // Same with a preceding Down (mouse platforms).
            let mut g = GestureState::default();
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(0), 5, 50.0, t0), text);
            let fx = g.step(Input::LongPress(Phase::Began), &ctx(true, Selection::caret(0), 5, 50.0, t0), text);
            assert!(fx.contains(&Effect::SelectWord(5)) && !fx.contains(&Effect::Focus));
            assert_eq!(g.step(Input::LongPress(Phase::Ended), &ctx(true, Selection { anchor: 4, head: 7 }, 5, 50.0, t0), text), vec![Effect::ImeSync, Effect::ShowToolbar]);
        }

        #[test]
        fn long_press_then_drag_extends_by_word() {
            let t0 = Instant::now();
            let mut g = GestureState::default();
            let text = "one two three";
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(0), 5, 50.0, t0), text);
            let fx = g.step(Input::LongPress(Phase::Began), &ctx(true, Selection::caret(0), 5, 50.0, t0), text);
            assert!(fx.contains(&Effect::SelectWord(5)) && fx.contains(&Effect::Haptic));
            let fx = g.step(Input::LongPress(Phase::Moved), &ctx(true, Selection { anchor: 4, head: 7 }, 10, 100.0, t0), text);
            assert_eq!(fx, vec![Effect::SetSel { anchor: 4, head: 13 }]);
            let fx = g.step(Input::LongPress(Phase::Moved), &ctx(true, Selection { anchor: 4, head: 13 }, 1, 10.0, t0), text);
            assert_eq!(fx, vec![Effect::SetSel { anchor: 7, head: 0 }]);
            let fx = g.step(Input::LongPress(Phase::Ended), &ctx(true, Selection { anchor: 7, head: 0 }, 1, 10.0, t0), text);
            assert_eq!(fx, vec![Effect::ImeSync, Effect::ShowToolbar]);
            assert!(g.step(Input::Up, &ctx(true, Selection::caret(0), 1, 10.0, t0), text).is_empty());
        }

        #[test]
        fn handle_crossover_swaps() {
            let t0 = Instant::now();
            let mut g = GestureState::default();
            let text = "abcdefgh";
            let s = Selection { anchor: 2, head: 5 };
            g.step(Input::Down { handle: Some(Handle::End) }, &ctx(true, s, 5, 50.0, t0), text);
            assert_eq!(g.g, Gesture::DraggingHandle { which: Handle::End, fixed: 2 });
            let fx = g.step(Input::Move, &ctx(true, s, 0, 0.0, t0), text);
            assert_eq!(fx, vec![Effect::SetSel { anchor: 2, head: 0 }]);
            assert_eq!(g.g, Gesture::DraggingHandle { which: Handle::Start, fixed: 2 });
            // Landing on the fixed end keeps one grapheme selected.
            let fx = g.step(Input::Move, &ctx(true, s, 2, 20.0, t0), text);
            assert_eq!(fx, vec![Effect::SetSel { anchor: 2, head: 1 }]);
            let fx = g.step(Input::Up, &ctx(true, s, 2, 20.0, t0), text);
            assert_eq!(fx, vec![Effect::ImeSync, Effect::ShowToolbar]);
        }

        #[test]
        fn slop_passes_unfocused_drag_through() {
            let t0 = Instant::now();
            let mut g = GestureState::default();
            let text = "abc";
            g.step(Input::Down { handle: None }, &ctx(false, Selection::caret(3), 1, 10.0, t0), text);
            assert!(g.step(Input::Move, &ctx(false, Selection::caret(3), 1, 12.0, t0), text).is_empty());
            assert!(matches!(g.g, Gesture::Pressed { .. }));
            assert!(g.step(Input::Move, &ctx(false, Selection::caret(3), 2, 60.0, t0), text).is_empty());
            assert_eq!(g.g, Gesture::PassThrough);
            assert!(!g.is_dragging());
            assert!(g.step(Input::Up, &ctx(false, Selection::caret(3), 2, 60.0, t0), text).is_empty());
            assert_eq!(g.g, Gesture::Idle);
            // Focused + horizontal, but started away from the caret: still a
            // swipe (pager), not a caret drag.
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(3), 1, 10.0, t0), text);
            assert!(g.step(Input::Move, &ctx(true, Selection::caret(3), 2, 60.0, t0), text).is_empty());
            assert_eq!(g.g, Gesture::PassThrough);
            g.step(Input::Up, &ctx(true, Selection::caret(3), 2, 60.0, t0), text);
            // Focused + horizontal, started on the caret: caret drag.
            g.step(Input::Down { handle: None }, &ctx(true, Selection::caret(3), 3, 10.0, t0), text);
            let fx = g.step(Input::Move, &ctx(true, Selection::caret(3), 2, 60.0, t0), text);
            assert_eq!(fx, vec![Effect::HideToolbar, Effect::SetCaret(2)]);
            assert!(g.is_dragging());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_is_solid_after_activity_then_ramps() {
        assert_eq!(blink(Duration::from_millis(100)), (1.0, false));
        assert_eq!(blink(Duration::from_millis(600)).0, 1.0);
        let (a, r) = blink(Duration::from_millis(950));
        assert!(r && a > 0.0 && a < 1.0);
        assert_eq!(blink(Duration::from_millis(1200)), (0.0, false));
    }

    #[test]
    fn presence_ramps_both_ways() {
        let now = Instant::now();
        assert_eq!(presence(true, Some(now - Duration::from_secs(1)), now, BAR_IN, BAR_OUT), 1.0);
        assert_eq!(presence(false, None, now, BAR_IN, BAR_OUT), 0.0);
        let mid = presence(false, Some(now - Duration::from_millis(50)), now, BAR_IN, BAR_OUT);
        assert!(mid > 0.0 && mid < 1.0);
    }

    #[test]
    fn toolbar_labels_are_literal() {
        for i in [ToolbarItem::Cut, ToolbarItem::Copy, ToolbarItem::Paste, ToolbarItem::SelectAll] {
            assert_eq!(toolbar_label(i), toolbar_a11y_label(i));
            assert!(!toolbar_a11y_label(i).contains("ang"));
        }
    }
}
