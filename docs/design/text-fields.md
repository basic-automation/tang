# Text fields: one shared editor

Status: design, not built yet. Branch: `text-fields`.

The user's report was: "You can't move the cursor, or highlight text or long press to copy and paste."

The cause is that Tang has no text editing state. Every field is a plain `String` that only accepts appends. The caret is a `▏` glyph glued to the end of the string. No view implements GPUI's `EntityInputHandler`, so gpui-mobile drops composing text and selection on its legacy path. The clipboard is an in-memory stub. The Java `InputProxy` clears its `EditText` after every commit, so the IME never sees the surrounding text.

This doc replaces all eleven ad-hoc fields with **one** component, built in three layers:

1. **`launcher_core::text_edit`**: a pure editing model (text, selection, marked range) that tests on the host.
2. **`launcher_ui::TextField`**: a GPUI element. It handles layout, the caret, the selection highlight, handles, gestures and the toolbar.
3. **IME and clipboard plumbing**: an `EntityInputHandler` on the root view, a Java `InputProxy` that mirrors the real text and selection, and a `ClipboardManager` reached through JNI.

---

## 1. Goals and non-goals

Goals (they should feel native to Android):
- Tap places the caret at the tapped glyph boundary.
- Dragging the caret (or its teardrop handle) moves it.
- Long-press selects a word and shows the floating toolbar.
- Double-tap selects a word.
- Two draggable selection handles. The ends swap when they cross.
- Floating toolbar with Cut / Copy / Paste / Select all:
  - Cut and Copy show only when the selection is non-empty.
  - Paste shows only when the clipboard has text.
  - Select all shows only when the selection is not already everything.
- The caret blinks. It stays solid for 500 ms after any edit or move.
- Multi-line mode for the feed rules and script editors: wrap, vertical caret moves, line numbers kept.
- IME stays in sync both ways. Suggestions, autocorrect, Gboard's spacebar cursor swipe, and backspace all act at the caret.
- The system clipboard is reached through `android.content.ClipboardManager`.
- House rules hold:
  - Everything animates in and out (caret, handles, toolbar, highlight).
  - Copy uses the -ang voice.
  - Colours come from wallpaper theme tokens.
  - 120 Hz with no drops: no per-frame allocation or reshaping when the text has not changed.

Non-goals (v1):
- Rich text.
- Bidi caret affinity beyond what GPUI's `LineLayout` gives.
- Undo/redo. The model is designed so an undo stack can be added later (§3.5).
- Drag-and-drop of text.
- Magnifier loupe. Deferred; noted in §6.6.

---

## 2. Architecture

```
                 Java InputProxy (EditText mirror)
                   │  nativeIme(kind, text, a, b)   ▲ setText/setSelection (sync)
                   ▼                                │
 gpui-mobile text_input::drain ──► PlatformInputHandler (registered via window.handle_input)
                   │                                │
                   ▼                                │
        RootView: EntityInputHandler  ──►  focused TextFieldId ──► TextEdit (core)
                   │                                                     │
                   ▼                                                     ▼
        TextField element (ui): layout, hit-test, caret, handles, toolbar, gestures
                   │
                   ▼
        clipboard (android-bridge ClipboardManager JNI)
```

- [Certain] Registering an `ElementInputHandler` through `window.handle_input` while a field is focused moves gpui-mobile onto its range-based path. That path is `text_input.rs:68-100` (`replace_and_mark_text_in_range`, `replace_text_in_range`, range deletion). The legacy `forward_legacy_text` and the app's `PENDING` vector are then dead, and both get deleted.
- Only **one** field can be focused at a time. The app owns a `FocusedField` enum (§7) that says which model `TextEdit` the input handler routes to. This replaces the 9-way priority chain in `drain_input()` (ui.rs:8079).

---

## 3. Core model: `crates/core/src/text_edit.rs`

The model is pure Rust: no GPUI, no JNI. It depends on `unicode-segmentation`, which is already in `Cargo.lock`; add it to `crates/core/Cargo.toml`.

### 3.1 Types

```rust
/// Byte offsets into `text`, always on grapheme-cluster boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize, // fixed end
    pub head: usize,   // moving end (the caret)
}
impl Selection {
    pub fn caret(i: usize) -> Self;
    pub fn range(&self) -> std::ops::Range<usize>; // min..max
    pub fn is_empty(&self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { SingleLine, MultiLine }

#[derive(Clone, Debug)]
pub struct TextEdit {
    text: String,
    sel: Selection,
    marked: Option<std::ops::Range<usize>>, // IME composing region
    max_chars: usize,                         // grapheme cap (16, 20, 24, 48, 300, 2048, 8000)
    mode: Mode,
    rev: u64,                                 // bumps on every text change (cache key)
    sel_rev: u64,                             // bumps on every selection change
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move { Left, Right, WordLeft, WordRight, Home, End, LineStart, LineEnd, Up, Down }

/// What the caller should do after an edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome { None, Changed, Submit, Rejected /* over cap / newline in SingleLine */ }
```

