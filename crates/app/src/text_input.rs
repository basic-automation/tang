//! One focused text field at a time (docs/design/text-fields.md §7).
//!
//! The IME route is the doc's app-owned queue (§4.1 fallback): Java's mirror
//! reports snapshots into `tang_android_bridge::ime`, drained here each
//! render and applied to the focused field's `TextEdit` through the UTF-16
//! bridge; Rust echoes back with `ime::sync` only when its state differs or
//! when the change started on the Rust side (tap, handles, toolbar).
use super::*;
use std::rc::Rc;
use gpui::ElementId;
use tang_android_bridge::{clipboard, ime};
use tang_core::text_edit::{Mode, ToolbarItem};
use tang_ui::text_field::{self as tf, FieldEvent, FieldHandler, TextFieldState};

use super::calendars_view::CalField;
use super::feed_view::Field as FeedField;

/// Grapheme caps per field (§3.1).
pub(crate) mod cap {
    pub const SEARCH: usize = 200;
    pub const WORDMARK: usize = 16;
    pub const FOLDER: usize = 24;
    pub const WEATHER: usize = 48;
    pub const WORKSPACE: usize = 20;
    pub const REC: usize = 300;
    pub const FEED: usize = 300;
    pub const FEED_EDITOR: usize = 8000;
    pub const CALENDAR: usize = 2048;
    pub const KEY: usize = 128;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FocusedField {
    /// Home search + palette + drawer search (one query).
    Search,
    Wordmark,
    FolderRename,
    WeatherLocation,
    WorkspaceRename,
    RecSearch,
    RecNote,
    SettingsSearch,
    /// Safe mode's "Search apps" filter.
    SafeSearch,
    Feed(FeedField),
    Calendar(CalField),
    /// Radar sources: keys (0 = Rainbow, 1 = WeatherAPI), then their monthly limits (2, 3).
    RadarKey(u8),
}

impl FocusedField {
    fn keyboard(self, t9: bool) -> gpui_mobile::KeyboardType {
        match self {
            FocusedField::Search if t9 => gpui_mobile::KeyboardType::Phone,
            FocusedField::RadarKey(2..=5) => gpui_mobile::KeyboardType::NumberPad,
            FocusedField::Feed(FeedField::Url | FeedField::Git) | FocusedField::Calendar(CalField::Url) => gpui_mobile::KeyboardType::URL,
            _ => gpui_mobile::KeyboardType::Default,
        }
    }
}

/// A fresh multi-line field state (rules / script editors).
pub(crate) fn multi(text: &str, cap: usize) -> TextFieldState {
    TextFieldState::new(text, Mode::MultiLine, cap)
}

/// A fresh single-line field state.
pub(crate) fn single(text: &str, cap: usize) -> TextFieldState {
    TextFieldState::new(text, Mode::SingleLine, cap)
}

impl LauncherView {
    pub(crate) fn field_state(&self, f: FocusedField) -> Option<&TextFieldState> {
        match f {
            FocusedField::Search => Some(&self.search),
            FocusedField::Wordmark => Some(&self.wordmark_field),
            FocusedField::FolderRename => Some(&self.folder_field),
            FocusedField::WeatherLocation => self.weather_sheet.as_ref().map(|w| &w.query),
            FocusedField::WorkspaceRename => Some(&self.edit.rename_text),
            FocusedField::RecSearch => Some(&self.rec.query),
            FocusedField::RecNote => Some(&self.rec.note_buf),
            FocusedField::SettingsSearch => Some(&self.settings_query),
            FocusedField::SafeSearch => Some(&self.safe_query),
            FocusedField::Feed(_) => Some(&self.feed.input),
            FocusedField::RadarKey(k) => self.radar.key_field(k),
            FocusedField::Calendar(c) => self.calendars.as_ref().map(|s| match c {
                CalField::Url => &s.url,
                CalField::Name => &s.name,
                CalField::Rename => &s.rename,
            }),
        }
    }

