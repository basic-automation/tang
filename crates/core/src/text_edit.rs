//! The text-field editing model (docs/design/text-fields.md §3).
//!
//! Pure Rust, no GPUI or JNI: text, a selection (fixed `anchor`, moving
//! `head`), and the IME composing (marked) range. All offsets are bytes on
//! grapheme-cluster boundaries. Every text mutation goes through `splice`, the
//! one place an undo stack can wrap later (§3.5).

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Byte offsets into the text, always on grapheme-cluster boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Selection {
    /// Fixed end.
    pub anchor: usize,
    /// Moving end (the caret).
    pub head: usize,
}

impl Selection {
    pub fn caret(i: usize) -> Self {
        Self { anchor: i, head: i }
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
    /// The head sits before the anchor.
    pub fn reversed(&self) -> bool {
        self.head < self.anchor
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    SingleLine,
    MultiLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    LineStart,
    LineEnd,
    Up,
    Down,
}

/// What the caller should do after an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Changed,
    Submit,
    /// Over the cap, or a newline in a single-line field.
    Rejected,
}

impl Outcome {
    pub fn changed(self) -> bool {
        self == Outcome::Changed
    }
    /// Combine two outcomes of one compound op: Submit wins, then Changed.
    fn or(self, o: Outcome) -> Outcome {
        use Outcome::*;
        match (self, o) {
            (Submit, _) | (_, Submit) => Submit,
            (Changed, _) | (_, Changed) => Changed,
            (Rejected, _) | (_, Rejected) => Rejected,
            _ => None,
        }
    }
}

/// Result of applying the IME mirror's state (§5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorSync {
    pub outcome: Outcome,
    /// Rust's state differs from the mirror's (cap trim, newline in a
    /// single-line field): echo it back with `ime_sync`.
    pub diverged: bool,
}

#[derive(Clone, Debug)]
pub struct TextEdit {
    text: String,
    sel: Selection,
    marked: Option<Range<usize>>,
    max_chars: usize,
    mode: Mode,
    rev: u64,
    sel_rev: u64,
    trimmed: bool,
}

impl Default for TextEdit {
    fn default() -> Self {
        Self::new("", Mode::SingleLine, usize::MAX)
    }
}