### 3.2 API

```rust
impl TextEdit {
    pub fn new(text: &str, mode: Mode, max_chars: usize) -> Self; // caret at end
    pub fn text(&self) -> &str;
    pub fn selection(&self) -> Selection;
    pub fn marked(&self) -> Option<Range<usize>>;
    pub fn rev(&self) -> u64;
    pub fn sel_rev(&self) -> u64;
    pub fn selected_text(&self) -> &str;

    // ── selection ──
    pub fn set_selection(&mut self, anchor: usize, head: usize); // snaps to grapheme boundaries, clamps
    pub fn set_caret(&mut self, i: usize);
    pub fn select_all(&mut self);
    pub fn select_word_at(&mut self, i: usize);   // word under/next-to i; whitespace run if between words
    pub fn move_caret(&mut self, m: Move, extend: bool);

    // ── edits (all grapheme-safe, all clear `marked` unless stated) ──
    pub fn insert(&mut self, s: &str) -> Outcome;            // replaces selection; "\n" → Submit in SingleLine
    pub fn replace(&mut self, r: Range<usize>, s: &str) -> Outcome;
    pub fn backspace(&mut self) -> Outcome;                  // deletes selection, else previous grapheme
    pub fn delete_forward(&mut self) -> Outcome;             // deletes selection, else next grapheme
    pub fn delete_word_back(&mut self) -> Outcome;
    pub fn delete_surrounding(&mut self, before: usize, after: usize) -> Outcome; // in graphemes
    pub fn cut(&mut self) -> Option<String>;
    pub fn copy(&self) -> Option<String>;
    pub fn paste(&mut self, s: &str) -> Outcome;              // SingleLine: newlines → spaces, then cap-trim

    // ── IME composition ──
    pub fn set_marked(&mut self, replace: Option<Range<usize>>, s: &str, sel_in_new: Option<Range<usize>>) -> Outcome;
    pub fn unmark(&mut self);

    // ── UTF-16 bridge (Android & GPUI InputHandler speak UTF-16) ──
    pub fn utf16_len(&self) -> usize;
    pub fn byte_to_utf16(&self, b: usize) -> usize;
    pub fn utf16_to_byte(&self, u: usize) -> usize; // snaps inside surrogate pairs / clusters

    // ── word / line helpers (pure fns, also pub for the UI) ──
    pub fn word_range_at(text: &str, i: usize) -> Range<usize>;
    pub fn prev_grapheme(text: &str, i: usize) -> usize;
    pub fn next_grapheme(text: &str, i: usize) -> usize;
    pub fn line_range_at(text: &str, i: usize) -> Range<usize>;
}
```

### 3.3 Invariants (checked by `debug_assert!` in `fn check()` after every mutation)
- `sel.anchor`, `sel.head` and the ends of `marked` are `<= text.len()`. They are also `is_char_boundary` and on grapheme boundaries.
- `grapheme_count(text) <= max_chars`. An insert that would exceed the cap is trimmed at a grapheme boundary. It returns `Rejected` only if nothing fits.
- `Mode::SingleLine` text never contains `'\n'` or `'\r'`.
- `rev` changes if and only if `text` changes. `sel_rev` changes if and only if `sel` or `marked` changes.

### 3.4 Word boundaries
Use `UnicodeSegmentation::split_word_bound_indices`. A "word" is a segment where some char is alphanumeric. Ranges like `foo.bar`, URLs, and emoji+ZWJ sequences follow UAX #29, the same as Android's `BreakIterator`. `WordLeft`/`WordRight` skip whitespace, then one word.

### 3.5 Undo hook (future)
Every mutating method goes through one private `fn splice(&mut self, r, s)`. An undo stack can wrap that function later without changing the API.

