//! Text selection in the article reader: long-press selects a word (drag on to extend),
//! two teardrop handles adjust it across paragraphs, and a floating bar offers Copy,
//! Select all and Share. Selectable texts register their laid-out text each frame
//! under a key (0 = the title, block index + 1 for the body); a selection is a pair of
//! (key, byte) ends, so it can run from one paragraph into the next.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{point, px, Bounds, Corners, HighlightStyle, Hsla, Pixels, Point, TextLayout};

/// One end of a selection: (text key, byte offset).
pub(super) type End = (usize, usize);

#[derive(Clone, Debug)]
pub(super) struct ReadSel {
    pub a: End,
    pub b: End,
    /// When it appeared (fades in) and, once cleared, when it started fading out.
    pub at: Instant,
    pub gone: Option<Instant>,
    /// The end being dragged: false = `a` (start handle), true = `b` (long-press drag / end handle).
    pub drag: Option<bool>,
    /// The long-pressed word: dragging on grows the selection from it, never shrinks it inside it.
    pub word: (End, End),
}

impl ReadSel {
    /// Long-press drag reached `h`: the word stays selected, the far end follows the finger.
    pub fn extend_word(&mut self, h: End) {
        let (w0, w1) = self.word;
        if h < w0 { self.a = w1; self.b = h } else { self.a = w0; self.b = h.max(w1) }
    }
    pub fn ordered(&self) -> (End, End) {
        if self.a <= self.b { (self.a, self.b) } else { (self.b, self.a) }
    }
    /// This text's selected bytes, if any.
    pub fn range_in(&self, key: usize, len: usize) -> Option<Range<usize>> {
        let ((k0, i0), (k1, i1)) = self.ordered();
        if key < k0 || key > k1 { return None }
        let s = if key == k0 { i0.min(len) } else { 0 };
        let e = if key == k1 { i1.min(len) } else { len };
        (s < e).then_some(s..e)
    }
    /// 0..1: fades in over 120 ms, out over 150 ms once cleared.
    pub fn alpha(&self, now: Instant) -> f32 {
        let t_in = (now.saturating_duration_since(self.at).as_secs_f32() / 0.12).min(1.0);
        match self.gone {
            Some(g) => t_in * (1.0 - now.saturating_duration_since(g).as_secs_f32() / 0.15).max(0.0),
            None => t_in,
        }
    }
    pub fn faded(&self, now: Instant) -> bool {
        self.gone.is_some_and(|g| now.saturating_duration_since(g) > Duration::from_millis(150))
    }
}

/// Laid-out selectable texts of the current frame (key, layout, text).
#[derive(Clone, Default)]
pub(super) struct Texts(pub Rc<RefCell<Vec<(usize, TextLayout, String)>>>);

impl Texts {
    pub fn clear(&self) { self.0.borrow_mut().clear() }
    pub fn push(&self, key: usize, layout: TextLayout, text: String) { self.0.borrow_mut().push((key, layout, text)) }
    fn bounds(l: &TextLayout) -> Option<Bounds<Pixels>> {
        // A text not painted yet has no bounds (and would panic when asked).
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| l.bounds())).ok()
    }
    /// The text nearest `p` (inside one, else the closest by vertical distance) and the byte there.
    pub fn hit(&self, p: Point<Pixels>) -> Option<End> {
        let v = self.0.borrow();
        let mut best: Option<(f32, usize)> = None;
        for (i, (_, l, _)) in v.iter().enumerate() {
            let Some(b) = Self::bounds(l) else { continue };
            let d = if p.y < b.top() { f32::from(b.top() - p.y) } else if p.y > b.bottom() { f32::from(p.y - b.bottom()) } else { 0.0 };
            if best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i)) }
        }
        let (_, i) = best?;
        let (key, l, text) = &v[i];
        let b = Self::bounds(l)?;
        let q = point(p.x.clamp(b.left(), b.right()), p.y.clamp(b.top(), b.bottom() - px(1.0)));
        let ix = match l.index_for_position(q) { Ok(i) | Err(i) => i.min(text.len()) };
        Some((*key, floor_char(text, ix)))
    }
    /// `p` is over one of the texts (not just nearest to one).
    pub fn inside(&self, p: Point<Pixels>) -> bool {
        self.0.borrow().iter().any(|(_, l, _)| Self::bounds(l).is_some_and(|b| b.contains(&p)))
    }
    /// Top-left of byte `ix` in text `key` (window coords) and its line height.
    pub fn pos(&self, (key, ix): End) -> Option<(Point<Pixels>, Pixels)> {
        let v = self.0.borrow();
        let (_, l, text) = v.iter().find(|(k, _, _)| *k == key)?;
        Self::bounds(l)?;
        let ix = ix.min(text.len());
        let p = l.position_for_index(ix).or_else(|| l.position_for_index(ix.saturating_sub(1)))?;
        Some((p, l.line_height()))
    }
    /// Like `pos`, but a start that falls on a wrap sits at the head of the next line, not
    /// the tail of the one before it.
    pub fn pos_start(&self, (key, ix): End) -> Option<(Point<Pixels>, Pixels)> {
        let (p, lh) = self.pos((key, ix))?;
        let v = self.0.borrow();
        let (_, l, text) = v.iter().find(|(k, _, _)| *k == key)?;
        let next = text[ix.min(text.len())..].chars().next().map(|c| ix + c.len_utf8())?;
        let q = l.position_for_index(next)?;
        Some(if q.y > p.y { (point(Self::bounds(l)?.left(), q.y), lh) } else { (p, lh) })
    }
    pub fn text(&self, key: usize) -> Option<String> {
        self.0.borrow().iter().find(|(k, _, _)| *k == key).map(|(_, _, t)| t.clone())
    }
    pub fn last(&self) -> Option<End> {
        self.0.borrow().iter().max_by_key(|(k, _, _)| *k).map(|(k, _, t)| (*k, t.len()))
    }
    /// The selected text: paragraphs joined by a blank line.
    pub fn selected(&self, s: &ReadSel) -> String {
        let mut v: Vec<(usize, String)> = self.0.borrow().iter().map(|(k, _, t)| (*k, t.clone())).collect();
        v.sort_by_key(|(k, _)| *k);
        v.iter().filter_map(|(k, t)| s.range_in(*k, t.len()).map(|r| t[r].trim().to_string())).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
    }
}