impl TextEdit {
    /// Caret at the end. `text` is clamped to the cap and mode.
    pub fn new(text: &str, mode: Mode, max_chars: usize) -> Self {
        let mut t = Self { text: String::new(), sel: Selection::default(), marked: None, max_chars, mode, rev: 0, sel_rev: 0, trimmed: false };
        let clean = t.clean(text);
        let s = take_graphemes(&clean, max_chars);
        t.text = s.to_string();
        t.sel = Selection::caret(t.text.len());
        t.check();
        t
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn selection(&self) -> Selection {
        self.sel
    }
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn max_chars(&self) -> usize {
        self.max_chars
    }
    pub fn rev(&self) -> u64 {
        self.rev
    }
    pub fn sel_rev(&self) -> u64 {
        self.sel_rev
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn selected_text(&self) -> &str {
        &self.text[self.sel.range()]
    }
    /// Whether the last edit was trimmed to the cap; clears the flag.
    pub fn take_trimmed(&mut self) -> bool {
        std::mem::take(&mut self.trimmed)
    }

    // ── selection ──

    /// Snaps both ends to grapheme boundaries (clamped to the text).
    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        let s = Selection { anchor: snap(&self.text, anchor), head: snap(&self.text, head) };
        self.put_sel(s);
    }

    pub fn set_caret(&mut self, i: usize) {
        self.set_selection(i, i);
    }

    pub fn select_all(&mut self) {
        self.put_sel(Selection { anchor: 0, head: self.text.len() });
    }

    /// The word under or touching `i`; the whitespace run if between words.
    pub fn select_word_at(&mut self, i: usize) {
        let r = Self::word_range_at(&self.text, snap(&self.text, i));
        self.put_sel(Selection { anchor: r.start, head: r.end });
    }

    pub fn move_caret(&mut self, m: Move, extend: bool) {
        let t = &self.text;
        let h = self.sel.head;
        let collapse = !extend && !self.sel.is_empty();
        let to = match m {
            Move::Left if collapse => self.sel.range().start,
            Move::Right if collapse => self.sel.range().end,
            Move::Left => Self::prev_grapheme(t, h),
            Move::Right => Self::next_grapheme(t, h),
            Move::WordLeft => word_left(t, h),
            Move::WordRight => word_right(t, h),
            Move::Home => 0,
            Move::End => t.len(),
            Move::LineStart => Self::line_range_at(t, h).start,
            Move::LineEnd => Self::line_range_at(t, h).end,
            Move::Up => vertical(t, h, false),
            Move::Down => vertical(t, h, true),
        };
        let anchor = if extend { self.sel.anchor } else { to };
        self.put_sel(Selection { anchor, head: to });
    }

    // ── edits ──

    /// Replaces the marked range, else the selection. A newline in a
    /// single-line field submits (text before it is kept).
    pub fn insert(&mut self, s: &str) -> Outcome {
        let r = self.marked.clone().unwrap_or(self.sel.range());
        self.replace(r, s)
    }

    pub fn replace(&mut self, r: Range<usize>, s: &str) -> Outcome {
        let (s, submit) = self.split_submit(s);
        let (o, end) = self.splice(r, s);
        if o.changed() {
            self.put_sel(Selection::caret(end));
        }
        self.unmark();
        self.check();
        if submit {
            Outcome::Submit
        } else {
            o
        }
    }

    /// Deletes the selection, else the previous grapheme.
    pub fn backspace(&mut self) -> Outcome {
        self.unmark();
        let r = self.sel.range();
        let r = if r.is_empty() { Self::prev_grapheme(&self.text, r.start)..r.end } else { r };
        self.delete(r)
    }

    /// Deletes the selection, else the next grapheme.
    pub fn delete_forward(&mut self) -> Outcome {
        self.unmark();
        let r = self.sel.range();
        let r = if r.is_empty() { r.start..Self::next_grapheme(&self.text, r.end) } else { r };
        self.delete(r)
    }

    pub fn delete_word_back(&mut self) -> Outcome {
        self.unmark();
        let r = self.sel.range();
        let r = if r.is_empty() { word_left(&self.text, r.start)..r.end } else { r };
        self.delete(r)
    }

    /// Deletes `before` graphemes before and `after` graphemes after the
    /// selection, keeping the selection itself.
    pub fn delete_surrounding(&mut self, before: usize, after: usize) -> Outcome {
        self.unmark();
        let r = self.sel.range();
        let mut end = r.end;
        for _ in 0..after {
            end = Self::next_grapheme(&self.text, end);
        }
        let mut start = r.start;
        for _ in 0..before {
            start = Self::prev_grapheme(&self.text, start);
        }
        let (a, _) = self.splice(r.end..end, "");
        let (b, _) = self.splice(start..r.start, "");
        let len = r.end - r.start;
        let rev = self.sel.reversed();
        let (a2, h2) = if rev { (start + len, start) } else { (start, start + len) };
        self.put_sel(Selection { anchor: a2, head: h2 });
        self.check();
        a.or(b)
    }

    pub fn cut(&mut self) -> Option<String> {
        let s = self.copy()?;
        self.delete(self.sel.range());
        Some(s)
    }

    pub fn copy(&self) -> Option<String> {
        (!self.sel.is_empty()).then(|| self.selected_text().to_string())
    }

    /// Replaces the selection. Single-line: newlines become spaces. Trimmed
    /// to the cap (`take_trimmed`).
    pub fn paste(&mut self, s: &str) -> Outcome {
        let s = self.clean(s);
        let r = self.marked.clone().unwrap_or(self.sel.range());
        let (o, end) = self.splice(r, &s);
        if o.changed() {
            self.put_sel(Selection::caret(end));
        }
        self.unmark();
        self.check();
        o
    }

    /// Replace the whole text programmatically (clears, restores). Caret at end.
    pub fn set_text(&mut self, s: &str) -> Outcome {
        let s = self.clean(s);
        let len = self.text.len();
        let (o, end) = self.splice(0..len, &s);
        self.unmark();
        self.put_sel(Selection::caret(end));
        self.check();
        o
    }

    // ── IME composition ──

    /// Replace `replace` (else the marked range, else the selection) with
    /// `s` and mark it. `sel_in_new` is relative to the inserted text.
    pub fn set_marked(&mut self, replace: Option<Range<usize>>, s: &str, sel_in_new: Option<Range<usize>>) -> Outcome {
        let s = self.clean(s);
        let r = replace.or_else(|| self.marked.clone()).unwrap_or(self.sel.range());
        let start = snap(&self.text, r.start.min(r.end));
        let (o, end) = self.splice(r, &s);
        let marked = (end > start).then(|| start..end);
        let sel = match sel_in_new {
            Some(n) => {
                let a = snap(&self.text, (start + n.start).min(end));
                let b = snap(&self.text, (start + n.end).min(end));
                Selection { anchor: a, head: b }
            }
            None => Selection::caret(end),
        };
        if self.marked != marked {
            self.marked = marked;
            self.sel_rev += 1;
        }
        self.put_sel(sel);
        self.check();
        o
    }

    pub fn unmark(&mut self) {
        if self.marked.take().is_some() {
            self.sel_rev += 1;
        }
    }

    /// Bring the model to the IME mirror's state: its text (applied as one
    /// diff splice, so caps and newline rules still hold), selection and
    /// composing span, all in UTF-16 units (§5).
    pub fn apply_mirror(&mut self, text: &str, sel16: (usize, usize), comp16: Option<(usize, usize)>) -> MirrorSync {
        let mut outcome = Outcome::None;
        if text != self.text {
            let (p, s) = common_affixes(&self.text, text);
            // Snap the diff outwards to grapheme boundaries of the old text;
            // outside the diff both texts are equal, so offsets line up.
            let ps = snap(&self.text, p);
            let old_end = snap_up(&self.text, self.text.len() - s);
            let suffix = self.text.len() - old_end;
            // A pure deletion that clips a cluster (an IME deleting one code
            // point of a ZWJ family) removes the whole cluster.
            let ins = if text.len() - s == p { "" } else { &text[ps..text.len() - suffix] };
            let (ins, submit) = self.split_submit(ins);
            let (o, end) = self.splice(ps..old_end, ins);
            self.put_sel(Selection::caret(end));
            outcome = if submit { Outcome::Submit } else { o };
        }
        let same = self.text == text;
        if same {
            let a = snap(text, utf16_to_byte_in(text, sel16.0));
            let b = snap(text, utf16_to_byte_in(text, sel16.1));
            self.put_sel(Selection { anchor: a, head: b });
            let marked = comp16
                .map(|(a, b)| (utf16_to_byte_in(text, a.min(b)), utf16_to_byte_in(text, a.max(b))))
                .map(|(a, b)| snap(text, a)..snap_up(text, b))
                .filter(|r| !r.is_empty());
            if self.marked != marked {
                self.marked = marked;
                self.sel_rev += 1;
            }
        } else {
            self.unmark();
        }
        self.check();
        MirrorSync { outcome, diverged: !same }
    }

    // ── UTF-16 bridge ──

    pub fn utf16_len(&self) -> usize {
        self.text.encode_utf16().count()
    }
    pub fn byte_to_utf16(&self, b: usize) -> usize {
        let b = floor_char(&self.text, b.min(self.text.len()));
        self.text[..b].encode_utf16().count()
    }
    /// Snaps inside surrogate pairs and grapheme clusters (to the start).
    pub fn utf16_to_byte(&self, u: usize) -> usize {
        snap(&self.text, utf16_to_byte_in(&self.text, u))
    }
    pub fn range_to_utf16(&self, r: Range<usize>) -> Range<usize> {
        self.byte_to_utf16(r.start)..self.byte_to_utf16(r.end)
    }

    // ── word / line helpers ──

    /// UAX #29 word under/next to `i`; a word is a segment with an
    /// alphanumeric char. Between words: the whitespace/punctuation run.
    pub fn word_range_at(text: &str, i: usize) -> Range<usize> {
        if text.is_empty() {
            return 0..0;
        }
        let i = i.min(text.len());
        let mut prev: Option<Range<usize>> = None;
        for (s, w) in text.split_word_bound_indices() {
            let r = s..s + w.len();
            if i < r.end || r.end == text.len() {
                if is_word(w) {
                    return r;
                }
                if let Some(p) = prev.filter(|p| p.end == i && is_word(&text[p.clone()])) {
                    return p;
                }
                if i == text.len() && i == r.end && r.start < i {
                    return r;
                }
                return r;
            }
            prev = Some(r);
        }
        text.len()..text.len()
    }

    pub fn prev_grapheme(text: &str, i: usize) -> usize {
        let i = floor_char(text, i.min(text.len()));
        GraphemeCursor::new(i, text.len(), true).prev_boundary(text, 0).ok().flatten().unwrap_or(0)
    }

    pub fn next_grapheme(text: &str, i: usize) -> usize {
        let i = floor_char(text, i.min(text.len()));
        GraphemeCursor::new(i, text.len(), true).next_boundary(text, 0).ok().flatten().unwrap_or(text.len())
    }

    /// The line (without its '\n') containing `i`.
    pub fn line_range_at(text: &str, i: usize) -> Range<usize> {
        let i = i.min(text.len());
        let start = text[..i].rfind('\n').map_or(0, |p| p + 1);
        let end = text[i..].find('\n').map_or(text.len(), |p| i + p);
        start..end
    }

    pub fn grapheme_count(&self) -> usize {
        self.text.graphemes(true).count()
    }

    // ── private ──

    fn put_sel(&mut self, s: Selection) {
        if s != self.sel {
            self.sel = s;
            self.sel_rev += 1;
        }
    }

    fn delete(&mut self, r: Range<usize>) -> Outcome {
        let start = r.start;
        let (o, _) = self.splice(r, "");
        if o.changed() {
            self.put_sel(Selection::caret(start));
        }
        self.check();
        o
    }

    /// Mode cleanup for pasted/composed text: single-line folds newlines.
    fn clean(&self, s: &str) -> String {
        match self.mode {
            Mode::MultiLine => s.replace("\r\n", "\n").replace('\r', "\n"),
            Mode::SingleLine if s.contains(['\n', '\r']) => s.replace("\r\n", " ").replace(['\n', '\r'], " "),
            Mode::SingleLine => s.to_string(),
        }
    }

    /// Single-line: text up to the first newline, and whether one was there.
    fn split_submit<'a>(&self, s: &'a str) -> (std::borrow::Cow<'a, str>, bool) {
        match self.mode {
            Mode::SingleLine => match s.find(['\n', '\r']) {
                Some(p) => (s[..p].into(), true),
                None => (s.into(), false),
            },
            Mode::MultiLine => (self.clean(s).into(), false),
        }
    }