    pub(crate) fn field_state_mut(&mut self, f: FocusedField) -> Option<&mut TextFieldState> {
        match f {
            FocusedField::Search => Some(&mut self.search),
            FocusedField::Wordmark => Some(&mut self.wordmark_field),
            FocusedField::FolderRename => Some(&mut self.folder_field),
            FocusedField::WeatherLocation => self.weather_sheet.as_mut().map(|w| &mut w.query),
            FocusedField::WorkspaceRename => Some(&mut self.edit.rename_text),
            FocusedField::RecSearch => Some(&mut self.rec.query),
            FocusedField::RecNote => Some(&mut self.rec.note_buf),
            FocusedField::SettingsSearch => Some(&mut self.settings_query),
            FocusedField::SafeSearch => Some(&mut self.safe_query),
            FocusedField::Feed(_) => Some(&mut self.feed.input),
            FocusedField::RadarKey(k) => Some(self.radar.key_field_mut(k)),
            FocusedField::Calendar(c) => self.calendars.as_mut().map(|s| match c {
                CalField::Url => &mut s.url,
                CalField::Name => &mut s.name,
                CalField::Rename => &mut s.rename,
            }),
        }
    }

    pub(crate) fn focused_edit_mut(&mut self) -> Option<&mut TextFieldState> {
        let f = self.focused?;
        self.field_state_mut(f)
    }

    /// Focus `f`: keyboard up, mirror synced, caret fades in.
    pub(crate) fn focus_field(&mut self, f: FocusedField) {
        if self.focused != Some(f) {
            if let Some(old) = self.focused.take() {
                if let Some(s) = self.field_state_mut(old) {
                    s.set_focused(false);
                }
            }
            ime::clear();
            self.focused = Some(f);
        }
        if let Some(s) = self.field_state_mut(f) {
            s.set_focused(true);
        }
        self.keyboard = true;
        gpui_mobile::show_keyboard_with_type(f.keyboard(self.kb_mode == KeyboardMode::T9));
        self.ime_sync(true, true);
    }

    /// Unfocus whatever is focused and hide the keyboard. Idempotent; the
    /// field's own commit (finish rename, …) stays with its caller.
    pub(crate) fn blur_field(&mut self) {
        self.editing_wordmark = false;
        if let Some(f) = self.focused.take() {
            if let Some(s) = self.field_state_mut(f) {
                s.set_focused(false);
            }
            ime::clear();
        }
        if self.keyboard {
            self.keyboard = false;
            gpui_mobile::hide_keyboard();
        }
    }

    /// Push the focused field to the Java mirror (§5.3).
    /// Java always applies it (`restart` also restarts input); snapshots it
    /// took before applying are dropped by `ime::drain`.
    pub(crate) fn ime_sync(&mut self, text_changed: bool, restart: bool) {
        let Some(s) = self.focused_edit_mut() else { return };
        let e = &s.edit;
        let sel = e.selection();
        let (a, b) = (e.byte_to_utf16(sel.anchor) as i32, e.byte_to_utf16(sel.head) as i32);
        let comp = e.marked().map_or((-1, -1), |m| (e.byte_to_utf16(m.start) as i32, e.byte_to_utf16(m.end) as i32));
        // Anchor/head order kept, so a reversed selection survives the trip.
        ime::sync(e.text(), (a, b), comp, text_changed, restart);
        s.synced_rev = s.edit.rev();
    }

    /// Drain IME reports into the focused field (every render).
    pub(crate) fn drain_ime(&mut self, window: &Window, cx: &mut Context<Self>) {
        // A programmatic change (clear, palette completion, restore) the
        // mirror hasn't seen: push it before applying any IME report.
        if self.focused_edit_mut().is_some_and(|s| s.synced_rev != s.edit.rev()) {
            self.ime_sync(true, true);
        }
        let events = ime::drain();
        if !events.is_empty() { tang_android_bridge::keytrace::mark("drain", format_args!("n={}", events.len())); }
        for ev in events {
            let Some(f) = self.focused else { continue };
            match ev.kind {
                4 => {
                    // BACK: the keyboard is going away (DONE submits, kind 7).
                    self.field_blur_commit(f, cx);
                    self.blur_field();
                }
                7 => self.on_field_submit(f, window, cx),
                8 => {
                    let item = match ev.a {
                        ime::menu_id::CUT => Some(ToolbarItem::Cut),
                        ime::menu_id::COPY => Some(ToolbarItem::Copy),
                        ime::menu_id::PASTE => Some(ToolbarItem::Paste),
                        ime::menu_id::SELECT_ALL => Some(ToolbarItem::SelectAll),
                        _ => None,
                    };
                    if let Some(i) = item {
                        self.field_toolbar(f, i, window, cx);
                    }
                }
                _ if ev.is_snapshot() => {
                    let Some(s) = self.field_state_mut(f) else { continue };
                    let rev = s.edit.rev();
                    let r = s.edit.apply_mirror(&ev.text, (ev.a.max(0) as usize, ev.b.max(0) as usize), ev.composing());
                    let changed = s.edit.rev() != rev;
                    if changed {
                        s.on_ime_edit();
                    } else {
                        s.touch();
                    }
                    let trimmed = s.edit.take_trimmed();
                    if trimmed {
                        actions::toast(tf::toast::TRIMMED);
                    }
                    if r.diverged {
                        self.ime_sync(true, false);
                    } else if let Some(s) = self.field_state_mut(f) {
                        s.synced_rev = s.edit.rev();
                    }
                    if changed {
                        self.on_field_changed(f, window, cx);
                    }
                    if r.outcome == tang_core::text_edit::Outcome::Submit {
                        self.on_field_submit(f, window, cx);
                    }
                }
                _ => {}
            }
        }
    }