fn floor_char(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) { i -= 1 }
    i
}

/// The word around byte `i` (letters, digits, apostrophes, hyphens); a lone symbol if none.
pub(super) fn word_at(s: &str, i: usize) -> Range<usize> {
    let wordy = |c: char| c.is_alphanumeric() || c == '\'' || c == '’' || c == '-' || c == '_';
    let i = floor_char(s, i.min(s.len()));
    // Pressing a punctuation mark selects just that mark; whitespace still falls back to the word before it.
    if let Some(c) = s[i..].chars().next().filter(|&c| !wordy(c) && !c.is_whitespace()) { return i..i + c.len_utf8() }
    let mut a = i;
    while let Some(c) = s[..a].chars().next_back() { if wordy(c) { a -= c.len_utf8() } else { break } }
    let mut b = i;
    while let Some(c) = s[b..].chars().next() { if wordy(c) { b += c.len_utf8() } else { break } }
    if a == b { if let Some(c) = s[i..].chars().next() { b = i + c.len_utf8() } }
    a..b
}

/// Lays the selection fill over existing highlights (links, read-aloud), splitting them
/// where they cross the selection. Ranges in and out are sorted and don't overlap.
pub(super) fn overlay(hl: Vec<(Range<usize>, HighlightStyle)>, sel: Option<Range<usize>>, fill: Hsla) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(sel) = sel.filter(|r| !r.is_empty()) else { return hl };
    let with = |st: HighlightStyle| HighlightStyle { background_color: Some(fill), ..st };
    let mut out = vec![];
    let mut cur = sel.start;
    for (r, st) in hl {
        if r.end <= sel.start || r.start >= sel.end { out.push((r, st)); continue }
        if r.start < sel.start { out.push((r.start..sel.start, st)) }
        let (a, b) = (r.start.max(sel.start), r.end.min(sel.end));
        if cur < a { out.push((cur..a, with(HighlightStyle::default()))) }
        out.push((a..b, with(st)));
        cur = b;
        if r.end > sel.end { out.push((sel.end..r.end, st)) }
    }
    if cur < sel.end { out.push((cur..sel.end, with(HighlightStyle::default()))) }
    out.sort_by_key(|(r, _)| r.start);
    out
}

/// Teardrop handle under a selection end: the tip at `tip`, pointing up into the text.
pub(super) fn paint_handle(window: &mut gpui::Window, tip: Point<Pixels>, start: bool, color: Hsla, alpha: f32) {
    let s = HANDLE;
    let (x, corners) = if start {
        (tip.x - px(s), Corners { top_left: px(s / 2.), top_right: px(0.), bottom_right: px(s / 2.), bottom_left: px(s / 2.) })
    } else {
        (tip.x, Corners { top_left: px(0.), top_right: px(s / 2.), bottom_right: px(s / 2.), bottom_left: px(s / 2.) })
    };
    let b = Bounds { origin: point(x, tip.y), size: gpui::size(px(s), px(s)) };
    window.paint_quad(gpui::quad(b, corners, color.opacity(alpha), px(0.), gpui::transparent_black(), gpui::BorderStyle::default()));
}

/// Handle size (dp) and its touch radius.
pub(super) const HANDLE: f32 = 22.0;
pub(super) const HANDLE_HIT: f32 = 32.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let s = "The late '70s were weird, right?";
        assert_eq!(&s[word_at(s, 1)], "The");
        assert_eq!(&s[word_at(s, 10)], "'70s");
        assert_eq!(&s[word_at(s, 3)], "The");
        assert_eq!(&s[word_at(s, 24)], ",");
    }

    #[test]
    fn ranges_across_texts() {
        let s = ReadSel { a: (3, 5), b: (1, 2), at: Instant::now(), gone: None, drag: None, word: ((0, 0), (0, 0)) };
        assert_eq!(s.range_in(1, 10), Some(2..10));
        assert_eq!(s.range_in(2, 7), Some(0..7));
        assert_eq!(s.range_in(3, 10), Some(0..5));
        assert_eq!(s.range_in(4, 10), None);
    }

    #[test]
    fn overlay_splits_links() {
        let link = HighlightStyle { underline: Some(Default::default()), ..Default::default() };
        let fill: Hsla = gpui::red();
        let out = overlay(vec![(4..10, link)], Some(0..6), fill);
        let rs: Vec<_> = out.iter().map(|(r, s)| (r.clone(), s.background_color.is_some(), s.underline.is_some())).collect();
        assert_eq!(rs, vec![(0..4, true, false), (4..6, true, true), (6..10, false, true)]);
    }
}