    /// The one mutation point: replace `r` (snapped outwards to grapheme
    /// boundaries) with `s`, trimmed to the cap. Clears `marked`. Returns
    /// the outcome and the end of the inserted text.
    fn splice(&mut self, r: Range<usize>, s: impl AsRef<str>) -> (Outcome, usize) {
        let s = s.as_ref();
        let (a, b) = (r.start.min(r.end), r.start.max(r.end));
        let start = snap(&self.text, a);
        let end = snap_up(&self.text, b).max(start);
        let removed = self.text[start..end].graphemes(true).count();
        let kept = self.grapheme_count() - removed;
        let avail = self.max_chars.saturating_sub(kept);
        let ins = take_graphemes(s, avail);
        if ins.len() < s.len() {
            self.trimmed = true;
        }
        if start == end && ins.is_empty() {
            return (if s.is_empty() { Outcome::None } else { Outcome::Rejected }, start);
        }
        if &self.text[start..end] == ins {
            return (Outcome::None, start + ins.len());
        }
        self.text.replace_range(start..end, ins);
        self.rev += 1;
        if self.marked.take().is_some() {
            self.sel_rev += 1;
        }
        // Keep the selection valid until the caller sets it.
        let fix = |i: usize, t: &str| snap(t, i);
        let sel = Selection { anchor: fix(self.sel.anchor, &self.text), head: fix(self.sel.head, &self.text) };
        self.put_sel(sel);
        (Outcome::Changed, start + ins.len())
    }