    /// Gesture / toolbar callback for a field's element.
    pub(crate) fn field_handler(&self, f: FocusedField, cx: &mut Context<Self>) -> FieldHandler {
        let e = cx.entity().downgrade();
        Rc::new(move |ev: FieldEvent, window: &mut Window, cx: &mut App| {
            if let Some(e) = e.upgrade() {
                e.update(cx, |v, cx| {
                    v.field_event(f, ev, window, cx);
                    cx.notify();
                });
            }
        })
    }

    fn field_event(&mut self, f: FocusedField, ev: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            FieldEvent::Effects(fx) => {
                let Some(s) = self.field_state_mut(f) else { return };
                let out = s.apply(&fx, clipboard::has_text);
                if out.focus {
                    self.field_focus_request(f, cx);
                }
                if out.haptic {
                    self.buzz(actions::Haptic::LongPress);
                }
                if out.ime_sync && self.focused == Some(f) {
                    // Any composition was committed by the move.
                    self.ime_sync(false, false);
                }
            }
            FieldEvent::Toolbar(i) => self.field_toolbar(f, i, window, cx),
            FieldEvent::OutsideTap => {
                // The search pill keeps its own keyboard rules (home taps).
                if self.focused == Some(f) && f != FocusedField::Search {
                    self.field_blur_commit(f, cx);
                    self.blur_field();
                }
            }
        }
    }

    /// A gesture asked to focus `f` (tap on an unfocused field): run the
    /// field's own focus entry so its owner state is set up.
    fn field_focus_request(&mut self, f: FocusedField, cx: &mut Context<Self>) {
        match f {
            FocusedField::Calendar(c) => self.cal_focus(c),
            FocusedField::RecSearch => self.rec_focus_search(),
            FocusedField::Feed(ff) => {
                if self.feed.focus != Some(ff) {
                    self.feed.focus = Some(ff);
                }
                self.focus_field(f);
            }
            FocusedField::WeatherLocation => self.weather_focus(),
            _ => self.focus_field(f),
        }
        cx.notify();
    }

    fn field_toolbar(&mut self, f: FocusedField, item: ToolbarItem, window: &Window, cx: &mut Context<Self>) {
        let Some(s) = self.field_state_mut(f) else { return };
        let mut changed = false;
        match item {
            ToolbarItem::Cut => {
                if let Some(t) = s.edit.cut() {
                    clipboard::set_text(&t, "Tang");
                    actions::toast(tf::toast::CUT);
                    changed = true;
                }
                s.hide_toolbar();
                s.show_handles(false);
            }
            ToolbarItem::Copy => {
                if let Some(t) = s.edit.copy() {
                    clipboard::set_text(&t, "Tang");
                    if !clipboard::system_shows_copy_chip() {
                        actions::toast(tf::toast::COPY);
                    }
                }
                let h = s.edit.selection().head;
                s.edit.set_caret(h);
                s.hide_toolbar();
                s.show_handles(false);
            }
            ToolbarItem::Paste => {
                match clipboard::get_text() {
                    Some(t) if !t.is_empty() => {
                        changed = s.edit.paste(&t).changed();
                        if s.edit.take_trimmed() {
                            actions::toast(tf::toast::TRIMMED);
                        }
                    }
                    _ => actions::toast(tf::toast::EMPTY_CLIP),
                }
                s.hide_toolbar();
                s.show_handles(false);
            }
            ToolbarItem::SelectAll => {
                s.edit.select_all();
                s.show_handles(true);
                s.show_toolbar(clipboard::has_text());
            }
        }
        s.touch();
        if self.focused == Some(f) {
            self.ime_sync(changed, false);
        }
        if changed {
            self.on_field_changed(f, window, cx);
        }
        cx.notify();
    }