### 3.6 Unit tests (`crates/core/src/text_edit.rs #[cfg(test)]`)
| # | Test | Asserts |
|---|---|---|
| 1 | `new_caret_at_end` | `sel == caret(len)` |
| 2 | `insert_at_caret_middle` | "helo" caret 3, insert "l" → "hello", caret 4 |
| 3 | `insert_replaces_selection` | sel 0..5 of "hello world", insert "bye" → "bye world" |
| 4 | `backspace_at_caret_not_end` | "abc" caret 1 → "bc", caret 0 |
| 5 | `backspace_deletes_selection` | |
| 6 | `backspace_at_zero_noop` | `Outcome::None`, rev unchanged |
| 7 | `delete_forward_middle_and_end` | |
| 8 | `grapheme_emoji_zwj` | "a👨‍👩‍👧b": one backspace from before b removes whole family |
| 9 | `grapheme_combining` | "e\u{301}" moves/deletes as one |
| 10 | `flag_regional_indicators` | "🇺🇸🇬🇧" left/right step per flag |
| 11 | `set_selection_snaps_to_boundary` | byte inside a multibyte char snaps to the previous boundary |
| 12 | `set_selection_clamps` | 999 → len |
| 13 | `select_word_at_middle/edge/space/punct` | |
| 14 | `word_left_right_skip_spaces` | |
| 15 | `home_end_single_line` | |
| 16 | `line_start_end_multiline` | |
| 17 | `up_down_preserve_column_by_graphemes` | host-only column model; UI overrides with x-position (§6.4) |
| 18 | `single_line_newline_submits` | `insert("\n") == Submit`, text unchanged |
| 19 | `multiline_newline_inserts` | |
| 20 | `paste_single_line_flattens_newlines` | |
| 21 | `cap_trims_insert_and_paste` | max 5, "abc" + paste "defgh" → "abcde" |
| 22 | `cut_returns_and_removes` / `copy_none_when_empty` | |
| 23 | `select_all` | |
| 24 | `marked_set_replace_commit` | compose "hel" → "hello" → commit; text and caret right, `marked` None |
| 25 | `marked_in_middle` | compose at caret 2 of "abcd" |
| 26 | `delete_surrounding_graphemes` | before=2 after=1 around caret |
| 27 | `utf16_roundtrip` | ASCII, BMP CJK, astral emoji; `utf16_to_byte(byte_to_utf16(b)) == b` on boundaries |
| 28 | `utf16_inside_surrogate_snaps` | |
| 29 | `rev_and_sel_rev_bump_correctly` | |
| 30 | `proptest_random_ops_keep_invariants` | `proptest` (dev-dep) random op sequences on random Unicode; `check()` never panics |

---

## 4. Input handler: `EntityInputHandler` on the root view

`impl EntityInputHandler for Launcher` in `crates/app/src/text_input.rs`. This new module replaces the `PENDING` sink. Every method resolves `self.focused_edit_mut()` and returns `None` (or does nothing) when no field is focused.

| GPUI method | Maps to |
|---|---|
| `text_for_range(r16)` | slice via `utf16_to_byte` |
| `selected_text_range(ignore_disabled)` | `UTF16Selection { range, reversed: head < anchor }` |
| `marked_text_range` | `marked` in UTF-16 |
| `unmark_text` | `unmark()` |
| `replace_text_in_range(r16, s)` | `r16.map(..)` → `replace(r, s)`, else `insert(s)`; `"\n"` → the field's submit |
| `replace_and_mark_text_in_range(r16, s, sel)` | `set_marked(...)` |
| `bounds_for_range(r16, bounds)` | from the field's cached `LineLayout` (§6.2), used for IME candidate placement |
| `character_index_for_point(p)` | the hit-test from §6.3 |

The element registers it during paint of the focused `TextField`, through `window.handle_input(&focus_handle, ElementInputHandler::new(bounds, root_entity), cx)`.

Keys that do not come through text (from gpui-mobile `KeyDown`):
- `backspace` → `backspace()`
- `delete` → `delete_forward()`
- `left`/`right`/`home`/`end`/`up`/`down` with shift → `move_caret(.., extend)` (hardware keyboards and DeX)
- `escape` (kind 4 / BACK) → blur
- `ctrl-a`/`c`/`x`/`v` → the toolbar actions

### 4.1 gpui-mobile gaps to patch (vendored patch, `[patch]` in the workspace `Cargo.toml`)
[Likely] The pinned commit needs the following changes. Each one gets a tiny patch:
1. Selection-only changes (kind 5, §5.2). GPUI's `PlatformInputHandler` has no "set selection" call. **Decision:** `entry.rs` routes kind 5 (and 6/7/8) straight to an app sink (`launcher_bridge::set_ime_selection_sink`) instead of through gpui-mobile. That way gpui-mobile needs no patch for selection.
2. kind 3 (forward delete) on the range path deletes `sel.head..next_grapheme`. Check `:68-100`. If it treats kind 3 as backward, patch it.
3. kind 0 composing with explicit `selStart/selEnd` from Java. Those values must be passed as `new_selected_range`. They are not today.

If the patching gets ugly, the fallback is to **bypass gpui-mobile for IME entirely**. `entry.rs` would route `nativeIme` straight into an app-owned queue with full fidelity, drained in render, same as today's `PENDING` but carrying full `ImeEvent` structs. Section 5 is written so both routes share one Java protocol.

---

## 5. IME sync protocol (Java ⇄ Rust)

### 5.1 Principle
The Java `InputProxy` EditText becomes an **exact mirror** of the focused field: same text, same selection, same composing span. It is never cleared after a commit. Android IMEs (Gboard, SwiftKey) read `getTextBeforeCursor`, `getExtractedText` and `getSelectedText` from it, so suggestions, autocorrect, cursor-swipe and backspace-at-caret all just work.