    fn check(&self) {
        debug_assert!(self.sel.anchor <= self.text.len() && self.sel.head <= self.text.len());
        debug_assert!(is_boundary(&self.text, self.sel.anchor), "anchor {} in {:?}", self.sel.anchor, self.text);
        debug_assert!(is_boundary(&self.text, self.sel.head), "head {} in {:?}", self.sel.head, self.text);
        if let Some(m) = &self.marked {
            debug_assert!(m.start <= m.end && m.end <= self.text.len());
            debug_assert!(is_boundary(&self.text, m.start) && is_boundary(&self.text, m.end));
        }
        debug_assert!(self.max_chars == usize::MAX || self.grapheme_count() <= self.max_chars);
        debug_assert!(self.mode == Mode::MultiLine || !self.text.contains(['\n', '\r']));
    }
}

/// Floating toolbar actions (§6.8), in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarItem {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Which toolbar items show. Empty means no toolbar.
pub fn toolbar_items(sel: Selection, len: usize, clip_has_text: bool) -> Vec<ToolbarItem> {
    let mut v = Vec::with_capacity(4);
    if !sel.is_empty() {
        v.push(ToolbarItem::Cut);
        v.push(ToolbarItem::Copy);
    }
    if clip_has_text {
        v.push(ToolbarItem::Paste);
    }
    if len > 0 && sel.range() != (0..len) {
        v.push(ToolbarItem::SelectAll);
    }
    v
}

// ── free helpers ──

fn is_word(w: &str) -> bool {
    w.chars().any(char::is_alphanumeric)
}