    /// Render a field. `style` decides caret look and mono; the caller wraps
    /// it in the field's box and text style.
    pub(crate) fn text_field_el(&self, id: impl Into<ElementId>, f: FocusedField, style: &tf::TextFieldStyle, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> AnyElement {
        let h = self.field_handler(f, cx);
        match self.field_state(f) {
            Some(s) => {
                let mut style = style.clone();
                style.bar_mark = Some(self.a11y.button_marker());
                tf::text_field(id, s, &style, placeholder, h)
            }
            None => div().into_any_element(),
        }
    }

    /// Text changed in `f` (IME, paste, cut): the old per-key side effects.
    fn on_field_changed(&mut self, f: FocusedField, window: &Window, cx: &mut Context<Self>) {
        match f {
            FocusedField::Search => self.search_changed(window),
            FocusedField::Wordmark => {
                self.layout.wordmark_text = self.wordmark_field.text().to_string();
                self.layout_dirty = true;
            }
            FocusedField::FolderRename => {
                if let Some((fid, _)) = self.folder_rename.clone() {
                    let name = self.folder_field.text().to_string();
                    if let Some(fo) = self.layout.folder_mut(&fid) {
                        fo.name = name;
                    }
                }
            }
            FocusedField::RecSearch => self.rec.scroll.set_offset(gpui::Point::default()),
            FocusedField::SettingsSearch => self.settings_scroll.set_offset(gpui::Point::default()),
            FocusedField::Feed(FeedField::Rules) => self.feed_rules_changed(),
            _ => {}
        }
        cx.notify();
    }

    /// Enter / IME action in `f`: the old "\n" handlers.
    pub(crate) fn on_field_submit(&mut self, f: FocusedField, window: &Window, cx: &mut Context<Self>) {
        match f {
            FocusedField::Search => self.search_submit(window, cx),
            FocusedField::Wordmark => self.finish_wordmark_edit(),
            FocusedField::FolderRename => self.finish_folder_rename(),
            FocusedField::WeatherLocation => self.weather_submit(cx),
            FocusedField::WorkspaceRename => self.workspace_rename_submit(),
            FocusedField::RecSearch | FocusedField::RecNote => self.rec_submit(f, cx),
            FocusedField::Feed(FeedField::Rules) => {}
            FocusedField::SettingsSearch => self.blur_field(),
            FocusedField::SafeSearch => self.safe_submit(window, cx),
            FocusedField::Feed(ff) => {
                self.feed_stash(ff);
                self.feed.focus = None;
                self.blur_field();
                self.feed_submit(ff, cx);
            }
            FocusedField::Calendar(_) => self.cal_submit(cx),
            // Sheet order: Rainbow key, its limit, WeatherAPI key, its limit.
            FocusedField::RadarKey(0) => self.focus_field(FocusedField::RadarKey(2)),
            FocusedField::RadarKey(2) => self.focus_field(FocusedField::RadarKey(4)),
            FocusedField::RadarKey(4) => self.focus_field(FocusedField::RadarKey(1)),
            FocusedField::RadarKey(1) => self.focus_field(FocusedField::RadarKey(3)),
            FocusedField::RadarKey(3) => self.focus_field(FocusedField::RadarKey(5)),
            FocusedField::RadarKey(_) => self.radar_keys_save(cx),
        }
        cx.notify();
    }

    /// Commit on blur for fields whose edit lives until blur (§5.5).
    fn field_blur_commit(&mut self, f: FocusedField, cx: &mut Context<Self>) {
        match f {
            FocusedField::Wordmark => self.finish_wordmark_edit(),
            FocusedField::FolderRename => self.finish_folder_rename(),
            FocusedField::WorkspaceRename => self.workspace_rename_submit(),
            FocusedField::RecSearch | FocusedField::RecNote => self.rec.clear_focus(),
            FocusedField::Feed(ff) => {
                self.feed_stash(ff);
                self.feed.focus = None;
            }
            FocusedField::Calendar(_) => {
                if let Some(s) = self.calendars.as_mut() {
                    s.focus = None;
                }
            }
            FocusedField::WeatherLocation => {
                if let Some(ws) = self.weather_sheet.as_mut() {
                    ws.editing = false;
                }
            }
            FocusedField::Search | FocusedField::SettingsSearch | FocusedField::SafeSearch | FocusedField::RadarKey(_) => {}
        }
        cx.notify();
    }
}