Rust owns the truth. Java applies IME edits optimistically to its own Editable, so the IME's view stays consistent within the frame, and then reports the result. Rust applies the same op and echoes back only when its state differs (for example a cap trim or a SingleLine newline rejection).

### 5.2 Java → Rust (`nativeIme(session, kind, text, a, b)` extended)
| kind | meaning | a, b |
|---|---|---|
| 0 | setComposingText | composing region start/end **after** apply (UTF-16) |
| 1 | commitText | caret after apply |
| 2 | deleteSurroundingText (UTF-16 units) | before, after |
| 3 | deleteSurroundingTextInCodePoints | before, after |
| 4 | editor action DONE / BACK | — |
| 5 | **new** setSelection / IME cursor move (Gboard swipe, `setSelection`, arrow `sendKeyEvent`) | selStart, selEnd |
| 6 | **new** finishComposingText | — |
| 7 | **new** editor action other (GO/SEARCH/SEND/NEXT) → submit | action id |
| 8 | **new** context menu id (cut/copy/paste/selectAll from IME clipboard strip) | `android.R.id.*` |

Every event also carries `seq` (Java's monotonically increasing op counter). This needs a signature change: `nativeIme(long session, int kind, String text, int a, int b, int seq)`.

Changes in `LauncherActivity.java`:
- `endEdit()`: **delete** the clear-after-commit block (:368-371). Instead, report `onSelectionChanged` and the composing span as kind 5 / 0.
- `InputConnectionWrapper.setSelection` (:422): call super, then send kind 5.
- `sendKeyEvent` DPAD_LEFT/RIGHT/UP/DOWN (Gboard swipe falls back to these on some versions): let `EditText` move its selection, then kind 5.
- `deleteSurroundingText`: apply to the mirror always. Send kind 2 **always**, not only when empty.
- `onKeyDown` DEL on an empty buffer (:341-347): now just a `backspace` when the selection is at 0 (no-op). Keep it for hardware keyboards.
- `finishComposingText` override → kind 6.
- `performEditorAction`: DONE → 4 (blur). Others → 7.
- `onTextContextMenuItem(id)` → kind 8, and **return true** (Rust does the clipboard work so the paths are the same).
- `setInputType`:
  - `TYPE_CLASS_TEXT | TYPE_TEXT_FLAG_MULTI_LINE` for multi-line fields.
  - `TYPE_TEXT_VARIATION_URI` for URL fields.
  - `TYPE_CLASS_PHONE` for T9.
  - `NO_SUGGESTIONS` stays off so autocorrect works.
  - Passed via `show_keyboard_with_type`, extended with a flags int.

### 5.3 Rust → Java (`LauncherBridge.imeSync(text, selStart, selEnd, compStart, compEnd, gen, textChanged, restart)`)
A new static Java method, called through the existing `LauncherBridge` JNI env in `android-bridge/src/actions.rs` (`pub fn ime_sync(...)`).

- Called **when focus changes** (full text) and **after any Rust-originated change**: tap-to-place, handle drag, toolbar cut/paste/select-all, cap trim, programmatic clear.
- Java applies it with a `suppress` flag, so the mirror's own watchers do not echo it back. It does `editable.replace(0, len, text)` only if the text differs, then `setSelection`, then `setComposingRegion` or `finishComposingText`. After that it calls `imm.updateSelection(view, selStart, selEnd, compStart, compEnd)`. **This call is what makes Gboard's suggestion strip and cursor-swipe follow the caret.**
- If the text changed under the IME (cut/paste/cap trim), call `imm.restartInput(view)` instead of `updateSelection`.
- `gen` is a Rust sync generation. Java always applies the sync (Rust's state wins; it has already applied every report it drained) and then reports kind 9 with `a = gen`. Until Rust has seen kind 9 for its latest `gen`, `ime::drain` drops queued snapshots: they were taken from a mirror the sync overwrote, and applying them would revert the Rust edit (cut, paste, caret tap). An earlier `ackSeq`/`seq` guard dropped Rust's syncs instead and lost caret moves and pastes whenever the per-field ack lagged Java's global counter. Selection is sent as (anchor, head), possibly reversed.

### 5.4 Sequence examples
**Gboard spacebar swipe left 3:** IME → `setSelection(5,5)` → Java mirror → kind 5 (5,5,seq 41). Rust converts UTF-16 to bytes and calls `set_caret`. The caret animates. Rust state equals the mirror, so there is no echo.

**Tap at glyph 2 while the IME is composing "wor|":** Rust `unmark()` + `set_caret(2)` → `ime_sync(text, 2, 2, -1, -1, ack)`. Java runs `finishComposingText`, then `setSelection(2)`, then `updateSelection`. Gboard drops the composition and the next suggestions are for the word at 2.

**Autocorrect "teh" → "the":** IME `setComposingRegion(0,3)` + `commitText("the")`. Java applies both and sends kind 0 then kind 1. Rust does `set_marked(0..3)` then `replace(marked, "the")`. In sync.

**Toolbar paste:** Rust reads the clipboard and calls `paste`. Text changed, so `ime_sync` takes the `restartInput` path.

### 5.5 Focus lifecycle
- `focus(field)`:
  1. Set `FocusedField`.
  2. `show_keyboard_with_type(kind, flags)`.
  3. `ime_sync(full)`.
  4. Start caret blink.
  5. Register the input handler on the next paint.
- `blur()`:
  1. `unmark` (commit composition).
  2. Hide the toolbar (animated).
  3. Hide the handles.
  4. `hide_keyboard`.
  5. Call the field's `on_blur` (e.g. `finish_folder_rename`, `finish_wordmark`).
- All existing `hide_keyboard()` call sites (the list in the inventory: feed_view 281/301/1451/1895/1943, calendars_view 88/95/131/353, rec_view 312/338/356, palette_view 70, ui.rs ~20 sites) become `self.blur_field(cx)`, which is idempotent.

---

## 6. UI element: `crates/ui/src/text_field.rs`

### 6.1 Element shape
```rust
pub struct TextFieldStyle {
    pub font_size: Pixels, pub line_height: Pixels,
    pub text: Hsla, pub placeholder: Hsla,          // theme tokens: on_surface, on_surface_variant
    pub caret: Hsla, pub selection: Hsla,           // theme: primary, primary.alpha(0.32)
    pub handle: Hsla,                               // theme: primary
    pub toolbar_bg: Hsla, pub toolbar_fg: Hsla,     // theme: surface_container_high, on_surface
    pub mono: bool,                                  // rules/script editors
    pub line_numbers: bool,
}

pub struct TextFieldState {            // lives in the owning view, keyed by FocusedField
    pub edit: TextEdit,
    layout_cache: Option<(u64 /*rev*/, Pixels /*wrap width*/, LayoutCache)>,
    gesture: Gesture,
    caret_anim: CaretAnim,             // blink phase + slide spring
    handles_anim: Spring,              // 0..1 opacity/scale
    toolbar: ToolbarState,
    scroll_x: Pixels, scroll_y: Pixels, // keep caret visible
    last_tap: Option<(Instant, usize)>,
}

pub fn text_field(id: ElementId, state: &TextFieldState, style: &TextFieldStyle,
                  placeholder: SharedString, focused: bool) -> TextFieldElement;
```
The pill search (`pill.rs`) keeps its noodle caret and look. It embeds `TextFieldElement` for the text area and passes `CaretStyle::Noodle`. The default is `CaretStyle::Bar` (2 px, rounded).

### 6.2 Layout cache (120 Hz rule)
- Single-line: `window.text_system().shape_line(...)` → `ShapedLine` (as in `text.rs:179`).
- Multi-line: `shape_text` / `WrappedLine` per paragraph, with wrap width equal to the content width.
- Re-shape **only** when `rev` or the wrap width changes. Caret, selection, blink and handle frames reuse the cache and allocate nothing.
- Selection rects come from `x_for_index` / `position_for_index` (gpui-pre `line_layout.rs:108/:427`). Up to one rect per visual line.

### 6.3 Hit-testing
`index_at(point) -> usize`:
- Single-line: `closest_index_for_x(point.x - origin.x + scroll_x)` (`line_layout.rs:78`), snapped with `prev_grapheme`/`next_grapheme` to the nearer boundary.
- Multi-line: pick the paragraph by y, then `closest_index_for_position` (`:361`).

### 6.4 Vertical caret moves (multi-line)
The UI overrides core `Move::Up/Down`. It remembers `preferred_x` and calls `closest_index_for_position(Point{x: preferred_x, y: line_y ± line_height})`.

### 6.5 Gesture state machine
Input is GPUI touch-derived `MouseDown/Move/Up` plus `LongPressEvent{phase}` (window.rs:5696). Both are registered in a `canvas` paint (the house pattern, as at feed_view.rs:1178), bounds-checked against the field rect plus the handle hit rects (48 dp touch targets, which can extend outside the field).

```
                ┌──────────── Idle ◄───────────────────────────────┐
  down in text  │                                                  │
                ▼                                                  │
          Pressed{at, t0, idx}                                     │
   ├─ move > touch_slop(8dp), unfocused → pass through (parent scroll/pager) → Idle
   ├─ move > slop, focused, |dx|>|dy|   → DraggingCaret          (single-line)
   ├─ move > slop, multi-line, |dy|>|dx|→ Scrolling (field scroll) → Idle on up
   ├─ LongPress Began (400 ms, long_press_ms)
   │     → select_word_at(idx); buzz(LongPress); show handles+toolbar
   │     → SelectingByDrag{word_anchor}
   ├─ up < 300 ms, last_tap within 300 ms & |idx-last| ≤ 1 grapheme
   │     → select_word_at(idx); show handles+toolbar → Idle   (double-tap)
   └─ up (plain tap)
         ├─ unfocused        → focus(field); set_caret(idx); ime_sync → Idle
         ├─ tap on caret, sel empty → toggle toolbar (Paste / Select all) → Idle
         └─ else             → set_caret(idx); hide toolbar; ime_sync → Idle

  DraggingCaret:  move → set_caret(index_at(p)); edge auto-scroll; up → ime_sync → Idle
  SelectingByDrag (LongPress Moved): head = word-granular extend from word_anchor to index_at(p)
                  LongPress Ended → ime_sync; show toolbar → Idle
  down on handle (Start|End|Caret) → DraggingHandle{which, grab_offset}
      move → index_at(p - grab_offset - handle_tip); update anchor/head
             if start crosses end → swap roles (which flips), keep min 1 grapheme selected
             hide toolbar while dragging; edge auto-scroll (multi-line: y; single-line: x)
      up   → ime_sync; show toolbar → Idle
```

Rules:
- Any edit from the IME hides the toolbar and handles, the same as on Android.
- Hardware keys hide the handles.
- A tap outside the focused field but inside the app blurs it. Exception: the toolbar, which is its own hit target and is checked first.
- `touch_slop` and `double_tap_ms` go in `launcher_core::config` next to `long_press_ms`.
- The gesture state lives in `TextFieldState`. It is not global, so two visible fields (Calendars URL and Name) behave independently.

### 6.6 Visuals and motion (nothing pops)
All of these use `launcher_motion` springs or tweens. `scripts/check-pops.sh` must pass, so no conditional child goes in without an enter/exit.

| Element | In | Out |
|---|---|---|
| Caret | fade 0→1, 120 ms on focus | fade 1→0, 120 ms on blur |
| Caret blink | 500 ms on / 500 ms off with 100 ms opacity ramps (not hard toggle); solid while typing/dragging | — |
| Caret move | x/y spring (`motion::caret`, ~stiff 900, damping 1.0, ≈ 90 ms) so taps and Gboard swipes glide | — |
| Selection highlight | rect opacity 0→1 120 ms; rect bounds spring with handle drags | opacity → 0, 100 ms |
| Handles (teardrop, 22 dp) | scale 0.4→1 + fade, 150 ms emphasized-decelerate, staggered 20 ms | scale→0.6 + fade, 100 ms |
| Toolbar | scale 0.92→1 + fade + 4 dp rise, 180 ms, origin = selection midpoint | reverse, 120 ms |
| Toolbar item set change (e.g. Paste appears) | width springs, item crossfades | crossfade |
| Placeholder | crossfade with first glyph | crossfade back when empty |

Toolbar placement:
- Centred above the selection's top edge with an 8 dp gap.
- Flips below if it would sit under the status bar or above the field's scroll container.
- Clamped to a 16 dp gutter.
- It is a pill, `toolbar_bg` with elevation 2.
- Items are text buttons with a 48 dp minimum height.

Magnifier: deferred. It would need an offscreen render. Tracked as a follow-up.

### 6.7 Toolbar copy (-ang voice)
| Action | Label | Toast after |
|---|---|---|
| Cut | **Yank** | "Yanked it, bang!" |
| Copy | **Snag** | "Snagged, the clipboard sang!" |
| Paste | **Hang it** | (none; the text appearing is the feedback) |
| Select all | **The whole gang** | — |
| Paste with an empty clipboard (never shown, guard only) | — | "Clipboard's empty, dang." |
| Over cap on paste/type | — | "Too long, it went clang. Trimmed it, mang." |

Toasts use the existing animated toast. Labels go in `docs/copy/` with the rest of the -ang lexicon. The accessibility labels stay plain ("Cut", "Copy", "Paste", "Select all") in `a11y.rs`, so TalkBack users get standard terms.

### 6.8 Toolbar visibility logic (pure, in core, unit-tested)
```rust
pub fn toolbar_items(sel: Selection, len: usize, clip_has_text: bool) -> SmallVec<[ToolbarItem; 4]>
```
- `Cut` and `Copy` show if and only if the selection is non-empty.
- `Paste` shows if and only if `clip_has_text`.
- `SelectAll` shows if and only if `!(sel.range() == 0..len) && len > 0`.
- Order: Cut, Copy, Paste, Select all.
- If the list is empty, there is no toolbar. Example: a tap on the caret of an empty field with an empty clipboard.

Extra tests:
- `toolbar_empty_sel_no_clip`
- `toolbar_sel_with_clip`
- `toolbar_all_selected_hides_select_all`
- `toolbar_empty_text`

---

## 7. App wiring

```rust
// crates/app/src/text_input.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FocusedField {
    Search,            // home search + palette + drawer search (one query)
    Wordmark,
    FolderRename(FolderId),
    WeatherLocation,
    WorkspaceRename,
    RecSearch,
    RecNote,
    Feed(feed_view::Field), // Url, Git, Tag, Rename, NewTag, Retag, Rules, Script
    Calendar(CalField),     // Url, Name
}

impl Launcher {
    fn focus_field(&mut self, f: FocusedField, window: &mut Window, cx: &mut Context<Self>);
    fn blur_field(&mut self, cx: &mut Context<Self>);
    fn focused_edit_mut(&mut self) -> Option<&mut TextFieldState>;
    fn on_field_changed(&mut self, f: FocusedField, cx);  // search refilter, rules_status, etc.
    fn on_field_submit(&mut self, f: FocusedField, cx);   // existing "\n" handlers, verbatim
}
```

Each existing `String` state becomes a `TextFieldState`. The owning code reads `.edit.text()` wherever it read the string. Change and submit dispatch reuse the bodies of today's handlers, minus the `"\x08"`/`push_str` branching.

### 7.1 Migration list (every field)
| # | Field | Old state → new | Old focus → `focus_field(..)` | Old handler (delete) | Old caret (delete) | Notes |
|---|---|---|---|---|---|---|
| 1 | Home search / command palette | `self.query: String` → `search: TextFieldState` (SingleLine, cap 200) | ui.rs:1417, 1581, 3023, 5262; T9 toggle :7780 | ui.rs ~8155+ | pill.rs:320-411 noodle at end → noodle at caret x | `palette_text()` reads `search.edit.text()`. `last_edit` slide uses `rev`. T9 keeps `TYPE_CLASS_PHONE` |
| 2 | Drawer search | same `search` | same pill | ui.rs ~8124-8152 | pill.rs | Enter → first entry, unchanged |
| 3 | Wordmark | `layout.wordmark_text` (cap 16) | ui.rs:5261 (`editing_wordmark`) | ui.rs ~8108-8122 | ui.rs:4470 `format!("{s}▏")`, trim :9452 | on_blur = finish (:7955). Persist on blur only |
| 4 | Folder rename | `folder.name` (cap 24) | ui.rs:2876, 3022 | ui.rs ~8106-8122 | ui.rs:2861 | Pre-select all on focus (replaces nothing; Android rename convention) |
| 5 | Weather location | `weather_sheet.query` (cap 48) | ui.rs:4066-4072 | ui.rs:8086-8104 | ui.rs:4044 | Submit → geocode |
| 6 | Workspace rename | `edit.rename_text` (cap 20) | edit_view.rs:520, 606 | edit_view.rs:203-231 | edit_view.rs:461 | **Drop `rename_fresh`**; use real select-all on focus |
| 7 | Recordings search | `rec.query` | rec_view.rs:636 | rec_view.rs:593-610 | rec_view.rs:968 | |
| 8 | Recording note | `rec.note_buf` | `Focus::Note` rec_view.rs:38 | rec_view.rs:612-631 | rec_view.rs:1503, 1529 | Submit saves. SingleLine (keeps today's Enter=save) |
| 9 | Feed Url/Git/Tag/Rename/NewTag/Retag | shared `feed.input` → **one `TextFieldState` per open field**, created on focus (cap 300) | `feed_focus` feed_view.rs:542-547 (+ sites 1492, 1496, 1510, 1519, 1556, 1612, 1682, 1691, 2018) | feed_view.rs:522-540, own callback | feed_view.rs:1483 | URL/Git use `TYPE_TEXT_VARIATION_URI` |
| 10 | Feed rules / script editor | `feed.input` (cap 8000) | feed_view.rs:1856, 1917 | same | feed_view.rs:1844-1846, 1910-1911 (`▏` last line only) | **MultiLine**, mono, line numbers. On change, update `rules_status` |
| 11 | Calendars Url / Name | `s.url`, `s.name` (cap 2048) | `cal_focus` calendars_view.rs:102-107 (own callback) | calendars_view.rs:110-121 | calendars_view.rs:311 | |

Removals once every field has moved:
- `static PENDING` (ui.rs:50)
- The callback in `show_keyboard()` (ui.rs:7769)
- `drain_input()` (ui.rs:8079) and its call at :9830
- The `feed_focus` and `cal_focus` callbacks
- `spike` crate copy: leave it, it is not shipped

The grep gate at the end must return nothing: `grep -rn '"\\x08"\|▏\|PENDING' crates/app crates/ui`.

### 7.2 Migration order (each step builds, tests, and is shippable)
1. Core `text_edit` + tests.
2. Clipboard JNI.
3. Java mirror protocol + `nativeIme` v2 + `imeSync`. Gated behind the old path until step 4.
4. `EntityInputHandler` + `FocusedField` + `TextField` element, wired to **Calendars** (the simplest, two fields).
5. Weather, folder, wordmark, workspace rename.
6. Recordings.
7. Feed single-line.
8. Search pill (noodle caret).
9. Multi-line editors.
10. Delete the legacy sink.

---

## 8. Clipboard

`crates/android-bridge/src/clipboard.rs`, through the existing `LauncherBridge` static-method JNI pattern:
```rust
pub fn set_text(s: &str, label: &str);       // ClipboardManager.setPrimaryClip(ClipData.newPlainText(label, s))
pub fn get_text() -> Option<String>;          // primary clip item 0 .coerceToText()
pub fn has_text() -> bool;                    // hasPrimaryClip && description.hasMimeType("text/*")
```

Java side, in `LauncherBridge.java`: three static methods that use `getSystemService(CLIPBOARD_SERVICE)` on the activity context.

Notes:
- Android 10+ only lets the **focused foreground app** read the clipboard. Tang is the foreground app when the toolbar is visible, so this works. [Likely] `has_text` is checked when the toolbar opens, not every frame, so it costs nothing at 120 Hz.
- On Android 13+, `setPrimaryClip` shows the system "Copied" chip. Skip Tang's own "Snagged" toast when `Build.VERSION.SDK_INT >= 33`, to avoid doubling up. The cut toast still shows.
- Host builds: `#[cfg(not(target_os = "android"))]` gives an in-memory stub, so the app's logic tests on the host.
- We do **not** enable gpui-mobile's `clipboard` feature. It needs `dev.gpui.mobile.GpuiClipboard`, which is not in our APK, and the bridge route already exists.

---

## 9. Test plan

### 9.1 Host (`cargo test --workspace`)
- Section 3.6 (30 tests) and the §6.8 toolbar tests.
- `crates/app` host-side (`#[cfg(test)]` around `FocusedField` dispatch with a fake IME). This covers the IME op sequences from §5.4 applied to `TextEdit`, through the UTF-16 boundary:
  - swipe
  - autocorrect
  - tap during composition
  - paste
  - emoji backspace
- Gesture state machine as a pure reducer `fn step(Gesture, Input) -> (Gesture, Vec<Effect>)` in `launcher_ui::text_field::gesture`, tested without GPUI:
  - tap
  - double-tap
  - long-press → drag extends by word
  - handle crossover swap
  - slop pass-through
- `scripts/check-pops.sh`: clean.
- `cargo ndk -t arm64-v8a -P 31 check -p launcher`: clean.

### 9.2 Device (later; manual + scripted via ROADMAP Phase 8 regression suite)
Add these to Phase 8:
1. Tap mid-word in the calendar URL. The caret lands at the tapped glyph and Gboard's suggestions reflect that word.
2. Gboard spacebar swipe moves the caret both ways. Backspace then deletes at the caret.
3. Autocorrect a mid-string typo. Only that word changes.
4. Long-press a word: the word is selected, there is a haptic, and the handles and toolbar animate in. Toolbar shows "Yank / Snag / The whole gang", plus "Hang it" if the clipboard has text.
5. Drag both handles, crossing over. Selection stays valid and the toolbar returns on release.
6. Snag, then paste into a different app (Messages). Copy from Chrome, then "Hang it" in the Tang search pill.
7. Double-tap selects a word.
8. Rules editor:
   - Multi-line caret up/down.
   - Long-press on line 30 auto-scrolls while dragging a handle.
   - Paste 50 lines; cap enforced with the clang toast.
9. Emoji family plus flag: backspace removes whole clusters, and the caret never lands inside one.
10. Perf: `dumpsys gfxinfo` / Perfetto (trace_processor) during blink, handle drag and typing in the 8000-char editor. Target ~0 janky frames at the device rate.
11. Nothing pops: record at 120 fps and step through focus, blur, toolbar and handles.
12. Hardware keyboard (if available): shift+arrows select, ctrl-c/v work.

---

## 10. Risks / open questions
- [Likely] gpui-mobile's range path may mishandle kind 3 or ignore the selection passed with composing text (§4.1). The mitigation is the app-owned IME queue fallback, which uses the same Java protocol.
- [Guessing] Some Gboard versions send `DPAD` key events for cursor-swipe when `updateSelection` is not called. Handled either way (§5.2).
- [Likely] The pager and feed swipes compete with caret drag. Gesture slop plus `|dx|>|dy|` claims horizontal drags only on a focused field. Unfocused fields pass the drag through.
- Lifting search state out of `self.query` touches a lot of ui.rs. Do it as the second-to-last step.