fn floor_char(t: &str, mut i: usize) -> usize {
    while i > 0 && !t.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn is_boundary(t: &str, i: usize) -> bool {
    if i == 0 || i == t.len() {
        return true;
    }
    t.is_char_boundary(i) && GraphemeCursor::new(i, t.len(), true).is_boundary(t, 0).unwrap_or(false)
}

/// Clamp, then snap down to a grapheme boundary.
fn snap(t: &str, i: usize) -> usize {
    let i = floor_char(t, i.min(t.len()));
    if is_boundary(t, i) {
        i
    } else {
        TextEdit::prev_grapheme(t, i)
    }
}

/// Clamp, then snap up to a grapheme boundary.
fn snap_up(t: &str, i: usize) -> usize {
    let i = i.min(t.len());
    if is_boundary(t, i) {
        i
    } else {
        TextEdit::next_grapheme(t, floor_char(t, i))
    }
}

fn take_graphemes(s: &str, n: usize) -> &str {
    if n == usize::MAX {
        return s;
    }
    match s.grapheme_indices(true).nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

fn utf16_to_byte_in(t: &str, u: usize) -> usize {
    let mut acc = 0;
    for (b, ch) in t.char_indices() {
        if acc >= u {
            return b;
        }
        acc += ch.len_utf16();
        if acc > u {
            return b; // inside a surrogate pair: snap to the char start
        }
    }
    t.len()
}

/// Common prefix and suffix byte lengths (char-aligned, non-overlapping).
fn common_affixes(a: &str, b: &str) -> (usize, usize) {
    let p: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let max_s = (a.len() - p).min(b.len() - p);
    let s: usize = a[p..].chars().rev().zip(b[p..].chars().rev()).map_while(|(x, y)| (x == y).then_some(x.len_utf8())).scan(0, |acc, l| {
        *acc += l;
        (*acc <= max_s).then_some(l)
    }).sum();
    (p, s)
}

fn word_left(t: &str, h: usize) -> usize {
    let mut best = 0;
    for (s, w) in t.split_word_bound_indices() {
        if s >= h {
            break;
        }
        if is_word(w) {
            best = s;
        }
    }
    best
}

fn word_right(t: &str, h: usize) -> usize {
    for (s, w) in t.split_word_bound_indices() {
        let e = s + w.len();
        if e > h && is_word(w) {
            return e;
        }
    }
    t.len()
}

/// Host column model for Up/Down (graphemes); the UI overrides with x.
fn vertical(t: &str, h: usize, down: bool) -> usize {
    let line = TextEdit::line_range_at(t, h);
    let col = t[line.start..h].graphemes(true).count();
    let target = if down {
        if line.end >= t.len() {
            return t.len();
        }
        TextEdit::line_range_at(t, line.end + 1)
    } else {
        if line.start == 0 {
            return 0;
        }
        TextEdit::line_range_at(t, line.start - 1)
    };
    let seg = &t[target.clone()];
    match seg.grapheme_indices(true).nth(col) {
        Some((i, _)) => target.start + i,
        None => target.end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn te(s: &str) -> TextEdit {
        TextEdit::new(s, Mode::SingleLine, usize::MAX)
    }
    fn ml(s: &str) -> TextEdit {
        TextEdit::new(s, Mode::MultiLine, usize::MAX)
    }

    #[test]
    fn new_caret_at_end() {
        let t = te("hello");
        assert_eq!(t.selection(), Selection::caret(5));
    }

    #[test]
    fn insert_at_caret_middle() {
        let mut t = te("helo");
        t.set_caret(3);
        assert_eq!(t.insert("l"), Outcome::Changed);
        assert_eq!(t.text(), "hello");
        assert_eq!(t.selection(), Selection::caret(4));
    }

    #[test]
    fn insert_replaces_selection() {
        let mut t = te("hello world");
        t.set_selection(0, 5);
        t.insert("bye");
        assert_eq!(t.text(), "bye world");
        assert_eq!(t.selection(), Selection::caret(3));
    }

    #[test]
    fn backspace_at_caret_not_end() {
        let mut t = te("abc");
        t.set_caret(1);
        t.backspace();
        assert_eq!(t.text(), "bc");
        assert_eq!(t.selection(), Selection::caret(0));
    }

    #[test]
    fn backspace_deletes_selection() {
        let mut t = te("abcdef");
        t.set_selection(4, 1);
        assert_eq!(t.backspace(), Outcome::Changed);
        assert_eq!(t.text(), "aef");
        assert_eq!(t.selection(), Selection::caret(1));
    }

    #[test]
    fn backspace_at_zero_noop() {
        let mut t = te("abc");
        t.set_caret(0);
        let rev = t.rev();
        assert_eq!(t.backspace(), Outcome::None);
        assert_eq!(t.rev(), rev);
        assert_eq!(t.text(), "abc");
    }

    #[test]
    fn delete_forward_middle_and_end() {
        let mut t = te("abc");
        t.set_caret(1);
        t.delete_forward();
        assert_eq!(t.text(), "ac");
        assert_eq!(t.selection(), Selection::caret(1));
        t.set_caret(2);
        assert_eq!(t.delete_forward(), Outcome::None);
        assert_eq!(t.text(), "ac");
    }

    #[test]
    fn grapheme_emoji_zwj() {
        let fam = "👨\u{200d}👩\u{200d}👧";
        let s = format!("a{fam}b");
        let mut t = te(&s);
        t.set_caret(1 + fam.len());
        t.backspace();
        assert_eq!(t.text(), "ab");
        assert_eq!(t.selection(), Selection::caret(1));
    }

    #[test]
    fn grapheme_combining() {
        let mut t = te("xe\u{301}y");
        t.set_caret(1);
        t.move_caret(Move::Right, false);
        assert_eq!(t.selection().head, 4);
        t.backspace();
        assert_eq!(t.text(), "xy");
    }

    #[test]
    fn flag_regional_indicators() {
        let s = "🇺🇸🇬🇧";
        let mut t = te(s);
        t.move_caret(Move::Left, false);
        assert_eq!(t.selection().head, 8);
        t.move_caret(Move::Left, false);
        assert_eq!(t.selection().head, 0);
        t.move_caret(Move::Right, false);
        assert_eq!(t.selection().head, 8);
    }

    #[test]
    fn set_selection_snaps_to_boundary() {
        let mut t = te("aé€b");
        t.set_caret(2); // inside 'é' (1..3)
        assert_eq!(t.selection().head, 1);
        t.set_caret(5); // inside '€' (3..6)
        assert_eq!(t.selection().head, 3);
    }

    #[test]
    fn set_selection_clamps() {
        let mut t = te("abc");
        t.set_selection(999, 999);
        assert_eq!(t.selection(), Selection::caret(3));
    }

    #[test]
    fn select_word_at_middle_edge_space_punct() {
        let mut t = te("hello big world");
        t.select_word_at(2);
        assert_eq!(t.selected_text(), "hello");
        t.select_word_at(5); // right after "hello"
        assert_eq!(t.selected_text(), "hello");
        t.select_word_at(6); // start of "big"
        assert_eq!(t.selected_text(), "big");
        let mut t = te("a  b");
        t.select_word_at(2); // inside the space run
        assert_eq!(t.selection().range(), 1..3);
        let mut t = te("foo.bar baz");
        t.select_word_at(1);
        assert_eq!(t.selected_text(), "foo.bar");
        let mut t = te("hi, there");
        t.select_word_at(2); // right after "hi"
        assert_eq!(t.selected_text(), "hi");
    }

    #[test]
    fn word_left_right_skip_spaces() {
        let mut t = te("one  two three");
        t.set_caret(0);
        t.move_caret(Move::WordRight, false);
        assert_eq!(t.selection().head, 3);
        t.move_caret(Move::WordRight, false);
        assert_eq!(t.selection().head, 8);
        t.move_caret(Move::WordLeft, false);
        assert_eq!(t.selection().head, 5);
        t.move_caret(Move::WordLeft, false);
        assert_eq!(t.selection().head, 0);
        t.move_caret(Move::WordRight, true);
        assert_eq!(t.selection(), Selection { anchor: 0, head: 3 });
    }

    #[test]
    fn home_end_single_line() {
        let mut t = te("abc");
        t.move_caret(Move::Home, false);
        assert_eq!(t.selection().head, 0);
        t.move_caret(Move::End, true);
        assert_eq!(t.selection(), Selection { anchor: 0, head: 3 });
        t.move_caret(Move::Left, false);
        assert_eq!(t.selection(), Selection::caret(0));
    }

    #[test]
    fn line_start_end_multiline() {
        let mut t = ml("ab\ncde\nf");
        t.set_caret(4);
        t.move_caret(Move::LineStart, false);
        assert_eq!(t.selection().head, 3);
        t.move_caret(Move::LineEnd, false);
        assert_eq!(t.selection().head, 6);
    }

    #[test]
    fn up_down_preserve_column_by_graphemes() {
        let mut t = ml("abcd\nx\nwxyz");
        t.set_caret(3);
        t.move_caret(Move::Down, false);
        assert_eq!(t.selection().head, 6); // end of "x"
        t.move_caret(Move::Down, false);
        assert_eq!(t.selection().head, 8); // col 1 of "wxyz"
        t.move_caret(Move::Up, false);
        assert_eq!(t.selection().head, 6);
        t.set_caret(1);
        t.move_caret(Move::Up, false);
        assert_eq!(t.selection().head, 0);
    }

    #[test]
    fn single_line_newline_submits() {
        let mut t = te("abc");
        let rev = t.rev();
        assert_eq!(t.insert("\n"), Outcome::Submit);
        assert_eq!(t.text(), "abc");
        assert_eq!(t.rev(), rev);
    }

    #[test]
    fn multiline_newline_inserts() {
        let mut t = ml("ab");
        t.set_caret(1);
        assert_eq!(t.insert("\n"), Outcome::Changed);
        assert_eq!(t.text(), "a\nb");
        assert_eq!(t.selection(), Selection::caret(2));
    }

    #[test]
    fn paste_single_line_flattens_newlines() {
        let mut t = te("");
        t.paste("a\nb\r\nc");
        assert_eq!(t.text(), "a b c");
    }

    #[test]
    fn cap_trims_insert_and_paste() {
        let mut t = TextEdit::new("abc", Mode::SingleLine, 5);
        assert_eq!(t.paste("defgh"), Outcome::Changed);
        assert_eq!(t.text(), "abcde");
        assert!(t.take_trimmed());
        assert_eq!(t.insert("x"), Outcome::Rejected);
        assert_eq!(t.text(), "abcde");
        t.set_selection(0, 2);
        t.insert("xyz");
        assert_eq!(t.text(), "xycde");
    }

    #[test]
    fn cut_returns_and_removes() {
        let mut t = te("hello world");
        t.set_selection(6, 11);
        assert_eq!(t.cut().as_deref(), Some("world"));
        assert_eq!(t.text(), "hello ");
        assert_eq!(t.selection(), Selection::caret(6));
    }

    #[test]
    fn copy_none_when_empty() {
        let t = te("abc");
        assert_eq!(t.copy(), None);
    }

    #[test]
    fn select_all() {
        let mut t = te("abc");
        t.select_all();
        assert_eq!(t.selection().range(), 0..3);
        assert_eq!(t.copy().as_deref(), Some("abc"));
    }

    #[test]
    fn marked_set_replace_commit() {
        let mut t = te("");
        t.set_marked(None, "hel", None);
        assert_eq!(t.marked(), Some(0..3));
        t.set_marked(None, "hello", None);
        assert_eq!(t.text(), "hello");
        assert_eq!(t.marked(), Some(0..5));
        t.insert("hello");
        assert_eq!(t.text(), "hello");
        assert_eq!(t.marked(), None);
        assert_eq!(t.selection(), Selection::caret(5));
    }

    #[test]
    fn marked_in_middle() {
        let mut t = te("abcd");
        t.set_caret(2);
        t.set_marked(None, "xy", Some(1..1));
        assert_eq!(t.text(), "abxycd");
        assert_eq!(t.marked(), Some(2..4));
        assert_eq!(t.selection(), Selection::caret(3));
        t.unmark();
        assert_eq!(t.marked(), None);
    }

    #[test]
    fn delete_surrounding_graphemes() {
        let mut t = te("abcdef");
        t.set_caret(3);
        t.delete_surrounding(2, 1);
        assert_eq!(t.text(), "aef");
        assert_eq!(t.selection(), Selection::caret(1));
    }

    #[test]
    fn utf16_roundtrip() {
        let t = te("a中😀b");
        for b in [0, 1, 4, 8, 9] {
            assert_eq!(t.utf16_to_byte(t.byte_to_utf16(b)), b);
        }
        assert_eq!(t.utf16_len(), 5);
        assert_eq!(t.byte_to_utf16(8), 4);
    }

    #[test]
    fn utf16_inside_surrogate_snaps() {
        let t = te("a😀b");
        assert_eq!(t.utf16_to_byte(2), 1); // between the surrogates
        assert_eq!(t.utf16_to_byte(3), 5);
    }

    #[test]
    fn rev_and_sel_rev_bump_correctly() {
        let mut t = te("abc");
        let (r, s) = (t.rev(), t.sel_rev());
        t.set_caret(1);
        assert_eq!(t.rev(), r);
        assert!(t.sel_rev() > s);
        let s = t.sel_rev();
        t.set_caret(1);
        assert_eq!(t.sel_rev(), s);
        t.insert("x");
        assert!(t.rev() > r);
        let r = t.rev();
        t.backspace();
        t.insert("x");
        assert_eq!(t.rev(), r + 2);
        let r = t.rev();
        t.move_caret(Move::Home, false);
        assert_eq!(t.rev(), r);
    }

    /// Seeded random op sequences on random Unicode (a dependency-free
    /// stand-in for proptest): `check()` must never trip.
    #[test]
    fn proptest_random_ops_keep_invariants() {
        let alphabet = ["a", "b", " ", "é", "e\u{301}", "中", "😀", "👨\u{200d}👩\u{200d}👧", "🇺🇸", ".", "\n", "\r\n", "x y"];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for case in 0..300 {
            let mode = if case % 2 == 0 { Mode::SingleLine } else { Mode::MultiLine };
            let cap = [5, 16, usize::MAX][case % 3];
            let mut t = TextEdit::new("", mode, cap);
            for _ in 0..60 {
                let s = alphabet[rnd(alphabet.len())];
                let len = t.text().len() + 3;
                match rnd(16) {
                    0 => {
                        let _ = t.insert(s);
                    }
                    1 => {
                        let _ = t.backspace();
                    }
                    2 => {
                        let _ = t.delete_forward();
                    }
                    3 => t.set_selection(rnd(len), rnd(len)),
                    4 => t.select_word_at(rnd(len)),
                    5 => t.move_caret([Move::Left, Move::Right, Move::WordLeft, Move::WordRight, Move::Up, Move::Down, Move::LineStart, Move::LineEnd][rnd(8)], rnd(2) == 0),
                    6 => {
                        let _ = t.paste(s);
                    }
                    7 => {
                        let _ = t.cut();
                    }
                    8 => {
                        let _ = t.set_marked(None, s, Some(0..rnd(4)));
                    }
                    9 => t.unmark(),
                    10 => {
                        let _ = t.delete_surrounding(rnd(3), rnd(3));
                    }
                    11 => {
                        let _ = t.delete_word_back();
                    }
                    12 => {
                        let a = rnd(len);
                        let _ = t.replace(a..a + rnd(4), s);
                    }
                    13 => {
                        // A mirror that typed `s` at a random UTF-16 spot.
                        let mut m = t.text().to_string();
                        let at = snap(&m, rnd(len));
                        m.insert_str(at, s);
                        let u = m[..at + s.len()].encode_utf16().count();
                        let _ = t.apply_mirror(&m, (u, u), None);
                    }
                    14 => t.select_all(),
                    _ => {
                        let _ = t.set_text(s);
                    }
                }
                t.check();
            }
        }
    }

    // ── toolbar (§6.8) ──

    #[test]
    fn toolbar_empty_sel_no_clip() {
        assert_eq!(toolbar_items(Selection::caret(2), 4, false), vec![ToolbarItem::SelectAll]);
    }

    #[test]
    fn toolbar_sel_with_clip() {
        let s = Selection { anchor: 1, head: 3 };
        assert_eq!(toolbar_items(s, 4, true), vec![ToolbarItem::Cut, ToolbarItem::Copy, ToolbarItem::Paste, ToolbarItem::SelectAll]);
    }

    #[test]
    fn toolbar_all_selected_hides_select_all() {
        let s = Selection { anchor: 4, head: 0 };
        assert_eq!(toolbar_items(s, 4, false), vec![ToolbarItem::Cut, ToolbarItem::Copy]);
    }

    #[test]
    fn toolbar_empty_text() {
        assert!(toolbar_items(Selection::caret(0), 0, false).is_empty());
        assert_eq!(toolbar_items(Selection::caret(0), 0, true), vec![ToolbarItem::Paste]);
    }

    // ── IME sequences through the UTF-16 mirror (§5.4, §9.1) ──

    fn u16_of(s: &str, b: usize) -> usize {
        s[..b].encode_utf16().count()
    }

    #[test]
    fn ime_gboard_swipe_moves_caret_without_echo() {
        let mut t = te("hello world");
        let r = t.apply_mirror("hello world", (5, 5), None);
        assert_eq!(r, MirrorSync { outcome: Outcome::None, diverged: false });
        assert_eq!(t.selection(), Selection::caret(5));
        // Backspace then acts at the caret.
        let r = t.apply_mirror("hell world", (4, 4), None);
        assert_eq!(r.outcome, Outcome::Changed);
        assert_eq!(t.text(), "hell world");
        assert_eq!(t.selection(), Selection::caret(4));
    }

    #[test]
    fn ime_autocorrect_mid_string() {
        let mut t = te("I saw teh cat");
        t.set_caret(9);
        // setComposingRegion(6,9) then commitText("the").
        t.apply_mirror("I saw teh cat", (9, 9), Some((6, 9)));
        assert_eq!(t.marked(), Some(6..9));
        let r = t.apply_mirror("I saw the cat", (9, 9), None);
        assert_eq!(r.outcome, Outcome::Changed);
        assert_eq!(t.text(), "I saw the cat");
        assert_eq!(t.marked(), None);
        assert_eq!(t.selection(), Selection::caret(9));
    }

    #[test]
    fn ime_tap_during_composition() {
        let mut t = te("hello wor");
        t.apply_mirror("hello wor", (9, 9), Some((6, 9)));
        assert_eq!(t.marked(), Some(6..9));
        // Rust-side tap: unmark + caret, then ime_sync (no composing).
        t.unmark();
        t.set_caret(2);
        assert_eq!(t.marked(), None);
        let (a, b) = (t.byte_to_utf16(t.selection().anchor), t.byte_to_utf16(t.selection().head));
        assert_eq!((a, b), (2, 2));
        // The mirror catches up; nothing diverges.
        let r = t.apply_mirror("hello wor", (2, 2), None);
        assert!(!r.diverged);
    }

    #[test]
    fn ime_paste_over_cap_diverges() {
        let mut t = TextEdit::new("ab", Mode::SingleLine, 4);
        let r = t.apply_mirror("abcdef", (6, 6), None);
        assert_eq!(t.text(), "abcd");
        assert!(r.diverged);
        assert!(t.take_trimmed());
    }

    #[test]
    fn ime_emoji_backspace() {
        let fam = "👨\u{200d}👩\u{200d}👧";
        let s = format!("a{fam}");
        let mut t = te(&s);
        // The IME deletes only the last code point; Rust removes the cluster.
        let mut m = s.clone();
        m.pop();
        let u = u16_of(&m, m.len());
        let r = t.apply_mirror(&m, (u, u), None);
        assert_eq!(t.text(), "a");
        assert!(r.diverged);
    }

    #[test]
    fn ime_newline_in_single_line_submits() {
        let mut t = te("go");
        let r = t.apply_mirror("go\n", (3, 3), None);
        assert_eq!(r.outcome, Outcome::Submit);
        assert_eq!(t.text(), "go");
        assert!(r.diverged);
    }

    #[test]
    fn ime_composing_in_middle_of_cjk_emoji() {
        let mut t = te("中😀");
        let m = "中x😀";
        let r = t.apply_mirror(m, (2, 2), Some((1, 2)));
        assert!(!r.diverged);
        assert_eq!(t.marked(), Some(3..4));
        assert_eq!(t.selection(), Selection::caret(4));
    }
}
